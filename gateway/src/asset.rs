//! What a channel holds, and USD turned into it.
//!
//! The contract counts whole units: a nanoGRAM, a millionth of a USDT. The running
//! total is kept in finer parts, and each request is added at the rate of its own
//! moment. Only the total is rounded, down. So nobody pays for a later change of
//! the rate, and small requests lose nothing to rounding.

use serde::{Deserialize, Serialize};

/// Parts of one unit.
pub const FINE: u128 = 1_000_000_000;

/// USD for one coin, in billionths.
pub type Rate = u64;
pub const ONE_USD: Rate = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Asset {
    Gram,
    Usdt,
}

impl Asset {
    pub const ALL: [Asset; 2] = [Asset::Usdt, Asset::Gram];

    pub fn name(self) -> &'static str {
        match self {
            Asset::Gram => "gram",
            Asset::Usdt => "usdt",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name() == name)
    }

    /// As people write it.
    pub fn label(self) -> &'static str {
        match self {
            Asset::Gram => "GRAM",
            Asset::Usdt => "USDT",
        }
    }

    /// Fine parts in `usd` pUSD are `usd * scale / rate`:
    /// 10^9 pUSD per unit of rate, 10^decimals units per coin, 10^9 parts per unit.
    fn scale(self) -> u128 {
        match self {
            Asset::Gram => 1_000_000_000_000_000,
            Asset::Usdt => 1_000_000_000_000,
        }
    }

    /// For what is charged.
    pub fn fine_down(self, usd: u64, rate: Rate) -> u128 {
        usd as u128 * self.scale() / rate as u128
    }

    /// For what is held.
    pub fn fine_up(self, usd: u64, rate: Rate) -> u128 {
        (usd as u128 * self.scale()).div_ceil(rate as u128)
    }

    /// What `fine` parts are worth in pUSD, rounded down.
    pub fn usd(self, fine: u128, rate: Rate) -> u64 {
        // Real amounts stay far below the limit; a nonsense one becomes "a lot".
        u64::try_from(fine.saturating_mul(rate as u128) / self.scale()).unwrap_or(u64::MAX)
    }

    /// Whole units in `usd` pUSD, rounded down.
    pub fn units(self, usd: u64, rate: Rate) -> u64 {
        u64::try_from(self.fine_down(usd, rate) / FINE).unwrap_or(u64::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pricing::USD;

    #[test]
    fn usd_becomes_units() {
        assert_eq!(Asset::Usdt.units(USD, ONE_USD), 1_000_000);
        assert_eq!(Asset::Gram.units(USD, ONE_USD / 4), 4_000_000_000);
        assert_eq!(Asset::Gram.usd(4_000_000_000 * FINE, ONE_USD / 4), USD);
        assert_eq!(Asset::Usdt.usd(1_000_000 * FINE, ONE_USD), USD);
    }

    #[test]
    fn an_old_request_keeps_its_price() {
        // 0.003 USD at 0.75, then 0.003 USD at 0.60: 0.004 + 0.005 GRAM.
        let (first, second) = (
            Asset::Gram.fine_down(3 * USD / 1000, 750_000_000),
            Asset::Gram.fine_down(3 * USD / 1000, 600_000_000),
        );
        assert_eq!((first + second) / FINE, 9_000_000);
    }

    #[test]
    fn what_the_money_is_worth_never_holds_more_than_the_money() {
        for (fine, rate) in [
            (1, 1),
            (7, 755_314_484),
            (123_456_789_012_345_678, 333_333_333),
            (5 * FINE, 49_999_999),
        ] {
            for asset in Asset::ALL {
                assert!(asset.fine_up(asset.usd(fine, rate), rate) <= fine);
            }
        }
    }
}
