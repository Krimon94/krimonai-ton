//! The person's money on the site: open a channel, top it up, take everything back.
//! The gateway only prepares messages; the person's wallet sends them (TON Connect).

use std::{collections::HashSet, sync::Arc};

use axum::{
    Extension, Json,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
};
use ed25519_dalek::SigningKey;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    asset::{Asset, FINE, ONE_USD, Rate},
    cell::Cell,
    chain::Lookup,
    channel::{self, Jetton, Params},
    http::{Answer, App, Error, Shared, User, error, work},
    ledger::{self, Channel, Offer, Stage},
    now,
    pricing::{Fee, USD, dollars},
    random,
    rate::Rates,
    regions::Place,
    ton::Address,
};

/// Per channel, until the contract has had an audit (architecture 3.6).
/// A cent of room below 1 USD, because the site rounds and the rate moves.
const MIN: u64 = USD * 99 / 100;
const MAX: u64 = 100 * USD;
/// The wallet's question is open for less time than our `Activate` is good, so a
/// deposit never arrives too late.
const ASK_TTL: u64 = 5 * 60;

/// What channels need from the configuration.
pub struct Money {
    /// Signs `Activate`; the same key as the operator wallet's.
    pub key: SigningKey,
    pub operator: Address,
    /// Gets the cost of the models.
    pub ops_wallet: Address,
    /// Gets the fee of all channels, GRAM and USDT (Denis, 2026-12-21: no swap).
    pub treasury: Address,
    pub usdt: Jetton,
    /// Wallets that pay no fee, as `Address` prints them.
    pub exempt: HashSet<String>,
    pub rates: Arc<Rates>,
    pub testnet: bool,
    /// Seconds an owner waits when closing without us. 24 hours, shorter only in a test.
    pub close_timeout: u32,
    /// Reads what is in a person's wallet. None: nobody is told beforehand.
    pub lookup: Option<Lookup>,
}

pub(crate) fn no_rate() -> Error {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "gram_rate_unavailable",
        "The GRAM rate is not available right now. Your money is safe. Try again in a few minutes or use USDT.",
    )
}

pub(crate) fn money(app: &App) -> Result<&Money, Error> {
    app.money.as_ref().ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "payments_unavailable",
            "Payments do not work right now.",
        )
    })
}

impl Money {
    pub(crate) fn rate(&self, asset: Asset) -> Option<Rate> {
        match asset {
            Asset::Gram => self.rates.gram(now()),
            Asset::Usdt => Some(ONE_USD),
        }
    }

    /// One message for the wallet, in the form TON Connect takes.
    fn message(&self, to: &Address, amount: u64, init: Option<&Cell>, body: &Cell) -> Value {
        let mut m = json!({"address": to.friendly(self.testnet), "amount": amount.to_string(), "payload": body.to_boc()});
        if let Some(init) = init {
            m["stateInit"] = init.to_boc().into();
        }
        m
    }
}

pub(crate) fn describe(c: &Channel, money: &Money) -> Value {
    // When the owner may take the next step without us.
    let asked = match c.stage {
        Stage::Forced => c.closing_at,
        Stage::Closed => c.closed_at,
        _ => None,
    };
    let units = (c.unspent() / FINE) as u64;
    json!({
        "id": c.address,
        "address": Address::parse(&c.address).map(|a| a.friendly(money.testnet)),
        "asset": c.asset,
        "stage": c.stage,
        "deposited": c.deposited,
        "available": units,
        "available_usd": money.rate(c.asset).map(|r| dollars(c.asset.usd(c.unspent(), r), false)),
        "room": if c.stage == Stage::Open { c.max_deposit.saturating_sub(c.deposited) } else { 0 },
        "fee_bps": c.fee_bps,
        "ready_at": asked.map(|at| at + money.close_timeout as u64),
    })
}

/// Amounts are whole units: nanoGRAM and millionths of a USDT.
/// `pays_with`: the channel that the next request tries first.
pub(crate) async fn show(State(app): Shared, User(account): User) -> Answer {
    let wish = account.pays_with;
    let channels = work(&app, move |s| s.channels(&account)).await?;
    let money = money(&app)?;
    let total = channels
        .iter()
        .filter(|c| c.stage == Stage::Open)
        .map(|c| money.rate(c.asset).map(|r| c.asset.usd(c.unspent(), r)))
        .try_fold(0u64, |sum, usd| Some(sum.saturating_add(usd?)));
    Ok(Json(json!({
        "channels": channels.iter().map(|c| describe(c, money)).collect::<Vec<_>>(),
        "pays_with": ledger::first(&channels, wish),
        // Unknown while there is GRAM without a rate.
        "total_usd": total.map(|t| dollars(t, false)),
        "gram_rate": money.rate(Asset::Gram).map(|r| r as f64 / ONE_USD as f64),
    })))
}

/// What the wallet holds, so the site can say before the payment that something is missing.
/// Null when the chain does not answer: then the wallet itself will say it.
pub(crate) async fn wallet(State(app): Shared, User(account): User) -> Answer {
    let money = money(&app)?;
    let owner = Address::parse(&account.address);
    let seen = match (&money.lookup, owner) {
        (Some(l), Some(owner)) => l.balance(&owner, &money.usdt).await.ok(),
        _ => None,
    };
    Ok(Json(
        json!({"gram": seen.map(|s| s.0), "usdt": seen.map(|s| s.1)}),
    ))
}

#[derive(Deserialize)]
pub(crate) struct PayWith {
    pub(crate) asset: Asset,
}

/// The coin button. It counts for the site and for programs, until it is changed.
pub(crate) async fn pay_with(
    State(app): Shared,
    User(account): User,
    body: Result<Json<PayWith>, JsonRejection>,
) -> Answer {
    let Json(PayWith { asset }) = body?;
    work(&app, move |s| s.pay_with(&account, asset)).await?;
    Ok(Json(json!({"pays_with": asset})))
}

#[derive(Deserialize)]
pub(crate) struct Open {
    asset: Asset,
    /// Units of the asset. USDT itself follows as a top up, once the channel is open.
    amount: u64,
}

/// The amount in this asset, and the most a channel may hold.
fn check(asset: Asset, amount: u64, rate: Rate) -> Result<u64, Error> {
    let usd = asset.usd(amount as u128 * FINE, rate);
    if !(MIN..=MAX).contains(&usd) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "amount_out_of_range",
            "The amount must be between 1 and 100 USD.",
        ));
    }
    Ok(asset.units(MAX, rate))
}

pub(crate) async fn open(
    State(app): Shared,
    Extension(place): Extension<Place>,
    Extension(crate::access::Visitor(visitor)): Extension<crate::access::Visitor>,
    User(account): User,
    body: Result<Json<Open>, JsonRejection>,
) -> Answer {
    let Json(Open { asset, amount }) = body?;
    if let Some(reason) = app.blocked(&account, place) {
        return Err(reason);
    }
    // Accounts are free, and every offer is looked at on the chain for a while: one place
    // may not make many of them. Unknown places (the `.ton` way) share a larger count.
    if !app.limits.allow_hourly(
        "offer",
        visitor,
        crate::access::OFFERS_PER_PLACE,
        crate::access::OFFERS_UNKNOWN,
        now(),
    ) {
        return Err(crate::store::StoreError::TooManyOffers.into());
    }
    let money = money(&app)?;
    let comment = comment(&account.language);
    let max_deposit = check(asset, amount, money.rate(asset).ok_or_else(no_rate)?)?;
    let owner = Address::parse(&account.address)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "not_found", "No such wallet."))?;
    let fee = if money.exempt.contains(&account.address) {
        Fee::Exempt
    } else {
        Fee::Standard
    };
    let inviter = work(&app, {
        let account = account.clone();
        move |s| {
            let Some(inviter) = s.inviter(&account)? else {
                return Ok(None);
            };
            Ok(Some((inviter, crate::referrals::SHARE)))
        }
    })
    .await?;
    // Without a fee there is nothing to share.
    let referrer = if fee == Fee::Exempt {
        None
    } else {
        app.referrer(inviter)
    };
    let (inviter, referrer) = referrer.unzip();
    let share = referrer.as_ref().map_or(0, |r| r.bps);
    let session = SigningKey::from_bytes(&random());
    let usdt = asset == Asset::Usdt;
    let init = Params {
        owner,
        jetton_master: usdt.then_some(money.usdt.master),
        operator: money.operator,
        operator_key: money.key.verifying_key().to_bytes(),
        session_key: session.verifying_key().to_bytes(),
        fee_bps: fee.bps(),
        nonce: u64::from_be_bytes(random()),
        max_deposit,
        ops_wallet: money.ops_wallet,
        fee_wallet: money.treasury,
        referrer,
        close_timeout: money.close_timeout,
    }
    .state_init();
    let address = channel::address_of(&init);
    let now = now();
    let valid_until = now + channel::ACTIVATE_TTL;
    let jetton_wallet = usdt.then(|| money.usdt.wallet_of(&address));
    let activate = channel::activate(
        &money.key,
        &address,
        jetton_wallet.as_ref(),
        valid_until,
        money.testnet,
    );
    let params = channel::params_hash(&init).expect("we made it");
    let id = address.to_string();
    work(&app, {
        let id = id.clone();
        move |s| {
            let referrer = inviter.as_deref().map(|i| (i, share));
            s.offer(
                &account,
                &Offer {
                    address: &id,
                    asset,
                    fee,
                    max_deposit,
                    params,
                    session: &session,
                    referrer,
                    valid_until,
                },
                now,
            )
        }
    })
    .await?;
    let value = channel::RESERVE + if usdt { channel::GAS_DESTROY } else { amount };
    let mut messages = vec![money.message(&address, value, Some(&init), &activate)];
    if usdt {
        // One confirmation for both (Denis, 2026-12-20). The contract opens after one hop, the
        // USDT comes after three; see contracts-spec, "Ordering risk".
        let body = money.usdt.deposit(&owner, &address, amount, comment);
        messages.push(money.message(
            &money.usdt.wallet_of(&owner),
            channel::GAS_DEPOSIT,
            None,
            &body,
        ));
    }
    Ok(Json(json!({
        "id": id,
        "valid_until": now + ASK_TTL,
        "messages": messages,
    })))
}

/// What the person's wallet shows beside a USDT payment. Public for ever (Denis, 2026-12-20).
fn comment(language: &str) -> &'static str {
    match language {
        "ru" => "Пополнение баланса krimonai.ton",
        "zh" => "krimonai.ton 余额充值",
        _ => "Balance top-up krimonai.ton",
    }
}

#[derive(Deserialize)]
pub(crate) struct TopUp {
    id: String,
    amount: u64,
}

pub(crate) async fn top_up(
    State(app): Shared,
    Extension(place): Extension<Place>,
    User(account): User,
    body: Result<Json<TopUp>, JsonRejection>,
) -> Answer {
    let Json(TopUp { id, amount }) = body?;
    if let Some(reason) = app.blocked(&account, place) {
        return Err(reason);
    }
    let money = money(&app)?;
    let owner = Address::parse(&account.address);
    let comment = comment(&account.language);
    let c = work(&app, move |s| s.channel(&account, &id)).await?;
    if c.stage != Stage::Open {
        return Err(error(
            StatusCode::CONFLICT,
            "withdrawing",
            "This balance is being withdrawn. Wait until it ends.",
        ));
    }
    let rate = money.rate(c.asset).ok_or_else(no_rate)?;
    check(c.asset, amount, rate)?;
    // The contract refuses a smaller GRAM top up (error 113) and keeps part of each for gas.
    if c.asset == Asset::Gram && amount < channel::MIN_TOP_UP {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "amount_out_of_range",
            "A top-up of GRAM must be at least 0.01 GRAM.",
        ));
    }
    // The coin cap was fixed at the rate of the opening; when the coin has become dearer,
    // what is in the channel plus this top-up must still be worth at most 100 USD now.
    let worth = c
        .asset
        .usd((c.deposited as u128 + amount as u128) * FINE, rate);
    if amount > c.max_deposit.saturating_sub(c.deposited) || worth > MAX {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "deposit_cap",
            "Over its life one balance takes up to 100 USD. Withdraw it and open a new one to add more.",
        ));
    }
    let (Some(owner), Some(to)) = (owner, Address::parse(&c.address)) else {
        return Err(error(
            StatusCode::NOT_FOUND,
            "not_found",
            "This does not exist.",
        ));
    };
    let message = match c.asset {
        Asset::Gram => money.message(&to, amount, None, &channel::top_up()),
        Asset::Usdt => {
            let body = money.usdt.deposit(&owner, &to, amount, comment);
            money.message(
                &money.usdt.wallet_of(&owner),
                channel::GAS_DEPOSIT,
                None,
                &body,
            )
        }
    };
    Ok(Json(
        json!({"id": c.address, "valid_until": now() + ASK_TTL, "messages": [message]}),
    ))
}

#[derive(Deserialize)]
pub(crate) struct Withdraw {
    id: String,
}

/// Always works, also for an account that may not spend any more. The wallet confirms nothing.
pub(crate) async fn withdraw(
    State(app): Shared,
    User(account): User,
    body: Result<Json<Withdraw>, JsonRejection>,
) -> Answer {
    let Json(Withdraw { id }) = body?;
    work(&app, move |s| s.withdraw(&account, &id, now())).await?;
    Ok(Json(json!({})))
}
