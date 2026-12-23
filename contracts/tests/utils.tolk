// Shared helpers for PaymentChannel tests.

import "@acton/crypto"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"

const NOW = 1800000000
const TEST_GLOBAL_ID = -239 // what the local emulator reports
const RESERVE = 50000000 // must match STORAGE_RESERVE in the contract
const OPERATOR_SEED = 0x0bad5eed0001
const SESSION_SEED = 0x5e5510000001
const SESSION_SEED_2 = 0x5e5510000002

struct Actors {
    owner: Treasury
    op: Treasury
    outsider: Treasury
    opsWallet: address
    feeWallet: address
    referrer: address
    operatorKey: KeyPair
    sessionKey: KeyPair
}

fun setupActors(): Actors {
    testing.setNow(NOW);
    return {
        owner: testing.treasury("owner"),
        op: testing.treasury("operator"),
        outsider: testing.treasury("outsider"),
        opsWallet: randomAddress("ops-wallet"),
        feeWallet: randomAddress("fee-wallet"),
        referrer: randomAddress("referrer"),
        operatorKey: crypto.seedToKeyPair(OPERATOR_SEED),
        sessionKey: crypto.seedToKeyPair(SESSION_SEED),
    };
}

struct ParamOptions {
    jettonMaster: address? = null
    withReferrer: bool = true
    feeBps: int = 1200
    referrerBps: int = 200
    referrerComment: cell? = null
    maxDeposit: coins = 100000000000    // 100 GRAM
    minReferrerPayout: coins = 20000000 // 0.02 GRAM
    closeTimeout: int = 86400
    nonce: int = 0
}

fun makeParams(a: Actors, o: ParamOptions = {}): ChannelParams {
    return {
        owner: a.owner.address,
        jettonMaster: o.jettonMaster,
        operatorAddress: a.op.address,
        feeBps: o.feeBps,
        referrerBps: o.referrerBps,
        closeTimeout: o.closeTimeout,
        nonce: o.nonce,
        limits: ChannelLimits {
            operatorKey: a.operatorKey.publicKey,
            sessionKey: a.sessionKey.publicKey,
            maxDeposit: o.maxDeposit,
            minReferrerPayout: o.minReferrerPayout,
        }.toCell(),
        payees: Payees {
            opsWallet: a.opsWallet,
            feeWallet: a.feeWallet,
            referrer: o.withReferrer ? a.referrer : null,
            referrerComment: o.referrerComment,
        }.toCell(),
    };
}

fun channelFor(a: Actors, o: ParamOptions = {}): PaymentChannel {
    return PaymentChannel.fromStorage(Storage.initial(makeParams(a, o)));
}

fun signCell(privateKey: int, c: cell): bits512 {
    return crypto.sign(privateKey, c) as bits512;
}

/// Deploy + Activate in one message, as the site does it.
fun deployAndActivate(
    ch: PaymentChannel,
    from: address,
    value: coins,
    payload: ActivatePayload,
    signerKey: int,
): SendResultList {
    val payloadCell = payload.toCell();
    val m = createMessage({
        bounce: false,
        value,
        dest: { workchain: BASECHAIN, stateInit: ch.stateInit! },
        body: Activate {
            opSig: signCell(signerKey, payloadCell),
            payload: payloadCell,
        },
    });
    return net.send(from, m);
}

fun goodPayload(ch: PaymentChannel, jettonWallet: address? = null): ActivatePayload {
    return {
        channel: ch.address,
        jettonWallet,
        validUntil: NOW + 600,
        globalId: TEST_GLOBAL_ID,
    };
}

/// Open a native GRAM channel with `deposit` GRAM (plus the storage reserve).
fun openGramChannel(a: Actors, deposit: coins, o: ParamOptions = {}): PaymentChannel {
    val ch = channelFor(a, o);
    val res = deployAndActivate(
        ch,
        a.owner.address,
        deposit + RESERVE,
        goodPayload(ch),
        a.operatorKey.privateKey,
    );
    expect(res).toHaveSuccessfulDeploy({ to: ch.address });
    return ch;
}

fun settle(
    ch: PaymentChannel,
    a: Actors,
    cumulative: coins,
    sessionPriv: int,
    value: coins = 50000000,
): SendResultList {
    val v: Voucher = { channel: ch.address, cumulative };
    return ch.sendSettle(a.op.address, signCell(sessionPriv, v.toCell()), v, { value });
}

fun coopClose(
    ch: PaymentChannel,
    a: Actors,
    cumulative: coins,
    sessionPriv: int,
    value: coins = 50000000,
): SendResultList {
    val v: FinalVoucher = { channel: ch.address, cumulative };
    return ch.sendCooperativeClose(a.op.address, signCell(sessionPriv, v.toCell()), v, { value });
}
