//! Real requests to the model source, by hand: they cost money.
//!
//! Needs the same KAI_UPSTREAM_URL, KAI_UPSTREAM_KEY_FILE, KAI_MODELS and
//! KAI_OVERHEAD_BPS as the gateway. `cargo run --example live [our model id]...`
//! Prints one JSON line per request: counts and prices, never the key or the source.
//! Only invented texts belong here.

use std::{env, path::Path, time::Instant};

use kai_gateway::{
    models::{Model, Models},
    pricing::{Fee, Rates, USD, Usage},
    upstream::{Request, Upstream},
    vault::read_secret,
};
use serde_json::{Value, json};

/// Stop when the requests so far cost this much (at our prices).
const LIMIT: u64 = USD / 4;

const ENGLISH: &str = "The old lighthouse stood on a narrow rock far from the village. Every evening the keeper climbed the stairs, cleaned the lamp and wrote down the weather. In winter the waves were so loud that he could not hear his own steps, and in summer the gulls slept on the warm roof.";
const RUSSIAN: &str = "Старый маяк стоял на узкой скале далеко от деревни. Каждый вечер смотритель поднимался по лестнице, протирал лампу и записывал погоду. Зимой волны шумели так громко, что он не слышал своих шагов, а летом чайки спали на тёплой крыше.";
const CHINESE: &str = "古老的灯塔矗立在离村庄很远的狭窄岩石上。每天晚上，守塔人都会爬上楼梯，擦拭灯具，并记录天气。冬天的海浪声很大，他连自己的脚步声都听不见；夏天，海鸥睡在温暖的屋顶上。";
const CODE: &str = "fn median(list: &mut Vec<i64>) -> Option<f64> {\n    list.sort_unstable();\n    let n = list.len();\n    match (n, n % 2) {\n        (0, _) => None,\n        (_, 1) => Some(list[n / 2] as f64),\n        _ => Some((list[n / 2 - 1] + list[n / 2]) as f64 / 2.0),\n    }\n}\n";

fn say(text: &str, max: u64) -> Value {
    json!({"messages": [{"role": "user", "content": text}], "max_tokens": max})
}

fn cases() -> Vec<(&'static str, bool, Value)> {
    let long = |text: &str| {
        say(
            &format!("Reply with the single word OK. Text:\n{}", text.repeat(8)),
            60,
        )
    };
    let tool = json!({
        "messages": [{"role": "user", "content": "What is the weather in Paris? Use the tool."}],
        "max_tokens": 600,
        "tools": [{"type": "function", "function": {
            "name": "get_weather", "description": "Current weather in a city",
            "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]},
        }}],
    });
    vec![
        (
            "whole",
            false,
            say("Name three colours of the rainbow. One line.", 600),
        ),
        (
            "stream",
            true,
            say("Почему небо голубое? Ответь двумя предложениями.", 800),
        ),
        (
            "long",
            true,
            say(
                "Write a story of about 700 words about a lighthouse keeper and a whale.",
                2500,
            ),
        ),
        ("tool", false, tool.clone()),
        ("tool-stream", true, tool),
        ("count-english", false, long(ENGLISH)),
        ("count-russian", false, long(RUSSIAN)),
        ("count-chinese", false, long(CHINESE)),
        ("count-code", false, long(CODE)),
    ]
}

#[derive(Default)]
struct Seen {
    text: String,
    reasoning: usize,
    tools: String,
    finish: Value,
    chunks: u64,
    first_ms: u128,
}

impl Seen {
    fn add(&mut self, choice: &Value, part: &Value) {
        self.text += part["content"].as_str().unwrap_or("");
        self.reasoning += part["reasoning_content"]
            .as_str()
            .map_or(0, |s| s.chars().count());
        for call in part["tool_calls"].as_array().into_iter().flatten() {
            self.tools += call["function"]["name"].as_str().unwrap_or("");
            self.tools += call["function"]["arguments"].as_str().unwrap_or("");
        }
        if !choice["finish_reason"].is_null() {
            self.finish = choice["finish_reason"].clone();
        }
    }
}

async fn ask(
    up: &Upstream,
    m: &Model,
    r: &Request,
    max: u64,
    stream: bool,
) -> Result<(Seen, Usage), String> {
    let (start, mut seen) = (Instant::now(), Seen::default());
    if !stream {
        let (answer, used) = up.complete(m, r, max).await.map_err(|e| format!("{e:?}"))?;
        seen.add(&answer["choices"][0], &answer["choices"][0]["message"]);
        return Ok((seen, used));
    }
    let mut s = up.stream(m, r, max).await.map_err(|e| format!("{e:?}"))?;
    while let Some(chunk) = s.next().await.map_err(|e| format!("{e:?}"))? {
        if seen.chunks == 0 {
            seen.first_ms = start.elapsed().as_millis();
        }
        seen.chunks += 1;
        seen.add(&chunk["choices"][0], &chunk["choices"][0]["delta"]);
    }
    Ok((seen, s.used().ok_or("nothing was received")?))
}

#[tokio::main]
async fn main() {
    let need = |n: &str| env::var(n).unwrap_or_else(|_| panic!("{n} is not set"));
    let key =
        read_secret(Path::new(&need("KAI_UPSTREAM_KEY_FILE"))).expect("the key file is readable");
    let up = Upstream::new(&need("KAI_UPSTREAM_URL"), &key, Default::default())
        .expect("the address is valid");
    let models = Models::parse(
        &std::fs::read_to_string(need("KAI_MODELS")).expect("the model list is readable"),
    )
    .expect("the model list is valid");
    let overhead = need("KAI_OVERHEAD_BPS")
        .parse()
        .expect("the overhead is a number");
    let (rates, bare) = (
        Rates::new(overhead, Fee::Standard),
        Rates::new(0, Fee::Exempt),
    );
    let chosen: Vec<String> = env::args().skip(1).collect();

    let mut spent = 0;
    for m in models
        .all()
        .iter()
        .filter(|m| chosen.is_empty() || chosen.contains(&m.id))
    {
        for (name, stream, body) in cases() {
            if spent >= LIMIT {
                println!("{}", json!({"stopped": "the limit is reached"}));
                return;
            }
            let r = Request::parse(m, &body).expect("our own request is valid");
            let quote = rates
                .quote(m, r.input, r.asked, USD)
                .expect("a dollar is enough");
            let start = Instant::now();
            let result = ask(&up, m, &r, quote.max_tokens, stream).await;
            let ms = start.elapsed().as_millis();
            let line = match result {
                Err(e) => json!({"model": m.id, "case": name, "ms": ms, "error": e}),
                Ok((seen, used)) => {
                    let cost = bare.charge(m, &used, u64::MAX);
                    spent += cost;
                    json!({
                        "model": m.id, "case": name, "ms": ms, "first_ms": seen.first_ms, "chunks": seen.chunks,
                        "finish": seen.finish, "input_guess": r.input, "input": used.input, "cached": used.cached,
                        "output": used.output, "counted_here": used.counted_here, "text_chars": seen.text.chars().count(),
                        "reasoning_chars": seen.reasoning, "tools": seen.tools, "cost_pusd": cost,
                        "charge_pusd": rates.charge(m, &used, quote.hold), "hold_pusd": quote.hold,
                        "text": seen.text.chars().take(90).collect::<String>(),
                    })
                }
            };
            println!("{line}");
        }
    }
}
