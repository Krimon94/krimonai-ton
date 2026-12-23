//! Keys and encryption at rest: docs/architecture.md, 4.5.
//!
//! The master key wraps one random data key per account; the data key encrypts
//! that account's chats. Every ciphertext is bound to its place, so a row moved
//! to another account, chat or column does not open.

use std::{fs, path::Path};

use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::random;

/// Version of the format, first byte of every ciphertext.
const V1: u8 = 1;
/// How long a login challenge is good for.
pub const CHALLENGE_TTL: u64 = 10 * 60;

type Key = Zeroizing<[u8; 32]>;

#[derive(Debug)]
pub struct SealError;

/// A file with a secret. Only its owner may be able to read it.
pub fn read_secret(path: &Path) -> Result<Zeroizing<String>, String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path)
            .map_err(|e| e.to_string())?
            .permissions()
            .mode();
        if mode & 0o077 != 0 {
            return Err("other users can read the file; run chmod 600".into());
        }
    }
    Ok(Zeroizing::new(
        fs::read_to_string(path).map_err(|e| e.to_string())?,
    ))
}

pub struct Vault {
    wrap: Key,
    challenge: Key,
}

impl Vault {
    pub fn new(master: &[u8; 32]) -> Self {
        let hk = Hkdf::<Sha256>::new(None, master);
        let derive = |label: &[u8]| {
            let mut k = Zeroizing::new([0; 32]);
            hk.expand(label, k.as_mut())
                .expect("32 bytes is a valid length");
            k
        };
        Self {
            wrap: derive(b"kai/wrap/1"),
            challenge: derive(b"kai/challenge/1"),
        }
    }

    pub fn from_file(path: &Path) -> Result<Self, String> {
        let text = read_secret(path)?;
        let mut master = Zeroizing::new([0; 32]);
        hex::decode_to_slice(text.trim(), master.as_mut())
            .map_err(|_| "expected 64 hex characters")?;
        Ok(Self::new(&master))
    }

    /// A new data key and its wrapped form for the database.
    pub fn new_data_key(&self, account: &str) -> (DataKey, Vec<u8>) {
        let key: Key = Zeroizing::new(random());
        let wrapped = seal(&self.wrap, &["wrap", account], key.as_ref());
        (DataKey(key), wrapped)
    }

    pub fn unwrap(&self, account: &str, wrapped: &[u8]) -> Result<DataKey, SealError> {
        let plain = Zeroizing::new(open(&self.wrap, &["wrap", account], wrapped)?);
        let key = <[u8; 32]>::try_from(plain.as_slice()).map_err(|_| SealError)?;
        Ok(DataKey(Zeroizing::new(key)))
    }

    /// A channel's session key for the database, bound to that channel's address.
    pub fn seal_session(&self, channel: &str, key: &[u8; 32]) -> Vec<u8> {
        seal(&self.wrap, &["session", channel], key)
    }

    pub fn open_session(
        &self,
        channel: &str,
        sealed: &[u8],
    ) -> Result<Zeroizing<[u8; 32]>, SealError> {
        let plain = Zeroizing::new(open(&self.wrap, &["session", channel], sealed)?);
        Ok(Zeroizing::new(
            plain.as_slice().try_into().map_err(|_| SealError)?,
        ))
    }

    /// A login challenge carries its own expiry and our signature, so strangers
    /// asking for challenges leave nothing in the database.
    pub fn challenge(&self, now: u64) -> (String, u64) {
        let expires = now + CHALLENGE_TTL;
        let mut b = random::<16>().to_vec();
        b.extend(expires.to_be_bytes());
        let mac = self.mac(&b).finalize().into_bytes();
        b.extend(&mac[..16]);
        (hex::encode(b), expires)
    }

    /// Expiry of a challenge we made and that is still good.
    pub fn check_challenge(&self, challenge: &str, now: u64) -> Option<u64> {
        let mut b = [0; 40];
        hex::decode_to_slice(challenge, &mut b).ok()?;
        self.mac(&b[..24]).verify_truncated_left(&b[24..]).ok()?;
        let expires = u64::from_be_bytes(b[16..24].try_into().ok()?);
        (now < expires).then_some(expires)
    }

    fn mac(&self, data: &[u8]) -> Hmac<Sha256> {
        <Hmac<Sha256> as Mac>::new_from_slice(self.challenge.as_ref())
            .expect("any key length works")
            .chain_update(data)
    }
}

/// One account's key. Lives only while a request is served.
pub struct DataKey(Key);

impl DataKey {
    pub fn seal(&self, place: &[&str], plain: &str) -> Vec<u8> {
        seal(&self.0, place, plain.as_bytes())
    }

    pub fn open(&self, place: &[&str], sealed: &[u8]) -> Result<String, SealError> {
        String::from_utf8(open(&self.0, place, sealed)?).map_err(|_| SealError)
    }
}

fn aad(place: &[&str]) -> Vec<u8> {
    let mut out = vec![V1];
    for part in place {
        out.extend((part.len() as u32).to_be_bytes());
        out.extend(part.as_bytes());
    }
    out
}

fn seal(key: &Key, place: &[&str], plain: &[u8]) -> Vec<u8> {
    let nonce = random::<24>();
    let body = XChaCha20Poly1305::new(key.as_ref().into())
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plain,
                aad: &aad(place),
            },
        )
        .expect("the text is far below the cipher's limit");
    [&[V1][..], &nonce, &body].concat()
}

fn open(key: &Key, place: &[&str], sealed: &[u8]) -> Result<Vec<u8>, SealError> {
    let (head, body) = sealed.split_at_checked(25).ok_or(SealError)?;
    if head[0] != V1 {
        return Err(SealError);
    }
    XChaCha20Poly1305::new(key.as_ref().into())
        .decrypt(
            XNonce::from_slice(&head[1..]),
            Payload {
                msg: body,
                aad: &aad(place),
            },
        )
        .map_err(|_| SealError)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_opens_only_in_its_place() {
        let v = Vault::new(&[7; 32]);
        let (key, wrapped) = v.new_data_key("alice");
        let sealed = key.seal(&["title", "chat1"], "секрет");
        assert_eq!(key.open(&["title", "chat1"], &sealed).unwrap(), "секрет");
        assert!(key.open(&["title", "chat2"], &sealed).is_err());
        assert!(key.open(&["titlec", "hat1"], &sealed).is_err());
        assert_eq!(
            v.unwrap("alice", &wrapped)
                .unwrap()
                .open(&["title", "chat1"], &sealed)
                .unwrap(),
            "секрет"
        );
        assert!(v.unwrap("bob", &wrapped).is_err());
        assert!(Vault::new(&[8; 32]).unwrap("alice", &wrapped).is_err());
        for i in 0..sealed.len() {
            let mut bad = sealed.clone();
            bad[i] ^= 1;
            assert!(key.open(&["title", "chat1"], &bad).is_err());
            assert!(key.open(&["title", "chat1"], &sealed[..i]).is_err());
        }
    }

    #[test]
    fn challenge_is_ours_and_expires() {
        let v = Vault::new(&[7; 32]);
        let (c, expires) = v.challenge(1000);
        assert_eq!(v.check_challenge(&c, 1000), Some(expires));
        assert_eq!(v.check_challenge(&c, expires), None);
        assert_eq!(Vault::new(&[8; 32]).check_challenge(&c, 1000), None);
        let mut later = c.clone().into_bytes();
        later[47] ^= 1; // last digit of the expiry
        assert_eq!(
            v.check_challenge(std::str::from_utf8(&later).unwrap(), 1000),
            None
        );
    }
}
