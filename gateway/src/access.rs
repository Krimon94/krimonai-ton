//! Who may do what: request limits, accepted Terms, wallets on sanctions lists.
//!
//! Where the visitor is: `regions`. All of it meets in `App::blocked`.

use std::{
    collections::{HashMap, HashSet, hash_map::RandomState},
    hash::{BuildHasher, Hash},
    net::IpAddr,
    sync::{Arc, Mutex},
};

use axum::http::HeaderMap;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::{now, ton::Address};

const WINDOW: u64 = 60;

/// Requests per minute from one visitor. Many people may come through one shared
/// proxy, so the numbers are generous until that is measured (docs/server-setup.md).
pub const ALL: u32 = 600;
pub const LOGIN: u32 = 60;
/// Offers to open a balance from one place in an hour, and from all unknown places together.
pub const OFFERS_PER_PLACE: u32 = 10;
pub const OFFERS_UNKNOWN: u32 = 200;

/// Our own proxy in front of the gateway. Each has its own port, so a visitor of one
/// cannot pretend to come through the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// Often a shared gateway stands between, as in Telegram: its address says
    /// nothing about where the visitor is.
    Ton,
    Https,
}

/// The address our proxy saw. A visitor can add a second header,
/// so more than one means "unknown", like none or a broken one.
pub fn visitor(headers: &HeaderMap, way: Way) -> Option<IpAddr> {
    let name = match way {
        Way::Ton => "x-adnl-ip",
        Way::Https => "x-real-ip",
    };
    let mut seen = headers.get_all(name).iter();
    let ip = seen.next()?.to_str().ok()?.trim().parse::<IpAddr>().ok()?;
    if seen.next().is_some() {
        None
    } else {
        Some(ip.to_canonical())
    }
}

/// Where the request came from, for the handlers (`None`: unknown).
#[derive(Clone, Copy, Debug)]
pub struct Visitor(pub Option<IpAddr>);

/// One home or phone gets a whole IPv6 /64: its address as one number.
pub fn group(ip: IpAddr) -> u128 {
    match ip {
        IpAddr::V4(ip) => ip.to_bits() as u128,
        IpAddr::V6(ip) => ip.to_bits() >> 64 | 1 << 127,
    }
}

/// Counts in memory, for one minute. It keeps no address, only a hash with a key
/// that is made at start and never leaves the process.
#[derive(Default)]
pub struct Limits {
    key: RandomState,
    counts: Mutex<(u64, HashMap<u64, u32>)>,
    /// The same for a whole hour.
    hourly: Mutex<(u64, HashMap<u64, u32>)>,
}

impl Limits {
    /// False when the visitor is over `max` for this kind of request.
    /// All unknown visitors share one count.
    pub fn allow(&self, kind: &str, visitor: Option<IpAddr>, max: u32, now: u64) -> bool {
        let who = visitor.map(group);
        let mut counts = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        if counts.0 != now / WINDOW {
            *counts = (now / WINDOW, HashMap::new());
        }
        let n = counts.1.entry(self.hash((kind, who))).or_insert(0);
        *n = n.saturating_add(1);
        *n <= max
    }

    /// Like `allow`, but `max` is for one hour. Unknown visitors (the `.ton` way) share one
    /// count, so `unknown_max` for them must be large.
    pub fn allow_hourly(
        &self,
        kind: &str,
        visitor: Option<IpAddr>,
        max: u32,
        unknown_max: u32,
        now: u64,
    ) -> bool {
        let who = visitor.map(group);
        let mut counts = self.hourly.lock().unwrap_or_else(|e| e.into_inner());
        if counts.0 != now / 3600 {
            *counts = (now / 3600, HashMap::new());
        }
        let n = counts.1.entry(self.hash((kind, who))).or_insert(0);
        *n = n.saturating_add(1);
        *n <= if who.is_some() { max } else { unknown_max }
    }

    fn hash(&self, what: impl Hash) -> u64 {
        self.key.hash_one(what)
    }
}

/// Answers that may run at the same time. Each needs two connections, and a process that
/// runs out of them breaks the running answers and the withdrawals of everybody else
/// (docs/load-test.md). So whoever comes when all seats are taken is told at once.
/// One account gets only a part of them, so that one program cannot shut everybody else out
/// (Denis, 2026-12-20).
pub struct Seats {
    free: Arc<Semaphore>,
    all: usize,
    each: usize,
    /// Seats of one visitor (an IPv4 address or an IPv6 /64), all accounts together.
    each_place: usize,
    /// Who has seats now.
    held: Arc<Mutex<Held>>,
    /// The most that were taken in each of the last 24 hours.
    peaks: Mutex<Vec<(u64, usize)>>,
}

/// Seats by account and by place. `fresh` counts those of accounts that never paid for a
/// request: wallets are free, so ten of them from one address must not take many seats
/// (attack review, gateway 5).
#[derive(Default)]
pub struct Held {
    accounts: HashMap<String, usize>,
    places: HashMap<u128, (usize, usize)>,
}

/// A taken seat. It is free again when this is dropped.
pub struct Seat {
    _permit: OwnedSemaphorePermit,
    account: String,
    place: Option<(u128, bool)>,
    held: Arc<Mutex<Held>>,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = held.accounts.get_mut(&self.account) {
            *n -= 1;
            if *n == 0 {
                held.accounts.remove(&self.account);
            }
        }
        if let Some((place, fresh)) = self.place
            && let Some((all, news)) = held.places.get_mut(&place)
        {
            *all -= 1;
            *news -= usize::from(fresh);
            if *all == 0 {
                held.places.remove(&place);
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum NoSeat {
    /// Nobody gets one now.
    Full,
    /// This account has as many as one account may have.
    Yours(usize),
    /// This visitor's address has as many as one address may have.
    Place(usize),
}

impl Seats {
    pub const USUAL: usize = 500;
    pub const EACH: usize = 50;
    /// An account that has not paid for a request yet.
    pub const EACH_FRESH: usize = 10;
    /// One address or /64, all its accounts together.
    pub const EACH_PLACE: usize = 100;
    /// One address or /64: the accounts there that have not paid yet, together.
    pub const PLACE_FRESH: usize = 20;
    /// Far more than one server holds.
    pub const MOST: usize = 10_000;

    /// `each`: how many of them one account may have at once.
    pub fn new(seats: usize, each: usize) -> Self {
        let free = Arc::new(Semaphore::new(seats));
        Self {
            free,
            all: seats,
            each,
            each_place: Self::EACH_PLACE,
            held: Default::default(),
            peaks: Default::default(),
        }
    }

    /// `visitor`: where the request comes from, None when unknown (then only the account
    /// limits count: behind a shared gateway many people have one address).
    /// `paid`: the account has been charged for a request before.
    pub fn take(&self, account: &str, visitor: Option<IpAddr>, paid: bool) -> Result<Seat, NoSeat> {
        let seat = {
            let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
            let mine = held.accounts.get(account).copied().unwrap_or(0);
            let each = if paid {
                self.each
            } else {
                self.each.min(Self::EACH_FRESH)
            };
            if mine >= each {
                return Err(NoSeat::Yours(each));
            }
            let place = visitor.map(|ip| (group(ip), !paid));
            if let Some((p, fresh)) = place {
                let (all, news) = held.places.get(&p).copied().unwrap_or((0, 0));
                if all >= self.each_place {
                    return Err(NoSeat::Place(self.each_place));
                }
                if fresh && news >= Self::PLACE_FRESH {
                    return Err(NoSeat::Place(Self::PLACE_FRESH));
                }
            }
            let permit = self
                .free
                .clone()
                .try_acquire_owned()
                .map_err(|_| NoSeat::Full)?;
            held.accounts.insert(account.into(), mine + 1);
            if let Some((p, fresh)) = place {
                let entry = held.places.entry(p).or_default();
                entry.0 += 1;
                entry.1 += usize::from(fresh);
            }
            Seat {
                _permit: permit,
                account: account.into(),
                place,
                held: self.held.clone(),
            }
        };
        let (hour, taken) = (now() / 3600, self.taken());
        let mut peaks = self.peaks.lock().unwrap_or_else(|e| e.into_inner());
        match peaks.last_mut() {
            Some((last, most)) if *last == hour => *most = taken.max(*most),
            _ => {
                peaks.retain(|(h, _)| h + 24 > hour);
                peaks.push((hour, taken));
            }
        }
        Ok(seat)
    }

    pub fn all(&self) -> usize {
        self.all
    }

    pub fn taken(&self) -> usize {
        self.all - self.free.available_permits()
    }

    /// The most at once in the last 24 hours, or since the start.
    pub fn most(&self, now: u64) -> usize {
        let peaks = self.peaks.lock().unwrap_or_else(|e| e.into_inner());
        peaks
            .iter()
            .filter(|(hour, _)| hour + 24 > now / 3600)
            .map(|(_, most)| *most)
            .max()
            .unwrap_or(0)
    }
}

impl Default for Seats {
    fn default() -> Self {
        Self::new(Self::USUAL, Self::EACH)
    }
}

/// Open files and connections that the process needs for so many answers, with room for
/// everything else that people do meanwhile.
pub fn files_for(seats: usize) -> usize {
    seats * 2 + 1_000
}

/// The limit that Linux shows in /proc/self/limits. None: there is none, or it is not shown.
pub fn files_allowed(limits: &str) -> Option<usize> {
    let line = limits
        .lines()
        .find_map(|l| l.strip_prefix("Max open files"))?;
    line.split_whitespace().next()?.parse().ok()
}

/// Wallet addresses, from sanctions lists or ours without a fee: one per line, `#` starts a comment.
/// A line that is not an address is an error, so that a broken list is noticed.
pub fn wallet_list(text: &str) -> Result<HashSet<String>, String> {
    text.lines()
        .enumerate()
        .map(|(n, line)| (n + 1, line.split('#').next().unwrap_or("").trim()))
        .filter(|(_, line)| !line.is_empty())
        .map(|(n, line)| {
            Address::parse(line)
                .map(|a| a.to_string())
                .ok_or(format!("line {n} is not a wallet address"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(values: &[&str]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for v in values {
            h.append("X-Adnl-Ip", v.parse().unwrap());
        }
        h
    }

    #[test]
    fn only_one_clean_header_names_the_visitor() {
        let seen = |values: &[&str]| visitor(&headers(values), Way::Ton);
        assert_eq!(seen(&["192.0.2.1"]), Some("192.0.2.1".parse().unwrap()));
        assert_eq!(
            seen(&["::ffff:192.0.2.1"]),
            Some("192.0.2.1".parse().unwrap())
        );
        assert_eq!(
            visitor(&headers(&["192.0.2.1"]), Way::Https),
            None,
            "the other way's header"
        );
        for bad in [
            &[][..],
            &["192.0.2.1", "192.0.2.1"],
            &["192.0.2.1, 192.0.2.2"],
            &["x"],
            &[""],
        ] {
            assert_eq!(seen(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn limits_count_per_visitor_kind_and_minute() {
        let l = Limits::default();
        let ip = |s: &str| Some(s.parse().unwrap());
        assert!(l.allow("a", ip("192.0.2.1"), 2, 60) && l.allow("a", ip("192.0.2.1"), 2, 119));
        assert!(!l.allow("a", ip("192.0.2.1"), 2, 119));
        assert!(l.allow("b", ip("192.0.2.1"), 2, 119), "another kind");
        assert!(l.allow("a", ip("192.0.2.2"), 2, 119), "another visitor");
        assert!(l.allow("a", ip("192.0.2.1"), 2, 120), "the next minute");
        assert!(l.allow("a", ip("2001:db8::1"), 1, 120));
        assert!(!l.allow("a", ip("2001:db8::ffff"), 1, 120), "the same /64");
        assert!(l.allow("a", ip("2001:db8:0:1::1"), 1, 120));
        assert!(
            l.allow("a", None, 1, 120) && !l.allow("a", None, 1, 120),
            "unknown visitors share a count"
        );
    }

    #[test]
    fn a_seat_is_free_again_after_its_answer() {
        let seats = Seats::new(1, 1);
        let seat = seats.take("a", None, true);
        assert!(
            seat.is_ok()
                && seats
                    .take("b", None, true)
                    .is_err_and(|e| e == NoSeat::Full)
        );
        assert_eq!((seats.taken(), seats.most(now())), (1, 1));
        drop(seat);
        assert!(seats.take("b", None, true).is_ok());
        assert_eq!(
            (
                seats.taken(),
                seats.most(now()),
                seats.most(now() + 25 * 3600)
            ),
            (0, 1, 0)
        );
    }

    #[test]
    fn one_account_gets_only_its_part_of_the_seats() {
        let seats = Seats::new(5, 2);
        let (first, _second) = (
            seats.take("a", None, true).ok(),
            seats.take("a", None, true).ok(),
        );
        assert!(
            first.is_some()
                && seats
                    .take("a", None, true)
                    .is_err_and(|e| e == NoSeat::Yours(2))
        );
        let _other = seats
            .take("b", None, true)
            .ok()
            .expect("others still get theirs");
        drop(first);
        let _again = seats.take("a", None, true).ok().expect("free again");
        assert!(seats.take("a", None, true).is_err());
        assert_eq!(
            (seats.taken(), seats.held.lock().unwrap().accounts.len()),
            (3, 2)
        );
        drop(_other);
        assert_eq!(
            seats.held.lock().unwrap().accounts.len(),
            1,
            "who has none is forgotten"
        );
    }

    #[test]
    fn new_accounts_from_one_place_get_few_seats() {
        let seats = Seats::new(500, 50);
        let ip = |s: &str| Some(s.parse::<IpAddr>().unwrap());
        // A wallet that never paid: 10 seats, not 50.
        let mut taken = Vec::new();
        for _ in 0..Seats::EACH_FRESH {
            taken.push(seats.take("new1", ip("192.0.2.1"), false).unwrap());
        }
        assert_eq!(
            seats.take("new1", ip("192.0.2.1"), false).err(),
            Some(NoSeat::Yours(Seats::EACH_FRESH))
        );
        // Free wallets on one address together: 20 seats, not 500.
        for _ in 0..Seats::PLACE_FRESH - Seats::EACH_FRESH {
            taken.push(seats.take("new2", ip("192.0.2.1"), false).unwrap());
        }
        assert_eq!(
            seats.take("new3", ip("192.0.2.1"), false).err(),
            Some(NoSeat::Place(Seats::PLACE_FRESH))
        );
        // The same /64 of IPv6 is one place; another place is not affected.
        let v6 = |last: u16| {
            Some(IpAddr::V6(std::net::Ipv6Addr::new(
                0x2001, 0xdb8, 0, 1, 0, 0, 0, last,
            )))
        };
        for i in 0..Seats::PLACE_FRESH {
            taken.push(seats.take(&format!("v6-{i}"), v6(i as u16), false).unwrap());
        }
        assert!(seats.take("v6-x", v6(999), false).is_err());
        assert!(seats.take("new4", ip("192.0.2.2"), false).is_ok());
        // Someone who has paid is not stopped by the fresh ones, up to the limit of the place.
        let mut paid = Vec::new();
        for i in 0..Seats::EACH_PLACE - Seats::PLACE_FRESH {
            paid.push(
                seats
                    .take(&format!("p{}", i / 50), ip("192.0.2.1"), true)
                    .unwrap(),
            );
        }
        assert_eq!(
            seats.take("p9", ip("192.0.2.1"), true).err(),
            Some(NoSeat::Place(Seats::EACH_PLACE))
        );
        // An unknown visitor has only the account limits.
        assert!(seats.take("u", None, true).is_ok());
        drop((taken, paid));
        assert!(
            seats.held.lock().unwrap().places.is_empty(),
            "all forgotten"
        );
    }

    #[test]
    fn the_limit_of_open_files_is_read_as_linux_writes_it() {
        let text = "Limit                     Soft Limit           Hard Limit           Units     \n\
                    Max processes             15470                15470                processes \n\
                    Max open files            1024                 524288               files     \n";
        assert_eq!(files_allowed(text), Some(1024));
        assert_eq!(
            files_allowed(
                "Max open files            unlimited            unlimited            files"
            ),
            None
        );
        assert_eq!(files_allowed(""), None);
    }

    #[test]
    fn a_broken_wallet_list_is_an_error() {
        let raw = format!("0:{}", "ab".repeat(32));
        let list = wallet_list(&format!("# source, date\n\n{raw} # name\n")).unwrap();
        assert!(list.contains(&raw) && list.len() == 1);
        assert_eq!(
            wallet_list(&format!("{raw}\n0:12")).unwrap_err(),
            "line 2 is not a wallet address"
        );
    }
}
