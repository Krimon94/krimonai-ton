//! KrimonAi.ton gateway. Module plan and rules: docs/gateway-plan.md.

pub mod access;
pub mod api;
pub mod asset;
pub mod balance;
pub mod cell;
pub mod chain;
pub mod channel;
pub mod chat;
pub mod countries;
pub mod http;
pub mod keys;
pub mod ledger;
pub mod models;
pub mod names;
pub mod pricing;
pub mod proof;
pub mod rate;
pub mod referrals;
pub mod regions;
pub mod screen;
pub mod store;
pub mod texts;
pub mod ton;
pub mod upstream;
pub mod vault;
pub mod wallet;
pub mod web;

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock is after 1970")
        .as_secs()
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::fill(&mut b).expect("the system random source works");
    b
}
