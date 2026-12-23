//! API keys: docs/architecture.md, 4. The database keeps a key's hash, so a key is shown
//! once, and a stolen copy of the database opens nothing.
//!
//! A key spends from its account's channels. It cannot read chats or touch the balance.

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::{
    random,
    store::{ACCOUNT, Account, Result, Store, found, id, read_account, token_hash},
};

/// Tells our keys from others and lets scanners find leaked ones.
pub const PREFIX: &str = "sk-kai-";
/// The last use is written at most this often.
const MINUTE: u64 = 60;

#[derive(Debug, PartialEq, Serialize)]
pub struct Key {
    pub id: String,
    pub name: String,
    /// The last four characters.
    pub ending: String,
    pub created_at: u64,
    pub last_used_at: Option<u64>,
}

impl Store {
    /// The new key itself is the second value; nobody can get it again.
    /// `name` is already clean (names.rs).
    pub fn create_key(&self, account: &Account, name: &str, now: u64) -> Result<(Key, String)> {
        let secret = format!("{PREFIX}{}", hex::encode(random::<32>()));
        let key = Key {
            id: id(),
            name: name.into(),
            ending: secret[secret.len() - 4..].into(),
            created_at: now,
            last_used_at: None,
        };
        self.tx(|tx| {
            tx.execute(
                "INSERT INTO api_keys (id, account_id, name, ending, key_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![key.id, account.id, key.name, key.ending, token_hash(&secret), now],
            )?;
            Ok(())
        })?;
        Ok((key, secret))
    }

    /// Newest first.
    pub fn keys(&self, account: &Account) -> Result<Vec<Key>> {
        self.tx(|tx| {
            let mut q = tx.prepare(
                "SELECT id, name, ending, created_at, last_used_at FROM api_keys WHERE account_id = ?1 ORDER BY rowid DESC",
            )?;
            let keys = q.query_map([&account.id], |r| {
                Ok(Key { id: r.get(0)?, name: r.get(1)?, ending: r.get(2)?, created_at: r.get(3)?, last_used_at: r.get(4)? })
            })?;
            Ok(keys.collect::<rusqlite::Result<_>>()?)
        })
    }

    pub fn rename_key(&self, account: &Account, key: &str, name: &str) -> Result<()> {
        self.tx(|tx| {
            found(tx.execute(
                "UPDATE api_keys SET name = ?3 WHERE id = ?1 AND account_id = ?2",
                params![key, account.id, name],
            )?)
        })
    }

    /// It stops working at once. Its receipts stay, without its name.
    pub fn revoke_key(&self, account: &Account, key: &str) -> Result<()> {
        self.tx(|tx| {
            found(tx.execute(
                "DELETE FROM api_keys WHERE id = ?1 AND account_id = ?2",
                [key, &account.id],
            )?)
        })
    }

    /// Whose key this is, and the key's id.
    pub fn key_owner(&self, secret: &str, now: u64) -> Result<Option<(Account, String)>> {
        let hash = token_hash(secret);
        self.tx(|tx| {
            let owner = tx
                .query_row(
                    &format!("SELECT {ACCOUNT}, k.id FROM api_keys k JOIN accounts a ON a.id = k.account_id WHERE k.key_hash = ?1"),
                    [hash],
                    |r| Ok((read_account(r)?, r.get(5)?)),
                )
                .optional()?;
            if owner.is_some() {
                tx.execute(
                    "UPDATE api_keys SET last_used_at = ?2 WHERE key_hash = ?1 AND coalesce(last_used_at, 0) <= ?3",
                    params![hash, now, now.saturating_sub(MINUTE)],
                )?;
            }
            Ok(owner)
        })
    }
}
