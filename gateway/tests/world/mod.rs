//! A small made-up chain behind the API's door, for the tests and for the local stand.
//! It checks what a real one would check: the wallet's number, time and signature, and the
//! contract's rules for vouchers. The real contract: `contracts/tests/gateway.test.tolk`.
#![allow(dead_code)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use axum::{
    Json, Router,
    extract::State as Shared,
    http::StatusCode,
    routing::{get, post},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use kai_gateway::{
    cell::{Builder, Cell},
    channel::{CODE_HASH, State, address_of},
    ton::Address,
};
use serde_json::{Value, json};

pub struct Contract {
    pub session: VerifyingKey,
    pub state: State,
    pub params: Cell,
    pub usdt: bool,
    /// Its GRAM, as the API shows.
    pub balance: u64,
    /// Refuses everything, as a contract whose settlement fails for a reason of its own.
    pub stuck: bool,
}

#[derive(Default)]
pub struct World {
    pub time: u64,
    pub down: bool,
    /// Orders are taken but never reach a block.
    pub lose: bool,
    /// The order arrives, the answer to it does not.
    pub silent: bool,
    /// The answer has no accounts at all.
    pub blank: bool,
    pub balance: u64,
    pub seqno: u32,
    pub wallet: Option<(Address, VerifyingKey)>,
    pub channels: HashMap<Address, Contract>,
    /// Accepted messages to channels, by their opcode.
    pub log: Vec<u32>,
    pub refused: usize,
    /// Other accounts: their GRAM and data.
    pub others: HashMap<Address, (u64, Cell)>,
    /// Wallets of people that are asked for their key.
    pub people: HashMap<Address, Person>,
}

/// A wallet with `get_public_key`, as the API shows it.
#[derive(Clone)]
pub struct Person {
    pub status: &'static str,
    /// In hex.
    pub code: String,
    /// The whole answer of the getter. None: the API answers with an error.
    pub getter: Option<Value>,
}

pub type Net = Arc<Mutex<World>>;

pub fn lock(net: &Net) -> MutexGuard<'_, World> {
    net.lock().unwrap()
}

fn data(c: &Contract) -> Cell {
    let s = &c.state;
    Builder::new()
        .reference(c.params.clone())
        .maybe_address(None)
        .coins(s.deposited)
        .coins(s.settled)
        .coins(0)
        .coins(s.owed)
        .uint(s.close_requested_at as u128, 32)
        .bit(s.active)
        .end()
}

pub async fn info(Shared(net): Shared<Net>) -> Result<Json<Value>, StatusCode> {
    let w = lock(&net);
    if w.down {
        Err(StatusCode::BAD_GATEWAY)
    } else {
        Ok(Json(json!({"last": {"gen_utime": w.time.to_string()}})))
    }
}

pub async fn accounts(Shared(net): Shared<Net>, uri: axum::http::Uri) -> Json<Value> {
    let w = lock(&net);
    let mut out = vec![];
    if w.blank {
        return Json(json!({"accounts": out}));
    }
    for part in uri.query().unwrap().split('&') {
        let Some(address) = part.strip_prefix("address=") else {
            continue;
        };
        let a = Address::parse(address).unwrap();
        let upper = address.to_uppercase();
        if w.wallet.is_some_and(|(wallet, _)| wallet == a) {
            let data = Builder::new().bit(true).uint(w.seqno as u128, 32).end();
            out.push(json!({"address": upper, "balance": w.balance.to_string(), "status": if w.seqno == 0 { "uninit" } else { "active" },
                "data_boc": (w.seqno > 0).then(|| data.to_boc())}));
        } else if let Some((balance, data)) = w.others.get(&a) {
            out.push(json!({"address": upper, "balance": balance.to_string(), "status": "active", "data_boc": data.to_boc()}));
        } else if let Some(p) = w.people.get(&a) {
            out.push(json!({"address": upper, "balance": "1", "status": p.status,
                "code_hash": BASE64_STANDARD.encode(hex::decode(&p.code).unwrap())}));
        } else if let Some(c) = w.channels.get(&a) {
            out.push(json!({"address": upper, "balance": c.balance.to_string(), "status": "active", "data_boc": data(c).to_boc(),
                "code_hash": BASE64_STANDARD.encode(hex::decode(CODE_HASH).unwrap())}));
        }
    }
    Json(json!({"accounts": out}))
}

pub async fn message(
    Shared(net): Shared<Net>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, StatusCode> {
    let mut w = lock(&net);
    if w.lose {
        return Ok(Json(json!({})));
    }
    let message = Cell::from_boc(body["boc"].as_str().unwrap()).unwrap();
    w.take(&message).ok_or(StatusCode::BAD_REQUEST)?;
    if w.silent {
        Err(StatusCode::GATEWAY_TIMEOUT)
    } else {
        Ok(Json(json!({"message_hash": ""})))
    }
}

pub async fn getter(
    Shared(net): Shared<Net>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, StatusCode> {
    assert_eq!(
        (&body["method"], &body["stack"]),
        (&json!("get_public_key"), &json!([]))
    );
    let w = lock(&net);
    let person = w
        .people
        .get(&Address::parse(body["address"].as_str().unwrap()).unwrap());
    person
        .and_then(|p| p.getter.clone())
        .map(Json)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)
}

impl World {
    /// What wallet v5r1 does with an external message.
    fn take(&mut self, message: &Cell) -> Option<()> {
        let (wallet, key) = self.wallet?;
        let mut s = message.read();
        (s.uint(4)? == 0b1000 && s.address()? == wallet && s.coins()? == 0).then_some(())?;
        if s.bit()? {
            (s.bit()? && address_of(s.reference()?) == wallet).then_some(())?;
        }
        assert!(s.bit()?);
        let body = s.reference()?;
        let mut b = body.read();
        let (op, id, until, seqno) = (b.uint(32)?, b.uint(32)?, b.uint(32)?, b.uint(32)?);
        (op == 0x7369_676e
            && id == 0x7fff_ff11
            && until >= self.time
            && seqno == self.seqno as u64)
            .then_some(())?;
        assert!(b.bit()? && !b.bit()?);
        let actions = b.reference()?;
        let signed = Builder::new()
            .uint(op.into(), 32)
            .uint(id.into(), 32)
            .uint(until.into(), 32)
            .uint(seqno.into(), 32);
        let signed = signed
            .maybe_reference(Some(actions.clone()))
            .bit(false)
            .end();
        key.verify(&signed.hash(), &Signature::from_bytes(&b.bytes()?))
            .ok()?;
        self.seqno += 1;
        let mut list = vec![];
        let mut next = actions;
        loop {
            let mut a = next.read();
            let Some(before) = a.reference() else { break };
            assert_eq!((a.uint(32), a.uint(8)), (Some(0x0ec3_c86d), Some(3)));
            list.push(a.reference()?);
            next = before;
        }
        for m in list.into_iter().rev() {
            let mut m = m.read();
            m.uint(6)?;
            let (to, value) = (m.address()?, m.coins()?);
            m.uint(50)?;
            m.uint(57)?;
            assert!(self.balance >= value, "the wallet sends what it has");
            let body = m.reference()?;
            match self
                .channels
                .get_mut(&to)
                .and_then(|c| c.receive(&to, value, body, self.time as u32))
            {
                Some((op, gone)) => {
                    if op == 0x4b43_000a {
                        let mut b = body.read();
                        b.uint(32)?;
                        self.others.remove(&b.address()?);
                    }
                    self.log.push(op);
                    if gone {
                        self.channels.remove(&to);
                    }
                }
                None => self.refused += 1,
            }
        }
        Some(())
    }
}

impl Contract {
    fn receive(&mut self, me: &Address, value: u64, body: &Cell, now: u32) -> Option<(u32, bool)> {
        let mut b = body.read();
        let op = b.uint(32)? as u32;
        if self.stuck {
            return None;
        }
        if op == 0x4b43_000a {
            return (self.state.closed() && !self.state.unpaid() && value >= 70_000_000)
                .then_some((op, false));
        }
        if op == 0x4b43_0009 {
            return (self.state.closed() && !self.state.unpaid()).then_some((op, true));
        }
        if op == 0x4b43_0007 {
            (self.state.active && self.state.closing() && (!self.usdt || value >= 170_000_000))
                .then_some(())?;
            (
                self.state.active,
                self.state.close_requested_at,
                self.state.deposited,
            ) = (false, now, self.state.settled);
            return Some((op, !self.usdt));
        }
        if op == 0x4b43_0008 {
            (self.state.closed() && self.state.unpaid() && value >= 170_000_000).then_some(())?;
            self.state.deposited = self.state.settled;
            return Some((op, false));
        }
        let signature = Signature::from_bytes(&b.bytes()?);
        let voucher = b.reference()?;
        self.session.verify(&voucher.hash(), &signature).ok()?;
        let mut v = voucher.read();
        let (tag, to, total) = (v.uint(32)? as u32, v.address()?, v.coins()?);
        (to == *me && self.state.active && total <= self.state.deposited).then_some(())?;
        match (op, tag) {
            (0x4b43_0003, 0x5643_4852) if total > self.state.settled => {
                (!self.usdt || value >= 170_000_000).then_some(())?;
                if !self.usdt {
                    // The payouts and their fees come out of the channel's balance and the
                    // GRAM that came with the message; otherwise the whole message fails.
                    let delta = total - self.state.settled;
                    (self.balance + value >= delta + 5_000_000).then_some(())?;
                    self.balance = self.balance.saturating_sub(delta);
                }
                self.state.settled = total;
                Some((op, false))
            }
            (0x4b43_0004, 0x434c_4f53) if total >= self.state.settled => {
                (!self.usdt || value >= 220_000_000).then_some(())?;
                self.state.settled = total;
                (
                    self.state.active,
                    self.state.close_requested_at,
                    self.state.deposited,
                ) = (false, now, total);
                Some((op, !self.usdt))
            }
            _ => None,
        }
    }
}

pub fn router(net: Net) -> Router {
    Router::new()
        .route("/masterchainInfo", get(info))
        .route("/accountStates", get(accounts))
        .route("/message", post(message))
        .route("/runGetMethod", post(getter))
        .with_state(net)
}
