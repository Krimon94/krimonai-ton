//! TON Connect `ton_proof`: the wallet signs our challenge, our domain and the time.
//! Format: ton-blockchain/ton-connect, spec/connect.md.

use base64::{Engine, prelude::BASE64_STANDARD};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::ton::{Address, WalletError, WalletKey, wallet_key};

pub const MAINNET: &str = "-239";
pub const TESTNET: &str = "-3";

/// How far the wallet's clock may be from ours.
const CLOCK_SKEW: u64 = 5 * 60;

/// What the site passes on from TON Connect, names as in the SDK.
#[derive(Deserialize, Clone)]
pub struct Login {
    pub address: String,
    pub network: String,
    #[serde(rename = "walletStateInit")]
    pub state_init: String,
    pub proof: Proof,
}

#[derive(Deserialize, Clone)]
pub struct Proof {
    pub timestamp: u64,
    pub domain: Domain,
    pub payload: String,
    pub signature: String,
}

#[derive(Deserialize, Clone)]
pub struct Domain {
    #[serde(rename = "lengthBytes")]
    pub length: u32,
    pub value: String,
}

#[derive(Debug, PartialEq)]
pub enum ProofError {
    Invalid,
    WrongNetwork,
    Expired,
    UnsupportedWallet(String),
}

/// A proof in which everything fits so far.
#[derive(Debug)]
#[must_use]
pub enum Checked {
    /// The signature fits too: this wallet logs in.
    Done(Address),
    /// The signature is not checked yet: the key is only in the contract.
    NeedsLiveKey(Unsigned),
}

/// Not a login until `finish` has seen the wallet's key.
#[derive(Debug)]
pub struct Unsigned {
    address: Address,
    digest: [u8; 32],
    signature: Signature,
}

impl Unsigned {
    pub fn address(&self) -> &Address {
        &self.address
    }

    /// `key` is the one the wallet has now.
    pub fn finish(self, key: &[u8; 32]) -> Result<Address, ProofError> {
        VerifyingKey::from_bytes(key)
            .and_then(|k| k.verify_strict(&self.digest, &self.signature))
            .map_err(|_| ProofError::Invalid)?;
        Ok(self.address)
    }
}

pub fn digest(address: &Address, domain: &str, timestamp: u64, payload: &str) -> [u8; 32] {
    let mut m = b"ton-proof-item-v2/".to_vec();
    m.extend(address.workchain.to_be_bytes());
    m.extend(address.hash);
    m.extend((domain.len() as u32).to_le_bytes());
    m.extend(domain.as_bytes());
    m.extend(timestamp.to_le_bytes());
    m.extend(payload.as_bytes());
    let mut h = Sha256::new();
    h.update([0xff, 0xff]);
    h.update(b"ton-connect");
    h.update(Sha256::digest(&m));
    h.finalize().into()
}

/// Checks everything except the challenge itself (`proof.payload`): its origin
/// is checked by the vault, its single use by the store.
pub fn verify(
    login: &Login,
    domains: &[String],
    network: &str,
    now: u64,
) -> Result<Checked, ProofError> {
    let p = &login.proof;
    let address = Address::parse(&login.address).ok_or(ProofError::Invalid)?;
    if login.network != network {
        return Err(ProofError::WrongNetwork);
    }
    // A proof made for another site must not open an account here.
    if p.domain.length as usize != p.domain.value.len() || !domains.contains(&p.domain.value) {
        return Err(ProofError::Invalid);
    }
    if p.timestamp.abs_diff(now) > CLOCK_SKEW {
        return Err(ProofError::Expired);
    }
    let key = wallet_key(&login.state_init, &address).map_err(|e| match e {
        WalletError::Invalid => ProofError::Invalid,
        WalletError::UnknownCode(c) => ProofError::UnsupportedWallet(c),
    })?;
    let signature = BASE64_STANDARD
        .decode(&p.signature)
        .ok()
        .and_then(|s| Signature::from_slice(&s).ok())
        .ok_or(ProofError::Invalid)?;
    let proof = Unsigned {
        address,
        digest: digest(&address, &p.domain.value, p.timestamp, &p.payload),
        signature,
    };
    match key {
        WalletKey::Fixed(key) => proof.finish(&key).map(Checked::Done),
        WalletKey::Live => Ok(Checked::NeedsLiveKey(proof)),
    }
}
