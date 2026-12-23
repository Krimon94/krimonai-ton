//! The price of GRAM in USD, from three independent sources (Denis, 2026-12-19).
//!
//! It counts only while at least two fresh sources agree: the middle one and those
//! within 3% of it. Of these the highest is used, which is the best for the person
//! who pays. Otherwise GRAM channels take no new requests until the sources agree.

use std::{sync::Mutex, time::Duration};

use serde_json::Value;

use crate::{
    asset::{ONE_USD, Rate},
    now, web,
};

const FRESH: u64 = 10 * 60;
const EVERY: Duration = Duration::from_secs(60);
const APART: u128 = 3; // per cent

const SOURCES: [(&str, &str); 3] = [
    (
        "swap.coffee",
        "https://tokens.swap.coffee/api/v3/jettons/0:0000000000000000000000000000000000000000000000000000000000000000",
    ),
    (
        "tonapi",
        "https://tonapi.io/v2/rates?tokens=ton&currencies=usd",
    ),
    (
        "kraken",
        "https://api.kraken.com/0/public/Ticker?pair=TONUSD",
    ),
];

/// Where the price stands in each answer.
fn price(source: usize, answer: &Value) -> Option<Rate> {
    let path = [
        "/market_stats/price_usd",
        "/rates/TON/prices/USD",
        "/result/TONUSD/c/0",
    ][source];
    let usd = answer.pointer(path)?;
    let usd = usd.as_f64().or_else(|| usd.as_str()?.parse().ok())?;
    // A price outside this is a mistake of the source.
    (0.001..1000.0)
        .contains(&usd)
        .then(|| (usd * ONE_USD as f64).round() as Rate)
}

/// The price that enough sources agree on.
fn agreed(mut prices: Vec<Rate>) -> Option<Rate> {
    prices.sort_unstable();
    let close = |a: Rate, b: Rate| a.abs_diff(b) as u128 * 100 <= APART * a.min(b) as u128;
    match prices[..] {
        [a, b] => close(a, b).then_some(b),
        [_, b, c] if close(b, c) => Some(c),
        [a, b, _] => close(a, b).then_some(b),
        _ => None,
    }
}

#[derive(Default)]
pub struct Rates {
    seen: Mutex<[Option<(Rate, u64)>; 3]>,
}

impl Rates {
    pub fn set(&self, source: usize, rate: Rate, now: u64) {
        self.seen.lock().unwrap_or_else(|e| e.into_inner())[source] = Some((rate, now));
    }

    /// None: GRAM channels wait.
    pub fn gram(&self, now: u64) -> Option<Rate> {
        let seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        agreed(
            seen.iter()
                .flatten()
                .filter(|(_, at)| now.saturating_sub(*at) <= FRESH)
                .map(|(rate, _)| *rate)
                .collect(),
        )
    }

    async fn ask(&self, web: &web::Json, source: usize) {
        let (name, url) = SOURCES[source];
        match web
            .ask(url, None)
            .await
            .and_then(|a| price(source, &a).ok_or("no price in the answer".into()))
        {
            Ok(rate) => self.set(source, rate, now()),
            Err(e) => eprintln!("GRAM rate, {name}: {e}"),
        }
    }

    /// Runs for as long as the gateway does.
    pub async fn watch(&self, web: web::Json) {
        let mut tick = tokio::time::interval(EVERY);
        loop {
            tick.tick().await;
            tokio::join!(self.ask(&web, 0), self.ask(&web, 1), self.ask(&web, 2));
            if self.gram(now()).is_none() {
                eprintln!("GRAM rate: the sources are silent or do not agree, GRAM channels wait");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_sources_must_agree() {
        for (prices, rate) in [
            (vec![755, 757, 756], Some(757)),
            (vec![755, 757, 1200], Some(757)), // one is wrong
            (vec![100, 755, 757], Some(757)),
            (vec![755, 757], Some(757)), // one is silent
            (vec![755, 900], None),
            (vec![755], None),
            (vec![], None),
            (vec![500, 750, 1000], None),
            (vec![1000, 1025, 1050], Some(1050)), // both neighbours of the middle one count
        ] {
            assert_eq!(agreed(prices.clone()), rate, "{prices:?}");
        }
    }

    #[test]
    fn old_prices_do_not_count() {
        let r = Rates::default();
        r.set(0, 755, 1000);
        r.set(1, 757, 1000 + FRESH);
        assert_eq!(r.gram(1000 + FRESH), Some(757));
        assert_eq!(r.gram(1001 + FRESH), None);
    }

    #[test]
    fn prices_are_found_in_the_answers() {
        // Cut from real answers, 2026-12-19.
        let answers = [
            r#"{"symbol":"GRAM","market_stats":{"price_usd":0.7553144841832355}}"#,
            r#"{"rates":{"TON":{"prices":{"USD":0.7566460123925645},"diff_24h":{"USD":"-0.23%"}}}}"#,
            r#"{"result":{"TONUSD":{"a":["0.7590000","396","396.000"],"c":["0.7580000","653.32790"]}},"error":[]}"#,
        ];
        let found: Vec<_> = answers
            .iter()
            .enumerate()
            .map(|(i, a)| price(i, &serde_json::from_str(a).unwrap()))
            .collect();
        assert_eq!(
            found,
            [Some(755_314_484), Some(756_646_012), Some(758_000_000)]
        );
        assert_eq!(
            price(2, &serde_json::json!({"result": {"TONUSD": {"c": ["0"]}}})),
            None
        );
        assert_eq!(price(2, &serde_json::json!({})), None);
    }
}
