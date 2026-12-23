//! Settling and closing against a small made-up chain behind the API's door. It checks
//! what a real one would check: the wallet's number, time and signature, and the
//! contract's rules for vouchers. The real contract: `contracts/tests/gateway.test.tolk`.

mod world;

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use ed25519_dalek::SigningKey;
use kai_gateway::{
    asset::{Asset, ONE_USD, Rate},
    cell::Builder,
    chain::Chain,
    channel::{CLOSE_TIMEOUT, Jetton, Params, State, address_of, params_hash},
    ledger::{Bill, Offer, Stage},
    pricing::{Fee, Quote, USD},
    random,
    store::{Account, Store},
    ton::Address,
    vault::Vault,
    wallet::Wallet,
};
use world::{Contract, Net, World, lock};

const T: u64 = 1_800_000_000;
const GRAM: Option<Rate> = Some(ONE_USD / 2);

// ---- the gateway's side

const SETTLE: u32 = 0x4b43_0003;
const CLOSE: u32 = 0x4b43_0004;
const FINISH: u32 = 0x4b43_0007;
const RETRY: u32 = 0x4b43_0008;
const DESTROY: u32 = 0x4b43_0009;
const STRAY: u32 = 0x4b43_000a;

struct Test {
    net: Net,
    store: Store,
    chain: Chain,
    url: String,
    account: Account,
    /// The `accountStates` questions that came, in order.
    seen: Arc<Mutex<Vec<String>>>,
}

fn operator() -> Wallet {
    Wallet::new(SigningKey::from_bytes(&[3; 32]), false)
}

impl Test {
    async fn new() -> Self {
        let wallet = operator();
        let world = World {
            time: T,
            balance: 5_000_000_000,
            wallet: Some((wallet.address, wallet.key().verifying_key())),
            ..Default::default()
        };
        let net = Arc::new(Mutex::new(world));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = seen.clone();
        let router = world::router(net.clone()).layer(axum::middleware::from_fn(
            move |request: axum::extract::Request, next: axum::middleware::Next| {
                let record = record.clone();
                async move {
                    if request.uri().path() == "/accountStates" {
                        let query = request.uri().query().unwrap_or("").to_string();
                        record.lock().unwrap().push(query);
                    }
                    next.run(request).await
                }
            },
        ));
        tokio::spawn(async { axum::serve(listener, router).await.unwrap() });
        let store = Store::open(Path::new(":memory:"), Vault::new(&[7; 32])).unwrap();
        let account = store
            .log_in("0:aa", ("c", T + 600), None, "1", false, T)
            .unwrap()
            .account;
        let chain = Chain::new(&url, None, Duration::ZERO, wallet).unwrap();
        Self {
            net,
            store,
            chain,
            url,
            account,
            seen,
        }
    }

    /// As after a restart: nothing is remembered but the database.
    fn restart(&mut self) {
        self.chain = Chain::new(&self.url, None, Duration::ZERO, operator()).unwrap();
    }

    async fn round(&mut self) -> Result<bool, String> {
        let time = lock(&self.net).time;
        self.chain.round(&self.store, GRAM, time).await
    }

    /// Offers a channel and puts it on the chain.
    async fn open(&mut self, asset: Asset, deposited: u64) -> Address {
        let (session, wallet) = (SigningKey::from_bytes(&random()), operator());
        let a = Address {
            workchain: 0,
            hash: [1; 32],
        };
        let init = Params {
            owner: a,
            jetton_master: None,
            operator: wallet.address,
            operator_key: wallet.key().verifying_key().to_bytes(),
            session_key: session.verifying_key().to_bytes(),
            fee_bps: 1200,
            nonce: 1,
            max_deposit: deposited,
            ops_wallet: a,
            fee_wallet: a,
            referrer: None,
            close_timeout: CLOSE_TIMEOUT,
        }
        .state_init();
        let (address, params) = (address_of(&init), params_hash(&init).unwrap());
        let time = lock(&self.net).time;
        let offer = Offer {
            address: &address.to_string(),
            asset,
            fee: Fee::Standard,
            max_deposit: deposited,
            params,
            session: &session,
            referrer: None,
            valid_until: time + 600,
        };
        self.store.offer(&self.account, &offer, time).unwrap();
        let mut s = init.read();
        s.reference();
        let params = s.reference().unwrap().read().reference().unwrap().clone();
        let state = State {
            params: params.hash(),
            deposited,
            settled: 0,
            owed: 0,
            close_requested_at: 0,
            active: true,
        };
        let contract = Contract {
            session: session.verifying_key(),
            state,
            params,
            usdt: asset == Asset::Usdt,
            // The deposit and the storage reserve.
            balance: if asset == Asset::Usdt {
                50_000_000
            } else {
                deposited + 50_000_000
            },
            stuck: false,
        };
        lock(&self.net).channels.insert(address, contract);
        assert!(
            self.round().await.unwrap(),
            "somebody waits for this channel"
        );
        assert_eq!(self.stage(), Some(Stage::Open));
        address
    }

    fn spend(&self, asset: Asset, usd: u64) {
        let quote = |_, _| {
            Ok(Quote {
                estimate: usd,
                hold: usd,
                max_tokens: 1,
            })
        };
        let time = lock(&self.net).time;
        let h = self
            .store
            .hold(&self.account, Some(asset), GRAM, quote, time)
            .unwrap()
            .unwrap();
        self.store
            .charge(
                &h,
                &Bill {
                    usd,
                    ..Default::default()
                },
                None,
                time,
            )
            .unwrap();
    }

    fn stage(&self) -> Option<Stage> {
        self.store
            .channels(&self.account)
            .unwrap()
            .first()
            .map(|c| c.stage)
    }

    fn settled(&self, channel: &Address) -> u64 {
        lock(&self.net).channels[channel].state.settled
    }

    fn log(&self) -> Vec<u32> {
        std::mem::take(&mut lock(&self.net).log)
    }

    fn pass(&self, seconds: u64) {
        lock(&self.net).time += seconds;
    }
}

#[tokio::test]
async fn one_order_settles_many_channels_once() {
    let mut t = Test::new().await;
    let usdt = t.open(Asset::Usdt, 10_000_000).await;
    let gram = t.open(Asset::Gram, 20_000_000_000).await;
    t.spend(Asset::Usdt, USD);
    t.spend(Asset::Gram, USD * 3 / 2);
    t.round().await.unwrap();
    assert_eq!(
        (t.settled(&usdt), t.settled(&gram)),
        (1_000_000, 3_000_000_000)
    );
    for _ in 0..3 {
        t.pass(30);
        t.round().await.unwrap();
    }
    assert_eq!(t.log(), [SETTLE, SETTLE]);
    let w = lock(&t.net);
    assert_eq!((w.seqno, w.refused), (1, 0));
}

#[tokio::test]
async fn a_lost_order_goes_again_only_after_its_time() {
    let mut t = Test::new().await;
    let c = t.open(Asset::Usdt, 10_000_000).await;
    t.spend(Asset::Usdt, USD);
    lock(&t.net).lose = true;
    t.round().await.unwrap();
    lock(&t.net).lose = false;
    t.pass(60);
    t.round().await.unwrap();
    assert_eq!(t.settled(&c), 0, "the first one could still arrive");
    t.pass(130);
    t.round().await.unwrap();
    assert_eq!((t.settled(&c), t.log()), (1_000_000, vec![SETTLE]));
}

#[tokio::test]
async fn an_order_whose_answer_got_lost_does_not_pay_twice() {
    let mut t = Test::new().await;
    let c = t.open(Asset::Usdt, 10_000_000).await;
    t.spend(Asset::Usdt, USD);
    lock(&t.net).silent = true;
    assert!(t.round().await.is_err());
    lock(&t.net).silent = false;
    t.spend(Asset::Usdt, USD * 2);
    for _ in 0..10 {
        t.pass(30);
        t.round().await.unwrap();
    }
    assert_eq!((t.settled(&c), t.log()), (3_000_000, vec![SETTLE, SETTLE]));
}

#[tokio::test]
async fn a_restart_in_the_middle_of_a_settlement() {
    let mut t = Test::new().await;
    let c = t.open(Asset::Usdt, 10_000_000).await;
    t.spend(Asset::Usdt, USD);
    // The order is out, the gateway dies before it hears about it, and starts again.
    lock(&t.net).silent = true;
    let _ = t.round().await;
    lock(&t.net).silent = false;
    t.restart();
    t.round().await.unwrap();
    assert_eq!(
        (t.settled(&c), t.log(), lock(&t.net).refused),
        (1_000_000, vec![SETTLE], 0)
    );
}

#[tokio::test]
async fn withdrawing_gram_and_usdt() {
    let mut t = Test::new().await;
    let gram = t.open(Asset::Gram, 10_000_000_000).await;
    t.spend(Asset::Gram, USD / 10);
    t.store.withdraw(&t.account, &gram.to_string(), T).unwrap();
    for _ in 0..4 {
        t.round().await.unwrap();
        t.pass(10);
    }
    assert_eq!((t.stage(), t.log()), (None, vec![CLOSE]));

    let usdt = t.open(Asset::Usdt, 10_000_000).await;
    t.spend(Asset::Usdt, USD / 10);
    t.store.withdraw(&t.account, &usdt.to_string(), T).unwrap();
    t.round().await.unwrap();
    t.round().await.unwrap();
    assert_eq!(
        (t.stage(), t.settled(&usdt)),
        (Some(Stage::Closed), 100_000)
    );
    // The refund came back: it is sent again before the channel is destroyed.
    lock(&t.net)
        .channels
        .get_mut(&usdt)
        .unwrap()
        .state
        .deposited = 10_000_000;
    for _ in 0..40 {
        t.pass(30);
        t.round().await.unwrap();
    }
    assert_eq!((t.stage(), t.log()), (None, vec![CLOSE, RETRY, DESTROY]));
}

#[tokio::test]
async fn a_forced_close_is_settled_at_once_and_finished_after_the_wait() {
    for (asset, amount) in [(Asset::Usdt, 10_000_000), (Asset::Gram, 10_000_000_000)] {
        let mut t = Test::new().await;
        let c = t.open(asset, amount).await;
        t.spend(asset, USD / 10);
        lock(&t.net)
            .channels
            .get_mut(&c)
            .unwrap()
            .state
            .close_requested_at = T as u32;
        for _ in 0..23 {
            t.round().await.unwrap();
            t.pass(3600);
        }
        assert_eq!((t.stage(), t.log()), (Some(Stage::Forced), vec![SETTLE]));
        for _ in 0..8 {
            t.pass(1800);
            t.round().await.unwrap();
        }
        let all = if asset == Asset::Usdt {
            vec![FINISH, DESTROY]
        } else {
            vec![FINISH]
        };
        assert_eq!((t.stage(), t.log()), (None, all));
    }
}

#[tokio::test]
async fn uncounted_usdt_goes_back_before_the_channel_is_destroyed() {
    for (left, stuck, log) in [
        (2_000_000, false, vec![CLOSE, STRAY, DESTROY]),
        (9_999, false, vec![CLOSE, DESTROY]),
        (2_000_000, true, vec![CLOSE, STRAY, STRAY, STRAY, DESTROY]),
    ] {
        let mut t = Test::new().await;
        t.chain.usdt = Some(Jetton::usdt());
        let c = t.open(Asset::Usdt, 10_000_000).await;
        let purse = Jetton::usdt().wallet_of(&c);
        let data = || Builder::new().uint(0, 4).coins(left).end();
        lock(&t.net).others.insert(purse, (0, data()));
        t.store.withdraw(&t.account, &c.to_string(), T).unwrap();
        for _ in 0..80 {
            t.pass(30);
            t.round().await.unwrap();
            if stuck {
                lock(&t.net).others.insert(purse, (0, data()));
            }
        }
        assert_eq!((t.stage(), t.log()), (None, log));
    }
}

#[tokio::test]
async fn a_bled_gram_channel_still_settles_with_the_gas_it_lacks() {
    let mut t = Test::new().await;
    let c = t.open(Asset::Gram, 20_000_000_000).await;
    t.spend(Asset::Gram, USD * 3 / 2);
    // Many tiny top ups paid their gas from the channel: its balance is below what is owed.
    lock(&t.net).channels.get_mut(&c).unwrap().balance = 1_000_000_000;
    t.round().await.unwrap();
    assert_eq!(
        (t.settled(&c), t.log(), lock(&t.net).refused),
        (3_000_000_000, vec![SETTLE], 0),
        "the usual 0.05 GRAM would have failed"
    );
}

#[tokio::test]
async fn a_job_that_keeps_failing_is_tried_less_and_less_often() {
    let mut t = Test::new().await;
    let c = t.open(Asset::Gram, 20_000_000_000).await;
    t.spend(Asset::Gram, USD);
    lock(&t.net).channels.get_mut(&c).unwrap().stuck = true;
    let refused = |t: &Test| lock(&t.net).refused;
    t.round().await.unwrap();
    assert_eq!(refused(&t), 1);
    // The first wait is as long as before: 3 minutes.
    t.pass(170);
    t.round().await.unwrap();
    assert_eq!(refused(&t), 1);
    t.pass(20);
    t.round().await.unwrap();
    assert_eq!(refused(&t), 2);
    // Then twice as long: 6 minutes.
    t.pass(300);
    t.round().await.unwrap();
    assert_eq!(refused(&t), 2);
    t.pass(70);
    t.round().await.unwrap();
    assert_eq!(refused(&t), 3);
    // When the contract works again, the job goes through.
    lock(&t.net).channels.get_mut(&c).unwrap().stuck = false;
    t.pass(3 * 3600);
    t.round().await.unwrap();
    assert_eq!(t.settled(&c), 2_000_000_000);
}

#[tokio::test]
async fn a_poor_wallet_sends_what_it_can() {
    let mut t = Test::new().await;
    t.open(Asset::Usdt, 10_000_000).await;
    t.open(Asset::Gram, 20_000_000_000).await;
    t.spend(Asset::Usdt, USD);
    t.spend(Asset::Gram, USD);
    lock(&t.net).balance = 240_000_000;
    t.round().await.unwrap();
    assert_eq!(t.log(), [SETTLE]);
    lock(&t.net).balance = 10_000_000;
    t.pass(200);
    t.round().await.unwrap();
    assert!(t.log().is_empty());
    assert_eq!(t.chain.gram, Some(10_000_000), "what the alarm is told");
}

#[tokio::test]
async fn without_the_chain_nothing_changes() {
    let mut t = Test::new().await;
    t.open(Asset::Usdt, 10_000_000).await;
    lock(&t.net).down = true;
    assert_eq!(t.round().await, Err("error 502".into()));
    lock(&t.net).down = false;
    // The API works but stands still.
    assert!(t.chain.round(&t.store, GRAM, T + 3600).await.is_err());
    assert_eq!(t.stage(), Some(Stage::Open));
}

#[tokio::test]
async fn a_blank_answer_does_not_end_a_withdrawal() {
    let mut t = Test::new().await;
    let c = t.open(Asset::Usdt, 10_000_000).await;
    t.store.withdraw(&t.account, &c.to_string(), T).unwrap();
    lock(&t.net).blank = true;
    for _ in 0..5 {
        assert!(t.round().await.is_err());
    }
    lock(&t.net).blank = false;
    t.round().await.unwrap();
    assert_eq!(
        (t.stage(), t.log()),
        (Some(Stage::Withdrawing), vec![CLOSE])
    );
}

/// A flood of free offers is looked at after the channels that hold money, and a settlement
/// does not wait for them (attack review, gateway 2, finding 2).
#[tokio::test]
async fn a_flood_of_offers_is_asked_after_the_channels_with_money_and_in_a_bounded_batch() {
    let mut t = Test::new().await;
    let c = t.open(Asset::Usdt, 10_000_000).await;
    t.spend(Asset::Usdt, USD);
    for n in 0..300u32 {
        let a = t
            .store
            .log_in(
                &format!("0:{:064x}", n + 1),
                (&n.to_string(), T + 600),
                None,
                "1",
                false,
                T,
            )
            .unwrap()
            .account;
        for asset in [Asset::Gram, Asset::Usdt] {
            let session = SigningKey::from_bytes(&random());
            let address = hex::encode(random::<32>());
            t.store
                .offer(
                    &a,
                    &Offer {
                        address: &address,
                        asset,
                        fee: Fee::Standard,
                        max_deposit: 1,
                        params: [1; 32],
                        session: &session,
                        referrer: None,
                        valid_until: T + 600,
                    },
                    T,
                )
                .unwrap();
        }
    }
    t.seen.lock().unwrap().clear();
    t.round().await.unwrap();
    assert_eq!(
        t.settled(&c),
        1_000_000,
        "the settlement went out in the same round"
    );
    let seen = t.seen.lock().unwrap().clone();
    let count = |q: &String| q.matches("address=").count();
    // First the channel with money and our wallet, then at most 3 batches of offers.
    assert_eq!(count(&seen[0]), 2, "{seen:?}");
    assert!(seen.len() <= 1 + 3, "{} questions", seen.len());
    assert!(seen[1..].iter().map(count).sum::<usize>() <= 192);
}
