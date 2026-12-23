//! How many people the gateway holds, on this computer only: a made-up model source, a
//! database in a temporary file, made-up accounts with made-up money. Nothing goes to any network.
//!
//!     cargo run --release --example load -- 100 500 1000
//!
//! Each number is a run of its own: so many people ask at once and read an answer of about
//! 20 seconds. The gateway is a process of its own with two threads, like the server.
//!
//!     LOAD_HISTORY=400   every question comes with so many KB of earlier talk, through /v1
//!     LOAD_FILES=1024    open files and connections the gateway may have (a usual default of Linux)
//!     LOAD_RAMP=5        seconds in which the people arrive
//!     LOAD_MAX=500       answers at the same time, as KAI_MAX_ANSWERS

mod made_up;

use std::{
    collections::{BTreeMap, HashSet},
    env,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use ed25519_dalek::SigningKey;
use kai_gateway::{
    access::{Seats, Way},
    asset::Asset,
    balance::Money,
    channel::{CLOSE_TIMEOUT, Jetton, State},
    http::{self, App},
    ledger::Offer,
    models::Models,
    now,
    pricing::Fee,
    proof, random,
    screen::Screen,
    store::Store,
    ton::Address,
    upstream::{Source, Upstream},
    vault::Vault,
};
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{sleep, timeout},
};

const GATEWAY: &str = "127.0.0.1:8091";
const MODEL: &str = "127.0.0.1:8093";

fn number(name: &str, usual: usize) -> usize {
    env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(usual)
}

#[tokio::main]
async fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("model") => {
            made_up::serve(TcpListener::bind(MODEL).await.expect("port 8093 is busy")).await
        }
        Some("gateway") => gateway(Path::new(&args[1]), args[2].parse().expect("a number")).await,
        _ => {
            let mut runs: Vec<usize> = args
                .iter()
                .map(|a| a.parse().expect("how many people"))
                .collect();
            if runs.is_empty() {
                runs.push(100);
            }
            let _model = Running(start("exec \"$0\" model", &[], 8));
            println!(
                "people  whole  first word (mid, worst)  longest  other calls (mid, worst)  memory  CPU   not served"
            );
            for people in runs {
                run(people).await;
            }
        }
    }
}

// ---- processes

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(script: &str, args: &[&str], threads: usize) -> Child {
    let me = env::current_exe().expect("this program");
    Command::new("sh")
        .args(["-c", script])
        .arg(me)
        .args(args)
        .env("TOKIO_WORKER_THREADS", threads.to_string())
        .stderr(if env::var_os("LOAD_LOG").is_some() {
            Stdio::inherit()
        } else {
            Stdio::null()
        })
        .spawn()
        .expect("a process")
}

/// Memory in MB and the CPU seconds used so far.
fn weigh(pid: u32) -> (f64, f64) {
    let out = Command::new("ps")
        .args(["-o", "rss=,time=", "-p", &pid.to_string()])
        .output()
        .expect("ps");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut parts = text.split_whitespace();
    let memory = parts
        .next()
        .and_then(|m| m.parse::<f64>().ok())
        .unwrap_or(0.0)
        / 1024.0;
    let time = parts
        .next()
        .unwrap_or("0")
        .split(':')
        .fold(0.0, |sum, p| sum * 60.0 + p.parse::<f64>().unwrap_or(0.0));
    (memory, time)
}

// ---- the gateway

async fn gateway(dir: &Path, people: usize) {
    let store = Store::open(&dir.join("load.db"), Vault::new(&random())).expect("a database");
    let nobody = Address::parse(&format!("0:{}", "ab".repeat(32))).expect("an address");
    let mut tokens = String::new();
    for n in 0..people as u64 {
        let raw = |kind: u8| format!("0:{:02x}{:062x}", kind, n);
        let login = store.log_in(
            &raw(1),
            (&hex::encode(random::<8>()), now() + 600),
            None,
            "load",
            false,
            now(),
        );
        let login = login.expect("an account");
        let (_, key) = store
            .create_key(&login.account, "load", now())
            .expect("a key");
        let offer = Offer {
            address: &raw(2),
            asset: Asset::Usdt,
            fee: Fee::Standard,
            max_deposit: 100_000_000,
            params: [7; 32],
            session: &SigningKey::from_bytes(&random()),
            referrer: None,
            valid_until: now() + 600,
        };
        store
            .offer(&login.account, &offer, now())
            .expect("a channel");
        let state = State {
            params: [7; 32],
            deposited: 50_000_000,
            settled: 0,
            owed: 0,
            close_requested_at: 0,
            active: true,
        };
        store
            .observe(&raw(2), Some(&state), now())
            .expect("a deposit");
        tokens += &format!("{} {key}\n", login.token);
    }
    let key = SigningKey::from_bytes(&random());
    let app = App {
        store,
        domains: vec![],
        network: proof::MAINNET,
        terms: "load".into(),
        listed: HashSet::new(),
        regions: None,
        countries: None,
        limits: Default::default(),
        source: Some(Source {
            // It must read the long talks of LOAD_HISTORY.
            models: Models::parse(
                &include_str!("../models.example.json").replace("32000", "4000000"),
            )
            .expect("the example models"),
            upstream: Upstream::new(&format!("http://{MODEL}/v1"), "key", Default::default())
                .expect("a source"),
            overhead: 200,
            state: None,
            screen: Some(
                Screen::new(
                    &format!("http://{MODEL}/v1"),
                    "key",
                    "made-up",
                    Duration::from_secs(5),
                )
                .expect("a check"),
            ),
        }),
        money: Some(Money {
            key,
            operator: nobody,
            ops_wallet: nobody,
            treasury: nobody,
            usdt: Jetton::usdt(),
            exempt: HashSet::new(),
            rates: Default::default(),
            testnet: false,
            close_timeout: CLOSE_TIMEOUT,
            lookup: None,
        }),
        origins: HashSet::new(),
        site: vec![],
        busy: Default::default(),
        seats: Seats::new(number("LOAD_MAX", Seats::USUAL), Seats::EACH),
    };
    let listener = TcpListener::bind(GATEWAY).await.expect("port 8091 is busy");
    std::fs::write(dir.join("tokens"), tokens).expect("a file");
    axum::serve(listener, http::router(Arc::new(app), Way::Https))
        .await
        .expect("a server");
}

// ---- the people

struct Seen {
    /// Until the first word, and until the end.
    first: Duration,
    whole: Duration,
    /// None: a whole answer.
    trouble: Option<String>,
}

/// One HTTP call; every person has an address of their own.
async fn call(who: usize, token: &str, path: &str, body: Option<String>) -> Seen {
    let (begin, mut first) = (Instant::now(), None);
    let work = async {
        let mut socket = TcpStream::connect(GATEWAY)
            .await
            .map_err(|_| "no connection".to_string())?;
        let body = body.unwrap_or_default();
        let head = format!(
            "{} {path} HTTP/1.1\r\nhost: load\r\nx-real-ip: 10.{}.{}.{}\r\nauthorization: Bearer {token}\r\n\
             content-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            if body.is_empty() { "GET" } else { "POST" },
            who >> 16 & 255,
            who >> 8 & 255,
            who & 255,
            body.len()
        );
        // A refusal may come before the whole question is sent.
        let _ = socket.write_all(format!("{head}{body}").as_bytes()).await;
        let (mut got, mut part) = (vec![], vec![0; 16 << 10]);
        loop {
            match socket.read(&mut part).await {
                Err(_) => return Err("the connection broke".to_string()),
                Ok(0) => break,
                Ok(n) => {
                    first.get_or_insert(begin.elapsed());
                    got.extend_from_slice(&part[..n]);
                }
            }
        }
        let text = String::from_utf8_lossy(&got);
        let code = text
            .split("\"code\":\"")
            .nth(1)
            .and_then(|t| t.split('"').next());
        match (text.split(' ').nth(1), code) {
            (_, Some(code)) => Err(code.to_string()),
            (Some("200"), _)
                if !path.contains("chat") || path == "/api/chats" || text.contains("[DONE]") =>
            {
                Ok(())
            }
            (status, _) => Err(format!("broken off ({})", status.unwrap_or("no answer"))),
        }
    };
    let done = timeout(Duration::from_secs(180), work)
        .await
        .unwrap_or_else(|_| Err("no end in 3 minutes".into()));
    let whole = begin.elapsed();
    Seen {
        first: first.unwrap_or(whole),
        whole,
        trouble: done.err(),
    }
}

fn middle_and_worst(mut times: Vec<Duration>) -> String {
    times.sort();
    let show = |d: Option<&Duration>| d.map_or("-".into(), |d| format!("{:.2} s", d.as_secs_f64()));
    format!(
        "{}, {}",
        show(times.get(times.len() / 2)),
        show(times.last())
    )
}

async fn run(people: usize) {
    let dir: PathBuf = env::temp_dir().join(format!("kai-load-{}", hex::encode(random::<4>())));
    std::fs::create_dir(&dir).expect("a folder");
    let script = match env::var("LOAD_FILES") {
        Ok(n) => format!(
            "ulimit -n {}; exec \"$0\" gateway \"$1\" \"$2\"",
            n.parse::<u32>().expect("LOAD_FILES")
        ),
        Err(_) => "exec \"$0\" gateway \"$1\" \"$2\"".into(),
    };
    let gateway = Running(start(
        &script,
        &[dir.to_str().expect("a path"), &people.to_string()],
        2,
    ));
    let pid = gateway.0.id();
    let tokens = loop {
        match std::fs::read_to_string(dir.join("tokens")) {
            Ok(t) if t.lines().count() == people => break t,
            _ => sleep(Duration::from_millis(50)).await,
        }
    };
    let tokens: Vec<(String, String)> = tokens
        .lines()
        .filter_map(|l| l.split_once(' '))
        .map(|(a, b)| (a.into(), b.into()))
        .collect();

    let (history, ramp) = (
        number("LOAD_HISTORY", 0),
        Duration::from_secs(number("LOAD_RAMP", 5) as u64),
    );
    let talk = Arc::new("word ".repeat(history * 1024 / 5));
    let before = weigh(pid).1;
    let begin = Instant::now();
    let mut asked = vec![];
    for (n, (session, key)) in tokens.iter().cloned().enumerate() {
        let talk = talk.clone();
        asked.push(tokio::spawn(async move {
            sleep(ramp.mul_f64(n as f64 / people as f64)).await;
            let question = "please write a long answer";
            if talk.is_empty() {
                let body = json!({"model": "kai-example", "content": question});
                call(n, &session, "/api/chat", Some(body.to_string())).await
            } else {
                let body = json!({"model": "kai-example", "stream": true, "messages": [
                    {"role": "user", "content": *talk}, {"role": "assistant", "content": "ok"},
                    {"role": "user", "content": question}]});
                drop(talk);
                call(n, &key, "/v1/chat/completions", Some(body.to_string())).await
            }
        }));
    }
    // Somebody else opens the list of chats all the time.
    let (other, mut peak) = (tokens[0].0.clone(), 0f64);
    let calls = tokio::spawn(async move {
        let mut times = vec![];
        loop {
            let seen = call(1 << 20 | times.len() % 4096, &other, "/api/chats", None).await;
            times.push(seen.whole);
            if begin.elapsed() > ramp + Duration::from_secs(8) {
                return times;
            }
            sleep(Duration::from_millis(20)).await;
        }
    });
    while asked.iter().any(|a| !a.is_finished()) {
        peak = peak.max(weigh(pid).0);
        sleep(Duration::from_millis(500)).await;
    }
    let took = begin.elapsed().as_secs_f64();
    let cpu = (weigh(pid).1 - before) / took * 100.0;
    let (mut first, mut longest, mut whole, mut trouble) =
        (vec![], Duration::ZERO, 0, BTreeMap::<String, usize>::new());
    for a in asked {
        let seen = a.await.expect("a person");
        match seen.trouble {
            None => {
                whole += 1;
                first.push(seen.first);
                longest = longest.max(seen.whole);
            }
            Some(t) => *trouble.entry(t).or_default() += 1,
        }
    }
    let other = calls.await.expect("calls");
    println!(
        "{people:6}  {whole:5}  {:23}  {:5.1} s  {:24}  {peak:3.0} MB  {cpu:3.0}%  {trouble:?}",
        middle_and_worst(first),
        longest.as_secs_f64(),
        middle_and_worst(other),
    );
    drop(gateway);
    let _ = std::fs::remove_dir_all(dir);
}
