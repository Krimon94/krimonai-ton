//! The operator wallet (v5r1): sends our messages to channels and pays their gas.
//! Its key comes from the usual 24 words, so the wallet also opens in any wallet app.

use ed25519_dalek::{Signer, SigningKey};
use hmac::{Hmac, Mac};
use sha2::Sha512;
use zeroize::Zeroizing;

use crate::{
    cell::{Builder, Cell},
    channel::{address_of, state_init},
    ton::Address,
};

/// Code published in ton-org/ton (MIT), src/wallets/v5r1; `ton::WALLETS` knows its hash.
const CODES: &str = include_str!("../tests/wallet-codes.txt");

/// A message of our wallet. To a contract it bounces: if the contract refuses it, the GRAM
/// comes back. To a wallet it must not: a new wallet has no code yet and would send it back.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub to: Address,
    pub value: u64,
    pub body: Cell,
    pub bounce: bool,
}

pub struct Wallet {
    key: SigningKey,
    wallet_id: u32,
    init: Cell,
    pub address: Address,
}

fn hmac(key: &[u8], data: &[&[u8]]) -> Zeroizing<[u8; 64]> {
    let mut mac = <Hmac<Sha512> as Mac>::new_from_slice(key).expect("any key length works");
    data.iter().for_each(|d| mac.update(d));
    Zeroizing::new(mac.finalize().into_bytes().into())
}

/// PBKDF2-HMAC-SHA512, first block.
fn stretch(key: &[u8], salt: &[u8], rounds: u32) -> Zeroizing<[u8; 64]> {
    let mut u = hmac(key, &[salt, &1u32.to_be_bytes()]);
    let mut out = u.clone();
    for _ in 1..rounds {
        u = hmac(key, &[u.as_ref()]);
        out.iter_mut().zip(u.iter()).for_each(|(o, x)| *o ^= x);
    }
    out
}

/// The key behind 24 words. The words carry a check, so most typing errors are noticed.
pub fn key_from_words(text: &str) -> Result<SigningKey, &'static str> {
    let words = Zeroizing::new(
        text.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase(),
    );
    if words.split(' ').count() != 24 {
        return Err("expected 24 words");
    }
    let entropy = hmac(words.as_bytes(), &[]);
    if stretch(entropy.as_ref(), b"TON seed version", 100_000 / 256)[0] != 0 {
        return Err("the words are not a TON wallet's, or one has a typing error");
    }
    let seed = stretch(entropy.as_ref(), b"TON default seed", 100_000);
    let mut key = Zeroizing::new([0; 32]);
    key.copy_from_slice(&seed[..32]);
    Ok(SigningKey::from_bytes(&key))
}

impl Wallet {
    pub fn new(key: SigningKey, testnet: bool) -> Self {
        // Base workchain, version 0, subwallet 0, mixed with the network's id.
        let wallet_id = 0x8000_0000 ^ if testnet { -3i32 } else { -239 } as u32;
        let data = Builder::new()
            .bit(true)
            .uint(0, 32)
            .uint(wallet_id as u128, 32)
            .bytes(&key.verifying_key().to_bytes())
            .bit(false)
            .end();
        let code =
            Cell::from_boc(CODES.lines().nth(3).expect("v5r1 is the fourth")).expect("a cell");
        let init = state_init(code, data);
        Self {
            key,
            wallet_id,
            address: address_of(&init),
            init,
        }
    }

    pub fn key(&self) -> &SigningKey {
        &self.key
    }

    /// The next message number, from the wallet's data.
    pub fn seqno(data: &Cell) -> Option<u32> {
        let mut s = data.read();
        s.bit()?;
        Some(s.uint(32)? as u32)
    }

    /// One external message that carries all `messages` (at most 255). The network
    /// takes it once, and only until `valid_until`. The first one also sets up the wallet.
    pub fn send(&self, messages: &[Message], seqno: u32, valid_until: u64) -> Cell {
        let actions = messages.iter().fold(Builder::new().end(), |before, m| {
            let message = Builder::new()
                .uint(if m.bounce { 0b0110 } else { 0b0100 }, 4) // no routing fee
                .uint(0, 2)
                .address(&m.to)
                .coins(m.value)
                .uint(0, 1 + 4 + 4 + 64 + 32) // no extra currencies, fees and times are the network's
                .bit(false)
                .bit(true)
                .reference(m.body.clone())
                .end();
            // Mode 3: fees on top of the value, and a message that cannot be sent stops no other.
            Builder::new()
                .reference(before)
                .uint(0x0ec3_c86d, 32)
                .uint(3, 8)
                .reference(message)
                .end()
        });
        let order = || {
            Builder::new()
                .uint(0x7369_676e, 32)
                .uint(self.wallet_id as u128, 32)
                .uint(valid_until as u128, 32)
                .uint(seqno as u128, 32)
                .maybe_reference(Some(actions.clone()))
                .bit(false)
        };
        let body = order()
            .bytes(&self.key.sign(&order().end().hash()).to_bytes())
            .end();
        let head = Builder::new()
            .uint(0b10, 2)
            .uint(0, 2)
            .address(&self.address)
            .coins(0);
        let head = if seqno == 0 {
            head.uint(0b11, 2).reference(self.init.clone())
        } else {
            head.bit(false)
        };
        head.bit(true).reference(body).end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_with_an_error_are_refused() {
        assert!(key_from_words("one two").is_err());
        assert!(key_from_words(&"abandon ".repeat(24)).is_err());
    }
}
