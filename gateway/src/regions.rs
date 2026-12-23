//! Which rules apply where a visitor is (docs/gateway-plan.md, "Country rule").
//!
//! The table is made from DB-IP City Lite (CC BY 4.0, db-ip.com) by `convert`: only
//! ranges and their rule, no places. An address is looked up in memory and forgotten.

use std::{
    io::{BufRead, Write},
    net::IpAddr,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Open,
    /// The United States: no payments, everything else works.
    NoPayments,
    /// No service. Taking money out, reading and deleting chats still work.
    Refused,
    /// Treated like `Refused`.
    Unknown,
}

const REFUSED: [&str; 3] = ["IR", "KP", "CU"];
/// The US and its territories.
const US: [&str; 7] = ["US", "PR", "GU", "VI", "AS", "MP", "UM"];
/// Regions refused under both countries that the source may put them in, by the start of
/// their names. Donetsk, Luhansk, Kherson and Zaporizhzhia are refused whole: the data is too
/// coarse to split a region. Towns are not looked at: Russia has a Donetsk of its own.
const REGIONS: [&[&str]; 5] = [
    &["crimea", "krym", "sebastopol", "sevastopol"],
    &["donets"],
    &["luhans", "lugans"],
    // Kherson and Zaporizhzhia whole, like Donetsk and Luhansk (Denis, 2026-12-21).
    &["kherson", "cherson"],
    &["zaporiz", "zaporoz"],
];

const FORMAT: &str = "kai-regions 1";

fn region(name: &str) -> Option<usize> {
    let name = name.to_lowercase();
    REGIONS
        .iter()
        .position(|starts| starts.iter().any(|s| name.starts_with(s)))
}

fn rule(country: &str, name: &str) -> Place {
    match country {
        "" | "ZZ" => Place::Unknown,
        c if REFUSED.contains(&c) => Place::Refused,
        c if US.contains(&c) => Place::NoPayments,
        "UA" | "RU" if region(name).is_some() => Place::Refused,
        _ => Place::Open,
    }
}

/// IPv4 and IPv6 in one order.
pub(crate) fn key(ip: IpAddr) -> u128 {
    match ip {
        IpAddr::V4(ip) => ip.to_ipv6_mapped().to_bits(),
        IpAddr::V6(ip) => ip.to_bits(),
    }
}

/// The first fields of a CSV line. Quotes only wrap, as in this source.
pub(crate) fn fields<const N: usize>(line: &str) -> Option<[String; N]> {
    let (mut out, mut field, mut quoted) = (vec![], String::new(), false);
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                out.push(std::mem::take(&mut field));
                if out.len() == N {
                    break;
                }
            }
            c => field.push(c),
        }
    }
    out.try_into().ok()
}

/// Networks of local providers that the source puts elsewhere: `192.0.2.0/24` or
/// `2001:db8::/32` per line, `#` starts a comment.
pub fn networks(text: &str) -> Result<Vec<(u128, u128)>, String> {
    let range = |line: &str| {
        let (ip, size) = line.split_once('/')?;
        let (ip, size) = (ip.parse::<IpAddr>().ok()?, size.parse::<u32>().ok()?);
        let free = (if ip.is_ipv4() { 32u32 } else { 128 })
            .checked_sub(size)
            .filter(|_| size > 0)?;
        let last = (1u128 << free) - 1;
        (key(ip) & last == 0).then(|| (key(ip), key(ip) | last))
    };
    text.lines()
        .enumerate()
        .map(|(n, line)| (n + 1, line.split('#').next().unwrap_or("").trim()))
        .filter(|(_, line)| !line.is_empty())
        .map(|(n, line)| range(line).ok_or(format!("network list: line {n} is not a network")))
        .collect()
}

/// Cuts `refused` out of the ranges and puts them in as refused. Both may overlap freely
/// inside `refused`.
fn refuse(
    ranges: Vec<(u128, u128, Place)>,
    mut refused: Vec<(u128, u128)>,
) -> Vec<(u128, u128, Place)> {
    refused.sort_unstable();
    let mut cuts: Vec<(u128, u128)> = vec![];
    for (from, to) in refused {
        match cuts.last_mut() {
            Some(last) if from <= last.1 => last.1 = last.1.max(to),
            _ => cuts.push((from, to)),
        }
    }
    let mut out = vec![];
    for (mut from, to, rule) in ranges {
        let mut left = true;
        for &(a, b) in &cuts[cuts.partition_point(|c| c.1 < from)..] {
            if a > to {
                break;
            }
            if from < a {
                out.push((from, a - 1, rule));
            }
            if b >= to {
                left = false;
                break;
            }
            from = b + 1;
        }
        if left {
            out.push((from, to, rule));
        }
    }
    out.extend(cuts.into_iter().map(|(a, b)| (a, b, Place::Refused)));
    out.sort_unstable_by_key(|r| r.0);
    out
}

/// Reads the source's CSV and writes our table. `source` names the edition, `local` are
/// networks refused whatever the source says.
/// It fails if a place that must be refused is not found at all: names may change.
pub fn convert(
    csv: impl BufRead,
    local: Vec<(u128, u128)>,
    source: &str,
    mut out: impl Write,
) -> Result<usize, String> {
    let mut seen = [0usize; REFUSED.len() + 1 + REGIONS.len()];
    let mut ranges: Vec<(u128, u128, Place)> = vec![];
    for (n, line) in csv.lines().enumerate() {
        let wrong = || format!("line {} is not understood", n + 1);
        let [from, to, _, country, name] =
            fields::<5>(&line.map_err(|e| e.to_string())?).ok_or_else(wrong)?;
        let [from, to] = [from, to].map(|ip| ip.parse().ok().map(key));
        let (from, to) = (from.ok_or_else(wrong)?, to.ok_or_else(wrong)?);
        if to < from {
            return Err(wrong());
        }
        let rule = rule(&country, &name);
        match (REFUSED.iter().position(|c| *c == country), rule) {
            (Some(i), _) => seen[i] += 1,
            (None, Place::NoPayments) => seen[REFUSED.len()] += 1,
            (None, Place::Refused) => seen[REFUSED.len() + 1 + region(&name).unwrap_or(0)] += 1,
            _ => {}
        }
        if rule != Place::Unknown {
            ranges.push((from, to, rule));
        }
    }
    if seen.contains(&0) {
        return Err(format!(
            "a place is missing in the source, its names may have changed: {seen:?}"
        ));
    }
    ranges.sort_unstable_by_key(|r| r.0);
    if ranges.windows(2).any(|w| w[1].0 <= w[0].1) {
        return Err("ranges overlap".into());
    }
    let mut joined: Vec<(u128, u128, Place)> = vec![];
    for (from, to, rule) in refuse(ranges, local) {
        match joined.last_mut() {
            Some(last) if from == last.1 + 1 && rule == last.2 => last.1 = to,
            _ => joined.push((from, to, rule)),
        }
    }
    let io = |e: std::io::Error| e.to_string();
    writeln!(out, "{FORMAT} {source}").map_err(io)?;
    for (from, to, rule) in &joined {
        let rule = match rule {
            Place::Open => "o",
            Place::NoPayments => "n",
            Place::Refused => "r",
            Place::Unknown => continue,
        };
        writeln!(out, "{from:x} {to:x} {rule}").map_err(io)?;
    }
    writeln!(out, "end {}", joined.len()).map_err(io)?;
    Ok(joined.len())
}

pub struct Regions {
    /// The edition of the source, for the log.
    pub source: String,
    ranges: Vec<(u128, u128, Place)>,
}

impl Regions {
    /// Any doubt about the table is an error, and the gateway does not start with it.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut lines = text.lines().enumerate();
        let source = lines
            .next()
            .and_then(|(_, l)| l.strip_prefix(FORMAT))
            .ok_or("not a table of regions")?
            .trim()
            .into();
        let mut ranges: Vec<(u128, u128, Place)> = vec![];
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
            let rule = match parts.next() {
                Some("o") => Place::Open,
                Some("n") => Place::NoPayments,
                Some("r") => Place::Refused,
                _ => return Err(wrong()),
            };
            if to < from || ranges.last().is_some_and(|last| from <= last.1) {
                return Err(wrong());
            }
            ranges.push((from, to, rule));
        }
        Err("the end is missing".into())
    }

    pub fn place(&self, ip: IpAddr) -> Place {
        let ip = key(ip);
        let after = self.ranges.partition_point(|r| r.0 <= ip);
        match after.checked_sub(1).map(|i| self.ranges[i]) {
            Some((_, to, rule)) if ip <= to => rule,
            _ => Place::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made-up ranges, real names from the source.
    const CSV: &str = "\
0.0.0.0,0.255.255.255,ZZ,ZZ,,,0,0
10.0.0.0,10.0.0.255,EU,DE,Berlin,Berlin,0,0
10.0.1.0,10.0.1.255,EU,FR,\"Paris, Region\",Paris,0,0
10.0.2.0,10.0.2.255,NA,US,Texas,Austin,0,0
10.0.3.0,10.0.3.255,NA,PR,San Juan,San Juan,0,0
10.0.4.0,10.0.4.255,EU,RU,Crimea,Simferopol,0,0
10.0.5.0,10.0.5.255,EU,UA,Sebastopol City,Sevastopol,0,0
10.0.6.0,10.0.6.255,EU,UA,Donetsk,Kramatorsk,0,0
10.0.7.0,10.0.7.255,EU,RU,Rostov,Donetsk,0,0
10.0.8.0,10.0.8.255,EU,RU,Luhansk,Izvarino,0,0
10.0.9.0,10.0.9.255,EU,UA,Kyiv City,Kyiv,0,0
10.0.11.0,10.0.11.255,AS,IR,Tehran,Tehran,0,0
10.0.12.0,10.0.12.255,AS,KP,Pyongyang,Pyongyang,0,0
10.0.30.0,10.0.30.255,EU,UA,Kherson Oblast,Kherson,0,0
10.0.31.0,10.0.31.255,EU,UA,Zaporizhzhia Oblast,Zaporizhzhia,0,0
2001:db8::,2001:db8:0:ffff:ffff:ffff:ffff:ffff,NA,CU,Havana,Havana,0,0
";

    fn table(csv: &str) -> Result<String, String> {
        table_with(csv, "")
    }

    fn table_with(csv: &str, local: &str) -> Result<String, String> {
        let mut out = vec![];
        convert(csv.as_bytes(), networks(local)?, "test", &mut out)?;
        Ok(String::from_utf8(out).unwrap())
    }

    #[test]
    fn every_place_gets_its_rule() {
        let r = Regions::read(&table(CSV).unwrap()).unwrap();
        for (ip, want) in [
            ("0.0.0.1", Place::Unknown),
            ("9.255.255.255", Place::Unknown),
            ("10.0.0.0", Place::Open),
            ("10.0.1.255", Place::Open),
            ("10.0.2.0", Place::NoPayments),
            ("10.0.3.9", Place::NoPayments),
            ("10.0.4.0", Place::Refused),
            ("10.0.5.1", Place::Refused),
            ("10.0.6.255", Place::Refused),
            ("10.0.7.0", Place::Open), // Donetsk in Russia's Rostov region
            ("10.0.30.7", Place::Refused),
            ("10.0.31.7", Place::Refused),
            ("10.0.8.1", Place::Refused),
            ("10.0.9.1", Place::Open),
            ("10.0.10.1", Place::Unknown),
            ("10.0.11.1", Place::Refused),
            ("10.0.12.255", Place::Refused),
            ("10.0.13.0", Place::Unknown),
            ("2001:db8::1", Place::Refused),
            ("2001:db8:1::", Place::Unknown),
            ("::1", Place::Unknown),
        ] {
            assert_eq!(r.place(ip.parse().unwrap()), want, "{ip}");
        }
        assert_eq!(r.ranges.len(), 9, "neighbours with one rule are joined");
    }

    #[test]
    fn local_networks_are_refused_whatever_the_source_says() {
        let local = "# AS1\n10.0.1.64/26\n10.0.1.64/27 # inside\n10.0.8.0/22\n10.0.20.0/24\n2001:db8:1::/48\n";
        let r = Regions::read(&table_with(CSV, local).unwrap()).unwrap();
        for (ip, want) in [
            ("10.0.1.63", Place::Open),
            ("10.0.1.64", Place::Refused),
            ("10.0.1.127", Place::Refused),
            ("10.0.1.128", Place::Open),
            ("10.0.9.1", Place::Refused),
            ("10.0.10.1", Place::Refused),
            ("10.0.7.255", Place::Open),
            ("10.0.12.1", Place::Refused),
            ("10.0.20.9", Place::Refused),
            ("10.0.21.0", Place::Unknown),
            ("2001:db8:1::1", Place::Refused),
            ("2001:db8:2::1", Place::Unknown),
        ] {
            assert_eq!(r.place(ip.parse().unwrap()), want, "{ip}");
        }
        for bad in [
            "10.0.0.0",
            "10.0.0.1/24",
            "10.0.0.0/33",
            "10.0.0.0/0",
            "x/8",
        ] {
            assert!(networks(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_source_without_a_refused_place_is_noticed() {
        for gone in [
            "IR",
            "KP",
            "CU",
            "Crimea",
            "UA,Donetsk",
            "Luhansk",
            "Kherson",
            "Zaporizhzhia",
        ] {
            let csv: String = CSV
                .lines()
                .filter(|l| !l.contains(gone) && !(gone == "Crimea" && l.contains("Sebastopol")))
                .map(|l| format!("{l}\n"))
                .collect();
            assert!(table(&csv).is_err(), "{gone}");
        }
        assert!(
            table(&CSV.replace("10.0.9.0,", "10.0.8.9,")).is_err(),
            "overlap"
        );
        assert!(table("<html>").is_err());
    }

    #[test]
    fn a_damaged_table_does_not_load() {
        let good = table(CSV).unwrap();
        let cut = &good[..good.len() / 2];
        let without_one: String = good
            .lines()
            .enumerate()
            .filter(|(n, _)| *n != 3)
            .map(|(_, l)| format!("{l}\n"))
            .collect();
        for bad in [
            "",
            cut,
            &without_one,
            &good.replace(" r\n", " x\n"),
            &format!("{FORMAT} x\nend 0\n"),
        ] {
            assert!(Regions::read(bad).is_err());
        }
    }
}
