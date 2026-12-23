//! Referral links: docs/architecture.md, 3.5. The gateway keeps who invited whom until
//! a channel is made; from then on the contract itself pays the referrer.

use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::Deserialize;
use serde_json::json;

use crate::{
    asset::Asset,
    channel::Referrer,
    http::{Answer, App, Shared, User, work},
    now,
    store::{Account, Result, Store},
    ton::Address,
};

/// Out of our fee, in hundredths of a per cent of the models' cost.
pub(crate) const SHARE: u16 = 200;
/// The end of an address as wallets show it. Longer when somebody has the same end.
const CODE: usize = 6;
const MONTH: u64 = 30 * 24 * 3600;

/// Comes with each payout (contracts-spec 5), in the referrer's language.
fn comment(language: &str) -> &'static str {
    match language {
        "ru" => "Реферальный доход сервиса krimonai.ton",
        "zh" => "krimonai.ton 推荐收益",
        _ => "Referral income from krimonai.ton",
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Stats {
    /// Accounts that came with the link.
    pub invited: u64,
    /// Of them: paid for something in the last 30 days.
    pub active: u64,
    /// Units that the contracts have sent.
    pub paid_gram: u64,
    pub paid_usdt: u64,
}

impl App {
    /// Who gets a share of a new channel: the inviter and their share.
    pub(crate) fn referrer(&self, inviter: Option<(Account, u16)>) -> Option<(String, Referrer)> {
        let (inviter, bps) = inviter.filter(|(i, _)| !self.listed.contains(&i.address))?;
        let referrer = Referrer {
            address: Address::parse(&inviter.address)?,
            bps,
            comment: comment(&inviter.language).into(),
        };
        Some((inviter.id, referrer))
    }
}

impl Store {
    /// The account's own code, made when it is first asked for. It never changes.
    pub fn referral_code(&self, account: &Account) -> Result<String> {
        self.tx(|tx| code_of(tx, &account.id, &account.address))
    }

    /// The first link counts, and only before the first channel. Anything else changes nothing,
    /// and nobody is told: the answer must not say which codes exist.
    pub fn invited_by(&self, account: &Account, code: &str) -> Result<()> {
        self.tx(|tx| {
            tx.execute(
                "UPDATE accounts SET invited_by = (SELECT id FROM accounts WHERE code = ?2)
                 WHERE id = ?1 AND invited_by IS NULL AND code IS NOT ?2
                 AND NOT EXISTS (SELECT 1 FROM channels WHERE account_id = ?1 AND opened_at IS NOT NULL)",
                params![account.id, code],
            )?;
            Ok(())
        })
    }

    pub fn inviter(&self, account: &Account) -> Result<Option<Account>> {
        self.tx(|tx| {
            let found = tx.query_row(
                "SELECT i.id, i.wallet_address, i.language FROM accounts a JOIN accounts i ON i.id = a.invited_by WHERE a.id = ?1",
                [&account.id],
                |r| Ok(Account { id: r.get(0)?, address: r.get(1)?, language: r.get(2)?, terms: None, pays_with: None }),
            );
            Ok(found.optional()?)
        })
    }

    pub fn referral_stats(&self, account: &Account, now: u64) -> Result<Stats> {
        self.tx(|tx| {
            let invited = tx.query_row("SELECT count(*) FROM accounts WHERE invited_by = ?1", [&account.id], |r| r.get(0))?;
            let active = tx.query_row(
                "SELECT count(DISTINCT h.account_id) FROM charges c JOIN channels h ON h.address = c.channel
                 JOIN accounts a ON a.id = h.account_id WHERE a.invited_by = ?1 AND c.created_at > ?2",
                params![account.id, now.saturating_sub(MONTH)],
                |r| r.get(0),
            )?;
            Ok(Stats {
                invited,
                active,
                paid_gram: paid(tx, &account.id, Asset::Gram)?,
                paid_usdt: paid(tx, &account.id, Asset::Usdt)?,
            })
        })
    }
}

pub(crate) fn code_of(tx: &Transaction, account: &str, address: &str) -> Result<String> {
    let known: Option<String> =
        tx.query_row("SELECT code FROM accounts WHERE id = ?1", [account], |r| {
            r.get(0)
        })?;
    if let Some(code) = known {
        return Ok(code);
    }
    let full = Address::parse(address).map_or(address.into(), |a| a.plain());
    for length in CODE..=full.len() {
        let code = &full[full.len() - length..];
        if tx.execute(
            "UPDATE OR IGNORE accounts SET code = ?2 WHERE id = ?1",
            params![account, code],
        )? == 1
        {
            return Ok(code.into());
        }
    }
    unreachable!("whole addresses differ")
}

/// What the contract computes: the cost inside the settled sum, times the share. A channel that
/// we closed settled everything charged, but it was gone before we could read that.
pub(crate) fn paid(tx: &Transaction, referrer: &str, asset: Asset) -> Result<u64> {
    let mut q = tx.prepare(
        "SELECT CASE WHEN state IN ('closed', 'gone') AND withdrawn_at IS NOT NULL THEN max(charged, settled) ELSE settled END,
         fee_bps, referrer_bps FROM channels WHERE referrer = ?1 AND asset = ?2 AND opened_at IS NOT NULL",
    )?;
    let rows = q.query_map(
        params![referrer, if asset == Asset::Gram { "gram" } else { "usdt" }],
        |r| {
            Ok((
                r.get::<_, u64>(0)?,
                r.get::<_, u64>(1)?,
                r.get::<_, u64>(2)?,
            ))
        },
    )?;
    let mut sum = 0u64;
    for row in rows {
        let (units, fee, share) = row?;
        sum += (units as u128 * share as u128 / (10_000 + fee as u128)) as u64;
    }
    Ok(sum)
}

// ---- the site

pub(crate) async fn show(State(app): Shared, User(account): User) -> Answer {
    let (share, code, s) = work(&app, move |s| {
        Ok((
            SHARE,
            s.referral_code(&account)?,
            s.referral_stats(&account, now())?,
        ))
    })
    .await?;
    Ok(Json(json!({
        "code": code,
        "share_bps": share,
        "invited": s.invited,
        "active": s.active,
        "paid": {"gram": s.paid_gram, "usdt": s.paid_usdt},
    })))
}

#[derive(Deserialize)]
pub(crate) struct Came {
    code: String,
}

pub(crate) async fn came(
    State(app): Shared,
    User(account): User,
    body: std::result::Result<Json<Came>, JsonRejection>,
) -> Answer {
    let Json(Came { code }) = body?;
    if (CODE..=48).contains(&code.len()) {
        work(&app, move |s| s.invited_by(&account, &code)).await?;
    }
    Ok(Json(json!({})))
}
