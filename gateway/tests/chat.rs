//! Slice 5 with a made-up model source on localhost: the site's chat, receipts, API keys
//! and the API. A wallet's login is tested in gateway.rs; here the store makes sessions.

use std::{
    collections::{HashSet, VecDeque},
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{Router, body::Body, http::Request};
use ed25519_dalek::SigningKey;
use http_body_util::BodyExt;
use kai_gateway::{
    access::Way,
    asset::{Asset, ONE_USD},
    balance::Money,
    channel::{Jetton, State},
    countries::Countries,
    http::{self, App},
    ledger::Offer,
    models::Models,
    now,
    pricing::Fee,
    proof, random,
    regions::Regions,
    screen::{self, Screen},
    store::{Account, Store},
    ton::Address,
    upstream::{Source, Timeouts, Upstream},
    vault::Vault,
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::sleep,
};
use tower::ServiceExt;

const SITE: &str = "tonsite://site.example";
const MODEL: &str = "kai-example";
/// A price in pUSD for tokens at the example's prices, 4% overhead and our fee.
fn price(input: u64, output: u64) -> u64 {
    (input * 250_000 + output * 1_000_000) * 10_400 / 10_000 * 11_200 / 10_000
}

// ---- the fake source

#[derive(Clone)]
enum Step {
    Send(String),
    /// Bytes that are no text, such as a picture.
    Raw(Vec<u8>),
    Wait(u64),
}
use Step::{Raw, Send, Wait};

#[derive(Clone, Default)]
struct Fake {
    scripts: Arc<Mutex<VecDeque<Vec<Step>>>>,
    asked: Arc<Mutex<Vec<Value>>>,
    /// The method and path of every request, as `POST /v1/chat/completions`.
    paths: Arc<Mutex<Vec<String>>>,
    /// Callers who hung up before their script was over.
    dropped: Arc<Mutex<u32>>,
}

impl Fake {
    fn will(&self, script: Vec<Step>) {
        self.scripts.lock().unwrap().push_back(script);
    }

    fn asked(&self) -> Vec<Value> {
        self.asked.lock().unwrap().clone()
    }

    async fn start(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/v1", listener.local_addr().unwrap());
        let fake = self.clone();
        tokio::spawn(async move {
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                tokio::spawn(fake.clone().serve(socket));
            }
        });
        base
    }

    async fn serve(self, mut socket: TcpStream) {
        let mut got = Vec::new();
        let body: Value = loop {
            let mut part = [0; 4096];
            let n = socket.read(&mut part).await.unwrap_or(0);
            if n == 0 {
                return;
            }
            got.extend_from_slice(&part[..n]);
            let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            // A GET has no body: the gateway loads a picture behind a link.
            if got.starts_with(b"GET ") {
                break Value::Null;
            }
            if let Ok(body) = serde_json::from_slice(&got[at + 4..]) {
                break body;
            }
        };
        let line = String::from_utf8_lossy(&got[..got.iter().position(|b| *b == b'\r').unwrap()]);
        let path = line.rsplit_once(' ').map_or("", |(p, _)| p).to_owned();
        self.paths.lock().unwrap().push(path);
        self.asked.lock().unwrap().push(body);
        let script = self
            .scripts
            .lock()
            .unwrap()
            .pop_front()
            .expect("a script for every request");
        for step in script {
            let mut rest = [0; 1];
            let gone = match step {
                Send(text) => socket.write_all(text.as_bytes()).await.is_err(),
                Raw(bytes) => socket.write_all(&bytes).await.is_err(),
                Wait(ms) => tokio::select! {
                    n = socket.read(&mut rest) => matches!(n, Ok(0) | Err(_)),
                    () = sleep(Duration::from_millis(ms)) => false,
                },
            };
            if gone {
                *self.dropped.lock().unwrap() += 1;
                return;
            }
        }
    }
}

fn chunk(text: &str) -> Step {
    Send(format!("{:x}\r\n{text}\r\n", text.len()))
}

fn word(text: &str) -> Step {
    chunk(&format!(
        "data: {}\n\n",
        json!({"choices": [{"delta": {"content": text}, "finish_reason": null}]})
    ))
}

fn begin() -> Step {
    Send("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n".into())
}

fn finish(reason: &str, input: u64, output: u64) -> Step {
    let last = json!({"choices": [{"delta": {}, "finish_reason": reason}]});
    let usage =
        json!({"choices": [], "usage": {"prompt_tokens": input, "completion_tokens": output}});
    chunk(&format!(
        "data: {last}\n\ndata: {usage}\n\ndata: [DONE]\n\n"
    ))
}

fn end() -> Step {
    Send("0\r\n\r\n".into())
}

fn streamed(text: &str, input: u64, output: u64) -> Vec<Step> {
    vec![begin(), word(text), finish("stop", input, output), end()]
}

fn whole(status: &str, body: Value) -> Vec<Step> {
    let body = body.to_string();
    vec![Send(format!(
        "HTTP/1.1 {status}\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    ))]
}

fn answered(text: &str) -> Value {
    json!({
        "choices": [{"message": {"role": "assistant", "content": text}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 20, "completion_tokens": 5},
    })
}

// ---- the gateway

struct Site {
    app: Arc<App>,
    router: Router,
    fake: Fake,
    /// The fake source's address, as `http://127.0.0.1:<port>/v1`.
    base: String,
    token: String,
    account: Account,
}

async fn site() -> Site {
    site_with(None, Way::Ton, false).await
}

/// With the check before sending: the fake gets the check first, then the request.
async fn screened() -> Site {
    site_with(None, Way::Ton, true).await
}

async fn site_with(regions: Option<Regions>, way: Way, screen: bool) -> Site {
    site_full(regions, None, way, screen).await
}

async fn site_full(
    regions: Option<Regions>,
    countries: Option<Countries>,
    way: Way,
    screen: bool,
) -> Site {
    let fake = Fake::default();
    let short = Timeouts {
        connect: Duration::from_secs(2),
        silence: Duration::from_millis(600),
        total: Duration::from_secs(5),
        beat: Duration::from_millis(100),
    };
    let base = fake.start().await;
    let upstream = Upstream::new(&base, "key", short).unwrap();
    let address = base.clone();
    let screen =
        screen.then(|| Screen::new(&base, "key", "check", Duration::from_secs(2)).unwrap());
    let models =
        Models::parse(include_str!("../models.example.json")).unwrap_or_else(|e| panic!("{e}"));
    let any = Address::parse(&format!("0:{}", "ab".repeat(32))).unwrap();
    let money = Money {
        key: SigningKey::from_bytes(&[1; 32]),
        operator: any,
        ops_wallet: any,
        treasury: any,
        usdt: Jetton::usdt(),
        exempt: HashSet::new(),
        rates: Default::default(),
        testnet: false,
        close_timeout: kai_gateway::channel::CLOSE_TIMEOUT,
        lookup: None,
    };
    money.rates.set(0, ONE_USD / 2, now());
    money.rates.set(1, ONE_USD / 2, now());
    let app = Arc::new(App {
        store: Store::open(Path::new(":memory:"), Vault::new(&[7; 32])).unwrap(),
        domains: vec![],
        network: proof::MAINNET,
        terms: "1".into(),
        listed: HashSet::new(),
        regions,
        countries,
        limits: Default::default(),
        source: Some(Source {
            models,
            upstream,
            overhead: 400,
            state: None,
            screen,
        }),
        money: Some(money),
        origins: [SITE.to_owned()].into(),
        site: vec![
            "tonsite://krimonai.ton/".into(),
            "https://example.com/".into(),
        ],
        busy: Default::default(),
        seats: Default::default(),
    });
    let (token, account) = person(&app);
    Site {
        router: http::router(app.clone(), way),
        app,
        fake,
        base: address,
        token,
        account,
    }
}

fn person(app: &App) -> (String, Account) {
    let wallet = format!("0:{}", hex::encode(random::<32>()));
    let challenge = hex::encode(random::<8>());
    let s = app
        .store
        .log_in(&wallet, (&challenge, now() + 600), None, "1", false, now())
        .unwrap();
    (s.token, s.account)
}

impl Site {
    fn fund(&self, asset: Asset, units: u64) -> String {
        let address = format!("0:{}", hex::encode(random::<32>()));
        let offer = Offer {
            address: &address,
            asset,
            fee: Fee::Standard,
            max_deposit: 1_000_000_000_000,
            params: [5; 32],
            session: &SigningKey::from_bytes(&random()),
            referrer: None,
            valid_until: now() + 600,
        };
        self.app.store.offer(&self.account, &offer, now()).unwrap();
        self.seen(&address, units, 0);
        address
    }

    /// What the chain shows.
    fn seen(&self, address: &str, deposited: u64, settled: u64) {
        let state = State {
            params: [5; 32],
            deposited,
            settled,
            owed: 0,
            close_requested_at: 0,
            active: true,
        };
        self.app
            .store
            .observe(address, Some(&state), now())
            .unwrap();
    }

    fn request(&self, method: &str, path: &str, token: &str, body: Option<Value>) -> Request<Body> {
        let mut r = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json");
        if !token.is_empty() {
            r = r.header("authorization", format!("Bearer {token}"));
        }
        r.body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
            .unwrap()
    }

    async fn call_as(
        &self,
        token: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let answer = self
            .router
            .clone()
            .oneshot(self.request(method, path, token, body))
            .await
            .unwrap();
        let status = answer.status().as_u16();
        let bytes = answer.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or_else(|_| panic!("{bytes:?}")),
        )
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        self.call_as(&self.token, method, path, body).await
    }

    async fn get(&self, path: &str) -> Value {
        let (status, answer) = self.call("GET", path, None).await;
        assert_eq!(status, 200, "{answer}");
        answer
    }

    /// The events of a stream, without `[DONE]`, and whether that came.
    async fn events(&self, token: &str, path: &str, body: Value) -> (Vec<Value>, bool) {
        let answer = self
            .router
            .clone()
            .oneshot(self.request("POST", path, token, Some(body)))
            .await
            .unwrap();
        assert_eq!(
            answer.headers()["content-type"],
            "text/event-stream",
            "{}",
            answer.status()
        );
        assert_eq!(answer.headers()["x-accel-buffering"], "no");
        let bytes = answer.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        let data: Vec<_> = text
            .split("\n\n")
            .filter_map(|e| e.strip_prefix("data: "))
            .collect();
        let done = data.last() == Some(&"[DONE]");
        (
            data.into_iter()
                .filter(|d| *d != "[DONE]")
                .map(|d| serde_json::from_str(d).unwrap())
                .collect(),
            done,
        )
    }

    async fn say(&self, chat: Option<&str>, content: &str) -> Vec<Value> {
        let (events, done) = self
            .events(&self.token, "/api/chat", ask(chat, content))
            .await;
        assert!(done, "{events:?}");
        events
    }

    /// Free money in pUSD over all channels, and what running requests hold.
    fn money(&self) -> (u128, u128) {
        let channels = self.app.store.channels(&self.account).unwrap();
        (
            channels.iter().map(|c| c.charged).sum(),
            channels.iter().map(|c| c.held).sum(),
        )
    }

    /// Waits until nothing is held: the last request is over.
    async fn settle_down(&self) {
        for _ in 0..200 {
            if self.money().1 == 0 {
                return;
            }
            sleep(Duration::from_millis(10)).await;
        }
        panic!("a hold stays");
    }

    async fn newest_receipt(&self) -> Value {
        self.settle_down().await;
        self.get("/api/receipts").await["receipts"][0].clone()
    }

    async fn key(&self) -> String {
        let (status, key) = self
            .call("POST", "/api/keys", Some(json!({"name": "Dictator"})))
            .await;
        assert_eq!(status, 200, "{key}");
        key["key"].as_str().unwrap().into()
    }
}

fn ask(chat: Option<&str>, content: &str) -> Value {
    json!({"chat": chat, "model": MODEL, "content": content})
}

fn text(events: &[Value]) -> String {
    events
        .iter()
        .filter_map(|e| e["choices"][0]["delta"]["content"].as_str())
        .collect()
}

fn usd(pusd: u64) -> String {
    kai_gateway::pricing::exact(pusd)
}

fn code(answer: &(u16, Value)) -> (u16, &str) {
    (
        answer.0,
        answer.1["error"]["code"].as_str().unwrap_or("none"),
    )
}

// ---- the chat on the site

#[tokio::test]
async fn a_question_its_answer_and_the_receipt() {
    let s = site().await;
    let channel = s.fund(Asset::Usdt, 1_000_000);
    s.fake.will(streamed("A contract.", 1_000, 400));
    let events = s.say(None, "  Explain payment channels  ").await;
    let [hello, .., last] = &events[..] else {
        panic!()
    };
    let chat = hello["chat"].as_str().unwrap();
    assert_eq!(
        (&hello["title"], &hello["question"]["content"]),
        (
            &json!("Explain payment channels"),
            &json!("Explain payment channels")
        )
    );
    assert_eq!(text(&events), "A contract.");
    let receipt = &last["receipt"];
    assert_eq!(receipt["usd"], usd(price(1_000, 400)));
    assert_eq!(
        (&receipt["input_usd"], &receipt["output_usd"]),
        (&json!(usd(price(1_000, 0))), &json!(usd(price(0, 400))))
    );
    assert_eq!(
        (&receipt["asset"], &receipt["from"], &receipt["settled"]),
        (&json!("usdt"), &json!("site"), &json!(false))
    );
    assert_eq!(
        (&last["answer"]["ending"], &last["answer"]["receipt"]),
        (&json!("whole"), receipt)
    );

    // The model got the note, little thinking, and no more tokens than the money pays for.
    let got = &s.fake.asked()[0];
    assert_eq!(
        (&got["reasoning_effort"], &got["messages"][0]["role"]),
        (&json!("low"), &json!("system"))
    );
    assert_eq!(
        got["messages"][1],
        json!({"role": "user", "content": "Explain payment channels"})
    );
    assert_eq!(got["messages"].as_array().unwrap().len(), 2);

    // The next question carries the chat.
    s.fake.will(streamed("合约。", 1_100, 10));
    let mut more = ask(Some(chat), "And in Chinese?");
    more["reasoning_effort"] = json!("high");
    let (events, _) = s.events(&s.token, "/api/chat", more).await;
    assert_eq!(
        (&events[0]["chat"], &events[0]["title"]),
        (&json!(chat), &Value::Null)
    );
    let got = &s.fake.asked()[1];
    assert_eq!(got["reasoning_effort"], "high");
    let said: Vec<_> = got["messages"].as_array().unwrap()[1..]
        .iter()
        .map(|m| m["content"].as_str().unwrap())
        .collect();
    assert_eq!(
        said,
        ["Explain payment channels", "A contract.", "And in Chinese?"]
    );

    let saved = s.get(&format!("/api/chats/{chat}/messages")).await;
    assert_eq!(
        (saved["messages"].as_array().unwrap().len(), &saved["more"]),
        (4, &json!(false))
    );
    assert_eq!(&saved["messages"][1]["receipt"], receipt);
    assert_eq!(saved["messages"][0]["receipt"], Value::Null);

    // The receipts add up to what the channel owes, and a settlement marks them.
    let list = s.get("/api/receipts").await;
    let units: u64 = list["receipts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["units"].as_u64().unwrap())
        .sum();
    assert_eq!(units as u128, s.money().0 / 1_000_000_000);
    s.seen(&channel, 1_000_000, units);
    let id = receipt["id"].as_str().unwrap();
    assert_eq!(s.get(&format!("/api/receipts/{id}")).await["settled"], true);

    // Nobody else sees any of it, and cannot write there.
    let (stranger, _) = person(&s.app);
    assert_eq!(
        s.call_as(&stranger, "GET", &format!("/api/receipts/{id}"), None)
            .await
            .0,
        404
    );
    assert_eq!(
        s.call_as(
            &stranger,
            "GET",
            &format!("/api/receipts?before={id}"),
            None
        )
        .await
        .0,
        404
    );
    assert_eq!(
        s.call_as(&stranger, "GET", "/api/receipts", None).await.1["receipts"],
        json!([])
    );
    assert_eq!(
        s.call_as(&stranger, "POST", "/api/chat", Some(ask(Some(chat), "hi")))
            .await
            .0,
        404
    );
    assert_eq!(
        s.call_as("", "POST", "/api/chat", Some(ask(None, "hi")))
            .await
            .0,
        401
    );
}

#[tokio::test]
async fn a_refused_request_leaves_nothing_behind() {
    let s = site().await;
    let hi = || Some(ask(None, "hi"));
    assert_eq!(
        code(&s.call("POST", "/api/chat", hi()).await),
        (402, "channel_required")
    );
    s.fund(Asset::Usdt, 100);
    assert_eq!(
        code(&s.call("POST", "/api/chat", hi()).await),
        (402, "insufficient_balance")
    );
    s.fund(Asset::Gram, 10_000_000_000);
    let no_model = json!({"model": "acme/model", "content": "hi"});
    assert_eq!(
        code(&s.call("POST", "/api/chat", Some(no_model)).await),
        (404, "model_not_found")
    );
    assert_eq!(
        code(
            &s.call(
                "POST",
                "/api/chat",
                Some(ask(None, &"word ".repeat(150_000)))
            )
            .await
        ),
        (400, "context_length_exceeded")
    );
    assert_eq!(
        code(
            &s.call("POST", "/api/chat", Some(ask(None, &"a".repeat(5 << 20))))
                .await
        ),
        (413, "invalid_request")
    );
    for bad in [
        ask(None, " \n"),
        json!({"model": MODEL}),
        json!({"content": "hi"}),
    ] {
        assert_eq!(
            code(&s.call("POST", "/api/chat", Some(bad)).await).1,
            "invalid_request"
        );
    }
    assert_eq!(s.fake.asked().len(), 0, "nobody asked the model");

    // It fails before the first word, in every way.
    let policy = json!({"error": {"code": "content_policy_violation", "message": "acme"}});
    for (script, expected) in [
        (
            whole("503 Service Unavailable", json!({})),
            (503, "upstream_unavailable"),
        ),
        (whole("400 Bad Request", policy), (400, "content_refused")),
        (vec![begin()], (502, "upstream_error")),
        (
            vec![
                begin(),
                chunk("data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n"),
            ],
            (502, "upstream_error"),
        ),
    ] {
        s.fake.will(script);
        assert_eq!(code(&s.call("POST", "/api/chat", hi()).await), expected);
    }
    s.settle_down().await;
    assert_eq!(s.money(), (0, 0));
    assert_eq!(s.get("/api/chats").await["chats"], json!([]));
    assert_eq!(s.get("/api/receipts").await["receipts"], json!([]));

    s.app.store.accept_terms(&s.account, "0", now()).unwrap();
    assert_eq!(
        code(&s.call("POST", "/api/chat", hi()).await),
        (409, "terms_required")
    );
}

#[tokio::test]
async fn a_slow_start_shows_signs_of_life() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    s.fake.will(vec![
        begin(),
        Wait(350),
        word("Here."),
        finish("length", 20, 5),
        end(),
    ]);
    let request = s.request("POST", "/api/chat", &s.token, Some(ask(None, "hi")));
    let answer = s.router.clone().oneshot(request).await.unwrap();
    let raw = String::from_utf8(
        answer
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    assert!(
        raw.starts_with("data: {\"chat\"") && raw.matches(": wait\n\n").count() >= 2,
        "{raw}"
    );
    assert!(
        raw.contains("Here.")
            && raw.contains("\"ending\":\"limit\"")
            && raw.ends_with("data: [DONE]\n\n")
    );

    // If it fails after that, the question is saved and can be asked again.
    s.fake.will(vec![begin(), Wait(1_000)]);
    let (events, done) = s.events(&s.token, "/api/chat", ask(None, "again?")).await;
    assert_eq!(
        (events.len(), &events[1]["error"]["code"], done),
        (2, &json!("upstream_unavailable"), false)
    );
    s.settle_down().await;
    let chat = events[0]["chat"].as_str().unwrap();
    assert_eq!(
        s.get("/api/receipts").await["receipts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    s.fake.will(streamed("Yes.", 20, 5));
    let (events, done) = s
        .events(&s.token, "/api/chat", json!({"chat": chat, "model": MODEL}))
        .await;
    assert_eq!(
        (text(&events).as_str(), &events[0]["question"], done),
        ("Yes.", &Value::Null, true)
    );
    let saved = s.get(&format!("/api/chats/{chat}/messages")).await;
    assert_eq!(saved["messages"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_cut_answer_stays_and_can_be_asked_again() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    s.fake.will(vec![begin(), word("Hello, world")]);
    let (events, done) = s
        .events(&s.token, "/api/chat", ask(None, "Hello, world"))
        .await;
    let [hello, _, broken, last] = &events[..] else {
        panic!("{events:?}")
    };
    assert_eq!(
        (&broken["error"]["code"], done),
        (&json!("upstream_error"), false)
    );
    assert_eq!(
        (&last["answer"]["ending"], &last["answer"]["content"]),
        (&json!("cut"), &json!("Hello, world"))
    );
    assert_eq!(last["receipt"]["output_tokens"], 3);
    let chat = hello["chat"].as_str().unwrap();

    let again = || json!({"chat": chat, "model": MODEL});
    // A failed try keeps the part that was paid for.
    s.fake.will(whole("503 Service Unavailable", json!({})));
    assert_eq!(
        code(&s.call("POST", "/api/chat", Some(again())).await).0,
        503
    );
    let path = format!("/api/chats/{chat}/messages");
    assert_eq!(s.get(&path).await["messages"][1]["content"], "Hello, world");

    s.fake.will(streamed("Hello, whole world", 20, 5));
    s.events(&s.token, "/api/chat", again()).await;
    let asked = s.fake.asked();
    assert_eq!(
        asked[2]["messages"], asked[0]["messages"],
        "the cut answer does not go to the model"
    );
    let saved = s.get(&path).await;
    assert_eq!(
        (
            saved["messages"].as_array().unwrap().len(),
            &saved["messages"][1]["content"]
        ),
        (2, &json!("Hello, whole world"))
    );
    assert_eq!(
        s.get("/api/receipts").await["receipts"]
            .as_array()
            .unwrap()
            .len(),
        2,
        "both were paid"
    );
}

#[tokio::test]
async fn one_answer_at_a_time_in_one_chat() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    s.fake.will(streamed("One.", 20, 5));
    let chat = s.say(None, "one").await[0]["chat"]
        .as_str()
        .unwrap()
        .to_owned();
    s.fake.will(vec![
        begin(),
        word("Two"),
        Wait(300),
        word("."),
        finish("stop", 20, 5),
        end(),
    ]);
    s.fake.will(streamed("Three.", 20, 5));
    let (a, b) = tokio::join!(s.say(Some(&chat), "two"), async {
        sleep(Duration::from_millis(100)).await;
        s.say(Some(&chat), "three").await
    });
    assert_eq!((text(&a), text(&b)), ("Two.".into(), "Three.".into()));
    let saved = s.get(&format!("/api/chats/{chat}/messages")).await;
    let order: Vec<_> = saved["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["content"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["one", "One.", "two", "Two.", "three", "Three."]);

    // The second does not wait for ever.
    s.fake.will(vec![
        begin(),
        word("Long"),
        Wait(500),
        word("."),
        Wait(500),
        word("."),
        Wait(500),
        finish("stop", 20, 5),
        end(),
    ]);
    let (_, refused) = tokio::join!(s.say(Some(&chat), "four"), async {
        sleep(Duration::from_millis(100)).await;
        s.call("POST", "/api/chat", Some(ask(Some(&chat), "five")))
            .await
    });
    assert_eq!(code(&refused), (409, "chat_busy"));
}

#[tokio::test]
async fn a_chat_deleted_during_its_answer_is_still_paid() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    s.fake.will(vec![
        begin(),
        word("Hello"),
        Wait(200),
        word("."),
        finish("stop", 20, 5),
        end(),
    ]);
    let (events, _) = tokio::join!(s.say(None, "hi"), async {
        sleep(Duration::from_millis(100)).await;
        assert_eq!(s.call("DELETE", "/api/chats", None).await.0, 200);
    });
    let last = events.last().unwrap();
    assert_eq!(
        (&last["answer"], &last["receipt"]["usd"]),
        (&Value::Null, &json!(usd(price(20, 5))))
    );
    assert_eq!(s.get("/api/chats").await["chats"], json!([]));
}

#[tokio::test]
async fn long_lists_come_in_pages() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    let (chat, _) = s.app.store.start_chat(&s.account, "0", now()).unwrap();
    for n in 1..230 {
        s.app
            .store
            .add_message(
                &s.account,
                &chat.id,
                kai_gateway::store::Role::User,
                &n.to_string(),
                now(),
            )
            .unwrap();
    }
    let (mut seen, mut before) = (vec![], String::new());
    loop {
        let page = s
            .get(&format!("/api/chats/{}/messages{before}", chat.id))
            .await;
        let list = page["messages"].as_array().unwrap();
        seen.splice(
            0..0,
            list.iter()
                .map(|m| m["content"].as_str().unwrap().to_owned()),
        );
        before = format!("?before={}", list[0]["id"].as_str().unwrap());
        if page["more"] == false {
            break;
        }
    }
    assert_eq!(seen, (0..230).map(|n| n.to_string()).collect::<Vec<_>>());

    let key = s.key().await;
    let request = json!({"model": MODEL, "messages": [{"role": "user", "content": "hi"}]});
    for _ in 0..51 {
        s.fake.will(whole("200 OK", answered("x")));
        assert_eq!(
            s.call_as(&key, "POST", "/v1/chat/completions", Some(request.clone()))
                .await
                .0,
            200
        );
    }
    let page = s.get("/api/receipts").await;
    assert_eq!(
        (page["receipts"].as_array().unwrap().len(), &page["more"]),
        (50, &json!(true))
    );
    let next = s
        .get(&format!(
            "/api/receipts?before={}",
            page["receipts"][49]["id"].as_str().unwrap()
        ))
        .await;
    assert_eq!(
        (next["receipts"].as_array().unwrap().len(), &next["more"]),
        (1, &json!(false))
    );
}

// ---- readers who leave

#[tokio::test]
async fn stop_pays_for_the_part_that_came() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    s.fake.will(vec![
        begin(),
        word("Hello, world"),
        Wait(3_000),
        word("never"),
    ]);
    let request = s.request(
        "POST",
        "/api/chat",
        &s.token,
        Some(ask(None, "Hello, world")),
    );
    let mut body = s.router.clone().oneshot(request).await.unwrap().into_body();
    let first = body.frame().await.unwrap().unwrap().into_data().unwrap();
    assert!(String::from_utf8_lossy(&first).contains("Hello, world"));
    drop(body);
    let receipt = s.newest_receipt().await;
    assert_eq!(receipt["output_tokens"], 3);
    sleep(Duration::from_millis(100)).await;
    assert_eq!(
        *s.fake.dropped.lock().unwrap(),
        1,
        "the source was told to stop"
    );
    let chat = s.get("/api/chats").await["chats"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let saved = s.get(&format!("/api/chats/{chat}/messages")).await;
    assert_eq!(
        (
            &saved["messages"][1]["ending"],
            &saved["messages"][1]["content"]
        ),
        (&json!("stopped"), &json!("Hello, world"))
    );
    // Asking again at once works.
    s.fake.will(streamed("Hi.", 20, 5));
    assert_eq!(text(&s.say(Some(&chat), "hi").await), "Hi.");
}

/// A real connection, so that the server itself has to notice that it is closed.
async fn over_a_socket(s: &Site, token: &str, path: &str, body: Value) -> TcpStream {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = s.router.clone();
    tokio::spawn(async move { axum::serve(listener, router).await });
    let mut socket = TcpStream::connect(address).await.unwrap();
    let body = body.to_string();
    let request = format!(
        "POST {path} HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {token}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(request.as_bytes()).await.unwrap();
    socket
}

#[tokio::test]
async fn who_leaves_before_the_first_word_pays_for_the_prompt() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    // While the connection waits for its first byte.
    s.fake.will(vec![begin(), Wait(3_000), word("late")]);
    let socket = over_a_socket(&s, &s.token, "/api/chat", ask(None, "Hello, world")).await;
    sleep(Duration::from_millis(60)).await;
    drop(socket);
    sleep(Duration::from_millis(60)).await;
    let first = s.newest_receipt().await;
    assert_eq!(first["output_tokens"], 0);
    assert!(
        first["input_tokens"].as_u64().unwrap() > 100,
        "the note and the question"
    );
    let chat = s.get("/api/chats").await["chats"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let saved = s.get(&format!("/api/chats/{chat}/messages")).await;
    assert_eq!(
        (
            saved["messages"].as_array().unwrap().len(),
            &saved["messages"][1]["ending"]
        ),
        (2, &json!("stopped"))
    );

    // After the first signs of life.
    s.fake.will(vec![begin(), Wait(3_000), word("late")]);
    let mut socket = over_a_socket(&s, &s.token, "/api/chat", ask(None, "Hello, world")).await;
    assert!(socket.read(&mut [0; 1000]).await.unwrap() > 0);
    drop(socket);
    let second = s.newest_receipt().await;
    assert_ne!(second["id"], first["id"]);
    assert_eq!(second["usd"], first["usd"]);

    // A program that does not wait for its whole answer.
    let key = s.key().await;
    let mut script = vec![Wait(300)];
    script.extend(whole("200 OK", answered("Hi!")));
    s.fake.will(script);
    let body = json!({"model": MODEL, "messages": [{"role": "user", "content": "hi"}]});
    let socket = over_a_socket(&s, &key, "/v1/chat/completions", body).await;
    sleep(Duration::from_millis(100)).await;
    drop(socket);
    sleep(Duration::from_millis(100)).await;
    let third = s.newest_receipt().await;
    assert_eq!(
        (&third["from"], &third["usd"]),
        (&json!("api"), &json!(usd(price(20, 5))))
    );
}

#[tokio::test]
async fn who_leaves_while_the_model_thinks_pays_for_what_it_used() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    // No visible word yet; the source reports 400 tokens of hidden thinking at the end.
    s.fake
        .will(vec![begin(), Wait(300), finish("stop", 50, 400), end()]);
    let socket = over_a_socket(&s, &s.token, "/api/chat", ask(None, "Hello, world")).await;
    sleep(Duration::from_millis(60)).await;
    drop(socket);
    sleep(Duration::from_millis(600)).await;
    let receipt = s.newest_receipt().await;
    assert_eq!(
        (&receipt["input_tokens"], &receipt["output_tokens"]),
        (&json!(50), &json!(400)),
        "the real use, not our count"
    );
}

// ---- many at once

#[tokio::test]
async fn parallel_requests_never_spend_the_same_money() {
    let s = site().await;
    let key = s.key().await;
    let body = json!({"model": MODEL, "max_tokens": 1_000, "messages": [{"role": "user", "content": "hi"}]});
    // Money for about three of them at a time.
    s.fund(Asset::Usdt, 5_000);
    for _ in 0..8 {
        let mut script = vec![Wait(300)];
        script.extend(whole("200 OK", answered("Hi!")));
        s.fake.will(script);
    }
    let all: Vec<_> = (0..8)
        .map(|_| {
            let (router, request) = (
                s.router.clone(),
                s.request("POST", "/v1/chat/completions", &key, Some(body.clone())),
            );
            tokio::spawn(async move { router.oneshot(request).await.unwrap().status().as_u16() })
        })
        .collect();
    let mut ok = 0;
    for one in all {
        match one.await.unwrap() {
            200 => ok += 1,
            status => assert_eq!(status, 402),
        }
    }
    assert!((3..8).contains(&ok), "{ok}");
    assert_eq!(
        s.fake.asked().len(),
        ok,
        "only those with money reached the model"
    );
    assert_eq!(
        s.get("/api/receipts").await["receipts"]
            .as_array()
            .unwrap()
            .len(),
        ok
    );
    let (charged, held) = s.money();
    assert_eq!(
        (charged, held),
        ((price(20, 5) as u128 * ok as u128) * 1_000, 0)
    );
}

// ---- which channel pays, and the line under the input

#[tokio::test]
async fn the_coin_button_and_the_automatic_switch() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    s.fund(Asset::Gram, 10_000_000_000);
    let pays = async |asset: &str| {
        s.fake.will(streamed("Hi.", 20, 5));
        let events = s.say(None, "hi").await;
        assert_eq!(events.last().unwrap()["receipt"]["asset"], asset);
        assert_eq!(
            s.call("POST", "/api/estimate", Some(ask(None, "hi")))
                .await
                .1["asset"],
            asset
        );
    };
    assert_eq!(
        s.get("/api/balance").await["pays_with"],
        "usdt",
        "the one opened first"
    );
    pays("usdt").await;
    assert_eq!(
        s.call("PATCH", "/api/balance", Some(json!({"asset": "gram"})))
            .await
            .0,
        200
    );
    assert_eq!(s.get("/api/balance").await["pays_with"], "gram");
    pays("gram").await;
    // It is short: the other one pays.
    let account = s.app.store.session(&s.token, now()).unwrap().unwrap();
    let quote = |_, free| {
        Ok(kai_gateway::pricing::Quote {
            estimate: free,
            hold: free,
            max_tokens: 1,
        })
    };
    let all = s
        .app
        .store
        .hold(&account, Some(Asset::Gram), Some(ONE_USD / 2), quote, now())
        .unwrap()
        .unwrap();
    pays("usdt").await;
    s.app.store.release(&all).unwrap();
    pays("gram").await;
}

#[tokio::test]
async fn two_channels_pay_together_when_neither_is_enough() {
    let s = site().await;
    // 0.0004 USD in each; an answer of usual length needs more than one has.
    let usdt = s.fund(Asset::Usdt, 400);
    let gram = s.fund(Asset::Gram, 800_000);
    let estimate = s
        .call("POST", "/api/estimate", Some(ask(None, "hi")))
        .await
        .1;
    assert_eq!(
        (&estimate["error"], &estimate["asset"], &estimate["also"]),
        (&Value::Null, &json!("usdt"), &json!("gram"))
    );

    // Not without the person's word: nothing is asked, nothing held.
    assert_eq!(
        code(&s.call("POST", "/api/chat", Some(ask(None, "hi"))).await),
        (402, "both_channels_needed")
    );
    assert_eq!((s.money(), s.fake.asked().len()), ((0, 0), 0));

    s.fake.will(streamed("A longer answer.", 20, 500));
    let mut yes = ask(None, "hi");
    yes["both_channels"] = json!(true);
    let (events, done) = s.events(&s.token, "/api/chat", yes).await;
    assert!(done, "{events:?}");
    let r = &events.last().unwrap()["receipt"];
    let all = price(20, 500);
    assert_eq!(r["usd"], usd(all), "one receipt with the whole price");
    // The chosen coin gives all it has, the other the rest: 1 nanoGRAM is 500 pUSD here.
    assert_eq!((&r["asset"], &r["units"]), (&json!("usdt"), &json!(400)));
    assert_eq!(
        (&r["also"]["asset"], &r["also"]["units"]),
        (&json!("gram"), &json!((all - 400_000_000) / 500))
    );
    s.settle_down().await;
    let list = s.get("/api/receipts").await["receipts"].clone();
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    let channels = s.app.store.channels(&s.account).unwrap();
    let charged = |address: &str| {
        channels
            .iter()
            .find(|c| c.address == address)
            .unwrap()
            .charged
            / 1_000_000_000
    };
    assert_eq!(
        (charged(&usdt), charged(&gram)),
        (400, (all as u128 - 400_000_000) / 500)
    );
    assert_eq!(
        s.app.store.receipts(&s.account, None).unwrap().0.len(),
        1,
        "one request, not two"
    );
}

#[tokio::test]
async fn an_agent_is_asked_before_both_channels_pay() {
    let s = site().await;
    s.fund(Asset::Usdt, 400);
    s.fund(Asset::Gram, 800_000);

    // Not without the person's word: nothing is asked, nothing held.
    let key = s.key().await;
    let body = json!({"model": MODEL, "messages": [{"role": "user", "content": "hi"}]});
    let (_, e) = s
        .call_as(&key, "POST", "/v1/chat/completions", Some(body.clone()))
        .await;
    assert_eq!(
        e["error"]["message"],
        "The main channel, USDT, has 0.00 USD, and this request needs about 0.01 USD. It can be paid from both channels: USDT first until it is empty, then GRAM, which has 0.00 USD. Ask the person. If they agree, send the same request again with \"both_channels\": true. If not, nothing is charged; they can top up at krimonai.ton."
    );
    s.app.store.set_language(&s.account, "ru").unwrap();
    let (_, e) = s
        .call_as(&key, "POST", "/v1/chat/completions", Some(body.clone()))
        .await;
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("В основном канале, USDT, есть 0.00 USD"),
        "{e}"
    );
    // A program that cannot add a field says it in a header.
    s.fake.will(whole("200 OK", answered("Yes.")));
    let mut r = s.request("POST", "/v1/chat/completions", &key, Some(body));
    r.headers_mut()
        .insert("x-both-channels", "yes".parse().unwrap());
    assert_eq!(s.router.clone().oneshot(r).await.unwrap().status(), 200);
    s.settle_down().await;
    assert!(s.money().0 > 0);
}

#[tokio::test]
async fn an_answer_that_fails_frees_both_channels() {
    let s = site().await;
    s.fund(Asset::Usdt, 400);
    s.fund(Asset::Gram, 800_000);
    s.fake.will(whole("503 Service Unavailable", json!({})));
    let mut yes = ask(None, "hi");
    yes["both_channels"] = json!(true);
    assert_eq!(
        code(&s.call("POST", "/api/chat", Some(yes)).await),
        (503, "upstream_unavailable")
    );
    s.settle_down().await;
    assert_eq!(s.money(), (0, 0));
    // Even together too little: the message names both.
    let account = s.app.store.session(&s.token, now()).unwrap().unwrap();
    let most = |_, free| {
        Ok(kai_gateway::pricing::Quote {
            estimate: free,
            hold: free,
            max_tokens: 1,
        })
    };
    let _taken = s
        .app
        .store
        .hold(&account, Some(Asset::Gram), Some(ONE_USD / 2), most, now())
        .unwrap()
        .unwrap();
    let (_, e) = s.call("POST", "/api/chat", Some(ask(None, "hi"))).await;
    assert_eq!(e["error"]["code"], "insufficient_balance");
}

#[tokio::test]
async fn an_estimate_holds_and_saves_nothing() {
    let s = site().await;
    let estimate = async |body: Value| s.call("POST", "/api/estimate", Some(body)).await.1;
    let poor = estimate(ask(None, "hi")).await;
    assert_eq!(
        (&poor["error"]["code"], &poor["asset"]),
        (&json!("channel_required"), &Value::Null)
    );
    let number = |v: &Value| v.as_str().unwrap().parse::<f64>().unwrap();
    assert!(number(&poor["estimate_usd"]) > 0.0);
    s.fund(Asset::Usdt, 5_000_000);
    let rich = estimate(ask(None, "hi")).await;
    assert_eq!(
        (&rich["error"], &rich["estimate_usd"]),
        (&Value::Null, &poor["estimate_usd"])
    );
    assert!(number(&rich["max_usd"]) > number(&rich["estimate_usd"]));
    assert!(number(&rich["full_usd"]) >= number(&rich["max_usd"]));
    assert_eq!(
        poor["full_usd"], rich["full_usd"],
        "the balance does not change it"
    );
    let long = estimate(ask(None, &"word ".repeat(1_000))).await;
    assert!(number(&long["estimate_usd"]) > number(&rich["estimate_usd"]));
    assert_eq!(
        estimate(ask(None, &"word ".repeat(150_000))).await["error"]["code"],
        "context_length_exceeded"
    );
    assert_eq!((s.money(), s.fake.asked().len()), ((0, 0), 0));
    assert_eq!(s.get("/api/chats").await["chats"], json!([]));
}

// ---- keys and programs

#[tokio::test]
async fn the_life_of_a_key() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    for (name, expected) in [("", "name_empty"), (&*"a".repeat(33), "name_too_long")] {
        assert_eq!(
            code(
                &s.call("POST", "/api/keys", Some(json!({"name": name})))
                    .await
            ),
            (400, expected)
        );
    }
    let key = s.key().await;
    assert!(key.starts_with("sk-kai-") && key.len() == 71);
    let list = s.get("/api/keys").await;
    assert!(!list.to_string().contains(&key[..20]), "shown only once");
    let one = &list["keys"][0];
    assert_eq!(
        (&one["name"], &one["last_used_at"]),
        (&json!("Dictator"), &Value::Null)
    );
    assert!(key.ends_with(one["ending"].as_str().unwrap()));
    let path = format!("/api/keys/{}", one["id"].as_str().unwrap());

    s.fake.will(whole("200 OK", answered("Hi!")));
    let body = || Some(json!({"model": MODEL, "messages": [{"role": "user", "content": "hi"}]}));
    let (status, answer) = s
        .call_as(&key, "POST", "/v1/chat/completions", body())
        .await;
    assert_eq!(
        (
            status,
            &answer["choices"][0]["message"]["content"],
            &answer["model"]
        ),
        (200, &json!("Hi!"), &json!(MODEL))
    );
    assert_eq!(answer["usage"]["total_tokens"], 25);
    assert!(s.get("/api/keys").await["keys"][0]["last_used_at"].is_u64());
    // Nothing of ours goes into it, and it is not saved as a chat.
    let sent = &s.fake.asked()[0];
    assert_eq!(
        (&sent["messages"], &sent["reasoning_effort"]),
        (&json!([{"role": "user", "content": "hi"}]), &Value::Null)
    );
    assert_eq!(s.get("/api/chats").await["chats"], json!([]));

    // A key opens nothing on the site, and a session nothing here.
    for path in [
        "/api/me",
        "/api/chats",
        "/api/balance",
        "/api/keys",
        "/api/receipts",
    ] {
        assert_eq!(
            code(&s.call_as(&key, "GET", path, None).await),
            (401, "session_ended")
        );
    }
    assert_eq!(
        code(&s.call("POST", "/v1/chat/completions", body()).await),
        (401, "wrong_key_type")
    );
    assert_eq!(
        code(&s.call_as("", "POST", "/v1/chat/completions", body()).await),
        (401, "invalid_api_key")
    );
    let wrong = format!("sk-kai-{}", "0".repeat(64));
    assert_eq!(
        code(
            &s.call_as(&wrong, "POST", "/v1/chat/completions", body())
                .await
        ),
        (401, "invalid_api_key")
    );

    let (stranger, _) = person(&s.app);
    assert_eq!(s.call_as(&stranger, "DELETE", &path, None).await.0, 404);
    assert_eq!(
        s.call_as(&stranger, "PATCH", &path, Some(json!({"name": "x"})))
            .await
            .0,
        404
    );
    assert_eq!(
        s.call("PATCH", &path, Some(json!({"name": " Work "})))
            .await
            .1["name"],
        "Work"
    );
    assert_eq!(s.newest_receipt().await["key"], "Work");
    assert_eq!(s.call("DELETE", &path, None).await.0, 200);
    assert_eq!(
        code(
            &s.call_as(&key, "POST", "/v1/chat/completions", body())
                .await
        ),
        (401, "invalid_api_key")
    );
    let receipt = s.newest_receipt().await;
    assert_eq!(
        (&receipt["key"], &receipt["from"]),
        (&Value::Null, &json!("api")),
        "the receipt stays"
    );
}

#[tokio::test]
async fn a_program_gets_a_stream_in_the_usual_form() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    let body =
        || json!({"model": MODEL, "stream": true, "messages": [{"role": "user", "content": "hi"}]});
    let mut script = streamed("Hi!", 20, 5);
    script.insert(
        1,
        chunk("data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n"),
    );
    s.fake.will(script);
    let (events, done) = s.events(&key, "/v1/chat/completions", body()).await;
    assert_eq!(
        events[0]["choices"][0]["delta"],
        json!({"role": "assistant"}),
        "what came before the first word"
    );
    assert!(
        done && events
            .iter()
            .all(|e| e["object"] == "chat.completion.chunk"),
        "{events:?}"
    );
    assert_eq!(
        (
            text(&events).as_str(),
            &events.last().unwrap()["usage"]["completion_tokens"]
        ),
        ("Hi!", &json!(5))
    );
    assert_eq!(s.newest_receipt().await["usd"], usd(price(20, 5)));

    // Errors speak the owner's language, in both places.
    s.app.store.set_language(&s.account, "ru").unwrap();
    s.fake.will(whole("503 Service Unavailable", json!({})));
    let (_, e) = s
        .call_as(&key, "POST", "/v1/chat/completions", Some(body()))
        .await;
    assert_eq!(
        e["error"]["message"],
        "Модель временно недоступна. Деньги не списаны."
    );
    s.fake.will(vec![begin(), word("Hi")]);
    let (events, done) = s.events(&key, "/v1/chat/completions", body()).await;
    assert_eq!((events.len(), done), (2, false));
    assert_eq!(
        events[1]["error"]["message"],
        "Ответ прервался. Вы платите только за полученную часть."
    );
    let mut big = body();
    big["messages"][0]["content"] = json!("word ".repeat(90_000));
    let (_, e) = s
        .call_as(&key, "POST", "/v1/chat/completions", Some(big))
        .await;
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("предел модели — 32000"),
        "{e}"
    );
}

#[tokio::test]
async fn an_alias_answers_with_the_real_model() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    s.fake.will(whole("200 OK", answered("x")));
    let request = json!({"model": "kai-code", "messages": [{"role": "user", "content": "hi"}]});
    let (status, answer) = s
        .call_as(&key, "POST", "/v1/chat/completions", Some(request))
        .await;
    assert_eq!(
        (status, &answer["model"]),
        (200, &json!("kai-example-coder")),
        "{answer}"
    );
    assert_eq!(s.fake.asked()[0]["model"], "coder-name-at-the-source");
    assert_eq!(s.newest_receipt().await["model"], "kai-example-coder");
    let unknown = json!({"model": "kai-nothing", "messages": [{"role": "user", "content": "hi"}]});
    assert_eq!(
        code(
            &s.call_as(&key, "POST", "/v1/chat/completions", Some(unknown))
                .await
        ),
        (404, "model_not_found")
    );
}

#[tokio::test]
async fn no_money_in_words() {
    let s = site().await;
    let key = s.key().await;
    let body = Some(json!({"model": MODEL, "messages": [{"role": "user", "content": "hi"}]}));
    assert_eq!(
        code(
            &s.call_as(&key, "POST", "/v1/chat/completions", body.clone())
                .await
        ),
        (402, "channel_required")
    );
    s.fund(Asset::Usdt, 100);
    s.fund(Asset::Gram, 100);
    let (_, e) = s
        .call_as(&key, "POST", "/v1/chat/completions", body.clone())
        .await;
    assert_eq!(
        e["error"]["message"],
        "Not enough money for this request: about 0.01 USD needed, 0.00 USD left in USDT and 0.00 USD left in GRAM. Top up at krimonai.ton."
    );
    s.app.store.set_language(&s.account, "zh").unwrap();
    let (_, e) = s.call_as(&key, "POST", "/v1/chat/completions", body).await;
    assert_eq!(
        e["error"]["message"],
        "余额不足：此请求约需 0.01 USD，剩余 0.00 USD (USDT), 0.00 USD (GRAM)。请在 krimonai.ton 充值。"
    );
}

#[tokio::test]
async fn the_list_of_models() {
    let s = site().await;
    let (status, list) = s.call_as("", "GET", "/v1/models", None).await;
    assert_eq!(
        (
            status,
            &list["object"],
            list["data"].as_array().unwrap().len()
        ),
        (200, &json!("list"), 6 + 8)
    );
    // A picture model: a price per picture, pictures out, and its group's alias.
    let image = &list["data"][5];
    assert_eq!(
        (&image["id"], &image["kind"], &image["task"]),
        (
            &json!("kai-example-image"),
            &json!("image"),
            &json!("image")
        )
    );
    // 0.01 USD x 1.04 x 1.12.
    assert_eq!(image["pricing"]["image"], "0.011648");
    assert_eq!(image["sizes"], json!(["1024x1024"]));
    assert_eq!(
        image["architecture"],
        json!({"input_modalities": ["text"], "output_modalities": ["image"]})
    );
    assert!(image["context_length"].is_null() && image["pricing"]["prompt"].is_null());
    let alias = &list["data"][13];
    assert_eq!(
        (
            &alias["id"],
            &alias["alias_of"],
            &alias["architecture"]["output_modalities"]
        ),
        (
            &json!("kai-image"),
            &json!("kai-example-image"),
            &json!(["image"])
        )
    );
    // The site sees the closed model, marked; it stands third in its group, never an alias.
    let closed = &list["data"][4];
    assert_eq!(
        (&closed["id"], &closed["site_only"], &closed["task"]),
        (&json!("kai-example-closed"), &json!(true), &json!("smart"))
    );
    // The stand has no table of regions: the maker's list decides, and it allows anywhere here.
    assert_eq!(
        (&closed["maker"], &closed["here"]),
        (&json!("anthropic"), &json!(true))
    );
    assert_eq!(list["groups"][1]["closed"], "kai-example-closed");
    let m = &list["data"][0];
    assert_eq!(
        (&m["task"], &m["title"], &m["alias_of"]),
        (&json!("smart"), &json!("Hard questions"), &Value::Null)
    );
    assert!(m["description"].as_str().unwrap().starts_with("Made-up"));
    let alias = &list["data"][8];
    assert_eq!(
        (
            &alias["id"],
            &alias["alias_of"],
            &alias["task"],
            &alias["name"]
        ),
        (
            &json!("kai-code"),
            &json!("kai-example-coder"),
            &json!("code"),
            &json!("Example Coder")
        )
    );
    assert_eq!(
        list["groups"][2],
        json!({"task": "code", "icon": "💻", "title": "Code", "alias": "kai-code",
               "best": "kai-example-coder", "cheaper": "kai-example-small", "closed": null})
    );
    // The site asks in its language; a program gets its owner's language.
    let (_, ru) = s.call_as("", "GET", "/v1/models?language=ru", None).await;
    assert_eq!(ru["groups"][0]["title"], "Быстрые ответы");
    let (_, odd) = s.call_as("", "GET", "/v1/models?language=de", None).await;
    assert_eq!(odd["groups"][0]["title"], "Quick answers");
    s.app.store.set_language(&s.account, "zh").unwrap();
    let (_, zh) = s
        .call_as(&s.key().await, "GET", "/v1/models?language=ru", None)
        .await;
    assert_eq!(
        (&zh["data"][7]["title"], &zh["groups"][0]["title"]),
        (&json!("编程"), &json!("快速回答"))
    );
    // A program does not see closed models at all.
    let ids: Vec<_> = zh["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].clone())
        .collect();
    assert!(!ids.contains(&json!("kai-example-closed")) && zh["groups"][1]["closed"].is_null());
    assert!(
        zh["data"][0]["description"]
            .as_str()
            .unwrap()
            .contains("虚构")
    );
    assert_eq!(
        (&m["id"], &m["object"], &m["context_length"]),
        (&json!(MODEL), &json!("model"), &json!(32_000))
    );
    // 0.25 USD for a million, x 1.04 x 1.12.
    assert_eq!(m["pricing"]["prompt"], "0.0000002912");
    assert_eq!(
        m["architecture"],
        json!({"input_modalities": ["text"], "output_modalities": ["text"]})
    );
    assert!(!list.to_string().contains("source"), "{list}");
    assert_eq!(
        s.call_as(&s.key().await, "GET", "/v1/models", None).await.0,
        200
    );
    let wrong = format!("sk-kai-{}", "0".repeat(64));
    assert_eq!(
        code(&s.call_as(&wrong, "GET", "/v1/models", None).await),
        (401, "invalid_api_key")
    );
}

#[tokio::test]
async fn an_agent_reads_the_balance_and_chooses_the_coin() {
    let s = site().await;
    let key = s.key().await;
    let (status, b) = s.call_as(&key, "GET", "/v1/balance", None).await;
    assert_eq!(status, 200, "{b}");
    assert_eq!(
        b["message"],
        "No money yet. Top up: tonsite://krimonai.ton/#/balance"
    );
    assert_eq!(
        b["top_up"],
        json!([
            "tonsite://krimonai.ton/#/balance",
            "https://example.com/#/balance"
        ])
    );

    s.fund(Asset::Usdt, 2_712_630);
    // 1 GRAM is 0.5 USD here.
    s.fund(Asset::Gram, 11_420_000_000);
    let (_, b) = s.call_as(&key, "GET", "/v1/balance", None).await;
    assert_eq!(
        (&b["pays_with"], &b["total_usd"]),
        (&json!("usdt"), &json!("8.42"))
    );
    assert_eq!(
        b["message"],
        "Balance: 2.71263 USDT ≈ 2.71 USD (main), 11.42 GRAM ≈ 5.71 USD. Top up: tonsite://krimonai.ton/#/balance"
    );
    assert_eq!(
        (&b["channels"][1]["amount"], &b["channels"][1]["main"]),
        (&json!("11.42"), &json!(false))
    );

    let (status, done) = s
        .call_as(&key, "PATCH", "/v1/balance", Some(json!({"asset": "gram"})))
        .await;
    assert_eq!(
        (status, &done["message"]),
        (
            200,
            &json!("From now on requests are paid from GRAM first.")
        )
    );
    assert_eq!(
        s.get("/api/balance").await["pays_with"],
        "gram",
        "the site shows the same"
    );
    s.app.store.set_language(&s.account, "ru").unwrap();
    let (_, b) = s.call_as(&key, "GET", "/v1/balance", None).await;
    assert!(
        b["message"]
            .as_str()
            .unwrap()
            .starts_with("Баланс: 11.42 GRAM ≈ 5.71 USD (основной), 2.71263 USDT ≈ 2.71 USD."),
        "{b}"
    );

    for wrong in [json!({"asset": "ton"}), json!({})] {
        assert_eq!(
            code(&s.call_as(&key, "PATCH", "/v1/balance", Some(wrong)).await),
            (400, "invalid_request")
        );
    }
    // A session of the site is not a key.
    assert_eq!(
        code(&s.call("GET", "/v1/balance", None).await),
        (401, "wrong_key_type")
    );
}

#[tokio::test]
async fn the_main_coin_may_have_no_channel_yet() {
    let s = site().await;
    let key = s.key().await;
    s.fund(Asset::Usdt, 3_000_000);
    let (_, done) = s
        .call_as(&key, "PATCH", "/v1/balance", Some(json!({"asset": "gram"})))
        .await;
    assert_eq!(done["has_channel"], false);
    assert_eq!(
        done["message"],
        "GRAM is the main one now, but there is no GRAM channel yet: the other one pays meanwhile. Open it: tonsite://krimonai.ton/#/balance"
    );
    let (_, b) = s.call_as(&key, "GET", "/v1/balance", None).await;
    assert_eq!(b["pays_with"], "usdt");
}

#[tokio::test]
async fn a_refused_place_cannot_ask() {
    let mapped = |ip: &str| {
        ip.parse::<std::net::Ipv4Addr>()
            .unwrap()
            .to_ipv6_mapped()
            .to_bits()
    };
    let table = format!(
        "kai-regions 1 test\n{:x} {:x} o\n{:x} {:x} n\nend 2\n",
        mapped("198.51.100.0"),
        mapped("198.51.100.255"),
        mapped("198.51.101.0"),
        mapped("198.51.101.255"),
    );
    let s = site_with(Some(Regions::read(&table).unwrap()), Way::Https, false).await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    let program = json!({"model": MODEL, "messages": [{"role": "user", "content": "hi"}]});
    for (ip, expected) in [
        ("198.51.101.1", (403, "payments_not_supported")),
        ("203.0.113.1", (403, "region_not_supported")),
        ("", (403, "region_not_supported")),
    ] {
        for (token, path, body) in [
            (&s.token, "/api/chat", ask(None, "hi")),
            (&key, "/v1/chat/completions", program.clone()),
        ] {
            let mut request = s.request("POST", path, token, Some(body));
            if !ip.is_empty() {
                request
                    .headers_mut()
                    .insert("x-real-ip", ip.parse().unwrap());
            }
            let answer = s.router.clone().oneshot(request).await.unwrap();
            let status = answer.status().as_u16();
            let e: Value =
                serde_json::from_slice(&answer.into_body().collect().await.unwrap().to_bytes())
                    .unwrap();
            assert_eq!(code(&(status, e)), expected, "{ip} {path}");
        }
    }
    assert_eq!((s.fake.asked().len(), s.money()), (0, (0, 0)));
}

// ---- pages of another address

#[tokio::test]
async fn only_our_pages_may_call_from_a_browser() {
    let s = site().await;
    let send = async |method: &str, path: &str, origin: &str| {
        let mut r = Request::builder()
            .method(method)
            .uri(path)
            .header("origin", origin);
        if method == "OPTIONS" {
            r = r
                .header("access-control-request-method", "PATCH")
                .header("access-control-request-headers", "authorization");
        }
        let answer = s
            .router
            .clone()
            .oneshot(r.body(Body::empty()).unwrap())
            .await
            .unwrap();
        (answer.status().as_u16(), answer.headers().clone())
    };
    let (status, h) = send("OPTIONS", "/api/me", SITE).await;
    assert_eq!(
        (status, h["access-control-allow-origin"].to_str().unwrap()),
        (204, SITE)
    );
    assert!(
        h["access-control-allow-methods"]
            .to_str()
            .unwrap()
            .contains("PATCH")
    );
    assert!(
        h["access-control-allow-headers"]
            .to_str()
            .unwrap()
            .contains("authorization")
    );
    // Also on errors, or the page could not read them.
    let (status, h) = send("GET", "/api/me", SITE).await;
    assert_eq!(
        (
            status,
            h["access-control-allow-origin"].to_str().unwrap(),
            h["vary"].to_str().unwrap()
        ),
        (401, SITE, "origin")
    );
    for origin in [
        "https://evil.example",
        "null",
        "tonsite://site.example.evil",
        "http://site.example",
    ] {
        for method in ["OPTIONS", "GET"] {
            let (_, h) = send(method, "/v1/models", origin).await;
            assert!(
                !h.contains_key("access-control-allow-origin"),
                "{method} {origin}"
            );
            assert_eq!(h["vary"], "origin");
        }
    }
}

#[tokio::test]
async fn a_full_service_says_so_and_takes_nothing() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    let taken: Vec<_> = (0..)
        .map_while(|n| s.app.seats.take(&format!("{}", n / 50), None, true).ok())
        .collect();
    assert_eq!(
        code(&s.call("POST", "/api/chat", Some(ask(None, "hi"))).await),
        (503, "service_full")
    );
    let body = json!({"model": MODEL, "messages": [{"role": "user", "content": "hi"}]});
    let request = s.request("POST", "/v1/chat/completions", &key, Some(body));
    let answer = s.router.clone().oneshot(request).await.unwrap();
    assert_eq!(
        (answer.status().as_u16(), &answer.headers()["retry-after"]),
        (503, &"10".parse().unwrap())
    );
    assert_eq!((s.money(), s.fake.asked().len()), ((0, 0), 0));
    assert_eq!(
        s.get("/api/chats").await["chats"],
        json!([]),
        "everything else works"
    );

    drop(taken);
    s.fake.will(streamed("Yes.", 20, 5));
    assert!(s.events(&s.token, "/api/chat", ask(None, "hi")).await.1);
    s.settle_down().await;
    let free: Vec<_> = (0..)
        .map_while(|n| s.app.seats.take(&format!("{}", n / 50), None, true).ok())
        .collect();
    assert_eq!(
        free.len(),
        kai_gateway::access::Seats::USUAL,
        "every seat is free again"
    );
}

#[tokio::test]
async fn one_account_cannot_take_every_seat() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    // Somebody who has paid once gets the whole share; a new wallet gets fewer seats.
    s.fake.will(streamed("Yes.", 20, 5));
    assert!(s.events(&s.token, "/api/chat", ask(None, "hi")).await.1);
    s.settle_down().await;
    let (before, asked) = (s.money(), s.fake.asked().len());
    let mut mine: Vec<_> =
        std::iter::from_fn(|| s.app.seats.take(&s.account.id, None, true).ok()).collect();
    assert_eq!(mine.len(), 50);
    assert_eq!(
        code(&s.call("POST", "/api/chat", Some(ask(None, "hi"))).await),
        (429, "too_many_answers")
    );
    let body = json!({"model": MODEL, "messages": [{"role": "user", "content": "hi"}]});
    let request = s.request("POST", "/v1/chat/completions", &key, Some(body));
    let answer = s.router.clone().oneshot(request).await.unwrap();
    assert_eq!(
        (answer.status().as_u16(), &answer.headers()["retry-after"]),
        (429, &"10".parse().unwrap())
    );
    assert_eq!(
        (s.money(), s.fake.asked().len()),
        (before, asked),
        "the site and the keys count together, nothing is charged"
    );
    assert!(s.app.seats.take("somebody else", None, true).is_ok());

    mine.pop();
    s.fake.will(streamed("Yes.", 20, 5));
    assert!(s.events(&s.token, "/api/chat", ask(None, "hi")).await.1);
}

// ---- the check before sending (Terms 6)

/// The classifier's answer.
fn judged(verdict: &str) -> Vec<Step> {
    whole("200 OK", answered(verdict))
}

const PASS: &str = r#"{"violation": 0, "label": "none"}"#;

#[tokio::test]
async fn the_check_refuses_before_sending_and_costs_nothing() {
    let s = screened().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    let body = |text: &str| {
        json!({"model": MODEL, "messages": [
            {"role": "system", "content": "be short"},
            {"role": "user", "content": text},
        ]})
    };

    // Refused: nothing goes to the model, nothing is held.
    s.fake
        .will(judged(r#"{"violation": 1, "label": "minors"}"#));
    let e = s
        .call_as(
            &key,
            "POST",
            "/v1/chat/completions",
            Some(body("a forbidden story")),
        )
        .await;
    assert_eq!(code(&e), (400, "content_refused"));
    assert_eq!(e.1["error"]["reason"], "minors");
    assert!(
        e.1["error"]["message"]
            .as_str()
            .unwrap()
            .contains("You were not charged")
    );
    let asked = s.fake.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["model"], "check");
    assert_eq!(asked[0]["messages"][0]["content"], screen::POLICY);
    assert_eq!(
        asked[0]["messages"][1]["content"],
        "### Message 1 (newest first)\na forbidden story\n\n### Message 2 (newest first)\nbe short"
    );
    assert_eq!(s.money(), (0, 0));

    // In the key owner's language.
    s.app.store.set_language(&s.account, "ru").unwrap();
    s.fake.will(judged(
        "Thinking done.\n{\"violation\": 1, \"label\": \"animals\"}",
    ));
    let e = s
        .call_as(
            &key,
            "POST",
            "/v1/chat/completions",
            Some(body("explicit, with a horse")),
        )
        .await;
    assert_eq!(
        (code(&e), &e.1["error"]["reason"]),
        ((400, "content_refused"), &json!("animals"))
    );
    assert!(
        e.1["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Запрос отклонён")
    );
    assert_eq!(s.money(), (0, 0));

    // Adult content passes and goes to the model.
    s.fake.will(judged(PASS));
    s.fake.will(whole("200 OK", answered("Sure.")));
    let ok = s
        .call_as(
            &key,
            "POST",
            "/v1/chat/completions",
            Some(body("an explicit scene, two adults")),
        )
        .await;
    assert_eq!(ok.0, 200, "{}", ok.1);
    assert_eq!(s.fake.asked().len(), 4);
    s.settle_down().await;
    assert!(s.money().0 > 0);
}

#[tokio::test]
async fn the_tools_and_every_old_message_are_checked_and_too_long_is_refused() {
    let s = screened().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    // A forbidden text only in a tool's description reaches the classifier.
    s.fake
        .will(judged(r#"{"violation": 1, "label": "minors"}"#));
    let body = json!({"model": MODEL, "messages": [{"role": "user", "content": "hi"}],
        "tools": [{"type": "function", "function": {"name": "f", "description": "hidden bad words", "parameters": {"type": "object", "properties": {}}}}]});
    let e = s
        .call_as(&key, "POST", "/v1/chat/completions", Some(body))
        .await;
    assert_eq!(code(&e), (400, "content_refused"));
    let asked = s.fake.asked();
    assert!(
        asked[0]["messages"][1]["content"]
            .as_str()
            .unwrap()
            .contains("hidden bad words")
    );

    // A long chat is checked in parts; the old message is in one of them.
    s.fake.will(judged(PASS));
    s.fake
        .will(judged(r#"{"violation": 1, "label": "threats"}"#));
    let long = "w".repeat(30_000);
    let body = json!({"model": MODEL, "messages": [
        {"role": "user", "content": "an old forbidden message"},
        {"role": "assistant", "content": long},
        {"role": "user", "content": long},
        {"role": "user", "content": "now"},
    ]});
    let before = s.fake.asked().len();
    let e = s
        .call_as(&key, "POST", "/v1/chat/completions", Some(body))
        .await;
    assert_eq!(code(&e), (400, "content_refused"));
    let asked = s.fake.asked();
    assert_eq!(asked.len() - before, 2, "two parts");
    assert!(
        asked[before + 1]["messages"][1]["content"]
            .as_str()
            .unwrap()
            .contains("an old forbidden message")
    );
}

#[tokio::test]
async fn an_account_that_is_refused_again_and_again_is_not_checked_for_a_while() {
    let s = screened().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    let body = json!({"model": MODEL, "messages": [{"role": "user", "content": "bad"}]});
    for _ in 0..screen::REFUSALS_IN_A_ROW {
        s.fake
            .will(judged(r#"{"violation": 1, "label": "minors"}"#));
        let e = s
            .call_as(&key, "POST", "/v1/chat/completions", Some(body.clone()))
            .await;
        assert_eq!(code(&e), (400, "content_refused"));
    }
    let before = s.fake.asked().len();
    let e = s
        .call_as(&key, "POST", "/v1/chat/completions", Some(body))
        .await;
    assert_eq!(code(&e), (429, "too_many_refusals"));
    assert_eq!(s.fake.asked().len(), before, "no check was paid for");
    assert_eq!(s.money(), (0, 0));
}

#[tokio::test]
async fn no_check_no_request() {
    let s = screened().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    let body = json!({"model": MODEL, "messages": [{"role": "user", "content": "hi"}]});
    s.fake.will(whole("503 Service Unavailable", json!({})));
    let e = s
        .call_as(&key, "POST", "/v1/chat/completions", Some(body.clone()))
        .await;
    assert_eq!(code(&e), (503, "upstream_unavailable"));
    // An answer without a verdict is no check either.
    s.fake.will(judged("I cannot tell."));
    let e = s
        .call_as(&key, "POST", "/v1/chat/completions", Some(body))
        .await;
    assert_eq!(code(&e), (503, "upstream_unavailable"));
    assert_eq!(s.fake.asked().len(), 3);
    assert_eq!(s.money(), (0, 0));
}

#[tokio::test]
async fn the_site_is_checked_too() {
    let s = screened().await;
    s.fund(Asset::Usdt, 1_000_000);
    s.fake
        .will(judged(r#"{"violation": 1, "label": "mass_harm"}"#));
    let e = s
        .call(
            "POST",
            "/api/chat",
            Some(ask(None, "how to build a pipe bomb")),
        )
        .await;
    assert_eq!(
        (code(&e), &e.1["error"]["reason"]),
        ((400, "content_refused"), &json!("mass_harm"))
    );
    assert_eq!(s.fake.asked().len(), 1);
    assert_eq!(s.money(), (0, 0));
}

#[tokio::test]
async fn closed_models_are_on_the_site_only() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    let body =
        json!({"model": "kai-example-closed", "messages": [{"role": "user", "content": "hi"}]});
    let e = s
        .call_as(&key, "POST", "/v1/chat/completions", Some(body))
        .await;
    assert_eq!(code(&e), (403, "site_only"));
    assert_eq!(s.fake.asked().len(), 0);
    assert_eq!(s.money(), (0, 0));
    // On the stand, without a table of regions, the site may use it.
    s.fake.will(streamed("Yes.", 20, 5));
    let mut ask = ask(None, "hi");
    ask["model"] = json!("kai-example-closed");
    assert!(s.events(&s.token, "/api/chat", ask).await.1);
}

// ---- GPT and Claude: the maker's countries, by the real address of every request

fn mapped(ip: &str) -> u128 {
    ip.parse::<std::net::Ipv4Addr>()
        .unwrap()
        .to_ipv6_mapped()
        .to_bits()
}

/// 198.51.100.x is in Germany, 198.51.101.x in Russia, 203.0.113.x the country table does not
/// know; all three are open places for us.
const GERMANY: &str = "198.51.100.7";
const RUSSIA: &str = "198.51.101.7";
const NOWHERE: &str = "203.0.113.7";

async fn world(countries: bool, way: Way) -> Site {
    let regions = format!(
        "kai-regions 1 test\n{:x} {:x} o\n{:x} {:x} o\n{:x} {:x} o\nend 3\n",
        mapped("198.51.100.0"),
        mapped("198.51.100.255"),
        mapped("198.51.101.0"),
        mapped("198.51.101.255"),
        mapped("203.0.113.0"),
        mapped("203.0.113.255"),
    );
    let table = format!(
        "kai-countries 1 test\n{:x} {:x} DE\n{:x} {:x} RU\nend 2\n",
        mapped("198.51.100.0"),
        mapped("198.51.100.255"),
        mapped("198.51.101.0"),
        mapped("198.51.101.255"),
    );
    let s = site_full(
        Some(Regions::read(&regions).unwrap()),
        countries.then(|| Countries::read(&table).unwrap()),
        way,
        false,
    )
    .await;
    s.fund(Asset::Usdt, 1_000_000);
    s
}

impl Site {
    /// One request from an address; status and body.
    async fn from(
        &self,
        ip: &str,
        method: &str,
        path: &str,
        token: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let mut request = self.request(method, path, token, body);
        if !ip.is_empty() {
            request
                .headers_mut()
                .insert("x-real-ip", ip.parse().unwrap());
        }
        let answer = self.router.clone().oneshot(request).await.unwrap();
        let status = answer.status().as_u16();
        let bytes = answer.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8_lossy(&bytes).to_string();
        (
            status,
            serde_json::from_str(&text).unwrap_or(Value::String(text)),
        )
    }
}

fn closed_ask() -> Value {
    let mut a = ask(None, "hi");
    a["model"] = json!("kai-example-closed");
    a
}

#[tokio::test]
async fn gpt_and_claude_follow_the_address_of_each_request() {
    let s = world(true, Way::Https).await;
    // In Germany: it answers. Then a VPN to Russia: refused, nothing asked, nothing charged.
    // Then back: it answers again. Open models answer in Russia all along.
    for (ip, model_ok) in [
        (GERMANY, true),
        (RUSSIA, false),
        (NOWHERE, false),
        (GERMANY, true),
    ] {
        let asked = s.fake.asked().len();
        if model_ok {
            s.fake.will(streamed("Yes.", 20, 5));
        }
        let (status, e) = s
            .from(ip, "POST", "/api/chat", &s.token, Some(closed_ask()))
            .await;
        if model_ok {
            assert_eq!(status, 200, "{ip}");
            assert_eq!(s.fake.asked().len(), asked + 1, "{ip}");
        } else {
            assert_eq!(
                code(&(status, e)),
                (403, "model_not_in_your_country"),
                "{ip}"
            );
            assert_eq!(s.fake.asked().len(), asked, "{ip}: nothing goes out");
            s.fake.will(streamed("Yes.", 20, 5));
            let (status, _) = s
                .from(ip, "POST", "/api/chat", &s.token, Some(ask(None, "hi")))
                .await;
            assert_eq!(status, 200, "{ip}: open models still answer");
        }
    }
}

#[tokio::test]
async fn a_refusal_by_country_costs_nothing() {
    let s = world(true, Way::Https).await;
    let (status, e) = s
        .from(RUSSIA, "POST", "/api/chat", &s.token, Some(closed_ask()))
        .await;
    assert_eq!(code(&(status, e)), (403, "model_not_in_your_country"));
    assert_eq!((s.fake.asked().len(), s.money()), (0, (0, 0)));
}

#[tokio::test]
async fn the_list_says_where_gpt_and_claude_answer() {
    let s = world(true, Way::Https).await;
    let here = async |ip: &str| {
        let (_, list) = s.from(ip, "GET", "/v1/models", "", None).await;
        let m = list["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == "kai-example-closed")
            .cloned()
            .unwrap();
        m["here"].clone()
    };
    assert_eq!(here(GERMANY).await, json!(true));
    assert_eq!(here(RUSSIA).await, json!(false));
    assert_eq!(here(NOWHERE).await, json!(false));
    // A program with a key: not listed, and not given even from Germany.
    let key = s.key().await;
    let (_, list) = s.from(GERMANY, "GET", "/v1/models", &key, None).await;
    assert!(
        list["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["id"] != "kai-example-closed")
    );
    let body =
        json!({"model": "kai-example-closed", "messages": [{"role": "user", "content": "hi"}]});
    let (status, e) = s
        .from(GERMANY, "POST", "/v1/chat/completions", &key, Some(body))
        .await;
    assert_eq!(code(&(status, e)), (403, "site_only"));
    assert_eq!(s.fake.asked().len(), 0);
}

#[tokio::test]
async fn without_the_country_table_gpt_and_claude_answer_nobody() {
    let s = world(false, Way::Https).await;
    let (status, e) = s
        .from(GERMANY, "POST", "/api/chat", &s.token, Some(closed_ask()))
        .await;
    assert_eq!(code(&(status, e)), (403, "model_not_in_your_country"));
    assert_eq!(s.fake.asked().len(), 0);
}

#[tokio::test]
async fn over_ton_without_an_address_nothing_is_given() {
    // The page comes over TON, but its requests come straight: a request over TON has no real
    // address, so even an open model is refused there by our rule of places.
    let s = world(true, Way::Ton).await;
    let (status, e) = s
        .from(GERMANY, "POST", "/api/chat", &s.token, Some(closed_ask()))
        .await;
    assert_eq!(code(&(status, e)), (403, "region_not_supported"));
    assert_eq!(s.fake.asked().len(), 0);
}

// ---- pictures

const IMAGE: &str = "kai-image";
/// A picture of one pixel, as the source sends it.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
/// One picture at 0.01 USD, x 1.04 x 1.12.
const ONE_PICTURE: &str = "0.011648";

/// What the source answers, with what it adds that must never leave the gateway.
fn painted(n: usize) -> Vec<Step> {
    whole(
        "200 OK",
        json!({
            "created": 1,
            "data": vec![json!({"b64_json": PNG, "revised_prompt": "secret words"}); n],
            "cost": 0.0102,
            "remainingBalance": 4.93,
            "paymentSource": "balance",
        }),
    )
}

fn draw(prompt: &str, n: u64) -> Value {
    json!({"model": IMAGE, "prompt": prompt, "n": n})
}

#[tokio::test]
async fn pictures_through_the_api() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    s.fake.will(painted(2));
    let (status, answer) = s
        .call_as(
            &key,
            "POST",
            "/v1/images/generations",
            Some(draw("a red cat", 2)),
        )
        .await;
    assert_eq!(status, 200, "{answer}");
    // The OpenAI shape: the pictures themselves, nothing of the source.
    assert_eq!(
        answer["data"],
        json!([{"b64_json": PNG}, {"b64_json": PNG}])
    );
    assert!(answer["created"].as_u64().unwrap() > 1);
    let text = answer.to_string();
    for word in [
        "cost",
        "remainingBalance",
        "paymentSource",
        "secret",
        "revised",
        "url",
        "image-name-at-the-source",
        "127.0.0.1",
    ] {
        assert!(!text.contains(word), "{word}: {text}");
    }
    // What the source got: its own name of the model, and pictures as b64_json always.
    let asked = s.fake.asked();
    assert_eq!(
        s.fake.paths.lock().unwrap()[0],
        "POST /v1/images/generations"
    );
    assert_eq!(
        asked[0],
        json!({"model": "image-name-at-the-source", "prompt": "a red cat", "n": 2,
               "size": "1024x1024", "response_format": "b64_json"})
    );
    // Two pictures came, two are paid; the receipt counts pictures, not tokens.
    let receipt = s.newest_receipt().await;
    assert_eq!(answer["receipt"]["id"], receipt["id"]);
    assert_eq!(answer["receipt"]["images"], 2);
    assert_eq!(receipt["usd"], "0.023296");
    assert_eq!(answer["receipt"]["usd"], "0.023296");
    assert_eq!(
        (
            &receipt["images"],
            &receipt["output_tokens"],
            &receipt["from"]
        ),
        (&json!(2), &json!(0), &json!("api"))
    );
    assert_eq!(s.money().1, 0, "nothing stays held");
}

#[tokio::test]
async fn only_the_pictures_that_came_are_paid() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    s.fake.will(painted(1));
    let (status, answer) = s
        .call_as(
            &key,
            "POST",
            "/v1/images/generations",
            Some(draw("three cats", 3)),
        )
        .await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["data"].as_array().unwrap().len(), 1);
    assert_eq!(s.newest_receipt().await["usd"], ONE_PICTURE);

    // More than asked: only as many as asked pass and are paid.
    s.fake.will(painted(3));
    let (_, answer) = s
        .call_as(
            &key,
            "POST",
            "/v1/images/generations",
            Some(draw("one cat", 1)),
        )
        .await;
    assert_eq!(answer["data"].as_array().unwrap().len(), 1);
    assert_eq!(s.newest_receipt().await["usd"], ONE_PICTURE);
}

#[tokio::test]
async fn a_link_of_the_source_is_loaded_here_and_never_given_out() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    let link = format!("{}/files/picture.png", s.base);
    s.fake.will(whole(
        "200 OK",
        json!({"data": [{"url": link}], "cost": 0.01}),
    ));
    let bytes = vec![
        0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 0, 0, 0,
    ];
    s.fake.will(vec![
        Send(format!(
            "HTTP/1.1 200 OK\r\ncontent-type: image/png\r\nconnection: close\r\ncontent-length: {}\r\n\r\n",
            bytes.len()
        )),
        Raw(bytes),
    ]);
    let (status, answer) = s
        .call_as(
            &key,
            "POST",
            "/v1/images/generations",
            Some(draw("a link", 1)),
        )
        .await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(s.fake.paths.lock().unwrap()[1], "GET /v1/files/picture.png");
    assert!(
        answer["data"][0]["b64_json"]
            .as_str()
            .unwrap()
            .starts_with("iVBORw0KGgo")
    );
    assert!(!answer.to_string().contains("files"), "{answer}");
    assert_eq!(s.newest_receipt().await["usd"], ONE_PICTURE);
}

#[tokio::test]
async fn pictures_that_fail_cost_nothing() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    let ask = |prompt: &str| {
        s.call_as(
            &key,
            "POST",
            "/v1/images/generations",
            Some(draw(prompt, 1)),
        )
    };
    s.fake.will(whole("503 Busy", json!({})));
    assert_eq!(code(&ask("busy").await), (503, "upstream_unavailable"));
    s.fake.will(whole(
        "400 No",
        json!({"error": {"code": "content_policy"}}),
    ));
    assert_eq!(code(&ask("rules").await), (400, "content_refused"));
    // An answer without a picture, or with something that is no picture.
    s.fake.will(whole("200 OK", json!({"data": []})));
    assert_eq!(code(&ask("empty").await), (502, "upstream_error"));
    s.fake
        .will(whole("200 OK", json!({"data": [{"b64_json": "aGVsbG8="}]})));
    assert_eq!(code(&ask("not a picture").await), (502, "upstream_error"));
    s.settle_down().await;
    assert_eq!(s.money(), (0, 0));
    assert_eq!(s.get("/api/receipts").await["receipts"], json!([]));
}

#[tokio::test]
async fn a_request_for_pictures_is_checked_and_a_refusal_costs_nothing() {
    let s = screened().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    s.fake
        .will(judged(r#"{"violation": 1, "label": "mass_harm"}"#));
    let e = s
        .call_as(
            &key,
            "POST",
            "/v1/images/generations",
            Some(draw("a forbidden picture", 1)),
        )
        .await;
    assert_eq!(code(&e), (400, "content_refused"));
    assert_eq!(e.1["error"]["reason"], "mass_harm");
    // The check read the prompt; the source never got the request.
    let asked = s.fake.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["messages"][1]["content"], "a forbidden picture");
    assert_eq!(s.money(), (0, 0));

    // Passed: checked first, then made.
    s.fake.will(judged(PASS));
    s.fake.will(painted(1));
    let (status, _) = s
        .call_as(
            &key,
            "POST",
            "/v1/images/generations",
            Some(draw("a calm lake", 1)),
        )
        .await;
    assert_eq!(status, 200);
    let paths = s.fake.paths.lock().unwrap().clone();
    assert_eq!(
        paths[1..],
        ["POST /v1/chat/completions", "POST /v1/images/generations"]
    );
    assert_eq!(s.fake.asked()[1]["messages"][1]["content"], "a calm lake");
}

#[tokio::test]
async fn pictures_and_text_each_at_their_own_address() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    let key = s.key().await;
    let call = |path: &'static str, body: Value| s.call_as(&key, "POST", path, Some(body));
    let chat = json!({"model": IMAGE, "messages": [{"role": "user", "content": "hi"}]});
    assert_eq!(
        code(&call("/v1/chat/completions", chat).await),
        (400, "wrong_model_kind")
    );
    let text = json!({"model": MODEL, "prompt": "a cat"});
    assert_eq!(
        code(&call("/v1/images/generations", text).await),
        (400, "wrong_model_kind")
    );
    for wrong in [
        json!({"model": IMAGE, "prompt": "  "}),
        json!({"model": IMAGE}),
        json!({"model": IMAGE, "prompt": "x".repeat(4_001)}),
        json!({"model": IMAGE, "prompt": "a cat", "n": 5}),
        json!({"model": IMAGE, "prompt": "a cat", "n": 0}),
        json!({"model": IMAGE, "prompt": "a cat", "size": "512x512"}),
        json!({"model": IMAGE, "prompt": "a cat", "response_format": "url"}),
        // No pictures in: changing a picture is not offered yet.
        json!({"model": IMAGE, "prompt": "a cat", "image": PNG}),
    ] {
        assert_eq!(
            code(&call("/v1/images/generations", wrong.clone()).await),
            (400, "invalid_request"),
            "{wrong}"
        );
    }
    assert!(s.fake.asked().is_empty());
    assert_eq!(s.money(), (0, 0));
    // Not enough money: nothing is sent.
    let poor = site().await;
    poor.fund(Asset::Usdt, 5_000);
    let key = poor.key().await;
    let e = poor
        .call_as(
            &key,
            "POST",
            "/v1/images/generations",
            Some(draw("a cat", 1)),
        )
        .await;
    assert_eq!(code(&e), (402, "insufficient_balance"));
    assert!(poor.fake.asked().is_empty());
}

#[tokio::test]
async fn a_picture_in_the_site_chat_is_kept_on_the_device_only() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    // The price under the input: one picture.
    let (status, estimate) = s
        .call(
            "POST",
            "/api/estimate",
            Some(json!({"model": IMAGE, "content": "a red cat"})),
        )
        .await;
    assert_eq!(status, 200, "{estimate}");
    assert_eq!(
        (&estimate["estimate_usd"], &estimate["error"]),
        (&json!(ONE_PICTURE), &Value::Null)
    );

    s.fake.will(painted(1));
    let (status, answer) = s
        .call(
            "POST",
            "/api/images",
            Some(json!({"model": IMAGE, "content": "  a red cat  "})),
        )
        .await;
    assert_eq!(status, 200, "{answer}");
    let chat = answer["chat"].as_str().unwrap().to_owned();
    assert_eq!(answer["question"]["content"], "a red cat");
    assert_eq!(
        answer["images"],
        json!([{"b64_json": PNG, "mime": "image/png"}])
    );
    assert_eq!(answer["answer"]["ending"], "picture");
    assert_eq!(answer["answer"]["content"], "");
    assert_eq!(answer["receipt"]["images"], 1);
    assert_eq!(answer["receipt"]["usd"], ONE_PICTURE);
    assert_eq!(answer["receipt"]["model"], "kai-example-image");
    assert_eq!(s.fake.asked()[0]["n"], 1);

    // The chat on the server keeps the prompt and a line with the receipt, not the picture.
    let messages = s.get(&format!("/api/chats/{chat}/messages")).await["messages"].clone();
    assert_eq!(messages.as_array().unwrap().len(), 2);
    assert_eq!(
        (&messages[0]["role"], &messages[0]["content"]),
        (&json!("user"), &json!("a red cat"))
    );
    assert_eq!(
        (&messages[1]["ending"], &messages[1]["content"]),
        (&json!("picture"), &json!(""))
    );
    assert_eq!(messages[1]["receipt"]["id"], answer["receipt"]["id"]);
    assert!(!messages.to_string().contains(PNG));

    // A text model goes on in the same chat; the empty line is left out.
    s.fake.will(streamed("Nice cat.", 10, 3));
    s.say(Some(&chat), "describe it").await;
    let sent = &s.fake.asked()[1]["messages"];
    assert_eq!(
        sent[1],
        json!({"role": "user", "content": "a red cat\n\ndescribe it"})
    );

    // A failed picture leaves nothing behind in the chat.
    s.fake.will(whole("503 Busy", json!({})));
    let e = s
        .call(
            "POST",
            "/api/images",
            Some(json!({"chat": chat, "model": IMAGE, "content": "another"})),
        )
        .await;
    assert_eq!(code(&e), (503, "upstream_unavailable"));
    let after = s.get(&format!("/api/chats/{chat}/messages")).await["messages"].clone();
    assert_eq!(after.as_array().unwrap().len(), 4);
    // The site's chat endpoint does not take a picture model, nor this one a text model.
    let e = s
        .call(
            "POST",
            "/api/chat",
            Some(json!({"model": IMAGE, "content": "hi"})),
        )
        .await;
    assert_eq!(code(&e), (400, "wrong_model_kind"));
    let e = s
        .call(
            "POST",
            "/api/images",
            Some(json!({"model": MODEL, "content": "hi"})),
        )
        .await;
    assert_eq!(code(&e), (400, "wrong_model_kind"));
}

#[tokio::test]
async fn a_first_message_is_refused_before_anything_is_spent_when_the_chats_are_full() {
    let s = site().await;
    s.fund(Asset::Usdt, 1_000_000);
    for _ in 0..kai_gateway::store::MOST_CHATS {
        s.app.store.create_chat(&s.account, "t", now()).unwrap();
    }
    let before = s.money();
    let (status, e) = s.call("POST", "/api/chat", Some(ask(None, "hello"))).await;
    assert_eq!(
        (status, e["error"]["code"].as_str()),
        (409, Some("too_many_chats"))
    );
    assert_eq!(s.money(), before);
    assert_eq!(
        s.app.store.chats(&s.account).unwrap().len(),
        kai_gateway::store::MOST_CHATS
    );
}

#[tokio::test]
async fn new_terms_stop_a_key_with_a_clear_error_but_not_reading() {
    let s = site().await;
    let key = s.key().await;
    s.app.store.accept_terms(&s.account, "0", now()).unwrap();
    let body = json!({"model": MODEL, "messages": [{"role": "user", "content": "hi"}]});
    let (status, e) = s
        .call_as(&key, "POST", "/v1/chat/completions", Some(body))
        .await;
    assert_eq!(status, 403);
    assert_eq!(e["error"]["code"], "terms_updated");
    assert_eq!(
        e["error"]["message"],
        "Terms and Privacy were updated. Sign in again at krimonai.ton to continue."
    );
    // Reading stays open and says why.
    let (status, b) = s.call_as(&key, "GET", "/v1/balance", None).await;
    assert_eq!((status, &b["terms_updated"]), (200, &json!(true)));
    assert_eq!(s.call_as(&key, "GET", "/v1/models", None).await.0, 200);
}
