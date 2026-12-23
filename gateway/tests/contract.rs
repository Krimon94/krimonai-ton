//! Messages made here, for the real contract. `contracts/tests/gateway.test.tolk`
//! runs the same files in the emulator: open, pay, settle, close, in GRAM and USDT.
//!
//! After a wanted change: `UPDATE_FILES=1 cargo test --test contract`, then `acton test`.

use base64::{Engine, prelude::BASE64_STANDARD};
use ed25519_dalek::SigningKey;
use kai_gateway::{
    cell::Cell,
    channel::{self, Jetton, Params, Referrer},
    ton::Address,
    wallet::{Message, Wallet, key_from_words},
};

const NOW: u64 = 1_800_000_000; // of the emulator
const GRAM: u64 = 1_000_000_000;

/// Made by Acton for this test, with the public key below. Never holds money.
const WORDS: &str = "sad more motion talent sight crack iron share entire enroll salmon improve \
                     advice book sport own novel common cannon away foam hungry hen limb";

/// Addresses that the emulator gives to the names in `contracts/tests/utils.tolk`.
const OWNER: &str = "0:dc6a3176dadb2e1265af25fe311b5a1a3e290aa623e3ecc86ca80e755e2984b9";
const MINTER: &str = "0:fe6a79923d60f9ebfa0baf48e20bfce9659feeb1c9bc9a01053d4e08d6cc2e87";
const OPS: &str = "0:c4bf80f6723b9f86451613da92fa6dda284bd6d851697d8dc1d7390e8727fad0";
const FEE: &str = "0:6bb705dabbb0712d2c15e93004cc26c9e2f2858892b33d5af8dfd3d7464186d8";
const REFERRER: &str = "0:012718feb8ed4bce47b82650d9904823b6a6f8068a4c5d482c77ac0cede66e64";

fn address(raw: &str) -> Address {
    Address::parse(raw).unwrap()
}

#[test]
fn the_words_give_the_key_that_acton_gives() {
    let key = key_from_words(WORDS).unwrap();
    let public = "7211cff28ac41be3307e08d6c403e06c2599dabcd794df83c94dec11f66989a0";
    assert_eq!(hex::encode(key.verifying_key().to_bytes()), public);
    assert!(
        key_from_words(&WORDS.replace("limb", "lamb")).is_err(),
        "a typing error"
    );
}

#[test]
fn files_for_the_emulator_are_up_to_date() {
    let wallet = Wallet::new(key_from_words(WORDS).unwrap(), false);
    let session = SigningKey::from_bytes(&[9; 32]);
    let code = include_str!("../../contracts/gen/JettonWallet.code.tolk");
    let code = code
        .split("\"te6")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let jetton = Jetton::test(
        address(MINTER),
        Cell::from_boc(&format!("te6{code}")).unwrap(),
    );

    let params = |usdt: bool, nonce| Params {
        owner: address(OWNER),
        jetton_master: usdt.then_some(jetton.master),
        operator: wallet.address,
        operator_key: wallet.key().verifying_key().to_bytes(),
        session_key: session.verifying_key().to_bytes(),
        fee_bps: 1200,
        nonce,
        max_deposit: 100 * GRAM,
        ops_wallet: address(OPS),
        fee_wallet: address(FEE),
        referrer: Some(Referrer {
            address: address(REFERRER),
            bps: 200,
            comment: "Referral income".into(),
        }),
        close_timeout: channel::CLOSE_TIMEOUT,
    };
    let (gram_init, usdt_init) = (params(false, 1).state_init(), params(true, 2).state_init());
    let (gram, usdt) = (
        channel::address_of(&gram_init),
        channel::address_of(&usdt_init),
    );
    let activate = |to: &Address, jetton: Option<&Address>| {
        channel::activate(wallet.key(), to, jetton, NOW + 600, false)
    };
    let send = |seqno, messages: [(Address, u64, Cell); 2]| {
        wallet.send(
            &messages.map(|(to, value, body)| Message {
                to,
                value,
                body,
                bounce: true,
            }),
            seqno,
            NOW + 300,
        )
    };

    let files = [
        ("gram-init", gram_init),
        ("gram-activate", activate(&gram, None)),
        ("gram-top-up", channel::top_up()),
        ("usdt-init", usdt_init),
        (
            "usdt-activate",
            activate(&usdt, Some(&jetton.wallet_of(&usdt))),
        ),
        (
            "usdt-deposit",
            jetton.deposit(
                &address(OWNER),
                &usdt,
                5 * GRAM,
                "Balance top-up krimonai.ton",
            ),
        ),
        (
            "operator-1-settle",
            send(
                0,
                [
                    (
                        gram,
                        channel::GAS,
                        channel::settle(&session, &gram, 1_120_000_000),
                    ),
                    (
                        usdt,
                        channel::GAS_USDT_SETTLE,
                        channel::settle(&session, &usdt, 1_120_000_000),
                    ),
                ],
            ),
        ),
        (
            "operator-2-close",
            send(
                1,
                [
                    (
                        gram,
                        channel::GAS_CLOSE,
                        channel::close(&session, &gram, 2_240_000_000),
                    ),
                    (
                        usdt,
                        channel::GAS_USDT_CLOSE,
                        channel::close(&session, &usdt, 2_240_000_000),
                    ),
                ],
            ),
        ),
        (
            "operator-3-destroy",
            send(
                2,
                [
                    (usdt, channel::GAS_DESTROY, channel::destroy_closed()),
                    // Nothing is owed: the contract refuses, and the GRAM comes back.
                    (usdt, channel::GAS_USDT_SETTLE, channel::retry_payouts()),
                ],
            ),
        ),
    ];
    for (name, cell) in files {
        let path = format!(
            "{}/../contracts/tests/gateway/{name}.boc",
            env!("CARGO_MANIFEST_DIR")
        );
        let bytes = BASE64_STANDARD.decode(cell.to_boc()).unwrap();
        if std::env::var_os("UPDATE_FILES").is_some() {
            std::fs::write(&path, &bytes).unwrap();
        }
        assert!(
            std::fs::read(&path).is_ok_and(|old| old == bytes),
            "{name}.boc is not what the gateway makes now"
        );
    }
}
