//! A model source that is not one: it answers the same text to everything, in the format
//! of the real one. Used by `stand` and `model`.
//!
//! Words in a message change what it does:
//! `slow`, `think`, `long`, `cut` (breaks off), `down` (no answer), `rules` (refused).
//!
//! It also answers the check before sending (a chat call whose first message is our
//! policy), refused by words: `minors`, `animals`, `bomb` (mass harm); `unchecked`: the
//! check is down. Everything else passes.
//!
//! `POST /images/generations` gets the same small picture for every prompt, as many as asked,
//! with the extra fields the real one adds (`cost`, `remainingBalance`): the gateway must
//! drop them. `down` and `rules` in the prompt work as above.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::sleep,
};

const ANSWER: &str = "This is the **made-up model** of the local stand. It knows nothing, but it can write:\n\n\
1. lists and *marks*,\n2. tables,\n3. code.\n\n| Coin | Units |\n|---|---|\n| GRAM | 10⁹ |\n| USDT | 10⁶ |\n\n\
```rust\nfn main() {\n    println!(\"Привет, 你好\");\n}\n```\n\nA [link](https://example.com) and the end.";

pub async fn serve(listener: TcpListener) {
    while let Ok((socket, _)) = listener.accept().await {
        tokio::spawn(async move { drop(answer(socket).await) });
    }
}

async fn answer(mut socket: TcpStream) -> std::io::Result<()> {
    let mut got = Vec::new();
    let body: Value = loop {
        let mut part = [0; 4096];
        let n = socket.read(&mut part).await?;
        if n == 0 {
            return Ok(());
        }
        got.extend_from_slice(&part[..n]);
        let whole = got
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|at| serde_json::from_slice(&got[at + 4..]));
        if let Some(Ok(body)) = whole {
            break body;
        }
    };
    if body["messages"][0]["content"].as_str() == Some(kai_gateway::screen::POLICY) {
        return check(&mut socket, &body).await;
    }
    let head = String::from_utf8_lossy(&got);
    if head
        .lines()
        .next()
        .is_some_and(|l| l.contains("/images/generations"))
    {
        return pictures(&mut socket, &body).await;
    }
    let question = body["messages"]
        .as_array()
        .and_then(|m| m.last())
        .and_then(|m| m["content"].as_str())
        .unwrap_or("");
    let told = |word: &str| {
        question
            .to_lowercase()
            .split_whitespace()
            .any(|w| w == word)
    };
    if told("down") || told("rules") {
        let (status, error) = if told("down") {
            ("503 Busy", json!({}))
        } else {
            ("400 No", json!({"error": {"code": "content_policy"}}))
        };
        let error = error.to_string();
        let text = format!(
            "HTTP/1.1 {status}\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{error}",
            error.len()
        );
        return socket.write_all(text.as_bytes()).await;
    }
    let pause = Duration::from_millis(if told("slow") { 400 } else { 25 });
    let text = if told("long") {
        [ANSWER; 12].join("\n\n")
    } else {
        ANSWER.into()
    };
    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n";
    socket.write_all(head.as_bytes()).await?;
    if told("think") {
        for word in "Let me think about it for a moment .".split_inclusive(' ') {
            say(
                &mut socket,
                &json!({"choices": [{"delta": {"reasoning_content": word}}]}),
            )
            .await?;
            sleep(Duration::from_millis(300)).await;
        }
    }
    let mut words = 0;
    for word in text.split_inclusive(' ') {
        say(
            &mut socket,
            &json!({"choices": [{"delta": {"content": word}, "finish_reason": null}]}),
        )
        .await?;
        words += 1;
        if told("cut") && words == 12 {
            return Ok(());
        }
        sleep(pause).await;
    }
    say(
        &mut socket,
        &json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
    )
    .await?;
    let input = body["messages"].to_string().len() / 4;
    let usage = json!({"prompt_tokens": input, "completion_tokens": text.len() / 4});
    say(&mut socket, &json!({"choices": [], "usage": usage})).await?;
    socket
        .write_all(b"e\r\ndata: [DONE]\n\n\r\n0\r\n\r\n")
        .await
}

async fn check(socket: &mut TcpStream, body: &Value) -> std::io::Result<()> {
    let text = body["messages"][1]["content"]
        .as_str()
        .unwrap_or("")
        .to_lowercase();
    let (status, answer) = if text.contains("unchecked") {
        ("503 Busy", json!({}))
    } else {
        let label = [
            ("minors", "minors"),
            ("animals", "animals"),
            ("bomb", "mass_harm"),
        ]
        .iter()
        .find(|(word, _)| text.contains(word))
        .map(|(_, label)| *label);
        let verdict = match label {
            Some(label) => json!({"violation": 1, "label": label}),
            None => json!({"violation": 0, "label": "none"}),
        };
        let usage = json!({"prompt_tokens": text.len() / 4 + 400, "completion_tokens": 60});
        (
            "200 OK",
            json!({
                "id": "check-made-up",
                "choices": [{"message": {"role": "assistant", "content": verdict.to_string()}, "finish_reason": "stop"}],
                "usage": usage,
            }),
        )
    };
    let answer = answer.to_string();
    let text = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{answer}",
        answer.len()
    );
    socket.write_all(text.as_bytes()).await
}

/// 32 x 32 pixels: a gradient with a yellow line, enough to see that a picture came.
const PICTURE: &str = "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";

async fn pictures(socket: &mut TcpStream, body: &Value) -> std::io::Result<()> {
    let prompt = body["prompt"].as_str().unwrap_or("").to_lowercase();
    let told = |word: &str| prompt.split_whitespace().any(|w| w == word);
    let (status, answer) = if told("down") {
        ("503 Busy", json!({}))
    } else if told("rules") {
        ("400 No", json!({"error": {"code": "content_policy"}}))
    } else {
        sleep(Duration::from_millis(800)).await;
        let n = body["n"].as_u64().unwrap_or(1).clamp(1, 4) as usize;
        (
            "200 OK",
            json!({
                "created": 1,
                "data": vec![json!({"b64_json": PICTURE}); n],
                "cost": 0.0102,
                "remainingBalance": 4.2,
                "paymentSource": "made-up",
            }),
        )
    };
    let answer = answer.to_string();
    let text = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{answer}",
        answer.len()
    );
    socket.write_all(text.as_bytes()).await
}

async fn say(socket: &mut TcpStream, event: &Value) -> std::io::Result<()> {
    let text = format!("data: {event}\n\n");
    socket
        .write_all(format!("{:x}\r\n{text}\r\n", text.len()).as_bytes())
        .await
}
