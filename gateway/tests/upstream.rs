//! Slice 3 against a fake model source: a socket on localhost that plays a script.

use std::time::Duration;

use axum::response::IntoResponse;
use http_body_util::BodyExt;
use kai_gateway::{
    http::Error,
    models::{Model, Models},
    pricing::{Fee, Rates, USD, Usage},
    upstream::{Fault, Request, Stream, Timeouts, Upstream},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
    time::sleep,
};

const KEY: &str = "secret-key";
/// Everything in the fake's answers that must not get out.
const MARK: &str = "acme";

// ---- the fake source

enum Step {
    Send(String),
    Wait(u64),
}
use Step::{Send, Wait};

/// Plays the script to one caller and then closes the connection.
/// The task returns the request it got: its head and its body.
async fn source(script: Vec<Step>) -> (Upstream, JoinHandle<(String, Value)>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1/", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut got = Vec::new();
        let (head, body) = loop {
            let mut part = [0; 4096];
            let n = socket.read(&mut part).await.unwrap();
            assert!(n > 0, "the request came whole");
            got.extend_from_slice(&part[..n]);
            let text = String::from_utf8_lossy(&got);
            if let Some((head, body)) = text.split_once("\r\n\r\n")
                && let Ok(body) = serde_json::from_str(body)
            {
                break (head.to_owned(), body);
            }
        };
        for step in script {
            match step {
                // The caller may have gone: that is a part of some tests.
                Send(text) => drop(socket.write_all(text.as_bytes()).await),
                Wait(ms) => sleep(Duration::from_millis(ms)).await,
            }
        }
        (head, body)
    });
    let short = Timeouts {
        connect: Duration::from_secs(2),
        silence: Duration::from_millis(300),
        total: Duration::from_millis(1500),
        beat: Duration::from_millis(100),
    };
    (Upstream::new(&base, KEY, short).unwrap(), task)
}

fn answer(status: &str, body: &Value) -> Vec<Step> {
    let body = body.to_string();
    vec![Send(format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\nx-acme-provider: acme\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    ))]
}

fn http_chunk(text: &str) -> Step {
    Send(format!("{:x}\r\n{text}\r\n", text.len()))
}

fn event(v: Value) -> Step {
    http_chunk(&format!("data: {v}\n\n"))
}

fn piece(delta: Value, finish: Value) -> Step {
    event(json!({
        "id": "acme-1", "object": "chat.completion.chunk", "created": 1, "model": "acme/model", "provider": "acme",
        "system_fingerprint": "acme", "choices": [{"index": 0, "delta": delta, "finish_reason": finish, "acme": 1}],
    }))
}

fn usage_event() -> Step {
    event(json!({"id": "acme-1", "choices": [], "usage": {
        "prompt_tokens": 20, "completion_tokens": 5, "total_tokens": 25, "cost": 0.1, "provider": "acme",
        "prompt_tokens_details": {"cached_tokens": 8, "acme": 1},
    }}))
}

fn streamed(steps: Vec<Step>) -> Vec<Step> {
    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nx-acme: 1\r\ntransfer-encoding: chunked\r\n\r\n";
    std::iter::once(Send(head.into())).chain(steps).collect()
}

fn done() -> [Step; 2] {
    [http_chunk("data: [DONE]\n\n"), Send("0\r\n\r\n".into())]
}

// ---- the caller

fn models() -> Models {
    Models::parse(include_str!("../models.example.json")).unwrap_or_else(|e| panic!("{e}"))
}

fn ask(m: &Model) -> Request {
    parse(
        m,
        json!({"model": m.id, "messages": [{"role": "user", "content": "Hello, world"}]}),
    )
    .unwrap()
}

fn parse(m: &Model, body: Value) -> Result<Request, Fault> {
    Request::parse(m, &body)
}

/// Everything a stream gives until its end, and how it ended.
async fn all(stream: &mut Stream) -> (Vec<Value>, Option<Fault>) {
    let mut chunks = Vec::new();
    loop {
        match stream.next().await {
            Ok(Some(c)) => chunks.push(c),
            Ok(None) => return (chunks, None),
            Err(f) => {
                assert_eq!(stream.next().await, Ok(None), "nothing comes after a fault");
                return (chunks, Some(f));
            }
        }
    }
}

fn text(chunks: &[Value]) -> String {
    chunks
        .iter()
        .filter_map(|c| c["choices"][0]["delta"]["content"].as_str())
        .collect()
}

fn anonymous(v: &Value) {
    assert!(!v.to_string().contains(MARK), "{v}");
}

async fn shown(fault: impl Into<Error>) -> (u16, Value) {
    let r = fault.into().into_response();
    let status = r.status().as_u16();
    (
        status,
        serde_json::from_slice(&r.into_body().collect().await.unwrap().to_bytes()).unwrap(),
    )
}

// ---- whole answers

fn whole_answer() -> Value {
    json!({
        "id": "acme-1", "object": "chat.completion", "created": 1, "model": "acme/model", "provider": "acme",
        "system_fingerprint": "acme", "service_tier": "acme",
        "choices": [{"index": 0, "finish_reason": "stop", "native_finish_reason": "acme", "message": {
            "role": "assistant", "content": "Hi!", "reasoning": "Greet back.", "annotations": ["acme"],
        }}],
        "usage": {"prompt_tokens": 20, "completion_tokens": 5, "total_tokens": 25, "cost": 0.1, "provider": "acme"},
    })
}

#[test]
fn a_level_the_model_does_not_take_is_refused_before_the_source() {
    let mut list: Value = serde_json::from_str(include_str!("../models.example.json")).unwrap();
    let at = list["models"]
        .as_array()
        .unwrap()
        .iter()
        .position(|m| m["id"] == "kai-example")
        .unwrap();
    list["models"][at]["efforts"] = json!(["none", "high"]);
    let models = Models::parse(&list.to_string()).unwrap();
    let m = models.get("kai-example").unwrap();
    let with = |level: Value| {
        parse(
            m,
            json!({"model": "kai-example", "messages": [{"role": "user", "content": "Hi"}], "reasoning_effort": level}),
        )
    };
    assert!(with(json!("high")).is_ok() && with(json!("none")).is_ok());
    for level in [json!("low"), json!("banana"), json!(5)] {
        assert!(matches!(with(level), Err(Fault::Request(_))));
    }
}

#[tokio::test]
async fn a_request_and_its_price() {
    let models = models();
    let m = models.get("kai-example").unwrap();
    let request = parse(m, json!({
        "model": "kai-example", "messages": [{"role": "user", "content": "Hello, world", "cache_control": {}}],
        "temperature": 0.5, "max_completion_tokens": 100, "reasoning_effort": "low", "stop": null,
        "user": "someone", "metadata": {"a": 1}, "models": ["dear"], "plugins": [{"id": "web"}],
    }))
    .unwrap();
    let rates = Rates::new(400, Fee::Standard);
    let quote = rates.quote(m, request.input, request.asked, USD).unwrap();
    assert_eq!(quote.max_tokens, 100);

    let (upstream, got) = source(answer("200 OK", &whole_answer())).await;
    let (answer, used) = upstream
        .complete(m, &request, quote.max_tokens)
        .await
        .unwrap();
    anonymous(&answer);
    assert!(answer["id"].as_str().unwrap().starts_with("chatcmpl-"));
    assert_eq!(
        (&answer["model"], &answer["object"]),
        (&json!("kai-example"), &json!("chat.completion"))
    );
    assert_eq!(
        answer["choices"],
        json!([{"index": 0, "finish_reason": "stop", "message": {
            "role": "assistant", "content": "Hi!", "reasoning_content": "Greet back.",
        }}])
    );
    assert_eq!(
        answer["usage"],
        json!({
            "prompt_tokens": 20, "completion_tokens": 5, "total_tokens": 25, "prompt_tokens_details": {"cached_tokens": 0},
        })
    );
    assert_eq!(
        used,
        Usage {
            input: 20,
            cached: 0,
            output: 5,
            counted_here: false
        }
    );
    // (20 x 0.25 + 5 x 1.00) micro-USD x 1.04 x 1.12
    assert_eq!(rates.charge(m, &used, quote.hold), 11_648_000);

    // What the source got: our limit, its own model name, and nothing about the caller.
    let (head, body) = got.await.unwrap();
    assert!(
        head.starts_with("POST /v1/chat/completions HTTP/1.1"),
        "{head}"
    );
    assert!(head.contains(&format!("authorization: Bearer {KEY}")));
    assert_eq!(
        body,
        json!({
            "model": "name-at-the-source", "messages": [{"role": "user", "content": "Hello, world"}],
            "temperature": 0.5, "max_tokens": 100, "reasoning_effort": "low", "stream": false,
        })
    );
}

#[tokio::test]
async fn tool_calls_get_our_ids() {
    let models = models();
    let m = models.get("kai-example").unwrap();
    let mut raw = whole_answer();
    raw["choices"][0]["finish_reason"] = json!("tool_calls");
    raw["choices"][0]["message"] = json!({"role": "assistant", "content": null, "tool_calls": [
        {"id": "acme-a", "type": "function", "function": {"name": "f", "arguments": "{}", "acme": 1}},
        {"id": "acme-b", "type": "function", "function": {"name": "g", "arguments": "{}"}},
    ]});
    let (upstream, _) = source(answer("200 OK", &raw)).await;
    let (answer, _) = upstream.complete(m, &ask(m), 10).await.unwrap();
    anonymous(&answer);
    let message = &answer["choices"][0]["message"];
    assert_eq!(
        (
            &message["content"],
            &message["tool_calls"][0]["function"]["name"]
        ),
        (&Value::Null, &json!("f"))
    );
    assert_ne!(
        message["tool_calls"][0]["id"],
        message["tool_calls"][1]["id"]
    );

    let part = |n: u64, id: Value, f: Value| {
        piece(
            json!({"tool_calls": [{"index": n, "id": id, "function": f}]}),
            Value::Null,
        )
    };
    let mut steps = vec![
        part(0, json!("acme-a"), json!({"name": "f", "arguments": ""})),
        part(0, Value::Null, json!({"arguments": "{\"a\":"})),
        part(0, json!("acme-a"), json!({"arguments": "1}"})), // some repeat the id
        part(1, json!("acme-b"), json!({"name": "g", "arguments": "{}"})),
        piece(json!({}), json!("tool_calls")),
    ];
    steps.extend(done());
    let (upstream, _) = source(streamed(steps)).await;
    let (chunks, fault) = all(&mut upstream.stream(m, &ask(m), 10).await.unwrap()).await;
    assert_eq!(fault, None);
    chunks.iter().for_each(anonymous);
    let call = |n: usize| &chunks[n]["choices"][0]["delta"]["tool_calls"][0];
    assert!(call(0)["id"].as_str().unwrap().starts_with("call_"));
    assert_eq!(
        (&call(0)["id"], &call(1)["id"]),
        (&call(2)["id"], &Value::Null)
    );
    assert_ne!(call(0)["id"], call(3)["id"]);
}

#[tokio::test]
async fn answers_without_usage_are_counted_here() {
    let models = models();
    let m = models.get("kai-example").unwrap();
    for usage in [
        Value::Null,
        json!({}),
        json!({"prompt_tokens": 0, "completion_tokens": 0}),
        json!({"prompt_tokens": 9, "completion_tokens": 0}),
    ] {
        let mut raw = whole_answer();
        raw["usage"] = usage;
        let (upstream, _) = source(answer("200 OK", &raw)).await;
        let (answer, used) = upstream.complete(m, &ask(m), 10).await.unwrap();
        // "Hi!" and "Greet back." are 14 quarters; the prompt is 27 and 4 tokens. The hold counts more.
        assert_eq!(
            used,
            Usage {
                input: 11,
                cached: 0,
                output: 4,
                counted_here: true
            }
        );
        assert_eq!(answer["usage"]["completion_tokens"], 4);
    }
}

// ---- streams

#[tokio::test]
async fn a_stream() {
    let models = models();
    let m = models.get("kai-example").unwrap();
    let long = format!(
        "data: {}\r\n\r\n",
        json!({"choices": [{"delta": {"content": "好的 👍"}}]})
    );
    let cut = long.find('的').unwrap();
    let mut steps = vec![
        http_chunk(": acme is thinking\n\n"),
        piece(json!({"role": "assistant", "content": ""}), Value::Null),
        piece(json!({"reasoning": "Greet."}), Value::Null),
        piece(json!({"content": "Hi! "}), Value::Null),
        http_chunk(&long[..cut]), // one event in two pieces, and slowly
        Wait(50),
        http_chunk(&long[cut..]),
        piece(json!({}), json!("stop")),
        usage_event(),
    ];
    steps.extend(done());
    let (upstream, got) = source(streamed(steps)).await;
    let mut stream = upstream.stream(m, &ask(m), 10).await.unwrap();
    let (chunks, fault) = all(&mut stream).await;
    assert_eq!((fault, text(&chunks).as_str()), (None, "Hi! 好的 👍"));
    for c in &chunks {
        anonymous(c);
        assert_eq!(
            (&c["id"], &c["model"]),
            (&chunks[0]["id"], &json!("kai-example"))
        );
    }
    assert_eq!(
        chunks[1]["choices"][0]["delta"],
        json!({"reasoning_content": "Greet."})
    );
    let [.., finish, last] = &chunks[..] else {
        panic!()
    };
    assert_eq!(finish["choices"][0]["finish_reason"], "stop");
    assert_eq!(
        (&last["choices"], &last["usage"]),
        (
            &json!([]),
            &json!({
                "prompt_tokens": 20, "completion_tokens": 5, "total_tokens": 25, "prompt_tokens_details": {"cached_tokens": 8},
            })
        )
    );
    assert_eq!(
        stream.used(),
        Some(Usage {
            input: 20,
            cached: 8,
            output: 5,
            counted_here: false
        })
    );
    let (_, body) = got.await.unwrap();
    assert_eq!(
        (&body["stream"], &body["stream_options"]),
        (&json!(true), &json!({"include_usage": true}))
    );
}

#[tokio::test]
async fn a_stream_without_usage_is_counted_here() {
    let models = models();
    let m = models.get("kai-example").unwrap();
    // It also ends without [DONE], which is fine after a finish_reason.
    let steps = vec![
        piece(json!({"content": "Hello, world"}), json!("stop")),
        Send("0\r\n\r\n".into()),
    ];
    let (upstream, _) = source(streamed(steps)).await;
    let mut stream = upstream.stream(m, &ask(m), 10).await.unwrap();
    let (chunks, fault) = all(&mut stream).await;
    assert_eq!(
        (
            fault,
            chunks.last().unwrap()["usage"]["completion_tokens"].as_u64()
        ),
        (None, Some(3))
    );
    assert!(stream.used().unwrap().counted_here);
}

#[tokio::test]
async fn a_broken_stream_costs_only_what_came() {
    let models = models();
    let m = models.get("kai-example").unwrap();
    let hello = || piece(json!({"content": "Hello, world"}), Value::Null);
    let error = || event(json!({"error": {"message": "acme is down", "code": 502}}));
    for (what, ending) in [
        ("the connection closes", vec![]),
        (
            "the body ends without finish_reason",
            vec![Send("0\r\n\r\n".into())],
        ),
        ("silence", vec![Wait(1000)]),
        ("an error event", vec![error()]),
        ("not JSON", vec![http_chunk("data: acme\n\n")]),
    ] {
        let (upstream, _) =
            source(streamed(std::iter::once(hello()).chain(ending).collect())).await;
        let mut stream = upstream.stream(m, &ask(m), 10).await.unwrap();
        let (chunks, fault) = all(&mut stream).await;
        assert_eq!(
            (text(&chunks).as_str(), fault),
            ("Hello, world", Some(Fault::Cut)),
            "{what}"
        );
        assert_eq!(
            stream.used(),
            Some(Usage {
                input: 11,
                cached: 0,
                output: 3,
                counted_here: true
            }),
            "{what}"
        );
    }
    // Before the first word nothing is charged.
    for (ending, fault) in [
        (vec![], Fault::Broken),
        (vec![Wait(1000)], Fault::Unavailable),
        (vec![error()], Fault::Unavailable),
        (done().into(), Fault::Broken),
    ] {
        let (upstream, _) = source(streamed(ending)).await;
        let mut stream = upstream.stream(m, &ask(m), 10).await.unwrap();
        assert_eq!(all(&mut stream).await, (vec![], Some(fault)));
        assert_eq!(stream.used(), None);
    }
}

#[tokio::test]
async fn a_reader_who_leaves_pays_for_what_came() {
    let models = models();
    let m = models.get("kai-example").unwrap();
    let steps = vec![
        piece(json!({"content": "Hello, world"}), Value::Null),
        Wait(1000),
    ];
    let (upstream, _) = source(streamed(steps)).await;
    let mut stream = upstream.stream(m, &ask(m), 10).await.unwrap();
    assert_eq!(stream.used(), None);
    stream.next().await.unwrap();
    assert_eq!(stream.used().unwrap().output, 3);
}

#[tokio::test]
async fn an_endless_stream_ends() {
    let models = models();
    let m = models.get("kai-example").unwrap();
    // Comments break the silence, but the time for the whole answer still runs out.
    let steps = (0..20)
        .flat_map(|_| [http_chunk(": wait\n\n"), Wait(200)])
        .collect();
    let (upstream, _) = source(streamed(steps)).await;
    let mut stream = upstream.stream(m, &ask(m), 10).await.unwrap();
    assert_eq!(all(&mut stream).await, (vec![], Some(Fault::Unavailable)));

    let line = http_chunk(&format!("data: {}", "a".repeat(2 << 20)));
    let (upstream, _) = source(streamed(vec![line])).await;
    let mut stream = upstream.stream(m, &ask(m), 10).await.unwrap();
    assert_eq!(all(&mut stream).await, (vec![], Some(Fault::Broken)));
}

// ---- errors

#[tokio::test]
async fn errors_of_the_source_become_ours() {
    let models = models();
    let m = models.get("kai-example").unwrap();
    let error = |message: &str, code: Value| json!({"error": {"message": message, "type": "acme", "code": code}});
    for (status, body, ours, code) in [
        (
            "400 Bad Request",
            error("acme: bad value", json!("acme")),
            400,
            "invalid_request",
        ),
        (
            "400 Bad Request",
            error("Maximum context length is 5", Value::Null),
            400,
            "context_length_exceeded",
        ),
        (
            "400 Bad Request",
            error("acme", json!("context_length_exceeded")),
            400,
            "context_length_exceeded",
        ),
        (
            "401 Unauthorized",
            error("acme: wrong key", Value::Null),
            503,
            "upstream_unavailable",
        ),
        (
            "402 Payment Required",
            error("acme: top up", Value::Null),
            503,
            "upstream_unavailable",
        ),
        (
            "404 Not Found",
            error("acme has no such model", Value::Null),
            503,
            "upstream_unavailable",
        ),
        (
            "429 Too Many Requests",
            error("acme: slow down", Value::Null),
            503,
            "upstream_unavailable",
        ),
        ("302 Found", json!("acme"), 503, "upstream_unavailable"),
        (
            "500 Internal Server Error",
            json!("acme"),
            502,
            "upstream_error",
        ),
        (
            "503 Service Unavailable",
            json!("acme"),
            503,
            "upstream_unavailable",
        ),
        (
            "200 OK",
            error("acme", json!(429)),
            503,
            "upstream_unavailable",
        ),
        ("200 OK", error("acme", Value::Null), 502, "upstream_error"),
        ("200 OK", json!({"choices": []}), 502, "upstream_error"),
        ("200 OK", json!("acme"), 502, "upstream_error"),
    ] {
        let (upstream, _) = source(answer(status, &body)).await;
        let fault = upstream.complete(m, &ask(m), 10).await.unwrap_err();
        let (http, shown) = shown(fault).await;
        assert_eq!(
            (http, shown["error"]["code"].as_str().unwrap()),
            (ours, code),
            "{status} {body}"
        );
        anonymous(&shown);
        if !status.starts_with("200") {
            let (upstream, _) = source(answer(status, &body)).await;
            assert_eq!(
                upstream.stream(m, &ask(m), 10).await.err(),
                Some(fault),
                "{status}, streaming"
            );
        }
    }
}

#[tokio::test]
async fn slow_cut_and_missing_sources() {
    let models = models();
    let m = models.get("kai-example").unwrap();
    let (upstream, _) = source(vec![Wait(5000)]).await;
    assert_eq!(
        upstream.complete(m, &ask(m), 10).await.unwrap_err(),
        Fault::Unavailable
    );
    let (upstream, _) = source(vec![Wait(5000)]).await;
    assert_eq!(
        upstream.stream(m, &ask(m), 10).await.err(),
        Some(Fault::Unavailable)
    );

    // Slower than a stream may be, but in time for a whole answer.
    let mut script = vec![Wait(600)];
    script.extend(answer("200 OK", &whole_answer()));
    let (upstream, _) = source(script).await;
    assert!(upstream.complete(m, &ask(m), 10).await.is_ok());

    let half = Send("HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\n{\"choices\"".into());
    let (upstream, _) = source(vec![half]).await;
    assert_eq!(
        upstream.complete(m, &ask(m), 10).await.unwrap_err(),
        Fault::Broken
    );

    let port = TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let nobody = Upstream::new(&format!("http://{port}"), KEY, Timeouts::default()).unwrap();
    assert_eq!(
        nobody.complete(m, &ask(m), 10).await.unwrap_err(),
        Fault::Unavailable
    );
}

#[tokio::test]
async fn messages_about_money_and_length() {
    let models = models();
    let m = models.get("kai-example").unwrap();
    let rates = Rates::new(0, Fee::Standard);
    let (status, body) = shown(rates.quote(m, 10_000, None, USD / 1000).unwrap_err()).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (402, &json!("insufficient_balance"))
    );
    assert_eq!(
        body["error"]["message"],
        "Not enough money for this request: about 0.01 USD needed, 0.00 USD left. Top up at krimonai.ton."
    );
    let (status, body) = shown(rates.quote(m, 40_000, None, USD).unwrap_err()).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (400, &json!("context_length_exceeded"))
    );
}

// ---- requests and configuration

#[test]
fn requests_we_cannot_price_are_refused() {
    let models = models();
    let m = models.get("kai-example").unwrap();
    let hi = json!([{"role": "user", "content": "hi"}]);
    let image =
        json!([{"role": "user", "content": [{"type": "image_url", "image_url": {"url": "x"}}]}]);
    for bad in [
        json!([]),
        json!({}),
        json!({"messages": []}),
        json!({"messages": ["hi"]}),
        json!({"messages": [{"role": "user", "content": 1}]}),
        json!({"messages": image}),
        json!({"messages": hi, "n": 2}),
        json!({"messages": hi, "max_tokens": 0}),
        json!({"messages": hi, "max_tokens": "many"}),
        json!({"messages": hi, "tools": [{"type": "web_search"}]}),
    ] {
        assert!(
            matches!(parse(m, bad.clone()), Err(Fault::Request(_))),
            "{bad}"
        );
    }
    let parts = json!([{"role": "user", "content": [{"type": "text", "text": "hi"}]}]);
    assert!(parse(m, json!({"messages": parts, "n": 1, "max_tokens": null})).is_ok());
    // Tools are a part of the prompt and cost money.
    let tools =
        json!([{"type": "function", "function": {"name": "f", "description": "a".repeat(400)}}]);
    let with = parse(m, json!({"messages": hi, "tools": tools}))
        .unwrap()
        .input;
    assert!(with > parse(m, json!({"messages": hi})).unwrap().input + 100);
}

#[test]
fn the_address_must_be_safe() {
    let new = |url: &str, key: &str| Upstream::new(url, key, Timeouts::default()).err();
    assert_eq!(new("https://source.example/api/v1", KEY), None);
    assert_eq!(new("http://localhost:1234/v1", KEY), None);
    for bad in [
        "http://source.example",
        "source.example",
        "",
        "ftp://localhost",
        "https://a:b@source.example",
        "https://source.example?a=b",
    ] {
        assert!(new(bad, KEY).is_some(), "{bad}");
    }
    for bad in ["", " ", "a\nb"] {
        let e = new("https://source.example", bad).unwrap();
        assert!(!e.contains("source.example"));
    }
}

#[tokio::test]
async fn closed_models_use_their_own_key() {
    const CLOSED: &str = "another-token";
    let models = models();
    let (open, closed) = (
        models.get("kai-example").unwrap(),
        models.get("kai-example-closed").unwrap(),
    );
    let sent = |head: &str, key: &str| head.contains(&format!("authorization: Bearer {key}"));
    for (m, wants, other) in [(open, KEY, CLOSED), (closed, CLOSED, KEY)] {
        let (upstream, got) = source(answer("200 OK", &whole_answer())).await;
        let upstream = upstream.with_closed_key(CLOSED).unwrap();
        upstream.complete(m, &ask(m), 100).await.unwrap();
        let (head, _) = got.await.unwrap();
        assert!(sent(&head, wants) && !head.contains(other), "{}", m.id);
    }
    // Without a closed key, a closed model keeps the main one.
    let (upstream, got) = source(answer("200 OK", &whole_answer())).await;
    upstream.complete(closed, &ask(closed), 100).await.unwrap();
    let (head, _) = got.await.unwrap();
    assert!(sent(&head, KEY) && !head.contains(CLOSED));
    // A bad key does not load, and its text is not repeated.
    let err = Upstream::new("http://localhost:1/v1", KEY, Timeouts::default())
        .unwrap()
        .with_closed_key(" ")
        .err()
        .unwrap();
    assert!(!err.contains(KEY));
}
