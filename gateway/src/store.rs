//! Accounts, sessions and encrypted chats in SQLite: docs/architecture.md, 4.5.
//!
//! One account = one wallet address, for good. Titles and messages are stored
//! only encrypted; ids, times and roles are not.

use std::{path::Path, sync::Mutex};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{
    asset::Asset,
    ledger::{Receipt, receipt_of},
    names, random,
    vault::{DataKey, SealError, Vault},
};

pub const SESSION_TTL: u64 = 30 * 24 * 3600;
pub const LANGUAGES: [&str; 3] = ["en", "ru", "zh"];

/// One step per release, never edited afterwards. `user_version` counts them.
/// Most chats one account keeps (Denis, 2026-12-22). The next one is refused until a chat is deleted.
pub const MOST_CHATS: usize = 100;
/// A chat nobody wrote in for this many days is deleted by `expire_chats`.
pub const CHAT_DAYS: u64 = 90;
/// Chats deleted in one transaction, so the database is never locked for long.
pub const EXPIRE_BATCH: usize = 100;

const MIGRATIONS: [&str; 10] = [
    "
CREATE TABLE accounts (
    id TEXT PRIMARY KEY,
    wallet_address TEXT NOT NULL UNIQUE,
    language TEXT NOT NULL DEFAULT 'en',
    created_at INTEGER NOT NULL
) STRICT;
CREATE TRIGGER accounts_wallet_is_fixed BEFORE UPDATE OF wallet_address ON accounts
BEGIN SELECT RAISE(ABORT, 'wallet_address never changes'); END;

CREATE TABLE credentials (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id),
    kind TEXT NOT NULL,
    public_data TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL,
    UNIQUE (kind, public_data)
) STRICT;

CREATE TABLE sessions (
    token_hash BLOB PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id),
    credential_id TEXT NOT NULL REFERENCES credentials(id),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;

CREATE TABLE used_challenges (
    challenge TEXT PRIMARY KEY,
    expires_at INTEGER NOT NULL
) STRICT;

CREATE TABLE key_wraps (
    account_id TEXT NOT NULL REFERENCES accounts(id),
    kind TEXT NOT NULL,
    wrapped_key BLOB NOT NULL,
    PRIMARY KEY (account_id, kind)
) STRICT;

CREATE TABLE chats (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id),
    title BLOB NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
CREATE INDEX chats_by_account ON chats (account_id, updated_at);

CREATE TABLE messages (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    content BLOB NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX messages_by_chat ON messages (chat_id, seq);
",
    "
CREATE TABLE accepted_terms (
    account_id TEXT NOT NULL REFERENCES accounts(id),
    version TEXT NOT NULL,
    accepted_at INTEGER NOT NULL
) STRICT;
CREATE INDEX accepted_terms_by_account ON accepted_terms (account_id);
",
    "
-- Rows are never deleted: an address that was served once is never served again.
CREATE TABLE channels (
    address TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id),
    asset TEXT NOT NULL CHECK (asset IN ('gram', 'usdt')),
    fee_bps INTEGER NOT NULL,
    max_deposit INTEGER NOT NULL,
    params_hash BLOB NOT NULL,
    session_key BLOB NOT NULL,
    state TEXT NOT NULL DEFAULT 'offered'
        CHECK (state IN ('offered', 'open', 'withdrawing', 'forced', 'closed', 'gone')),
    created_at INTEGER NOT NULL,
    valid_until INTEGER NOT NULL,
    opened_at INTEGER,
    withdrawn_at INTEGER,
    ended_at INTEGER,
    -- As the chain shows it.
    deposited INTEGER NOT NULL DEFAULT 0,
    settled INTEGER NOT NULL DEFAULT 0,
    closed_at INTEGER,
    unpaid INTEGER NOT NULL DEFAULT 0,
    missing INTEGER NOT NULL DEFAULT 0,
    -- Everything charged since the start, in units and billionths of a unit. Only grows.
    charged INTEGER NOT NULL DEFAULT 0,
    charged_rest INTEGER NOT NULL DEFAULT 0,
    -- Since when there is enough to settle, and how much was enough then.
    due_since INTEGER,
    due_units INTEGER
) STRICT;
CREATE INDEX channels_by_account ON channels (account_id);
CREATE INDEX channels_alive ON channels (state) WHERE state <> 'gone';
CREATE TRIGGER charged_only_grows BEFORE UPDATE OF charged, charged_rest ON channels
WHEN NEW.charged < OLD.charged OR NEW.charged = OLD.charged AND NEW.charged_rest < OLD.charged_rest
BEGIN SELECT RAISE(ABORT, 'the total only grows'); END;

-- Money that a running request may still need.
CREATE TABLE holds (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    channel TEXT NOT NULL REFERENCES channels(address),
    units INTEGER NOT NULL,
    rest INTEGER NOT NULL,
    usd INTEGER NOT NULL,
    rate INTEGER NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX holds_by_channel ON holds (channel);

-- One per paid request. The units of a channel's charges add up to its total.
CREATE TABLE charges (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    channel TEXT NOT NULL REFERENCES channels(address),
    usd INTEGER NOT NULL,
    rate INTEGER NOT NULL,
    units INTEGER NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX charges_by_channel ON charges (channel);
",
    "
-- The coin button: which channel a request tries first.
ALTER TABLE accounts ADD COLUMN pays_with TEXT CHECK (pays_with IN ('gram', 'usdt'));

-- Plain names: they are no part of the chats, whose key can be thrown away.
CREATE TABLE api_keys (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id),
    name TEXT NOT NULL,
    -- The last characters, to tell keys apart in the list.
    ending TEXT NOT NULL,
    key_hash BLOB NOT NULL UNIQUE,
    created_at INTEGER NOT NULL,
    last_used_at INTEGER
) STRICT;
CREATE INDEX api_keys_by_account ON api_keys (account_id);

-- A charge is also a receipt. `receipt` is its public id: the row's own number would
-- tell everybody how many requests we serve. `total`: units charged to the channel so far.
ALTER TABLE charges ADD COLUMN receipt TEXT NOT NULL DEFAULT '';
ALTER TABLE charges ADD COLUMN model TEXT NOT NULL DEFAULT '';
ALTER TABLE charges ADD COLUMN input INTEGER NOT NULL DEFAULT 0;
ALTER TABLE charges ADD COLUMN cached INTEGER NOT NULL DEFAULT 0;
ALTER TABLE charges ADD COLUMN output INTEGER NOT NULL DEFAULT 0;
ALTER TABLE charges ADD COLUMN usd_input INTEGER NOT NULL DEFAULT 0;
ALTER TABLE charges ADD COLUMN total INTEGER NOT NULL DEFAULT 0;
-- May name a key that was revoked since.
ALTER TABLE charges ADD COLUMN api_key TEXT;
UPDATE charges SET receipt = lower(hex(randomblob(16)));
CREATE UNIQUE INDEX charges_by_receipt ON charges (receipt);

ALTER TABLE messages ADD COLUMN ending TEXT;
ALTER TABLE messages ADD COLUMN charge INTEGER REFERENCES charges(id);
",
    "
-- When the owner asked the contract to close without us.
ALTER TABLE channels ADD COLUMN closing_at INTEGER;

-- Referral links. Who invited an account is fixed by its first channel.
ALTER TABLE accounts ADD COLUMN code TEXT;
CREATE UNIQUE INDEX accounts_code ON accounts (code);
ALTER TABLE accounts ADD COLUMN invited_by TEXT REFERENCES accounts(id);
CREATE INDEX accounts_invited_by ON accounts (invited_by) WHERE invited_by IS NOT NULL;
-- As it is written in the contract.
ALTER TABLE channels ADD COLUMN referrer TEXT REFERENCES accounts(id);
ALTER TABLE channels ADD COLUMN referrer_bps INTEGER NOT NULL DEFAULT 0;
CREATE INDEX channels_by_referrer ON channels (referrer) WHERE referrer IS NOT NULL;
",
    "
-- For the totals of a day and a month.
CREATE INDEX charges_by_time ON charges (created_at);
",
    "
-- A request paid from two channels: the second one's part points at the first one's
-- charge, which is the receipt. Parts carry money only, no tokens.
ALTER TABLE charges ADD COLUMN part_of INTEGER REFERENCES charges(id);
CREATE INDEX charges_parts ON charges (part_of) WHERE part_of IS NOT NULL;
",
    "
-- Which device and app a login is on, such as iphone-telegram: for the list of logins in the
-- profile (Denis, 2026-12-21). Never the address.
ALTER TABLE sessions ADD COLUMN device TEXT;
",
    "
-- When we last sent `Retry` to a closed USDT channel: `DestroyClosed` waits for its transfers
-- to land (attack review, contract 3).
ALTER TABLE channels ADD COLUMN retried_at INTEGER;
",
    "
-- The daily deletion of chats nobody wrote in for CHAT_DAYS looks them up by age alone.
CREATE INDEX chats_by_age ON chats (updated_at);
",
];

#[derive(Debug)]
pub enum StoreError {
    /// No such thing, or it belongs to someone else: the answer is the same.
    NotFound,
    /// The login challenge was used before.
    Replayed,
    /// The browser is logged in to another wallet's account.
    OtherWallet,
    /// A wallet on a sanctions list gets no new account.
    NotAccepted,
    /// The account has a channel in this asset already.
    ChannelExists,
    /// Too many channels asked for and not opened.
    TooManyOffers,
    /// The account has `MOST_CHATS` chats already.
    TooManyChats,
    Sealed,
    Sql(rusqlite::Error),
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sql(e)
    }
}

impl From<SealError> for StoreError {
    fn from(_: SealError) -> Self {
        Self::Sealed
    }
}

pub(crate) type Result<T> = std::result::Result<T, StoreError>;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Account {
    #[serde(skip)]
    pub id: String,
    pub address: String,
    pub language: String,
    /// The last version of the Terms this account accepted.
    #[serde(skip)]
    pub terms: Option<String>,
    /// The channel it chose to pay with.
    #[serde(skip)]
    pub pays_with: Option<Asset>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Debug, PartialEq)]
pub struct Message {
    pub id: String,
    pub role: Role,
    pub content: String,
    pub created_at: u64,
    /// Of an answer.
    pub ending: Option<Ending>,
    pub receipt: Option<Receipt>,
}

/// How an answer ended.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Ending {
    Whole,
    /// It reached the longest length that the model or the money allows.
    Limit,
    /// It broke off on the way to us.
    Cut,
    /// The person stopped it or left.
    Stopped,
    /// Pictures were made. The server keeps no picture: the site keeps it on the device,
    /// and the chat keeps this line with the question as its prompt.
    Picture,
}

impl Ending {
    const ALL: [(Ending, &str); 5] = [
        (Ending::Whole, "whole"),
        (Ending::Limit, "limit"),
        (Ending::Cut, "cut"),
        (Ending::Stopped, "stopped"),
        (Ending::Picture, "picture"),
    ];

    fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(e, _)| *e == self)
            .map_or("", |(_, name)| name)
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, n)| *n == name).map(|(e, _)| *e)
    }
}

/// An answer to save together with its charge. It replaces an earlier answer to the same question.
pub struct Answer {
    pub account: Account,
    pub chat: String,
    pub content: String,
    pub ending: Ending,
}

/// How many messages one page has.
const PAGE: usize = 100;

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Assistant => "assistant",
        }
    }
}

pub struct Session {
    pub token: String,
    pub expires_at: u64,
    pub account: Account,
}

/// One login of an account, for its list in the profile.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Login {
    pub id: i64,
    pub device: Option<String>,
    pub created_at: u64,
    /// The login that asks.
    pub current: bool,
}

pub struct Store {
    db: Mutex<Connection>,
    vault: Vault,
}

pub(crate) fn id() -> String {
    hex::encode(random::<16>())
}

/// The database keeps only hashes, so a stolen copy opens no session.
pub(crate) fn token_hash(token: &str) -> [u8; 32] {
    Sha256::digest(token).into()
}

impl Store {
    pub fn open(path: &Path, vault: Vault) -> Result<Self> {
        // SQLite gives its -wal and -shm files the same permissions as the main file.
        #[cfg(unix)]
        if path != Path::new(":memory:") {
            use std::os::unix::fs::OpenOptionsExt;
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path);
        }
        let mut db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        // Deleted chats are overwritten in the file, not only unlinked.
        db.pragma_update(None, "secure_delete", true)?;
        let done: usize = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (n, step) in MIGRATIONS.iter().enumerate().skip(done) {
            let tx = db.transaction()?;
            tx.execute_batch(step)?;
            tx.pragma_update(None, "user_version", n as i64 + 1)?;
            tx.commit()?;
        }
        // Requests that ran when the gateway stopped are over.
        db.execute("DELETE FROM holds", [])?;
        Ok(Self {
            db: Mutex::new(db),
            vault,
        })
    }

    /// Whether this database and this master key belong together: opens every key in it.
    /// For a copy that came back from a backup. Says how many keys of accounts and channels.
    pub fn check(&self) -> std::result::Result<(usize, usize), String> {
        type Rows = Vec<(String, Vec<u8>)>;
        let odd = |_| "the database cannot be read".to_string();
        let (whole, accounts, channels) = self
            .tx(|tx| {
                let rows = |sql: &str| -> Result<Rows> {
                    let mut q = tx.prepare(sql)?;
                    Ok(q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<rusqlite::Result<_>>()?)
                };
                let whole: String = tx.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
                let accounts = rows("SELECT account_id, wrapped_key FROM key_wraps")?;
                Ok((
                    whole,
                    accounts,
                    rows("SELECT address, session_key FROM channels")?,
                ))
            })
            .map_err(odd)?;
        if whole != "ok" {
            return Err("the database is damaged".into());
        }
        let wrong = "the master key does not fit this database";
        for (account, key) in &accounts {
            self.vault.unwrap(account, key).map_err(|_| wrong)?;
        }
        for (channel, key) in &channels {
            self.vault.open_session(channel, key).map_err(|_| wrong)?;
        }
        Ok((accounts.len(), channels.len()))
    }

    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    /// All or nothing: an error rolls everything back.
    pub(crate) fn tx<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        // A panic inside rolled its transaction back, so the connection is still good.
        let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let tx = db.transaction()?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    // ---- accounts and sessions

    /// After `proof::verify`. Makes the account on the wallet's first login.
    /// `current` is the token the browser already has: a live session of another
    /// wallet stops the login (S1d), the user logs out first.
    /// `listed`: the wallet is on a sanctions list. An old account still opens, for its money and chats.
    pub fn log_in(
        &self,
        address: &str,
        challenge: (&str, u64),
        current: Option<&str>,
        terms: &str,
        only_known: bool,
        now: u64,
    ) -> Result<Session> {
        self.tx(|tx| {
            if let Some(a) = current.map(|t| session_account(tx, t, now)).transpose()?.flatten()
                && a.address != address
            {
                return Err(StoreError::OtherWallet);
            }
            tx.execute("DELETE FROM used_challenges WHERE expires_at <= ?1", [now])?;
            tx.execute("DELETE FROM sessions WHERE expires_at <= ?1", [now])?;
            if tx.execute("INSERT OR IGNORE INTO used_challenges VALUES (?1, ?2)", params![challenge.0, challenge.1])? == 0 {
                return Err(StoreError::Replayed);
            }
            let known: Option<(String, String)> = tx
                .query_row(
                    "SELECT account_id, id FROM credentials WHERE kind = 'ton_wallet' AND public_data = ?1",
                    [address],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let (account, credential) = match known {
                Some(k) => k,
                None if only_known => return Err(StoreError::NotAccepted),
                None => {
                    let (account, credential) = (id(), id());
                    tx.execute(
                        "INSERT INTO accounts (id, wallet_address, created_at) VALUES (?1, ?2, ?3)",
                        params![account, address, now],
                    )?;
                    tx.execute(
                        "INSERT INTO credentials VALUES (?1, ?2, 'ton_wallet', ?3, ?4, ?4)",
                        params![credential, account, address, now],
                    )?;
                    let (_, wrapped) = self.vault.new_data_key(&account);
                    tx.execute("INSERT INTO key_wraps VALUES (?1, 'server', ?2)", params![account, wrapped])?;
                    (account, credential)
                }
            };
            tx.execute("UPDATE credentials SET last_used_at = ?2 WHERE id = ?1", params![credential, now])?;
            accept(tx, &account, terms, now)?;
            if let Some(t) = current {
                tx.execute("DELETE FROM sessions WHERE token_hash = ?1", [token_hash(t)])?;
            }
            let token = hex::encode(random::<32>());
            let expires_at = now + SESSION_TTL;
            tx.execute(
                "INSERT INTO sessions (token_hash, account_id, credential_id, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![token_hash(&token), account, credential, now, expires_at],
            )?;
            let account = session_account(tx, &token, now)?.ok_or(StoreError::NotFound)?;
            Ok(Session { token, expires_at, account })
        })
    }

    pub fn session(&self, token: &str, now: u64) -> Result<Option<Account>> {
        self.tx(|tx| session_account(tx, token, now))
    }

    /// The same, and when the wallet signed this login.
    pub fn session_since(&self, token: &str, now: u64) -> Result<Option<(Account, u64)>> {
        self.tx(|tx| {
            let Some(account) = session_account(tx, token, now)? else {
                return Ok(None);
            };
            let sql = "SELECT created_at FROM sessions WHERE token_hash = ?1";
            Ok(Some((
                account,
                tx.query_row(sql, [token_hash(token)], |r| r.get(0))?,
            )))
        })
    }

    /// The device of a login that has just begun, such as `iphone-telegram`.
    pub fn set_device(&self, token: &str, device: &str) -> Result<()> {
        self.tx(|tx| {
            Ok(tx
                .execute(
                    "UPDATE sessions SET device = ?2 WHERE token_hash = ?1",
                    params![token_hash(token), device],
                )
                .map(drop)?)
        })
    }

    /// The account's live logins, the newest first; `token` is the one that asks.
    pub fn logins(&self, account: &Account, token: &str, now: u64) -> Result<Vec<Login>> {
        self.tx(|tx| {
            let mine = token_hash(token);
            let mut q = tx.prepare(
                "SELECT rowid, device, created_at, token_hash = ?3 FROM sessions
                 WHERE account_id = ?1 AND expires_at > ?2 ORDER BY created_at DESC, rowid DESC",
            )?;
            let rows = q.query_map(params![account.id, now, mine], |r| {
                Ok(Login {
                    id: r.get(0)?,
                    device: r.get(1)?,
                    created_at: r.get(2)?,
                    current: r.get(3)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Ends one login of the account; false if it has none such.
    pub fn log_out_login(&self, account: &Account, id: i64) -> Result<bool> {
        self.tx(|tx| {
            Ok(tx.execute(
                "DELETE FROM sessions WHERE rowid = ?2 AND account_id = ?1",
                params![account.id, id],
            )? == 1)
        })
    }

    pub fn log_out(&self, token: &str) -> Result<()> {
        self.tx(|tx| {
            Ok(tx
                .execute(
                    "DELETE FROM sessions WHERE token_hash = ?1",
                    [token_hash(token)],
                )
                .map(drop)?)
        })
    }

    /// On every device. API keys are not logins and stay.
    pub fn log_out_everywhere(&self, account: &Account) -> Result<()> {
        self.tx(|tx| {
            Ok(tx
                .execute("DELETE FROM sessions WHERE account_id = ?1", [&account.id])
                .map(drop)?)
        })
    }

    /// A new version of the Terms, accepted inside a live session.
    pub fn accept_terms(&self, account: &Account, version: &str, now: u64) -> Result<()> {
        self.tx(|tx| accept(tx, &account.id, version, now))
    }

    pub fn set_language(&self, account: &Account, language: &str) -> Result<()> {
        self.tx(|tx| {
            Ok(tx
                .execute(
                    "UPDATE accounts SET language = ?2 WHERE id = ?1",
                    params![account.id, language],
                )
                .map(drop)?)
        })
    }

    // ---- chats

    fn key(&self, tx: &Transaction, account: &Account) -> Result<DataKey> {
        let wrapped: Vec<u8> = tx.query_row(
            "SELECT wrapped_key FROM key_wraps WHERE account_id = ?1 AND kind = 'server'",
            [&account.id],
            |r| r.get(0),
        )?;
        Ok(self.vault.unwrap(&account.id, &wrapped)?)
    }

    /// `title` is already clean (names.rs).
    pub fn create_chat(&self, account: &Account, title: &str, now: u64) -> Result<Chat> {
        self.tx(|tx| self.new_chat(tx, account, title, now))
    }

    /// Whether the account may have one more chat.
    pub fn chat_room(&self, account: &Account) -> Result<()> {
        self.tx(|tx| Self::room(tx, account))
    }

    fn room(tx: &Transaction, account: &Account) -> Result<()> {
        let count: usize = tx.query_row(
            "SELECT count(*) FROM chats WHERE account_id = ?1",
            [&account.id],
            |r| r.get(0),
        )?;
        if count >= MOST_CHATS {
            return Err(StoreError::TooManyChats);
        }
        Ok(())
    }

    /// Deletes up to `EXPIRE_BATCH` chats (their messages go with them) that nobody wrote in for
    /// `CHAT_DAYS` days. Returns how many. Receipts, charges, channels and the ledger are not touched.
    pub fn expire_chats(&self, now: u64) -> Result<usize> {
        let before = now.saturating_sub(CHAT_DAYS * 86_400);
        let n = self.tx(|tx| {
            Ok(tx.execute(
                "DELETE FROM chats WHERE id IN
                 (SELECT id FROM chats WHERE updated_at < ?1 LIMIT ?2)",
                params![before, EXPIRE_BATCH],
            )?)
        })?;
        if n > 0 {
            self.forget()?;
        }
        Ok(n)
    }

    fn new_chat(&self, tx: &Transaction, account: &Account, title: &str, now: u64) -> Result<Chat> {
        Self::room(tx, account)?;
        let id = id();
        let sealed = self.key(tx, account)?.seal(&["title", &id], title);
        tx.execute(
            "INSERT INTO chats VALUES (?1, ?2, ?3, ?4, ?4)",
            params![id, account.id, sealed, now],
        )?;
        Ok(Chat {
            id,
            title: title.into(),
            created_at: now,
            updated_at: now,
        })
    }

    /// Newest first.
    pub fn chats(&self, account: &Account) -> Result<Vec<Chat>> {
        self.tx(|tx| {
            let key = self.key(tx, account)?;
            let mut q = tx.prepare(
                "SELECT id, title, created_at, updated_at FROM chats WHERE account_id = ?1
                 ORDER BY updated_at DESC, rowid DESC",
            )?;
            let mut rows = q.query([&account.id])?;
            let mut out = vec![];
            while let Some(r) = rows.next()? {
                let id: String = r.get(0)?;
                let title = key.open(&["title", &id], &r.get::<_, Vec<u8>>(1)?)?;
                out.push(Chat {
                    id,
                    title,
                    created_at: r.get(2)?,
                    updated_at: r.get(3)?,
                });
            }
            Ok(out)
        })
    }

    pub fn rename_chat(&self, account: &Account, chat: &str, title: &str) -> Result<()> {
        self.tx(|tx| {
            let sealed = self.key(tx, account)?.seal(&["title", chat], title);
            found(tx.execute(
                "UPDATE chats SET title = ?3 WHERE id = ?1 AND account_id = ?2",
                params![chat, account.id, sealed],
            )?)
        })
    }

    pub fn delete_chat(&self, account: &Account, chat: &str) -> Result<()> {
        self.tx(|tx| {
            found(tx.execute(
                "DELETE FROM chats WHERE id = ?1 AND account_id = ?2",
                params![chat, account.id],
            )?)
        })?;
        self.forget()
    }

    /// Deletes all chats and the data key; new chats get a new key.
    pub fn delete_all_chats(&self, account: &Account) -> Result<()> {
        self.tx(|tx| {
            tx.execute("DELETE FROM chats WHERE account_id = ?1", [&account.id])?;
            let (_, wrapped) = self.vault.new_data_key(&account.id);
            tx.execute(
                "UPDATE key_wraps SET wrapped_key = ?2 WHERE account_id = ?1 AND kind = 'server'",
                params![account.id, wrapped],
            )?;
            Ok(())
        })?;
        self.forget()
    }

    /// Deleted rows also leave the write-ahead log.
    fn forget(&self) -> Result<()> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        Ok(db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?)
    }

    // ---- messages

    /// Written by the gateway itself while it serves a request, never by the site.
    pub fn add_message(
        &self,
        account: &Account,
        chat: &str,
        role: Role,
        content: &str,
        now: u64,
    ) -> Result<Message> {
        self.tx(|tx| self.new_message(tx, account, chat, role, content, now))
    }

    fn new_message(
        &self,
        tx: &Transaction,
        account: &Account,
        chat: &str,
        role: Role,
        content: &str,
        now: u64,
    ) -> Result<Message> {
        found(tx.execute(
            "UPDATE chats SET updated_at = ?3 WHERE id = ?1 AND account_id = ?2",
            params![chat, account.id, now],
        )?)?;
        let id = id();
        let sealed = self
            .key(tx, account)?
            .seal(&["message", chat, &id, role.name()], content);
        tx.execute(
            "INSERT INTO messages (id, chat_id, role, content, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, chat, role.name(), sealed, now],
        )?;
        Ok(Message {
            id,
            role,
            content: content.into(),
            created_at: now,
            ending: None,
            receipt: None,
        })
    }

    /// The whole chat, oldest first.
    pub fn messages(&self, account: &Account, chat: &str) -> Result<Vec<Message>> {
        self.tx(|tx| self.read_messages(tx, account, chat, i64::MAX, -1))
    }

    /// One page, oldest first, and whether there are older ones. `before` is the first
    /// message of the page after it; without it the newest page comes.
    pub fn message_page(
        &self,
        account: &Account,
        chat: &str,
        before: Option<&str>,
    ) -> Result<(Vec<Message>, bool)> {
        self.tx(|tx| {
            let before = match before {
                None => i64::MAX,
                Some(id) => tx
                    .query_row(
                        "SELECT seq FROM messages WHERE id = ?1 AND chat_id = ?2",
                        [id, chat],
                        |r| r.get(0),
                    )
                    .optional()?
                    .ok_or(StoreError::NotFound)?,
            };
            let mut list = self.read_messages(tx, account, chat, before, PAGE as i64 + 1)?;
            let more = list.len() > PAGE;
            list.drain(..list.len().saturating_sub(PAGE));
            Ok((list, more))
        })
    }

    /// The last `limit` messages before `before`, oldest first. -1 is no limit.
    fn read_messages(
        &self,
        tx: &Transaction,
        account: &Account,
        chat: &str,
        before: i64,
        limit: i64,
    ) -> Result<Vec<Message>> {
        tx.query_row(
            "SELECT 1 FROM chats WHERE id = ?1 AND account_id = ?2",
            [chat, &account.id],
            |_| Ok(()),
        )
        .optional()?
        .ok_or(StoreError::NotFound)?;
        let key = self.key(tx, account)?;
        let mut q = tx.prepare(
            "SELECT id, role, content, created_at, ending, charge FROM messages
             WHERE chat_id = ?1 AND seq < ?2 ORDER BY seq DESC LIMIT ?3",
        )?;
        let mut rows = q.query(params![chat, before, limit])?;
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            let role = if r.get::<_, String>(1)? == "user" {
                Role::User
            } else {
                Role::Assistant
            };
            let content = key.open(
                &["message", chat, &id, role.name()],
                &r.get::<_, Vec<u8>>(2)?,
            )?;
            let ending = r
                .get::<_, Option<String>>(4)?
                .and_then(|e| Ending::parse(&e));
            let receipt = r
                .get::<_, Option<i64>>(5)?
                .map(|charge| receipt_of(tx, charge))
                .transpose()?;
            out.push(Message {
                id,
                role,
                content,
                created_at: r.get(3)?,
                ending,
                receipt,
            });
        }
        out.reverse();
        Ok(out)
    }

    /// First message of a new chat: the chat takes its name from it.
    pub fn start_chat(
        &self,
        account: &Account,
        message: &str,
        now: u64,
    ) -> Result<(Chat, Message)> {
        let title = names::from_message(message);
        self.tx(|tx| {
            let chat = self.new_chat(
                tx,
                account,
                if title.is_empty() { "New chat" } else { &title },
                now,
            )?;
            let message = self.new_message(tx, account, &chat.id, Role::User, message, now)?;
            Ok((chat, message))
        })
    }
}

/// Saves an answer in place of older ones to the same question.
pub(crate) fn add(
    store: &Store,
    tx: &Transaction,
    a: &Answer,
    charge: i64,
    now: u64,
) -> Result<Message> {
    let mut message =
        store.new_message(tx, &a.account, &a.chat, Role::Assistant, &a.content, now)?;
    tx.execute(
        "UPDATE messages SET ending = ?2, charge = ?3 WHERE id = ?1",
        params![message.id, a.ending.name(), charge],
    )?;
    tx.execute(
        "DELETE FROM messages WHERE chat_id = ?1 AND role = 'assistant' AND id <> ?2
            AND seq > (SELECT max(seq) FROM messages WHERE chat_id = ?1 AND role = 'user')",
        [&a.chat, &message.id],
    )?;
    (message.ending, message.receipt) = (Some(a.ending), Some(receipt_of(tx, charge)?));
    Ok(message)
}

/// A history of changes: accepting the same version again and again keeps the first time.
fn accept(tx: &Transaction, account: &str, version: &str, now: u64) -> Result<()> {
    Ok(tx
        .execute(
            "INSERT INTO accepted_terms SELECT ?1, ?2, ?3 WHERE ?2 IS NOT
             (SELECT version FROM accepted_terms WHERE account_id = ?1 ORDER BY rowid DESC LIMIT 1)",
            params![account, version, now],
        )
        .map(drop)?)
}

fn session_account(tx: &Transaction, token: &str, now: u64) -> Result<Option<Account>> {
    Ok(tx
        .query_row(
            &format!(
                "SELECT {ACCOUNT} FROM sessions s JOIN accounts a ON a.id = s.account_id
                 WHERE s.token_hash = ?1 AND s.expires_at > ?2"
            ),
            params![token_hash(token), now],
            read_account,
        )
        .optional()?)
}

pub(crate) const ACCOUNT: &str = "a.id, a.wallet_address, a.language,
    (SELECT version FROM accepted_terms t WHERE t.account_id = a.id ORDER BY t.rowid DESC LIMIT 1), a.pays_with";

pub(crate) fn read_account(r: &rusqlite::Row) -> rusqlite::Result<Account> {
    let pays_with = r
        .get::<_, Option<String>>(4)?
        .and_then(|name| Asset::parse(&name));
    Ok(Account {
        id: r.get(0)?,
        address: r.get(1)?,
        language: r.get(2)?,
        terms: r.get(3)?,
        pays_with,
    })
}

pub(crate) fn found(rows: usize) -> Result<()> {
    if rows == 0 {
        Err(StoreError::NotFound)
    } else {
        Ok(())
    }
}
