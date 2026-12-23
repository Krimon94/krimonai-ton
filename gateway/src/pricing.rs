//! What a request costs: `(upstream + overhead) x 1.12` (docs/architecture.md 4.4).
//!
//! Money is a whole number of pUSD (one millionth of a micro-USD); there is no
//! floating point. Rounding:
//! - Everything is multiplied first and divided once, so nothing is rounded twice.
//! - What is shown and held before a request is rounded up.
//! - What is charged after it is rounded down: never above cost + 12%.
//! - Nobody is charged more than was held for the request.
//!
//! Turning USD into units of a channel's asset belongs to `channels` (slice 4).

use serde_json::Value;

use crate::models::Model;

pub const USD: u64 = 1_000_000_000_000;

/// 10 000 is 100%, as in the contract.
const ONE: u128 = 10_000;
/// Held on top of the price, because the prompt is counted only roughly.
const MARGIN: u128 = 1_500;
/// Overhead above 100% is a typing error.
pub const MAX_OVERHEAD: u32 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fee {
    Standard,
    /// Wallets on the owner's private list pay cost only (architecture 3.4.1).
    Exempt,
}

impl Fee {
    /// The fee a channel was opened with stays for its life.
    pub fn from_bps(bps: u16) -> Self {
        if bps == 0 { Fee::Exempt } else { Fee::Standard }
    }

    /// The same number goes into the channel's `Activate`.
    pub fn bps(self) -> u16 {
        match self {
            Fee::Standard => 1_200,
            Fee::Exempt => 0,
        }
    }
}

/// How prices are made for one account.
#[derive(Clone, Copy)]
pub struct Rates {
    /// Our chain and swap costs, as a share of the upstream cost. 100 is 1%.
    overhead: u32,
    fee: Fee,
}

/// Tokens of one request. `cached` is a part of `input`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    /// The source sent no numbers, so we counted ourselves.
    pub counted_here: bool,
}

/// What a request may cost, before it is sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    /// With an answer of usual length. For the line under the input.
    pub estimate: u64,
    /// The worst case, with the margin. The voucher covers it.
    pub hold: u64,
    /// The longest answer that `hold` pays for.
    pub max_tokens: u64,
}

#[derive(Debug, PartialEq)]
pub enum Refusal {
    NotEnoughMoney { needed: u64, available: u64 },
    ContextTooLong { input: u64, limit: u64 },
}

impl Rates {
    pub fn new(overhead: u32, fee: Fee) -> Self {
        Self {
            overhead: overhead.min(MAX_OVERHEAD),
            fee,
        }
    }

    /// `input`: tokens of the prompt, see `count`. `asked`: the caller's own limit for
    /// the answer. `available`: money that no other request holds.
    pub fn quote(
        &self,
        m: &Model,
        input: u64,
        asked: Option<u64>,
        available: u64,
    ) -> Result<Quote, Refusal> {
        if input >= m.context {
            return Err(Refusal::ContextTooLong {
                input,
                limit: m.context,
            });
        }
        let longest = asked
            .unwrap_or(m.max_output)
            .clamp(1, m.max_output)
            .min(m.context - input);
        let usual = m.typical_output.min(longest);
        let cost = |output: u64| tokens(input, m.input) + tokens(output, m.output);
        let (all, held) = (self.factor(), self.factor() * (ONE + MARGIN));

        let needed = up(cost(usual) * held, SCALE * ONE);
        if needed > available {
            return Err(Refusal::NotEnoughMoney { needed, available });
        }
        // The largest answer whose hold, rounded up, still fits.
        let affordable =
            (available as u128 * SCALE * ONE / held - tokens(input, m.input)) / m.output as u128;
        let max_tokens = longest.min(narrow(affordable));
        Ok(Quote {
            estimate: up(cost(usual) * all, SCALE),
            hold: up(cost(max_tokens) * held, SCALE * ONE),
            max_tokens,
        })
    }

    /// The final price. `hold` is the limit even if the source reports more tokens.
    pub fn charge(&self, m: &Model, used: &Usage, hold: u64) -> u64 {
        let cached = used.cached.min(used.input);
        let cost = tokens(used.input - cached, m.input)
            + tokens(cached, m.cached_input.unwrap_or(m.input))
            + tokens(used.output, m.output);
        narrow(cost * self.factor() / SCALE).min(hold)
    }

    /// `n` pictures at `price` pUSD each: `price x n x (1 + overhead) x 1.12`. The price is
    /// known before, so no margin; the estimate and the hold are the same. `max_tokens` is
    /// the number of pictures.
    pub fn pictures(&self, price: u64, n: u64, available: u64) -> Result<Quote, Refusal> {
        let hold = up(price as u128 * n as u128 * self.factor(), SCALE);
        if hold > available {
            return Err(Refusal::NotEnoughMoney {
                needed: hold,
                available,
            });
        }
        Ok(Quote {
            estimate: hold,
            hold,
            max_tokens: n,
        })
    }

    /// Only the pictures that came, rounded down, never above the hold.
    pub fn charge_pictures(&self, price: u64, came: u64, hold: u64) -> u64 {
        narrow(price as u128 * came as u128 * self.factor() / SCALE).min(hold)
    }

    /// Our price of one token that costs `price` at the source, rounded up.
    pub fn token(&self, price: u64) -> u64 {
        up(price as u128 * self.factor(), SCALE)
    }

    /// Overhead and fee together, in units of 1 / SCALE.
    fn factor(&self) -> u128 {
        (ONE + self.overhead as u128) * (ONE + self.fee.bps() as u128)
    }
}

const SCALE: u128 = ONE * ONE;

/// Fits: 2^64 tokens at the highest price (2^30) times all factors stay below 2^128.
fn tokens(n: u64, price: u64) -> u128 {
    n as u128 * price as u128
}

fn up(n: u128, divisor: u128) -> u64 {
    narrow(n.div_ceil(divisor))
}

fn narrow(n: u128) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Dollars with two decimals, for messages.
pub fn dollars(amount: u64, round_up: bool) -> String {
    let cent = USD / 100;
    let cents = if round_up {
        amount.div_ceil(cent)
    } else {
        amount / cent
    };
    format!("{}.{:02}", cents / 100, cents % 100)
}

/// Dollars to the last digit, for receipts and price lists.
pub fn exact(amount: u64) -> String {
    let text = format!("{}.{:012}", amount / USD, amount % USD);
    text.trim_end_matches('0').trim_end_matches('.').into()
}

// ---- counting tokens without the model's own tokenizer
//
// Two counts, both in quarters of a token. `quarters` is the fair one: a person pays by
// it when the source sends no numbers. `most` is for the hold: no model should need
// more than it plus `MARGIN`, because above the hold we pay.

/// A usual number of tokens: a Latin letter, a digit or a sign is 1/4, a letter of
/// another alphabet 1/2, a Chinese character or an emoji 1.
pub fn quarters(text: &str) -> u64 {
    text.chars()
        .map(|c| match c as u32 {
            0..0x80 => 1,
            0x80..0x2E80 => 2,
            _ => 4,
        })
        .sum()
}

/// The number of the model that needs the most. The weights are fitted to real numbers
/// of five models on about 50 kinds of text (docs/gateway-plan.md, "Counting the prompt").
pub fn most(text: &str) -> u64 {
    let mut before = '\n';
    text.chars()
        .map(|c| {
            let last = std::mem::replace(&mut before, c);
            match c {
                // Random letters, as in base64: each change of case starts a token.
                'A'..='Z' if last.is_ascii_lowercase() => 6,
                'a'..='z' | 'A'..='Z' if last.is_ascii_digit() => 3,
                'a'..='z' | 'A'..='Z' | ' ' | '\t' => 1,
                '0'..='9' => 4,
                '\n' => 2,
                '\0'..='\x7f' => 3,
                // Latin letters with accents.
                ..'\u{370}' => 5,
                // Greek, Cyrillic.
                ..'\u{48A}' => 2,
                // Cyrillic letters outside the Slavic languages, Armenian.
                ..'\u{590}' => 4,
                // Hebrew, Arabic.
                ..'\u{900}' => 4,
                // Scripts of India.
                ..'\u{E00}' => 7,
                // Thai, Georgian, symbols.
                ..'\u{2E80}' => 5,
                // Korean.
                '\u{AC00}'..'\u{D7B0}' => 5,
                ..'\u{10000}' => 4,
                // Emoji.
                _ => 12,
            }
        })
        .sum()
}

/// Tokens in a part of a request, by one of the two counts: every name and value counts.
pub fn count(v: &Value, by: fn(&str) -> u64) -> u64 {
    fn walk(v: &Value, by: fn(&str) -> u64) -> u64 {
        match v {
            Value::String(s) => by(s),
            Value::Array(a) => a.iter().map(|v| walk(v, by)).sum(),
            Value::Object(o) => o.iter().map(|(k, v)| by(k) + walk(v, by)).sum(),
            _ => 4,
        }
    }
    walk(v, by).div_ceil(4)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::models::Models;

    fn models() -> Models {
        Models::parse(include_str!("../models.example.json")).unwrap_or_else(|e| panic!("{e}"))
    }

    fn used(input: u64, cached: u64, output: u64) -> Usage {
        Usage {
            input,
            cached,
            output,
            counted_here: false,
        }
    }

    #[test]
    fn the_formula() {
        let models = models();
        let m = models.get("kai-example").unwrap(); // 0.25 in, 0.05 cached, 1.00 out
        let million = used(1_000_000, 0, 1_000_000);
        // (1.25 + 4%) x 1.12
        assert_eq!(
            Rates::new(400, Fee::Standard).charge(m, &million, u64::MAX),
            USD * 1456 / 1000
        );
        assert_eq!(
            Rates::new(400, Fee::Exempt).charge(m, &million, u64::MAX),
            USD * 130 / 100
        );
        assert_eq!(
            Rates::new(0, Fee::Exempt).charge(m, &used(1_000_000, 400_000, 0), u64::MAX),
            USD * 17 / 100
        );
        // More cached tokens than tokens: the source is wrong, all of them count as cached.
        assert_eq!(
            Rates::new(0, Fee::Exempt).charge(m, &used(1_000_000, u64::MAX, 0), u64::MAX),
            USD * 5 / 100
        );
        // Without a price for cached tokens they cost the same as others.
        let small = models.get("kai-example-small").unwrap();
        assert_eq!(
            Rates::new(0, Fee::Exempt).charge(small, &used(1_000_000, 1_000_000, 0), u64::MAX),
            USD * 5 / 100
        );
    }

    #[test]
    fn the_charge_is_rounded_down_and_the_hold_up() {
        let mut models = models();
        let m = &mut models.all_mut()[0];
        (m.input, m.cached_input, m.output, m.typical_output) = (1, None, 1, 1);
        let r = Rates::new(0, Fee::Standard);
        // 1 + 1 pUSD: 2.24 with the fee, 2.576 with the margin.
        assert_eq!(r.charge(m, &used(1, 0, 1), 100), 2);
        let q = r.quote(m, 1, Some(1), 100).unwrap();
        assert_eq!((q.estimate, q.hold), (3, 3));
        // 25 pUSD x 1.12 = 28 exactly: nothing to round.
        assert_eq!(r.charge(m, &used(24, 0, 1), 100), 28);
        assert_eq!(r.quote(m, 24, Some(1), 100).unwrap().estimate, 28);
    }

    #[test]
    fn the_answer_is_as_long_as_the_money() {
        let models = models();
        let m = models.get("kai-example").unwrap();
        for fee in [Fee::Standard, Fee::Exempt] {
            let r = Rates::new(437, fee);
            let full = r.quote(m, 1_000, None, u64::MAX).unwrap();
            assert_eq!(full.max_tokens, m.max_output);
            let least = match r.quote(m, 1_000, None, 0) {
                Err(Refusal::NotEnoughMoney {
                    needed,
                    available: 0,
                }) => needed,
                other => panic!("{other:?}"),
            };
            assert!(r.quote(m, 1_000, None, least - 1).is_err());
            assert_eq!(
                r.quote(m, 1_000, None, least).unwrap().max_tokens,
                m.typical_output
            );
            assert_eq!(r.quote(m, 1_000, None, full.hold).unwrap(), full);
            assert_eq!(
                r.quote(m, 1_000, None, full.hold - 1).unwrap().max_tokens,
                m.max_output - 1
            );

            for available in (least..full.hold).step_by(99_999_937) {
                let q = r.quote(m, 1_000, None, available).unwrap();
                assert!(q.estimate <= q.hold && q.hold <= available);
                // One more token would not fit.
                let more = r.quote(m, 1_000, Some(q.max_tokens + 1), u64::MAX).unwrap();
                assert!(more.hold > available);
                // The full answer costs less than was held, also with 15% more prompt.
                let real = r.charge(m, &used(1_150, 0, q.max_tokens), u64::MAX);
                assert!(real <= q.hold);
            }
        }
    }

    #[test]
    fn limits_of_the_caller_and_the_model() {
        let models = models();
        let m = models.get("kai-example").unwrap();
        let r = Rates::new(0, Fee::Standard);
        let max = |input, asked| r.quote(m, input, asked, u64::MAX).map(|q| q.max_tokens);
        assert_eq!(max(10, Some(7)), Ok(7));
        assert_eq!(max(10, Some(0)), Ok(1));
        assert_eq!(max(10, Some(u64::MAX)), Ok(m.max_output));
        assert_eq!(max(m.context - 5, None), Ok(5));
        assert_eq!(
            max(m.context, None),
            Err(Refusal::ContextTooLong {
                input: m.context,
                limit: m.context
            })
        );
    }

    #[test]
    fn nonsense_from_the_source_costs_at_most_the_hold() {
        let models = models();
        let m = models.get("kai-example").unwrap();
        let r = Rates::new(MAX_OVERHEAD, Fee::Standard);
        assert_eq!(r.charge(m, &used(u64::MAX, 0, u64::MAX), 5), 5);
        assert_eq!(r.charge(m, &Usage::default(), 5), 0);
    }

    #[test]
    fn extreme_numbers_do_not_overflow() {
        let mut models = models();
        let m = &mut models.all_mut()[0];
        (m.input, m.cached_input, m.output) = (1_000_000_000, None, 1_000_000_000);
        (m.context, m.max_output, m.typical_output) = (100_000_000, 99_999_999, 99_999_999);
        let r = Rates::new(u32::MAX, Fee::Standard);
        assert!(r.quote(m, 1, None, u64::MAX).is_ok());
        assert_eq!(
            r.charge(m, &used(u64::MAX, 0, u64::MAX), u64::MAX),
            u64::MAX
        );
    }

    #[test]
    fn pictures_cost_their_price_times_overhead_and_fee() {
        // 0.0102 USD a picture (measured 2026-12-19), 4% overhead, 12% fee.
        let price = USD * 102 / 10_000;
        let r = Rates::new(400, Fee::Standard);
        let one = price * 104 / 100 * 112 / 100;
        let q = r.pictures(price, 2, u64::MAX).unwrap();
        assert_eq!((q.estimate, q.hold, q.max_tokens), (2 * one, 2 * one, 2));
        // Only the pictures that came.
        assert_eq!(r.charge_pictures(price, 1, q.hold), one);
        assert_eq!(r.charge_pictures(price, 0, q.hold), 0);
        // Never above the hold, whatever the source says.
        assert_eq!(r.charge_pictures(price, 9, q.hold), q.hold);
        // Without the fee: cost and overhead only.
        let exempt = Rates::new(400, Fee::Exempt).pictures(price, 1, u64::MAX);
        assert_eq!(exempt.unwrap().hold, price * 104 / 100);
        assert_eq!(
            r.pictures(price, 2, 2 * one - 1),
            Err(Refusal::NotEnoughMoney {
                needed: 2 * one,
                available: 2 * one - 1
            })
        );
        // Rounding: the hold up, the charge down.
        let odd = Rates::new(0, Fee::Standard);
        assert_eq!(odd.pictures(1, 1, u64::MAX).unwrap().hold, 2);
        assert_eq!(odd.charge_pictures(1, 1, 2), 1);
    }

    #[test]
    fn dollars_in_messages() {
        assert_eq!(
            (dollars(1, true), dollars(1, false)),
            ("0.01".into(), "0.00".into())
        );
        assert_eq!(
            (dollars(USD * 12 + 1, true), dollars(USD * 12, true)),
            ("12.01".into(), "12.00".into())
        );
    }

    #[test]
    fn dollars_to_the_last_digit() {
        assert_eq!(
            [0, 1, USD / 4, 10 * USD].map(exact),
            ["0", "0.000000000001", "0.25", "10"]
        );
    }

    #[test]
    fn tokens_are_counted_roughly() {
        assert_eq!(quarters("Hello, world"), 12);
        assert_eq!(quarters("Привет"), 12);
        assert_eq!(quarters("你好👍"), 12);
        assert_eq!(
            count(
                &json!([{"role": "user", "content": "Hello, world"}]),
                quarters
            ),
            7
        ); // 27 quarters
        assert_eq!(count(&json!([]), quarters), 0);
    }

    /// Real numbers of 2026-12-19: the model that needed the most tokens.
    #[test]
    fn the_hold_covers_every_model() {
        let sql = "SELECT o.id, c.name, SUM(i.qty * i.price) AS total\nFROM orders o\nJOIN customers c ON c.id = o.customer_id\nLEFT JOIN items i ON i.order_id = o.id\nWHERE o.created_at >= '2026-01-01' AND c.country <> 'XX'\nGROUP BY o.id, c.name\nHAVING SUM(i.qty * i.price) > 100.50\nORDER BY total DESC LIMIT 20;\n";
        let shell = "for f in \"$dir\"/*.log; do\n\t[ -s \"$f\" ] || continue\n\tgrep -nE '^(WARN|ERROR)' \"$f\" | awk -F: '{print $1 \":\" $3}' | sort -u >> \"$out\" 2>/dev/null\ndone\n";
        let hindi = "जब पहली नावें लौटीं तो बंदरगाह शांत था। आदमी गीले पत्थरों पर मछली की टोकरियाँ ले जा रहे थे और रात लंबी और ठंडी थी।\n";
        let emoji = "🌊🐟⛵😀🎉👍🏽👨‍👩‍👧🇫🇷 ";
        for (text, times, real) in [
            (sql, 5, 523),
            (shell, 8, 542),
            (hindi, 8, 878),
            (emoji, 25, 949),
        ] {
            let counted = most(&text.repeat(times)).div_ceil(4);
            assert!(
                (counted as f64 * 1.15) > real as f64,
                "{counted} for {real}: {text}"
            );
            assert!(
                (counted as f64) < real as f64 * 1.5,
                "{counted} for {real}: {text}"
            );
        }
        assert_eq!(most("3.14"), 15);
        assert_eq!(most("aB1c"), 1 + 6 + 4 + 3);
    }
}
