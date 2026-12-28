//! The first slice through its HTTP door, with a wallet made in the test.

use std::{collections::HashSet, path::PathBuf, sync::Arc};

use axum::{Router, body::Body, http::Request};
use base64::{Engine, prelude::BASE64_STANDARD};
use ed25519_dalek::{Signer, SigningKey};
use http_body_util::BodyExt;
use kai_gateway::regions::Regions;
use kai_gateway::{
    access::{self, Way},
    asset::{Asset, ONE_USD},
    balance::Money,
    cell::Cell,
    channel::{self, Jetton, State},
    http::{self, App},
    now,
    proof, random,
    store::{Account, Role, SESSION_TTL, Store, StoreError},
    ton,
    vault::Vault,
};
use serde_json::{Value, json};
use tower::ServiceExt;

#[path = "world/mod.rs"]
mod world;
use world::{Net, Person, World, lock};

const DOMAIN: &str = "site.example";
const TERMS: &str = "2";
const CODES: &str = include_str!("wallet-codes.txt");

/// Telegram's built-in wallet: line of wallet-codes.txt.
const TELEGRAM: usize = 4;

// ---- a wallet

struct Wallet {
    key: SigningKey,
    version: usize, // line of wallet-codes.txt
}

/// Cells of `code` plus a data cell and a StateInit above them, as a wallet sends it.
fn state_init(code_b64: &str, data: &[u8], data_bits: usize) -> Vec<u8> {
    // The published BoCs have one-byte indexes; the cells are copied with shifted references.
    let b = BASE64_STANDARD.decode(code_b64).unwrap();
    let (count, offset_size) = (b[6] as usize, b[5] as usize);
    let index = if b[4] & 0x80 != 0 {
        count * offset_size
    } else {
        0
    };
    let mut at = 9 + offset_size + 1 + index;
    let mut cells = vec![2, 1, 0b0011_0100, 2, 1]; // root: bits 00110 and the end mark; refs: code, data
    cells.extend([0, (data_bits / 8 + data_bits.div_ceil(8)) as u8]);
    cells.extend(data);
    for _ in 0..count {
        let (refs, len) = (b[at] as usize, (b[at + 1] as usize).div_ceil(2));
        cells.extend(&b[at..at + 2 + len]);
        cells.extend(b[at + 2 + len..at + 2 + len + refs].iter().map(|r| r + 2));
        at += 2 + len + refs;
    }
    let mut out = vec![0xb5, 0xee, 0x9c, 0x72, 1, 2, count as u8 + 2, 1, 0];
    out.extend((cells.len() as u16).to_be_bytes());
    out.push(0);
    out.extend(cells);
    out
}

impl Wallet {
    fn new(version: usize) -> Self {
        Self {
            key: SigningKey::from_bytes(&random()),
            version,
        }
    }

    fn init(&self) -> String {
        let mut bits = String::new();
        let mut push = |v: u64, n: usize| bits.push_str(&format!("{v:0n$b}"));
        if self.version == 3 {
            push(1, 1);
        }
        if self.version == TELEGRAM {
            push(0, 8); // the revision of the data
        }
        push(0, 32);
        push(
            if self.version == TELEGRAM {
                0x7fff_7f11
            } else {
                698983191
            },
            32,
        );
        for b in self.key.verifying_key().to_bytes() {
            push(b as u64, 8);
        }
        if matches!(self.version, 2 | 3) {
            push(0, 1); // no plugins or extensions
        }
        let n = bits.len();
        if !n.is_multiple_of(8) {
            bits.push('1');
            while !bits.len().is_multiple_of(8) {
                bits.push('0');
            }
        }
        let data: Vec<u8> = (0..bits.len())
            .step_by(8)
            .map(|i| u8::from_str_radix(&bits[i..i + 8], 2).unwrap())
            .collect();
        BASE64_STANDARD.encode(state_init(
            CODES.lines().nth(self.version).unwrap(),
            &data,
            n,
        ))
    }

    fn address(&self) -> String {
        let (cells, root) = ton::parse_boc(&self.init()).unwrap();
        format!("0:{}", hex::encode(cells[root].hash))
    }

    fn sign(&self, payload: &str, domain: &str, timestamp: u64) -> Value {
        self.sign_with(&self.key, payload, domain, timestamp)
    }

    /// With another key than the one in the StateInit.
    fn sign_with(&self, key: &SigningKey, payload: &str, domain: &str, timestamp: u64) -> Value {
        let address = ton::Address::parse(&self.address()).unwrap();
        let signature = key.sign(&proof::digest(&address, domain, timestamp, payload));
        json!({
            "terms": TERMS, "address": self.address(), "network": "-239", "walletStateInit": self.init(),
            "proof": {
                "timestamp": timestamp, "payload": payload,
                "domain": {"lengthBytes": domain.len(), "value": domain},
                "signature": BASE64_STANDARD.encode(signature.to_bytes()),
            }
        })
    }
}

// ---- the gateway

fn gateway() -> (Router, Arc<App>) {
    gateway_with(Default::default())
}

fn gateway_with(listed: HashSet<String>) -> (Router, Arc<App>) {
    gateway_of(listed, None)
}

fn gateway_of(listed: HashSet<String>, money: Option<Money>) -> (Router, Arc<App>) {
    let app = app(listed, money, None);
    (http::router(app.clone(), Way::Ton), app)
}

fn app(listed: HashSet<String>, money: Option<Money>, regions: Option<Regions>) -> Arc<App> {
    let store = Store::open(&PathBuf::from(":memory:"), Vault::new(&[7; 32])).unwrap();
    Arc::new(App {
        store,
        domains: vec![DOMAIN.into()],
        network: proof::MAINNET,
        terms: TERMS.into(),
        listed,
        regions,
        countries: None,
        limits: Default::default(),
        source: None,
        money,
        origins: Default::default(),
        site: vec![],
        busy: Default::default(),
        seats: Default::default(),
    })
}

async fn call(
    router: &Router,
    method: &str,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> (u16, Value) {
    call_from(router, &[], method, path, token, body).await
}

async fn call_from(
    router: &Router,
    headers: &[(&str, &str)],
    method: &str,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let mut r = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        r = r.header(*name, *value);
    }
    if !token.is_empty() {
        r = r.header("authorization", format!("Bearer {token}"));
    }
    let body = match body {
        Some(b) => {
            r = r.header("content-type", "application/json");
            Body::from(b.to_string())
        }
        None => Body::empty(),
    };
    let answer = router.clone().oneshot(r.body(body).unwrap()).await.unwrap();
    let status = answer.status().as_u16();
    let bytes = answer.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn challenge(router: &Router) -> String {
    call(router, "POST", "/api/auth/challenge", "", None)
        .await
        .1["payload"]
        .as_str()
        .unwrap()
        .into()
}

async fn login(router: &Router, wallet: &Wallet) -> String {
    let body = wallet.sign(&challenge(router).await, DOMAIN, now());
    let (status, answer) = call(router, "POST", "/api/auth/login", "", Some(body)).await;
    assert_eq!(status, 200, "{answer}");
    answer["token"].as_str().unwrap().into()
}

fn account(app: &App, token: &str) -> Account {
    app.store.session(token, now()).unwrap().unwrap()
}

// ---- login

#[tokio::test]
async fn every_known_wallet_version_logs_in() {
    let (router, _) = gateway();
    for version in 0..4 {
        let wallet = Wallet::new(version);
        let token = login(&router, &wallet).await;
        let (status, me) = call(&router, "GET", "/api/me", &token, None).await;
        assert_eq!(
            (status, &me),
            (
                200,
                &json!({"address": wallet.address(), "language": "en", "blocked": null})
            )
        );
    }
}

#[tokio::test]
async fn forged_proofs_are_refused() {
    let (router, _) = gateway();
    let (victim, thief) = (Wallet::new(3), Wallet::new(3));
    let good = victim.sign(&challenge(&router).await, DOMAIN, now());
    let change = |pointer: &str, v: Value| {
        let mut b = good.clone();
        *b.pointer_mut(pointer).unwrap() = v;
        b
    };
    let payload = good["proof"]["payload"].as_str().unwrap();
    let by_thief = thief.sign(payload, DOMAIN, now());
    let mut own_key = by_thief.clone();
    own_key["address"] = json!(victim.address());
    let mut own_signature = good.clone();
    own_signature["proof"] = by_thief["proof"].clone();

    for (what, body, code) in [
        (
            "thief's StateInit for the victim's address",
            own_key,
            "invalid_proof",
        ),
        (
            "thief's signature with the victim's StateInit",
            own_signature,
            "invalid_proof",
        ),
        (
            "signed for another site",
            victim.sign(payload, "evil.example", now()),
            "invalid_proof",
        ),
        (
            "domain swapped after signing",
            {
                let mut b = victim.sign(payload, "evil.example", now());
                b["proof"]["domain"] = good["proof"]["domain"].clone();
                b
            },
            "invalid_proof",
        ),
        (
            "time changed after signing",
            change("/proof/timestamp", json!(now() - 60)),
            "invalid_proof",
        ),
        (
            "old",
            victim.sign(payload, DOMAIN, now() - 600),
            "login_expired",
        ),
        (
            "from the future",
            victim.sign(payload, DOMAIN, now() + 600),
            "login_expired",
        ),
        (
            "challenge not from us",
            victim.sign(&"00".repeat(40), DOMAIN, now()),
            "login_expired",
        ),
        ("testnet", change("/network", json!("-3")), "wrong_network"),
        (
            "broken StateInit",
            change("/walletStateInit", json!("te6cc")),
            "invalid_proof",
        ),
        (
            "masterchain address",
            change("/address", json!(victim.address().replacen('0', "-1", 1))),
            "invalid_proof",
        ),
    ] {
        let (status, answer) = call(&router, "POST", "/api/auth/login", "", Some(body)).await;
        assert!(status >= 400, "{what}");
        assert_eq!(answer["error"]["code"], code, "{what}");
    }
    // None of the attempts used up the challenge.
    assert_eq!(
        call(&router, "POST", "/api/auth/login", "", Some(good))
            .await
            .0,
        200
    );
}

#[tokio::test]
async fn unknown_wallet_code_is_named_as_such() {
    let (router, _) = gateway();
    let wallet = Wallet::new(0);
    // The v3r1 wallet with one bit of its code changed is a valid StateInit of an unknown contract.
    let mut init = BASE64_STANDARD.decode(wallet.init()).unwrap();
    let n = init.len();
    init[n - 5] ^= 1;
    let init = BASE64_STANDARD.encode(init);
    let (cells, root) = ton::parse_boc(&init).unwrap();
    let mut body = wallet.sign(&challenge(&router).await, DOMAIN, now());
    body["address"] = json!(format!("0:{}", hex::encode(cells[root].hash)));
    body["walletStateInit"] = json!(init);
    let (status, answer) = call(&router, "POST", "/api/auth/login", "", Some(body)).await;
    assert_eq!(
        (status, answer["error"]["code"].as_str().unwrap()),
        (400, "wallet_not_supported")
    );
}

/// A gateway that reads a made-up chain with one Telegram wallet on it, and that wallet.
async fn with_telegram_wallet() -> (Router, Net, Wallet) {
    let net = Net::new(std::sync::Mutex::new(World::default()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let chain_router = world::router(net.clone());
    tokio::spawn(async move { axum::serve(listener, chain_router).await.unwrap() });
    let operator = kai_gateway::wallet::Wallet::new(SigningKey::from_bytes(&[3; 32]), false);
    let chain =
        kai_gateway::chain::Chain::new(&url, None, std::time::Duration::ZERO, operator).unwrap();
    let money = Money {
        lookup: Some(chain.lookup()),
        ..money(&[])
    };
    let (router, _) = gateway_of(HashSet::new(), Some(money));
    let wallet = Wallet::new(TELEGRAM);
    lock(&net).people.insert(
        ton::Address::parse(&wallet.address()).unwrap(),
        Person {
            status: "active",
            code: ton::WALLET_TG.into(),
            getter: Some(key_answer(&wallet.key)),
        },
    );
    (router, net, wallet)
}

/// A number as TON Center writes it: without zeros in front.
fn key_answer(key: &SigningKey) -> Value {
    let digits = hex::encode(key.verifying_key().to_bytes());
    let value = format!("0x{}", digits.trim_start_matches('0'));
    json!({"exit_code": 0, "gas_used": 1000, "stack": [{"type": "num", "value": value}]})
}

/// Status and error code of a login of `wallet` signed with `key`.
async fn try_login(router: &Router, wallet: &Wallet, key: &SigningKey) -> (u16, String) {
    let body = wallet.sign_with(key, &challenge(router).await, DOMAIN, now());
    let (status, answer) = call(router, "POST", "/api/auth/login", "", Some(body)).await;
    let code = answer["error"]["code"].as_str().unwrap_or("").to_string();
    (status, code)
}

#[tokio::test]
async fn telegram_wallet_logs_in_with_the_key_it_has_now() {
    let (router, net, wallet) = with_telegram_wallet().await;
    let good = (200, String::new());
    let bad = (401, "invalid_proof".to_string());
    assert_eq!(try_login(&router, &wallet, &wallet.key).await, good);

    // The owner changes the key: the one in the StateInit stops at once, nothing is kept.
    // The new key starts with a zero, which TON Center leaves out.
    let new = loop {
        let key = SigningKey::from_bytes(&random());
        if key.verifying_key().to_bytes()[0] < 16 {
            break key;
        }
    };
    for p in lock(&net).people.values_mut() {
        p.getter = Some(key_answer(&new));
    }
    assert_eq!(try_login(&router, &wallet, &wallet.key).await, bad);
    assert_eq!(try_login(&router, &wallet, &new).await, good);

    // The other checks hold on this way too.
    let old = wallet.sign_with(&new, &challenge(&router).await, DOMAIN, now() - 600);
    let elsewhere = wallet.sign_with(&new, &challenge(&router).await, "evil.example", now());
    for (body, code) in [(old, "login_expired"), (elsewhere, "invalid_proof")] {
        let (status, answer) = call(&router, "POST", "/api/auth/login", "", Some(body)).await;
        assert_eq!((status, &answer["error"]["code"]), (401, &json!(code)));
    }
    let body = wallet.sign_with(&new, &challenge(&router).await, DOMAIN, now());
    let first = call(&router, "POST", "/api/auth/login", "", Some(body.clone())).await;
    let second = call(&router, "POST", "/api/auth/login", "", Some(body)).await;
    assert_eq!((first.0, second.0), (200, 401), "a proof works once");
}

#[tokio::test]
async fn telegram_wallet_without_a_sure_key_does_not_log_in() {
    let (router, net, wallet) = with_telegram_wallet().await;
    let address = ton::Address::parse(&wallet.address()).unwrap();
    let good = lock(&net).people[&address].clone();
    let refused = async |person: Option<Person>, status: u16, code: &str, what: &str| {
        match person {
            Some(p) => lock(&net).people.insert(address, p),
            None => lock(&net).people.remove(&address),
        };
        let answer = try_login(&router, &wallet, &wallet.key).await;
        assert_eq!(answer, (status, code.to_string()), "{what}");
    };
    // A frozen account had a contract and a key we cannot read: nobody logs in.
    let frozen = Person {
        status: "frozen",
        ..good.clone()
    };
    refused(Some(frozen), 400, "wallet_not_active", "frozen").await;
    // No contract yet (never sent anything): nobody can have rotated the key, so the
    // wallet logs in with the key of its StateInit, and with no other.
    let stranger = SigningKey::from_bytes(&random());
    for (what, person) in [
        ("no such account", None),
        (
            "uninit",
            Some(Person {
                status: "uninit",
                ..good.clone()
            }),
        ),
        (
            "nonexist",
            Some(Person {
                status: "nonexist",
                ..good.clone()
            }),
        ),
    ] {
        match person {
            Some(p) => lock(&net).people.insert(address, p),
            None => lock(&net).people.remove(&address),
        };
        let own = try_login(&router, &wallet, &wallet.key).await;
        assert_eq!(own, (200, String::new()), "{what}: its own key");
        let other = try_login(&router, &wallet, &stranger).await;
        assert_eq!(
            other,
            (401, "invalid_proof".to_string()),
            "{what}: another key"
        );
    }
    lock(&net).people.insert(address, good.clone());
    let other = Person {
        code: channel::CODE_HASH.into(),
        ..good.clone()
    };
    refused(Some(other), 401, "invalid_proof", "other code on chain").await;

    let number = good.getter.as_ref().unwrap()["stack"][0].clone();
    let changed = |pointer: &str, v: Value| {
        let mut g = good.getter.clone().unwrap();
        *g.pointer_mut(pointer).unwrap() = v;
        Some(g)
    };
    for (what, getter) in [
        ("the API fails", None),
        ("the getter fails", changed("/exit_code", json!(11))),
        ("no exit code", changed("/exit_code", json!(null))),
        ("nothing on the stack", changed("/stack", json!([]))),
        (
            "two numbers",
            changed("/stack", json!([number.clone(), number])),
        ),
        ("not a number", changed("/stack/0/type", json!("cell"))),
        ("negative", changed("/stack/0/value", json!("-0x1"))),
        ("zero", changed("/stack/0/value", json!("0x0"))),
        (
            "too long",
            changed("/stack/0/value", json!(format!("0x1{}", "0".repeat(64)))),
        ),
        ("not hex", changed("/stack/0/value", json!("0xzz"))),
    ] {
        let p = Person {
            getter,
            ..good.clone()
        };
        refused(Some(p), 503, "wallet_check_unavailable", what).await;
    }
    // The same wallet with a whole answer gets in.
    lock(&net).people.insert(address, good);
    assert_eq!(try_login(&router, &wallet, &wallet.key).await.0, 200);
}

#[tokio::test]
async fn telegram_wallet_needs_a_gateway_that_reads_the_chain() {
    let (router, _) = gateway();
    let wallet = Wallet::new(TELEGRAM);
    assert_eq!(
        try_login(&router, &wallet, &wallet.key).await,
        (503, "wallet_check_unavailable".to_string())
    );
}

#[tokio::test]
async fn a_proof_works_once() {
    let (router, _) = gateway();
    let body = Wallet::new(3).sign(&challenge(&router).await, DOMAIN, now());
    assert_eq!(
        call(&router, "POST", "/api/auth/login", "", Some(body.clone()))
            .await
            .0,
        200
    );
    let (status, answer) = call(&router, "POST", "/api/auth/login", "", Some(body)).await;
    assert_eq!(
        (status, answer["error"]["code"].as_str().unwrap()),
        (401, "login_expired")
    );
}

#[tokio::test]
async fn one_wallet_is_one_account() {
    let (router, app) = gateway();
    let (alex, other) = (Wallet::new(3), Wallet::new(3));
    let phone = login(&router, &alex).await;
    let laptop = login(&router, &alex).await;
    assert_eq!(account(&app, &phone).id, account(&app, &laptop).id);
    assert_ne!(
        account(&app, &phone).id,
        account(&app, &login(&router, &other).await).id
    );

    // S1d: another wallet answers inside alex's session. Nothing changes for alex.
    let body = other.sign(&challenge(&router).await, DOMAIN, now());
    let (status, answer) = call(&router, "POST", "/api/auth/login", &phone, Some(body)).await;
    assert_eq!(
        (status, answer["error"]["code"].as_str().unwrap()),
        (409, "other_wallet")
    );
    assert_eq!(account(&app, &phone).address, alex.address());

    // The same wallet again replaces the session of this browser only.
    let body = alex.sign(&challenge(&router).await, DOMAIN, now());
    let (status, _) = call(&router, "POST", "/api/auth/login", &phone, Some(body)).await;
    assert_eq!(status, 200);
    assert_eq!(call(&router, "GET", "/api/me", &phone, None).await.0, 401);
    assert_eq!(call(&router, "GET", "/api/me", &laptop, None).await.0, 200);
}

#[tokio::test]
async fn sessions_end() {
    let (router, app) = gateway();
    let token = login(&router, &Wallet::new(3)).await;
    assert!(
        app.store
            .session(&token, now() + SESSION_TTL - 60)
            .unwrap()
            .is_some()
    );
    assert!(
        app.store
            .session(&token, now() + SESSION_TTL + 1)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        call(&router, "POST", "/api/auth/logout", &token, None)
            .await
            .0,
        200
    );
    for (method, path) in [
        ("GET", "/api/me"),
        ("GET", "/api/chats"),
        ("DELETE", "/api/chats"),
    ] {
        for t in [token.as_str(), "", "wrong"] {
            let (status, answer) = call(&router, method, path, t, None).await;
            assert_eq!(
                (status, answer["error"]["code"].as_str().unwrap()),
                (401, "session_ended")
            );
        }
    }
}

#[tokio::test]
async fn logging_out_everywhere_ends_every_login_of_this_person_only() {
    let (router, _) = gateway();
    let (wallet, other) = (Wallet::new(3), login(&router, &Wallet::new(3)).await);
    let (phone, laptop) = (login(&router, &wallet).await, login(&router, &wallet).await);
    assert_eq!(
        call(
            &router,
            "POST",
            "/api/auth/logout-everywhere",
            "wrong",
            None
        )
        .await
        .0,
        401
    );
    assert_eq!(
        call(
            &router,
            "POST",
            "/api/auth/logout-everywhere",
            &laptop,
            None
        )
        .await
        .0,
        200
    );
    for (token, status) in [(&phone, 401), (&laptop, 401), (&other, 200)] {
        assert_eq!(call(&router, "GET", "/api/me", token, None).await.0, status);
    }
    let again = login(&router, &wallet).await;
    assert_eq!(call(&router, "GET", "/api/me", &again, None).await.0, 200);
}

async fn login_on(router: &Router, wallet: &Wallet, device: &str) -> String {
    let mut body = wallet.sign(&challenge(router).await, DOMAIN, now());
    body["device"] = json!(device);
    let (status, answer) = call(router, "POST", "/api/auth/login", "", Some(body)).await;
    assert_eq!(status, 200, "{answer}");
    answer["token"].as_str().unwrap().into()
}

#[tokio::test]
async fn the_profile_lists_each_login_and_ends_one() {
    let (router, _) = gateway();
    let wallet = Wallet::new(3);
    let other = login_on(&router, &Wallet::new(3), "mac-chrome").await;
    let phone = login_on(&router, &wallet, "iphone-telegram").await;
    let laptop = login_on(&router, &wallet, "mac-brave").await;
    // Only these words are kept: anything else is no device.
    let odd = login_on(&router, &wallet, "Mac Brave; 198.51.100.7").await;

    let (status, list) = call(&router, "GET", "/api/auth/logins", &laptop, None).await;
    assert_eq!(status, 200, "{list}");
    let list = list["data"].as_array().unwrap().clone();
    assert_eq!(
        list.len(),
        3,
        "the other person's login is not here: {list:?}"
    );
    let devices: Vec<_> = list.iter().map(|l| l["device"].clone()).collect();
    assert!(devices.contains(&json!("iphone-telegram")) && devices.contains(&json!("mac-brave")));
    assert!(devices.contains(&json!(null)));
    let mine: Vec<_> = list
        .iter()
        .filter(|l| l["current"] == json!(true))
        .collect();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0]["device"], json!("mac-brave"));
    for l in &list {
        let keys: Vec<_> = l.as_object().unwrap().keys().cloned().collect();
        assert_eq!(
            keys,
            ["created_at", "current", "device", "id"],
            "no address, no token"
        );
    }

    // The phone's login ends from the laptop; the laptop and the other person stay.
    let id = list
        .iter()
        .find(|l| l["device"] == json!("iphone-telegram"))
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let path = format!("/api/auth/logins/{id}");
    assert_eq!(call(&router, "DELETE", &path, &laptop, None).await.0, 200);
    let (status, ended) = call(&router, "GET", "/api/me", &phone, None).await;
    assert_eq!(
        (status, &ended["error"]["code"]),
        (401, &json!("session_ended"))
    );
    for token in [&laptop, &odd, &other] {
        assert_eq!(call(&router, "GET", "/api/me", token, None).await.0, 200);
    }
    // Ended already, or another person's: nothing to end.
    assert_eq!(call(&router, "DELETE", &path, &laptop, None).await.0, 404);
    let (_, theirs) = call(&router, "GET", "/api/auth/logins", &other, None).await;
    let theirs = theirs["data"][0]["id"].as_i64().unwrap();
    assert_eq!(
        call(
            &router,
            "DELETE",
            &format!("/api/auth/logins/{theirs}"),
            &laptop,
            None
        )
        .await
        .0,
        404
    );
    assert_eq!(call(&router, "GET", "/api/me", &other, None).await.0, 200);
    assert_eq!(
        call(&router, "GET", "/api/auth/logins", "wrong", None)
            .await
            .0,
        401
    );
}

// ---- access

#[tokio::test]
async fn login_needs_the_current_terms() {
    let (router, app) = gateway();
    assert_eq!(
        call(&router, "GET", "/api/terms", "", None).await.1,
        json!({"version": TERMS})
    );
    let wallet = Wallet::new(3);
    let good = wallet.sign(&challenge(&router).await, DOMAIN, now());
    for terms in [json!(null), json!("1")] {
        let mut body = good.clone();
        body["terms"] = terms;
        let (status, answer) = call(&router, "POST", "/api/auth/login", "", Some(body)).await;
        assert_eq!(
            (status, answer["error"]["code"].as_str().unwrap()),
            (409, "terms_required")
        );
    }
    // The refusal did not use up the wallet's signature: the person confirms and goes on.
    let (_, answer) = call(&router, "POST", "/api/auth/login", "", Some(good)).await;
    assert_eq!(
        account(&app, answer["token"].as_str().unwrap())
            .terms
            .as_deref(),
        Some(TERMS)
    );
}

#[tokio::test]
async fn new_terms_stop_spending_but_not_reading() {
    let (router, app) = gateway();
    let token = login(&router, &Wallet::new(3)).await;
    // The account as it looks after a release with other Terms.
    app.store
        .accept_terms(&account(&app, &token), "3", now())
        .unwrap();
    assert_eq!(
        call(&router, "GET", "/api/me", &token, None).await.1["blocked"],
        "terms_required"
    );
    assert_eq!(
        call(&router, "GET", "/api/chats", &token, None).await.0,
        200
    );
    assert_eq!(
        call(&router, "DELETE", "/api/chats", &token, None).await.0,
        200
    );
    let (status, _) = call(
        &router,
        "POST",
        "/api/terms",
        &token,
        Some(json!({"version": "1"})),
    )
    .await;
    assert_eq!(status, 409);
    // The release is taken back: the older version can be accepted again.
    let (_, me) = call(
        &router,
        "POST",
        "/api/terms",
        &token,
        Some(json!({"version": TERMS})),
    )
    .await;
    assert_eq!(me["blocked"], json!(null));
    assert_eq!(
        call(&router, "GET", "/api/me", &token, None).await.1["blocked"],
        json!(null)
    );
    assert_eq!(
        call(
            &router,
            "POST",
            "/api/terms",
            "",
            Some(json!({"version": TERMS}))
        )
        .await
        .0,
        401
    );
}

#[tokio::test]
async fn accepting_new_terms_in_a_session_unblocks() {
    let (router, app) = gateway();
    let (c, expires) = app.store.vault().challenge(now());
    let old = app
        .store
        .log_in("0:aa", (&c, expires), None, "1", false, now())
        .unwrap()
        .token;
    assert_eq!(
        call(&router, "GET", "/api/me", &old, None).await.1["blocked"],
        "terms_required"
    );
    let (status, me) = call(
        &router,
        "POST",
        "/api/terms",
        &old,
        Some(json!({"version": TERMS})),
    )
    .await;
    assert_eq!((status, &me["blocked"]), (200, &json!(null)));
    assert_eq!(
        call(&router, "GET", "/api/me", &old, None).await.1["blocked"],
        json!(null)
    );
}

#[tokio::test]
async fn a_listed_wallet_gets_no_account_and_an_old_one_only_its_own_things() {
    let (fresh, member) = (Wallet::new(3), Wallet::new(3));
    let (router, app) = gateway_with([fresh.address(), member.address()].into());
    let body = fresh.sign(&challenge(&router).await, DOMAIN, now());
    let (status, answer) = call(&router, "POST", "/api/auth/login", "", Some(body)).await;
    assert_eq!(
        (status, answer["error"]["code"].as_str().unwrap()),
        (403, "wallet_not_accepted")
    );

    let (c, expires) = app.store.vault().challenge(now());
    app.store
        .log_in(&member.address(), (&c, expires), None, TERMS, false, now())
        .unwrap(); // before it was listed
    let token = login(&router, &member).await;
    assert_eq!(
        call(&router, "GET", "/api/me", &token, None).await.1["blocked"],
        "wallet_not_accepted"
    );
    assert_eq!(
        call(&router, "GET", "/api/chats", &token, None).await.0,
        200
    );
    assert_eq!(
        call(
            &router,
            "GET",
            "/api/me",
            &login(&router, &Wallet::new(3)).await,
            None
        )
        .await
        .1["blocked"],
        json!(null)
    );
}

#[tokio::test]
async fn a_masterchain_address_of_a_listed_wallet_does_not_log_in() {
    let wallet = Wallet::new(3);
    let (router, _) = gateway_with([wallet.address()].into());
    let mc = format!("-1:{}", &wallet.address()[2..]);
    let mut body = wallet.sign(&challenge(&router).await, DOMAIN, now());
    let payload = body["proof"]["payload"].as_str().unwrap().to_string();
    let address = ton::Address::parse(&mc).expect("the parser accepts -1:");
    let signature = wallet
        .key
        .sign(&proof::digest(&address, DOMAIN, now(), &payload));
    body["address"] = json!(mc);
    body["proof"]["signature"] = json!(BASE64_STANDARD.encode(signature.to_bytes()));
    body["proof"]["timestamp"] = json!(now());
    let (status, answer) = call(&router, "POST", "/api/auth/login", "", Some(body)).await;
    assert_eq!(status, 401, "{answer}");
    assert_eq!(answer["error"]["code"], "invalid_proof");
}

#[tokio::test]
async fn too_many_logins_from_one_place_wait() {
    let (router, _) = gateway();
    let ask = async |path: &str, ip: &str| {
        let r = Request::builder()
            .method("POST")
            .uri(path)
            .header("x-adnl-ip", ip)
            .body(Body::empty())
            .unwrap();
        router.clone().oneshot(r).await.unwrap()
    };
    // The test may cross into the next minute once, so twice the limit and one more.
    let mut refused = None;
    for _ in 0..=2 * access::LOGIN {
        let answer = ask("/api/auth/challenge", "192.0.2.1").await;
        if answer.status() == 429 {
            refused = Some(answer);
            break;
        }
    }
    assert_eq!(
        refused.expect("the limit works").headers()["retry-after"],
        "60"
    );
    assert_eq!(ask("/api/auth/challenge", "192.0.2.2").await.status(), 200);
}

// ---- chats

#[tokio::test]
async fn chats_follow_the_wallet() {
    let (router, app) = gateway();
    let wallet = Wallet::new(3);
    let phone = login(&router, &wallet).await;
    let chat = app
        .store
        .start_chat(
            &account(&app, &phone),
            "Explain payment channels\nin two lines",
            now(),
        )
        .unwrap()
        .0;
    app.store
        .add_message(
            &account(&app, &phone),
            &chat.id,
            Role::Assistant,
            "Готово. 好的 👍",
            now(),
        )
        .unwrap();
    call(&router, "POST", "/api/auth/logout", &phone, None).await;

    let laptop = login(&router, &wallet).await;
    let (_, list) = call(&router, "GET", "/api/chats", &laptop, None).await;
    assert_eq!(
        list["chats"][0]["title"],
        "Explain payment channels in two lines"
    );
    let path = format!("/api/chats/{}/messages", chat.id);
    let (_, m) = call(&router, "GET", &path, &laptop, None).await;
    assert_eq!(
        m["messages"][0]["content"],
        "Explain payment channels\nin two lines"
    );
    assert_eq!(
        (&m["messages"][1]["role"], &m["messages"][1]["content"]),
        (&json!("assistant"), &json!("Готово. 好的 👍"))
    );
}

#[tokio::test]
async fn names_have_limits() {
    let (router, _) = gateway();
    let token = login(&router, &Wallet::new(3)).await;
    let (_, chat) = call(
        &router,
        "POST",
        "/api/chats",
        &token,
        Some(json!({"title": " Trip\nplan "})),
    )
    .await;
    assert_eq!(chat["title"], "Trip plan");
    let path = format!("/api/chats/{}", chat["id"].as_str().unwrap());
    for (title, code) in [
        ("  ".to_string(), "name_empty"),
        ("a".repeat(61), "name_too_long"),
    ] {
        let (status, answer) = call(
            &router,
            "PATCH",
            &path,
            &token,
            Some(json!({"title": title})),
        )
        .await;
        assert_eq!(
            (status, answer["error"]["code"].as_str().unwrap()),
            (400, code)
        );
    }
    assert_eq!(
        call(
            &router,
            "PATCH",
            &path,
            &token,
            Some(json!({"title": "好".repeat(60)}))
        )
        .await
        .0,
        200
    );
    let (status, answer) = call(&router, "PATCH", &path, &token, Some(json!({"name": 1}))).await;
    assert_eq!(
        (status, answer["error"]["code"].as_str().unwrap()),
        (422, "invalid_request")
    );
}

#[tokio::test]
async fn strangers_see_nothing() {
    let (router, app) = gateway();
    let alex = login(&router, &Wallet::new(3)).await;
    let thief = login(&router, &Wallet::new(3)).await;
    let chat = app
        .store
        .start_chat(&account(&app, &alex), "private", now())
        .unwrap()
        .0;
    let path = format!("/api/chats/{}", chat.id);
    assert_eq!(
        call(&router, "GET", "/api/chats", &thief, None).await.1,
        json!({"chats": []})
    );
    assert_eq!(
        call(&router, "GET", &format!("{path}/messages"), &thief, None)
            .await
            .0,
        404
    );
    assert_eq!(
        call(&router, "PATCH", &path, &thief, Some(json!({"title": "x"})))
            .await
            .0,
        404
    );
    assert_eq!(call(&router, "DELETE", &path, &thief, None).await.0, 404);
    assert!(matches!(
        app.store
            .add_message(&account(&app, &thief), &chat.id, Role::User, "x", now()),
        Err(StoreError::NotFound)
    ));
    call(&router, "DELETE", "/api/chats", &thief, None).await;
    assert_eq!(
        app.store
            .messages(&account(&app, &alex), &chat.id)
            .unwrap()
            .len(),
        1
    );
}

// ---- the file on disk

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir() -> Dir {
    let d = std::env::temp_dir().join(format!("kai-test-{}", hex::encode(random::<8>())));
    std::fs::create_dir(&d).unwrap();
    Dir(d)
}

/// Everything SQLite has on disk, its log included.
fn raw(d: &Dir) -> Vec<u8> {
    std::fs::read_dir(&d.0)
        .unwrap()
        .flat_map(|f| std::fs::read(f.unwrap().path()).unwrap())
        .collect()
}

fn has(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn open(d: &Dir, master: u8) -> Store {
    Store::open(&d.0.join("kai.db"), Vault::new(&[master; 32])).unwrap()
}

fn enter(s: &Store, address: &str) -> kai_gateway::store::Session {
    let (c, expires) = s.vault().challenge(now());
    s.log_in(address, (&c, expires), None, TERMS, false, now())
        .unwrap()
}

#[test]
fn the_disk_holds_no_text_and_no_token() {
    let d = dir();
    let s = open(&d, 7);
    let session = enter(&s, "0:aa");
    let chat = s
        .start_chat(&session.account, "needle-in-message", now())
        .unwrap()
        .0;
    s.rename_chat(&session.account, &chat.id, "needle-in-title")
        .unwrap();
    let bytes = raw(&d);
    assert!(has(&bytes, chat.id.as_bytes()), "the search itself works");
    assert!(!has(&bytes, b"needle"));
    assert!(
        !has(&bytes, session.token.as_bytes())
            && !has(&bytes, &hex::decode(&session.token).unwrap())
    );
    #[cfg(unix)]
    for f in std::fs::read_dir(&d.0).unwrap() {
        use std::os::unix::fs::PermissionsExt;
        let f = f.unwrap();
        assert_eq!(
            f.metadata().unwrap().permissions().mode() & 0o077,
            0,
            "{:?}",
            f.path()
        );
    }

    // The same file opens again, but not with another master key.
    drop(s);
    let chats = open(&d, 7).chats(&session.account).unwrap();
    assert_eq!(chats[0].title, "needle-in-title");
    assert!(matches!(
        open(&d, 8).chats(&session.account),
        Err(StoreError::Sealed)
    ));
}

#[test]
fn deleted_chats_are_gone_from_the_disk() {
    let d = dir();
    let s = open(&d, 7);
    let a = enter(&s, "0:aa").account;
    let one = s.start_chat(&a, "first", now()).unwrap().0;
    let two = s.start_chat(&a, "second", now()).unwrap().0;
    s.delete_chat(&a, &one.id).unwrap();
    assert!(!has(&raw(&d), one.id.as_bytes()));
    assert!(has(&raw(&d), two.id.as_bytes()));

    let wrapped = |d: &Dir| -> Vec<u8> {
        let db = rusqlite::Connection::open(d.0.join("kai.db")).unwrap();
        db.query_row("SELECT wrapped_key FROM key_wraps", [], |r| r.get(0))
            .unwrap()
    };
    let old = wrapped(&d);
    s.delete_all_chats(&a).unwrap();
    assert_eq!(s.chats(&a).unwrap(), []);
    assert_ne!(wrapped(&d), old);
    let bytes = raw(&d);
    assert!(!has(&bytes, two.id.as_bytes()) && !has(&bytes, &old));
    s.start_chat(&a, "a new life", now()).unwrap();
    assert_eq!(s.chats(&a).unwrap().len(), 1);
}

#[test]
fn rows_moved_between_chats_do_not_open() {
    let d = dir();
    let s = open(&d, 7);
    let a = enter(&s, "0:aa").account;
    let (one, two) = (
        s.start_chat(&a, "one", now()).unwrap().0,
        s.start_chat(&a, "two", now()).unwrap().0,
    );
    let db = rusqlite::Connection::open(d.0.join("kai.db")).unwrap();
    db.execute(
        "UPDATE messages SET chat_id = ?1 WHERE chat_id = ?2",
        [&two.id, &one.id],
    )
    .unwrap();
    assert!(matches!(s.messages(&a, &two.id), Err(StoreError::Sealed)));
    assert!(
        db.execute("UPDATE accounts SET wallet_address = '0:bb'", [])
            .is_err(),
        "the wallet is fixed"
    );
}

// ---- money

fn money(exempt: &[&Wallet]) -> Money {
    let wallet = kai_gateway::wallet::Wallet::new(SigningKey::from_bytes(&[3; 32]), false);
    let rates = kai_gateway::rate::Rates::default();
    rates.set(0, ONE_USD / 2, now());
    rates.set(1, ONE_USD / 2, now());
    Money {
        key: wallet.key().clone(),
        operator: wallet.address,
        ops_wallet: ton::Address {
            workchain: 0,
            hash: [1; 32],
        },
        treasury: ton::Address {
            workchain: 0,
            hash: [2; 32],
        },
        usdt: Jetton::usdt(),
        exempt: exempt.iter().map(|w| w.address()).collect(),
        rates: Arc::new(rates),
        testnet: false,
        close_timeout: kai_gateway::channel::CLOSE_TIMEOUT,
        lookup: None,
    }
}

/// Plays the chain: the channel with this StateInit is open and holds `deposited`.
fn opened(app: &App, answer: &Value, deposited: u64) -> String {
    let init = Cell::from_boc(answer["messages"][0]["stateInit"].as_str().unwrap()).unwrap();
    let id = channel::address_of(&init).to_string();
    assert_eq!(answer["id"], id.as_str());
    let params = channel::params_hash(&init).unwrap();
    let state = State {
        params,
        deposited,
        settled: 0,
        owed: 0,
        close_requested_at: 0,
        active: true,
    };
    app.store.observe(&id, Some(&state), now()).unwrap();
    id
}

#[tokio::test]
async fn the_gram_cap_follows_the_rate_at_top_up() {
    let (router, app) = gateway_of(HashSet::new(), Some(money(&[])));
    let token = login(&router, &Wallet::new(3)).await;
    let (_, offer) = call(
        &router,
        "POST",
        "/api/balance/open",
        &token,
        Some(json!({"asset": "gram", "amount": 150_000_000_000u64})),
    )
    .await;
    // 150 GRAM at 0.5 USD is 75 USD; the cap in coins (200 GRAM) is not reached.
    let id = opened(&app, &offer, 150_000_000_000);
    let more = json!({"id": id, "amount": 10_000_000_000u64});
    let (status, _) = call(
        &router,
        "POST",
        "/api/balance/top-up",
        &token,
        Some(more.clone()),
    )
    .await;
    assert_eq!(status, 200);
    // The coin doubles in price: 160 GRAM would be worth 160 USD, so no more.
    let rates = &app.money.as_ref().unwrap().rates;
    rates.set(0, ONE_USD, now());
    rates.set(1, ONE_USD, now());
    let (status, e) = call(&router, "POST", "/api/balance/top-up", &token, Some(more)).await;
    assert_eq!((status, &e["error"]["code"]), (400, &json!("deposit_cap")));
}

#[tokio::test]
async fn open_top_up_and_withdraw_gram() {
    let (router, app) = gateway_of(HashSet::new(), Some(money(&[])));
    let token = login(&router, &Wallet::new(3)).await;
    let open = |asset: &str, amount: u64| json!({"asset": asset, "amount": amount});
    for amount in [0, 1_900_000_000, 201_000_000_000, u64::MAX] {
        let (status, e) = call(
            &router,
            "POST",
            "/api/balance/open",
            &token,
            Some(open("gram", amount)),
        )
        .await;
        assert_eq!(
            (status, &e["error"]["code"]),
            (400, &json!("amount_out_of_range"))
        );
    }
    let (status, offer) = call(
        &router,
        "POST",
        "/api/balance/open",
        &token,
        Some(open("gram", 10_000_000_000)),
    )
    .await;
    assert_eq!(status, 200, "{offer}");
    // The deposit and the reserve; the address asks for a bounce.
    let message = &offer["messages"][0];
    assert_eq!(message["amount"], "10050000000");
    assert!(message["address"].as_str().unwrap().starts_with("EQ"));
    assert_eq!(
        call(&router, "GET", "/api/balance", &token, None).await.1["channels"],
        json!([])
    );

    let id = opened(&app, &offer, 10_000_000_000);
    let (_, balance) = call(&router, "GET", "/api/balance", &token, None).await;
    assert_eq!(
        (&balance["total_usd"], &balance["gram_rate"]),
        (&json!("5.00"), &json!(0.5))
    );
    assert_eq!(balance["channels"][0]["room"], 190_000_000_000u64);
    let (status, e) = call(
        &router,
        "POST",
        "/api/balance/open",
        &token,
        Some(open("gram", 10_000_000_000)),
    )
    .await;
    assert_eq!(
        (status, &e["error"]["code"]),
        (409, &json!("channel_exists"))
    );

    let more = |amount: u64| json!({"id": id, "amount": amount});
    let (status, up) = call(
        &router,
        "POST",
        "/api/balance/top-up",
        &token,
        Some(more(5_000_000_000)),
    )
    .await;
    assert_eq!(
        (status, &up["messages"][0]["amount"]),
        (200, &json!("5000000000"))
    );
    let (status, e) = call(
        &router,
        "POST",
        "/api/balance/top-up",
        &token,
        Some(more(195_000_000_000)),
    )
    .await;
    assert_eq!((status, &e["error"]["code"]), (400, &json!("deposit_cap")));

    let other = login(&router, &Wallet::new(3)).await;
    for path in ["top-up", "withdraw"] {
        let path = format!("/api/balance/{path}");
        assert_eq!(
            call(&router, "POST", &path, &other, Some(more(5_000_000_000)))
                .await
                .0,
            404,
            "a stranger"
        );
        assert_eq!(
            call(&router, "POST", &path, "", Some(more(5_000_000_000)))
                .await
                .0,
            401,
            "a guest"
        );
    }
    assert_eq!(
        call(
            &router,
            "POST",
            "/api/balance/withdraw",
            &token,
            Some(json!({"id": id}))
        )
        .await
        .0,
        200
    );
    let (_, balance) = call(&router, "GET", "/api/balance", &token, None).await;
    assert_eq!(
        (&balance["channels"][0]["stage"], &balance["total_usd"]),
        (&json!("withdrawing"), &json!("0.00"))
    );
    assert_eq!(
        call(
            &router,
            "POST",
            "/api/balance/top-up",
            &token,
            Some(more(5_000_000_000))
        )
        .await
        .0,
        409
    );
}

#[tokio::test]
async fn a_withdrawal_without_us_shows_when_it_is_ready() {
    let (router, app) = gateway_of(HashSet::new(), Some(money(&[])));
    let token = login(&router, &Wallet::new(3)).await;
    let body = json!({"asset": "gram", "amount": 10_000_000_000u64});
    let (_, offer) = call(&router, "POST", "/api/balance/open", &token, Some(body)).await;
    let id = opened(&app, &offer, 10_000_000_000);
    let (_, balance) = call(&router, "GET", "/api/balance", &token, None).await;
    assert_eq!(balance["channels"][0]["ready_at"], json!(null));
    let params = app.store.channels(&account(&app, &token)).unwrap()[0].params;
    let state = State {
        params,
        deposited: 10_000_000_000,
        settled: 0,
        owed: 0,
        close_requested_at: 1_800_000_000,
        active: true,
    };
    app.store.observe(&id, Some(&state), now()).unwrap();
    let (_, balance) = call(&router, "GET", "/api/balance", &token, None).await;
    let c = &balance["channels"][0];
    assert_eq!(
        (&c["stage"], &c["ready_at"]),
        (&json!("forced"), &json!(1_800_086_400))
    );
    // Nobody is asked about the wallet here, so nothing is known.
    let (status, wallet) = call(&router, "GET", "/api/balance/wallet", &token, None).await;
    assert_eq!((status, wallet), (200, json!({"gram": null, "usdt": null})));
}

#[tokio::test]
async fn usdt_opens_and_gets_its_money_with_one_confirmation() {
    let wallet = Wallet::new(3);
    let (router, app) = gateway_of(HashSet::new(), Some(money(&[&wallet])));
    let token = login(&router, &wallet).await;
    let body = json!({"asset": "usdt", "amount": 5_000_000});
    let (_, offer) = call(&router, "POST", "/api/balance/open", &token, Some(body)).await;
    assert_eq!(
        (
            &offer["messages"][0]["amount"],
            &offer["messages"][1]["amount"]
        ),
        (&json!("60000000"), &json!("200000000"))
    );
    assert_eq!(offer["messages"].as_array().unwrap().len(), 2);
    let id = opened(&app, &offer, 0);
    let (_, up) = call(
        &router,
        "POST",
        "/api/balance/top-up",
        &token,
        Some(json!({"id": id, "amount": 5_000_000})),
    )
    .await;
    let mine = ton::Address::parse(&wallet.address()).unwrap();
    assert_eq!(
        up["messages"][0]["address"],
        Jetton::usdt().wallet_of(&mine).friendly(false)
    );
    assert_eq!(
        offer["messages"][1]["address"],
        up["messages"][0]["address"]
    );
    let (_, balance) = call(&router, "GET", "/api/balance", &token, None).await;
    assert_eq!(
        balance["channels"][0]["fee_bps"], 0,
        "on the list of wallets without a fee"
    );
    assert_eq!(
        app.store.channels(&account(&app, &token)).unwrap()[0].asset,
        Asset::Usdt
    );
}

#[tokio::test]
async fn without_a_rate_only_usdt_opens_and_money_always_comes_back() {
    let money = Money {
        rates: Default::default(),
        ..money(&[])
    };
    let (router, app) = gateway_of(HashSet::new(), Some(money));
    let wallet = Wallet::new(3);
    let token = login(&router, &wallet).await;
    let body = |asset: &str| Some(json!({"asset": asset, "amount": 5_000_000}));
    let (status, e) = call(&router, "POST", "/api/balance/open", &token, body("gram")).await;
    assert_eq!(
        (status, &e["error"]["code"]),
        (503, &json!("gram_rate_unavailable"))
    );
    let (_, offer) = call(&router, "POST", "/api/balance/open", &token, body("usdt")).await;
    let id = opened(&app, &offer, 5_000_000);
    // New Terms: nothing goes in, everything goes out.
    app.store
        .accept_terms(&account(&app, &token), "1", now())
        .unwrap();
    let up = json!({"id": id, "amount": 5_000_000});
    assert_eq!(
        call(&router, "POST", "/api/balance/top-up", &token, Some(up))
            .await
            .0,
        409
    );
    assert_eq!(
        call(&router, "POST", "/api/balance/open", &token, body("usdt"))
            .await
            .0,
        409
    );
    assert_eq!(
        call(
            &router,
            "POST",
            "/api/balance/withdraw",
            &token,
            Some(json!({"id": id}))
        )
        .await
        .0,
        200
    );
}

// ---- where the visitor is

const OPEN: &str = "198.51.100.1";
const US: &str = "198.51.101.1";
const REFUSED: &str = "198.51.102.1";
const NOWHERE: &str = "203.0.113.1";

fn regions() -> Regions {
    let mapped = |from: &str, to: &str| {
        let n = |ip: &str| {
            ip.parse::<std::net::Ipv4Addr>()
                .unwrap()
                .to_ipv6_mapped()
                .to_bits()
        };
        format!("{:x} {:x}", n(from), n(to))
    };
    let text = format!(
        "kai-regions 1 test\n{} o\n{} n\n{} r\nend 3\n",
        mapped("198.51.100.0", "198.51.100.255"),
        mapped("198.51.101.0", "198.51.101.255"),
        mapped("198.51.102.0", "198.51.102.255"),
    );
    Regions::read(&text).unwrap()
}

#[tokio::test]
async fn a_refused_place_gets_no_service_and_always_its_money() {
    let app = app(HashSet::new(), Some(money(&[])), Some(regions()));
    let (https, ton) = (
        http::router(app.clone(), Way::Https),
        http::router(app.clone(), Way::Ton),
    );
    let wallet = Wallet::new(3);
    let sign = async |w: &Wallet| Some(w.sign(&challenge(&https).await, DOMAIN, now()));
    let real = |ip: &'static str| [("x-real-ip", ip)];

    // No new account from there, by no trick with headers or ways.
    let code = "region_not_supported";
    for (router, headers) in [
        (&https, &real(REFUSED)[..]),
        (&https, &real(NOWHERE)),
        (&https, &[]),
        (&https, &[("x-real-ip", OPEN), ("x-real-ip", OPEN)]),
        (&https, &[("x-adnl-ip", OPEN)]),
        (&https, &[("x-forwarded-for", OPEN)]),
        (&ton, &real(OPEN)),
        (&ton, &[("x-adnl-ip", OPEN)]),
    ] {
        let (status, e) = call_from(
            router,
            headers,
            "POST",
            "/api/auth/login",
            "",
            sign(&wallet).await,
        )
        .await;
        assert_eq!(
            (status, &e["error"]["code"]),
            (403, &json!(code)),
            "{headers:?}"
        );
    }

    let (status, s) = call_from(
        &https,
        &real(OPEN),
        "POST",
        "/api/auth/login",
        "",
        sign(&wallet).await,
    )
    .await;
    assert_eq!((status, &s["account"]["blocked"]), (200, &json!(null)));
    let token = s["token"].as_str().unwrap();
    let open = Some(json!({"asset": "usdt", "amount": 5_000_000}));
    let (_, offer) = call_from(
        &https,
        &real(OPEN),
        "POST",
        "/api/balance/open",
        token,
        open.clone(),
    )
    .await;
    let id = opened(&app, &offer, 5_000_000);

    for (ip, code) in [
        (US, "payments_not_supported"),
        (REFUSED, code),
        (NOWHERE, code),
    ] {
        let ip = real(ip);
        let (_, me) = call_from(&https, &ip, "GET", "/api/me", token, None).await;
        assert_eq!(me["blocked"], code);
        for (path, body) in [
            ("open", open.clone()),
            ("top-up", Some(json!({"id": id, "amount": 5_000_000}))),
        ] {
            let (status, e) = call_from(
                &https,
                &ip,
                "POST",
                &format!("/api/balance/{path}"),
                token,
                body,
            )
            .await;
            assert_eq!((status, &e["error"]["code"]), (403, &json!(code)));
        }
        assert_eq!(
            call_from(&https, &ip, "GET", "/api/chats", token, None)
                .await
                .0,
            200
        );
        // The owner can log in again, see the money and take it out.
        let (status, s) = call_from(
            &https,
            &ip,
            "POST",
            "/api/auth/login",
            "",
            sign(&wallet).await,
        )
        .await;
        let token = s["token"].as_str().unwrap();
        assert_eq!((status, &s["account"]["blocked"]), (200, &json!(code)));
        let (_, balance) = call_from(&https, &ip, "GET", "/api/balance", token, None).await;
        assert_eq!(balance["channels"][0]["deposited"], 5_000_000);
        assert_eq!(
            call_from(
                &https,
                &ip,
                "POST",
                "/api/balance/withdraw",
                token,
                Some(json!({"id": id}))
            )
            .await
            .0,
            200
        );
    }
    // A new person from the US may come in, but not pay.
    let (status, s) = call_from(
        &https,
        &real(US),
        "POST",
        "/api/auth/login",
        "",
        sign(&Wallet::new(3)).await,
    )
    .await;
    assert_eq!(
        (status, &s["account"]["blocked"]),
        (200, &json!("payments_not_supported"))
    );
}

#[tokio::test]
async fn a_referral_link_counts_once_and_before_the_first_channel() {
    let (inviter, friend, rich) = (Wallet::new(3), Wallet::new(3), Wallet::new(3));
    let (router, app) = gateway_of(HashSet::new(), Some(money(&[])));
    let (a, b, c) = (
        login(&router, &inviter).await,
        login(&router, &friend).await,
        login(&router, &rich).await,
    );
    let mine = |token: String| {
        let router = router.clone();
        async move { call(&router, "GET", "/api/referrals", &token, None).await.1 }
    };
    let first = mine(a.clone()).await;
    let code = first["code"].as_str().unwrap().to_string();
    assert!(
        code.len() == 6
            && ton::Address::parse(&inviter.address())
                .unwrap()
                .plain()
                .ends_with(&code)
    );
    assert_eq!(
        (&first["share_bps"], &first["invited"]),
        (&json!(200), &json!(0))
    );
    let large = mine(c.clone()).await;
    assert_eq!(large["share_bps"], 200);
    let come = |token: &str, code: &str| {
        let (router, token, body) = (router.clone(), token.to_string(), json!({"code": code}));
        async move { call(&router, "POST", "/api/referrals", &token, Some(body)).await }
    };
    // One's own code and unknown codes change nothing and look the same.
    assert_eq!(come(&a, &code).await, (200, json!({})));
    assert_eq!(come(&b, "zzzzzz").await, (200, json!({})));
    assert!(
        app.store.inviter(&account(&app, &a)).unwrap().is_none()
            && app.store.inviter(&account(&app, &b)).unwrap().is_none()
    );
    come(&b, &code).await;
    come(&b, large["code"].as_str().unwrap()).await;
    assert_eq!(
        app.store
            .inviter(&account(&app, &b))
            .unwrap()
            .unwrap()
            .address,
        inviter.address(),
        "the first link"
    );
    app.store.set_language(&account(&app, &a), "ru").unwrap();

    // The contract itself names the referrer, the share and the words of the payout.
    let body = json!({"asset": "usdt", "amount": 5_000_000});
    let (_, offer) = call(&router, "POST", "/api/balance/open", &b, Some(body)).await;
    let init = Cell::from_boc(offer["messages"][0]["stateInit"].as_str().unwrap()).unwrap();
    let mut s = init.read();
    s.reference();
    let mut params = s.reference().unwrap().read().reference().unwrap().read();
    params.address();
    params.maybe_address();
    params.address();
    assert_eq!((params.uint(16), params.uint(16)), (Some(1200), Some(200)));
    params.reference();
    let mut payees = params.reference().unwrap().read();
    payees.address();
    payees.address();
    assert_eq!(payees.address(), ton::Address::parse(&inviter.address()));
    assert_eq!(payees.bit(), Some(true));
    let mut words = payees.reference().unwrap().read();
    words.uint(32);
    assert_eq!(&words.bytes::<10>().unwrap(), "Рефер".as_bytes());

    // 11.20 USDT settled are 10 of cost and 0.20 for the referrer.
    let id = opened(&app, &offer, 0);
    let params = channel::params_hash(&init).unwrap();
    let state = State {
        params,
        deposited: 20_000_000,
        settled: 11_200_000,
        owed: 0,
        close_requested_at: 0,
        active: true,
    };
    app.store.observe(&id, Some(&state), now()).unwrap();
    let stats = mine(a).await;
    assert_eq!(
        (&stats["invited"], &stats["active"], &stats["paid"]),
        (&json!(1), &json!(0), &json!({"gram": 0, "usdt": 200_000}))
    );

    // Too late: this account has had a channel.
    let (_, offer) = call(
        &router,
        "POST",
        "/api/balance/open",
        &c,
        Some(json!({"asset": "usdt", "amount": 5_000_000})),
    )
    .await;
    opened(&app, &offer, 0);
    come(&c, &code).await;
    assert!(app.store.inviter(&account(&app, &c)).unwrap().is_none());
}

#[tokio::test]
async fn the_hundred_and_first_chat_is_refused() {
    use kai_gateway::store::MOST_CHATS;
    let (router, app) = gateway();
    let phone = login(&router, &Wallet::new(3)).await;
    let a = account(&app, &phone);
    for _ in 0..MOST_CHATS - 1 {
        app.store.create_chat(&a, "t", now()).unwrap();
    }
    let body = json!({"title": "last"});
    let (status, _) = call(&router, "POST", "/api/chats", &phone, Some(body.clone())).await;
    assert_eq!(status, 200);
    let (status, e) = call(&router, "POST", "/api/chats", &phone, Some(body)).await;
    assert_eq!(status, 409);
    assert_eq!(e["error"]["code"], "too_many_chats");
    // The chat made by a first message counts too.
    assert!(matches!(
        app.store.start_chat(&a, "one more", now()),
        Err(kai_gateway::store::StoreError::TooManyChats)
    ));
    assert_eq!(app.store.chats(&a).unwrap().len(), MOST_CHATS);
    // Deleting one makes room.
    let id = app.store.chats(&a).unwrap()[0].id.clone();
    app.store.delete_chat(&a, &id).unwrap();
    app.store.start_chat(&a, "now it fits", now()).unwrap();
}

#[test]
fn chats_with_no_activity_for_ninety_days_are_deleted() {
    use kai_gateway::store::CHAT_DAYS;
    let d = dir();
    let s = open(&d, 7);
    let a = enter(&s, "0:aa").account;
    let day = 86_400;
    let t = now();
    let old = s
        .start_chat(&a, "old", t - (CHAT_DAYS + 1) * day)
        .unwrap()
        .0;
    let edge = s
        .start_chat(&a, "edge", t - (CHAT_DAYS - 1) * day)
        .unwrap()
        .0;
    // A new message keeps an old chat alive.
    let kept = s
        .start_chat(&a, "kept", t - (CHAT_DAYS + 5) * day)
        .unwrap()
        .0;
    s.add_message(&a, &kept.id, Role::Assistant, "hi", t)
        .unwrap();
    assert_eq!(s.expire_chats(t).unwrap(), 1);
    let left: Vec<_> = s.chats(&a).unwrap().into_iter().map(|c| c.id).collect();
    assert!(!left.contains(&old.id) && left.contains(&edge.id) && left.contains(&kept.id));
    assert!(s.messages(&a, &old.id).is_err());
    assert_eq!(s.expire_chats(t).unwrap(), 0);
}

#[test]
fn expiry_works_in_small_batches() {
    use kai_gateway::store::{CHAT_DAYS, EXPIRE_BATCH};
    let d = dir();
    let s = open(&d, 7);
    let t = now();
    let long_ago = t - (CHAT_DAYS + 1) * 86_400;
    for n in 0..3 {
        let a = enter(&s, &format!("0:b{n}")).account;
        for _ in 0..EXPIRE_BATCH.div_ceil(3) {
            s.create_chat(&a, "t", long_ago).unwrap();
        }
    }
    let total = 3 * EXPIRE_BATCH.div_ceil(3);
    assert_eq!(s.expire_chats(t).unwrap(), EXPIRE_BATCH);
    assert_eq!(s.expire_chats(t).unwrap(), total - EXPIRE_BATCH);
}
