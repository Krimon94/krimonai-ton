//! The site's API. Errors have the OpenAI shape everywhere (architecture 4.3).

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use axum::{
    Extension, Json, Router,
    extract::{
        DefaultBodyLimit, FromRequestParts, Path, Query, Request, State,
        rejection::{JsonRejection, PathRejection},
    },
    http::{HeaderMap, HeaderValue, Method, StatusCode, header, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    access::{self, Limits, Seats, Way},
    api,
    balance::{self, Money},
    chain::NoKey,
    chat,
    countries::Country,
    ledger::NoMoney,
    names::{self, NameError},
    now,
    pricing::{Refusal, dollars},
    proof::{self, Checked, Login, ProofError},
    referrals,
    regions::{Place, Regions},
    screen::Reason,
    store::{Account, LANGUAGES, Store, StoreError},
    texts,
    upstream::{Fault, Source},
};

pub struct App {
    pub store: Store,
    pub domains: Vec<String>,
    pub network: &'static str,
    /// Current version of the Terms. Login and spending need it accepted.
    pub terms: String,
    /// Wallets from sanctions lists, as `Address` prints them.
    pub listed: HashSet<String>,
    /// Without it every place is open: for tests only.
    pub regions: Option<Regions>,
    /// Countries by address, for closed models (countries.rs). Without it they answer nobody,
    /// unless there is no table of regions either.
    pub countries: Option<crate::countries::Countries>,
    pub limits: Limits,
    /// Without it the gateway serves everything except paid requests.
    pub source: Option<Source>,
    /// Without it nobody can open a channel or spend.
    pub money: Option<Money>,
    /// Pages that may call us from a browser, such as `tonsite://krimonai.ton`.
    pub origins: HashSet<String>,
    /// Where people open the site, such as `tonsite://krimonai.ton/`: programs get links
    /// to the balance page from it.
    pub site: Vec<String>,
    /// Chats that are being answered right now.
    pub busy: Mutex<HashSet<String>>,
    /// How many answers may run at once.
    pub seats: Seats,
}

impl App {
    /// Why this account may not spend now, if so. Channels and paid requests ask
    /// this first. Withdrawing, reading and deleting chats never do.
    pub fn blocked(&self, account: &Account, place: Place) -> Option<Error> {
        if self.listed.contains(&account.address) {
            Some(wallet_not_accepted())
        } else if matches!(place, Place::Refused | Place::Unknown) {
            Some(region_not_supported())
        } else if place == Place::NoPayments {
            Some(error(
                StatusCode::FORBIDDEN,
                "payments_not_supported",
                "KrimonAi does not accept payments from the United States. You can still read your chats and withdraw your money.",
            ))
        } else if account.terms.as_ref() != Some(&self.terms) {
            Some(terms_required())
        } else {
            None
        }
    }

    /// The address is used here and not kept. Only the https way has the real one.
    fn country(&self, headers: &HeaderMap, way: Way) -> Country {
        match (&self.regions, &self.countries, way) {
            (None, _, _) => Country::Anywhere,
            (Some(_), Some(countries), Way::Https) => access::visitor(headers, way)
                .and_then(|ip| countries.country(ip))
                .map_or(Country::Unknown, Country::In),
            _ => Country::Unknown,
        }
    }

    /// The address is used here and not kept.
    fn place(&self, headers: &HeaderMap, way: Way) -> Place {
        match (&self.regions, way) {
            (None, _) => Place::Open,
            (Some(_), Way::Ton) => Place::Unknown,
            (Some(regions), Way::Https) => {
                access::visitor(headers, way).map_or(Place::Unknown, |ip| regions.place(ip))
            }
        }
    }

    /// `describe` and the TON DNS name linked to the wallet last, if it has one.
    async fn describe_named(&self, account: &Account, place: Place) -> Value {
        let mut me = self.describe(account, place);
        if let (Some(lookup), Some(owner)) = (
            self.money.as_ref().and_then(|m| m.lookup.as_ref()),
            crate::ton::Address::parse(&account.address),
        ) && let Some(name) = lookup.named(&owner).await
        {
            me["dns"] = name.into();
        }
        me
    }

    fn describe(&self, account: &Account, place: Place) -> Value {
        json!({
            "address": account.address,
            "language": account.language,
            "blocked": self.blocked(account, place).map(|e| e.code),
        })
    }
}

pub(crate) type Shared = State<Arc<App>>;
pub(crate) type Answer = Result<Json<Value>, Error>;

/// For requests that carry a whole conversation.
const LONG_BODY: usize = 4 << 20;

pub fn router(app: Arc<App>, way: Way) -> Router {
    Router::new()
        .route("/api/terms", get(terms).post(accept_terms))
        .route("/api/auth/challenge", post(challenge))
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/logout-everywhere", post(logout_everywhere))
        .route("/api/auth/logins", get(logins))
        .route("/api/auth/logins/{id}", axum::routing::delete(logout_login))
        .route("/api/me", get(me).patch(set_language))
        .route("/api/balance", get(balance::show).patch(balance::pay_with))
        .route("/api/balance/wallet", get(balance::wallet))
        .route("/api/balance/open", post(balance::open))
        .route("/api/balance/top-up", post(balance::top_up))
        .route("/api/balance/withdraw", post(balance::withdraw))
        .route(
            "/api/chats",
            get(chats).post(create_chat).delete(delete_all_chats),
        )
        .route("/api/chats/{id}", patch(rename_chat).delete(delete_chat))
        .route("/api/chats/{id}/messages", get(messages))
        .route(
            "/api/chat",
            post(chat::ask).layer(DefaultBodyLimit::max(LONG_BODY)),
        )
        .route(
            "/api/estimate",
            post(chat::estimate).layer(DefaultBodyLimit::max(LONG_BODY)),
        )
        // Small questions, big answers: the default limit is for the request only.
        .route("/api/images", post(chat::picture))
        .route("/api/referrals", get(referrals::show).post(referrals::came))
        .route("/api/receipts", get(chat::receipts))
        .route("/api/receipts/{id}", get(chat::receipt))
        .route("/api/keys", get(api::keys).post(api::create))
        .route("/api/keys/{id}", patch(api::rename).delete(api::revoke))
        .route("/v1/models", get(api::models))
        .route("/v1/balance", get(api::balance).patch(api::pay_with))
        .route(
            "/v1/chat/completions",
            post(api::completions).layer(DefaultBodyLimit::max(LONG_BODY)),
        )
        .route("/v1/images/generations", post(api::images))
        .fallback(async || nothing())
        .method_not_allowed_fallback(async || {
            error(
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "This address does not take this method.",
            )
        })
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(middleware::from_fn_with_state((app.clone(), way), enter))
        .layer(middleware::from_fn_with_state(app.clone(), other_pages))
        .with_state(app)
}

fn nothing() -> Error {
    error(
        StatusCode::NOT_FOUND,
        "not_found",
        "There is nothing at this address.",
    )
}

#[derive(Debug)]
pub struct Error {
    status: StatusCode,
    code: &'static str,
    message: String,
    /// The same sentence in other languages (texts.rs), and what goes into its gaps.
    text: &'static str,
    gaps: Vec<String>,
    /// Why the check before sending refused the request.
    reason: Option<&'static str>,
}

pub(crate) fn error(status: StatusCode, code: &'static str, message: &str) -> Error {
    Error {
        status,
        code,
        message: message.into(),
        text: code,
        gaps: vec![],
        reason: None,
    }
}

impl Error {
    /// For programs, which show the message as it is. The site has its own texts.
    pub(crate) fn in_language(mut self, language: &str) -> Self {
        if let Some(text) = texts::get(self.text, language) {
            self.message = self
                .gaps
                .iter()
                .enumerate()
                .fold(text.into(), |t, (n, gap)| {
                    t.replace(&format!("{{{n}}}"), gap)
                });
        }
        self
    }

    /// Refused by the check before sending (screen.rs): code `content_refused` as
    /// for the model's own refusal, and `reason` with the rule.
    pub(crate) fn refused(reason: Reason) -> Self {
        let (text, english) = reason.text();
        let mut e = error(StatusCode::BAD_REQUEST, "content_refused", english).with(text, vec![]);
        e.reason = Some(reason.name());
        e
    }

    pub(crate) fn code(&self) -> &'static str {
        self.code
    }

    pub(crate) fn with(mut self, text: &'static str, gaps: Vec<String>) -> Self {
        (self.text, self.gaps) = (text, gaps);
        self
    }

    /// Also the last event of a stream that breaks off.
    pub fn body(&self) -> Value {
        let kind = match self.status.as_u16() {
            401 => "authentication_error",
            403 => "permission_error",
            429 => "rate_limit_error",
            500.. => "server_error",
            _ => "invalid_request_error",
        };
        let mut body = json!({"error": {"message": self.message, "type": kind, "code": self.code, "param": null}});
        if let Some(reason) = self.reason {
            body["error"]["reason"] = json!(reason);
        }
        body
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let body = self.body();
        let mut answer = (
            self.status,
            [(header::CACHE_CONTROL, "no-store")],
            Json(body),
        )
            .into_response();
        let wait = match (self.status, self.code) {
            // A seat gets free every moment. Many programs wait so long and ask again by themselves.
            (_, "service_full" | "too_many_answers") => Some("10"),
            (StatusCode::TOO_MANY_REQUESTS, _) => Some("60"),
            _ => None,
        };
        if let Some(wait) = wait {
            answer
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static(wait));
        }
        answer
    }
}

impl From<StoreError> for Error {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::NotFound => {
                error(StatusCode::NOT_FOUND, "not_found", "This does not exist.")
            }
            StoreError::Replayed => login_expired(),
            StoreError::OtherWallet => error(
                StatusCode::CONFLICT,
                "other_wallet",
                "This wallet has its own account. Connect the wallet of this account, or log out first.",
            ),
            StoreError::NotAccepted => wallet_not_accepted(),
            StoreError::ChannelExists => error(
                StatusCode::CONFLICT,
                "channel_exists",
                "You already have a balance in this currency. Top it up, or wait until its withdrawal ends.",
            ),
            StoreError::TooManyOffers => error(
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_requests",
                "Too many attempts to open a balance. Try again in an hour.",
            ),
            StoreError::TooManyChats => too_many_chats(),
            StoreError::Sealed => internal("stored data does not open with its key"),
            StoreError::Sql(e) => internal(&e.to_string()),
        }
    }
}

impl From<NameError> for Error {
    fn from(e: NameError) -> Self {
        match e {
            NameError::Empty => error(StatusCode::BAD_REQUEST, "name_empty", "Type a name."),
            NameError::TooLong => error(
                StatusCode::BAD_REQUEST,
                "name_too_long",
                "The name is too long.",
            ),
        }
    }
}

impl From<Fault> for Error {
    fn from(e: Fault) -> Self {
        match e {
            Fault::Request(what) => error(StatusCode::BAD_REQUEST, "invalid_request", what),
            Fault::ContextTooLong => error(
                StatusCode::BAD_REQUEST,
                "context_length_exceeded",
                "The prompt is too long for this model.",
            ),
            Fault::Content => error(
                StatusCode::BAD_REQUEST,
                "content_refused",
                "This request breaks the content rules. You were not charged.",
            ),
            Fault::Unavailable => error(
                StatusCode::SERVICE_UNAVAILABLE,
                "upstream_unavailable",
                "The model is temporarily unavailable. You were not charged.",
            ),
            Fault::Broken => error(
                StatusCode::BAD_GATEWAY,
                "upstream_error",
                "The model did not answer properly. You were not charged.",
            ),
            Fault::Cut => error(
                StatusCode::BAD_GATEWAY,
                "upstream_error",
                "The answer was interrupted. You pay only for the part you received.",
            )
            .with("cut", vec![]),
        }
    }
}

impl From<Refusal> for Error {
    fn from(e: Refusal) -> Self {
        match e {
            Refusal::NotEnoughMoney { needed, available } => {
                let (needed, left) = (
                    dollars(needed, true),
                    format!("{} USD", dollars(available, false)),
                );
                error(
                    StatusCode::PAYMENT_REQUIRED,
                    "insufficient_balance",
                    &format!(
                        "Not enough money for this request: about {needed} USD needed, {left} left. Top up at krimonai.ton."
                    ),
                )
                .with("insufficient_balance", vec![needed, left])
            }
            Refusal::ContextTooLong { input, limit } => error(
                StatusCode::BAD_REQUEST,
                "context_length_exceeded",
                &format!("The prompt is about {input} tokens; the model's limit is {limit}."),
            )
            .with("too_long", vec![input.to_string(), limit.to_string()]),
        }
    }
}

impl From<NoMoney> for Error {
    fn from(e: NoMoney) -> Self {
        match e {
            NoMoney::NoChannel => error(
                StatusCode::PAYMENT_REQUIRED,
                "channel_required",
                "There is no money here yet. Top up at krimonai.ton.",
            ),
            NoMoney::Short { needed, left } => {
                let needed = dollars(needed, true);
                let left: Vec<_> = left
                    .iter()
                    .map(|(asset, usd)| (dollars(*usd, false), asset.label()))
                    .collect();
                let told: Vec<_> = left
                    .iter()
                    .map(|(usd, asset)| format!("{usd} USD left in {asset}"))
                    .collect();
                let short: Vec<_> = left
                    .iter()
                    .map(|(usd, asset)| format!("{usd} USD ({asset})"))
                    .collect();
                error(
                    StatusCode::PAYMENT_REQUIRED,
                    "insufficient_balance",
                    &format!(
                        "Not enough money for this request: about {needed} USD needed, {}. Top up at krimonai.ton.",
                        told.join(" and ")
                    ),
                )
                .with("insufficient_balance", vec![needed, short.join(", ")])
            }
            NoMoney::BothNeeded {
                needed,
                main,
                other,
            } => {
                let gaps = vec![
                    main.0.label().to_owned(),
                    dollars(main.1, false),
                    dollars(needed, true),
                    other.0.label().to_owned(),
                    dollars(other.1, false),
                ];
                error(
                    StatusCode::PAYMENT_REQUIRED,
                    "both_channels_needed",
                    &format!(
                        "The main channel, {0}, has {1} USD, and this request needs about {2} USD. It can be paid from both channels: {0} first until it is empty, then {3}, which has {4} USD. Ask the person. If they agree, send the same request again with \"both_channels\": true. If not, nothing is charged; they can top up at krimonai.ton.",
                        gaps[0], gaps[1], gaps[2], gaps[3], gaps[4]
                    ),
                )
                .with("both_channels_needed", gaps)
            }
            NoMoney::ContextTooLong(refusal) => refusal.into(),
            NoMoney::NoRate => balance::no_rate(),
            NoMoney::Paused => error(
                StatusCode::SERVICE_UNAVAILABLE,
                "payments_paused",
                "Payments are delayed on the TON network. Your money is safe. Try again in a few minutes.",
            ),
        }
    }
}

impl From<JsonRejection> for Error {
    fn from(e: JsonRejection) -> Self {
        // The parser's own text may quote the request.
        error(
            e.status(),
            "invalid_request",
            "The request body is not valid.",
        )
    }
}

impl From<PathRejection> for Error {
    fn from(_: PathRejection) -> Self {
        // The parser's own text names the Rust type.
        error(StatusCode::NOT_FOUND, "not_found", "This does not exist.")
    }
}

/// `what` goes to the server log: never a name, an address or a text.
pub(crate) fn internal(what: &str) -> Error {
    eprintln!("internal error: {what}");
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal_error",
        "Something broke on our side. Try again.",
    )
}

pub(crate) fn too_many_answers(most: usize) -> Error {
    error(
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_answers",
        &format!("You already have {most} answers running, the most for one account. You were not charged. Wait until one of them ends."),
    )
    .with("too_many_answers", vec![most.to_string()])
}

pub(crate) fn too_many_chats() -> Error {
    let most = crate::store::MOST_CHATS;
    error(
        StatusCode::CONFLICT,
        "too_many_chats",
        &format!("You have {most} chats, the most for one account. Delete one to start another."),
    )
    .with("too_many_chats", vec![most.to_string()])
}

fn login_expired() -> Error {
    error(
        StatusCode::UNAUTHORIZED,
        "login_expired",
        "This login request is too old. Connect the wallet again.",
    )
}

fn terms_required() -> Error {
    error(
        StatusCode::CONFLICT,
        "terms_required",
        "Read and accept the current Terms at krimonai.ton to continue.",
    )
}

/// New Terms, for a program with an API key: 403 `terms_updated`, a stable code to act on.
/// The site keeps `terms_required` and its sheet. Other reasons stay as they are.
pub(crate) fn for_program(reason: Error) -> Error {
    if reason.code != "terms_required" {
        return reason;
    }
    error(
        StatusCode::FORBIDDEN,
        "terms_updated",
        "Terms and Privacy were updated. Sign in again at krimonai.ton to continue.",
    )
}

pub(crate) fn wallet_not_accepted() -> Error {
    error(
        StatusCode::FORBIDDEN,
        "wallet_not_accepted",
        "This wallet cannot be used here.",
    )
}

fn region_not_supported() -> Error {
    error(
        StatusCode::FORBIDDEN,
        "region_not_supported",
        "KrimonAi is not available for your IP address. If you are not in a restricted region, turn off your VPN or \
         proxy and try again. You can always withdraw your money.",
    )
}

/// Every request passes here: limits, and the visitor's place for the handlers.
async fn enter(
    State((app, way)): State<(Arc<App>, Way)>,
    mut request: Request,
    next: Next,
) -> Response {
    let (visitor, now) = (access::visitor(request.headers(), way), now());
    let place = app.place(request.headers(), way);
    let country = app.country(request.headers(), way);
    request.extensions_mut().insert(place);
    request.extensions_mut().insert(country);
    request.extensions_mut().insert(access::Visitor(visitor));
    let ok = app.limits.allow("all", visitor, access::ALL, now)
        && (!request.uri().path().starts_with("/api/auth/")
            || app.limits.allow("login", visitor, access::LOGIN, now));
    if ok {
        next.run(request).await
    } else {
        error(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_requests",
            "Too many requests. Try again in a minute.",
        )
        .into_response()
    }
}

/// Lets the pages of our site, which have another address, call us (CORS). A program
/// sends no `Origin` and is not affected. The login travels in a header, not in a cookie,
/// so no other page can use it.
async fn other_pages(State(app): Shared, request: Request, next: Next) -> Response {
    let origin = request.headers().get(header::ORIGIN).cloned();
    let known = origin.filter(|o| o.to_str().is_ok_and(|o| app.origins.contains(o)));
    let question = request.method() == Method::OPTIONS
        && request
            .headers()
            .contains_key(header::ACCESS_CONTROL_REQUEST_METHOD);
    let mut answer = if question {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(request).await
    };
    let headers = answer.headers_mut();
    headers.append(header::VARY, HeaderValue::from_static("origin"));
    if let Some(origin) = known {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        for (name, value) in [
            (
                header::ACCESS_CONTROL_ALLOW_METHODS,
                "GET, POST, PATCH, DELETE",
            ),
            (
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                "authorization, content-type",
            ),
            (header::ACCESS_CONTROL_MAX_AGE, "7200"),
        ] {
            if question {
                headers.insert(name, HeaderValue::from_static(value));
            }
        }
        headers.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static("retry-after"),
        );
    }
    answer
}

/// SQLite blocks, so it runs outside the async threads.
pub(crate) async fn work<T: Send + 'static>(
    app: &Arc<App>,
    f: impl FnOnce(&Store) -> Result<T, StoreError> + Send + 'static,
) -> Result<T, Error> {
    let app = app.clone();
    match tokio::task::spawn_blocking(move || f(&app.store)).await {
        Ok(r) => Ok(r?),
        Err(_) => Err(internal("a database task stopped")),
    }
}

pub(crate) fn bearer(headers: &HeaderMap) -> Option<String> {
    Some(
        headers
            .get(header::AUTHORIZATION)?
            .to_str()
            .ok()?
            .strip_prefix("Bearer ")?
            .to_owned(),
    )
}

/// The account of a live session. A handler that asks for it is closed to guests.
pub(crate) struct User(pub Account);

impl FromRequestParts<Arc<App>> for User {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, Error> {
        let account = match bearer(&parts.headers) {
            Some(token) => work(app, move |s| s.session(&token, now())).await?,
            None => None,
        };
        account.map(User).ok_or_else(|| {
            error(
                StatusCode::UNAUTHORIZED,
                "session_ended",
                "Connect your wallet to continue.",
            )
        })
    }
}

// ---- login

async fn challenge(State(app): Shared) -> Json<Value> {
    let (payload, expires_at) = app.store.vault().challenge(now());
    Json(json!({"payload": payload, "expires_at": expires_at}))
}

/// What TON Connect returned, plus the version of the Terms the person confirmed (S1a).
#[derive(Deserialize)]
struct LoginBody {
    #[serde(flatten)]
    login: Login,
    terms: Option<String>,
    /// Such as `iphone-telegram`: for the list of logins. Anything else is not kept.
    device: Option<String>,
}

/// `device-app`, two short words of small letters.
fn device_name(device: Option<String>) -> Option<String> {
    let d = device?;
    let (a, b) = d.split_once('-')?;
    let word = |w: &str| (2..=12).contains(&w.len()) && w.bytes().all(|c| c.is_ascii_lowercase());
    (word(a) && word(b)).then_some(d)
}

fn refused(e: ProofError) -> Error {
    match e {
        ProofError::Invalid => error(
            StatusCode::UNAUTHORIZED,
            "invalid_proof",
            "The wallet's signature does not fit. Connect it again.",
        ),
        ProofError::WrongNetwork => error(
            StatusCode::BAD_REQUEST,
            "wrong_network",
            "The wallet is on another TON network. Switch it and connect again.",
        ),
        ProofError::Expired => error(
            StatusCode::UNAUTHORIZED,
            "login_expired",
            "This login request is too old. Check the clock of your device and connect the wallet again.",
        ),
        ProofError::UnsupportedWallet(code) => {
            eprintln!("login: unknown wallet code {code}");
            error(
                StatusCode::BAD_REQUEST,
                "wallet_not_supported",
                "This wallet version is not supported yet.",
            )
        }
    }
}

/// Why a Telegram wallet's present key is not known.
enum Live {
    /// No contract yet (or deleted): nobody can have rotated the key, the StateInit's is it.
    Missing,
    Refused(Error),
}

/// The key that Telegram's wallet has now. Without a sure answer nobody logs in.
async fn live_key(app: &App, owner: &crate::ton::Address) -> Result<[u8; 32], Live> {
    let found = match app.money.as_ref().and_then(|m| m.lookup.as_ref()) {
        Some(lookup) => lookup.live_key(owner).await,
        None => Err(NoKey::Failed("the gateway does not read the chain".into())),
    };
    found.map_err(|e| match e {
        NoKey::NotActive => Live::Missing,
        NoKey::Frozen => Live::Refused(error(
            StatusCode::BAD_REQUEST,
            "wallet_not_active",
            "This wallet is frozen in the TON network. Unfreeze it with any transaction, then connect it again.",
        )),
        NoKey::OtherCode => Live::Refused(refused(ProofError::Invalid)),
        NoKey::Failed(why) => {
            eprintln!("login: the wallet's key: {why}");
            Live::Refused(error(
                StatusCode::SERVICE_UNAVAILABLE,
                "wallet_check_unavailable",
                "The TON network does not answer, so your wallet cannot be checked. Try again in a minute.",
            ))
        }
    })
}

async fn login(
    State(app): Shared,
    Extension(place): Extension<Place>,
    headers: HeaderMap,
    body: Result<Json<LoginBody>, JsonRejection>,
) -> Answer {
    let Json(LoginBody {
        login,
        terms,
        device,
    }) = body?;
    let device = device_name(device);
    if terms.as_ref() != Some(&app.terms) {
        return Err(terms_required());
    }
    let now = now();
    let expires = app
        .store
        .vault()
        .check_challenge(&login.proof.payload, now)
        .ok_or_else(login_expired)?;
    let address = match proof::verify(&login, &app.domains, app.network, now).map_err(refused)? {
        Checked::Done(address) => address,
        Checked::NeedsLiveKey(proof) => match live_key(&app, proof.address()).await {
            Ok(key) => proof.finish(&key).map_err(refused)?,
            // No contract yet: the key in the StateInit is the wallet's own.
            Err(Live::Missing) => proof.finish_new().map_err(refused)?,
            Err(Live::Refused(e)) => return Err(e),
        },
    };
    let (current, address, terms) = (bearer(&headers), address.to_string(), app.terms.clone());
    let listed = app.listed.contains(&address);
    // An account made earlier still opens everywhere: its owner may want the money out.
    let far = matches!(place, Place::Refused | Place::Unknown);
    let s = work(&app, move |s| {
        match s.log_in(
            &address,
            (&login.proof.payload, expires),
            current.as_deref(),
            &terms,
            listed || far,
            now,
        ) {
            Err(StoreError::NotAccepted) if !listed => Ok(None),
            Ok(session) => {
                if let Some(d) = &device {
                    s.set_device(&session.token, d)?;
                }
                Ok(Some(session))
            }
            Err(e) => Err(e),
        }
    })
    .await?
    .ok_or_else(region_not_supported)?;
    Ok(Json(
        json!({"token": s.token, "expires_at": s.expires_at, "account": app.describe_named(&s.account, place).await}),
    ))
}

async fn logout(State(app): Shared, headers: HeaderMap) -> Answer {
    if let Some(token) = bearer(&headers) {
        work(&app, move |s| s.log_out(&token)).await?;
    }
    Ok(Json(json!({})))
}

/// The account's logins, for the profile: device, when, and which one asks.
async fn logins(State(app): Shared, User(account): User, headers: HeaderMap) -> Answer {
    let token = bearer(&headers).unwrap_or_default();
    let list = work(&app, move |s| s.logins(&account, &token, now())).await?;
    Ok(Json(json!({"data": list})))
}

/// Ends another login of the same account. Its wallet stays connected: only the wallet can
/// let our site go.
async fn logout_login(
    State(app): Shared,
    User(account): User,
    id: Result<Path<i64>, PathRejection>,
) -> Answer {
    let Path(id) = id?;
    if work(&app, move |s| s.log_out_login(&account, id)).await? {
        Ok(Json(json!({})))
    } else {
        Err(error(
            StatusCode::NOT_FOUND,
            "not_found",
            "There is no such login.",
        ))
    }
}

async fn logout_everywhere(State(app): Shared, User(account): User) -> Answer {
    work(&app, move |s| s.log_out_everywhere(&account)).await?;
    Ok(Json(json!({})))
}

async fn me(
    State(app): Shared,
    Extension(place): Extension<Place>,
    User(account): User,
) -> Json<Value> {
    Json(app.describe_named(&account, place).await)
}

async fn terms(State(app): Shared) -> Json<Value> {
    Json(json!({"version": app.terms}))
}

#[derive(Deserialize)]
struct Terms {
    version: String,
}

async fn accept_terms(
    State(app): Shared,
    Extension(place): Extension<Place>,
    User(mut account): User,
    body: Result<Json<Terms>, JsonRejection>,
) -> Answer {
    let Json(Terms { version }) = body?;
    if version != app.terms {
        return Err(terms_required());
    }
    account.terms = Some(version.clone());
    let answer = app.describe_named(&account, place).await;
    work(&app, move |s| s.accept_terms(&account, &version, now())).await?;
    Ok(Json(answer))
}

#[derive(Deserialize)]
struct Settings {
    language: String,
}

async fn set_language(
    State(app): Shared,
    Extension(place): Extension<Place>,
    User(mut account): User,
    body: Result<Json<Settings>, JsonRejection>,
) -> Answer {
    let Json(Settings { language }) = body?;
    if !LANGUAGES.contains(&language.as_str()) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "unknown_language",
            "Choose en, ru or zh.",
        ));
    }
    account.language = language;
    let answer = app.describe_named(&account, place).await;
    work(&app, move |s| s.set_language(&account, &account.language)).await?;
    Ok(Json(answer))
}

// ---- chats

#[derive(Deserialize)]
struct Title {
    title: String,
}

async fn chats(State(app): Shared, User(account): User) -> Answer {
    Ok(Json(
        json!({"chats": work(&app, move |s| s.chats(&account)).await?}),
    ))
}

async fn create_chat(
    State(app): Shared,
    User(account): User,
    body: Result<Json<Title>, JsonRejection>,
) -> Answer {
    let title = names::clean(&body?.title, names::CHAT)?;
    Ok(Json(json!(
        work(&app, move |s| s.create_chat(&account, &title, now())).await?
    )))
}

async fn rename_chat(
    State(app): Shared,
    User(account): User,
    Path(id): Path<String>,
    body: Result<Json<Title>, JsonRejection>,
) -> Answer {
    let title = names::clean(&body?.title, names::CHAT)?;
    let answer = json!({"id": id, "title": title});
    work(&app, move |s| s.rename_chat(&account, &id, &title)).await?;
    Ok(Json(answer))
}

async fn delete_chat(State(app): Shared, User(account): User, Path(id): Path<String>) -> Answer {
    work(&app, move |s| s.delete_chat(&account, &id)).await?;
    Ok(Json(json!({})))
}

async fn delete_all_chats(State(app): Shared, User(account): User) -> Answer {
    work(&app, move |s| s.delete_all_chats(&account)).await?;
    Ok(Json(json!({})))
}

/// Where a page of a long list starts: after this id, or at the newest end.
#[derive(Deserialize)]
pub(crate) struct Page {
    pub before: Option<String>,
}

/// The newest page comes first; inside a page the oldest message comes first.
async fn messages(
    State(app): Shared,
    User(account): User,
    Path(id): Path<String>,
    Query(page): Query<Page>,
) -> Answer {
    let (list, more) = work(&app, move |s| {
        s.message_page(&account, &id, page.before.as_deref())
    })
    .await?;
    let list: Vec<_> = list.iter().map(|m| chat::describe(&app, m)).collect();
    Ok(Json(json!({"messages": list, "more": more})))
}
