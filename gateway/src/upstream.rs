//! Client for the source of the models: any server that speaks the OpenAI chat format.
//!
//! Its address, key and model names come from the server's configuration. Nothing
//! that could name it goes out or into the log (docs/architecture.md 4.3, 10):
//! requests and answers are built anew from the fields listed here, ids are ours,
//! and its errors become a `Fault`. The texts of an answer pass unchanged.
//!
//! Pictures (`POST {base}/images/generations`) come back as the pictures themselves: we
//! always ask for `b64_json`, and if a link comes anyway, we load it here. A link, the
//! source's cost, its balance or anything else it adds never leaves the gateway.

use std::{collections::HashMap, path::PathBuf, time::Duration};

use axum::{
    body::Body,
    http::{HeaderValue, Method, Request as HttpRequest, Response, StatusCode, Uri, header},
};
use http_body_util::{BodyExt, Full};
use serde_json::{Map, Value, json};
use tokio::time::{Instant, timeout, timeout_at};

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};

use crate::{
    models::{Model, Models},
    now,
    pricing::{Usage, count, most, quarters},
    random,
    web::{self, read},
};

/// Largest answer, and largest single line of a stream.
const MAX_ANSWER: usize = 32 << 20;
const MAX_LINE: usize = 1 << 20;

/// Why there is no (whole) answer. Only after `Cut` does the user pay something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    /// The request itself is wrong; the text says how, in our words.
    Request(&'static str),
    ContextTooLong,
    /// Its content rules refuse the request.
    Content,
    /// Down, busy, too slow, or it refuses our account.
    Unavailable,
    /// It answered, but with an error or with nonsense.
    Broken,
    /// The stream broke off after a part of the answer.
    Cut,
}

/// Everything from the configuration that paid requests need.
pub struct Source {
    pub models: Models,
    pub upstream: Upstream,
    /// See `Rates::new`.
    pub overhead: u32,
    /// Where the private duty process writes what we have at the source.
    pub state: Option<PathBuf>,
    /// The check before sending (Terms 6). None only in tests and on the stand without it.
    pub screen: Option<crate::screen::Screen>,
}

/// With less than this at the source nobody is asked to pay for an answer that may not come.
const EMPTY_CENTS: u64 = 300;
/// An older word of the worker says nothing.
const STATE_FRESH: u64 = 30 * 60;

impl Source {
    /// Whether our money there is as good as gone. Not known counts as no.
    pub fn empty(&self, now: u64) -> bool {
        self.word().is_some_and(|w| is_empty(&w, now))
    }

    /// What the private duty process wrote last, if anything.
    pub fn word(&self) -> Option<Value> {
        serde_json::from_str(&std::fs::read_to_string(self.state.as_ref()?).ok()?).ok()
    }
}

fn is_empty(word: &Value, now: u64) -> bool {
    let (at, cents) = (
        word["source"]["at"].as_u64(),
        word["source"]["cents"].as_u64(),
    );
    matches!((at, cents), (Some(at), Some(cents)) if now <= at + STATE_FRESH && cents < EMPTY_CENTS)
}

// ---- the request

/// What a caller may set. Everything else is dropped: it could cost extra, name
/// the caller, or mean something special to the source.
const PARAMETERS: [&str; 11] = [
    "frequency_penalty",
    "messages",
    "parallel_tool_calls",
    "presence_penalty",
    "reasoning_effort",
    "response_format",
    "seed",
    "stop",
    "temperature",
    "tool_choice",
    "tools",
];
const MESSAGE: [&str; 6] = [
    "content",
    "name",
    "reasoning_content",
    "role",
    "tool_call_id",
    "tool_calls",
];

/// Hidden text that a model puts around a request, at the most (measured 2026-12-19):
/// always, with any tools, and for each tool.
const BASE: u64 = 64;
const TOOLS: u64 = 200;
const TOOL: u64 = 24;

/// A checked chat request in the OpenAI format.
pub struct Request {
    body: Map<String, Value>,
    /// Tokens of the prompt at the most, for the hold.
    pub input: u64,
    /// A usual number of them, to charge for if the source sends none.
    usual: u64,
    /// The caller's own limit for the answer.
    pub asked: Option<u64>,
}

impl Request {
    pub fn parse(m: &Model, body: &Value) -> Result<Self, Fault> {
        let body = body
            .as_object()
            .ok_or(Fault::Request("The request body must be a JSON object."))?;
        let given = |name: &str| body.get(name).filter(|v| !v.is_null());

        if given("n").is_some_and(|n| n.as_u64() != Some(1)) {
            return Err(Fault::Request("Only one answer per request: n must be 1."));
        }
        let asked = match given("max_completion_tokens").or(given("max_tokens")) {
            None => None,
            Some(v) => match v.as_u64() {
                Some(n) if n > 0 => Some(n),
                _ => return Err(Fault::Request("max_tokens must be a whole number above 0.")),
            },
        };
        // Other tools run at the source and have their own price.
        let function = |t: &Value| t["type"] == "function";
        if given("tools").is_some_and(|t| !t.as_array().is_some_and(|t| t.iter().all(function))) {
            return Err(Fault::Request("Only tools of type function are supported."));
        }

        if m.reasoning
            && given("reasoning_effort")
                .is_some_and(|e| !e.as_str().is_some_and(|e| m.takes_effort(e)))
        {
            return Err(Fault::Request(
                "reasoning_effort is not one of the levels of this model: see reasoning_efforts in GET /v1/models.",
            ));
        }
        let mut out: Map<String, Value> = PARAMETERS
            .iter()
            .filter(|p| m.reasoning || **p != "reasoning_effort")
            .filter_map(|p| Some((p.to_string(), given(p)?.clone())))
            .collect();
        let messages = match out.get_mut("messages") {
            Some(Value::Array(list)) if !list.is_empty() => list,
            _ => {
                return Err(Fault::Request(
                    "messages must be a list with at least one message.",
                ));
            }
        };
        for message in messages.iter_mut() {
            let message = message
                .as_object_mut()
                .ok_or(Fault::Request("Each message must be an object."))?;
            message.retain(|k, _| MESSAGE.contains(&k.as_str()));
            // Pictures and files cannot be priced yet: a later step.
            let text = |part: &Value| part["type"] == "text" && part["text"].is_string();
            let ok = match message.get("content") {
                None | Some(Value::Null | Value::String(_)) => true,
                Some(Value::Array(parts)) => parts.iter().all(text),
                _ => false,
            };
            if !ok {
                return Err(Fault::Request("Only text messages are supported."));
            }
        }
        // Roles and separators cost a few tokens per message.
        let extra = 4 * messages.len() as u64;
        let parts = |by| {
            extra
                + ["messages", "tools", "response_format"]
                    .iter()
                    .filter_map(|p| out.get(*p))
                    .map(|v| count(v, by))
                    .sum::<u64>()
        };
        let tools = out
            .get("tools")
            .and_then(Value::as_array)
            .map_or(0, |t| t.len() as u64);
        let more = BASE + if tools > 0 { TOOLS + TOOL * tools } else { 0 };
        let (input, usual) = (parts(most) + more, parts(quarters));
        Ok(Self {
            body: out,
            input,
            usual,
            asked,
        })
    }

    /// After it was sent: a long talk does not stay in memory while the answer runs.
    pub fn forget(&mut self) {
        self.body = Map::new();
    }

    fn body(&self, m: &Model, max_tokens: u64, stream: bool) -> Vec<u8> {
        let mut body = self.body.clone();
        body.insert("model".into(), json!(m.source_id));
        body.insert("max_tokens".into(), json!(max_tokens));
        body.insert("stream".into(), json!(stream));
        if stream {
            body.insert("stream_options".into(), json!({"include_usage": true}));
        }
        Value::Object(body).to_string().into_bytes()
    }
}

// ---- a request for pictures

/// The most pictures one request may ask for.
pub const MAX_PICTURES: u64 = 4;
/// The longest prompt for a picture, in characters.
pub const MAX_PROMPT: usize = 4_000;
/// How long the source may make pictures.
pub const PICTURE_WAIT: Duration = Duration::from_secs(60);

/// A checked request for pictures from a text, in the OpenAI format. Pictures in the
/// request (changing a picture) are not taken yet.
pub struct Pictures {
    prompt: String,
    pub n: u64,
    pub size: String,
}

impl Pictures {
    pub fn parse(m: &Model, body: &Value) -> Result<Self, Fault> {
        let body = body
            .as_object()
            .ok_or(Fault::Request("The request body must be a JSON object."))?;
        let given = |name: &str| body.get(name).filter(|v| !v.is_null());
        if ["image", "images", "mask"]
            .iter()
            .any(|f| given(f).is_some())
        {
            return Err(Fault::Request(
                "Pictures cannot be sent here: only a text prompt makes a new picture.",
            ));
        }
        let prompt = match given("prompt").and_then(Value::as_str).map(str::trim) {
            Some(p) if !p.is_empty() && p.chars().count() <= MAX_PROMPT => p.to_owned(),
            _ => {
                return Err(Fault::Request(
                    "prompt must be a text of 1 to 4000 characters.",
                ));
            }
        };
        let n = match given("n") {
            None => 1,
            Some(v) => match v.as_u64() {
                Some(n @ 1..=MAX_PICTURES) => n,
                _ => return Err(Fault::Request("n must be a whole number from 1 to 4.")),
            },
        };
        let size = match given("size") {
            None => m.default_size().to_owned(),
            Some(Value::String(s)) if s == "auto" => m.default_size().to_owned(),
            Some(Value::String(s)) if m.picture_price(s).is_some() => s.clone(),
            _ => {
                return Err(Fault::Request(
                    "This size is not offered for this model. See GET /v1/models.",
                ));
            }
        };
        if given("response_format").is_some_and(|f| f != "b64_json") {
            return Err(Fault::Request(
                "Pictures come only as b64_json: we keep no copy to link to.",
            ));
        }
        Ok(Self { prompt, n, size })
    }

    pub fn prompt(&self) -> &str {
        &self.prompt
    }
}

/// One picture as it came, with its type.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    /// `image/png`, `image/jpeg` or `image/webp`.
    pub mime: &'static str,
}

impl Picture {
    pub fn base64(&self) -> String {
        BASE64.encode(&self.bytes)
    }

    /// Only bytes that are a picture of a type browsers show.
    fn new(bytes: Vec<u8>) -> Option<Self> {
        let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            "image/jpeg"
        } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
            "image/webp"
        } else {
            return None;
        };
        Some(Self { bytes, mime })
    }
}

// ---- the client

#[derive(Clone, Copy)]
pub struct Timeouts {
    pub connect: Duration,
    /// Longest silence before or inside a stream.
    pub silence: Duration,
    /// For the whole answer. An answer without streaming has only this one,
    /// because it is silent until it is ready.
    pub total: Duration,
    /// How often a waiting reader gets a sign of life.
    pub beat: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(10),
            silence: Duration::from_secs(120),
            total: Duration::from_secs(900),
            beat: Duration::from_secs(5),
        }
    }
}

pub struct Upstream {
    client: web::Client,
    url: Uri,
    pictures: Uri,
    key: HeaderValue,
    /// Another key for the closed models, when the owner gave one.
    closed_key: Option<HeaderValue>,
    timeouts: Timeouts,
}

fn bearer(key: &str) -> Result<HeaderValue, String> {
    let key = key.trim();
    let mut key = match HeaderValue::from_str(&format!("Bearer {key}")) {
        Ok(v) if !key.is_empty() => v,
        _ => return Err("the key is empty or has characters a key cannot have".into()),
    };
    key.set_sensitive(true);
    Ok(key)
}

impl Upstream {
    /// `base` is the address before `/chat/completions`.
    /// Errors do not repeat the address or the key: they go to the log.
    pub fn new(base: &str, key: &str, timeouts: Timeouts) -> Result<Self, String> {
        let base = base.trim().trim_end_matches('/');
        let url = web::address(&format!("{base}/chat/completions"))?;
        let pictures = web::address(&format!("{base}/images/generations"))?;
        let key = bearer(key)?;

        let client = web::client(timeouts.connect)?;
        Ok(Self {
            client,
            url,
            pictures,
            key,
            closed_key: None,
            timeouts,
        })
    }

    /// Every request for a closed model then carries this key; the rest keep the main one.
    pub fn with_closed_key(mut self, key: &str) -> Result<Self, String> {
        self.closed_key = Some(bearer(key)?);
        Ok(self)
    }

    fn key_for(&self, m: &Model) -> HeaderValue {
        match (&m.closed, &self.closed_key) {
            (Some(_), Some(key)) => key.clone(),
            _ => self.key.clone(),
        }
    }

    pub fn timeouts(&self) -> Timeouts {
        self.timeouts
    }

    /// The whole answer at once.
    pub async fn complete(
        &self,
        m: &Model,
        r: &Request,
        max_tokens: u64,
    ) -> Result<(Value, Usage), Fault> {
        let work = async {
            let body = self.send(m, r, max_tokens, false).await?;
            read(body, MAX_ANSWER)
                .await
                .ok_or_else(|| fail("the answer broke off", Fault::Broken))
        };
        let raw = timeout(self.timeouts.total, work)
            .await
            .unwrap_or_else(|_| Err(fail("no answer in time", Fault::Unavailable)))?;
        let raw: Value = serde_json::from_slice(&raw)
            .map_err(|_| fail("the answer is not JSON", Fault::Broken))?;
        if !raw["error"].is_null() {
            return Err(refused(None, &raw));
        }
        let choice = &raw["choices"][0];
        let mut tools = HashMap::new();
        let (mut message, written) = clean(&choice["message"], &mut tools, false);
        let reported = usage(&raw["usage"], written);
        if choice["finish_reason"] == "error" || written == 0 && reported.is_none() {
            return Err(fail("the answer is empty", Fault::Broken));
        }
        message.insert("role".into(), json!("assistant"));
        message.entry("content").or_insert(Value::Null);
        let used = reported.unwrap_or_else(|| counted(r, written));
        let answer = json!({
            "id": new_id("chatcmpl-"),
            "object": "chat.completion",
            "created": now(),
            "model": m.id,
            "choices": [{"index": 0, "message": message, "finish_reason": finish(&choice["finish_reason"], true)}],
            "usage": describe(&used),
        });
        Ok((answer, used))
    }

    /// An answer in pieces. Dropping the `Stream` ends the request.
    pub async fn stream(&self, m: &Model, r: &Request, max_tokens: u64) -> Result<Stream, Fault> {
        let deadline = Instant::now() + self.timeouts.total;
        let body = timeout(self.timeouts.silence, self.send(m, r, max_tokens, true))
            .await
            .unwrap_or_else(|_| Err(fail("no answer in time", Fault::Unavailable)))?;
        Ok(Stream {
            body: Some(body),
            silence: self.timeouts.silence,
            deadline,
            heard: Instant::now(),
            buffer: Vec::new(),
            read: 0,
            id: new_id("chatcmpl-"),
            created: now(),
            model: m.id.clone(),
            tools: HashMap::new(),
            written: 0,
            reported: Value::Null,
            finished: false,
            whole: false,
            counted: counted(r, 0),
        })
    }

    async fn send(
        &self,
        m: &Model,
        r: &Request,
        max_tokens: u64,
        stream: bool,
    ) -> Result<Body, Fault> {
        let answer = self
            .post(m, &self.url, r.body(m, max_tokens, stream), stream)
            .await;
        if answer.is_err() {
            // Our own model id, so that a refusal can be tied to a model (2026-12-23).
            eprintln!("model source: the refused request was for {}", m.id);
        }
        answer
    }

    /// Pictures from a text: those that came, at least one. They are as many as asked
    /// or fewer; the caller pays only for these.
    pub async fn pictures(&self, m: &Model, r: &Pictures) -> Result<Vec<Picture>, Fault> {
        let wait = self.timeouts.total.min(PICTURE_WAIT);
        let deadline = Instant::now() + wait;
        let body = json!({
            "model": m.source_id,
            "prompt": r.prompt,
            "n": r.n,
            "size": m.source_size(&r.size),
            "response_format": "b64_json",
        });
        let work = async {
            let body = self
                .post(m, &self.pictures, body.to_string().into_bytes(), false)
                .await?;
            read(body, MAX_ANSWER)
                .await
                .ok_or_else(|| fail("the pictures broke off", Fault::Broken))
        };
        let raw = timeout_at(deadline, work)
            .await
            .unwrap_or_else(|_| Err(fail("no pictures in time", Fault::Unavailable)))?;
        let raw: Value = serde_json::from_slice(&raw)
            .map_err(|_| fail("the answer is not JSON", Fault::Broken))?;
        if !raw["error"].is_null() {
            return Err(refused(None, &raw));
        }
        let mut out = Vec::new();
        for item in raw["data"]
            .as_array()
            .into_iter()
            .flatten()
            .take(r.n as usize)
        {
            let (how, bytes) = if let Some(b64) = item["b64_json"].as_str() {
                // Some sources send a data address: `data:image/png;base64,...`.
                let b64 = b64.trim();
                let b64 = b64.split_once(";base64,").map_or(b64, |(_, rest)| rest);
                ("b64", BASE64.decode(b64).ok())
            } else if let Some(link) = item["url"].as_str() {
                (
                    "url",
                    timeout_at(deadline, self.load(link)).await.ok().flatten(),
                )
            } else {
                ("none", None)
            };
            // What is logged says what came, never the picture itself: the way it came, its
            // size, its first bytes, the names in the item.
            let seen = format!(
                "{how}, {} bytes, starts {:02x?}, fields {:?}",
                bytes.as_ref().map_or(0, Vec::len),
                bytes.as_deref().map_or(&[][..], |b| &b[..b.len().min(8)]),
                item.as_object().map(|o| o.keys().collect::<Vec<_>>()),
            );
            match bytes.and_then(Picture::new) {
                Some(p) => out.push(p),
                None => {
                    eprintln!("model source: a picture could not be read: {seen}");
                    let _ = fail("a picture could not be read", Fault::Broken);
                }
            }
        }
        if out.is_empty() {
            return Err(fail("no picture in the answer", Fault::Broken));
        }
        Ok(out)
    }

    /// A picture behind a link of the source. Without our key: the link is enough.
    async fn load(&self, link: &str) -> Option<Vec<u8>> {
        let url = web::file_address(link).ok()?;
        let request = HttpRequest::builder()
            .method(Method::GET)
            .uri(url)
            .body(Full::default())
            .ok()?;
        let answer = self.client.request(request).await.ok()?;
        if answer.status() != StatusCode::OK {
            eprintln!(
                "model source: a picture link answered {}",
                answer.status().as_u16()
            );
            return None;
        }
        read(Body::new(answer.into_body()), MAX_ANSWER)
            .await
            .map(|b| b.to_vec())
    }

    async fn post(&self, m: &Model, url: &Uri, body: Vec<u8>, stream: bool) -> Result<Body, Fault> {
        let request = HttpRequest::builder()
            .method(Method::POST)
            .uri(url.clone())
            .header(header::AUTHORIZATION, self.key_for(m))
            .header(header::CONTENT_TYPE, "application/json")
            .header(
                header::ACCEPT,
                if stream {
                    "text/event-stream"
                } else {
                    "application/json"
                },
            )
            .body(Full::from(body))
            .expect("all parts were checked");
        // The error's own text may hold the address.
        let answer: Response<_> = self
            .client
            .request(request)
            .await
            .map_err(|_| fail("no connection", Fault::Unavailable))?;
        let (status, body) = (answer.status(), Body::new(answer.into_body()));
        if status == StatusCode::OK {
            return Ok(body);
        }
        let raw = timeout(self.timeouts.connect, read(body, 64 << 10))
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        Err(refused(
            Some(status),
            &serde_json::from_slice(&raw).unwrap_or_default(),
        ))
    }
}

/// `what` goes to the log: never a text from the source, which may name it.
fn fail(what: &str, fault: Fault) -> Fault {
    eprintln!("model source: {what}");
    fault
}

fn refused(status: Option<StatusCode>, raw: &Value) -> Fault {
    let error = &raw["error"];
    let code = status
        .map(|s| s.as_u16().into())
        .or(error["code"].as_u64())
        .unwrap_or(500);
    let message = error["message"].as_str().unwrap_or("").to_lowercase();
    if error["code"] == "context_length_exceeded"
        || matches!(code, 400 | 413 | 422)
            && (message.contains("context length") || message.contains("maximum context"))
    {
        return Fault::ContextTooLong;
    }
    let rules = |v: &Value| {
        v.as_str().is_some_and(|s| {
            ["content_policy", "content_filter", "moderation"]
                .iter()
                .any(|r| s.contains(r))
        })
    };
    if rules(&error["code"]) || rules(&error["type"]) {
        return Fault::Content;
    }
    let fault = match code {
        400 | 413 | 422 => {
            Fault::Request("The model does not accept this request. Check its parameters.")
        }
        // Our key, our balance, our model list or our rate: nothing the user can repair.
        300..=499 | 502..=504 | 529 => Fault::Unavailable,
        _ => Fault::Broken,
    };
    // The source's short machine words (never its message), to tell causes apart.
    let word = |v: &Value| {
        v.as_str()
            .filter(|w| w.len() <= 40 && w.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
            .map(str::to_owned)
    };
    let hint = word(&error["code"])
        .or_else(|| word(&error["type"]))
        .map(|w| format!(" ({w})"))
        .unwrap_or_default();
    fail(&format!("error {code}{hint}"), fault)
}

// ---- the answer

pub struct Stream {
    /// None after the end.
    body: Option<Body>,
    silence: Duration,
    deadline: Instant,
    /// When the last piece came.
    heard: Instant,
    buffer: Vec<u8>,
    read: usize,
    id: String,
    created: u64,
    model: String,
    /// Our ids of the tool calls, by their number in the answer.
    tools: HashMap<u64, String>,
    /// Quarters of tokens passed on so far.
    written: u64,
    /// Numbers from the source, as they came.
    reported: Value,
    finished: bool,
    whole: bool,
    counted: Usage,
}

impl Stream {
    /// The next `chat.completion.chunk`. The last one carries `usage`; then comes None.
    /// After a fault comes None too. A caller may stop waiting and ask again: nothing is lost.
    pub async fn next(&mut self) -> Result<Option<Value>, Fault> {
        loop {
            // A slow reader gets no more time than others.
            if self.body.is_some() && Instant::now() > self.deadline {
                return Err(self.stop("the answer takes too long", Fault::Unavailable));
            }
            while let Some(end) = self.buffer.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.buffer.drain(..=end).collect();
                if let Some(answer) = self.line(&line) {
                    return answer.map(Some);
                }
            }
            let Some(body) = &mut self.body else {
                return Ok(None);
            };
            let until = self.deadline.min(self.heard + self.silence);
            match timeout_at(until, body.frame()).await {
                Err(_) => return Err(self.stop("the stream went silent", Fault::Unavailable)),
                Ok(Some(Err(_))) => return Err(self.stop("the stream broke off", Fault::Broken)),
                Ok(Some(Ok(frame))) => {
                    self.heard = Instant::now();
                    if let Some(data) = frame.data_ref() {
                        self.read += data.len();
                        self.buffer.extend_from_slice(data);
                    }
                    if self.read > MAX_ANSWER
                        || self.buffer.len() > MAX_LINE && !self.buffer.contains(&b'\n')
                    {
                        return Err(self.stop("the stream is too long", Fault::Broken));
                    }
                }
                Ok(None) => {
                    let rest = std::mem::take(&mut self.buffer);
                    if let Some(answer) = self.line(&rest) {
                        return answer.map(Some);
                    }
                    return self.end(self.finished).map(Some);
                }
            }
        }
    }

    /// The source said the answer is whole, with its own numbers.
    pub fn whole(&self) -> bool {
        self.whole
    }

    /// What to charge for, also when the stream was cut or dropped in the middle.
    /// None: nothing was received, nothing is charged.
    pub fn used(&self) -> Option<Usage> {
        if self.whole {
            Some(usage(&self.reported, self.written).unwrap_or(self.so_far()))
        } else {
            (self.written > 0).then(|| self.so_far())
        }
    }

    /// The prompt and the answer up to now, by our own count. A reader who leaves pays
    /// for this even before the first word: the model has read the prompt by then.
    pub fn so_far(&self) -> Usage {
        Usage {
            output: self.written.div_ceil(4),
            ..self.counted
        }
    }

    /// None: nothing to pass on.
    fn line(&mut self, line: &[u8]) -> Option<Result<Value, Fault>> {
        // Other lines are comments, event names and blanks.
        let data = line.strip_prefix(b"data:")?.trim_ascii();
        if data == b"[DONE]" {
            return Some(self.end(true));
        }
        if data.is_empty() {
            return None;
        }
        let Ok(raw) = serde_json::from_slice::<Value>(data) else {
            return Some(Err(
                self.stop("a piece of the stream is not JSON", Fault::Broken)
            ));
        };
        let choice = &raw["choices"][0];
        if !raw["error"].is_null() || choice["finish_reason"] == "error" {
            let fault = refused(None, &raw);
            return Some(Err(self.stop("an error inside the stream", fault)));
        }
        if raw["usage"].is_object() {
            self.reported = raw["usage"].clone();
        }
        let (delta, written) = clean(&choice["delta"], &mut self.tools, true);
        let finish = finish(&choice["finish_reason"], false);
        self.written += written;
        self.finished |= !finish.is_null();
        if delta.is_empty() && finish.is_null() {
            return None;
        }
        Some(Ok(self.chunk(
            json!([{"index": 0, "delta": delta, "finish_reason": finish}]),
            Value::Null,
        )))
    }

    fn chunk(&self, choices: Value, usage: Value) -> Value {
        json!({
            "id": self.id, "object": "chat.completion.chunk", "created": self.created, "model": self.model,
            "choices": choices, "usage": usage,
        })
    }

    fn end(&mut self, whole: bool) -> Result<Value, Fault> {
        if !whole {
            return Err(self.stop("the stream ended too early", Fault::Broken));
        }
        if self.written == 0 && usage(&self.reported, 0).is_none() {
            return Err(self.stop("the answer is empty", Fault::Broken));
        }
        self.close();
        self.whole = true;
        let used = self.used().expect("the answer is whole");
        Ok(self.chunk(json!([]), describe(&used)))
    }

    fn stop(&mut self, what: &str, fault: Fault) -> Fault {
        self.close();
        fail(what, if self.written > 0 { Fault::Cut } else { fault })
    }

    fn close(&mut self) {
        self.body = None;
        self.buffer.clear();
    }
}

/// Only the fields we know, with our own ids. Returns also the length of the texts
/// in quarters of tokens.
fn clean(raw: &Value, tools: &mut HashMap<u64, String>, stream: bool) -> (Map<String, Value>, u64) {
    let (mut out, mut written) = (Map::new(), 0);
    let mut text = |v: &Value| {
        v.as_str().map(|s| {
            written += quarters(s);
            json!(s)
        })
    };
    if raw["role"].is_string() {
        out.insert("role".into(), json!("assistant"));
    }
    for (name, value) in [
        ("content", &raw["content"]),
        // The same thing has two names in the wild.
        (
            "reasoning_content",
            if raw["reasoning_content"].is_string() {
                &raw["reasoning_content"]
            } else {
                &raw["reasoning"]
            },
        ),
        ("refusal", &raw["refusal"]),
    ] {
        if let Some(v) = text(value) {
            out.insert(name.into(), v);
        }
    }
    let mut calls = Vec::new();
    for (n, call) in raw["tool_calls"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let index = call["index"].as_u64().unwrap_or(n as u64);
        let (mut function, mut clean) = (Map::new(), Map::new());
        for name in ["name", "arguments"] {
            if let Some(v) = text(&call["function"][name]) {
                function.insert(name.into(), v);
            }
        }
        if stream {
            clean.insert("index".into(), json!(index));
        }
        if !stream || call["id"].as_str().is_some_and(|id| !id.is_empty()) {
            let id = tools
                .entry(if stream { index } else { n as u64 })
                .or_insert_with(|| new_id("call_"));
            clean.insert("id".into(), json!(id));
            clean.insert("type".into(), json!("function"));
        }
        clean.insert("function".into(), function.into());
        calls.push(Value::Object(clean));
    }
    if !calls.is_empty() {
        out.insert("tool_calls".into(), calls.into());
    }
    (out, written)
}

fn finish(raw: &Value, whole: bool) -> Value {
    match raw.as_str() {
        Some(known @ ("stop" | "length" | "tool_calls" | "content_filter")) => json!(known),
        None if !whole => Value::Null,
        _ => json!("stop"),
    }
}

/// None when the numbers are missing or cannot be true.
fn usage(raw: &Value, written: u64) -> Option<Usage> {
    let (input, output) = (
        raw["prompt_tokens"].as_u64()?,
        raw["completion_tokens"].as_u64()?,
    );
    let cached = raw["prompt_tokens_details"]["cached_tokens"]
        .as_u64()
        .unwrap_or(0)
        .min(input);
    (input > 0 && (output > 0 || written == 0)).then_some(Usage {
        input,
        cached,
        output,
        counted_here: false,
    })
}

fn counted(r: &Request, written: u64) -> Usage {
    Usage {
        input: r.usual,
        cached: 0,
        output: written.div_ceil(4),
        counted_here: true,
    }
}

fn describe(u: &Usage) -> Value {
    json!({
        "prompt_tokens": u.input,
        "completion_tokens": u.output,
        "total_tokens": u.input.saturating_add(u.output),
        "prompt_tokens_details": {"cached_tokens": u.cached},
    })
}

fn new_id(prefix: &str) -> String {
    format!("{prefix}{}", hex::encode(random::<16>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_purse_is_believed_only_while_the_word_is_fresh() {
        let word = |cents: u64| json!({"source": {"at": 1000, "cents": cents}});
        assert!(is_empty(&word(299), 1000) && is_empty(&word(0), 1000 + STATE_FRESH));
        for (word, now) in [
            (word(300), 1000),
            (word(0), 1001 + STATE_FRESH),
            (json!({"source": null}), 1000),
            (json!(1), 1000),
        ] {
            assert!(!is_empty(&word, now), "{word}");
        }
    }
}
