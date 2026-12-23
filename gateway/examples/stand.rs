//! A whole gateway for work on the site, on this computer only: a made-up model source,
//! a made-up chain, test wallets, a database in memory. Nothing goes to any network.
//!
//!     cargo run --example stand
//!
//! Wallet 1 has money here in both coins, 2 has none, 3 has too little for most requests and
//! no GRAM in the wallet itself. 4 to 9 are like 2. Their keys are public by design.
//! What a wallet sends arrives after 4 seconds.
//!
//!     curl -X POST 127.0.0.1:8082/stand/day     the 24 hours of every started withdrawal pass
//!     curl -X POST 127.0.0.1:8082/stand/down    the gateway is gone; again: it is back
//!
//! Words in a message change what the model does: see `made_up/mod.rs`.

mod made_up;
#[path = "../tests/world/mod.rs"]
mod world;

use std::{
    collections::HashSet,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};

use axum::{
    Json, Router, extract::State as Shared, http::StatusCode, middleware, response::IntoResponse,
    routing::post,
};
use base64::{Engine, prelude::BASE64_STANDARD};
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use kai_gateway::{
    access::Way,
    asset::{Asset, ONE_USD},
    balance::Money,
    cell::{Builder, Cell},
    chain::Chain,
    channel::{self, CLOSE_TIMEOUT, Jetton, Params, State, address_of, params_hash, state_init},
    http::{self, App},
    ledger::Offer,
    models::Models,
    now,
    pricing::Fee,
    proof, random,
    screen::Screen,
    store::{Account, Store},
    ton::Address,
    upstream::{Source, Upstream},
    vault::Vault,
    wallet::Wallet,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    time::{interval, sleep},
};
use world::{Contract, Net, World, lock};

const CODES: &str = include_str!("../tests/wallet-codes.txt");
const GATEWAY: &str = "127.0.0.1:8081";
const WALLETS: &str = "127.0.0.1:8082";

// ---- test wallets

/// A v5r1 wallet, as in `wallet.rs`.
fn wallet(number: u8) -> (SigningKey, Cell) {
    let key = SigningKey::from_bytes(&[number; 32]);
    let data = Builder::new()
        .bit(true)
        .uint(0, 32)
        .uint((0x8000_0000 ^ -239i32 as u32) as u128, 32)
        .bytes(&key.verifying_key().to_bytes())
        .bit(false)
        .end();
    let code = Cell::from_boc(CODES.lines().nth(3).expect("v5r1 is the fourth")).expect("a cell");
    (key, state_init(code, data))
}

#[derive(Deserialize)]
struct Wish {
    wallet: u8,
    domain: String,
    payload: String,
}

/// What a wallet answers to TON Connect: its address and the login signature.
async fn connect(Json(wish): Json<Wish>) -> Json<Value> {
    let (key, init) = wallet(wish.wallet);
    let (address, at) = (address_of(&init), now());
    let signature = key.sign(&proof::digest(&address, &wish.domain, at, &wish.payload));
    Json(json!([
        {
            "name": "ton_addr", "address": address.to_string(), "network": proof::MAINNET,
            "publicKey": hex::encode(key.verifying_key().to_bytes()), "walletStateInit": init.to_boc(),
        },
        {
            "name": "ton_proof",
            "proof": {
                "timestamp": at, "payload": wish.payload,
                "domain": {"lengthBytes": wish.domain.len(), "value": wish.domain},
                "signature": BASE64_STANDARD.encode(signature.to_bytes()),
            }
        }
    ]))
}

// ---- the made-up chain: what the owners send

#[derive(Deserialize)]
struct Sent {
    wallet: u8,
    messages: Vec<Paper>,
}

/// A message as TON Connect gives it to a wallet.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Paper {
    address: String,
    amount: String,
    payload: Option<String>,
    state_init: Option<String>,
}

async fn send(Shared(net): Shared<Net>, Json(sent): Json<Sent>) -> Result<Json<Value>, StatusCode> {
    let owner = address_of(&wallet(sent.wallet).1);
    let known = sent.messages.iter().all(|m| {
        m.payload.as_deref().and_then(Cell::from_boc).is_some() && parse(&m.address).is_some()
    });
    if !known {
        return Err(StatusCode::BAD_REQUEST);
    }
    tokio::spawn(async move {
        sleep(Duration::from_secs(4)).await;
        for m in &sent.messages {
            let done = arrive(&mut lock(&net), &owner, m);
            println!(
                "stand: a message of wallet {} {}",
                sent.wallet,
                if done.is_some() {
                    "arrived"
                } else {
                    "was refused"
                }
            );
        }
    });
    Ok(Json(json!({"boc": Builder::new().end().to_boc()})))
}

/// Both spellings of an address.
fn parse(address: &str) -> Option<Address> {
    use base64::prelude::BASE64_URL_SAFE;
    Address::parse(address).or_else(|| {
        let b = BASE64_URL_SAFE
            .decode(address)
            .ok()
            .filter(|b| b.len() == 36)?;
        Some(Address {
            workchain: b[1] as i8 as i32,
            hash: b[2..34].try_into().ok()?,
        })
    })
}

/// The contract's rules for its owner: contracts/contracts/PaymentChannel.tolk.
fn arrive(w: &mut World, owner: &Address, m: &Paper) -> Option<()> {
    let (to, value) = (parse(&m.address)?, m.amount.parse::<u64>().ok()?);
    let body = Cell::from_boc(m.payload.as_deref()?)?;
    let mut b = body.read();
    let op = b.uint(32)?;
    let money = w.others.get(owner)?.0;
    w.others.get_mut(owner)?.0 = money.checked_sub(value)?;
    let mut back = 0;
    match op {
        0x0f8a_7ea5 => {
            let (_, amount, channel) = (b.uint(64)?, b.coins()?, b.address()?);
            let left = coins_of(&w.others.get(&to)?.1)?.checked_sub(amount)?;
            let c = w
                .channels
                .get_mut(&channel)
                .filter(|c| c.usdt && c.state.active && c.state.close_requested_at == 0)?;
            c.state.deposited += amount;
            w.others.insert(to, (0, jetton_data(left)));
            back = value - 5_000_000;
        }
        0x4b43_0001 => {
            let init = Cell::from_boc(m.state_init.as_deref()?)?;
            let (contract, address) = (contract(&init)?, address_of(&init));
            (address == to && !w.channels.contains_key(&to)).then_some(())?;
            let deposited = if contract.usdt {
                0
            } else {
                value.checked_sub(channel::RESERVE)?
            };
            w.channels.insert(
                to,
                Contract {
                    state: State {
                        deposited,
                        active: true,
                        ..contract.state
                    },
                    ..contract
                },
            );
        }
        _ => {
            let time = w.time;
            let c = w.channels.get_mut(&to)?;
            (c.params.read().address()? == *owner).then_some(())?;
            let s = &mut c.state;
            let late = time >= s.close_requested_at as u64 + CLOSE_TIMEOUT as u64;
            let (usdt, rest) = (c.usdt, s.deposited - s.settled);
            match op {
                0x4b43_0002 if s.active && !s.closing() && !usdt => s.deposited += value,
                0x4b43_0006 if s.active && !s.closing() => s.close_requested_at = time as u32,
                0x4b43_0007 if s.closing() && late && (!usdt || value >= 170_000_000) => {
                    (s.active, s.close_requested_at, s.deposited) = (false, time as u32, s.settled);
                    back = value - 5_000_000;
                    if usdt {
                        let purse = Jetton::usdt().wallet_of(owner);
                        let had = coins_of(&w.others.get(&purse)?.1)?;
                        w.others.insert(purse, (0, jetton_data(had + rest)));
                    } else {
                        back += rest + channel::RESERVE;
                        w.channels.remove(&to);
                    }
                }
                0x4b43_0009 if s.closed() && !s.unpaid() && late => {
                    back = value + channel::RESERVE - 5_000_000;
                    w.channels.remove(&to);
                }
                _ => return None,
            }
        }
    }
    w.others.get_mut(owner)?.0 += back;
    Some(())
}

fn jetton_data(coins: u64) -> Cell {
    Builder::new().uint(0, 4).coins(coins).end()
}

fn coins_of(data: &Cell) -> Option<u64> {
    let mut d = data.read();
    d.uint(4)?;
    d.coins()
}

/// What a StateInit makes, before its first message.
fn contract(init: &Cell) -> Option<Contract> {
    let mut s = init.read();
    s.reference()?;
    let params = s.reference()?.read().reference()?.clone();
    let mut p = params.read();
    p.address()?;
    let usdt = p.maybe_address()?.is_some();
    let mut limits = p.reference()?.read();
    limits.bytes::<32>()?;
    let session = VerifyingKey::from_bytes(&limits.bytes()?).ok()?;
    let state = State {
        params: params.hash(),
        deposited: 0,
        settled: 0,
        owed: 0,
        close_requested_at: 0,
        active: false,
    };
    Some(Contract {
        session,
        state,
        params,
        usdt,
        // The stand does not count the GRAM of its channels: enough for every settlement.
        balance: u64::MAX / 2,
        stuck: false,
    })
}

#[derive(Deserialize)]
struct Question {
    address: String,
}

/// `get_channel` as the public API answers it. No such account: exit code -13.
async fn get_method(Shared(net): Shared<Net>, Json(q): Json<Question>) -> Json<Value> {
    let w = lock(&net);
    let Some(c) = parse(&q.address).and_then(|a| w.channels.get(&a)) else {
        return Json(
            json!({"gas_used": 0, "exit_code": -13, "stack": [{"type": "num", "value": "0x1c3bf"}]}),
        );
    };
    let num = |n: u64| json!({"type": "num", "value": format!("{n:#x}")});
    let yes = |b: bool| json!({"type": "num", "value": if b { "-0x1" } else { "0x0" }});
    let s = &c.state;
    let mut params = c.params.read();
    let (owner, master) = (params.address(), params.maybe_address().flatten());
    let place = |a: Option<Address>| match a {
        Some(a) => json!({"type": "cell", "value": Builder::new().address(&a).end().to_boc()}),
        None => json!({"type": "null"}),
    };
    Json(json!({"gas_used": 4000, "exit_code": 0, "stack": [
        place(owner), place(master), place(None), num(s.deposited), num(s.settled), num(s.deposited - s.settled), num(0), num(s.owed),
        num(s.close_requested_at as u64), num(CLOSE_TIMEOUT as u64), yes(s.active), yes(s.closed()), num(0), num(1200), num(0)
    ]}))
}

async fn day(Shared(net): Shared<Net>) -> &'static str {
    for c in lock(&net)
        .channels
        .values_mut()
        .filter(|c| c.state.close_requested_at != 0)
    {
        c.state.close_requested_at -= CLOSE_TIMEOUT;
    }
    "a day has passed\n"
}

// ---- the gateway

/// A person with money here. `partner`: who invited them.
fn fund(
    app: &App,
    net: &Net,
    number: u8,
    money: &[(Asset, u64)],
    partner: Option<&Account>,
) -> Account {
    let owner = address_of(&wallet(number).1);
    let challenge = hex::encode(random::<8>());
    let login = app.store.log_in(
        &owner.to_string(),
        (&challenge, now() + 600),
        None,
        &app.terms,
        false,
        now(),
    );
    let account = login.expect("an account").account;
    let ours = app.money.as_ref().expect("money");
    if let Some(p) = partner {
        let code = app.store.referral_code(p).expect("a code");
        app.store
            .invited_by(&account, &code)
            .expect("an invitation");
    }
    for &(asset, units) in money {
        let session = SigningKey::from_bytes(&random());
        let max_deposit = if asset == Asset::Usdt {
            100_000_000
        } else {
            200_000_000_000
        };
        let init = Params {
            owner,
            jetton_master: (asset == Asset::Usdt).then_some(ours.usdt.master),
            operator: ours.operator,
            operator_key: ours.key.verifying_key().to_bytes(),
            session_key: session.verifying_key().to_bytes(),
            fee_bps: Fee::Standard.bps(),
            nonce: u64::from_be_bytes(random()),
            max_deposit,
            ops_wallet: ours.ops_wallet,
            fee_wallet: ours.treasury,
            referrer: None,
            close_timeout: CLOSE_TIMEOUT,
        }
        .state_init();
        let address = address_of(&init);
        let offer = Offer {
            address: &address.to_string(),
            asset,
            fee: Fee::Standard,
            max_deposit,
            params: params_hash(&init).expect("we made it"),
            session: &session,
            referrer: partner.map(|p| (p.id.as_str(), 200)),
            valid_until: now() + 600,
        };
        app.store.offer(&account, &offer, now()).expect("a channel");
        let c = contract(&init).expect("a channel");
        let state = State {
            deposited: units,
            active: true,
            ..c.state
        };
        app.store
            .observe(&address.to_string(), Some(&state), now())
            .expect("a deposit");
        lock(net).channels.insert(address, Contract { state, ..c });
    }
    account
}

/// A file as the private duty process would leave it.
fn worker_word() -> std::path::PathBuf {
    let path = std::env::temp_dir().join("kai-stand-worker.json");
    let pay = |days: u64, asset: &str, state: &str| json!({"at": now() - days * 86_400 - 600, "asset": asset, "cents": 2500, "state": state});
    let word = json!({
        "at": now(),
        "source": {"at": now(), "cents": 3140},
        "wallet": {"at": now(), "gram": 84_200_000_000u64, "usdt": 46_500_000},
        "payments": [pay(0, "usdt", "sent"), pay(2, "gram", "credited"), pay(3, "gram", "failed")],
    });
    std::fs::write(&path, word.to_string()).expect("a file");
    path
}

#[tokio::main]
async fn main() {
    let source = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let base = format!("http://{}/v1", source.local_addr().expect("an address"));
    tokio::spawn(made_up::serve(source));

    let operator = Wallet::new(SigningKey::from_bytes(&random()), false);
    let mut world = World {
        time: now(),
        balance: 100_000_000_000,
        wallet: Some((operator.address, operator.key().verifying_key())),
        ..Default::default()
    };
    for number in 1..=9 {
        let owner = address_of(&wallet(number).1);
        world.others.insert(
            owner,
            (
                if number == 3 { 0 } else { 60_000_000_000 },
                Builder::new().end(),
            ),
        );
        world.others.insert(
            Jetton::usdt().wallet_of(&owner),
            (0, jetton_data(50_000_000)),
        );
    }
    let net: Net = Arc::new(Mutex::new(world));
    let door = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let url = format!("http://{}", door.local_addr().expect("an address"));
    let router = world::router(net.clone());
    tokio::spawn(async { axum::serve(door, router).await });

    let nobody = Address::parse(&format!("0:{}", "ab".repeat(32))).expect("an address");
    let key = operator.key().clone();
    let (operator, chain) = (
        operator.address,
        Chain::new(&url, None, Duration::ZERO, operator),
    );
    let mut chain = chain.expect("a chain");
    let money = Money {
        key,
        operator,
        ops_wallet: nobody,
        treasury: nobody,
        usdt: Jetton::usdt(),
        exempt: HashSet::new(),
        rates: Default::default(),
        testnet: false,
        close_timeout: kai_gateway::channel::CLOSE_TIMEOUT,
        lookup: Some(chain.lookup()),
    };
    let rates = money.rates.clone();
    tokio::spawn(async move {
        let mut tick = interval(Duration::from_secs(60));
        loop {
            tick.tick().await;
            (0..2).for_each(|source| rates.set(source, ONE_USD / 2, now()));
        }
    });
    let app = Arc::new(App {
        store: Store::open(Path::new(":memory:"), Vault::new(&random())).expect("a database"),
        domains: vec!["127.0.0.1".into(), "localhost".into()],
        network: proof::MAINNET,
        terms: "draft-0.1".into(),
        listed: HashSet::new(),
        regions: None,
        countries: None,
        limits: Default::default(),
        source: Some(Source {
            models: Models::parse(include_str!("../models.example.json"))
                .expect("the example models"),
            upstream: Upstream::new(&base, "key", Default::default()).expect("a source"),
            overhead: 200,
            state: Some(worker_word()),
            screen: Some(
                Screen::new(&base, "key", "made-up", Duration::from_secs(5)).expect("a check"),
            ),
        }),
        money: Some(money),
        origins: HashSet::new(),
        site: vec![],
        busy: Default::default(),
        seats: Default::default(),
    });
    fund(
        &app,
        &net,
        1,
        &[(Asset::Usdt, 4_200_000), (Asset::Gram, 3_280_000_000)],
        None,
    );
    // Little in each: a usual answer needs both channels together.
    fund(
        &app,
        &net,
        3,
        &[(Asset::Gram, 1_000_000), (Asset::Usdt, 500)],
        None,
    );

    let down = Arc::new(AtomicBool::new(false));
    tokio::spawn({
        let (app, net, down) = (app.clone(), net.clone(), down.clone());
        async move {
            loop {
                sleep(Duration::from_secs(2)).await;
                lock(&net).time = now();
                let gram = app.money.as_ref().and_then(|m| m.rates.gram(now()));
                if !down.load(Relaxed)
                    && let Err(e) = chain.round(&app.store, gram, now()).await
                {
                    eprintln!("stand: {e}");
                }
            }
        }
    });

    let gateway = TcpListener::bind(GATEWAY).await.expect("port 8081 is busy");
    let wallets = TcpListener::bind(WALLETS).await.expect("port 8082 is busy");
    println!("stand: gateway on {GATEWAY}, test wallets and the chain on {WALLETS}");
    let door = {
        let down = down.clone();
        middleware::from_fn(move |request, next: middleware::Next| {
            let down = down.load(Relaxed);
            async move {
                if down {
                    StatusCode::BAD_GATEWAY.into_response()
                } else {
                    next.run(request).await
                }
            }
        })
    };
    let switch = move || async move {
        if down.fetch_xor(true, Relaxed) {
            "the gateway is back\n"
        } else {
            "the gateway is gone\n"
        }
    };
    let stand = Router::new()
        .route("/stand/connect", post(connect))
        .route("/stand/send", post(send))
        .route("/stand/chain/runGetMethod", post(get_method))
        .route("/stand/day", post(day))
        .route("/stand/down", post(switch))
        .with_state(net);
    let (a, b) = tokio::join!(
        axum::serve(gateway, http::router(app, Way::Https).layer(door)),
        axum::serve(wallets, stand)
    );
    a.and(b).expect("a server");
}
