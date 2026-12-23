//! The money of the channels: what is in them, held and charged.
//! Rules: docs/gateway-plan.md, "Slice 4".
//!
//! The chain says what was deposited and settled; everything charged is counted here.
//! A request first holds the most it can cost, so requests at the same time never
//! spend the same money. A voucher is signed only to settle, for the exact total.

use ed25519_dalek::SigningKey;
use rusqlite::{OptionalExtension, Row, Transaction, params};
use serde::Serialize;

use crate::{
    asset::{Asset, FINE, ONE_USD, Rate},
    channel::State,
    pricing::{Fee, Quote, Refusal, USD, Usage},
    random,
    store::{Account, Answer, Message, Result, Store, StoreError, add},
};

/// This much unsettled is worth a settlement.
pub const SETTLE_AT: u64 = USD;
/// A channel that could not be settled for so long takes no new requests.
const STUCK: u64 = 30 * 60;
/// No request runs longer than 15 minutes; an older hold was forgotten.
const LONGEST: u64 = 30 * 60;
/// After a close, transfers may still come back for a while.
const COMING_BACK: u64 = 5 * 60;
/// An account missing from the chain so many times in a row is gone.
const MISSES: u32 = 3;
/// The same when nobody asked for a close. Then a faulty answer is more likely.
const MISSES_OPEN: u32 = 30;
/// Time for an `Activate` sent in the last second to show up.
const LATE: u64 = 15 * 60;
/// The owner may be faster than we are, and block times differ a little.
const FINISH_AFTER: u64 = 30;
const MONTH: u64 = 30 * 24 * 3600;
/// Free open-and-close cycles without a paid request, per month (architecture 3.3).
const FREE_CYCLES: u32 = 3;
/// Offers of one account in an hour.
const OFFERS: u32 = 20;
/// Offers of one account that wait for their money: one per coin, like open channels.
pub const OFFERS_WAITING: u32 = 2;
/// Our gas for a cooperative close, in nanoGRAM (contracts-spec 11).
const CLOSE_GAS: u64 = 1_800_000;
const CLOSE_GAS_USDT: u64 = 6_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    /// Address given out, nothing on the chain yet.
    Offered,
    Open,
    /// The person pressed Withdraw all.
    Withdrawing,
    /// The owner closes without us; the 24 hours run.
    Forced,
    /// USDT is paid out; the GRAM reserve is still there.
    Closed,
    Gone,
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Stage::Offered => "offered",
            Stage::Open => "open",
            Stage::Withdrawing => "withdrawing",
            Stage::Forced => "forced",
            Stage::Closed => "closed",
            Stage::Gone => "gone",
        }
    }

    fn parse(name: &str) -> Self {
        [
            Stage::Offered,
            Stage::Open,
            Stage::Withdrawing,
            Stage::Forced,
            Stage::Closed,
        ]
        .into_iter()
        .find(|s| s.name() == name)
        .unwrap_or(Stage::Gone)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub address: String,
    pub asset: Asset,
    pub fee_bps: u16,
    pub max_deposit: u64,
    pub stage: Stage,
    pub valid_until: u64,
    pub params: [u8; 32],
    pub deposited: u64,
    pub settled: u64,
    /// In fine parts, like `held`.
    pub charged: u128,
    pub held: u128,
    pub closed_at: Option<u64>,
    /// When the owner asked the contract to close without us.
    pub closing_at: Option<u64>,
    unpaid: bool,
    missing: u32,
    due_since: Option<u64>,
    due_units: u64,
    /// When `Retry` was last sent.
    retried_at: Option<u64>,
}

const CHANNEL: &str = "SELECT address, asset, fee_bps, max_deposit, state, valid_until, params_hash, deposited, settled,
    charged, charged_rest, closed_at, unpaid, missing, due_since, due_units,
    (SELECT coalesce(sum(units), 0) FROM holds WHERE channel = address),
    (SELECT coalesce(sum(rest), 0) FROM holds WHERE channel = address), closing_at, retried_at FROM channels";

fn fine(units: u64, rest: u64) -> u128 {
    units as u128 * FINE + rest as u128
}

/// Back into the two columns. Amounts beyond 64 bits do not fit a channel.
fn split(fine: u128) -> Result<(i64, i64)> {
    let units = i64::try_from(fine / FINE).map_err(|_| StoreError::NotFound)?;
    Ok((units, (fine % FINE) as i64))
}

impl Channel {
    fn read(r: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            address: r.get(0)?,
            asset: asset(&r.get::<_, String>(1)?),
            fee_bps: r.get(2)?,
            max_deposit: r.get(3)?,
            stage: Stage::parse(&r.get::<_, String>(4)?),
            valid_until: r.get(5)?,
            params: r.get(6)?,
            deposited: r.get(7)?,
            settled: r.get(8)?,
            charged: fine(r.get(9)?, r.get(10)?),
            closed_at: r.get(11)?,
            unpaid: r.get(12)?,
            missing: r.get(13)?,
            due_since: r.get(14)?,
            due_units: r.get::<_, Option<u64>>(15)?.unwrap_or(0),
            held: fine(r.get(16)?, r.get(17)?),
            closing_at: r.get(18)?,
            retried_at: r.get(19)?,
        })
    }

    /// Fine parts that nothing has used or holds.
    pub fn available(&self) -> u128 {
        fine(self.deposited, 0).saturating_sub(self.charged + self.held)
    }

    /// Fine parts that nothing has used. People see this one: what an answer holds for its
    /// longest form is still theirs, and most of it is free again a moment later.
    pub fn unspent(&self) -> u128 {
        fine(self.deposited, 0).saturating_sub(self.charged)
    }

    /// Whole units to ask for in a settlement.
    fn total(&self) -> u64 {
        ((self.charged / FINE) as u64).min(self.deposited)
    }

    /// Settlements do not go through: no new debts until they do.
    fn stuck(&self, now: u64) -> bool {
        self.due_since.is_some_and(|since| now > since + STUCK)
    }
}

pub struct Offer<'a> {
    pub address: &'a str,
    pub asset: Asset,
    pub fee: Fee,
    pub max_deposit: u64,
    pub params: [u8; 32],
    pub session: &'a SigningKey,
    /// Account of the one who gets a share, and the share.
    pub referrer: Option<(&'a str, u16)>,
    pub valid_until: u64,
}

/// Money set aside for one request. It ends in `charge` or `release`.
#[derive(Clone, Debug, PartialEq)]
pub struct Hold {
    id: i64,
    pub asset: Asset,
    pub fee: Fee,
    pub rate: Rate,
    pub quote: Quote,
    /// pUSD held in this channel: all of `quote.hold`, unless `more` pays the rest.
    usd: u64,
    /// When neither channel is enough alone: the first one gives all it has, this one the rest.
    pub more: Option<Part>,
}

/// The second channel's share of a request.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    id: i64,
    pub asset: Asset,
    pub rate: Rate,
    usd: u64,
}

#[derive(Debug, PartialEq)]
pub enum NoMoney {
    /// No open channel.
    NoChannel,
    /// Every channel is short. `left` in pUSD, per asset that could be counted.
    Short {
        needed: u64,
        left: Vec<(Asset, u64)>,
    },
    ContextTooLong(Refusal),
    /// There is GRAM, but its rate is not known now.
    NoRate,
    /// Settlements of the channel do not go through at the moment.
    Paused,
    /// Only both channels together are enough. pUSD: about what it costs, and what each has.
    BothNeeded {
        needed: u64,
        main: (Asset, u64),
        other: (Asset, u64),
    },
}

/// The price of a finished request and what it was for.
#[derive(Clone, Debug, Default)]
pub struct Bill {
    /// pUSD. The prompt's part is a part of it.
    pub usd: u64,
    pub usd_input: u64,
    pub used: Usage,
    /// Our id of the model.
    pub model: String,
    /// Id of the API key that asked; None for the site.
    pub key: Option<String>,
}

/// What a request cost, for the person.
#[derive(Clone, Debug, PartialEq)]
pub struct Receipt {
    pub id: String,
    pub at: u64,
    pub model: String,
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    /// pUSD.
    pub usd: u64,
    pub usd_input: u64,
    pub asset: Asset,
    pub rate: Rate,
    /// Units of the asset. The receipts of a channel add up to its total exactly.
    pub units: u64,
    pub channel: String,
    /// Paid on the chain already.
    pub settled: bool,
    pub by_api: bool,
    /// None when the key was revoked.
    pub key_name: Option<String>,
    /// What the second channel paid, if one did. `usd` above is the whole price.
    pub also: Option<Paid>,
}

/// The second channel's line of a receipt.
#[derive(Clone, Debug, PartialEq)]
pub struct Paid {
    pub asset: Asset,
    pub rate: Rate,
    pub units: u64,
    pub usd: u64,
    pub channel: String,
}

const RECEIPT: &str = "SELECT c.receipt, c.created_at, c.model, c.input, c.cached, c.output, c.usd + coalesce(p.usd, 0),
    c.usd_input, h.asset, c.rate, c.units, c.channel,
    (h.state IN ('closed', 'gone') OR h.settled > 0 AND c.total <= h.settled)
    AND (p.id IS NULL OR ph.state IN ('closed', 'gone') OR ph.settled > 0 AND p.total <= ph.settled),
    c.api_key IS NOT NULL, k.name, c.id, ph.asset, p.rate, p.units, p.usd, p.channel
    FROM charges c JOIN channels h ON h.address = c.channel LEFT JOIN api_keys k ON k.id = c.api_key
    LEFT JOIN charges p ON p.part_of = c.id LEFT JOIN channels ph ON ph.address = p.channel";

impl Receipt {
    fn read(r: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get(0)?,
            at: r.get(1)?,
            model: r.get(2)?,
            input: r.get(3)?,
            cached: r.get(4)?,
            output: r.get(5)?,
            usd: r.get(6)?,
            usd_input: r.get(7)?,
            asset: asset(&r.get::<_, String>(8)?),
            rate: r.get(9)?,
            units: r.get(10)?,
            channel: r.get(11)?,
            settled: r.get(12)?,
            by_api: r.get(13)?,
            key_name: r.get(14)?,
            also: match r.get::<_, Option<String>>(16)? {
                None => None,
                Some(a) => Some(Paid {
                    asset: asset(&a),
                    rate: r.get(17)?,
                    units: r.get(18)?,
                    usd: r.get(19)?,
                    channel: r.get(20)?,
                }),
            },
        })
    }
}

pub(crate) fn receipt_of(tx: &Transaction, charge: i64) -> Result<Receipt> {
    Ok(tx.query_row(
        &format!("{RECEIPT} WHERE c.id = ?1"),
        [charge],
        Receipt::read,
    )?)
}

fn asset(name: &str) -> Asset {
    if name == "gram" {
        Asset::Gram
    } else {
        Asset::Usdt
    }
}

/// Which open channel a request tries first: the person's choice, otherwise the one
/// opened first. `channels` come newest first.
pub fn first(channels: &[Channel], wish: Option<Asset>) -> Option<Asset> {
    let open = || {
        channels
            .iter()
            .filter(|c| c.stage == Stage::Open)
            .map(|c| c.asset)
    };
    open().find(|a| Some(*a) == wish).or(open().next_back())
}

/// How many receipts one page has.
const PAGE: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Work {
    Settle(u64),
    Close(u64),
    /// The owner's 24 hours are over: the money goes to them without another confirmation.
    Finish,
    Retry,
    /// USDT the channel never counted. `chain` finds it before `Destroy`; `jobs` never asks for it.
    Stray(u64),
    Destroy,
}

/// A message that the operator wallet has to send.
pub struct Job {
    pub channel: String,
    pub asset: Asset,
    pub work: Work,
    pub session: SigningKey,
}

impl Store {
    /// A new channel's address goes to the person only after this.
    pub fn offer(&self, account: &Account, o: &Offer, now: u64) -> Result<()> {
        let sealed = self.vault().seal_session(o.address, &o.session.to_bytes());
        self.tx(|tx| {
            // One that waits for its 24 hours pays for nothing any more, so it is not in the way.
            // An offer that has not expired counts like an open channel: otherwise the
            // 100 USD cap could be used once per offer (attack review, gateway 4).
            let alive: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM channels WHERE account_id = ?1 AND asset = ?2
                    AND (state IN ('open', 'withdrawing')
                        OR state = 'offered' AND valid_until > ?3))",
                params![account.id, o.asset.name(), now],
                |r| r.get(0),
            )?;
            if alive {
                return Err(StoreError::ChannelExists);
            }
            let waiting: u32 = tx.query_row(
                "SELECT count(*) FROM channels WHERE account_id = ?1 AND state = 'offered' AND valid_until > ?2",
                params![account.id, now],
                |r| r.get(0),
            )?;
            if waiting >= OFFERS_WAITING {
                return Err(StoreError::TooManyOffers);
            }
            let offers: u32 = tx.query_row(
                "SELECT count(*) FROM channels WHERE account_id = ?1 AND opened_at IS NULL AND created_at > ?2",
                params![account.id, now.saturating_sub(3600)],
                |r| r.get(0),
            )?;
            if offers >= OFFERS {
                return Err(StoreError::TooManyOffers);
            }
            tx.execute(
                "INSERT INTO channels (address, account_id, asset, fee_bps, max_deposit, params_hash, session_key,
                    created_at, valid_until, referrer, referrer_bps)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    o.address,
                    account.id,
                    o.asset.name(),
                    o.fee.bps(),
                    o.max_deposit,
                    o.params,
                    sealed,
                    now,
                    o.valid_until,
                    o.referrer.map(|r| r.0),
                    o.referrer.map_or(0, |r| r.1)
                ],
            )?;
            Ok(())
        })
    }

    /// Whether any request of this account was ever charged.
    pub fn has_paid(&self, account: &Account) -> Result<bool> {
        self.tx(|tx| {
            Ok(tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM charges c JOIN channels h ON h.address = c.channel
                    WHERE h.account_id = ?1)",
                [&account.id],
                |r| r.get(0),
            )?)
        })
    }

    /// The account's channels that still matter, newest first.
    pub fn channels(&self, account: &Account) -> Result<Vec<Channel>> {
        self.tx(|tx| of_account(tx, &account.id))
    }

    pub fn channel(&self, account: &Account, address: &str) -> Result<Channel> {
        self.channels(account)?
            .into_iter()
            .find(|c| c.address == address)
            .ok_or(StoreError::NotFound)
    }

    /// Everything that the chain may still change.
    pub fn channels_to_watch(&self) -> Result<Vec<Channel>> {
        self.tx(|tx| {
            let mut q = tx.prepare(&format!("{CHANNEL} WHERE state <> 'gone' ORDER BY rowid"))?;
            Ok(q.query_map([], Channel::read)?
                .collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Whether a person waits for the chain: an opening or a return is on its way.
    pub fn somebody_waits(&self) -> Result<bool> {
        self.tx(|tx| {
            let sql =
                "SELECT EXISTS (SELECT 1 FROM channels WHERE state IN ('offered', 'withdrawing'))";
            Ok(tx.query_row(sql, [], |r| r.get(0))?)
        })
    }

    // ---- paid requests

    /// Holds money for one request in the first channel that has enough: the one that `first`
    /// names, then the other asset. `quote` gets the channel's fee and its free money in pUSD.
    /// If only both together are enough: `NoMoney::BothNeeded`, the person must agree first.
    /// The outer error is the database's.
    pub fn hold(
        &self,
        account: &Account,
        first: Option<Asset>,
        gram: Option<Rate>,
        quote: impl Fn(Fee, u64) -> std::result::Result<Quote, Refusal>,
        now: u64,
    ) -> Result<std::result::Result<Hold, NoMoney>> {
        self.hold_from(account, first, gram, quote, false, now)
    }

    /// The same; `both`: the person agreed to pay from both channels if one is not enough.
    pub fn hold_from(
        &self,
        account: &Account,
        first: Option<Asset>,
        gram: Option<Rate>,
        quote: impl Fn(Fee, u64) -> std::result::Result<Quote, Refusal>,
        both: bool,
        now: u64,
    ) -> Result<std::result::Result<Hold, NoMoney>> {
        self.tx(|tx| {
            let Chosen { channel: c, rate, quote, more } = match choose(tx, account, first, gram, quote, both, now)? {
                Ok(chosen) => chosen,
                Err(e) => return Ok(Err(e)),
            };
            let put = |c: &Channel, fine: u128, usd: u64, rate: Rate| -> Result<i64> {
                let (units, rest) = split(fine)?;
                tx.execute(
                    "INSERT INTO holds (channel, units, rest, usd, rate, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![c.address, units, rest, usd, rate, now],
                )?;
                Ok(tx.last_insert_rowid())
            };
            let fee = Fee::from_bps(c.fee_bps);
            let Some((other, other_rate)) = more else {
                let id = put(&c, c.asset.fine_up(quote.hold, rate), quote.hold, rate)?;
                return Ok(Ok(Hold { id, asset: c.asset, fee, rate, quote: quote.clone(), usd: quote.hold, more: None }));
            };
            // All of the first, the rest from the second. Both are rounded in the person's favour
            // only as far as the channel has it.
            let usd = c.asset.usd(c.available(), rate).min(quote.hold);
            let id = put(&c, c.asset.fine_up(usd, rate).min(c.available()), usd, rate)?;
            let rest = quote.hold - usd;
            let part = put(&other, other.asset.fine_up(rest, other_rate).min(other.available()), rest, other_rate)?;
            let more = Part { id: part, asset: other.asset, rate: other_rate, usd: rest };
            Ok(Ok(Hold { id, asset: c.asset, fee, rate, quote, usd, more: Some(more) }))
        })
    }

    /// The same without holding anything: for the line under the input.
    #[allow(clippy::type_complexity)]
    pub fn would_hold(
        &self,
        account: &Account,
        first: Option<Asset>,
        gram: Option<Rate>,
        quote: impl Fn(Fee, u64) -> std::result::Result<Quote, Refusal>,
        now: u64,
    ) -> Result<std::result::Result<(Asset, Quote, Option<Asset>), NoMoney>> {
        self.tx(|tx| {
            let chosen = choose(tx, account, first, gram, quote, true, now)?;
            Ok(chosen.map(|c| {
                (
                    c.channel.asset,
                    c.quote,
                    c.more.map(|(other, _)| other.asset),
                )
            }))
        })
    }

    /// Nothing was delivered.
    pub fn release(&self, hold: &Hold) -> Result<()> {
        self.tx(|tx| {
            tx.execute("DELETE FROM holds WHERE id = ?1", [hold.id])?;
            if let Some(more) = &hold.more {
                tx.execute("DELETE FROM holds WHERE id = ?1", [more.id])?;
            }
            Ok(())
        })
    }

    /// The request is over: never more than was held is charged, at the rate of its start.
    /// The answer is saved in the same step. If its chat is gone, the charge stays.
    /// From two channels: the first pays up to what it held, the second the rest.
    pub fn charge(
        &self,
        hold: &Hold,
        bill: &Bill,
        answer: Option<&Answer>,
        now: u64,
    ) -> Result<(Receipt, Option<Message>)> {
        self.tx(|tx| {
            let usd = bill.usd.min(hold.quote.hold);
            let first = usd.min(hold.usd);
            let id = debit(tx, hold.id, first, Some(bill), None, now)?;
            if let Some(more) = &hold.more {
                let rest = (usd - first).min(more.usd);
                debit(tx, more.id, rest, None, Some(id), now)?;
            }
            let message = match answer.map(|a| add(self, tx, a, id, now)).transpose() {
                Err(StoreError::NotFound) => None,
                other => other?,
            };
            Ok((receipt_of(tx, id)?, message))
        })
    }

    /// Newest first, and whether there are more. `before` is the last receipt of the page before.
    pub fn receipts(
        &self,
        account: &Account,
        before: Option<&str>,
    ) -> Result<(Vec<Receipt>, bool)> {
        self.tx(|tx| {
            let before = match before {
                None => i64::MAX,
                Some(id) => tx.query_row(
                    &format!("{RECEIPT} WHERE c.receipt = ?1 AND h.account_id = ?2 AND c.part_of IS NULL"),
                    [id, &account.id],
                    |r| r.get(15),
                ).optional()?.ok_or(StoreError::NotFound)?,
            };
            let mut q = tx.prepare(&format!("{RECEIPT} WHERE h.account_id = ?1 AND c.id < ?2 AND c.part_of IS NULL ORDER BY c.id DESC LIMIT ?3"))?;
            let mut list = q
                .query_map(params![account.id, before, PAGE + 1], Receipt::read)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let more = list.len() > PAGE;
            list.truncate(PAGE);
            Ok((list, more))
        })
    }

    pub fn receipt(&self, account: &Account, id: &str) -> Result<Receipt> {
        self.tx(|tx| {
            tx.query_row(
                &format!(
                    "{RECEIPT} WHERE c.receipt = ?1 AND h.account_id = ?2 AND c.part_of IS NULL"
                ),
                [id, &account.id],
                Receipt::read,
            )
            .optional()?
            .ok_or(StoreError::NotFound)
        })
    }

    pub fn pay_with(&self, account: &Account, asset: Asset) -> Result<()> {
        self.tx(|tx| {
            tx.execute(
                "UPDATE accounts SET pays_with = ?2 WHERE id = ?1",
                [&account.id, asset.name()],
            )?;
            Ok(())
        })
    }

    // ---- the end of a channel

    /// Withdraw all: no new requests from now on, the close goes out when the running
    /// ones are over. Pressing it twice changes nothing.
    pub fn withdraw(&self, account: &Account, address: &str, now: u64) -> Result<()> {
        self.tx(|tx| {
            let mine = "address = ?1 AND account_id = ?2";
            let done = tx.execute(
                &format!("UPDATE channels SET state = 'withdrawing', withdrawn_at = ?3 WHERE {mine} AND state = 'open'"),
                params![address, account.id, now],
            )?;
            let known: bool = tx.query_row(
                &format!("SELECT EXISTS (SELECT 1 FROM channels WHERE {mine} AND state IN ('withdrawing', 'forced', 'closed'))"),
                params![address, account.id],
                |r| r.get(0),
            )?;
            if done == 1 || known { Ok(()) } else { Err(StoreError::NotFound) }
        })
    }

    /// What the chain shows for a channel at the chain's time `now`. None: no such account.
    pub fn observe(&self, address: &str, seen: Option<&State>, now: u64) -> Result<()> {
        self.tx(|tx| {
            let c = one(tx, address)?;
            let Some(s) = seen else {
                let gone = match c.stage {
                    Stage::Offered => now > c.valid_until + LATE,
                    Stage::Open => c.missing + 1 >= MISSES_OPEN,
                    _ => c.missing + 1 >= MISSES,
                };
                if gone && c.stage == Stage::Open {
                    eprintln!("chain: an open channel is gone, though we did not close it");
                }
                tx.execute("UPDATE channels SET missing = missing + 1 WHERE address = ?1", [address])?;
                return if gone { end(tx, address, Stage::Gone, now) } else { Ok(()) };
            };
            if s.params != c.params {
                eprintln!("chain: an account at a channel's address holds something else");
                return Ok(());
            }
            tx.execute("UPDATE channels SET missing = 0 WHERE address = ?1", [address])?;
            if s.closed() {
                tx.execute(
                    "UPDATE channels SET closed_at = ?2, unpaid = ?3 WHERE address = ?1",
                    params![address, s.close_requested_at, s.unpaid()],
                )?;
                return if c.stage == Stage::Closed { Ok(()) } else { end(tx, address, Stage::Closed, now) };
            }
            if !s.active {
                // A contract whose Activate came too late stays empty for good.
                let late = c.stage == Stage::Offered && now > c.valid_until + LATE;
                return if late { end(tx, address, Stage::Gone, now) } else { Ok(()) };
            }
            // An old answer never takes anything back.
            let settled = s.settled.max(c.settled);
            tx.execute(
                "UPDATE channels SET deposited = ?2, settled = ?3, opened_at = coalesce(opened_at, ?4),
                 closing_at = ?5 WHERE address = ?1",
                params![address, s.deposited.max(c.deposited), settled, now, s.closing().then_some(s.close_requested_at)],
            )?;
            if c.due_since.is_some() && (c.charged / FINE) as u64 <= settled.saturating_add(c.due_units.saturating_sub(1)) {
                tx.execute("UPDATE channels SET due_since = NULL, due_units = NULL WHERE address = ?1", [address])?;
            } else if settled > c.settled && c.due_since.is_some() {
                // It went through, but more was spent meanwhile.
                tx.execute("UPDATE channels SET due_since = ?2 WHERE address = ?1", params![address, now])?;
            }
            let stage = match c.stage {
                Stage::Offered | Stage::Open if s.closing() => Stage::Forced,
                Stage::Offered => Stage::Open,
                same => same,
            };
            tx.execute("UPDATE channels SET state = ?2 WHERE address = ?1", params![address, stage.name()])?;
            Ok(())
        })
    }

    /// `Retry` was sent to this channel at `now`: its transfers need time before `Destroy`.
    pub fn retried(&self, address: &str, now: u64) -> Result<()> {
        self.tx(|tx| {
            tx.execute(
                "UPDATE channels SET retried_at = ?2 WHERE address = ?1",
                params![address, now],
            )?;
            Ok(())
        })
    }

    /// Everything the operator wallet should send now. The same job comes again
    /// until the chain shows that it is done; the contract refuses doubles.
    /// `wait`: seconds an owner waits when closing without us.
    pub fn jobs(&self, gram: Option<Rate>, wait: u32, now: u64) -> Result<Vec<Job>> {
        self.tx(|tx| {
            tx.execute(
                "DELETE FROM holds WHERE created_at < ?1",
                [now.saturating_sub(LONGEST)],
            )?;
            let mut q = tx.prepare(&format!(
                "{CHANNEL} WHERE state NOT IN ('offered', 'gone') ORDER BY rowid"
            ))?;
            let all = q
                .query_map([], Channel::read)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut jobs = vec![];
            // A channel whose owner waits for the forced close comes first: a long line of
            // others must never keep its money back (attack review, contract 1).
            let (forced, rest): (Vec<_>, Vec<_>) =
                all.into_iter().partition(|c| c.stage == Stage::Forced);
            for c in forced.into_iter().chain(rest) {
                let over = c.closed_at.is_some_and(|at| now > at + COMING_BACK);
                let work = match c.stage {
                    Stage::Open if c.due_since.is_some() && c.total() > c.settled => {
                        Work::Settle(c.total())
                    }
                    Stage::Forced if c.total() > c.settled => Work::Settle(c.total()),
                    // Not a second earlier: we do not shorten the wait (Denis, 2026-12-19).
                    Stage::Forced
                        if c.held == 0
                            && c.closing_at
                                .is_some_and(|at| now > at + wait as u64 + FINISH_AFTER) =>
                    {
                        Work::Finish
                    }
                    Stage::Withdrawing if c.held == 0 => {
                        Work::Close((c.total() + close_gas(tx, &c, gram, now)?).min(c.deposited))
                    }
                    Stage::Closed if over && c.unpaid => Work::Retry,
                    // The transfers of a `Retry` are on their way; a bounce that lands on a
                    // destroyed contract would lose the money.
                    Stage::Closed
                        if over && c.retried_at.is_none_or(|at| now > at + COMING_BACK) =>
                    {
                        Work::Destroy
                    }
                    _ => continue,
                };
                let sealed: Vec<u8> = tx.query_row(
                    "SELECT session_key FROM channels WHERE address = ?1",
                    [&c.address],
                    |r| r.get(0),
                )?;
                let session =
                    SigningKey::from_bytes(&*self.vault().open_session(&c.address, &sealed)?);
                jobs.push(Job {
                    channel: c.address,
                    asset: c.asset,
                    work,
                    session,
                });
            }
            Ok(jobs)
        })
    }
}

/// A nonsense number of the source must not stop the charge.
/// Charges `usd` to the channel of one hold and ends the hold. `bill`: the receipt's tokens,
/// for the first part only. A second part of nothing leaves no row.
fn debit(
    tx: &Transaction,
    hold: i64,
    usd: u64,
    bill: Option<&Bill>,
    part_of: Option<i64>,
    now: u64,
) -> Result<i64> {
    let (address, most, rate): (String, u64, Rate) = tx
        .query_row(
            "SELECT channel, usd, rate FROM holds WHERE id = ?1",
            [hold],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or(StoreError::NotFound)?;
    tx.execute("DELETE FROM holds WHERE id = ?1", [hold])?;
    if part_of.is_some() && usd == 0 {
        return Ok(0);
    }
    let c = one(tx, &address)?;
    let usd = usd.min(most);
    let charged = c.charged + c.asset.fine_down(usd, rate);
    let units = (charged / FINE - c.charged / FINE) as u64;
    let (whole, rest) = split(charged)?;
    tx.execute(
        "UPDATE channels SET charged = ?2, charged_rest = ?3 WHERE address = ?1",
        params![address, whole, rest],
    )?;
    let none = Bill::default();
    let b = bill.unwrap_or(&none);
    tx.execute(
        "INSERT INTO charges (channel, usd, rate, units, created_at, receipt, model, input, cached, output,
            usd_input, total, api_key, part_of) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            address,
            usd,
            rate,
            units,
            now,
            hex::encode(random::<16>()),
            b.model,
            count(b.used.input),
            count(b.used.cached),
            count(b.used.output),
            // Of the whole price, which the receipt shows.
            b.usd_input.min(b.usd),
            whole,
            b.key,
            part_of
        ],
    )?;
    let id = tx.last_insert_rowid();
    let unsettled = charged.saturating_sub(fine(c.settled, 0));
    if c.due_since.is_none() && c.asset.usd(unsettled, rate) >= SETTLE_AT {
        tx.execute(
            "UPDATE channels SET due_since = ?2, due_units = ?3 WHERE address = ?1",
            params![address, now, c.asset.units(SETTLE_AT, rate)],
        )?;
    }
    Ok(id)
}

fn count(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}

/// The channel that pays for a request, and a second one if the first is not enough alone.
struct Chosen {
    channel: Channel,
    rate: Rate,
    quote: Quote,
    more: Option<(Channel, Rate)>,
}

/// The channel that pays for a request, its rate and the quote. If no channel is enough
/// alone but two together are, both: the person's choice first.
fn choose(
    tx: &Transaction,
    account: &Account,
    wish: Option<Asset>,
    gram: Option<Rate>,
    quote: impl Fn(Fee, u64) -> std::result::Result<Quote, Refusal>,
    both: bool,
    now: u64,
) -> Result<std::result::Result<Chosen, NoMoney>> {
    let mut open = of_account(tx, &account.id)?;
    let first = first(&open, wish);
    open.retain(|c| c.stage == Stage::Open);
    open.sort_by_key(|c| Some(c.asset) != first);
    let (mut left, mut short, mut needs, mut no_rate, mut stuck) =
        (vec![], vec![], None::<u64>, false, false);
    for c in open {
        if c.stuck(now) {
            stuck = true;
            continue;
        }
        let Some(rate) = rate_of(c.asset, gram) else {
            no_rate |= c.available() >= FINE;
            continue;
        };
        let free = c.asset.usd(c.available(), rate);
        match quote(Fee::from_bps(c.fee_bps), free) {
            Ok(quote) => {
                return Ok(Ok(Chosen {
                    channel: c,
                    rate,
                    quote,
                    more: None,
                }));
            }
            Err(Refusal::NotEnoughMoney { needed, .. }) => {
                needs = Some(needs.map_or(needed, |n| n.min(needed)));
                left.push((c.asset, free));
                short.push((c, rate, free));
            }
            Err(long) => return Ok(Err(NoMoney::ContextTooLong(long))),
        }
    }
    // Together, if both take the same fee: a request has one price.
    if let [(a, ra, fa), (b, rb, fb)] = &short[..]
        && a.fee_bps == b.fee_bps
        && *fa > 0
        && let Ok(quote) = quote(Fee::from_bps(a.fee_bps), fa.saturating_add(*fb))
    {
        if !both {
            let needed = needs.unwrap_or(quote.estimate);
            return Ok(Err(NoMoney::BothNeeded {
                needed,
                main: (a.asset, *fa),
                other: (b.asset, *fb),
            }));
        }
        return Ok(Ok(Chosen {
            channel: a.clone(),
            rate: *ra,
            quote,
            more: Some((b.clone(), *rb)),
        }));
    }
    Ok(Err(match needs {
        _ if no_rate => NoMoney::NoRate,
        _ if stuck => NoMoney::Paused,
        Some(needed) => NoMoney::Short { needed, left },
        None => NoMoney::NoChannel,
    }))
}

fn rate_of(asset: Asset, gram: Option<Rate>) -> Option<Rate> {
    match asset {
        Asset::Gram => gram,
        Asset::Usdt => Some(ONE_USD),
    }
}

fn one(tx: &Transaction, address: &str) -> Result<Channel> {
    tx.query_row(
        &format!("{CHANNEL} WHERE address = ?1"),
        [address],
        Channel::read,
    )
    .optional()?
    .ok_or(StoreError::NotFound)
}

fn of_account(tx: &Transaction, account: &str) -> Result<Vec<Channel>> {
    let mut q = tx.prepare(&format!(
        "{CHANNEL} WHERE account_id = ?1 AND state NOT IN ('offered', 'gone') ORDER BY rowid DESC"
    ))?;
    Ok(q.query_map([account], Channel::read)?
        .collect::<rusqlite::Result<_>>()?)
}

fn end(tx: &Transaction, address: &str, stage: Stage, now: u64) -> Result<()> {
    tx.execute(
        "UPDATE channels SET state = ?2, ended_at = coalesce(ended_at, ?3), due_since = NULL WHERE address = ?1",
        params![address, stage.name(), now],
    )?;
    Ok(())
}

/// Closing is free, except for a wallet that keeps opening and closing without using it.
fn close_gas(tx: &Transaction, c: &Channel, gram: Option<Rate>, now: u64) -> Result<u64> {
    let unused = "NOT EXISTS (SELECT 1 FROM charges WHERE channel = address)";
    let cycles: Option<u32> = tx
        .query_row(
            &format!(
                "SELECT (SELECT count(*) FROM channels WHERE account_id = this.account_id AND address <> this.address
                    AND withdrawn_at > ?2 AND {unused})
                 FROM channels this WHERE address = ?1 AND NOT EXISTS (SELECT 1 FROM charges WHERE channel = this.address)"
            ),
            params![c.address, now.saturating_sub(MONTH)],
            |r| r.get(0),
        )
        .optional()?;
    if cycles.is_none_or(|n| n < FREE_CYCLES) {
        return Ok(0);
    }
    Ok(match c.asset {
        Asset::Gram => CLOSE_GAS,
        // Without a rate it is free once more.
        Asset::Usdt => gram.map_or(0, |r| {
            Asset::Usdt.units(Asset::Gram.usd(fine(CLOSE_GAS_USDT, 0), r), ONE_USD)
        }),
    })
}
