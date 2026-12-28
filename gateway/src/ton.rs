//! The little of TON that login needs: raw addresses, cells from a BoC, and the
//! public key inside a wallet's StateInit. Input comes from strangers, so every
//! read is checked and anything unusual is refused.

use std::fmt;

use base64::{
    Engine,
    prelude::{BASE64_STANDARD, BASE64_URL_SAFE},
};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Address {
    pub workchain: i32,
    pub hash: [u8; 32],
}

impl Address {
    /// Raw form, as TON Connect sends it: `0:<64 hex>`.
    pub fn parse(raw: &str) -> Option<Self> {
        let (wc, hash) = raw.split_once(':')?;
        let workchain = match wc {
            "0" => 0,
            "-1" => -1,
            _ => return None,
        };
        let mut out = [0; 32];
        hex::decode_to_slice(hash, &mut out).ok()?;
        Some(Self {
            workchain,
            hash: out,
        })
    }

    /// Any spelling: raw, or the 48 characters that people copy, with their check sum.
    /// A test address is refused on mainnet.
    pub fn read(text: &str, testnet: bool) -> Option<Self> {
        let text = text.trim();
        if text.contains(':') {
            return Self::parse(text);
        }
        let text = text.replace('+', "-").replace('/', "_");
        let b = BASE64_URL_SAFE
            .decode(&text)
            .ok()
            .filter(|b| b.len() == 36)?;
        let a = Self {
            workchain: b[1] as i8 as i32,
            hash: b[2..34].try_into().ok()?,
        };
        let known = matches!(b[0], 0x11 | 0x51) || testnet && matches!(b[0], 0x91 | 0xd1);
        (known && matches!(a.workchain, 0 | -1) && a.spell(b[0]) == text).then_some(a)
    }

    /// The form people and wallets use. This one asks for a bounce: if the contract
    /// refuses the message, the money comes back.
    pub fn friendly(&self, testnet: bool) -> String {
        self.spell(if testnet { 0x91 } else { 0x11 })
    }

    /// The form in which wallets show a person's own address, `UQ…`.
    pub fn plain(&self) -> String {
        self.spell(0x51)
    }

    /// The spelling for sending money to a wallet: does not bounce, so it works for a wallet
    /// that has never been used (UQ... on mainnet).
    pub fn friendly_plain(&self, testnet: bool) -> String {
        self.spell(if testnet { 0xd1 } else { 0x51 })
    }

    fn spell(&self, kind: u8) -> String {
        let mut b = vec![kind, self.workchain as u8];
        b.extend(self.hash);
        let crc = b.iter().fold(0u16, |crc, x| {
            (0..8).fold(crc ^ (*x as u16) << 8, |c, _| {
                if c & 0x8000 != 0 {
                    c << 1 ^ 0x1021
                } else {
                    c << 1
                }
            })
        });
        b.extend(crc.to_be_bytes());
        BASE64_URL_SAFE.encode(b)
    }
}

/// Always lower case, so one wallet has one spelling in the database.
impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}:{}", self.workchain, hex::encode(self.hash))
    }
}

const MAX_BOC: usize = 16 * 1024;
const MAX_CELLS: usize = 256;

pub struct Cell {
    pub(crate) data: Vec<u8>,
    pub(crate) bits: usize,
    pub(crate) refs: Vec<usize>,
    pub hash: [u8; 32],
    depth: u16,
}

impl Cell {
    fn bit(&self, i: usize) -> bool {
        i < self.bits && self.data[i / 8] >> (7 - i % 8) & 1 == 1
    }

    fn bytes32(&self, offset: usize) -> Option<[u8; 32]> {
        if offset + 256 > self.bits {
            return None;
        }
        let mut out = [0u8; 32];
        for i in 0..256 {
            out[i / 8] |= (self.bit(offset + i) as u8) << (7 - i % 8);
        }
        Some(out)
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(n)?;
        self.0 = tail;
        Some(head)
    }
    fn uint(&mut self, n: usize) -> Option<usize> {
        Some(self.take(n)?.iter().fold(0, |a, b| a << 8 | *b as usize))
    }
}

/// Cells of a BoC with one root, and the root's index. Ordinary cells only.
pub fn parse_boc(base64: &str) -> Option<(Vec<Cell>, usize)> {
    if base64.len() > MAX_BOC * 4 / 3 + 4 {
        return None;
    }
    let bytes = BASE64_STANDARD.decode(base64).ok()?;
    let mut r = Reader(&bytes);
    if r.take(4)? != [0xb5, 0xee, 0x9c, 0x72] {
        return None;
    }
    let flags = r.uint(1)?;
    let (has_index, size) = (flags & 0x80 != 0, flags & 7);
    let offset_size = r.uint(1)?;
    if !(1..=2).contains(&size) || !(1..=4).contains(&offset_size) {
        return None;
    }
    let count = r.uint(size)?;
    let (roots, absent) = (r.uint(size)?, r.uint(size)?);
    if count == 0 || count > MAX_CELLS || roots != 1 || absent != 0 {
        return None;
    }
    r.uint(offset_size)?; // total size of the cells
    let root = r.uint(size)?;
    if has_index {
        r.take(count * offset_size)?;
    }
    // The checksum at the end is not needed: the root's hash is compared with the address.

    let mut cells = Vec::with_capacity(count);
    for i in 0..count {
        let (d1, d2) = (r.uint(1)?, r.uint(1)?);
        // d1 above 4: exotic cell, level or stored hashes. No wallet StateInit has these.
        if d1 > 4 {
            return None;
        }
        let data = r.take(d2.div_ceil(2))?.to_vec();
        let mut bits = data.len() * 8;
        if d2 % 2 == 1 {
            // The last byte ends with a 1 and zeros that are not data.
            let pad = data.last()?.trailing_zeros() as usize + 1;
            if pad > 7 {
                return None;
            }
            bits -= pad;
        }
        let refs = (0..d1).map(|_| r.uint(size)).collect::<Option<Vec<_>>>()?;
        // A child always comes later. This also rules out cycles.
        if refs.iter().any(|&c| c <= i || c >= count) {
            return None;
        }
        cells.push(Cell {
            data,
            bits,
            refs,
            hash: [0; 32],
            depth: 0,
        });
    }
    for i in (0..count).rev() {
        let c = &cells[i];
        let mut h = Sha256::new();
        h.update([c.refs.len() as u8, (c.bits / 8 + c.bits.div_ceil(8)) as u8]);
        h.update(&c.data);
        for &x in &c.refs {
            h.update(cells[x].depth.to_be_bytes());
        }
        for &x in &c.refs {
            h.update(cells[x].hash);
        }
        let depth = c
            .refs
            .iter()
            .map(|&x| cells[x].depth + 1)
            .max()
            .unwrap_or(0);
        cells[i].hash = h.finalize().into();
        cells[i].depth = depth;
    }
    (root < count).then_some((cells, root))
}

#[derive(Debug, PartialEq)]
pub enum WalletError {
    /// Broken data, or a StateInit of another address.
    Invalid,
    /// A wallet version we cannot read. The hash names the version, not the user.
    UnknownCode(String),
}

/// Where the key that may sign for a wallet is found.
#[derive(Debug, PartialEq)]
pub enum WalletKey {
    /// In the StateInit: this wallet can never change its key.
    Fixed([u8; 32]),
    /// Only in the contract as it is now: the owner may have changed the key, and the one
    /// in the StateInit may be the old one. `chain::Lookup::live_key` asks for it. The
    /// StateInit's own key (the anchor) is kept for an account that does not exist yet: it
    /// has never been rotated, so the anchor is the key it will have.
    Live([u8; 32]),
}

/// Telegram's built-in wallet, WalletTg: the hash of the small fixed code that every such
/// account has. The code it jumps to is in the network's configuration, not in the account.
pub const WALLET_TG: &str = "9149ae51c1e4689710cebf7830297b16acfbadb363a920a537893e7ffeeca768";

/// Where WalletTg keeps its public key in the first data: 8 bits of revision, 32 of seqno,
/// 32 of subwallet id, then the key (docs.ton.org, contracts/standard/wallets/telegram).
const WALLET_TG_KEY_AT: usize = 72;

/// Code hash and place of the public key in the wallet's first data. `None`: the key can
/// change, so the contract is asked. Only code we have read may be here: any other
/// contract could answer `get_public_key` with whatever it likes.
/// Checked in tests against the code published in ton-org/ton and docs.ton.org.
const WALLETS: [(&str, Option<usize>); 5] = [
    (
        "b61041a58a7980b946e8fb9e198e3c904d24799ffa36574ea4251c41a566f581",
        Some(64),
    ), // v3r1
    (
        "84dafa449f98a6987789ba232358072bc0f76dc4524002a5d0918b9a75d2d599",
        Some(64),
    ), // v3r2
    (
        "feb5ff6820e2ff0d9483e7e0d62c817d846789fb4ae580c878866d959dabd5c0",
        Some(64),
    ), // v4r2
    (
        "20834b7b72b112147e1b2fb457b84e74d1a30f04f737d4f62a668e9552d2b72f",
        Some(65),
    ), // v5r1
    (WALLET_TG, None),
];

/// The key that may sign for `address`, or where to ask for it. The address is the hash of
/// the StateInit, so a StateInit that fits the address is the real one.
pub fn wallet_key(state_init: &str, address: &Address) -> Result<WalletKey, WalletError> {
    let (cells, root) = parse_boc(state_init).ok_or(WalletError::Invalid)?;
    let init = &cells[root];
    // StateInit: no split depth, no special, code, data, no libraries.
    let plain = init.bits == 5
        && (0..5)
            .map(|i| init.bit(i))
            .eq([false, false, true, true, false]);
    // Only the basechain: the sanctions list holds `0:<hash>`, and the same hash on `-1:`
    // would pass it by (attack review, gateway 6).
    if address.workchain != 0 || init.hash != address.hash || !plain || init.refs.len() != 2 {
        return Err(WalletError::Invalid);
    }
    let code = hex::encode(cells[init.refs[0]].hash);
    let Some((_, place)) = WALLETS.iter().find(|(h, _)| *h == code) else {
        return Err(WalletError::UnknownCode(code));
    };
    match place {
        Some(offset) => cells[init.refs[1]]
            .bytes32(*offset)
            .map(WalletKey::Fixed)
            .ok_or(WalletError::Invalid),
        None => cells[init.refs[1]]
            .bytes32(WALLET_TG_KEY_AT)
            .map(WalletKey::Live)
            .ok_or(WalletError::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_read_in_any_spelling_but_not_with_a_typing_error() {
        let a = Address {
            workchain: 0,
            hash: [0xfb; 32],
        };
        for text in [
            a.to_string(),
            a.friendly(false),
            a.plain(),
            format!(" {} ", a.plain().replace('-', "+").replace('_', "/")),
        ] {
            assert_eq!(Address::read(&text, false), Some(a), "{text}");
        }
        assert_eq!(
            (
                Address::read(&a.friendly(true), false),
                Address::read(&a.friendly(true), true)
            ),
            (None, Some(a))
        );
        let typo = a.plain().replacen('7', "8", 1);
        assert!(typo != a.plain() && Address::read(&typo, false).is_none());
        assert_eq!(Address::read("", false), None);
    }

    // Code published in ton-org/ton (MIT), src/wallets: v3/r1, v3/r2, v4, v5r1; the last
    // is WalletTg from docs.ton.org.
    const CODES: &str = include_str!("../tests/wallet-codes.txt");

    #[test]
    fn known_hashes_belong_to_the_published_wallets() {
        for (line, (hash, _)) in CODES.lines().zip(WALLETS) {
            let (cells, root) = parse_boc(line).unwrap();
            assert_eq!(hex::encode(cells[root].hash), hash);
        }
        assert_eq!(CODES.lines().count(), WALLETS.len());
    }

    #[test]
    fn address_has_one_spelling() {
        let a = Address::parse(&format!("0:{}", "AB".repeat(32))).unwrap();
        assert_eq!(a.to_string(), format!("0:{}", "ab".repeat(32)));
        for bad in [
            "",
            "0:",
            "0:ab",
            "1:",
            &format!("7:{}", "ab".repeat(32)),
            &format!("+0:{}", "ab".repeat(32)),
        ] {
            assert!(Address::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn friendly_address_of_usdt() {
        let a =
            Address::parse("0:b113a994b5024a16719f69139328eb759596c38a25f59028b146fecdc3621dfe")
                .unwrap();
        assert_eq!(
            a.friendly(false),
            "EQCxE6mUtQJKFnGfaROTKOt1lZbDiiX1kCixRv7Nw2Id_sDs"
        );
    }

    #[test]
    fn broken_boc_never_panics() {
        for line in CODES.lines() {
            let good = BASE64_STANDARD.decode(line).unwrap();
            for cut in 0..good.len() {
                parse_boc(&BASE64_STANDARD.encode(&good[..cut]));
            }
            for i in 0..good.len() {
                for v in [0, 1, 0x7f, 0xff] {
                    let mut b = good.clone();
                    b[i] = v;
                    parse_boc(&BASE64_STANDARD.encode(&b));
                }
            }
        }
    }
}
