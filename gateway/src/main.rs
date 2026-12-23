use std::{collections::HashSet, env, path::PathBuf, process::exit, sync::Arc, time::Duration};

use kai_gateway::{
    access::{self, Seats, Way},
    balance::Money,
    cell::Cell,
    chain::{self, Chain},
    channel::{self, Jetton},
    http,
    models::Models,
    pricing::MAX_OVERHEAD,
    proof,
    rate::Rates,
    regions::Regions,
    screen::{self, Screen},
    store::Store,
    ton::Address,
    upstream::{Source, Upstream},
    vault::{Vault, read_secret},
    wallet::{Wallet, key_from_words},
    web,
};

const USAGE: &str = "kai-gateway         serves
kai-gateway check   whether KAI_DB (a copy, it may be changed) and KAI_MASTER_KEY_FILE belong together
environment:
  KAI_DB               database file
  KAI_MASTER_KEY_FILE  64 hex characters, readable by the owner only
  KAI_DOMAINS          site domains a wallet may sign for, comma separated
  KAI_TERMS            current version of the Terms
  KAI_LISTED_WALLETS   file with wallets from sanctions lists, one per line (optional)
  KAI_NETWORK          mainnet (default) or testnet
  KAI_REGIONS          table of regions, see examples/regions.rs (optional on testnet only)
  KAI_COUNTRIES        table of countries, see examples/countries.rs: closed models answer only with it (optional)
  KAI_ORIGINS          pages that may call from a browser, comma separated, such as tonsite://site.ton (optional)
  KAI_SITE             addresses of the site for links in the API, comma separated, such as tonsite://site.ton/ (optional)
  KAI_LISTEN           for the .ton proxy, default 127.0.0.1:8080; it sets the header X-Adnl-Ip
  KAI_LISTEN_HTTPS     for the https proxy, default 127.0.0.1:8081; it must overwrite the header X-Real-Ip
  KAI_MAX_ANSWERS      answers at the same time, default 500; whoever comes then is asked to wait (optional)
  KAI_MAX_ANSWERS_EACH answers at the same time for one account, default 50 (optional)
for paid requests, all four or none:
  KAI_UPSTREAM_URL       address of the model source, before /chat/completions
  KAI_UPSTREAM_KEY_FILE  its key, readable by the owner only
  KAI_UPSTREAM_KEY_FILE_CLOSED  another key for the closed models only, same rules (optional)
  KAI_SCREEN_MODEL       its model for the check before sending (default openai/gpt-oss-20b)
  KAI_MODELS             model list, see models.example.json
  KAI_OVERHEAD_BPS       our chain and swap costs as a share of the model's cost, 100 = 1%
  KAI_SOURCE_STATE       file of the private duty process: what we have at the source (optional)
for payments, the first three or none:
  KAI_OPERATOR_FILE      24 words of the operator wallet (v5r1), readable by the owner only
  KAI_OPS_WALLET         raw address (0:...) that gets the cost of the models
  KAI_TREASURY           raw address that gets the fee of all channels, GRAM and USDT
  KAI_FEE_EXEMPT         file with wallets that pay no fee, one per line (optional)
  KAI_CHAIN_KEY_FILE     TON Center key, readable by the owner only (optional, then one question a second)
  KAI_CHAIN_URL          another address of the TON Center API (optional)
  KAI_TEST_JETTON        testnet only: raw address of the jetton that plays USDT
  KAI_TEST_JETTON_CODE   testnet only: file with its wallet code, BoC in base64
  KAI_TEST_CLOSE_TIMEOUT testnet only: seconds to wait when closing without the service, instead of 24 hours (optional)";

fn need(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| fail(&format!("{name} is not set\n{USAGE}")))
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    exit(1)
}

/// Browsers send exactly this: a scheme, a host, no path.
fn origins(list: &str) -> HashSet<String> {
    let clean = |o: &str| {
        let host = o
            .split_once("://")
            .map(|(scheme, host)| !scheme.is_empty() && !host.is_empty() && !host.contains('/'));
        host == Some(true) && o.chars().all(|c| c.is_ascii_graphic() && c != '*')
    };
    list.split(',')
        .map(|o| o.trim().to_lowercase())
        .filter(|o| !o.is_empty())
        .map(|o| {
            if clean(&o) {
                o
            } else {
                fail("KAI_ORIGINS: expected addresses such as tonsite://site.ton, without a path")
            }
        })
        .collect()
}

fn source() -> Option<Source> {
    let names = [
        "KAI_UPSTREAM_URL",
        "KAI_UPSTREAM_KEY_FILE",
        "KAI_MODELS",
        "KAI_OVERHEAD_BPS",
    ];
    if names.iter().all(|n| env::var_os(n).is_none()) {
        eprintln!("KAI_UPSTREAM_URL is not set: no paid requests");
        return None;
    }
    let [url, key, models, overhead] = names.map(need);
    let key = read_secret(&PathBuf::from(key))
        .unwrap_or_else(|e| fail(&format!("KAI_UPSTREAM_KEY_FILE: {e}")));
    let mut upstream = Upstream::new(&url, &key, Default::default())
        .unwrap_or_else(|e| fail(&format!("KAI_UPSTREAM_URL: {e}")));
    // The check before sending, keep-warm and the open models keep the main key.
    if let Some(file) = env::var_os("KAI_UPSTREAM_KEY_FILE_CLOSED") {
        let closed = read_secret(&PathBuf::from(file))
            .unwrap_or_else(|e| fail(&format!("KAI_UPSTREAM_KEY_FILE_CLOSED: {e}")));
        upstream = upstream
            .with_closed_key(&closed)
            .unwrap_or_else(|e| fail(&format!("KAI_UPSTREAM_KEY_FILE_CLOSED: {e}")));
    }
    let models = std::fs::read_to_string(models)
        .map_err(|e| e.to_string())
        .and_then(|text| Models::parse(&text))
        .unwrap_or_else(|e| fail(&format!("KAI_MODELS: {e}")));
    let overhead = overhead
        .parse()
        .ok()
        .filter(|o| *o <= MAX_OVERHEAD)
        .unwrap_or_else(|| {
            fail(&format!(
                "KAI_OVERHEAD_BPS: a whole number from 0 to {MAX_OVERHEAD}"
            ))
        });
    let state = env::var_os("KAI_SOURCE_STATE").map(PathBuf::from);
    // The check before sending is never off where people pay (Terms 6).
    let model = env::var("KAI_SCREEN_MODEL").unwrap_or_else(|_| screen::MODEL.into());
    let screen = Screen::new(&url, &key, &model, Duration::from_secs(screen::WAIT))
        .unwrap_or_else(|e| fail(&format!("KAI_SCREEN_MODEL: {e}")));
    Some(Source {
        models,
        upstream,
        overhead,
        state,
        screen: Some(screen),
    })
}

fn wallets(name: &str) -> Option<HashSet<String>> {
    let path = env::var(name).ok()?;
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string());
    Some(
        text.and_then(|t| access::wallet_list(&t))
            .unwrap_or_else(|e| fail(&format!("{path}: {e}"))),
    )
}

fn address(name: &str) -> Address {
    Address::parse(&need(name)).unwrap_or_else(|| {
        fail(&format!(
            "{name}: expected a raw address, 0: and 64 hex characters"
        ))
    })
}

/// The process must be allowed enough connections for them, or it breaks under load.
fn seats() -> Seats {
    let number = |name: &str, usual: usize| match env::var(name) {
        Err(_) => usual,
        Ok(n) => n
            .parse()
            .ok()
            .filter(|n| (1..=Seats::MOST).contains(n))
            .unwrap_or_else(|| fail(&format!("{name}: a whole number from 1 to {}", Seats::MOST))),
    };
    let (seats, each) = (
        number("KAI_MAX_ANSWERS", Seats::USUAL),
        number("KAI_MAX_ANSWERS_EACH", Seats::EACH),
    );
    let (needed, limits) = (
        access::files_for(seats),
        std::fs::read_to_string("/proc/self/limits").unwrap_or_default(),
    );
    if let Some(allowed) = access::files_allowed(&limits).filter(|allowed| *allowed < needed) {
        fail(&format!(
            "{seats} answers at once need {needed} open files, this process may have {allowed}: LimitNOFILE in systemd"
        ));
    }
    Seats::new(seats, each)
}

/// People are promised 24 hours, so nothing but a test may change it.
fn close_timeout(testnet: bool) -> u32 {
    let Ok(wish) = env::var("KAI_TEST_CLOSE_TIMEOUT") else {
        return channel::CLOSE_TIMEOUT;
    };
    if !testnet {
        fail("KAI_TEST_CLOSE_TIMEOUT is for testnet only");
    }
    let seconds = wish
        .parse()
        .ok()
        .filter(|s| (300..=channel::CLOSE_TIMEOUT).contains(s));
    let seconds =
        seconds.unwrap_or_else(|| fail("KAI_TEST_CLOSE_TIMEOUT: seconds, from 300 to 86400"));
    eprintln!("TEST: closing without the service takes {seconds} seconds, not 24 hours");
    seconds
}

fn payments(testnet: bool) -> Option<(Money, Chain)> {
    if ["KAI_OPERATOR_FILE", "KAI_OPS_WALLET", "KAI_TREASURY"]
        .iter()
        .all(|n| env::var_os(n).is_none())
    {
        eprintln!("KAI_OPERATOR_FILE is not set: no payments");
        return None;
    }
    let key = read_secret(&PathBuf::from(need("KAI_OPERATOR_FILE")))
        .and_then(|words| Ok(key_from_words(&words)?))
        .unwrap_or_else(|e| fail(&format!("KAI_OPERATOR_FILE: {e}")));
    let usdt = if testnet {
        let code = std::fs::read_to_string(need("KAI_TEST_JETTON_CODE"))
            .ok()
            .and_then(|t| Cell::from_boc(t.trim()));
        Jetton::test(
            address("KAI_TEST_JETTON"),
            code.unwrap_or_else(|| fail("KAI_TEST_JETTON_CODE: no BoC in base64")),
        )
    } else {
        Jetton::usdt()
    };
    let wallet = Wallet::new(key.clone(), testnet);
    let mut money = Money {
        key,
        operator: wallet.address,
        ops_wallet: address("KAI_OPS_WALLET"),
        treasury: address("KAI_TREASURY"),
        usdt,
        exempt: wallets("KAI_FEE_EXEMPT").unwrap_or_default(),
        rates: Arc::new(Rates::default()),
        testnet,
        close_timeout: close_timeout(testnet),
        lookup: None,
    };
    let chain_key = env::var("KAI_CHAIN_KEY_FILE").ok().map(|path| {
        read_secret(&PathBuf::from(path))
            .unwrap_or_else(|e| fail(&format!("KAI_CHAIN_KEY_FILE: {e}")))
    });
    let url = env::var("KAI_CHAIN_URL").unwrap_or_else(|_| {
        if testnet {
            chain::TESTNET
        } else {
            chain::MAINNET
        }
        .into()
    });
    let pace = Duration::from_millis(if chain_key.is_some() { 150 } else { 1_100 });
    let mut chain = Chain::new(&url, chain_key.as_ref().map(|k| k.as_str()), pace, wallet)
        .unwrap_or_else(|e| fail(&format!("KAI_CHAIN_URL: {e}")));
    chain.close_timeout = money.close_timeout;
    chain.usdt = Some(money.usdt.clone());
    money.lookup = Some(chain.lookup());
    Some((money, chain))
}

#[tokio::main]
async fn main() {
    let vault = Vault::from_file(&PathBuf::from(need("KAI_MASTER_KEY_FILE")))
        .unwrap_or_else(|e| fail(&format!("master key: {e}")));
    let store = Store::open(&PathBuf::from(need("KAI_DB")), vault)
        .unwrap_or_else(|e| fail(&format!("database: {e:?}")));
    match env::args().nth(1).as_deref() {
        None => {}
        Some("check") => match store.check() {
            Ok((accounts, channels)) => {
                return println!("good: the key opens {accounts} accounts and {channels} channels");
            }
            Err(e) => fail(&e),
        },
        Some(_) => fail(USAGE),
    }
    let network = match env::var("KAI_NETWORK").as_deref() {
        Err(_) | Ok("mainnet") => proof::MAINNET,
        Ok("testnet") => proof::TESTNET,
        Ok(_) => fail(USAGE),
    };
    let domains = need("KAI_DOMAINS")
        .split(',')
        .map(|d| d.trim().to_lowercase())
        .filter(|d| !d.is_empty())
        .collect();
    let listed = wallets("KAI_LISTED_WALLETS").unwrap_or_else(|| {
        eprintln!("KAI_LISTED_WALLETS is not set: no wallet is refused");
        Default::default()
    });
    let terms = need("KAI_TERMS");
    let regions = if network == proof::TESTNET && env::var_os("KAI_REGIONS").is_none() {
        eprintln!("KAI_REGIONS is not set: every place is open");
        None
    } else {
        let path = need("KAI_REGIONS");
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string());
        let regions = text
            .and_then(|t| Regions::read(&t))
            .unwrap_or_else(|e| fail(&format!("{path}: {e}")));
        println!("regions: {}", regions.source);
        Some(regions)
    };
    // Closed models answer only where their makers allow them: without this table, nowhere.
    let countries = env::var("KAI_COUNTRIES").ok().map(|path| {
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string());
        let countries = text
            .and_then(|t| kai_gateway::countries::Countries::read(&t))
            .unwrap_or_else(|e| fail(&format!("{path}: {e}")));
        println!("countries: {}", countries.source);
        countries
    });
    let source = source();
    let (money, chain) = payments(network == proof::TESTNET).unzip();
    let origins = origins(&env::var("KAI_ORIGINS").unwrap_or_default());
    let site = env::var("KAI_SITE")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if site
        .iter()
        .any(|s| !s.contains("://") || s.contains('#') || s.chars().any(|c| !c.is_ascii_graphic()))
    {
        fail("KAI_SITE: expected addresses such as tonsite://site.ton/, without #");
    }
    let app = http::App {
        store,
        domains,
        network,
        terms,
        listed,
        regions,
        countries,
        limits: Default::default(),
        source,
        money,
        origins,
        site,
        busy: Default::default(),
        seats: seats(),
    };
    let app = Arc::new(app);
    if let (Some(money), Some(chain)) = (&app.money, chain) {
        let rates = money.rates.clone();
        let web = web::Json::new(None).unwrap_or_else(|e| fail(&e));
        tokio::spawn(chain.watch(app.clone(), rates.clone()));
        tokio::spawn(async move { rates.watch(web).await });
    }
    tokio::spawn(kai_gateway::chat::expire_chats(app.clone()));
    if app.source.as_ref().is_some_and(|s| s.screen.is_some()) {
        let app = app.clone();
        tokio::spawn(async move {
            if let Some(screen) = app.source.as_ref().and_then(|s| s.screen.as_ref()) {
                screen.keep_warm().await
            }
        });
    }
    let ton = serve("KAI_LISTEN", "127.0.0.1:8080", app.clone(), Way::Ton);
    let https = serve("KAI_LISTEN_HTTPS", "127.0.0.1:8081", app, Way::Https);
    tokio::join!(ton, https);
}

async fn serve(name: &str, default: &str, app: Arc<http::App>, way: Way) {
    let listen = env::var(name).unwrap_or_else(|_| default.into());
    let listener = tokio::net::TcpListener::bind(&listen)
        .await
        .unwrap_or_else(|e| fail(&format!("{listen}: {e}")));
    println!("gateway listens on {listen} ({way:?})");
    let stop = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    if let Err(e) = axum::serve(listener, http::router(app, way))
        .with_graceful_shutdown(stop)
        .await
    {
        fail(&e.to_string());
    }
}
