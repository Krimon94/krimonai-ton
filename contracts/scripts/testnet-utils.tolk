// Helpers shared by the testnet scripts: waiting for traces, fee reports, test actors.

import "@acton/crypto"
import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/scripts"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@acton/types/transaction"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "@wrappers/testjetton/JettonMinter.gen"
import "@wrappers/testjetton/JettonWallet.gen"
import "@wrappers/testjetton/utils"
import "@tests/utils"
import "@tests/jetton-utils"

fun traceFees(res: SendResultList): coins {
    var total = 0;
    var i = 0;
    while (i < res.size()) {
        total += res.at(i).tx.load().totalFees.grams;
        i += 1;
    }
    return total;
}

/// Wait until the whole trace is on-chain (no-op in emulation) and return it.
fun settled(name: string, res: SendResultList): SendResultList {
    val trace = res.waitForTrace(false, 60, 2000);
    if (trace == null) {
        println("STEP {}: trace not found in time", name);
        throw 101;
    }
    return trace!;
}

/// Gas of the first transaction on `addr` in the trace (getUsedGas<Msg> does not match
/// transactions rebuilt from the network, so we match by account address).
fun channelGas(trace: SendResultList, addr: address): int {
    var i = 0;
    while (i < trace.size()) {
        val tx = trace.at(i).tx.load();
        if (tx.getAccountAddress() == addr) {
            return tx.getUsedGas();
        }
        i += 1;
    }
    return -1;
}

fun report(name: string, trace: SendResultList, gas: int) {
    expect(trace).toHaveAllSuccessfulTxs();
    println(
        "GAS {}: {} gas units in the channel; all fees of the trace {:grams} ({} txs)",
        name,
        gas,
        traceFees(trace),
        trace.size(),
    );
}

/// On a real network the referrer is a plain wallet. A jetton payout with a comment sends it a
/// transfer notification carrying 1 nanoGRAM: the wallet gets no gas, its compute phase is
/// skipped (NoGas) and that transaction is "aborted". The jettons still arrive; wallets read the
/// comment from the notification. This is the only failure we accept.
fun isReferrerNotifyNoGas(tx: TlbTransaction, referrer: address): bool {
    if (tx.getAccountAddress() != referrer) {
        return false;
    }
    val d = tx.description.load();
    if (d is TlbTransOrd) {
        if (d.computePh is TlbTrComputeSkipped) {
            return d.computePh.reason is TlbCSkipNoGas;
        }
    }
    return false;
}

fun reportJetton(name: string, trace: SendResultList, gas: int, referrer: address) {
    var skipped = 0;
    var i = 0;
    while (i < trace.size()) {
        val tx = trace.at(i).tx.load();
        val d = tx.description.load();
        var ok = true;
        if (d is TlbTransOrd) {
            ok = !d.aborted;
        }
        if (!ok) {
            if (isReferrerNotifyNoGas(tx, referrer)) {
                skipped += 1;
            } else {
                println("STEP {}: transaction {} failed", name, i);
                throw 102;
            }
        }
        i += 1;
    }
    println(
        "GAS {}: {} gas units in the channel; all fees of the trace {:grams} ({} txs, {} referrer notify without gas)",
        name,
        gas,
        traceFees(trace),
        trace.size(),
        skipped,
    );
}

fun actorsFor(owner: ActonWallet, opw: ActonWallet): Actors {
    return {
        owner: Treasury { address: owner.address },
        op: Treasury { address: opw.address },
        outsider: Treasury { address: owner.address },
        opsWallet: opw.address,
        feeWallet: opw.address,
        referrer: opw.address, // must differ from owner
        operatorKey: crypto.seedToKeyPair(OPERATOR_SEED),
        sessionKey: crypto.seedToKeyPair(SESSION_SEED),
    };
}

/// Referrer payout comment, the same text as in the gas test (no user code, decided 2026-12-18).
fun referrerComment(): cell {
    return beginCell().storeUint(0, 32).storeString("Реферальный доход сервиса krimonai.ton").endCell();
}

fun payloadFor(ch: PaymentChannel, validUntil: int, jettonWallet: address? = null): ActivatePayload {
    return { channel: ch.address, jettonWallet, validUntil, globalId: -3 };
}
