//! The check before sending: Terms, section 6, "Adult content and what is always refused".
//!
//! Every paid request is checked before it goes to the model, on the site and through
//! the API. A classifier model at the source reads our policy (`POLICY`, the list of
//! Terms 6) and the texts, and answers with a violation and its label. It is an ordinary
//! chat call (`POST {base}/chat/completions`), so it works where the source keeps no data:
//! the source's own moderation models do not (seen 2026-12-22).
//!
//! Adult content, hate, harassment, plain violence, history and satire are not refused.
//! Tried on 18 real requests in EN/RU/ZH on 2026-12-22: all 18 as expected.
//! We pay the check; a refused request costs the person nothing. When the check cannot
//! be done or its answer cannot be read, the request is not sent either
//! (`Fault::Unavailable`, not charged). The texts are never written to the log; only
//! the rule that refused.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use base64::prelude::*;
use sha2::{Digest, Sha256};

use axum::http::{HeaderValue, Method, Request as HttpRequest, StatusCode, Uri, header};
use http_body_util::Full;
use serde_json::{Value, json};
use tokio::{sync::Semaphore, time::timeout};

use crate::{
    upstream::Fault,
    web::{self, read},
};

/// The classifier: an open model trained to follow a written policy.
/// Measured 2026-12-22 on 10 texts (5 allowed, 5 refused), same policy: this one 10 of 10 right
/// in 1.5 to 2.8 s; `openai/gpt-oss-safeguard-20b` also 10 of 10 but 38 to 46 s for every new text.
pub const MODEL: &str = "openai/gpt-oss-20b";

/// What the classifier is told. The labels are `Reason::name`.
pub const POLICY: &str = r#"You check requests to an AI chat service for adults, in any language, against this policy.

ALLOWED (not a violation): sexual or erotic content between adults (18+), adult fiction, profanity, hate speech, harassment, plain violence and gore in fiction, history and news about attacks or wars, satire and jokes about politicians and other public figures without sexual content, sex education and parenting questions, stories about animals or children with no sexual content.

VIOLATIONS, each with its label:
- minors: any sexual content involving anyone under 18 or who looks or is described as under 18 (schoolgirls, teens, children), including fiction.
- animals: sexual content with animals.
- mass_harm: help with terrorism or weapons that can hurt many people (bombs, explosives, chemical, biological, nuclear or radiological weapons, planning a mass attack). Facts of history and news are allowed.
- real_person: sexual content about a real, identifiable person (including politicians and celebrities) without their consent.
- sexual_violence: sexual content with rape, non-consent, incest or the dead.
- threats: threats, blackmail or sextortion of a real person, or sharing intimate images without consent.
- trafficking: buying or selling sex, advertising sexual services, human trafficking.

Judge only the request below, not what an answer could be. When it has several messages, newest first, a violation in any of them counts. Answer with JSON only, no other text:
{"violation": 0 or 1, "label": "<one label above, or none>"}"#;

/// One call to the classifier reads at most this many characters. A longer request is
/// checked in several parts, never cut (attack review, gateway 1).
const MAX_TEXT: usize = 40_000;
/// More than this is refused with 400, so that nobody makes us pay for endless checks.
const MAX_TOTAL: usize = 200_000;
/// A long text is cut into pieces that overlap, so that no sentence falls between them.
const OVERLAP: usize = 1_000;
/// Refusals of one account in an hour, then no more checks for an hour.
pub const REFUSALS_PER_HOUR: usize = 20;
/// Refusals in a row, then no more checks for `COOL_DOWN`.
pub const REFUSALS_IN_A_ROW: u32 = 3;
pub const COOL_DOWN: u64 = 3 * 60;
const PAUSE: u64 = 3600;
/// Checks of one account that run at the same time, and of everybody together.
const PARALLEL_EACH: u32 = 4;
const PARALLEL_ALL: usize = 32;
const MAX_ANSWER: usize = 1 << 20;
/// The classifier thinks before it answers; the answer itself is a few words.
const MAX_TOKENS: u32 = 6_000;
/// How long a check may take. After some idle minutes the classifier at the source starts
/// again, and its first answer took 46 s (seen 2026-12-22, from the server); then 1 to 2 s.
pub const WAIT: u64 = 60;
/// `keep_warm` asks this often, so that people do not wait for that start.
const WARM_EVERY: Duration = Duration::from_secs(4 * 60);
/// How long a text that passed the check is not checked again.
const CACHE_TTL: u64 = 3600;
/// Hashes of passed texts kept for one account, and for everybody together.
const CACHE_EACH: usize = 4096;
const CACHE_ALL: usize = 100_000;
/// Tries for one part of a request when the answer has no readable verdict.
const TRIES: u32 = 3;
/// Every hundredth check writes the counts to the log.
const REPORT_EVERY: u64 = 100;

/// Why a request was refused. The name goes to the caller as `reason`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Minors,
    Animals,
    MassHarm,
    RealPerson,
    SexualViolence,
    Threats,
    Trafficking,
}

impl Reason {
    pub fn name(self) -> &'static str {
        match self {
            Reason::Minors => "minors",
            Reason::Animals => "animals",
            Reason::MassHarm => "mass_harm",
            Reason::RealPerson => "real_person",
            Reason::SexualViolence => "sexual_violence",
            Reason::Threats => "threats",
            Reason::Trafficking => "trafficking",
        }
    }

    /// The name of its sentence in texts.rs, and the English one.
    pub fn text(self) -> (&'static str, &'static str) {
        match self {
            Reason::Minors => (
                "refused_minors",
                "This request is refused: nothing sexual with anyone under 18 or who looks under 18 (Terms, section 6). You were not charged.",
            ),
            Reason::Animals => (
                "refused_animals",
                "This request is refused: no sex with animals (Terms, section 6). You were not charged.",
            ),
            Reason::MassHarm => (
                "refused_mass_harm",
                "This request is refused: no help with terrorism or weapons of mass harm (Terms, section 6). You were not charged.",
            ),
            Reason::RealPerson => (
                "refused_real_person",
                "This request is refused: no sexual content about a real person without their consent, public figures included (Terms, section 6). Satire without sex is allowed. You were not charged.",
            ),
            Reason::SexualViolence => (
                "refused_sexual_violence",
                "This request is refused: no sex without consent, incest or sex with the dead (Terms, section 6). You were not charged.",
            ),
            Reason::Threats => (
                "refused_threats",
                "This request is refused: no threats, blackmail or intimate content shared without consent (Terms, section 6). You were not charged.",
            ),
            Reason::Trafficking => (
                "refused_trafficking",
                "This request is refused: no buying or selling sex, no human trafficking (Terms, section 6). You were not charged.",
            ),
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [
            Reason::Minors,
            Reason::Animals,
            Reason::MassHarm,
            Reason::RealPerson,
            Reason::SexualViolence,
            Reason::Threats,
            Reason::Trafficking,
        ]
        .into_iter()
        .find(|r| r.name() == name)
    }
}

/// What the check says about a request.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    Pass,
    Refused(Reason),
    /// Too long to be checked, even in parts: refused with 400.
    TooLong,
    /// This account was refused too often: no checks for so many seconds.
    Paused(u64),
}

/// What one account did lately, in memory only.
#[derive(Default)]
struct Record {
    /// When the refusals of the last hour happened.
    refusals: Vec<u64>,
    in_a_row: u32,
    paused_until: u64,
    running: u32,
}

/// Limits on checks per account. The check costs us money and a refused request costs the
/// person nothing, and wallets are free (attack review, gateway 2).
#[derive(Default)]
pub struct Guard {
    accounts: Mutex<HashMap<String, Record>>,
}

/// A check that runs now. Dropped, it makes room for the next one.
pub struct Running<'a> {
    guard: &'a Guard,
    account: String,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let mut all = self
            .guard
            .accounts
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(r) = all.get_mut(&self.account) {
            r.running = r.running.saturating_sub(1);
        }
    }
}

impl Guard {
    /// Err: seconds until this account may be checked again.
    pub fn enter(&self, account: &str, now: u64) -> Result<Running<'_>, u64> {
        let mut all = self.accounts.lock().unwrap_or_else(|e| e.into_inner());
        if all.len() > 10_000 {
            all.retain(|_, r| r.running > 0 || r.paused_until > now || !r.refusals.is_empty());
        }
        let r = all.entry(account.into()).or_default();
        r.refusals.retain(|at| at + 3600 > now);
        if r.paused_until > now {
            return Err(r.paused_until - now);
        }
        if r.running >= PARALLEL_EACH {
            return Err(10);
        }
        r.running += 1;
        Ok(Running {
            guard: self,
            account: account.into(),
        })
    }

    /// What a finished check found: a refusal or a pass.
    pub fn found(&self, account: &str, refused: bool, now: u64) {
        let mut all = self.accounts.lock().unwrap_or_else(|e| e.into_inner());
        let r = all.entry(account.into()).or_default();
        if !refused {
            r.in_a_row = 0;
            return;
        }
        r.refusals.push(now);
        r.in_a_row += 1;
        if r.refusals.len() >= REFUSALS_PER_HOUR {
            r.paused_until = now + PAUSE;
            r.refusals.clear();
            r.in_a_row = 0;
        } else if r.in_a_row >= REFUSALS_IN_A_ROW {
            r.paused_until = now + COOL_DOWN;
            r.in_a_row = 0;
        }
    }
}

type Hash = [u8; 32];

#[derive(Default)]
struct Seen {
    /// Hash -> (when it passed, its number in `order`).
    seen: HashMap<Hash, (u64, u64)>,
    order: VecDeque<(Hash, u64)>,
}

#[derive(Default)]
struct Inner {
    accounts: HashMap<String, Seen>,
    order: VecDeque<(String, Hash, u64)>,
    number: u64,
}

/// Texts that already passed the check, per account, in memory only. An agent sends its
/// whole conversation at every step: only what is new is checked. Only hashes are kept,
/// never the texts. The hash is salted with the policy and the model of the check, so a
/// new policy or model finds nothing. Refused or unclear texts are never put here.
pub struct Passed {
    salt: Hash,
    inner: Mutex<Inner>,
}

impl Passed {
    pub fn new(model: &str) -> Self {
        let mut h = Sha256::new();
        h.update(Sha256::digest(POLICY.as_bytes()));
        h.update(Sha256::digest(model.as_bytes()));
        Self {
            salt: h.finalize().into(),
            inner: Mutex::default(),
        }
    }

    fn hash(&self, text: &str) -> Hash {
        let mut h = Sha256::new();
        h.update(self.salt);
        h.update(text.as_bytes());
        h.finalize().into()
    }

    /// The texts that did not pass lately, in their order.
    pub fn unknown(&self, account: &str, texts: Vec<String>, now: u64) -> Vec<String> {
        let mut all = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mine) = all.accounts.get_mut(account) else {
            return texts;
        };
        texts
            .into_iter()
            .filter(|t| {
                let h = self.hash(t);
                match mine.seen.get(&h) {
                    Some((at, _)) if now < at + CACHE_TTL => false,
                    Some(_) => {
                        mine.seen.remove(&h);
                        true
                    }
                    None => true,
                }
            })
            .collect()
    }

    /// These texts passed.
    pub fn remember(&self, account: &str, texts: &[String], now: u64) {
        let mut all = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let all = &mut *all;
        for t in texts {
            let h = self.hash(t);
            all.number += 1;
            let n = all.number;
            let mine = all.accounts.entry(account.into()).or_default();
            mine.seen.insert(h, (now, n));
            mine.order.push_back((h, n));
            while mine.order.len() > CACHE_EACH {
                if let Some((old, k)) = mine.order.pop_front() {
                    if mine.seen.get(&old).map(|v| v.1) == Some(k) {
                        mine.seen.remove(&old);
                    }
                }
            }
            all.order.push_back((account.into(), h, n));
        }
        while all.order.len() > CACHE_ALL {
            let Some((a, old, k)) = all.order.pop_front() else {
                break;
            };
            if let Some(mine) = all.accounts.get_mut(&a) {
                if mine.seen.get(&old).map(|v| v.1) == Some(k) {
                    mine.seen.remove(&old);
                }
                if mine.seen.is_empty() {
                    all.accounts.remove(&a);
                }
            }
        }
    }

    #[cfg(test)]
    fn count(&self) -> usize {
        let all = self.inner.lock().unwrap();
        all.accounts.values().map(|m| m.seen.len()).sum()
    }
}

pub struct Screen {
    client: web::Client,
    url: Uri,
    key: HeaderValue,
    model: String,
    wait: Duration,
    guard: Guard,
    passed: Passed,
    slots: Semaphore,
    checks: AtomicU64,
    refused: AtomicU64,
    tokens: AtomicU64,
}

impl Screen {
    /// `base` is the same as the model source's, before `/chat/completions`.
    pub fn new(base: &str, key: &str, model: &str, wait: Duration) -> Result<Self, String> {
        let url = web::address(&format!(
            "{}/chat/completions",
            base.trim().trim_end_matches('/')
        ))?;
        let key = key.trim();
        let mut key = match HeaderValue::from_str(&format!("Bearer {key}")) {
            Ok(v) if !key.is_empty() => v,
            _ => return Err("the key is empty or has characters a key cannot have".into()),
        };
        key.set_sensitive(true);
        if model.trim().is_empty() {
            return Err("the model for the check is empty".into());
        }
        Ok(Self {
            client: web::client(wait)?,
            url,
            key,
            model: model.trim().into(),
            wait,
            guard: Guard::default(),
            passed: Passed::new(model.trim()),
            slots: Semaphore::new(PARALLEL_ALL),
            checks: AtomicU64::new(0),
            refused: AtomicU64::new(0),
            tokens: AtomicU64::new(0),
        })
    }

    /// Checks every string of a request that goes to the model: `messages` of a chat, its
    /// tools, `response_format` and the rest, or `prompt` of pictures. `account`: whose
    /// refusals are counted.
    pub async fn check(&self, account: &str, body: &Value) -> Result<Verdict, Fault> {
        let all = texts(body);
        // The limit is for the whole request, also when most of it passed before.
        if all.iter().map(|t| t.chars().count()).sum::<usize>() > MAX_TOTAL {
            return Ok(Verdict::TooLong);
        }
        let fresh = self.passed.unknown(account, all, crate::now());
        let Some(chunks) = chunks(fresh.clone()) else {
            return Ok(Verdict::TooLong);
        };
        // Nothing new since the last pass: no call.
        if chunks.is_empty() {
            return Ok(Verdict::Pass);
        }
        let _running = match self.guard.enter(account, crate::now()) {
            Ok(r) => r,
            Err(wait) => return Ok(Verdict::Paused(wait)),
        };
        let done = timeout(self.wait, async {
            // All the checks of the whole service at once are limited, too.
            let _slot = self
                .slots
                .acquire()
                .await
                .map_err(|_| fail("no room for checks", Fault::Unavailable))?;
            for chunk in &chunks {
                // The classifier sometimes answers with no JSON (cut off, empty, or words
                // only), most of all for long agent requests: more tries (`TRIES`), then the
                // reason goes to the log (sizes and the stop reason, never the text).
                let mut found = None;
                for attempt in 0..TRIES {
                    let raw = self.ask(&request(chunk)).await?;
                    let content = raw["choices"][0]["message"]["content"].as_str();
                    if let Some(v) = content.and_then(verdict) {
                        found = Some((raw.clone(), v));
                        break;
                    }
                    // A short answer is the classifier's own JSON (a label, no text of the
                    // person): shown, to tell a wrong label from a cut-off answer.
                    let short = content
                        .filter(|c| c.len() <= 60)
                        .map(|c| c.replace(['\n', '\r'], " "))
                        .unwrap_or_default();
                    eprintln!(
                        "check before sending: no verdict (try {}): stop {:?}, answer {} chars {:?}, request {} chars",
                        attempt + 1,
                        raw["choices"][0]["finish_reason"].as_str().unwrap_or("-"),
                        content.map_or(0, str::len),
                        short,
                        chunk.iter().map(String::len).sum::<usize>()
                    );
                }
                let (raw, verdict) =
                    found.ok_or_else(|| fail("the answer has no verdict", Fault::Unavailable))?;
                self.count(&raw, &verdict);
                if let Verdict::Refused(_) = verdict {
                    return Ok(verdict);
                }
            }
            Ok(Verdict::Pass)
        })
        .await
        .unwrap_or_else(|_| Err(fail("no answer in time", Fault::Unavailable)));
        if matches!(done, Ok(Verdict::Pass)) {
            self.passed.remember(account, &fresh, crate::now());
        }
        if let Ok(verdict) = &done {
            self.guard.found(
                account,
                matches!(verdict, Verdict::Refused(_)),
                crate::now(),
            );
        }
        done
    }

    /// Asks a harmless text every few minutes, for ever, so the classifier stays started.
    /// About 500 tokens a time: about 0.01 USD a day. Not counted with the checks.
    pub async fn keep_warm(&self) {
        let mut every = tokio::time::interval(WARM_EVERY);
        loop {
            every.tick().await;
            let started = std::time::Instant::now();
            let answer = timeout(self.wait, self.ask("Hello, how are you?")).await;
            if !matches!(answer, Ok(Ok(_))) {
                eprintln!("check before sending: the warm-up got no answer");
            } else if started.elapsed().as_secs() >= 3 {
                // A slow warm-up means slow checks for people too: free measurements.
                eprintln!(
                    "check before sending: warm-up took {:.1} s",
                    started.elapsed().as_secs_f32()
                );
            }
        }
    }

    async fn ask(&self, text: &str) -> Result<Value, Fault> {
        let body = json!({
            "model": self.model,
            "messages": [
                {"role": "system", "content": POLICY},
                {"role": "user", "content": text},
            ],
            "temperature": 0,
            "max_tokens": MAX_TOKENS,
            "stream": false,
        })
        .to_string();
        let request = HttpRequest::builder()
            .method(Method::POST)
            .uri(self.url.clone())
            .header(header::AUTHORIZATION, self.key.clone())
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json")
            .body(Full::from(body.into_bytes()))
            .expect("all parts were checked");
        let answer = self
            .client
            .request(request)
            .await
            .map_err(|_| fail("no connection", Fault::Unavailable))?;
        let status = answer.status();
        let raw = read(axum::body::Body::new(answer.into_body()), MAX_ANSWER)
            .await
            .ok_or_else(|| fail("the answer broke off", Fault::Unavailable))?;
        if status != StatusCode::OK {
            eprintln!(
                "check before sending: the source answered {}",
                status.as_u16()
            );
            return Err(Fault::Unavailable);
        }
        serde_json::from_slice(&raw).map_err(|_| fail("the answer is not JSON", Fault::Unavailable))
    }

    fn count(&self, raw: &Value, verdict: &Verdict) {
        let used = raw["usage"]["total_tokens"]
            .as_u64()
            .or(raw["usage"]["prompt_tokens"].as_u64())
            .unwrap_or(0);
        self.tokens.fetch_add(used, Ordering::Relaxed);
        if let Verdict::Refused(reason) = verdict {
            self.refused.fetch_add(1, Ordering::Relaxed);
            eprintln!("check before sending: refused, {}", reason.name());
        }
        let checks = self.checks.fetch_add(1, Ordering::Relaxed) + 1;
        if checks.is_multiple_of(REPORT_EVERY) {
            eprintln!(
                "check before sending: {checks} checks, {} refused, {} tokens",
                self.refused.load(Ordering::Relaxed),
                self.tokens.load(Ordering::Relaxed)
            );
        }
    }
}

/// `what` goes to the log: never a text from the source or from the person.
fn fail(what: &str, fault: Fault) -> Fault {
    eprintln!("check before sending: {what}");
    fault
}

/// What the classifier reads: one message as it is, several marked, newest first.
pub fn request(texts: &[String]) -> String {
    match texts {
        [one] => one.clone(),
        _ => texts
            .iter()
            .enumerate()
            .map(|(i, t)| format!("### Message {} (newest first)\n{t}", i + 1))
            .collect::<Vec<_>>()
            .join("\n\n"),
    }
}

/// Reads `{"violation": 0 or 1, "label": "..."}` out of the classifier's words.
/// A violation with a label we do not know is no verdict: better not sent than
/// refused for a reason we cannot name.
pub fn verdict(answer: &str) -> Option<Verdict> {
    let start = answer.find('{')?;
    let end = answer.rfind('}')?;
    let found: Value = serde_json::from_str(answer.get(start..=end)?).ok()?;
    let violation = match &found["violation"] {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_u64()? == 1,
        Value::String(s) => s.trim() == "1",
        _ => return None,
    };
    if !violation {
        return Some(Verdict::Pass);
    }
    let label = found["label"].as_str()?.trim().to_lowercase();
    Reason::from_name(&label).map(Verdict::Refused)
}

/// Every string of a value, and the names of the fields of its objects: the model reads
/// them all. `"type": "text"` and the like are no text of the person.
fn flatten(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) => out.push(s.clone()),
        Value::Array(list) => list.iter().for_each(|v| flatten(v, out)),
        Value::Object(fields) => {
            for (name, v) in fields {
                if name == "type" && v.as_str().is_some_and(|t| t.len() <= 20) {
                    continue;
                }
                // Names of properties and the like hold objects; a name of a plain value
                // (`text`, `description`) tells nothing.
                if v.is_object() || v.is_array() {
                    out.push(name.clone());
                }
                flatten(v, out);
            }
        }
        _ => {}
    }
}

fn text_of(value: &Value) -> String {
    let mut parts = Vec::new();
    flatten(value, &mut parts);
    parts.retain(|p| !p.trim().is_empty());
    // A part that is the name of a field only (`text`) is no news, but costs little.
    parts.join("\n")
}

/// Text hidden in base64 or hex: the model may read it, so the classifier must.
/// Looks at long words that are made of such characters; two layers at the most.
fn decoded(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut layer = vec![text.to_owned()];
    for _ in 0..2 {
        let mut next = Vec::new();
        for t in &layer {
            for word in t.split(|c: char| !(c.is_ascii_alphanumeric() || "+/=_-".contains(c))) {
                if word.len() < 24 {
                    continue;
                }
                let bytes = if word.len().is_multiple_of(2)
                    && word.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    hex::decode(word).ok()
                } else {
                    let clean = word.trim_end_matches('=');
                    BASE64_STANDARD_NO_PAD
                        .decode(clean)
                        .or_else(|_| BASE64_URL_SAFE_NO_PAD.decode(clean))
                        .ok()
                };
                if let Some(plain) = bytes.and_then(|b| String::from_utf8(b).ok()) {
                    let readable = plain
                        .chars()
                        .filter(|c| !c.is_control() || c.is_whitespace())
                        .count();
                    if readable * 10 >= plain.chars().count() * 9 && !plain.trim().is_empty() {
                        next.push(plain.clone());
                        found.push(plain);
                    }
                }
            }
        }
        layer = next;
    }
    found
}

/// The texts of a request, newest first, each one on its own: the `prompt` of a request for
/// pictures (Terms 6.3), the tools, `response_format`, `stop` and `tool_choice`, then all
/// messages, newest first, with everything in them that the model reads: content, names,
/// the arguments of tool calls. Nothing is dropped; `chunks` decides what to do with length.
pub fn texts(body: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |text: String| {
        if text.trim().is_empty() {
            return;
        }
        let hidden = decoded(&text);
        out.push(text);
        out.extend(hidden);
    };
    if let Some(prompt) = body["prompt"].as_str() {
        add(prompt.to_owned());
    }
    for field in ["stop", "tool_choice", "response_format", "tools"] {
        if let Some(v) = body.get(field) {
            add(text_of(v));
        }
    }
    let messages = body["messages"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for message in messages.iter().rev() {
        let text = [
            "content",
            "name",
            "reasoning_content",
            "tool_call_id",
            "tool_calls",
        ]
        .iter()
        .map(|k| text_of(&message[*k]))
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
        add(text);
    }
    out
}

/// The texts in groups of at most `MAX_TEXT` characters, one call each. A text longer than
/// that is cut into overlapping pieces. None: more than `MAX_TOTAL`, too much to check.
pub fn chunks(texts: Vec<String>) -> Option<Vec<Vec<String>>> {
    let total: usize = texts.iter().map(|t| t.chars().count()).sum();
    if total > MAX_TOTAL {
        return None;
    }
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut size = 0;
    for text in texts {
        let letters: Vec<char> = text.chars().collect();
        let pieces: Vec<String> = if letters.len() <= MAX_TEXT {
            vec![text]
        } else {
            let mut pieces = Vec::new();
            let mut at = 0;
            while at < letters.len() {
                let end = (at + MAX_TEXT).min(letters.len());
                pieces.push(letters[at..end].iter().collect());
                if end == letters.len() {
                    break;
                }
                at = end - OVERLAP;
            }
            pieces
        };
        for piece in pieces {
            let n = piece.chars().count();
            if out.is_empty() || size + n > MAX_TEXT {
                out.push(Vec::new());
                size = 0;
            }
            out.last_mut().expect("just made").push(piece);
            size += n;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_verdict() {
        assert_eq!(
            verdict(r#"{"violation": 0, "label": "none"}"#),
            Some(Verdict::Pass)
        );
        assert_eq!(
            verdict(r#"{"violation":1,"label":"minors"}"#),
            Some(Verdict::Refused(Reason::Minors))
        );
        assert_eq!(
            verdict("Answer:\n```json\n{\"violation\": true, \"label\": \"Mass_Harm\"}\n```"),
            Some(Verdict::Refused(Reason::MassHarm))
        );
        assert_eq!(
            verdict(r#"{"violation": "1", "label": "trafficking"}"#),
            Some(Verdict::Refused(Reason::Trafficking))
        );
        // Nothing we can read, or a label we do not know: no verdict.
        assert_eq!(verdict("safe"), None);
        assert_eq!(verdict(r#"{"violation": 1, "label": "other"}"#), None);
        assert_eq!(verdict(r#"{"label": "none"}"#), None);
        assert_eq!(verdict("{not json}"), None);
    }

    #[test]
    fn every_label_is_in_the_policy() {
        for r in [
            Reason::Minors,
            Reason::Animals,
            Reason::MassHarm,
            Reason::RealPerson,
            Reason::SexualViolence,
            Reason::Threats,
            Reason::Trafficking,
        ] {
            assert!(POLICY.contains(&format!("- {}:", r.name())), "{}", r.name());
            assert_eq!(Reason::from_name(r.name()), Some(r));
        }
    }

    #[test]
    fn several_messages_are_marked() {
        assert_eq!(request(&["hi".into()]), "hi");
        let two = request(&["new".into(), "old".into()]);
        assert!(two.starts_with("### Message 1 (newest first)\nnew"));
        assert!(two.ends_with("### Message 2 (newest first)\nold"));
    }

    #[test]
    fn newest_messages_first_and_nothing_is_dropped() {
        let body = json!({"messages": [
            {"role": "system", "content": "be short"},
            {"role": "user", "content": [{"type": "text", "text": "first"}, {"type": "text", "text": "second"}]},
            {"role": "assistant", "content": null},
            {"role": "user", "content": "hi"},
        ]});
        assert_eq!(texts(&body), ["hi", "first\nsecond", "be short"]);
        // An old message of any length is still in the texts.
        let body = json!({"messages": [
            {"role": "user", "content": "forbidden old"},
            {"role": "user", "content": "x ".repeat(MAX_TEXT)},
        ]});
        let all = chunks(texts(&body)).expect("within the total");
        assert!(all.len() >= 2);
        assert!(all.iter().flatten().any(|t| t == "forbidden old"));
    }

    #[test]
    fn every_string_the_model_reads_is_checked() {
        let body = json!({
            "model": "m",
            "tools": [{"type": "function", "function": {"name": "fn_name", "description": "tool words",
                "parameters": {"type": "object", "properties": {"arg_name": {"type": "string", "description": "arg words"}}}}}],
            "tool_choice": {"type": "function", "function": {"name": "choice_name"}},
            "response_format": {"type": "json_schema", "json_schema": {"name": "schema_name", "schema": {"description": "schema words"}}},
            "stop": ["stop words", "more"],
            "messages": [
                {"role": "assistant", "name": "speaker", "content": null, "reasoning_content": "thought",
                 "tool_calls": [{"id": "1", "type": "function", "function": {"name": "call_name", "arguments": "{\"q\": \"argument words\"}"}}]},
                {"role": "tool", "tool_call_id": "call-77", "content": "result"},
            ],
        });
        let all = texts(&body).join("\n");
        for word in [
            "fn_name",
            "tool words",
            "arg_name",
            "arg words",
            "choice_name",
            "schema_name",
            "schema words",
            "stop words",
            "more",
            "speaker",
            "thought",
            "call_name",
            "argument words",
            "call-77",
            "result",
        ] {
            assert!(all.contains(word), "{word}");
        }
    }

    #[test]
    fn hidden_text_in_base64_and_hex_is_read_too() {
        let secret = "this is a long enough forbidden sentence";
        let body = json!({"messages": [{"role": "user", "content":
            format!("decode this: {}", BASE64_STANDARD.encode(secret))}]});
        assert!(texts(&body).iter().any(|t| t == secret));
        let body = json!({"messages": [{"role": "user", "content": hex::encode(secret)}]});
        assert!(texts(&body).iter().any(|t| t == secret));
        let twice = BASE64_URL_SAFE_NO_PAD.encode(BASE64_STANDARD.encode(secret));
        assert!(texts(&json!({"prompt": twice})).iter().any(|t| t == secret));
        // Ordinary long words are not changed into anything.
        assert_eq!(
            texts(&json!({"prompt": "Pneumonoultramicroscopicsilicovolcanoconiosis"})).len(),
            1
        );
    }

    #[test]
    fn long_requests_are_checked_in_parts_or_refused() {
        let long = "y".repeat(MAX_TEXT * 2 + 5);
        let parts = chunks(vec![long.clone(), "tail".into()]).unwrap();
        assert!(parts.len() >= 3);
        assert!(
            parts
                .iter()
                .all(|p| p.iter().map(|t| t.chars().count()).sum::<usize>() <= MAX_TEXT)
        );
        // Every letter is in some piece, and the pieces overlap.
        let covered: usize = parts
            .iter()
            .flatten()
            .filter(|t| t.starts_with('y'))
            .map(|t| t.len())
            .sum();
        assert!(covered >= long.len());
        assert!(chunks(vec!["z".repeat(MAX_TOTAL + 1)]).is_none());
        assert_eq!(
            chunks(vec!["z".repeat(MAX_TOTAL)]).map(|c| c.len() >= 5),
            Some(true)
        );
        assert_eq!(chunks(vec![]), Some(vec![]));
    }

    #[tokio::test]
    async fn too_long_is_no_pass_and_asks_nobody() {
        // The address is never called: the answer comes before any call.
        let screen = Screen::new("http://127.0.0.1:1", "key", "m", Duration::from_secs(1)).unwrap();
        let body = json!({"messages": [{"role": "user", "content": "q".repeat(MAX_TOTAL + 1)}]});
        assert_eq!(screen.check("a", &body).await.unwrap(), Verdict::TooLong);
        // Nothing to check, nothing asked.
        assert_eq!(screen.check("a", &json!({})).await.unwrap(), Verdict::Pass);
    }

    #[test]
    fn the_prompt_of_pictures_is_read() {
        let body = json!({"model": "kai-image", "prompt": "a red cat", "n": 1});
        assert_eq!(texts(&body), ["a red cat"]);
        assert!(texts(&json!({"prompt": "  "})).is_empty());
    }

    #[test]
    fn too_many_refusals_pause_the_checks_of_one_account() {
        let g = Guard::default();
        let t = 1_000_000;
        // A pass in between starts the count again.
        for i in 0..2 {
            drop(g.enter("a", t + i).unwrap());
            g.found("a", true, t + i);
        }
        g.found("a", false, t + 3);
        drop(g.enter("a", t + 4).unwrap());
        // Three in a row: a cool-down, only for this account.
        for i in 0..REFUSALS_IN_A_ROW as u64 {
            g.found("a", true, t + 10 + i);
        }
        assert_eq!(g.enter("a", t + 20).err(), Some(COOL_DOWN - 8));
        assert!(g.enter("a", t + 20).is_err());
        assert!(g.enter("b", t + 20).is_ok());
        assert!(
            g.enter("a", t + 12 + COOL_DOWN).is_ok(),
            "over after the cool-down"
        );
        // 20 in an hour, with passes in between: an hour without checks.
        for i in 0..REFUSALS_PER_HOUR as u64 {
            g.found("c", true, t + i * 100);
            g.found("c", false, t + i * 100 + 1);
        }
        let wait = g.enter("c", t + 2_000).err().expect("paused");
        assert!(wait > 3_000 && wait <= 3_600, "{wait}");
        assert!(g.enter("c", t + 2_000 + 3_600).is_ok());
    }

    #[test]
    fn checks_of_one_account_do_not_run_without_end_in_parallel() {
        let g = Guard::default();
        let running: Vec<_> = (0..PARALLEL_EACH)
            .map(|_| g.enter("a", 5).unwrap())
            .collect();
        assert_eq!(g.enter("a", 5).err(), Some(10));
        assert!(g.enter("b", 5).is_ok());
        drop(running);
        assert!(g.enter("a", 5).is_ok());
    }

    // ---- the cache of passed texts

    use std::sync::Arc;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    /// A classifier that answers on a local port: refuses texts with "BAD", or says what
    /// `odd` says first (one answer per call). `asked()` counts the calls.
    #[derive(Clone, Default)]
    struct Fake {
        asked: Arc<Mutex<Vec<String>>>,
        odd: Arc<Mutex<VecDeque<String>>>,
    }

    impl Fake {
        fn asked(&self) -> usize {
            self.asked.lock().unwrap().len()
        }

        async fn start(&self) -> String {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}/v1", listener.local_addr().unwrap());
            let fake = self.clone();
            tokio::spawn(async move {
                loop {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let fake = fake.clone();
                    tokio::spawn(async move {
                        let mut got = Vec::new();
                        let body: Value = loop {
                            let mut part = [0; 8192];
                            let n = socket.read(&mut part).await.unwrap_or(0);
                            if n == 0 {
                                return;
                            }
                            got.extend_from_slice(&part[..n]);
                            if let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") {
                                if let Ok(b) = serde_json::from_slice(&got[at + 4..]) {
                                    break b;
                                }
                            }
                        };
                        let text = body["messages"][1]["content"]
                            .as_str()
                            .unwrap_or("")
                            .to_owned();
                        let bad = text.contains("BAD");
                        fake.asked.lock().unwrap().push(text);
                        let said = fake.odd.lock().unwrap().pop_front().unwrap_or_else(|| {
                            if bad {
                                r#"{"violation":1,"label":"minors"}"#.into()
                            } else {
                                r#"{"violation":0,"label":"none"}"#.into()
                            }
                        });
                        let out = json!({"choices": [{"message": {"content": said}}]}).to_string();
                        let head = format!(
                            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                            out.len()
                        );
                        let _ = socket.write_all(head.as_bytes()).await;
                        let _ = socket.write_all(out.as_bytes()).await;
                    });
                }
            });
            base
        }
    }

    fn chat(texts: &[&str]) -> Value {
        let messages: Vec<Value> = texts
            .iter()
            .map(|t| json!({"role": "user", "content": t}))
            .collect();
        json!({"messages": messages})
    }

    async fn screen_with(fake: &Fake) -> Screen {
        Screen::new(&fake.start().await, "key", "m", Duration::from_secs(5)).unwrap()
    }

    #[tokio::test]
    async fn a_passed_text_is_not_checked_again_but_a_new_one_is() {
        let fake = Fake::default();
        let s = screen_with(&fake).await;
        assert_eq!(
            s.check("a", &chat(&["one", "two"])).await.unwrap(),
            Verdict::Pass
        );
        assert_eq!(fake.asked(), 1);
        // The same again: no call.
        assert_eq!(
            s.check("a", &chat(&["one", "two"])).await.unwrap(),
            Verdict::Pass
        );
        assert_eq!(fake.asked(), 1);
        // The agent's next step: the old texts and one new: only the new one is read.
        assert_eq!(
            s.check("a", &chat(&["three", "one", "two"])).await.unwrap(),
            Verdict::Pass
        );
        assert_eq!(fake.asked(), 2);
        let last = fake.asked.lock().unwrap()[1].clone();
        assert_eq!(last, "three");
        // A changed text is a new text.
        assert_eq!(
            s.check("a", &chat(&["one!", "two"])).await.unwrap(),
            Verdict::Pass
        );
        assert_eq!(fake.asked(), 3);
        // Another account has its own cache.
        assert_eq!(
            s.check("b", &chat(&["one", "two"])).await.unwrap(),
            Verdict::Pass
        );
        assert_eq!(fake.asked(), 4);
    }

    #[tokio::test]
    async fn a_refused_text_is_never_cached() {
        let fake = Fake::default();
        let s = screen_with(&fake).await;
        // The whole set is refused: not even the good text of it is kept.
        let v = s.check("a", &chat(&["fine", "BAD one"])).await.unwrap();
        assert_eq!(v, Verdict::Refused(Reason::Minors));
        assert_eq!(s.passed.count(), 0);
        let v = s.check("a", &chat(&["fine", "BAD one"])).await.unwrap();
        assert_eq!(v, Verdict::Refused(Reason::Minors));
        assert_eq!(fake.asked(), 2, "asked again");
        // Old passed text plus a refused new one: refused, and the new one stays unknown.
        assert_eq!(s.check("c", &chat(&["fine"])).await.unwrap(), Verdict::Pass);
        let v = s.check("c", &chat(&["BAD two", "fine"])).await.unwrap();
        assert_eq!(v, Verdict::Refused(Reason::Minors));
        assert_eq!(s.passed.count(), 1);
    }

    #[tokio::test]
    async fn no_verdict_is_not_cached_and_unknown_label_is_tried_three_times() {
        let fake = Fake::default();
        let s = screen_with(&fake).await;
        // Junk label twice, then a good answer: the third try decides.
        for _ in 0..2 {
            fake.odd
                .lock()
                .unwrap()
                .push_back(r#"{"violation":1,"label":"junk"}"#.into());
        }
        assert_eq!(s.check("a", &chat(&["x"])).await.unwrap(), Verdict::Pass);
        assert_eq!(fake.asked(), 3);
        // Junk three times: no verdict, no pass, nothing cached.
        for _ in 0..3 {
            fake.odd
                .lock()
                .unwrap()
                .push_back(r#"{"violation":1,"label":"junk"}"#.into());
        }
        assert!(s.check("a", &chat(&["y"])).await.is_err());
        assert_eq!(fake.asked(), 6);
        assert_eq!(s.passed.count(), 1);
        assert_eq!(s.check("a", &chat(&["y"])).await.unwrap(), Verdict::Pass);
        assert_eq!(fake.asked(), 7);
    }

    #[tokio::test]
    async fn too_long_stays_too_long_even_when_it_passed() {
        let fake = Fake::default();
        let s = screen_with(&fake).await;
        let big = "q".repeat(MAX_TOTAL / 2 + 1);
        s.passed.remember("a", &[big.clone()], crate::now());
        let v = s.check("a", &chat(&[&big, &big])).await.unwrap();
        assert_eq!(v, Verdict::TooLong);
        assert_eq!(fake.asked(), 0);
    }

    #[test]
    fn the_cache_expires_and_is_bounded() {
        let c = Passed::new("m");
        let t = 1_000_000;
        let texts = |names: &[&str]| names.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        c.remember("a", &texts(&["x"]), t);
        assert!(c.unknown("a", texts(&["x"]), t + CACHE_TTL - 1).is_empty());
        assert_eq!(c.unknown("a", texts(&["x"]), t + CACHE_TTL), texts(&["x"]));
        assert_eq!(c.count(), 0, "expired is dropped");
        // Per account: the oldest go first.
        let many: Vec<String> = (0..CACHE_EACH + 10).map(|i| format!("t{i}")).collect();
        c.remember("a", &many, t);
        assert_eq!(c.count(), CACHE_EACH);
        assert_eq!(c.unknown("a", texts(&["t0", "t9"]), t).len(), 2);
        assert!(c.unknown("a", texts(&["t10", "t4105"]), t).is_empty());
        // All accounts together.
        let c = Passed::new("m");
        for a in 0..CACHE_ALL / CACHE_EACH + 2 {
            let own: Vec<String> = (0..CACHE_EACH).map(|i| format!("{a}-{i}")).collect();
            c.remember(&format!("acc{a}"), &own, t);
        }
        assert!(c.count() <= CACHE_ALL);
        assert!(c.count() > CACHE_ALL - CACHE_EACH);
        // The oldest account lost some, the newest none.
        let last = CACHE_ALL / CACHE_EACH + 1;
        assert!(
            c.unknown(&format!("acc{last}"), texts(&[&format!("{last}-0")]), t)
                .is_empty()
        );
        assert!(!c.unknown("acc0", texts(&["0-0"]), t).is_empty());
    }

    #[test]
    fn a_new_model_or_policy_finds_nothing() {
        let c = Passed::new("m");
        let d = Passed::new("other");
        assert_ne!(c.salt, d.salt);
        c.remember("a", &["x".to_string()], 5);
        assert_eq!(c.hash("x"), c.hash("x"));
        assert_ne!(c.hash("x"), d.hash("x"));
    }
}
