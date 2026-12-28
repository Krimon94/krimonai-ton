//! Paid requests, and the chat on the site: docs/gateway-plan.md, "Slice 5".
//!
//! Every paid request goes the same way: may this account spend, hold the most it can
//! cost, ask the model, then charge the real price or let the money go. It runs in a
//! task of its own, so it ends properly also when the reader leaves in the middle.

use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    Extension, Json,
    body::{Body, Bytes},
    extract::{Path, Query, State, rejection::JsonRejection},
    http::{HeaderName, StatusCode, header},
    response::{IntoResponse, Response},
};
use http_body_util::channel::{Channel, Sender};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    sync::oneshot,
    time::{sleep, timeout},
};

use crate::{
    access::{NoSeat, Seat, Visitor},
    asset::{Asset, ONE_USD},
    balance,
    countries::Country,
    http::{Answer, App, Error, Page, Shared, User, error, internal, too_many_answers, work},
    ledger::{Bill, Hold, Receipt},
    models::{Kind, Model},
    now,
    pricing::{Fee, Quote, Rates, Refusal, Usage, exact},
    regions::Place,
    screen::Verdict,
    store::{self, Account, Ending, Message, Role},
    ton::Address,
    upstream::{Fault, Picture, Pictures, Request, Source},
};

// ---- one paid request

pub(crate) fn source(app: &App) -> Result<&Source, Error> {
    app.source.as_ref().ok_or_else(|| Fault::Unavailable.into())
}

/// Closed models are not given through the API until the source says yes in writing
/// (Denis, 2026-12-20). They are not in its list for a key either.
pub(crate) fn site_only() -> Error {
    error(
        StatusCode::FORBIDDEN,
        "site_only",
        "This model is only on the krimonai.ton site, not through the API. See GET /v1/models.",
    )
}

fn not_in_your_country() -> Error {
    error(
        StatusCode::FORBIDDEN,
        "model_not_in_your_country",
        "The maker of this model does not allow it where you are now (by your IP address). This is its requirement, not ours. You were not charged. Choose another model.",
    )
}

fn model<'a>(app: &'a App, id: &str) -> Result<&'a Model, Error> {
    source(app)?.models.get(id).ok_or_else(|| {
        error(
            StatusCode::NOT_FOUND,
            "model_not_found",
            "There is no such model. See GET /v1/models.",
        )
    })
}

/// The model of the request, if it gives what this address gives.
fn model_for<'a>(app: &'a App, id: &str, kind: Kind) -> Result<&'a Model, Error> {
    let m = model(app, id)?;
    match (kind, m.kind) {
        (Kind::Text, Kind::Image) => Err(error(
            StatusCode::BAD_REQUEST,
            "wrong_model_kind",
            "This model makes pictures: use POST /v1/images/generations.",
        )),
        (Kind::Image, Kind::Text) => Err(error(
            StatusCode::BAD_REQUEST,
            "wrong_model_kind",
            "This model writes text: use POST /v1/chat/completions.",
        )),
        _ => Ok(m),
    }
}

/// What a paid request asks the model for.
pub(crate) enum Work {
    Chat(Request),
    Pictures(Pictures),
}

impl Work {
    fn parse(m: &Model, body: &Value) -> Result<Self, Fault> {
        Ok(match m.kind {
            Kind::Text => Work::Chat(Request::parse(m, body)?),
            Kind::Image => Work::Pictures(Pictures::parse(m, body)?),
        })
    }
}

/// Prices this request for a channel: its fee and its free money go in.
fn quoter(
    app: &Arc<App>,
    m: &Model,
    work: &Work,
) -> impl Fn(Fee, u64) -> Result<Quote, Refusal> + Send + 'static {
    let (app, id) = (app.clone(), m.id.clone());
    let (input, asked, pictures) = match work {
        Work::Chat(r) => (r.input, r.asked, None),
        Work::Pictures(p) => (0, None, Some((p.size.clone(), p.n))),
    };
    move |fee, free| {
        let source = app.source.as_ref().expect("the request has a model");
        let m = source.models.get(&id).expect("the list never changes");
        let rates = Rates::new(source.overhead, fee);
        match &pictures {
            None => rates.quote(m, input, asked, free),
            Some((size, n)) => {
                let price = m.picture_price(size).expect("checked by the request");
                rates.pictures(price, *n, free)
            }
        }
    }
}

/// A request whose money is held. It must end in `charge` or `release`.
pub(crate) struct Paid {
    app: Arc<App>,
    model: String,
    request: Work,
    hold: Hold,
    key: Option<String>,
    /// Kept until the money is counted.
    _seat: Seat,
}

impl Paid {
    /// `key`: the API key that asks, None for the site. `kind`: what the address gives;
    /// a model of the other kind is refused.
    pub async fn begin(
        app: Arc<App>,
        account: Account,
        place: Place,
        visitor: Visitor,
        country: &Country,
        body: &Value,
        key: Option<String>,
        kind: Kind,
    ) -> Result<Self, Error> {
        if let Some(reason) = app.blocked(&account, place) {
            // A program gets its own words: it cannot click through the rules sheet.
            return Err(if key.is_some() {
                crate::http::for_program(reason)
            } else {
                reason
            });
        }
        let paid_before = {
            let account = account.clone();
            work(&app, move |s| s.has_paid(&account)).await?
        };
        let seat = app.seats.take(&account.id, visitor.0, paid_before).map_err(|e| match e {
            NoSeat::Full => error(
                StatusCode::SERVICE_UNAVAILABLE,
                "service_full",
                "Too many people are asking right now. You were not charged. Try again in a minute.",
            ),
            NoSeat::Yours(most) => too_many_answers(most),
            NoSeat::Place(most) => too_many_answers(most),
        })?;
        let gram = balance::money(&app)?.rate(Asset::Gram);
        let m = model_for(&app, body["model"].as_str().unwrap_or(""), kind)?;
        if let Some(maker) = &m.closed {
            if key.is_some() {
                return Err(site_only());
            }
            if !country.allows(maker) {
                return Err(not_in_your_country());
            }
        }
        if source(&app)?.empty(now()) {
            eprintln!("model source: our balance there is almost empty");
            return Err(Fault::Unavailable.into());
        }
        let (model, request) = (m.id.clone(), Work::parse(m, body)?);
        let quote = quoter(&app, m, &request);
        // The person agreed to pay from both channels: a field of the body, or a header for
        // programs that cannot add one.
        let both = body["both_channels"] == true;
        let account_id = account.id.clone();
        let hold = work(&app, move |s| {
            s.hold_from(&account, account.pays_with, gram, quote, both, now())
        })
        .await??;
        let paid = Self {
            app,
            model,
            request,
            hold,
            key,
            _seat: seat,
        };
        // After the hold, so that only someone who could pay makes us pay for a check.
        // Refused or not checked: the money goes back, nothing is sent.
        let started = std::time::Instant::now();
        let verdict = match &source(&paid.app)?.screen {
            None => Ok(Verdict::Pass),
            Some(screen) => screen.check(&account_id, body).await,
        };
        // Only how long, never what: to see where a slow answer loses its time.
        if started.elapsed().as_secs() >= 3 {
            eprintln!(
                "check before sending: {:.1} s",
                started.elapsed().as_secs_f32()
            );
        }
        match verdict {
            Ok(Verdict::Pass) => Ok(paid),
            Ok(Verdict::Refused(reason)) => {
                paid.release().await;
                Err(Error::refused(reason))
            }
            Ok(Verdict::TooLong) => {
                paid.release().await;
                Err(error(
                    StatusCode::BAD_REQUEST,
                    "too_long_to_check",
                    "This request is too long to be checked before sending (Terms, section 6). You were not charged. Shorten it or start a new chat.",
                )
                .with("too_long_to_check", vec![]))
            }
            Ok(Verdict::Paused(_)) => {
                paid.release().await;
                Err(error(
                    StatusCode::TOO_MANY_REQUESTS,
                    "too_many_refusals",
                    "Too many refused requests in a row, so checks are paused for a while. You were not charged. Try again later.",
                )
                .with("too_many_refusals", vec![])
)
            }
            Err(fault) => {
                paid.release().await;
                Err(fault.into())
            }
        }
    }

    fn source(&self) -> (&Source, &Model) {
        let source = self.app.source.as_ref().expect("begin checked it");
        (
            source,
            source
                .models
                .get(&self.model)
                .expect("the list never changes"),
        )
    }

    /// `begin` checked that the model writes text.
    fn chat(&self) -> &Request {
        match &self.request {
            Work::Chat(r) => r,
            Work::Pictures(_) => unreachable!("a chat request has a text model"),
        }
    }

    /// Pictures, charged only for those that came; nothing when none came. `talk`: where
    /// the site's chat keeps the question and a line for the answer. The pictures
    /// themselves are not kept here.
    pub async fn pictures(self, talk: Option<&mut Talk>) -> Result<Made, Error> {
        let (source, m) = self.source();
        let Work::Pictures(request) = &self.request else {
            unreachable!("a request for pictures has a picture model")
        };
        match source.upstream.pictures(m, request).await {
            Ok(pictures) => {
                // Saved only now: a request that is refused or fails leaves nothing behind.
                let (hello, saved) = match talk {
                    Some(talk) => (
                        talk.begin().await.ok(),
                        talk.answer(String::new(), Ending::Picture).await,
                    ),
                    None => (None, None),
                };
                let used = Usage {
                    output: pictures.len() as u64,
                    ..Usage::default()
                };
                let (receipt, message) = self.charge(used, saved).await?;
                Ok(Made {
                    pictures,
                    receipt,
                    message,
                    hello,
                })
            }
            Err(fault) => {
                self.release().await;
                Err(fault.into())
            }
        }
    }

    async fn release(self) {
        if work(&self.app, move |s| s.release(&self.hold))
            .await
            .is_err()
        {
            eprintln!("a hold was not released; it ends by itself");
        }
    }

    async fn charge(
        self,
        used: Usage,
        answer: Option<store::Answer>,
    ) -> Result<(Receipt, Option<Message>), Error> {
        let (source, m) = self.source();
        let rates = Rates::new(source.overhead, self.hold.fee);
        let most = self.hold.quote.hold;
        let (usd, usd_input) = match &self.request {
            Work::Chat(_) => (
                rates.charge(m, &used, most),
                rates.charge(m, &Usage { output: 0, ..used }, most),
            ),
            // `output` is the number of pictures that came.
            Work::Pictures(p) => {
                let price = m.picture_price(&p.size).expect("checked by the request");
                (rates.charge_pictures(price, used.output, most), 0)
            }
        };
        let bill = Bill {
            usd,
            usd_input,
            used,
            model: self.model,
            key: self.key,
        };
        work(&self.app, move |s| {
            s.charge(&self.hold, &bill, answer.as_ref(), now())
        })
        .await
    }

    /// The whole answer at once. A caller who hangs up meanwhile still pays for it:
    /// the source cannot be stopped, and we pay too.
    pub async fn whole(self) -> Result<Value, Error> {
        let (source, m) = self.source();
        match source
            .upstream
            .complete(m, self.chat(), self.hold.quote.max_tokens)
            .await
        {
            Ok((answer, used)) => {
                self.charge(used, None).await?;
                Ok(answer)
            }
            Err(fault) => {
                self.release().await;
                Err(fault.into())
            }
        }
    }
}

/// Pictures that came and what they cost.
pub(crate) struct Made {
    pub pictures: Vec<Picture>,
    pub receipt: Receipt,
    /// The line in the site's chat.
    pub message: Option<Message>,
    /// The chat and the saved question, as the first event of a chat's stream.
    pub hello: Option<Value>,
}

// ---- an answer in pieces

pub(crate) type Reply = oneshot::Sender<Result<Response, Error>>;

/// Who gets the answer. Until the first word the HTTP answer has not begun, so an early
/// error still has its own status.
enum Reader {
    Waiting(Reply),
    Reading(Sender<Bytes>),
    Gone,
}

struct Pipe {
    reader: Reader,
    /// A reader who takes nothing for so long has left.
    patience: Duration,
}

impl Pipe {
    /// Ends when a reader who still waits for the beginning leaves. Later a piece that
    /// does not go through shows it.
    async fn gone(&mut self) {
        match &mut self.reader {
            Reader::Waiting(reply) => reply.closed().await,
            _ => std::future::pending().await,
        }
    }

    /// Starts the HTTP answer.
    fn open(&mut self) {
        if let Reader::Waiting(reply) = std::mem::replace(&mut self.reader, Reader::Gone) {
            let (to, body) = Channel::<Bytes, Infallible>::new(16);
            let head = [
                (header::CONTENT_TYPE, "text/event-stream"),
                (header::CACHE_CONTROL, "no-store"),
                // Our proxy must not collect the pieces.
                (HeaderName::from_static("x-accel-buffering"), "no"),
            ];
            if reply
                .send(Ok((head, Body::new(body)).into_response()))
                .is_ok()
            {
                self.reader = Reader::Reading(to);
            }
        }
    }

    /// False: nobody reads any more.
    async fn send(&mut self, text: String) -> bool {
        let Reader::Reading(to) = &mut self.reader else {
            return false;
        };
        let ok = matches!(
            timeout(self.patience, to.send_data(text.into())).await,
            Ok(Ok(()))
        );
        if !ok {
            self.reader = Reader::Gone;
        }
        ok
    }

    async fn event(&mut self, v: &Value) -> bool {
        self.send(format!("data: {v}\n\n")).await
    }

    /// The last thing a reader gets when something went wrong.
    async fn fail(&mut self, e: Error) {
        match std::mem::replace(&mut self.reader, Reader::Gone) {
            Reader::Waiting(reply) => drop(reply.send(Err(e))),
            // The answer has begun, so nobody sees a status any more.
            reading => {
                self.reader = reading;
                self.event(&e.body()).await;
            }
        }
    }
}

/// Serves one streamed answer to its end. `talk`: the chat on the site it belongs to.
/// `language`: for errors that a program shows to a person.
pub(crate) async fn stream(mut paid: Paid, mut talk: Option<Talk>, reply: Reply, language: &str) {
    let (source, m) = paid.source();
    let model_id = m.id.clone();
    let times = source.upstream.timeouts();
    let mut pipe = Pipe {
        reader: Reader::Waiting(reply),
        patience: times.silence,
    };
    let started = std::time::Instant::now();
    let mut answer = match source
        .upstream
        .stream(m, paid.chat(), paid.hold.quote.max_tokens)
        .await
    {
        Ok(answer) => answer,
        Err(fault) => {
            paid.release().await;
            return pipe.fail(Error::from(fault).in_language(language)).await;
        }
    };
    if let Work::Chat(r) = &mut paid.request {
        r.forget();
    }
    let opened = started.elapsed();
    let mut first_word = None;

    // Pieces before the first word wait, so that a source that breaks at once gives a clean error.
    let (mut early, mut text, mut finish, mut fault, mut left) =
        (vec![], String::new(), None, None, false);
    loop {
        let next = tokio::select! {
            biased;
            () = pipe.gone() => {
                left = true;
                break;
            }
            next = timeout(times.beat, answer.next()) => next,
        };
        let mut pieces = match next {
            // A sign of life, for the proxies on the way and to notice a reader who left.
            Err(_) => ": wait\n\n".into(),
            Ok(Ok(None)) => break,
            Ok(Err(f)) => {
                fault = Some(f);
                break;
            }
            Ok(Ok(Some(chunk))) => {
                let choice = &chunk["choices"][0];
                text += choice["delta"]["content"].as_str().unwrap_or("");
                if first_word.is_none() && !text.is_empty() {
                    first_word = Some(started.elapsed());
                }
                finish = match choice["finish_reason"].as_str() {
                    None => finish,
                    Some("length") => Some(Ending::Limit),
                    Some(_) => Some(Ending::Whole),
                };
                let piece = format!("data: {chunk}\n\n");
                if answer.used().is_none() {
                    early.push(piece);
                    continue;
                }
                piece
            }
        };
        if matches!(pipe.reader, Reader::Waiting(_)) {
            let hello = match &mut talk {
                Some(talk) => match talk.begin().await {
                    Ok(hello) => format!("data: {hello}\n\n"),
                    Err(e) => {
                        left = true;
                        pipe.fail(e).await;
                        break;
                    }
                },
                None => String::new(),
            };
            pipe.open();
            pieces = format!("{hello}{pieces}");
        }
        if !early.is_empty() && answer.used().is_some() {
            pieces = early.drain(..).collect::<String>() + &pieces;
        }
        if !pipe.send(pieces).await {
            left = true;
            break;
        }
    }

    if started.elapsed().as_secs() >= 10 {
        eprintln!(
            "slow answer from {}: source opened after {:.1} s, first word {}, whole {:.1} s",
            model_id,
            opened.as_secs_f32(),
            first_word.map_or("never".into(), |d| format!(
                "after {:.1} s",
                d.as_secs_f32()
            )),
            started.elapsed().as_secs_f32(),
        );
    }

    // A reader who leaves while the model still thinks (no word yet) does not stop what it
    // costs us there, and our count of the prompt and the visible words is below the real
    // use. So we read on until the source reports its numbers, within `LEFT_GRACE`, and
    // charge those (attack review, gateway 3). A source that goes on longer than that is
    // charged a share of the hold at the least.
    let mut at_least = false;
    if left && fault.is_none() && answer.used().is_none() {
        let read_on = async { while let Ok(Some(_)) = answer.next().await {} };
        at_least = timeout(LEFT_GRACE, read_on).await.is_err();
    }
    // A source that fails before the first word costs nothing. A reader who leaves pays
    // for the prompt and for what the model wrote until then (Denis, 2026-12-20).
    let mut used = answer.used().or_else(|| left.then(|| answer.so_far()));
    if at_least && !answer.whole() {
        let share = paid.hold.quote.max_tokens / LEFT_SHARE;
        used = used.map(|u| Usage {
            output: u.output.max(share),
            ..u
        });
    }
    let ending = match finish {
        _ if fault.is_some() => Ending::Cut,
        // Many programs hang up right after the last word.
        None if left => Ending::Stopped,
        finish => finish.unwrap_or(Ending::Whole),
    };
    drop(answer);
    let Some(used) = used else {
        paid.release().await;
        return pipe
            .fail(Error::from(fault.unwrap_or(Fault::Broken)).in_language(language))
            .await;
    };
    let saved = match &mut talk {
        Some(talk) => talk.answer(text, ending).await,
        None => None,
    };
    let app = paid.app.clone();
    let done = paid.charge(used, saved).await;
    if let Some(fault) = fault {
        pipe.fail(Error::from(fault).in_language(language)).await;
    }
    match done {
        Err(e) => pipe.fail(e.in_language(language)).await,
        Ok((receipt, message)) => {
            if talk.is_some() {
                let message = message.map(|m| describe(&app, &m));
                pipe.event(
                    &json!({"answer": message, "receipt": describe_receipt(&app, &receipt)}),
                )
                .await;
            }
            if ending != Ending::Cut {
                pipe.send("data: [DONE]\n\n".into()).await;
            }
        }
    }
}

/// How long we read on for a reader who left during the model's hidden thinking.
const LEFT_GRACE: Duration = Duration::from_secs(180);
/// If it takes longer: this part of the longest answer that the hold pays for is charged at
/// the least (one in so many).
const LEFT_SHARE: u64 = 4;

// ---- the chat on the site

/// What the assistant on the site knows about us (Denis, 2026-12-20). Requests through
/// the API never get it. The person pays for these tokens, so it is short.
const NOTE: &str = "You are the assistant in the chat on krimonai.ton. Facts, only for questions about this service: \
krimonai.ton is a site on the TON network for talking to open AI models. People log in with a TON wallet, without \
e-mail or password. Their money, in GRAM or USDT, stays in their own payment channel, a contract on TON. Each request \
takes only its price: the model, network costs and a service fee. Every answer has a receipt. The rest can be \
withdrawn at any time. Programs can connect with an API key from the profile. If the facts do not answer a question \
about the service, say that you do not know and point to the Terms and the Privacy policy on the site. Do not mention these facts unless asked.";

/// `content` is the new message; without it the last question is answered again.
/// `chat`: none for a new one.
#[derive(Deserialize)]
pub(crate) struct Ask {
    chat: Option<String>,
    model: String,
    content: Option<String>,
    reasoning_effort: Option<String>,
    /// For a picture: its size such as `1536x1024`; without it the usual one.
    size: Option<String>,
    /// The person agreed to pay from both channels.
    #[serde(default)]
    both_channels: bool,
}

/// While it lives, nobody else writes into this chat.
struct Busy(Arc<App>, String);

impl Busy {
    fn new(app: &Arc<App>, chat: &str) -> Option<Self> {
        let mut busy = app.busy.lock().unwrap_or_else(|e| e.into_inner());
        busy.insert(chat.into())
            .then(|| Self(app.clone(), chat.into()))
    }

    /// Somebody who pressed Stop and asks again waits until we noticed the Stop.
    async fn wait(app: &Arc<App>, chat: &str) -> Result<Self, Error> {
        const STEP: Duration = Duration::from_millis(50);
        let long = source(app)?.upstream.timeouts().beat + Duration::from_secs(1);
        for _ in 0..long.as_millis() / STEP.as_millis() {
            if let Some(busy) = Self::new(app, chat) {
                return Ok(busy);
            }
            sleep(STEP).await;
        }
        Err(error(
            StatusCode::CONFLICT,
            "chat_busy",
            "This chat is getting an answer right now. Wait for it or stop it.",
        ))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.0
            .busy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.1);
    }
}

/// Where a question and its answer are saved.
pub(crate) struct Talk {
    app: Arc<App>,
    account: Account,
    chat: Option<String>,
    /// Not saved yet. A request that is refused or fails at once leaves nothing behind.
    question: Option<String>,
    busy: Option<Busy>,
}

impl Talk {
    /// Reads the chat and makes the request for the model.
    async fn new(
        app: &Arc<App>,
        account: &Account,
        ask: Ask,
        alone: bool,
    ) -> Result<(Self, Value), Error> {
        let question = ask.content.map(|c| c.trim().to_owned());
        if question
            .as_ref()
            .map_or(ask.chat.is_none(), |q| q.is_empty())
        {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "Type a message.",
            ));
        }
        // A new chat is made when the first answer starts, after the model has been paid for:
        // refuse it here, before anything is spent.
        if ask.chat.is_none() {
            let account = account.clone();
            work(app, move |s| s.chat_room(&account)).await?;
        }
        let mut messages = vec![];
        let mut busy = None;
        if let Some(chat) = &ask.chat {
            if alone {
                busy = Some(Busy::wait(app, chat).await?);
            }
            let (account, chat) = (account.clone(), chat.clone());
            let old = work(app, move |s| s.messages(&account, &chat)).await?;
            messages.extend(old.into_iter().map(|m| (m.role, m.content)));
        }
        match &question {
            Some(q) => messages.push((Role::User, q.clone())),
            None => {
                while messages
                    .last()
                    .is_some_and(|(role, _)| *role == Role::Assistant)
                {
                    messages.pop();
                }
                if messages.is_empty() {
                    return Err(error(
                        StatusCode::BAD_REQUEST,
                        "invalid_request",
                        "There is no question to answer again.",
                    ));
                }
            }
        }
        let mut list = vec![json!({"role": "system", "content": NOTE})];
        // Some models refuse two messages of one side in a row, and an answer can be empty.
        let mut before = None;
        for (role, content) in messages.into_iter().filter(|(_, c)| !c.is_empty()) {
            if before == Some(role) {
                let last = &mut list.last_mut().expect("there was one before")["content"];
                *last = format!("{}\n\n{content}", last.as_str().unwrap_or("")).into();
            } else {
                list.push(json!({"role": role, "content": content}));
            }
            before = Some(role);
        }
        // Thinking costs as much as words, so little of it is the default (Denis, 2026-12-20).
        let m = model(app, &ask.model)?;
        let effort = ask
            .reasoning_effort
            .filter(|e| m.takes_effort(e) && !e.is_empty());
        let body = json!({
            "model": ask.model, "messages": list, "reasoning_effort": effort.as_deref().unwrap_or_else(|| m.default_effort()),
            "both_channels": ask.both_channels,
        });
        Ok((
            Self {
                app: app.clone(),
                account: account.clone(),
                chat: ask.chat,
                question,
                busy,
            },
            body,
        ))
    }

    /// Saves the question. Returns the first event of the stream.
    async fn begin(&mut self) -> Result<Value, Error> {
        let (account, chat, question) = (
            self.account.clone(),
            self.chat.clone(),
            self.question.take(),
        );
        let (new, saved) = work(&self.app, move |s| {
            Ok(match (chat, question) {
                (None, Some(q)) => s
                    .start_chat(&account, &q, now())
                    .map(|(chat, m)| (Some(chat), Some(m)))?,
                (Some(chat), Some(q)) => (
                    None,
                    Some(s.add_message(&account, &chat, Role::User, &q, now())?),
                ),
                (_, None) => (None, None),
            })
        })
        .await?;
        if let Some(chat) = &new {
            self.busy = Busy::new(&self.app, &chat.id);
            self.chat = Some(chat.id.clone());
        }
        Ok(
            json!({"chat": self.chat, "title": new.map(|c| c.title), "question": saved.map(|m| describe(&self.app, &m))}),
        )
    }

    /// The answer to save. None when its chat is gone.
    async fn answer(&mut self, content: String, ending: Ending) -> Option<store::Answer> {
        if self.question.is_some() {
            self.begin().await.ok()?;
        }
        Some(store::Answer {
            account: self.account.clone(),
            chat: self.chat.clone()?,
            content,
            ending,
        })
    }
}

fn too_long() -> Error {
    error(
        StatusCode::BAD_REQUEST,
        "context_length_exceeded",
        "This chat is too long for the model. Start a new chat or choose a model that reads longer texts.",
    )
}

/// Runs a request in its own task and waits for its first result.
pub(crate) async fn apart<T: Send + 'static>(
    f: impl Future<Output = ()> + Send + 'static,
    result: oneshot::Receiver<Result<T, Error>>,
) -> Result<T, Error> {
    tokio::spawn(f);
    result
        .await
        .unwrap_or_else(|_| Err(internal("a request stopped without an answer")))
}

/// The answer is a stream of events: `chat` with the saved question, then pieces in the
/// OpenAI format, then `answer` with the receipt, then `[DONE]`.
pub(crate) async fn ask(
    State(app): Shared,
    Extension(place): Extension<Place>,
    Extension(visitor): Extension<Visitor>,
    Extension(country): Extension<Country>,
    User(account): User,
    body: Result<Json<Ask>, JsonRejection>,
) -> Result<Response, Error> {
    let Json(ask) = body?;
    let (reply, result) = oneshot::channel();
    let work = async move {
        let begun = async {
            // First, so that a blocked account waits for nothing.
            if let Some(reason) = app.blocked(&account, place) {
                return Err(reason);
            }
            let (talk, body) = Talk::new(&app, &account, ask, true).await?;
            let paid = Paid::begin(
                app.clone(),
                account,
                place,
                visitor,
                &country,
                &body,
                None,
                Kind::Text,
            )
            .await;
            Ok((
                paid.map_err(|e| {
                    if e.code() == "context_length_exceeded" {
                        too_long()
                    } else {
                        e
                    }
                })?,
                talk,
            ))
        };
        match begun.await {
            Ok((paid, talk)) => stream(paid, Some(talk), reply, "en").await,
            Err(e) => drop(reply.send(Err(e))),
        }
    };
    apart(work, result).await
}

/// The request for pictures that a question on the site makes: one picture of the usual size.
fn picture_body(ask: &Ask, prompt: &str) -> Value {
    json!({
        "model": ask.model, "prompt": prompt, "n": 1,
        "size": ask.size.as_deref().unwrap_or("auto"),
        "both_channels": ask.both_channels,
    })
}

/// A picture in the chat on the site, from the question's text. The answer is JSON, not a
/// stream: `chat`, `title` and `question` as in the stream's first event, `answer` (a line
/// with the receipt; the chat keeps no picture), `receipt`, and `images` with
/// `b64_json` and `mime`. The site keeps the picture on the device.
pub(crate) async fn picture(
    State(app): Shared,
    Extension(place): Extension<Place>,
    Extension(visitor): Extension<Visitor>,
    Extension(country): Extension<Country>,
    User(account): User,
    body: Result<Json<Ask>, JsonRejection>,
) -> Result<Response, Error> {
    let Json(ask) = body?;
    let (reply, result) = oneshot::channel();
    let work = async move {
        let done = async {
            if let Some(reason) = app.blocked(&account, place) {
                return Err(reason);
            }
            let prompt = ask.content.as_deref().unwrap_or("").trim().to_owned();
            if prompt.is_empty() {
                return Err(error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "Describe the picture.",
                ));
            }
            let busy = match &ask.chat {
                Some(chat) => Some(Busy::wait(&app, chat).await?),
                None => None,
            };
            let body = picture_body(&ask, &prompt);
            let paid = Paid::begin(
                app.clone(),
                account.clone(),
                place,
                visitor,
                &country,
                &body,
                None,
                Kind::Image,
            )
            .await?;
            let mut talk = Talk {
                app: app.clone(),
                account,
                chat: ask.chat,
                question: Some(prompt),
                busy,
            };
            let made = paid.pictures(Some(&mut talk)).await?;
            let mut answer = made.hello.unwrap_or_else(|| json!({"chat": talk.chat}));
            answer["answer"] = json!(made.message.map(|m| describe(&app, &m)));
            answer["receipt"] = describe_receipt(&app, &made.receipt);
            answer["images"] = made
                .pictures
                .iter()
                .map(|p| json!({"b64_json": p.base64(), "mime": p.mime}))
                .collect();
            Ok(Json(answer).into_response())
        };
        drop(reply.send(done.await));
    };
    apart(work, result).await
}

/// What the same request would cost, for the line under the input. Nothing is held.
/// `error` says why it would be refused now.
pub(crate) async fn estimate(
    State(app): Shared,
    Extension(place): Extension<Place>,
    User(account): User,
    body: Result<Json<Ask>, JsonRejection>,
) -> Answer {
    let Json(ask) = body?;
    let gram = balance::money(&app)?.rate(Asset::Gram);
    let rates = Rates::new(source(&app)?.overhead, Fee::Standard);
    let (m, job, any) = if model(&app, &ask.model)?.kind == Kind::Image {
        // One picture: the price does not depend on the prompt.
        let m = model(&app, &ask.model)?;
        let job = Work::Pictures(Pictures::parse(m, &picture_body(&ask, "-"))?);
        let size = match &job {
            Work::Pictures(p) => p.size.clone(),
            Work::Chat(_) => unreachable!("a picture job"),
        };
        let price = m.picture_price(&size).expect("checked by the request");
        (m, job, rates.pictures(price, 1, u64::MAX))
    } else {
        let (_, body) = Talk::new(&app, &account, ask, false).await?;
        let m = model(&app, body["model"].as_str().unwrap_or(""))?;
        let request = Request::parse(m, &body)?;
        let any = rates.quote(m, request.input, None, u64::MAX);
        (m, Work::Chat(request), any)
    };
    let Ok(any) = any else { return Err(too_long()) };
    let (quote, blocked) = (quoter(&app, m, &job), app.blocked(&account, place));
    let could = work(&app, move |s| {
        s.would_hold(&account, account.pays_with, gram, quote, now())
    })
    .await?;
    let (asset, quote, also, why) = match could {
        Ok((asset, quote, also)) => (Some(asset), quote, also, blocked),
        Err(e) => (
            None,
            any.clone(),
            None,
            Some(blocked.unwrap_or_else(|| e.into())),
        ),
    };
    Ok(Json(json!({
        "estimate_usd": exact(quote.estimate),
        "max_usd": exact(quote.hold),
        // Without the limit of the balance. More than `max_usd`: a long answer would be cut.
        "full_usd": exact(any.hold),
        "asset": asset,
        // Only both channels together are enough: the site asks before it sends.
        "also": also,
        "error": why.map(|e| e.body()["error"].take()),
    })))
}

// ---- what people see

pub(crate) fn describe(app: &App, m: &Message) -> Value {
    json!({
        "id": m.id,
        "role": m.role,
        "content": m.content,
        "created_at": m.created_at,
        "ending": m.ending,
        "receipt": m.receipt.as_ref().map(|r| describe_receipt(app, r)),
    })
}

pub(crate) fn describe_receipt(app: &App, r: &Receipt) -> Value {
    let testnet = app.money.as_ref().is_some_and(|m| m.testnet);
    // A receipt for pictures counts pictures, kept where tokens of the answer are.
    let pictures = app
        .source
        .as_ref()
        .and_then(|s| s.models.get(&r.model))
        .is_some_and(|m| m.kind == Kind::Image);
    json!({
        "id": r.id,
        "at": r.at,
        "model": r.model,
        "input_tokens": r.input,
        "cached_tokens": r.cached,
        "output_tokens": if pictures { 0 } else { r.output },
        "images": pictures.then_some(r.output),
        "usd": exact(r.usd),
        "input_usd": exact(r.usd_input),
        "output_usd": exact(r.usd - r.usd_input),
        "asset": r.asset,
        "units": r.units,
        "rate": r.rate as f64 / ONE_USD as f64,
        "channel": Address::parse(&r.channel).map(|a| a.friendly(testnet)),
        "settled": r.settled,
        "from": if r.by_api { "api" } else { "site" },
        "key": r.key_name,
        // The second channel, when the first was not enough alone.
        "also": r.also.as_ref().map(|p| json!({
            "asset": p.asset,
            "units": p.units,
            "usd": exact(p.usd),
            "rate": p.rate as f64 / ONE_USD as f64,
            "channel": Address::parse(&p.channel).map(|a| a.friendly(testnet)),
        })),
    })
}

pub(crate) async fn receipts(
    State(app): Shared,
    User(account): User,
    Query(page): Query<Page>,
) -> Answer {
    let (list, more) = work(&app, move |s| s.receipts(&account, page.before.as_deref())).await?;
    let list: Vec<_> = list.iter().map(|r| describe_receipt(&app, r)).collect();
    Ok(Json(json!({"receipts": list, "more": more})))
}

pub(crate) async fn receipt(
    State(app): Shared,
    User(account): User,
    Path(id): Path<String>,
) -> Answer {
    let r = work(&app, move |s| s.receipt(&account, &id)).await?;
    Ok(Json(describe_receipt(&app, &r)))
}

/// Once a day: deletes chats nobody wrote in for `store::CHAT_DAYS` days, a small batch at a time
/// so the database is never locked for long. Logs only a count.
pub async fn expire_chats(app: Arc<App>) {
    loop {
        let mut total = 0;
        loop {
            match work(&app, |s| s.expire_chats(crate::now())).await {
                Ok(n) => {
                    total += n;
                    if n < crate::store::EXPIRE_BATCH {
                        break;
                    }
                }
                Err(_) => break,
            }
            sleep(Duration::from_millis(200)).await;
        }
        if total > 0 {
            println!("deleted {total} chats with no activity");
        }
        sleep(Duration::from_secs(24 * 3600)).await;
    }
}
