// Close a GRAM test channel left open by scripts/testnet-gas.tolk (cooperative close by the operator).
// Run: acton script --net testnet scripts/testnet-close.tolk <nonce> <cumulative nanoGRAM> <expected channel address>
// cumulative 0 refunds the whole deposit to the owner. Testnet only (fixed test seeds).

import "@acton/crypto"
import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/scripts"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "@tests/utils"

fun main(nonce: int, cumulative: int, expected: address) {
    val owner = scripts.wallet("kai-owner");
    val opw = scripts.wallet("kai-operator");
    val a: Actors = {
        owner: Treasury { address: owner.address },
        op: Treasury { address: opw.address },
        outsider: Treasury { address: owner.address },
        opsWallet: opw.address,
        feeWallet: opw.address,
        referrer: opw.address,
        operatorKey: crypto.seedToKeyPair(OPERATOR_SEED),
        sessionKey: crypto.seedToKeyPair(SESSION_SEED),
    };
    val ch = channelFor(a, { nonce });
    println("channel {} balance {:grams}", ch.address, scripts.fetchAccountBalance(ch.address));
    if (ch.address != expected) {
        println("STOP: computed address differs from expected {}", expected);
        throw 102;
    }
    println("owner balance before {:grams}", scripts.fetchAccountBalance(owner.address));

    val trace = coopClose(ch, a, cumulative, a.sessionKey.privateKey).waitForTrace(false, 60, 2000);
    if (trace == null) {
        println("STOP: trace not found in time");
        throw 101;
    }
    expect(trace!).toHaveAllSuccessfulTxs();
    println("closed; deployed now: {}", scripts.isContractDeployed(ch.address));
    println("owner balance after {:grams}", scripts.fetchAccountBalance(owner.address));
}
