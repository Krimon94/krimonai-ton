//! The money of the channels, without a chain: what the chain shows is made up here.

use std::path::Path;

use ed25519_dalek::SigningKey;
use kai_gateway::{
    asset::{Asset, ONE_USD, Rate},
    channel::State,
    ledger::{Bill, Hold, NoMoney, Offer, Receipt, Stage, Work},
    pricing::{Fee, Quote, Refusal, USD},
    random,
    store::{Account, Store, StoreError},
    vault::Vault,
};

const T: u64 = 1_800_000_000;
const PARAMS: [u8; 32] = [5; 32];
const GRAM: Option<Rate> = Some(ONE_USD / 2);

fn store() -> Store {
    Store::open(Path::new(":memory:"), Vault::new(&[7; 32])).unwrap()
}

fn account(s: &Store, wallet: &str) -> Account {
    s.log_in(
        wallet,
        (&hex::encode(random::<8>()), T + 600),
        None,
        "1",
        false,
        T,
    )
    .unwrap()
    .account
}

fn offer(s: &Store, a: &Account, asset: Asset, now: u64) -> Result<String, StoreError> {
    let (address, session) = (
        hex::encode(random::<32>()),
        SigningKey::from_bytes(&random()),
    );
    s.offer(
        a,
        &Offer {
            address: &address,
            asset,
            fee: Fee::Standard,
            max_deposit: 100_000_000,
            params: PARAMS,
            session: &session,
            referrer: None,
            valid_until: now + 600,
        },
        now,
    )?;
    Ok(address)
}

fn state(deposited: u64, settled: u64) -> State {
    State {
        params: PARAMS,
        deposited,
        settled,
        owed: 0,
        close_requested_at: 0,
        active: true,
    }
}

fn open(s: &Store, a: &Account, asset: Asset, deposited: u64) -> String {
    let address = offer(s, a, asset, T).unwrap();
    s.observe(&address, Some(&state(deposited, 0)), T + 60)
        .unwrap();
    address
}

/// A request that needs exactly `usd`.
fn need(usd: u64) -> impl Fn(Fee, u64) -> Result<Quote, Refusal> {
    move |_, available| {
        if available < usd {
            return Err(Refusal::NotEnoughMoney {
                needed: usd,
                available,
            });
        }
        Ok(Quote {
            estimate: usd,
            hold: usd,
            max_tokens: 1,
        })
    }
}

fn hold(s: &Store, a: &Account, first: Asset, usd: u64) -> Result<Hold, NoMoney> {
    s.hold(a, Some(first), GRAM, need(usd), T + 100).unwrap()
}

fn charge(s: &Store, h: &Hold, usd: u64, now: u64) -> Result<Receipt, StoreError> {
    s.charge(
        h,
        &Bill {
            usd,
            ..Default::default()
        },
        None,
        now,
    )
    .map(|(receipt, _)| receipt)
}

/// Seconds an owner waits when closing without us.
const DAY: u32 = 24 * 3600;

fn jobs(s: &Store, now: u64) -> Vec<(String, Work)> {
    s.jobs(GRAM, DAY, now)
        .unwrap()
        .into_iter()
        .map(|j| (j.channel, j.work))
        .collect()
}

fn stage(s: &Store, a: &Account) -> Option<Stage> {
    s.channels(a).unwrap().first().map(|c| c.stage)
}

#[test]
fn requests_at_the_same_time_do_not_share_money() {
    let s = std::sync::Arc::new(store());
    let a = account(&s, "0:aa");
    open(&s, &a, Asset::Usdt, 1_000_000);
    // 40 requests of 0.1 USD at once, and there is 1 USD.
    let threads: Vec<_> = (0..40)
        .map(|_| {
            let (s, a) = (s.clone(), a.clone());
            std::thread::spawn(move || hold(&s, &a, Asset::Usdt, USD / 10).is_ok())
        })
        .collect();
    assert_eq!(
        threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|ok| *ok)
            .count(),
        10
    );
    assert_eq!(
        hold(&s, &a, Asset::Usdt, 1),
        Err(NoMoney::Short {
            needed: 1,
            left: vec![(Asset::Usdt, 0)]
        })
    );
}

#[test]
fn a_released_hold_is_free_and_a_charge_takes_only_the_price() {
    let s = store();
    let a = account(&s, "0:aa");
    open(&s, &a, Asset::Usdt, 1_000_000);
    let h = hold(&s, &a, Asset::Usdt, USD).unwrap();
    s.release(&h).unwrap();
    let h = hold(&s, &a, Asset::Usdt, USD).unwrap();
    let r = charge(&s, &h, USD / 4, T).unwrap();
    assert_eq!((r.units, r.usd), (250_000, USD / 4));
    assert!(
        matches!(charge(&s, &h, USD / 4, T), Err(StoreError::NotFound)),
        "one request is charged once"
    );
    assert!(hold(&s, &a, Asset::Usdt, USD * 3 / 4).is_ok());
}

#[test]
fn nobody_pays_more_than_was_held() {
    let s = store();
    let a = account(&s, "0:aa");
    open(&s, &a, Asset::Usdt, 1_000_000);
    let h = hold(&s, &a, Asset::Usdt, USD / 10).unwrap();
    assert_eq!(charge(&s, &h, USD, T).unwrap().units, 100_000);
}

#[test]
fn receipts_add_up_to_the_settlement_at_any_rate() {
    let s = store();
    let a = account(&s, "0:aa");
    let address = open(&s, &a, Asset::Gram, 50_000_000_000);
    let (mut sum, mut rate) = (0, 755_314_484);
    for i in 0..500u64 {
        rate = (rate * (990 + i * 7 % 21) / 1000).max(200_000_000);
        let h = s
            .hold(
                &a,
                Some(Asset::Gram),
                Some(rate),
                need(3_333_333_337 + i * 1_234_567),
                T,
            )
            .unwrap()
            .unwrap();
        assert_eq!(h.rate, rate);
        sum += charge(&s, &h, 3_177_777_777 + i * 1_111_111, T)
            .unwrap()
            .units;
    }
    let [(_, Work::Settle(total))] = jobs(&s, T)[..] else {
        panic!("one settlement")
    };
    assert_eq!(total, sum);
    s.observe(&address, Some(&state(50_000_000_000, total)), T)
        .unwrap();
    assert_eq!(jobs(&s, T), []);
}

#[test]
fn the_other_channel_pays_when_the_first_is_short() {
    let s = store();
    let a = account(&s, "0:aa");
    assert_eq!(hold(&s, &a, Asset::Usdt, 1), Err(NoMoney::NoChannel));
    open(&s, &a, Asset::Usdt, 100_000);
    open(&s, &a, Asset::Gram, 2_000_000_000); // 1 USD
    assert_eq!(
        hold(&s, &a, Asset::Usdt, USD / 20).unwrap().asset,
        Asset::Usdt
    );
    assert_eq!(
        hold(&s, &a, Asset::Gram, USD / 20).unwrap().asset,
        Asset::Gram
    );
    assert_eq!(
        hold(&s, &a, Asset::Usdt, USD / 2).unwrap().asset,
        Asset::Gram
    );
    let short = NoMoney::Short {
        needed: USD,
        left: vec![(Asset::Usdt, USD / 20), (Asset::Gram, USD * 45 / 100)],
    };
    assert_eq!(hold(&s, &a, Asset::Usdt, USD), Err(short));
}

#[test]
fn without_a_rate_gram_waits_and_usdt_pays() {
    let s = store();
    let a = account(&s, "0:aa");
    let gram = open(&s, &a, Asset::Gram, 20_000_000_000);
    // A request that began before the pause ends at its own rate.
    let running = hold(&s, &a, Asset::Gram, 2 * USD).unwrap();
    let ask = |usd| s.hold(&a, Some(Asset::Gram), None, need(usd), T).unwrap();
    assert_eq!(ask(1), Err(NoMoney::NoRate));
    open(&s, &a, Asset::Usdt, 1_000_000);
    assert_eq!(ask(USD).unwrap().asset, Asset::Usdt);
    assert_eq!(ask(USD), Err(NoMoney::NoRate));
    assert_eq!(
        charge(&s, &running, 2 * USD, T).unwrap().units,
        4_000_000_000
    );
    // Settling and withdrawing need no rate.
    let work = |s: &Store| {
        s.jobs(None, DAY, T)
            .unwrap()
            .into_iter()
            .find(|j| j.channel == gram)
            .map(|j| j.work)
    };
    assert_eq!(work(&s), Some(Work::Settle(4_000_000_000)));
    s.withdraw(&a, &gram, T).unwrap();
    assert_eq!(work(&s), Some(Work::Close(4_000_000_000)));
}

#[test]
fn settling_starts_at_one_dollar_and_a_stuck_channel_stops() {
    let s = store();
    let a = account(&s, "0:aa");
    let c = open(&s, &a, Asset::Usdt, 10_000_000);
    let spend = |usd, now| {
        let h = s
            .hold(&a, Some(Asset::Usdt), GRAM, need(usd), now)
            .unwrap()?;
        Ok::<_, NoMoney>(charge(&s, &h, usd, now).unwrap())
    };
    spend(USD * 99 / 100, T).unwrap();
    assert_eq!(jobs(&s, T), []);
    spend(USD / 100, T).unwrap();
    assert_eq!(jobs(&s, T), [(c.clone(), Work::Settle(1_000_000))]);
    // It goes through, but two more dollars were spent meanwhile.
    spend(2 * USD, T + 1000).unwrap();
    s.observe(&c, Some(&state(10_000_000, 1_000_000)), T + 1700)
        .unwrap();
    assert_eq!(jobs(&s, T + 1700), [(c.clone(), Work::Settle(3_000_000))]);
    spend(USD, T + 3500).unwrap();
    // Nothing goes through for 30 minutes.
    assert_eq!(spend(1, T + 3501).unwrap_err(), NoMoney::Paused);
    s.observe(&c, Some(&state(10_000_000, 4_000_000)), T + 3600)
        .unwrap();
    assert_eq!(jobs(&s, T + 3600), []);
    spend(1, T + 3600).unwrap();
}

#[test]
fn withdrawing_waits_for_running_requests() {
    let s = store();
    let (a, b) = (account(&s, "0:aa"), account(&s, "0:bb"));
    let c = open(&s, &a, Asset::Usdt, 10_000_000);
    let h = hold(&s, &a, Asset::Usdt, USD).unwrap();
    assert!(
        matches!(s.withdraw(&b, &c, T), Err(StoreError::NotFound)),
        "a stranger"
    );
    s.withdraw(&a, &c, T).unwrap();
    s.withdraw(&a, &c, T).unwrap();
    assert_eq!(hold(&s, &a, Asset::Usdt, 1), Err(NoMoney::NoChannel));
    assert_eq!(jobs(&s, T + 100), []);
    charge(&s, &h, USD / 2, T + 100).unwrap();
    assert_eq!(jobs(&s, T + 100), [(c.clone(), Work::Close(500_000))]);
    // Closed on the chain; five minutes later the reserve goes back to the owner.
    let at = T + 200;
    let closed = State {
        active: false,
        close_requested_at: at as u32,
        ..state(500_000, 500_000)
    };
    s.observe(&c, Some(&closed), at).unwrap();
    assert_eq!((stage(&s, &a), jobs(&s, at)), (Some(Stage::Closed), vec![]));
    s.observe(
        &c,
        Some(&State {
            deposited: 10_000_000,
            ..closed
        }),
        at,
    )
    .unwrap();
    assert_eq!(
        jobs(&s, at + 301),
        [(c.clone(), Work::Retry)],
        "the refund came back"
    );
    s.observe(&c, Some(&closed), at).unwrap();
    assert_eq!(jobs(&s, at + 301), [(c.clone(), Work::Destroy)]);
    for _ in 0..3 {
        assert_eq!(stage(&s, &a), Some(Stage::Closed));
        s.observe(&c, None, at + 400).unwrap();
    }
    assert_eq!(stage(&s, &a), None);
    open(&s, &a, Asset::Usdt, 1);
}

#[test]
fn destroy_waits_for_the_transfers_of_a_retry() {
    let s = store();
    let a = account(&s, "0:aa");
    let c = open(&s, &a, Asset::Usdt, 10_000_000);
    s.withdraw(&a, &c, T).unwrap();
    let at = T + 200;
    let closed = State {
        active: false,
        close_requested_at: at as u32,
        ..state(500_000, 500_000)
    };
    let returned = State {
        deposited: 10_000_000,
        ..closed
    };
    s.observe(&c, Some(&returned), at).unwrap();
    assert_eq!(jobs(&s, at + 301), [(c.clone(), Work::Retry)]);
    // The retry went out; its transfers are in flight, and they pay in the next block.
    s.retried(&c, at + 301).unwrap();
    s.observe(&c, Some(&closed), at + 310).unwrap();
    assert_eq!(jobs(&s, at + 320), [], "no Destroy under the transfers");
    assert_eq!(jobs(&s, at + 301 + 300), [], "not yet five minutes");
    assert_eq!(jobs(&s, at + 301 + 301), [(c, Work::Destroy)]);
}

#[test]
fn a_forced_close_comes_before_the_others() {
    let s = store();
    let (a, b) = (account(&s, "0:aa"), account(&s, "0:bb"));
    // `a` is first by rowid and has a settlement due; `b`'s owner closes without us.
    let first = open(&s, &a, Asset::Usdt, 10_000_000);
    let second = open(&s, &b, Asset::Usdt, 10_000_000);
    for (acc, usd) in [(&a, USD * 2), (&b, USD * 2)] {
        let h = hold(&s, acc, Asset::Usdt, usd).unwrap();
        charge(&s, &h, usd, T + 100).unwrap();
    }
    let closing = State {
        close_requested_at: T as u32 + 90,
        ..state(10_000_000, 0)
    };
    s.observe(&second, Some(&closing), T + 100).unwrap();
    let all = jobs(&s, T + 100);
    assert_eq!(
        all,
        [
            (second, Work::Settle(2_000_000)),
            (first, Work::Settle(2_000_000))
        ]
    );
}

#[test]
fn a_hold_that_was_forgotten_does_not_lock_the_money() {
    let s = store();
    let a = account(&s, "0:aa");
    let c = open(&s, &a, Asset::Usdt, 10_000_000);
    hold(&s, &a, Asset::Usdt, USD).unwrap();
    s.withdraw(&a, &c, T).unwrap();
    assert_eq!(jobs(&s, T + 1000), []);
    assert_eq!(jobs(&s, T + 2000), [(c, Work::Close(0))]);
}

#[test]
fn a_forced_close_is_settled_to_the_last_request_and_finished_after_the_wait() {
    let s = store();
    let a = account(&s, "0:aa");
    let c = open(&s, &a, Asset::Gram, 10_000_000_000);
    let done = hold(&s, &a, Asset::Gram, USD / 10).unwrap();
    charge(&s, &done, USD / 10, T).unwrap();
    let running = hold(&s, &a, Asset::Gram, USD / 10).unwrap();
    let closing = |settled| State {
        close_requested_at: T as u32,
        ..state(10_000_000_000, settled)
    };
    s.observe(&c, Some(&closing(0)), T).unwrap();
    assert_eq!(hold(&s, &a, Asset::Gram, 1), Err(NoMoney::NoChannel));
    assert_eq!(
        jobs(&s, T + 100),
        [(c.clone(), Work::Settle(200_000_000))],
        "also below 1 USD"
    );
    charge(&s, &running, USD / 10, T).unwrap();
    s.observe(&c, Some(&closing(200_000_000)), T).unwrap();
    assert_eq!(jobs(&s, T + 100), [(c.clone(), Work::Settle(400_000_000))]);
    s.observe(&c, Some(&closing(400_000_000)), T).unwrap();
    assert_eq!(
        jobs(&s, T + 24 * 3600),
        [],
        "the wait is the owner's, we do not shorten it"
    );
    assert_eq!(jobs(&s, T + 24 * 3600 + 60), [(c, Work::Finish)]);
}

#[test]
fn a_new_channel_may_open_while_the_old_one_waits() {
    let s = store();
    let a = account(&s, "0:aa");
    let old = open(&s, &a, Asset::Gram, 10_000_000_000);
    let spent = hold(&s, &a, Asset::Gram, USD / 10).unwrap();
    charge(&s, &spent, USD / 10, T).unwrap();
    assert!(matches!(
        offer(&s, &a, Asset::Gram, T),
        Err(StoreError::ChannelExists)
    ));
    let closing = |settled| State {
        close_requested_at: T as u32,
        ..state(10_000_000_000, settled)
    };
    s.observe(&old, Some(&closing(0)), T).unwrap();
    let new = open(&s, &a, Asset::Gram, 10_000_000_000);
    assert!(
        matches!(
            offer(&s, &a, Asset::Gram, T),
            Err(StoreError::ChannelExists)
        ),
        "still one active per coin"
    );
    let next = hold(&s, &a, Asset::Gram, USD / 10).unwrap();
    charge(&s, &next, USD / 10, T).unwrap();
    assert_eq!(
        jobs(&s, T + 100),
        [(old.clone(), Work::Settle(200_000_000))],
        "the old one pays its own debt only"
    );
    s.observe(&old, Some(&closing(200_000_000)), T).unwrap();
    assert_eq!(jobs(&s, T + 24 * 3600 + 60), [(old, Work::Finish)]);
    assert_eq!(
        s.channels(&a)
            .unwrap()
            .iter()
            .find(|c| c.address == new)
            .unwrap()
            .stage,
        Stage::Open
    );
}

#[test]
fn offers_end_by_themselves() {
    let s = store();
    let a = account(&s, "0:aa");
    let c = offer(&s, &a, Asset::Gram, T).unwrap();
    assert_eq!(
        stage(&s, &a),
        None,
        "nothing to show before it is on the chain"
    );
    s.observe(&c, None, T + 700).unwrap();
    assert_eq!(
        s.channels_to_watch().unwrap().len(),
        1,
        "a late block may still hold it"
    );
    let empty = State {
        active: false,
        ..state(0, 0)
    };
    s.observe(&c, Some(&empty), T + 2000).unwrap();
    assert!(s.channels_to_watch().unwrap().is_empty());
    // An offer that has not expired is the one live channel of its coin (attack review, gateway 4).
    let live = offer(&s, &a, Asset::Gram, T + 2000).unwrap();
    assert!(matches!(
        offer(&s, &a, Asset::Gram, T + 2100),
        Err(StoreError::ChannelExists)
    ));
    offer(&s, &a, Asset::Usdt, T + 2100).unwrap();
    // Expired (valid_until = T + 2600): a new one may be made.
    offer(&s, &a, Asset::Gram, T + 2601).unwrap();
    let _ = live;
}

#[test]
fn one_channel_per_asset_and_odd_answers_change_nothing() {
    let s = store();
    let a = account(&s, "0:aa");
    let c = open(&s, &a, Asset::Usdt, 5_000_000);
    assert!(matches!(
        offer(&s, &a, Asset::Usdt, T),
        Err(StoreError::ChannelExists)
    ));
    offer(&s, &a, Asset::Gram, T).unwrap();
    // An old answer, another contract, two misses in a row.
    s.observe(&c, Some(&state(1, 0)), T).unwrap();
    s.observe(
        &c,
        Some(&State {
            params: [6; 32],
            ..state(99_000_000, 0)
        }),
        T,
    )
    .unwrap();
    s.observe(&c, None, T).unwrap();
    s.observe(&c, None, T).unwrap();
    s.observe(&c, Some(&state(5_000_000, 0)), T).unwrap();
    s.observe(&c, None, T).unwrap();
    let now = &s.channels(&a).unwrap()[0];
    assert_eq!((now.stage, now.deposited), (Stage::Open, 5_000_000));
}

#[test]
fn closing_is_free_except_for_the_fourth_unused_cycle() {
    let s = store();
    let a = account(&s, "0:aa");
    for cycle in 0..4 {
        let c = open(&s, &a, Asset::Usdt, 1_000_000);
        s.withdraw(&a, &c, T).unwrap();
        // 0.0066 GRAM at 0.50 USD.
        let gas = if cycle < 3 { 0 } else { 3_300 };
        assert_eq!(jobs(&s, T + 100), [(c.clone(), Work::Close(gas))]);
        (0..3).for_each(|_| s.observe(&c, None, T).unwrap());
    }
    let c = open(&s, &a, Asset::Usdt, 1_000_000);
    let h = hold(&s, &a, Asset::Usdt, USD / 10).unwrap();
    charge(&s, &h, USD / 10, T).unwrap();
    s.withdraw(&a, &c, T).unwrap();
    assert_eq!(
        jobs(&s, T + 100),
        [(c, Work::Close(100_000))],
        "a used channel closes for free"
    );
}

#[test]
fn a_restart_keeps_the_total_and_drops_the_holds() {
    let dir = std::env::temp_dir().join(format!("kai-ledger-{}", hex::encode(random::<8>())));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("test.db");
    let reopen = || Store::open(&path, Vault::new(&[7; 32])).unwrap();
    let s = reopen();
    let a = account(&s, "0:aa");
    let c = open(&s, &a, Asset::Usdt, 3_000_000);
    let h = hold(&s, &a, Asset::Usdt, USD).unwrap();
    charge(&s, &h, USD, T).unwrap();
    hold(&s, &a, Asset::Usdt, USD).unwrap();
    let before = s.jobs(GRAM, DAY, T).unwrap();
    drop(s);
    let s = reopen();
    let after = s.jobs(GRAM, DAY, T).unwrap();
    assert_eq!(
        (after[0].channel.as_str(), after[0].work),
        (c.as_str(), Work::Settle(1_000_000))
    );
    assert_eq!(after[0].session.to_bytes(), before[0].session.to_bytes());
    assert!(hold(&s, &a, Asset::Usdt, 2 * USD).is_ok());
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_copy_is_good_only_with_its_own_key() {
    let path = std::env::temp_dir().join(format!("kai-check-{}.db", hex::encode(random::<8>())));
    let s = Store::open(&path, Vault::new(&[7; 32])).unwrap();
    let a = account(&s, "0:1");
    open(&s, &a, Asset::Usdt, 5_000_000);
    s.create_chat(&a, "t", T).unwrap();
    assert_eq!(s.check(), Ok((1, 1)));
    drop(s);
    let other = Store::open(&path, Vault::new(&[8; 32])).unwrap();
    assert!(other.check().unwrap_err().contains("does not fit"));
    drop(other);
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", path.display()));
    }
}
