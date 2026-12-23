//! Attack review, round 2 (2026-12-23): the HTTP door. Everything here runs offline against
//! the router. Names starting `confirmed_` pin a weakness that is real today (the test passes
//! while it exists and must be turned around when it is fixed); the others pin that an attack
//! fails. Report: docs/attack-review-gateway-2.md.

use std::{path::PathBuf, sync::Arc};

use axum::{Router, body::Body, http::Request};
use ed25519_dalek::SigningKey;
use http_body_util::BodyExt;
use kai_gateway::{
    access::Way,
    asset::ONE_USD,
    balance::Money,
    channel::Jetton,
    http::{self, App},
    now, proof,
    regions::Regions,
    store::Store,
    ton,
    vault::Vault,
};
use serde_json::{Value, json};
use tower::ServiceExt;

const TERMS: &str = "2";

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

fn money() -> Money {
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
        exempt: Default::default(),
        rates: Arc::new(rates),
        testnet: false,
        close_timeout: kai_gateway::channel::CLOSE_TIMEOUT,
        lookup: None,
    }
}

fn app(regions: Option<Regions>) -> Arc<App> {
    let store = Store::open(&PathBuf::from(":memory:"), Vault::new(&[7; 32])).unwrap();
    Arc::new(App {
        store,
        domains: vec!["site.example".into()],
        network: proof::MAINNET,
        terms: TERMS.into(),
        listed: Default::default(),
        regions,
        countries: None,
        limits: Default::default(),
        source: None,
        money: Some(money()),
        origins: Default::default(),
        site: vec![],
        busy: Default::default(),
        seats: Default::default(),
    })
}

/// A live session of a made-up wallet, without the wallet's signature (that is the login's own
/// test); `byte` makes the address.
fn session(app: &App, byte: u8) -> String {
    let (c, expires) = app.store.vault().challenge(now());
    let address = format!("0:{}", hex::encode([byte; 32]));
    app.store
        .log_in(&address, (&c, expires), None, TERMS, false, now())
        .unwrap()
        .token
}

/// Status and the raw body: rejections of the framework are not JSON.
async fn raw(
    router: &Router,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    token: &str,
    body: Option<Vec<u8>>,
) -> (u16, String) {
    let mut r = Request::builder().method(method).uri(path);
    for (n, v) in headers {
        r = r.header(*n, *v);
    }
    if !token.is_empty() {
        r = r.header("authorization", format!("Bearer {token}"));
    }
    let body = match body {
        Some(b) => {
            r = r.header("content-type", "application/json");
            Body::from(b)
        }
        None => Body::empty(),
    };
    let answer = router.clone().oneshot(r.body(body).unwrap()).await.unwrap();
    let status = answer.status().as_u16();
    let bytes = answer.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn code(answer: &(u16, String)) -> String {
    serde_json::from_str::<Value>(&answer.1)
        .ok()
        .and_then(|v| v["error"]["code"].as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("(not our json: {})", answer.1))
}

// ---- who the visitor is

/// Only the header of the way counts; others that proxies and CDNs use are never read.
#[tokio::test]
async fn other_address_headers_decide_nothing() {
    let app = app(Some(regions()));
    let https = http::router(app.clone(), Way::Https);
    let ton = http::router(app.clone(), Way::Ton);
    let token = session(&app, 1);
    let place = async |router: &Router, headers: &[(&str, &str)]| {
        let (status, body) = raw(router, "GET", "/api/me", headers, &token, None).await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<Value>(&body).unwrap()["blocked"].clone()
    };
    let open = "198.51.100.7";
    let refused = "198.51.102.9";
    for friend in [
        "x-forwarded-for",
        "forwarded",
        "x-client-ip",
        "cf-connecting-ip",
        "true-client-ip",
        "x-originating-ip",
        "x-adnl-ip",
        "x-real-client-ip",
    ] {
        let v = if friend == "forwarded" {
            format!("for={open}")
        } else {
            open.to_string()
        };
        let got = place(&https, &[("x-real-ip", refused), (friend, &v)]).await;
        assert_eq!(got, json!("region_not_supported"), "{friend}");
        let got = place(&https, &[(friend, &v)]).await;
        assert_eq!(got, json!("region_not_supported"), "{friend} alone");
    }
    // The .ton way never believes X-Real-Ip.
    assert_eq!(
        place(&ton, &[("x-real-ip", open)]).await,
        json!("region_not_supported")
    );
    // Odd spellings are unknown, so refused, never open.
    for odd in [
        "198.051.100.7",
        "198.51.100.7, 198.51.100.8",
        "0xc6336407",
        "3325256711",
        "198.51.100.7%eth0",
        "[::ffff:198.51.100.7]",
        "::198.51.100.7",
        "",
    ] {
        let got = place(&https, &[("x-real-ip", odd)]).await;
        assert_eq!(got, json!("region_not_supported"), "{odd:?}");
    }
    // A mapped address is the same address.
    assert_eq!(
        place(&https, &[("x-real-ip", "::ffff:198.51.100.7")]).await,
        Value::Null
    );
    assert_eq!(
        place(&https, &[("x-real-ip", "::ffff:198.51.102.9")]).await,
        json!("region_not_supported")
    );
}

/// What the deployed nginx does for krimonai.ton (deploy/server/install.sh, kai-open.conf): it
/// blanks X-Adnl-Ip and sets X-Real-Ip to its own `$remote_addr`. If the TON reverse proxy sits
/// on the same machine, that is 127.0.0.1 for every visitor of the .ton name.
#[tokio::test]
async fn confirmed_every_visitor_behind_one_address_shares_one_budget() {
    let app = app(Some(regions()));
    let https = http::router(app.clone(), Way::Https);
    let token = session(&app, 2);
    // 1. A loopback visitor is "unknown": it cannot pay (or, if the table has a range for
    //    127.0.0.0/8, the country rule judges our own server and not the person).
    let me = raw(
        &https,
        "GET",
        "/api/me",
        &[("x-real-ip", "127.0.0.1")],
        &token,
        None,
    )
    .await;
    assert!(me.1.contains("region_not_supported"), "{}", me.1);
    // 2. Whatever address nginx shows, all people behind it count as one: 600 requests a
    //    minute for all of them.
    let mut refused = 0;
    for _ in 0..1300 {
        let a = raw(
            &https,
            "GET",
            "/api/terms",
            &[("x-real-ip", "203.0.113.5")],
            "",
            None,
        )
        .await;
        if a.0 == 429 {
            refused += 1;
        }
    }
    assert!(refused >= 100, "{refused} refused");
    let other = raw(
        &https,
        "GET",
        "/api/terms",
        &[("x-real-ip", "203.0.113.6")],
        "",
        None,
    )
    .await;
    assert_eq!(other.0, 200);
}

// ---- no admin pages

#[tokio::test]
async fn there_are_no_admin_pages() {
    let app = app(None);
    let boss = format!("0:{}", hex::encode([9u8; 32]));
    let router = http::router(app.clone(), Way::Https);
    let stranger = session(&app, 3);
    let nowhere = raw(&router, "GET", "/api/nowhere", &[], "", None).await;
    let paths = [
        "/api/admin/overview",
        "/api/admin/overview/",
        "/api/admin/partners",
        "/api/admin/partners/1",
        "/api/admin/log",
        "/api/admin/%2e%2e/me",
        "/API/admin/overview",
        "/api/admin/overview?admin=1&address=0:0909",
    ];
    let header_sets: [Vec<(&str, &str)>; 4] = [
        vec![],
        vec![("x-real-ip", "127.0.0.1"), ("x-forwarded-for", "127.0.0.1")],
        vec![("x-admin", "true"), ("x-forwarded-user", &boss)],
        vec![("host", "localhost"), ("x-forwarded-host", "localhost")],
    ];
    for path in paths {
        for method in ["GET", "POST", "PATCH", "DELETE", "PUT", "HEAD", "OPTIONS"] {
            for headers in &header_sets {
                let got = raw(
                    &router,
                    method,
                    path,
                    headers,
                    &stranger,
                    Some(b"{}".to_vec()),
                )
                .await;
                assert!(
                    matches!(got.0, 404 | 405 | 204),
                    "{method} {path} {headers:?}: {} {}",
                    got.0,
                    got.1
                );
                if method == "GET" && path == "/api/admin/overview" {
                    assert_eq!(got, nowhere, "must look like any missing page");
                }
            }
        }
    }
    let me = raw(&router, "GET", "/api/me", &[], &stranger, None).await;
    assert!(!me.1.contains("\"admin\""));
}

// ---- keys

#[tokio::test]
async fn a_key_and_a_session_are_two_different_things() {
    let app = app(None);
    let router = http::router(app.clone(), Way::Https);
    let token = session(&app, 4);
    let made = raw(
        &router,
        "POST",
        "/api/keys",
        &[],
        &token,
        Some(br#"{"name":"t"}"#.to_vec()),
    )
    .await;
    assert_eq!(made.0, 200, "{}", made.1);
    let made: Value = serde_json::from_str(&made.1).unwrap();
    let key = made["key"].as_str().unwrap().to_owned();
    for path in [
        "/api/me",
        "/api/keys",
        "/api/chats",
        "/api/receipts",
        "/api/balance",
    ] {
        let got = raw(&router, "GET", path, &[], &key, None).await;
        assert_eq!((got.0, code(&got)), (401, "session_ended".into()), "{path}");
    }
    let got = raw(&router, "GET", "/v1/balance", &[], &token, None).await;
    assert_eq!((got.0, code(&got)), (401, "wrong_key_type".into()));
    // Revoked, wrong and nonsense keys of the right shape look alike.
    let id = made["id"].as_str().unwrap();
    let gone = raw(
        &router,
        "DELETE",
        &format!("/api/keys/{id}"),
        &[],
        &token,
        None,
    )
    .await;
    assert_eq!(gone.0, 200);
    let shapes = [
        key.clone(),
        format!("sk-kai-{}", "0".repeat(64)),
        format!("sk-kai-{}", "z".repeat(5000)),
        "sk-kai-".to_string(),
        format!(
            "sk-kai-{}",
            key.trim_start_matches("sk-kai-").to_uppercase()
        ),
    ];
    let first = raw(&router, "GET", "/v1/balance", &[], &shapes[1], None).await;
    for s in &shapes {
        let got = raw(&router, "GET", "/v1/balance", &[], s, None).await;
        assert_eq!(got, first, "{}", &s[..s.len().min(20)]);
    }
    let list = raw(&router, "GET", "/api/keys", &[], &token, None).await;
    assert!(!list.1.contains("sk-kai-"), "{}", list.1);
}

/// A key is not only a pen for the owner's money: it also changes the account (the coin that
/// pays first). Low, but a key is meant to be less than a session.
#[tokio::test]
async fn confirmed_a_key_can_change_the_account_setting_of_the_coin() {
    let app = app(None);
    let router = http::router(app.clone(), Way::Https);
    let token = session(&app, 5);
    let made = raw(
        &router,
        "POST",
        "/api/keys",
        &[],
        &token,
        Some(br#"{"name":"t"}"#.to_vec()),
    )
    .await;
    let key = serde_json::from_str::<Value>(&made.1).unwrap()["key"]
        .as_str()
        .unwrap()
        .to_owned();
    let got = raw(
        &router,
        "PATCH",
        "/v1/balance",
        &[],
        &key,
        Some(br#"{"asset":"gram"}"#.to_vec()),
    )
    .await;
    assert_eq!(got.0, 200, "{}", got.1);
    let account = app.store.session(&token, now()).unwrap().unwrap();
    assert!(account.pays_with.is_some());
}

/// Logging out everywhere leaves the keys: a thief of a session who made a key keeps it.
#[tokio::test]
async fn confirmed_logout_everywhere_leaves_the_keys_alive() {
    let app = app(None);
    let router = http::router(app.clone(), Way::Https);
    let token = session(&app, 10);
    let made = raw(
        &router,
        "POST",
        "/api/keys",
        &[],
        &token,
        Some(br#"{"name":"thief"}"#.to_vec()),
    )
    .await;
    let key = serde_json::from_str::<Value>(&made.1).unwrap()["key"]
        .as_str()
        .unwrap()
        .to_owned();
    let out = raw(
        &router,
        "POST",
        "/api/auth/logout-everywhere",
        &[],
        &token,
        None,
    )
    .await;
    assert_eq!(out.0, 200);
    assert_eq!(
        raw(&router, "GET", "/api/me", &[], &token, None).await.0,
        401
    );
    // The key still works.
    let got = raw(&router, "GET", "/v1/models", &[], &key, None).await;
    assert_eq!(
        got.0, 503,
        "no model source in this test, but the key was accepted: {}",
        got.1
    );
}

// ---- what the framework says by itself

/// The framework's own rejections must not show types, paths or parser positions. Prints what it
/// found, for the report.
#[tokio::test]
async fn a_bad_number_in_a_path_gets_our_json_shape() {
    let app = app(None);
    let router = http::router(app.clone(), Way::Https);
    let token = session(&app, 6);
    let big = vec![b'a'; 70 * 1024];
    let cases: Vec<(&str, &str, Option<Vec<u8>>)> = vec![
        ("DELETE", "/api/auth/logins/abc", None),
        ("DELETE", "/api/auth/logins/99999999999999999999999", None),
        ("GET", "/api/chats/x/messages?before[]=1&before=2", None),
        ("GET", "/api/receipts?before=%00%ff", None),
        ("POST", "/api/chats", Some(b"{\"title\": 5}".to_vec())),
        ("POST", "/api/chats", Some(b"{".to_vec())),
        ("POST", "/api/chats", Some(vec![0xff, 0xfe, 0x00])),
        ("POST", "/api/chats", Some(big.clone())),
        ("POST", "/api/auth/login", Some(big.clone())),
        ("POST", "/api/auth/login", Some(b"[]".to_vec())),
        (
            "POST",
            "/api/auth/login",
            Some(format!("{}1{}", "[".repeat(5000), "]".repeat(5000)).into_bytes()),
        ),
        ("POST", "/api/chat", Some(b"{\"model\":1}".to_vec())),
        (
            "POST",
            "/api/balance/open",
            Some(b"{\"asset\":\"btc\",\"amount\":-1}".to_vec()),
        ),
        (
            "POST",
            "/api/balance/open",
            Some(b"{\"asset\":\"gram\",\"amount\":1e99}".to_vec()),
        ),
        ("PATCH", "/api/me", Some(b"{\"language\":null}".to_vec())),
    ];
    let bad = [
        "i64",
        "u64",
        "serde",
        "axum",
        "hyper",
        "tokio",
        "rusqlite",
        "sqlite",
        "panicked",
        ".rs:",
        "/users/",
        "/home/",
        "/var/",
        "127.0.0.1",
        "localhost",
        "line 1 column",
        "upstream",
        "gateway.db",
    ];
    let mut seen = vec![];
    let mut leaks = vec![];
    for (method, path, body) in cases {
        let got = raw(&router, method, path, &[], &token, body).await;
        assert!(got.0 < 500, "{method} {path}: {} {}", got.0, got.1);
        seen.push(format!(
            "{method} {path} -> {} {}",
            got.0,
            got.1.chars().take(120).collect::<String>()
        ));
        for word in bad {
            if got.1.to_lowercase().contains(word) {
                leaks.push(format!("{method} {path} shows `{word}`: {}", got.1));
            }
        }
    }
    eprintln!("{}", seen.join("\n"));
    // Fixed (finding 4): a bad number in a path gets our own JSON error, not axum's text.
    assert!(leaks.is_empty(), "{}", leaks.join("\n"));
    for path in [
        "/api/auth/logins/abc",
        "/api/auth/logins/99999999999999999999999",
    ] {
        let got = raw(&router, "DELETE", path, &[], &token, None).await;
        assert_eq!(got.0, 404, "{}", got.1);
        let body: Value = serde_json::from_str(&got.1).unwrap();
        assert_eq!(body["error"]["code"], "not_found", "{}", got.1);
    }
}

/// Ids and paths are only data.
#[tokio::test]
async fn odd_ids_are_not_found_and_never_an_error_of_ours() {
    let app = app(None);
    let router = http::router(app.clone(), Way::Https);
    let token = session(&app, 7);
    let chat = raw(
        &router,
        "POST",
        "/api/chats",
        &[],
        &token,
        Some(br#"{"title":"mine"}"#.to_vec()),
    )
    .await;
    assert_eq!(chat.0, 200, "{}", chat.1);
    let long = "x".repeat(8000);
    let ids = [
        "' OR 1=1 --",
        "1; DROP TABLE chats;--",
        "../../etc/passwd",
        "\0",
        "\u{202e}",
        "\u{1F4A9}",
        &long,
        "*",
        "%",
    ];
    for id in ids {
        let enc: String = id
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();
        for (m, p) in [
            ("PATCH", format!("/api/chats/{enc}")),
            ("DELETE", format!("/api/chats/{enc}")),
            ("GET", format!("/api/chats/{enc}/messages")),
            (
                "GET",
                format!("/api/chats/{}/messages?before={enc}", "0".repeat(32)),
            ),
            ("GET", format!("/api/receipts/{enc}")),
            ("PATCH", format!("/api/keys/{enc}")),
            ("DELETE", format!("/api/keys/{enc}")),
        ] {
            let got = raw(
                &router,
                m,
                &p,
                &[],
                &token,
                Some(br#"{"title":"x","name":"x"}"#.to_vec()),
            )
            .await;
            assert!(
                matches!(got.0, 400 | 404 | 414),
                "{m} {}: {} {}",
                &p[..p.len().min(60)],
                got.0,
                got.1
            );
        }
    }
    let list = raw(&router, "GET", "/api/chats", &[], &token, None).await;
    assert!(list.1.contains("mine"), "{}", list.1);
}

/// The body limit of the small routes and of the long ones.
#[tokio::test]
async fn bodies_have_limits_on_every_route() {
    let app = app(None);
    let router = http::router(app.clone(), Way::Https);
    let token = session(&app, 8);
    let five = vec![b' '; 5 << 20];
    for path in [
        "/api/chats",
        "/api/images",
        "/api/keys",
        "/api/auth/login",
        "/api/referrals",
    ] {
        let got = raw(
            &router,
            "POST",
            path,
            &[],
            &token,
            Some(vec![b' '; 65 * 1024]),
        )
        .await;
        assert_eq!(got.0, 413, "{path} {}", got.1);
    }
    for path in ["/api/chat", "/api/estimate"] {
        let got = raw(&router, "POST", path, &[], &token, Some(five.clone())).await;
        assert_eq!(got.0, 413, "{path} {}", got.1);
    }
    let made = raw(
        &router,
        "POST",
        "/api/keys",
        &[],
        &token,
        Some(br#"{"name":"t"}"#.to_vec()),
    )
    .await;
    let key = serde_json::from_str::<Value>(&made.1).unwrap()["key"]
        .as_str()
        .unwrap()
        .to_owned();
    let got = raw(
        &router,
        "POST",
        "/v1/chat/completions",
        &[],
        &key,
        Some(five.clone()),
    )
    .await;
    assert_eq!(got.0, 413, "{}", got.1);
    let got = raw(
        &router,
        "POST",
        "/v1/images/generations",
        &[],
        &key,
        Some(vec![b' '; 65 * 1024]),
    )
    .await;
    assert_eq!(got.0, 413, "{}", got.1);
}
