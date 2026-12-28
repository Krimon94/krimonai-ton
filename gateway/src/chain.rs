//! Reads the channels from the chain and sends what `ledger` asks for: settlements,
//! closes, the last clean-up. The chain is read through TON Center's public API (v3).
//!
//! A wrong answer cannot move money: the contracts check our signatures themselves.
//! It can only make us serve about 1 USD per channel for nothing, because a channel
//! that cannot be settled stops.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::{
    asset::{Asset, Rate},
    cell::Cell,
    channel::{self, Jetton, State},
    http::App,
    ledger::{Channel, Job, Stage, Work},
    now,
    rate::Rates,
    store::{Store, StoreError},
    ton::{Address, WALLET_TG},
    wallet::{Message, Wallet},
    web,
};

pub const MAINNET: &str = "https://toncenter.com/api/v3";
pub const TESTNET: &str = "https://testnet.toncenter.com/api/v3";

/// Accounts per question: the list travels in the address line.
const AT_ONCE: usize = 64;
/// The chain's last block may be this old. Later its answers are not used.
const OLD: u64 = 5 * 60;
/// Offers that wait for their money, looked at in each round: the newest, and some older ones
/// by turns.
const NEWEST_OFFERS: usize = 2 * AT_ONCE;
const OLDER_OFFERS: usize = AT_ONCE;
/// An order to the operator wallet is good for this long.
const ORDER_TTL: u64 = 120;
/// Then the same message to the same channel may go again.
const AGAIN: u64 = 3 * 60;
/// A job that keeps failing is tried again after twice as long each time, up to this.
const AGAIN_MOST: u64 = 3 * 3600;

/// Seconds to wait after the `tries`-th message of a job that is still due.
fn again(tries: u32) -> u64 {
    (AGAIN << tries.saturating_sub(1).min(8)).min(AGAIN_MOST)
}
/// The wallet keeps this much, and this much per message for its own fees.
const WALLET_KEEPS: u64 = 50_000_000;
const FEE: u64 = 5_000_000;
const MOST_MESSAGES: usize = 100;
/// Uncounted USDT below one cent is not worth our gas.
const STRAY_MIN: u64 = 10_000;
/// Then the channel is destroyed anyway, so that nobody can keep us busy with it.
const STRAY_TRIES: u8 = 3;
/// Between two looks at the chain while somebody waits for money, and otherwise.
const BUSY: Duration = Duration::from_secs(4);
const QUIET: Duration = Duration::from_secs(30);

/// One account as the API shows it.
struct Account {
    active: bool,
    balance: u64,
    code: String,
    data: Option<Cell>,
}

/// Why a wallet's present key is not known.
#[derive(Debug, PartialEq)]
pub enum NoKey {
    /// The account does not exist (or is only `uninit`): there is no contract to ask, and no
    /// one can have changed the key it will have.
    NotActive,
    /// The account is frozen: it had a contract and a key of its own, which we cannot read.
    Frozen,
    /// The account's code is not the one its key is asked for.
    OtherCode,
    /// TON Center or the getter failed. A few words for the log.
    Failed(String),
}

/// `get_public_key` as TON Center answers it: one number of at most 256 bits, `0x…`
/// without zeros in front.
fn key_in(answer: &Value) -> Option<[u8; 32]> {
    let stack = answer["stack"].as_array()?;
    if answer["exit_code"].as_i64() != Some(0) || stack.len() != 1 || stack[0]["type"] != "num" {
        return None;
    }
    let digits = stack[0]["value"].as_str()?.strip_prefix("0x")?;
    if digits.is_empty() || digits.len() > 64 {
        return None;
    }
    let mut key = [0; 32];
    hex::decode_to_slice(format!("{digits:0>64}"), &mut key).ok()?;
    // No key at all, not a small one.
    (key != [0; 32]).then_some(key)
}

/// What a person's wallet holds, for the hint before a top up. And its key, for the login
/// of a wallet that can change it.
#[derive(Clone)]
pub struct Lookup {
    web: web::Json,
    base: String,
    /// The TON DNS name of each wallet looked at, and when: one look serves ten minutes.
    names: Arc<Mutex<HashMap<String, (Instant, Option<String>)>>>,
    /// Every question that a visitor can cause draws from this one budget, so that no one
    /// can use up the key that the settlement worker needs (attack review, gateway 2, finding 2).
    budget: Arc<Mutex<Budget>>,
}

/// Questions per second that visitors may cause in all, and the burst.
const LOOKUPS_PER_SECOND: f64 = 5.0;
const LOOKUPS_BURST: f64 = 50.0;

/// A token bucket.
pub struct Budget {
    tokens: f64,
    at: Instant,
    per_second: f64,
    burst: f64,
}

impl Budget {
    pub fn new(per_second: f64, burst: f64) -> Self {
        Self {
            tokens: burst,
            at: Instant::now(),
            per_second,
            burst,
        }
    }

    /// Takes one question from the budget. False: it is used up for now.
    pub fn spend(&mut self) -> bool {
        let now = Instant::now();
        self.tokens = (self.tokens + now.duration_since(self.at).as_secs_f64() * self.per_second)
            .min(self.burst);
        self.at = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// How long a name from TON DNS is kept, and how long a failed look is not repeated.
const NAME_KEPT: Duration = Duration::from_secs(600);
const NAME_FAILED: Duration = Duration::from_secs(60);
/// One look at TON Center, all questions together, must not hold a login longer.
const NAME_WAIT: Duration = Duration::from_secs(8);
/// How long a profile answer waits for the name; a slower look finishes in the background.
const NAME_FIRST_WAIT: Duration = Duration::from_millis(1500);
/// The same for the key of a wallet that logs in.
const KEY_WAIT: Duration = Duration::from_secs(8);
/// sha256("wallet"): the key of the wallet record in TON DNS.
const WALLET_KEY: &str = "e8d44050873dba865aa7c170ab4cce64d90839a34dcfd6cf71d14e0205443b1b";
/// The op `change_dns_record`.
const CHANGE_RECORD: &str = "0x4eb1f0f9";

/// A name that is safe to show: letters, digits, dashes and dots, ending in `.ton`.
fn is_name(name: &str) -> bool {
    name.len() <= 130
        && name.ends_with(".ton")
        && name.len() > 4
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '.')
}

/// When the wallet record of a name was set last: the newest change of that record in the
/// NFT's transactions (a TON Center answer). 0: not seen.
fn wallet_set_at(body: &Value) -> u64 {
    use base64::{Engine, prelude::BASE64_STANDARD};
    let key = hex::decode(WALLET_KEY).expect("hex");
    let mut at = 0;
    for tx in body["transactions"].as_array().into_iter().flatten() {
        let message = &tx["in_msg"];
        if message["opcode"].as_str() != Some(CHANGE_RECORD) {
            continue;
        }
        let Some(data) = message["message_content"]["body"]
            .as_str()
            .and_then(|b| BASE64_STANDARD.decode(b).ok())
        else {
            continue;
        };
        if data.windows(key.len()).any(|w| w == key.as_slice()) {
            at = at.max(number(&tx["now"]).unwrap_or(0));
        }
    }
    at
}

impl Lookup {
    /// One question to TON Center for a visitor, if the shared budget has room.
    async fn look(&self, url: &str, body: Option<&Value>) -> Result<Value, String> {
        let room = self.budget.lock().map(|mut b| b.spend()).unwrap_or(false);
        if !room {
            return Err("the budget for visitors' questions is used up".into());
        }
        self.web.ask(url, body).await
    }

    /// The `.ton` name linked to the wallet last, for the profile. From the cache while it is
    /// fresh; when TON Center fails, the old name or none, never a guess.
    pub async fn named(&self, owner: &Address) -> Option<String> {
        let key = owner.to_string();
        let kept = self.names.lock().ok()?.get(&key).cloned();
        if let Some((when, name)) = &kept {
            if when.elapsed() < NAME_KEPT {
                return name.clone();
            }
        }
        // The look runs on its own, so that a slow answer still lands in the cache for the next
        // question; this one waits for it only briefly.
        let this = self.clone();
        let who = owner.clone();
        let old = kept.and_then(|(_, n)| n);
        let job = tokio::spawn(async move { this.fetch_name(&who, old).await });
        match tokio::time::timeout(NAME_FIRST_WAIT, job).await {
            Ok(Ok(name)) => name,
            _ => None,
        }
    }

    /// One look at TON DNS, written to the cache: a good answer for ten minutes, a failed one
    /// for a minute (the old name, if any, stays).
    async fn fetch_name(&self, owner: &Address, old: Option<String>) -> Option<String> {
        let key = owner.to_string();
        let found = tokio::time::timeout(NAME_WAIT, self.dns_name(owner)).await;
        let (name, ok) = match found {
            Ok(Ok(name)) => (name, true),
            Ok(Err(e)) => {
                eprintln!("TON DNS name: {e}");
                (old, false)
            }
            Err(_) => {
                eprintln!("TON DNS name: no answer in time");
                (old, false)
            }
        };
        // A failed look is written with an earlier time, so it is tried again in a minute.
        let when = if ok {
            Instant::now()
        } else {
            Instant::now()
                .checked_sub(NAME_KEPT - NAME_FAILED)
                .unwrap_or_else(Instant::now)
        };
        if let Ok(mut names) = self.names.lock() {
            if names.len() > 5000 {
                names.clear();
            }
            names.insert(key, (when, name.clone()));
        }
        name
    }

    /// The name whose wallet record was set to this wallet last. None: it has no name.
    async fn dns_name(&self, owner: &Address) -> Result<Option<String>, String> {
        let url = format!("{}/dns/records?wallet={owner}&limit=20", self.base);
        let answer = self.look(&url, None).await?;
        let mut names: Vec<(String, String)> = Vec::new();
        for r in answer["records"].as_array().into_iter().flatten() {
            let (Some(domain), Some(wallet), Some(nft)) = (
                r["domain"].as_str(),
                r["dns_wallet"].as_str(),
                r["nft_item_address"].as_str(),
            ) else {
                continue;
            };
            let domain = domain.to_lowercase();
            if Address::parse(wallet).as_ref() == Some(owner)
                && is_name(&domain)
                && !names.iter().any(|(d, _)| *d == domain)
            {
                names.push((domain, nft.to_string()));
            }
        }
        names.sort();
        if names.len() <= 1 {
            return Ok(names.pop().map(|(name, _)| name));
        }
        let mut best: Option<(u64, String)> = None;
        for (name, nft) in names.iter().take(10) {
            let url = format!(
                "{}/transactions?account={nft}&limit=40&sort=desc",
                self.base
            );
            // A failed look fails the whole answer: a name is never chosen by a guess.
            let at = wallet_set_at(&self.look(&url, None).await?);
            if best.as_ref().is_none_or(|(b, _)| at > *b) {
                best = Some((at, name.clone()));
            }
        }
        Ok(best.map(|(_, name)| name))
    }

    /// The key that Telegram's wallet `owner` has now. Never kept: the owner may change it
    /// at any time, and the old key must stop working here at once.
    pub async fn live_key(&self, owner: &Address) -> Result<[u8; 32], NoKey> {
        tokio::time::timeout(KEY_WAIT, self.ask_key(owner))
            .await
            .unwrap_or_else(|_| Err(NoKey::Failed("no answer in time".into())))
    }

    async fn ask_key(&self, owner: &Address) -> Result<[u8; 32], NoKey> {
        let url = format!(
            "{}/accountStates?address={owner}&include_boc=false",
            self.base
        );
        let answer = self.look(&url, None).await.map_err(NoKey::Failed)?;
        let accounts = answer["accounts"]
            .as_array()
            .ok_or_else(|| NoKey::Failed("no accounts in the answer".into()))?;
        // The API leaves out accounts that do not exist.
        let account = accounts
            .iter()
            .find(|a| a["address"].as_str().and_then(Address::parse).as_ref() == Some(owner))
            .ok_or(NoKey::NotActive)?;
        match account["status"].as_str() {
            Some("active") => {}
            Some("uninit" | "nonexist") => return Err(NoKey::NotActive),
            _ => return Err(NoKey::Frozen),
        }
        if account["code_hash"].as_str() != Some(&base64_of(WALLET_TG)) {
            return Err(NoKey::OtherCode);
        }
        let question =
            json!({"address": owner.to_string(), "method": "get_public_key", "stack": []});
        let url = format!("{}/runGetMethod", self.base);
        let answer = self
            .look(&url, Some(&question))
            .await
            .map_err(NoKey::Failed)?;
        key_in(&answer).ok_or_else(|| NoKey::Failed("get_public_key gave no key".into()))
    }

    pub async fn balance(&self, owner: &Address, jetton: &Jetton) -> Result<(u64, u64), String> {
        let usdt_wallet = jetton.wallet_of(owner);
        let url = format!(
            "{}/accountStates?address={owner}&address={usdt_wallet}&include_boc=true",
            self.base
        );
        let answer = self.look(&url, None).await?;
        let (mut gram, mut usdt) = (0, 0);
        for a in answer["accounts"]
            .as_array()
            .ok_or("no accounts in the answer")?
        {
            let address = a["address"]
                .as_str()
                .and_then(Address::parse)
                .ok_or("an account without address")?;
            if address == *owner {
                gram = number(&a["balance"]).unwrap_or(0);
            } else if address == usdt_wallet
                && let Some(data) = a["data_boc"].as_str().and_then(Cell::from_boc)
            {
                usdt = jetton.held(&data).unwrap_or(0);
            }
        }
        Ok((gram, usdt))
    }
}

pub struct Chain {
    web: web::Json,
    base: String,
    /// The API's limit: one question a second without a key.
    pace: Duration,
    asked: Option<Instant>,
    wallet: Wallet,
    /// Seconds an owner waits when closing without us.
    pub close_timeout: u32,
    /// Number and end of the order that is on its way.
    order: Option<(u32, u64)>,
    /// When each channel got its last message, and which.
    sent: HashMap<String, (Work, u64)>,
    /// How many times in a row the same kind of job was sent to a channel and is still due:
    /// something fails, so each next try waits twice as long.
    tries: HashMap<String, (Work, u32)>,
    /// Which USDT the channels hold. None: channels are not looked through for uncounted USDT.
    pub usdt: Option<Jetton>,
    /// How often uncounted USDT was sent back from a channel.
    strays: HashMap<String, u8>,
    /// GRAM of the operator wallet, as the last whole look saw it.
    pub gram: Option<u64>,
    /// Shared with every `Lookup`.
    names: Arc<Mutex<HashMap<String, (Instant, Option<String>)>>>,
    /// Shared with every `Lookup`.
    budget: Arc<Mutex<Budget>>,
    /// Where the look at channels that wait for their money goes on next.
    offered_from: usize,
}

impl Chain {
    pub fn new(
        base: &str,
        key: Option<&str>,
        pace: Duration,
        wallet: Wallet,
    ) -> Result<Self, String> {
        let base = base.trim().trim_end_matches('/');
        web::address(base)?;
        Ok(Self {
            web: web::Json::new(key)?,
            base: base.into(),
            pace,
            asked: None,
            wallet,
            close_timeout: channel::CLOSE_TIMEOUT,
            order: None,
            sent: HashMap::new(),
            tries: HashMap::new(),
            usdt: None,
            strays: HashMap::new(),
            gram: None,
            names: Default::default(),
            budget: Arc::new(Mutex::new(Budget::new(LOOKUPS_PER_SECOND, LOOKUPS_BURST))),
            offered_from: 0,
        })
    }

    pub fn lookup(&self) -> Lookup {
        Lookup {
            web: self.web.clone(),
            base: self.base.clone(),
            names: self.names.clone(),
            budget: self.budget.clone(),
        }
    }

    async fn ask(&mut self, path: &str, body: Option<&Value>) -> Result<Value, String> {
        if let Some(wait) = self
            .asked
            .and_then(|at| self.pace.checked_sub(at.elapsed()))
        {
            tokio::time::sleep(wait).await;
        }
        self.asked = Some(Instant::now());
        self.web.ask(&format!("{}/{path}", self.base), body).await
    }

    /// Time of the newest block the API knows.
    async fn time(&mut self) -> Result<u64, String> {
        let info = self.ask("masterchainInfo", None).await?;
        number(&info["last"]["gen_utime"]).ok_or("no time in the answer".into())
    }

    /// The API leaves out accounts that do not exist, so they are missing here too.
    /// `ledger` believes it only after several answers.
    async fn accounts(
        &mut self,
        addresses: &[Address],
    ) -> Result<HashMap<Address, Account>, String> {
        let mut out = HashMap::new();
        for part in addresses.chunks(AT_ONCE) {
            let list: String = part.iter().map(|a| format!("address={a}&")).collect();
            let answer = self
                .ask(&format!("accountStates?{list}include_boc=true"), None)
                .await?;
            for a in answer["accounts"]
                .as_array()
                .ok_or("no accounts in the answer")?
            {
                let (Some(address), Some(status)) = (
                    a["address"].as_str().and_then(Address::parse),
                    a["status"].as_str(),
                ) else {
                    return Err("an account without address or status".into());
                };
                let code = a["code_hash"].as_str().unwrap_or("").into();
                let data = a["data_boc"].as_str().and_then(Cell::from_boc);
                let balance = number(&a["balance"]).unwrap_or(0);
                out.insert(
                    address,
                    Account {
                        active: !matches!(status, "uninit" | "nonexist"),
                        balance,
                        code,
                        data,
                    },
                );
            }
        }
        Ok(out)
    }

    /// Looks at all channels once and sends what is due. `clock` is our own time.
    /// Returns whether somebody is waiting for a change.
    pub async fn round(
        &mut self,
        store: &Store,
        gram: Option<Rate>,
        clock: u64,
    ) -> Result<bool, String> {
        let broken = |e: StoreError| format!("database: {e:?}");
        let time = self.time().await?;
        if time + OLD < clock {
            return Err(format!("the last block is {} s old", clock - time));
        }
        let mainnet = self.base == MAINNET;
        let channels = store.channels_to_watch().map_err(broken)?;
        // Channels that hold money come first: a flood of free offers must not delay a
        // settlement or a withdrawal (attack review, gateway 2, finding 2).
        let (offered, live): (Vec<&Channel>, Vec<&Channel>) =
            channels.iter().partition(|c| c.stage == Stage::Offered);
        let mut addresses: Vec<Address> = live
            .iter()
            .filter_map(|c| Address::parse(&c.address))
            .collect();
        addresses.push(self.wallet.address);
        let accounts = self.accounts(&addresses).await?;
        // Our own wallet is always in a whole answer. Without it, missing channels prove nothing.
        let wallet = accounts
            .get(&self.wallet.address)
            .ok_or("the operator wallet is empty or the answer is not whole")?;
        self.gram = Some(wallet.balance);
        self.observe(store, &live, &accounts, time, mainnet)?;
        self.send(store, &accounts, wallet, gram, time).await?;
        // Then the offers: the newest ones every round, the older ones by turns, so that
        // their number cannot make a round longer than a few questions.
        if !offered.is_empty() {
            let old = offered.len().saturating_sub(NEWEST_OFFERS);
            let mut some: Vec<&Channel> = offered[old..].to_vec();
            if old > 0 {
                let start = self.offered_from % old;
                some.extend(
                    offered[..old]
                        .iter()
                        .cycle()
                        .skip(start)
                        .take(OLDER_OFFERS.min(old)),
                );
                self.offered_from = start + OLDER_OFFERS;
            }
            let addresses: Vec<Address> = some
                .iter()
                .filter_map(|c| Address::parse(&c.address))
                .collect();
            let seen = self.accounts(&addresses).await?;
            self.observe(store, &some, &seen, time, mainnet)?;
        }
        Ok(channels
            .iter()
            .any(|c| matches!(c.stage, Stage::Offered | Stage::Withdrawing)))
    }

    /// Writes down what the chain says about these channels.
    fn observe(
        &self,
        store: &Store,
        channels: &[&Channel],
        accounts: &HashMap<Address, Account>,
        time: u64,
        mainnet: bool,
    ) -> Result<(), String> {
        let broken = |e: StoreError| format!("database: {e:?}");
        for c in channels {
            let account = Address::parse(&c.address).and_then(|a| accounts.get(&a));
            let state = match account.filter(|a| a.active).map(|a| (&a.code, &a.data)) {
                None => None,
                // The code of the first testnet build is accepted on the testnet only.
                Some((code, Some(data)))
                    if *code == base64_of(channel::CODE_HASH)
                        || !mainnet && *code == base64_of(channel::OLD_CODE_HASH) =>
                {
                    match State::parse(data) {
                        Some(s) => Some(s),
                        None => continue,
                    }
                }
                // Frozen, or code or data did not come, or are not ours.
                _ => continue,
            };
            store
                .observe(&c.address, state.as_ref(), time)
                .map_err(broken)?;
        }
        Ok(())
    }

    async fn send(
        &mut self,
        store: &Store,
        accounts: &HashMap<Address, Account>,
        wallet: &Account,
        gram: Option<Rate>,
        time: u64,
    ) -> Result<(), String> {
        let seqno = match (wallet.active, &wallet.data) {
            (false, _) => 0,
            (true, Some(data)) => Wallet::seqno(data).ok_or("the operator wallet's data is odd")?,
            (true, None) => return Err("no data of the operator wallet".into()),
        };
        if let Some((number, until)) = self.order
            && seqno <= number
            && time <= until
        {
            return Ok(()); // still on its way
        }
        self.order = None;
        let tries = &self.tries;
        self.sent.retain(|channel, (_, at)| {
            time < *at + again(tries.get(channel).map_or(1, |(_, n)| *n))
        });

        let (mut messages, mut record, mut left) =
            (vec![], vec![], wallet.balance.saturating_sub(WALLET_KEEPS));
        let mut jobs = store
            .jobs(gram, self.close_timeout, time)
            .map_err(|e| format!("database: {e:?}"))?;
        self.find_strays(&mut jobs, accounts).await?;
        // A job that is not due any more worked.
        self.tries.retain(|channel, (work, _)| {
            jobs.iter().any(|j| {
                j.channel == *channel
                    && std::mem::discriminant(&j.work) == std::mem::discriminant(work)
            })
        });
        for job in jobs {
            let Some(to) = Address::parse(&job.channel) else {
                continue;
            };
            if self
                .sent
                .get(&job.channel)
                .is_some_and(|(work, _)| *work == job.work)
            {
                continue;
            }
            let usdt = job.asset == Asset::Usdt;
            let (value, body) = match job.work {
                Work::Settle(total) => (
                    if usdt {
                        channel::GAS_USDT_SETTLE
                    } else {
                        gas_to_settle(accounts.get(&to), total)
                    },
                    channel::settle(&job.session, &to, total),
                ),
                Work::Close(total) => (
                    if usdt {
                        channel::GAS_USDT_CLOSE
                    } else {
                        gas_to_close(accounts.get(&to))
                    },
                    channel::close(&job.session, &to, total),
                ),
                Work::Finish => (
                    if usdt {
                        channel::GAS_USDT_CLOSE
                    } else {
                        gas_to_close(accounts.get(&to))
                    },
                    channel::finish_close(),
                ),
                Work::Retry => (channel::GAS_USDT_SETTLE, channel::retry_payouts()),
                Work::Stray(amount) => {
                    let Some(usdt) = &self.usdt else { continue };
                    (
                        channel::GAS_STRAY,
                        channel::return_stray(&usdt.wallet_of(&to), amount),
                    )
                }
                Work::Destroy => (channel::GAS_DESTROY, channel::destroy_closed()),
            };
            let Some(rest) = left.checked_sub(value + FEE) else {
                eprintln!("chain: the operator wallet is short of GRAM, some settlements wait");
                break;
            };
            left = rest;
            messages.push(Message {
                to,
                value,
                body,
                bounce: true,
            });
            record.push((job.channel, job.work));
            if messages.len() == MOST_MESSAGES {
                break;
            }
        }
        if messages.is_empty() {
            return Ok(());
        }
        let until = time + ORDER_TTL;
        let order = self.wallet.send(&messages, seqno, until).to_boc();
        // Noted before the answer: if it gets lost, the order may still be on its way.
        self.order = Some((seqno, until));
        self.ask("message", Some(&json!({"boc": order}))).await?;
        for (channel, work) in &record {
            match work {
                Work::Stray(_) => *self.strays.entry(channel.clone()).or_default() += 1,
                Work::Destroy => _ = self.strays.remove(channel),
                // `Destroy` waits until the transfers of a `Retry` have landed.
                Work::Retry => store
                    .retried(channel, time)
                    .map_err(|e| format!("database: {e:?}"))?,
                _ => {}
            }
            let same = |w: &Work| std::mem::discriminant(w) == std::mem::discriminant(work);
            let n = match self.tries.get(channel) {
                Some((w, n)) if same(w) => n + 1,
                _ => 1,
            };
            self.tries.insert(channel.clone(), (*work, n));
        }
        self.sent.extend(
            record
                .into_iter()
                .map(|(channel, work)| (channel, (work, time))),
        );
        Ok(())
    }

    /// A destroyed channel cannot give anything back, so first we look whether USDT is left in
    /// its wallet: sent before the opening, or a return that failed.
    async fn find_strays(
        &mut self,
        jobs: &mut [Job],
        accounts: &HashMap<Address, Account>,
    ) -> Result<(), String> {
        let Some(usdt) = self.usdt.clone() else {
            return Ok(());
        };
        let mut ends = vec![];
        for (i, job) in jobs.iter().enumerate() {
            let Some(channel) = Address::parse(&job.channel) else {
                continue;
            };
            let new = accounts
                .get(&channel)
                .is_some_and(|a| a.code == base64_of(channel::CODE_HASH));
            // The last try still gets its time to arrive.
            let waits = self.sent.contains_key(&job.channel);
            let tried = !waits
                && self
                    .strays
                    .get(&job.channel)
                    .is_some_and(|n| *n >= STRAY_TRIES);
            if job.asset == Asset::Usdt && job.work == Work::Destroy && new && !tried {
                ends.push((i, usdt.wallet_of(&channel)));
            }
        }
        if ends.is_empty() {
            return Ok(());
        }
        let wallets = self
            .accounts(&ends.iter().map(|(_, w)| *w).collect::<Vec<_>>())
            .await?;
        for (i, wallet) in ends {
            let left = wallets
                .get(&wallet)
                .and_then(|a| usdt.held(a.data.as_ref()?))
                .unwrap_or(0);
            if left >= STRAY_MIN {
                jobs[i].work = Work::Stray(left);
            }
        }
        Ok(())
    }

    /// Runs for as long as the gateway does.
    pub async fn watch(mut self, app: Arc<App>, rates: Arc<Rates>) {
        loop {
            let waiting = self
                .round(&app.store, rates.gram(now()), now())
                .await
                .unwrap_or_else(|e| {
                    eprintln!("chain: {e}");
                    false
                });
            self.gram = None;
            // Somebody who presses the button now should not wait for the end of a quiet pause.
            let started = Instant::now();
            loop {
                tokio::time::sleep(BUSY).await;
                if waiting
                    || started.elapsed() >= QUIET
                    || app.store.somebody_waits().unwrap_or(false)
                {
                    break;
                }
            }
        }
    }
}

/// Forward fees of the payouts of one settlement (ops, fee wallet, referrer), and a margin.
const SETTLE_FEES: u64 = 10_000_000;
const SETTLE_MARGIN: u64 = 10_000_000;

/// GRAM to attach to a settlement of a GRAM channel up to `total`. The payouts and their fees
/// come out of the channel's own balance; many tiny top ups by hand can leave less there than
/// is owed, and then the whole settlement fails. So we add what is missing
/// (attack review, contract 1).
fn gas_to_settle(account: Option<&Account>, total: u64) -> u64 {
    let Some(a) = account else {
        return channel::GAS;
    };
    let settled = a
        .data
        .as_ref()
        .and_then(State::parse)
        .map_or(0, |s| s.settled);
    let pending = a.data.as_ref().and_then(State::parse).map_or(0, |s| s.owed);
    let owed = total.saturating_sub(settled).saturating_add(pending);
    let needed = (owed + SETTLE_FEES + SETTLE_MARGIN).saturating_sub(a.balance);
    channel::GAS.max(needed)
}

/// Many small deposits by hand can use up the reserve. Then our GRAM must fill the gap, or the
/// last payment would fail.
fn gas_to_close(account: Option<&Account>) -> u64 {
    let full = account.is_some_and(|a| {
        let state = a.data.as_ref().and_then(State::parse);
        state.is_some_and(|s| {
            a.balance >= s.deposited.saturating_sub(s.settled) + channel::GAS_CLOSE
        })
    });
    if full {
        channel::GAS_CLOSE
    } else {
        channel::GAS
    }
}

/// The API writes big numbers as text.
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}

/// The API writes hashes in base64.
fn base64_of(hash: &str) -> String {
    use base64::{Engine, prelude::BASE64_STANDARD};
    BASE64_STANDARD.encode(hex::decode(hash).expect("hex"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wallet_record_change_is_found_by_its_key() {
        let key = hex::decode(WALLET_KEY).unwrap();
        let body = |extra: &[u8]| {
            use base64::{Engine, prelude::BASE64_STANDARD};
            BASE64_STANDARD.encode([&[0x4e, 0xb1, 0xf0, 0xf9][..], &[0; 8], extra].concat())
        };
        let change = |now: u64, op: &str, b: String| json!({"now": now, "in_msg": {"opcode": op, "message_content": {"body": b}}});
        let list = json!({"transactions": [
            change(300, CHANGE_RECORD, body(&[0xaa; 32])),
            change(200, CHANGE_RECORD, body(&key)),
            change(100, CHANGE_RECORD, body(&key)),
            change(900, "0x1", body(&key)),
            change(800, CHANGE_RECORD, "!!!".into()),
        ]});
        assert_eq!(wallet_set_at(&list), 200);
        assert_eq!(wallet_set_at(&json!({})), 0);
    }

    #[test]
    fn only_plain_ton_names_are_shown() {
        assert!(is_name("psychedelics.ton"));
        assert!(is_name("sub.name-1.ton"));
        for bad in [".ton", "evil<script>.ton", "a.com", "a b.ton", "a.ton/x"] {
            assert!(!is_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_close_carries_little_unless_the_channel_lacks_gram() {
        let address = || Address {
            workchain: 0,
            hash: [1; 32],
        };
        let init = channel::Params {
            owner: address(),
            jetton_master: None,
            operator: address(),
            operator_key: [2; 32],
            session_key: [3; 32],
            fee_bps: 1200,
            nonce: 1,
            max_deposit: 1,
            ops_wallet: address(),
            fee_wallet: address(),
            referrer: None,
            close_timeout: channel::CLOSE_TIMEOUT,
        }
        .state_init();
        let mut parts = init.read();
        let (_, data) = (parts.reference().unwrap(), parts.reference().unwrap());
        assert!(State::parse(&data).is_some());
        let account = |balance| Account {
            active: true,
            balance,
            code: String::new(),
            data: Some(data.clone()),
        };
        assert_eq!(
            gas_to_close(Some(&account(channel::RESERVE))),
            channel::GAS_CLOSE
        );
        assert_eq!(
            gas_to_close(Some(&account(channel::GAS_CLOSE - 1))),
            channel::GAS
        );
        assert_eq!(gas_to_close(None), channel::GAS);
    }
}
