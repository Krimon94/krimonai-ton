//! The PaymentChannel contract as the gateway sees it: its address, the messages
//! we sign for it, its state. Layouts: contracts/contracts/types.tolk. The files in
//! contracts/tests/gateway are made here and run against the real contract there.

use ed25519_dalek::{Signer, SigningKey};

use crate::{
    cell::{Builder, Cell},
    ton::Address,
};

/// Compiled PaymentChannel. Changing the contract means changing this file and
/// `CODE_HASH`; channels opened before keep the code they have.
const CODE: &str = include_str!("channel-code.txt");
pub const CODE_HASH: &str = "623a272a2c41db59aa301ab11b8d61dffc503032516fb2932450a5c20caea77d";
/// Contract 1.0.0 (testnet only). It stores its data the same way as 1.0.1, but its TopUp
/// counts the whole value, and its Activate has no network.
pub const OLD_CODE_HASH: &str = "1f917da8cf1ec09a885b07b149427a9c9203717ea246a8b0a3ea58bfd884fc96";

/// The smallest GRAM top up the contract takes (error 113 below it), and what it keeps for
/// its own gas out of each one: `deposited` grows by the value minus this.
pub const MIN_TOP_UP: u64 = 10_000_000;
pub const TOP_UP_COST: u64 = 5_000_000;

/// The network in an `Activate` signature, so that one operator key is no key for both.
pub const GLOBAL_ID_MAINNET: i32 = -239;
pub const GLOBAL_ID_TESTNET: i32 = -3;

/// How long a wallet may take to send `Activate` (contracts-spec 12, F4).
pub const ACTIVATE_TTL: u64 = 10 * 60;
/// Forced close: the owner waits this long.
pub const CLOSE_TIMEOUT: u32 = 24 * 3600;
/// GRAM a channel keeps for storage; the owner gets it back.
pub const RESERVE: u64 = 50_000_000;
/// GRAM that goes with our messages; the unused part comes back.
pub const GAS: u64 = 50_000_000;
/// Closing a GRAM channel gives everything in it to the owner, also the unused part of this.
pub const GAS_CLOSE: u64 = 10_000_000;
pub const GAS_USDT_SETTLE: u64 = 170_000_000;
pub const GAS_USDT_CLOSE: u64 = 220_000_000;
/// `DestroyClosed` gives everything to the owner, so it carries little.
pub const GAS_DESTROY: u64 = 10_000_000;
pub const GAS_STRAY: u64 = 80_000_000;
/// The owner's USDT transfer, and the part that travels on to the channel.
pub const GAS_DEPOSIT: u64 = 200_000_000;
const DEPOSIT_FORWARD: u64 = 50_000_000;

pub struct Referrer {
    pub address: Address,
    /// Share of the cost, out of our fee. 200 is 2%.
    pub bps: u16,
    /// Text that comes with each payout.
    pub comment: String,
}

/// Fixed when the channel is made; the address depends on every field.
pub struct Params {
    pub owner: Address,
    /// None is a GRAM channel.
    pub jetton_master: Option<Address>,
    pub operator: Address,
    pub operator_key: [u8; 32],
    pub session_key: [u8; 32],
    pub fee_bps: u16,
    pub nonce: u64,
    pub max_deposit: u64,
    pub ops_wallet: Address,
    pub fee_wallet: Address,
    pub referrer: Option<Referrer>,
    pub close_timeout: u32,
}

fn code() -> Cell {
    Cell::from_boc(CODE.trim()).expect("the file holds a cell")
}

/// Code and first data, as a deploy message carries them.
pub fn state_init(code: Cell, data: Cell) -> Cell {
    Builder::new()
        .uint(0b00110, 5)
        .reference(code)
        .reference(data)
        .end()
}

/// A comment that wallets show.
pub fn text(comment: &str) -> Cell {
    let b = Builder::new().uint(0, 32).bytes(comment.as_bytes());
    b.end()
}

impl Params {
    fn cell(&self) -> Cell {
        let limits = Builder::new()
            .bytes(&self.operator_key)
            .bytes(&self.session_key)
            .coins(self.max_deposit)
            .coins(0) // the referrer is paid at every settlement
            .end();
        let payees = Builder::new()
            .address(&self.ops_wallet)
            .address(&self.fee_wallet)
            .maybe_address(self.referrer.as_ref().map(|r| &r.address))
            .maybe_reference(self.referrer.as_ref().map(|r| text(&r.comment)))
            .end();
        Builder::new()
            .address(&self.owner)
            .maybe_address(self.jetton_master.as_ref())
            .address(&self.operator)
            .uint(self.fee_bps as u128, 16)
            .uint(self.referrer.as_ref().map_or(0, |r| r.bps) as u128, 16)
            .uint(self.close_timeout as u128, 32)
            .uint(self.nonce as u128, 64)
            .reference(limits)
            .reference(payees)
            .end()
    }

    pub fn state_init(&self) -> Cell {
        let data = Builder::new()
            .reference(self.cell())
            .maybe_address(None)
            .coins(0)
            .coins(0)
            .coins(0)
            .coins(0)
            .uint(0, 32)
            .bit(false)
            .end();
        state_init(code(), data)
    }
}

/// The address of a new contract in the base workchain.
pub fn address_of(state_init: &Cell) -> Address {
    Address {
        workchain: 0,
        hash: state_init.hash(),
    }
}

/// What a channel's account holds now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// Hash of the fixed part, the same as in the first data.
    pub params: [u8; 32],
    pub deposited: u64,
    pub settled: u64,
    /// Payouts that came back and are owed again.
    pub owed: u64,
    pub close_requested_at: u32,
    pub active: bool,
}

impl State {
    pub fn parse(data: &Cell) -> Option<Self> {
        let mut s = data.read();
        let params = s.reference()?.hash();
        s.maybe_address()?;
        let (deposited, settled) = (s.coins()?, s.coins()?);
        let owed = s.coins()?.checked_add(s.coins()?)?;
        let (close_requested_at, active) = (s.uint(32)? as u32, s.bit()?);
        s.end()?;
        Some(Self {
            params,
            deposited,
            settled,
            owed,
            close_requested_at,
            active,
        })
    }

    /// The owner closes without us; the timer runs.
    pub fn closing(&self) -> bool {
        self.active && self.close_requested_at != 0
    }

    /// A USDT channel after its payouts.
    pub fn closed(&self) -> bool {
        !self.active && self.close_requested_at != 0
    }

    /// Closed, and some transfer came back.
    pub fn unpaid(&self) -> bool {
        self.owed > 0 || self.deposited != self.settled
    }
}

/// `params` hash inside a StateInit we made.
pub fn params_hash(state_init: &Cell) -> Option<[u8; 32]> {
    let mut s = state_init.read();
    s.reference()?;
    Some(s.reference()?.read().reference()?.hash())
}

// ---- messages

fn signed(op: u32, key: &SigningKey, payload: Cell) -> Cell {
    Builder::new()
        .uint(op as u128, 32)
        .bytes(&key.sign(&payload.hash()).to_bytes())
        .reference(payload)
        .end()
}

/// Our permission to open exactly this channel, until `valid_until`.
pub fn activate(
    operator: &SigningKey,
    channel: &Address,
    jetton_wallet: Option<&Address>,
    valid_until: u64,
    testnet: bool,
) -> Cell {
    let global_id = if testnet {
        GLOBAL_ID_TESTNET
    } else {
        GLOBAL_ID_MAINNET
    };
    let payload = Builder::new()
        .uint(0x4143_5456, 32)
        .address(channel)
        .maybe_address(jetton_wallet)
        .uint(valid_until as u128, 32)
        // int32, two's complement
        .uint(global_id as u32 as u128, 32)
        .end();
    signed(0x4b43_0001, operator, payload)
}

pub fn top_up() -> Cell {
    Builder::new().uint(0x4b43_0002, 32).end()
}

fn voucher(tag: u32, channel: &Address, total: u64) -> Cell {
    Builder::new()
        .uint(tag as u128, 32)
        .address(channel)
        .coins(total)
        .end()
}

/// Takes everything up to `total`, counted from the start of the channel.
pub fn settle(session: &SigningKey, channel: &Address, total: u64) -> Cell {
    signed(0x4b43_0003, session, voucher(0x5643_4852, channel, total))
}

/// The same, then the rest goes back to the owner.
pub fn close(session: &SigningKey, channel: &Address, total: u64) -> Cell {
    signed(0x4b43_0004, session, voucher(0x434c_4f53, channel, total))
}

/// After `RequestClose`. The contract lets the operator do it at any time.
pub fn finish_close() -> Cell {
    Builder::new().uint(0x4b43_0007, 32).end()
}

pub fn retry_payouts() -> Cell {
    Builder::new().uint(0x4b43_0008, 32).end()
}

pub fn destroy_closed() -> Cell {
    Builder::new().uint(0x4b43_0009, 32).end()
}

/// Jettons that the channel never counted, back to its owner (contracts-spec 8.2).
pub fn return_stray(jetton_wallet: &Address, amount: u64) -> Cell {
    Builder::new()
        .uint(0x4b43_000a, 32)
        .address(jetton_wallet)
        .coins(amount)
        .end()
}

// ---- USDT

/// USDT, or the test jetton that plays it on testnet.
#[derive(Clone)]
pub struct Jetton {
    pub master: Address,
    wallet_code: Cell,
    /// The test jetton keeps each wallet in its owner's shard and has no status field.
    test: bool,
}

const USDT_MASTER: &str = "0:b113a994b5024a16719f69139328eb759596c38a25f59028b146fecdc3621dfe";
/// The network's library holds the wallet code under this hash.
const USDT_WALLET_CODE: &str = "8f452d7a4dfd74066b682365177259ed05734435be76b5fd4bd5d8af2b7c3d68";

impl Jetton {
    pub fn usdt() -> Self {
        let mut hash = [0; 32];
        hex::decode_to_slice(USDT_WALLET_CODE, &mut hash).expect("64 hex characters");
        let master = Address::parse(USDT_MASTER).expect("an address");
        Self {
            master,
            wallet_code: Cell::library(&hash),
            test: false,
        }
    }

    pub fn test(master: Address, wallet_code: Cell) -> Self {
        Self {
            master,
            wallet_code,
            test: true,
        }
    }

    /// Computed here and never asked from the network: we sign it in `Activate`,
    /// and a wrong one would let a worthless jetton count as a deposit.
    pub fn wallet_of(&self, owner: &Address) -> Address {
        let data = Builder::new()
            .uint(0, if self.test { 0 } else { 4 })
            .coins(0)
            .address(owner)
            .address(&self.master)
            .end();
        if !self.test {
            return address_of(&state_init(self.wallet_code.clone(), data));
        }
        // Split depth 8: the first byte of the address is the owner's.
        let init = Builder::new().bit(true).uint(8, 5).uint(0b0110, 4);
        let mut a = address_of(
            &init
                .reference(self.wallet_code.clone())
                .reference(data)
                .end(),
        );
        a.hash[0] = owner.hash[0];
        a
    }

    /// The coins in a jetton wallet, from its data.
    pub fn held(&self, data: &Cell) -> Option<u64> {
        let mut data = data.read();
        if !self.test {
            data.uint(4); // status
        }
        data.coins()
    }

    /// The owner's message to their own jetton wallet: a deposit into `channel`. Wallets and
    /// explorers show `comment`; the contract does not read it.
    pub fn deposit(&self, owner: &Address, channel: &Address, amount: u64, comment: &str) -> Cell {
        Builder::new()
            .uint(0x0f8a_7ea5, 32)
            .uint(0, 64)
            .coins(amount)
            .address(channel)
            .address(owner) // unused GRAM goes back
            .bit(false)
            .coins(DEPOSIT_FORWARD)
            .maybe_reference(Some(text(comment)))
            .end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_is_the_one_we_think() {
        assert_eq!(hex::encode(code().hash()), CODE_HASH);
        // After `acton build` on a developer's machine: the same contract.
        let built = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../contracts/build/PaymentChannel.json"
        );
        if let Ok(text) = std::fs::read_to_string(built) {
            assert!(
                text.to_lowercase().contains(CODE_HASH),
                "the contract changed: update channel-code.txt"
            );
        }
    }

    #[test]
    fn usdt_wallet_address_is_the_one_the_master_gives() {
        // Answer of get_wallet_address on mainnet for the made-up owner 0:1111..., 2026-12-19.
        let answer =
            Cell::from_boc("te6cckEBAQEAJAAAQ4AK87jDi6QuUTF9qXcNAn84oEPxZIgNcphtD4mOceGx8NBnpxpx")
                .unwrap();
        let owner = Address {
            workchain: 0,
            hash: [0x11; 32],
        };
        assert_eq!(
            Some(Jetton::usdt().wallet_of(&owner)),
            answer.read().address()
        );
    }

    #[test]
    fn the_coins_of_a_wallet_are_read_with_and_without_a_status() {
        let a = Address {
            workchain: 0,
            hash: [1; 32],
        };
        let test = Builder::new()
            .coins(100_000_000)
            .address(&a)
            .address(&a)
            .end();
        assert_eq!(Jetton::test(a, code()).held(&test), Some(100_000_000));
        let usdt = Builder::new()
            .uint(0, 4)
            .coins(5_000_000)
            .address(&a)
            .address(&a)
            .end();
        assert_eq!(Jetton::usdt().held(&usdt), Some(5_000_000));
    }

    #[test]
    fn a_new_channel_is_empty() {
        let a = |n| Address {
            workchain: 0,
            hash: [n; 32],
        };
        let p = Params {
            owner: a(1),
            jetton_master: None,
            operator: a(2),
            operator_key: [3; 32],
            session_key: [4; 32],
            fee_bps: 1200,
            nonce: 5,
            max_deposit: 6,
            ops_wallet: a(7),
            fee_wallet: a(8),
            referrer: None,
            close_timeout: CLOSE_TIMEOUT,
        };
        let init = p.state_init();
        let mut s = init.read();
        s.reference();
        let state = State::parse(s.reference().unwrap()).unwrap();
        assert_eq!(Some(state.params), params_hash(&init));
        assert!(!state.active && !state.closing() && !state.closed() && state.deposited == 0);
    }
}
