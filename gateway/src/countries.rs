//! Countries by address, for closed models: their makers allow them in some countries only
//! (docs/gateway-plan.md, "Closed models"). The table is made from DB-IP Country Lite
//! (CC BY 4.0, db-ip.com) by `convert`. An address is looked up in memory and forgotten.

use std::{
    io::{BufRead, Write},
    net::IpAddr,
};

use crate::regions::{fields, key};

const FORMAT: &str = "kai-countries 1";

/// Where a maker allows its models, by its own page (`closed/<maker>.txt`).
pub fn allowed(maker: &str) -> Option<&'static str> {
    match maker {
        "openai" => Some(include_str!("../closed/openai.txt")),
        "anthropic" => Some(include_str!("../closed/anthropic.txt")),
        "google" => Some(include_str!("../closed/google.txt")),
        _ => None,
    }
}

/// Whether a maker allows its models in this country.
pub fn allows(maker: &str, country: &str) -> bool {
    allowed(maker).is_some_and(|list| {
        list.lines()
            .map(str::trim)
            .filter(|l| !l.starts_with('#'))
            .any(|c| c == country)
    })
}

/// The visitor's country, for closed models. Put next to `Place` by `http::enter`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Country {
    /// No table of regions at all: the local stand and tests, like `Place::Open`.
    Anywhere,
    In(String),
    /// On `.ton`, without a table of countries, or an address the table does not know.
    Unknown,
}

impl Country {
    /// Whether a closed model of this maker may answer here.
    pub fn allows(&self, maker: &str) -> bool {
        match self {
            Country::Anywhere => allowed(maker).is_some(),
            Country::In(c) => allows(maker, c),
            Country::Unknown => false,
        }
    }
}

pub struct Countries {
    /// The edition of the source, for the log.
    pub source: String,
    ranges: Vec<(u128, u128, [u8; 2])>,
}

impl Countries {
    /// Any doubt about the table is an error, and the gateway does not start with it.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut lines = text.lines().enumerate();
        let source = lines
            .next()
            .and_then(|(_, l)| l.strip_prefix(FORMAT))
            .ok_or("not a table of countries")?
            .trim()
            .into();
        let mut ranges: Vec<(u128, u128, [u8; 2])> = vec![];
        for (n, line) in lines {
            if let Some(count) = line.strip_prefix("end ") {
                if count.parse() != Ok(ranges.len()) || ranges.is_empty() {
                    return Err("ranges are missing".into());
                }
                return Ok(Self { source, ranges });
            }
            let wrong = || format!("line {} is broken", n + 1);
            let mut parts = line.split(' ');
            let mut number = || u128::from_str_radix(parts.next()?, 16).ok();
            let (from, to) = (number().ok_or_else(wrong)?, number().ok_or_else(wrong)?);
            let country = parts.next().and_then(code).ok_or_else(wrong)?;
            if to < from || ranges.last().is_some_and(|last| from <= last.1) {
                return Err(wrong());
            }
            ranges.push((from, to, country));
        }
        Err("the end is missing".into())
    }

    /// Two capital letters, such as `DE`; None where the table does not know.
    pub fn country(&self, ip: IpAddr) -> Option<String> {
        let ip = key(ip);
        let after = self.ranges.partition_point(|r| r.0 <= ip);
        match after.checked_sub(1).map(|i| self.ranges[i]) {
            Some((_, to, c)) if ip <= to => Some(String::from_utf8_lossy(&c).into_owned()),
            _ => None,
        }
    }
}

fn code(s: &str) -> Option<[u8; 2]> {
    let b: [u8; 2] = s.as_bytes().try_into().ok()?;
    (b.iter().all(u8::is_ascii_uppercase) && s != "ZZ").then_some(b)
}

/// Reads the source's CSV (`from,to,country`) and writes our table; neighbours with the same
/// country become one range.
pub fn convert(csv: impl BufRead, source: &str, mut out: impl Write) -> Result<usize, String> {
    let mut ranges: Vec<(u128, u128, [u8; 2])> = vec![];
    for (n, line) in csv.lines().enumerate() {
        let wrong = || format!("line {} is not understood", n + 1);
        let [from, to, country] =
            fields::<3>(&(line.map_err(|e| e.to_string())? + ",")).ok_or_else(wrong)?;
        let [from, to] = [from, to].map(|ip| ip.parse().ok().map(key));
        let (from, to) = (from.ok_or_else(wrong)?, to.ok_or_else(wrong)?);
        if to < from {
            return Err(wrong());
        }
        let Some(country) = code(&country) else {
            continue;
        };
        ranges.push((from, to, country));
    }
    ranges.sort_unstable_by_key(|r| r.0);
    if ranges.windows(2).any(|w| w[1].0 <= w[0].1) {
        return Err("ranges overlap".into());
    }
    let mut joined: Vec<(u128, u128, [u8; 2])> = vec![];
    for (from, to, c) in ranges {
        match joined.last_mut() {
            Some(last) if from == last.1 + 1 && c == last.2 => last.1 = to,
            _ => joined.push((from, to, c)),
        }
    }
    let io = |e: std::io::Error| e.to_string();
    writeln!(out, "{FORMAT} {source}").map_err(io)?;
    for (from, to, c) in &joined {
        writeln!(out, "{from:x} {to:x} {}", String::from_utf8_lossy(c)).map_err(io)?;
    }
    writeln!(out, "end {}", joined.len()).map_err(io)?;
    Ok(joined.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "\
0.0.0.0,0.255.255.255,ZZ
10.0.0.0,10.0.0.255,DE
10.0.1.0,10.0.1.255,DE
10.0.2.0,10.0.2.255,RU
2001:db8::,2001:db8:0:ffff:ffff:ffff:ffff:ffff,CN
";

    fn table() -> Countries {
        let mut out = vec![];
        assert_eq!(convert(CSV.as_bytes(), "test", &mut out).unwrap(), 3);
        Countries::read(&String::from_utf8(out).unwrap()).unwrap()
    }

    #[test]
    fn an_address_has_its_country() {
        let t = table();
        let at = |ip: &str| t.country(ip.parse().unwrap());
        assert_eq!(at("10.0.1.7").as_deref(), Some("DE"));
        assert_eq!(at("10.0.2.1").as_deref(), Some("RU"));
        assert_eq!(at("2001:db8::1").as_deref(), Some("CN"));
        assert_eq!(at("0.0.0.1"), None, "ZZ is not a country");
        assert_eq!(at("10.0.3.1"), None);
    }

    #[test]
    fn a_broken_table_does_not_load() {
        assert!(Countries::read("kai-countries 1 x\nx y DE\nend 1").is_err());
        assert!(Countries::read("kai-countries 1 x\n1 2 de\nend 1").is_err());
        assert!(Countries::read("kai-countries 1 x\n1 2 DE\n").is_err());
        assert!(Countries::read("kai-regions 1 x\n1 2 DE\nend 1").is_err());
    }

    #[test]
    fn makers_lists() {
        assert!(allows("openai", "DE") && allows("anthropic", "DE"));
        for country in ["RU", "BY", "CN", "HK", "IR", "KP"] {
            assert!(
                !allows("openai", country) && !allows("anthropic", country),
                "{country}"
            );
        }
        assert!(allows("openai", "AF") && !allows("anthropic", "AF"));
        assert!(!allows("someone", "DE"));
        assert!(
            Country::In("DE".into()).allows("openai") && !Country::In("RU".into()).allows("openai")
        );
        assert!(
            !Country::Unknown.allows("anthropic"),
            "on .ton or an unknown address: no"
        );
        assert!(Country::Anywhere.allows("anthropic") && !Country::Anywhere.allows("someone"));
        for maker in ["openai", "anthropic"] {
            let codes: Vec<_> = allowed(maker)
                .unwrap()
                .lines()
                .filter(|l| !l.starts_with('#'))
                .collect();
            assert!(codes.iter().all(|c| code(c).is_some()), "{maker}");
        }
    }
}
