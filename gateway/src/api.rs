//! The API for programs, in the OpenAI format, and its keys: docs/architecture.md, 4.

use std::sync::Arc;

use axum::{
    Extension, Json,
    extract::{FromRequestParts, Path, State, rejection::JsonRejection},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::{
    asset::Asset,
    balance::{self, PayWith},
    chat::{self, Paid},
    http::{Answer, App, Error, Shared, User, bearer, error, work},
    keys::PREFIX,
    ledger::{self, Stage},
    models::{Group, Kind, Model},
    names, now,
    pricing::{Fee, Rates, dollars, exact},
    regions::Place,
    store::Account,
};

// ---- keys, on the site

#[derive(Deserialize)]
pub(crate) struct Name {
    name: String,
}

pub(crate) async fn keys(State(app): Shared, User(account): User) -> Answer {
    Ok(Json(
        json!({"keys": work(&app, move |s| s.keys(&account)).await?}),
    ))
}

/// The only answer that ever holds the key itself.
pub(crate) async fn create(
    State(app): Shared,
    User(account): User,
    body: Result<Json<Name>, JsonRejection>,
) -> Answer {
    let name = names::clean(&body?.name, names::API_KEY)?;
    let (key, secret) = work(&app, move |s| s.create_key(&account, &name, now())).await?;
    let mut answer = json!(key);
    answer["key"] = secret.into();
    Ok(Json(answer))
}

pub(crate) async fn rename(
    State(app): Shared,
    User(account): User,
    Path(id): Path<String>,
    body: Result<Json<Name>, JsonRejection>,
) -> Answer {
    let name = names::clean(&body?.name, names::API_KEY)?;
    let answer = json!({"id": id, "name": name});
    work(&app, move |s| s.rename_key(&account, &id, &name)).await?;
    Ok(Json(answer))
}

pub(crate) async fn revoke(
    State(app): Shared,
    User(account): User,
    Path(id): Path<String>,
) -> Answer {
    work(&app, move |s| s.revoke_key(&account, &id)).await?;
    Ok(Json(json!({})))
}

// ---- programs

/// The owner of a live key, and the key's id. A session of the site does not work here,
/// and a key does not work there.
pub(crate) struct Program(Account, String);

impl FromRequestParts<Arc<App>> for Program {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, Error> {
        let refuse = |code, message| error(StatusCode::UNAUTHORIZED, code, message);
        let invalid =
            "This API key is invalid or revoked. Create a new one at krimonai.ton: Profile, API.";
        let key = bearer(&parts.headers).ok_or_else(|| {
            refuse(
                "invalid_api_key",
                "There is no API key in the request. Create one at krimonai.ton: Profile, API.",
            )
        })?;
        if !key.starts_with(PREFIX) {
            return Err(refuse(
                "wrong_key_type",
                "This is not a KrimonAi API key. Use the key from your API card at krimonai.ton.",
            ));
        }
        let owner = work(app, move |s| s.key_owner(&key, now())).await?;
        owner
            .map(|(account, id)| Self(account, id))
            .ok_or_else(|| refuse("invalid_api_key", invalid))
    }
}

/// Open to guests, for the site's price list. A key that comes along must be good: programs
/// check their settings with this call.
///
/// Words (task title, description) are in the language of the key's owner; without a key in
/// English, or in `?language=` (the site asks so, in the language it shows). Aliases such as
/// `kai-code` come after the models, with `alias_of`; `groups` is ours, for the site's picker.
pub(crate) async fn models(State(app): Shared, mut parts: Parts) -> Answer {
    // A program with a key never sees closed models: they are on the site only.
    let program = parts
        .headers
        .contains_key(axum::http::header::AUTHORIZATION);
    let language = if program {
        Program::from_request_parts(&mut parts, &app)
            .await?
            .0
            .language
    } else {
        let query = parts.uri.query().unwrap_or("");
        let asked = query
            .split('&')
            .find_map(|pair| pair.strip_prefix("language="))
            .unwrap_or("en");
        ["ru", "zh"]
            .into_iter()
            .find(|l| *l == asked)
            .unwrap_or("en")
            .to_owned()
    };
    // For the site: whether the makers of GPT and Claude allow them where the visitor is now.
    let country = parts
        .extensions
        .get::<crate::countries::Country>()
        .cloned()
        .unwrap_or(crate::countries::Country::Unknown);
    let source = chat::source(&app)?;
    let rates = Rates::new(source.overhead, Fee::Standard);
    let models = &source.models;
    let card = |m: &Model, alias_of: Option<&str>, group: Option<&Group>| {
        let mut v = describe(m, &rates);
        let group = group.or_else(|| models.group_of(&m.id));
        v["task"] = json!(group.map(|g| &g.task));
        v["title"] = json!(group.map(|g| g.title.in_language(&language)));
        v["description"] = json!(m.description.as_ref().map(|d| d.in_language(&language)));
        if let Some(real) = alias_of {
            v["id"] = json!(group.map(Group::alias));
            v["alias_of"] = json!(real);
        }
        if let Some(maker) = &m.closed {
            v["site_only"] = json!(true);
            v["maker"] = json!(maker);
            v["here"] = json!(country.allows(maker));
        }
        v
    };
    let mut list: Vec<_> = models
        .all()
        .iter()
        .filter(|m| !program || m.closed.is_none())
        .map(|m| card(m, None, None))
        .collect();
    let mut groups = Vec::new();
    for g in models.groups() {
        let best = models.get(&g.best).expect("checked when the list was read");
        list.push(card(best, Some(&best.id), Some(g)));
        groups.push(json!({
            "task": g.task,
            "icon": g.icon,
            "title": g.title.in_language(&language),
            "alias": g.alias(),
            "best": g.best,
            "cheaper": g.cheaper,
            "closed": if program { None } else { g.closed.as_ref() },
        }));
    }
    Ok(Json(
        json!({"object": "list", "data": list, "groups": groups}),
    ))
}

/// Prices are ours, with everything in them, in USD for one token, or for one picture.
fn describe(m: &Model, rates: &Rates) -> Value {
    let price = |p: u64| exact(rates.token(p));
    if m.kind == Kind::Image {
        let sizes: Vec<_> = m.images.iter().map(|(s, _)| s).collect();
        let by_size: serde_json::Map<_, _> = m
            .images
            .iter()
            .map(|(s, p)| (s.clone(), json!(price(*p))))
            .collect();
        return json!({
            "id": m.id,
            "object": "model",
            "created": 0,
            "owned_by": "krimonai",
            "name": m.name,
            "kind": "image",
            "pricing": {
                "image": m.picture_price(m.default_size()).map(price),
                "image_by_size": by_size,
            },
            "sizes": sizes,
            "max_images": crate::upstream::MAX_PICTURES,
            "architecture": {"input_modalities": ["text"], "output_modalities": ["image"]},
        });
    }
    json!({
        "id": m.id,
        "object": "model",
        "created": 0,
        "owned_by": "krimonai",
        "name": m.name,
        "context_length": m.context,
        "max_output_tokens": m.max_output,
        "typical_output_tokens": m.typical_output,
        "pricing": {
            "prompt": price(m.input),
            "cached_prompt": price(m.cached_input.unwrap_or(m.input)),
            "completion": price(m.output),
        },
        "kind": "text",
        "reasoning_effort": m.reasoning,
        "reasoning_efforts": m.efforts,
        // What our API takes and gives, even if the model itself could do more.
        "architecture": {"input_modalities": ["text"], "output_modalities": ["text"]},
    })
}

/// Nothing of it is saved except the receipt. Errors speak the language of the key's owner.
pub(crate) async fn completions(
    State(app): Shared,
    Extension(place): Extension<Place>,
    Extension(visitor): Extension<crate::access::Visitor>,
    Extension(country): Extension<crate::countries::Country>,
    Program(account, key): Program,
    headers: axum::http::HeaderMap,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Error> {
    let language = account.language.clone();
    let Json(mut body) = body?;
    both_channels(&headers, &mut body);
    let (reply, result) = oneshot::channel();
    let work = {
        let language = language.clone();
        async move {
            match Paid::begin(
                app,
                account,
                place,
                visitor,
                &country,
                &body,
                Some(key),
                Kind::Text,
            )
            .await
            {
                Err(e) => drop(reply.send(Err(e))),
                Ok(paid) if body["stream"] == true => {
                    drop(body);
                    chat::stream(paid, None, reply, &language).await
                }
                Ok(paid) => {
                    let answer = paid.whole().await;
                    drop(reply.send(answer.map(|a| Json(a).into_response())));
                }
            }
        }
    };
    chat::apart(work, result)
        .await
        .map_err(|e| e.in_language(&language))
}

/// The person agreed to pay from both channels: a header for programs that cannot add a
/// field to the body.
fn both_channels(headers: &axum::http::HeaderMap, body: &mut Value) {
    let yes = |v: &axum::http::HeaderValue| {
        v.to_str()
            .is_ok_and(|v| ["true", "yes", "1"].contains(&v.trim()))
    };
    if let Some(fields) = body
        .as_object_mut()
        .filter(|_| headers.get("x-both-channels").is_some_and(yes))
    {
        fields.insert("both_channels".into(), true.into());
    }
}

/// Pictures from a text, in the OpenAI format: `{created, data: [{b64_json}]}`, and our
/// `receipt`. The pictures are in the answer only: nothing of them is kept, and no link
/// of the source gets out. A caller who hangs up meanwhile still pays for what came.
pub(crate) async fn images(
    State(app): Shared,
    Extension(place): Extension<Place>,
    Extension(visitor): Extension<crate::access::Visitor>,
    Extension(country): Extension<crate::countries::Country>,
    Program(account, key): Program,
    headers: axum::http::HeaderMap,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Error> {
    let language = account.language.clone();
    let Json(mut body) = body?;
    both_channels(&headers, &mut body);
    let (reply, result) = oneshot::channel();
    let work = async move {
        let made = async {
            let paid = Paid::begin(
                app.clone(),
                account,
                place,
                visitor,
                &country,
                &body,
                Some(key),
                Kind::Image,
            )
            .await?;
            let made = paid.pictures(None).await?;
            let data: Vec<_> = made
                .pictures
                .iter()
                .map(|p| json!({"b64_json": p.base64()}))
                .collect();
            let r = &made.receipt;
            Ok(Json(json!({
                "created": now(),
                "data": data,
                "receipt": {"id": r.id, "usd": exact(r.usd), "images": r.output},
            }))
            .into_response())
        };
        drop(reply.send(made.await));
    };
    chat::apart(work, result)
        .await
        .map_err(|e| e.in_language(&language))
}

// ---- money, for agents

/// Every channel and a sentence for the person, with links to top up on the site. Amounts
/// are text with all decimals, so a program does not need to know them.
pub(crate) async fn balance(State(app): Shared, Program(account, _): Program) -> Answer {
    // Reading the balance stays open after new Terms; the sentence says what to do.
    let stale = account.terms.as_ref() != Some(&app.terms);
    let language = account.language.clone();
    let wish = account.pays_with;
    let channels = work(&app, move |s| s.channels(&account)).await?;
    let money = balance::money(&app)?;
    let main = ledger::first(&channels, wish);
    let mut open: Vec<_> = channels.iter().filter(|c| c.stage == Stage::Open).collect();
    // The one that pays first, first.
    open.sort_by_key(|c| Some(c.asset) != main);
    let mut total = Some(0u64);
    let list: Vec<_> = open
        .iter()
        .map(|c| {
            let usd = money.rate(c.asset).map(|r| c.asset.usd(c.unspent(), r));
            total = total.zip(usd).map(|(t, u)| t.saturating_add(u));
            let mut v = balance::describe(c, money);
            v["amount"] = amount(c.asset, (c.unspent() / crate::asset::FINE) as u64).into();
            v["main"] = (Some(c.asset) == main).into();
            v
        })
        .collect();
    let links = links(&app);
    let usd = |c: &&ledger::Channel| {
        money
            .rate(c.asset)
            .map(|r| dollars(c.asset.usd(c.unspent(), r), false))
    };
    let parts: Vec<_> = open
        .iter()
        .map(|c| {
            let worth = usd(c).map_or(String::new(), |u| format!(" ≈ {u} USD"));
            let first = if Some(c.asset) == main {
                said(&language, " (main)", " (основной)", "（主要）")
            } else {
                ""
            };
            format!(
                "{} {}{worth}{first}",
                amount(c.asset, (c.unspent() / crate::asset::FINE) as u64),
                c.asset.label()
            )
        })
        .collect();
    let mut text = if parts.is_empty() {
        said(&language, "No money yet.", "Денег пока нет.", "暂无余额。").to_owned()
    } else {
        let head = said(&language, "Balance", "Баланс", "余额");
        format!("{head}: {}.", parts.join(", "))
    };
    if stale {
        text += said(
            &language,
            " Terms and Privacy were updated. Sign in again at krimonai.ton to continue.",
            " Условия и политика конфиденциальности обновлены. Войдите снова на krimonai.ton, чтобы продолжить.",
            " 条款和隐私政策已更新。请在 krimonai.ton 重新登录后继续。",
        );
    }
    if let Some(link) = links.first() {
        text += &format!(
            " {} {link}",
            said(&language, "Top up:", "Пополнить:", "充值：")
        );
    }
    Ok(Json(json!({
        "pays_with": main,
        "total_usd": total.map(|t| dollars(t, false)),
        "channels": list,
        "top_up": links,
        "message": text,
        "terms_updated": stale,
    })))
}

/// The person asked their agent to pay with the other coin first. The site's coin button
/// does the same.
pub(crate) async fn pay_with(
    State(app): Shared,
    Program(account, _): Program,
    body: Result<Json<PayWith>, JsonRejection>,
) -> Answer {
    let asset = body
        .map_err(|_| {
            error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "Send {\"asset\": \"usdt\"} or {\"asset\": \"gram\"}.",
            )
        })?
        .0
        .asset;
    let language = account.language.clone();
    let who = account.clone();
    let channels = work(&app, move |s| {
        s.pay_with(&who, asset)?;
        s.channels(&who)
    })
    .await?;
    let has = channels
        .iter()
        .any(|c| c.asset == asset && c.stage == Stage::Open);
    let links = links(&app);
    let label = asset.label();
    let mut text = if has {
        match language.as_str() {
            "ru" => format!("Теперь запросы оплачиваются сначала из {label}."),
            "zh" => format!("现在请求将优先使用 {label} 支付。"),
            _ => format!("From now on requests are paid from {label} first."),
        }
    } else {
        match language.as_str() {
            "ru" => {
                format!("{label} теперь основной, но канала {label} ещё нет: пока платит другой.")
            }
            "zh" => format!("{label} 已设为主要，但还没有 {label} 通道：暂时由另一个支付。"),
            _ => format!(
                "{label} is the main one now, but there is no {label} channel yet: the other one pays meanwhile."
            ),
        }
    };
    if let (false, Some(link)) = (has, links.first()) {
        text += &format!(
            " {} {link}",
            said(&language, "Open it:", "Открыть:", "开通：")
        );
    }
    Ok(Json(
        json!({"pays_with": asset, "has_channel": has, "top_up": links, "message": text}),
    ))
}

/// The balance page under every address of the site.
fn links(app: &App) -> Vec<String> {
    app.site.iter().map(|s| format!("{s}#/balance")).collect()
}

fn said<'a>(language: &str, en: &'a str, ru: &'a str, zh: &'a str) -> &'a str {
    match language {
        "ru" => ru,
        "zh" => zh,
        _ => en,
    }
}

/// Whole units as a coin amount, such as 2.71263 for 2 712 630 millionths of a USDT.
fn amount(asset: Asset, units: u64) -> String {
    let places = match asset {
        Asset::Gram => 9,
        Asset::Usdt => 6,
    };
    let one = 10u64.pow(places);
    let text = format!(
        "{}.{:0width$}",
        units / one,
        units % one,
        width = places as usize
    );
    text.trim_end_matches('0').trim_end_matches('.').into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_have_all_decimals_and_no_tail() {
        assert_eq!(amount(Asset::Usdt, 2_712_630), "2.71263");
        assert_eq!(amount(Asset::Usdt, 3_000_000), "3");
        assert_eq!(amount(Asset::Gram, 1), "0.000000001");
        assert_eq!(amount(Asset::Gram, 0), "0");
    }
}
