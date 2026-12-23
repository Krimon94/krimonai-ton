//! Attack review, round 2 (2026-12-23): money and chain budget. `confirmed_` tests pass while
//! the weakness exists. Report: docs/attack-review-gateway-2.md.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use axum::{Router, body::Body, http::Request, routing::get};
use ed25519_dalek::SigningKey;
use http_body_util::BodyExt;
use kai_gateway::{
    access::Way,
    asset::{Asset, ONE_USD},
    balance::Money,
    channel::Jetton,
    http::{self, App},
    ledger::Offer,
    now,
    pricing::Fee,
    proof, random,
    store::Store,
    ton,
    vault::Vault,
};
use tower::ServiceExt;

const T: u64 = 1_800_000_000;

fn store() -> Store {
    Store::open(&PathBuf::from(":memory:"), Vault::new(&[7; 32])).unwrap()
}

fn login(s: &Store, address: &str) -> kai_gateway::store::Account {
    s.log_in(
        address,
        (&hex::encode(random::<8>()), T + 600),
        None,
        "1",
        false,
        T,
    )
    .unwrap()
    .account
}

fn offer(s: &Store, a: &kai_gateway::store::Account, asset: Asset) {
    let address = hex::encode(random::<32>());
    let session = SigningKey::from_bytes(&random());
    s.offer(
        a,
        &Offer {
            address: &address,
            asset,
            fee: Fee::Standard,
            max_deposit: 100_000_000,
            params: [5; 32],
            session: &session,
            referrer: None,
            valid_until: T + 600,
        },
        T,
    )
    .unwrap();
}

/// Free wallets make free accounts; each may hold one live offer per coin. Every offer is looked
/// up on the chain in every round until it is "gone" (valid_until + 15 min), one TON Center call
/// per 64 channels, paced at 150 ms with a key and 1.1 s without.
#[test]
fn confirmed_free_accounts_grow_the_chain_watch_list_without_a_bound() {
    let s = store();
    for n in 0..300u32 {
        let a = login(&s, &format!("0:{:064x}", n + 1));
        offer(&s, &a, Asset::Gram);
        offer(&s, &a, Asset::Usdt);
    }
    let watched = s.channels_to_watch().unwrap().len();
    assert_eq!(
        watched, 600,
        "no global cap, no per-address cap, nothing paid yet"
    );
    // 600 channels = 10 calls a round; 10 000 offers (one IP, 25 minutes) = 157 calls = 24 s
    // with a key and 172 s without, before any settlement or withdrawal is sent.
}

/// One account keeps at most one live offer per coin, so two in all; a third one is refused.
#[test]
fn an_account_holds_at_most_two_live_offers() {
    let s = store();
    let a = login(&s, &format!("0:{}", "5".repeat(64)));
    offer(&s, &a, Asset::Gram);
    offer(&s, &a, Asset::Usdt);
    let again = |asset| {
        let address = hex::encode(random::<32>());
        let session = SigningKey::from_bytes(&random());
        s.offer(
            &a,
            &Offer {
                address: &address,
                asset,
                fee: Fee::Standard,
                max_deposit: 1,
                params: [5; 32],
                session: &session,
                referrer: None,
                valid_until: T + 600,
            },
            T,
        )
    };
    assert!(again(Asset::Gram).is_err());
    assert!(again(Asset::Usdt).is_err());
    // After they ran out, the account may offer again.
    let later = T + 601;
    let address = hex::encode(random::<32>());
    let session = SigningKey::from_bytes(&random());
    s.offer(
        &a,
        &Offer {
            address: &address,
            asset: Asset::Gram,
            fee: Fee::Standard,
            max_deposit: 1,
            params: [5; 32],
            session: &session,
            referrer: None,
            valid_until: later + 600,
        },
        later,
    )
    .unwrap();
}

/// One place may open only so many balances in an hour; unknown places share a larger count,
/// and a new hour starts again.
#[test]
fn one_place_cannot_make_many_offers_in_an_hour() {
    let limits = kai_gateway::access::Limits::default();
    let ip: Option<std::net::IpAddr> = Some("203.0.113.5".parse().unwrap());
    let other: Option<std::net::IpAddr> = Some("203.0.113.99".parse().unwrap());
    for n in 0..10 {
        assert!(limits.allow_hourly("offer", ip, 10, 200, T + n), "{n}");
    }
    assert!(!limits.allow_hourly("offer", ip, 10, 200, T + 11));
    assert!(limits.allow_hourly("offer", other, 10, 200, T + 12));
    for _ in 0..200 {
        assert!(limits.allow_hourly("offer", None, 10, 200, T + 13));
    }
    assert!(!limits.allow_hourly("offer", None, 10, 200, T + 14));
    assert!(limits.allow_hourly("offer", ip, 10, 200, T + 3600));
}

/// Own code and unknown codes change nothing.
#[test]
fn a_code_names_nobody_who_does_not_exist_and_is_never_a_self_invitation() {
    let s = store();
    let a = login(&s, &format!("0:{}", "3".repeat(64)));
    let own = s.referral_code(&a).unwrap();
    s.invited_by(&a, &own).unwrap();
    s.invited_by(&a, "000000").unwrap();
    assert!(s.inviter(&a).unwrap().is_none());
}

// ---- TON Center budget

async fn count_site() -> (String, Arc<AtomicUsize>) {
    let n = Arc::new(AtomicUsize::new(0));
    let seen = n.clone();
    let router = Router::new().fallback(get(move || {
        let seen = seen.clone();
        async move {
            seen.fetch_add(1, Ordering::SeqCst);
            axum::Json(serde_json::json!({"records": []}))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, n)
}

/// Every new wallet that opens its profile costs one TON DNS question to the same TON Center
/// key that the settlement worker uses; the cache is per address, so new addresses never hit it.
#[tokio::test]
async fn new_wallets_cannot_use_up_the_shared_chain_budget() {
    let (url, calls) = count_site().await;
    let operator = kai_gateway::wallet::Wallet::new(SigningKey::from_bytes(&[3; 32]), false);
    let chain =
        kai_gateway::chain::Chain::new(&url, None, std::time::Duration::from_secs(1), operator)
            .unwrap();
    let rates = kai_gateway::rate::Rates::default();
    rates.set(0, ONE_USD / 2, now());
    let wallet = kai_gateway::wallet::Wallet::new(SigningKey::from_bytes(&[3; 32]), false);
    let money = Money {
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
        exempt: Default::default(),
        rates: Arc::new(rates),
        testnet: false,
        close_timeout: kai_gateway::channel::CLOSE_TIMEOUT,
        lookup: Some(chain.lookup()),
    };
    let app = Arc::new(App {
        store: Store::open(&PathBuf::from(":memory:"), Vault::new(&[7; 32])).unwrap(),
        domains: vec!["site.example".into()],
        network: proof::MAINNET,
        terms: "2".into(),
        listed: Default::default(),
        regions: None,
        countries: None,
        limits: Default::default(),
        source: None,
        money: Some(money),
        origins: Default::default(),
        site: vec![],
        busy: Default::default(),
        seats: Default::default(),
    });
    let router = http::router(app.clone(), Way::Https);
    for n in 0..80u8 {
        let (c, e) = app.store.vault().challenge(now());
        let token = app
            .store
            .log_in(
                &format!("0:{:064x}", n as u64 + 1),
                (&c, e),
                None,
                "2",
                false,
                now(),
            )
            .unwrap()
            .token;
        let r = Request::builder()
            .uri("/api/me")
            .header("authorization", format!("Bearer {token}"))
            .header("x-real-ip", "203.0.113.9")
            .body(Body::empty())
            .unwrap();
        let a = router.clone().oneshot(r).await.unwrap();
        assert_eq!(a.status(), 200);
        a.into_body().collect().await.unwrap();
    }
    // Fixed (finding 2): one shared budget (burst 50, 5 a second) for every visitor question.
    let asked = calls.load(Ordering::SeqCst);
    assert!(
        (45..=60).contains(&asked),
        "{asked} questions for 80 wallets"
    );
}
