// Testnet run of "withdraw without the service": the owner closes a channel without our gateway.
// One GRAM and one jetton channel with a 60 s close timer (production: 24 h).
//
// Args: <phase> <validUntil> <nonce>. Use the same validUntil and nonce for every phase.
//   phase 1: open, deposit, the owner requests the close, the operator settles its last voucher
//   phase 2: (60 s later) the owner finishes both closes
//   phase 3: (60 s later) the owner destroys the jetton channel and gets its GRAM reserve back
//   phase 0: all phases in one go with a simulated clock, dry run only (--fork-net testnet)
// Real run: acton script --net testnet scripts/testnet-forced.tolk 1 <validUntil> <nonce>
// Testnet only: fixed test seeds.

import "@acton/crypto"
import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/scripts"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "@wrappers/testjetton/JettonMinter.gen"
import "@wrappers/testjetton/JettonWallet.gen"
import "@wrappers/testjetton/utils"
import "@tests/utils"
import "@tests/jetton-utils"
import "testnet-utils"

const SHORT_TIMEOUT = 60

fun minterFor(a: Actors, nonce: int): JettonMinter {
    return JettonMinter.fromStorage({
        totalSupply: 0,
        adminAddress: a.op.address,
        metadata: beginCell().storeUint(nonce, 32).endCell(),
        nextAdminAddress: null,
    });
}

fun gramOptions(nonce: int): ParamOptions {
    return {
        nonce,
        minReferrerPayout: 0,
        referrerComment: referrerComment(),
        closeTimeout: SHORT_TIMEOUT,
    };
}

fun jettonOptions(minter: JettonMinter, nonce: int): ParamOptions {
    var o = gramOptions(nonce);
    o.jettonMaster = minter.address;
    return o;
}

fun phaseOpen(a: Actors, gram: PaymentChannel, minter: JettonMinter, jet: PaymentChannel, validUntil: int) {
    val dep = settled("deploy+activate (GRAM)", deployAndActivate(
        gram, a.owner.address, grams("0.3") + RESERVE, payloadFor(gram, validUntil), a.operatorKey.privateKey,
    ));
    report("deploy+activate (GRAM)", dep, channelGas(dep, gram.address));

    settled("minter deploy", minter.sendDeploy(a.op.address, { value: grams("0.1") }));
    settled("mint", minter.sendMint(a.op.address, a.owner.address, grams("100"), grams("0.05"), grams("0.15")));
    val jw = minter.getWalletAddress(jet.address);
    val jdep = settled("deploy+activate (jetton)", deployAndActivate(
        jet, a.owner.address, RESERVE, payloadFor(jet, validUntil, jw), a.operatorKey.privateKey,
    ));
    report("deploy+activate (jetton)", jdep, channelGas(jdep, jet.address));
    val d = settled("jetton deposit", depositJettons(minter, a.owner.address, jet, grams("10")));
    report("jetton deposit", d, channelGas(d, jet.address));

    val r1 = settled("request close (GRAM)", gram.sendRequestClose(a.owner.address, { value: grams("0.02") }));
    report("request close (GRAM)", r1, channelGas(r1, gram.address));
    val r2 = settled("request close (jetton)", jet.sendRequestClose(a.owner.address, { value: grams("0.02") }));
    report("request close (jetton)", r2, channelGas(r2, jet.address));

    // the gateway saw the request: it only collects its last voucher
    val s1 = settled("settle while closing (GRAM)", settle(gram, a, grams("0.112"), a.sessionKey.privateKey));
    report("settle while closing (GRAM)", s1, channelGas(s1, gram.address));
    val s2 = settled("settle while closing (jetton)", settle(jet, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS));
    reportJetton("settle while closing (jetton)", s2, channelGas(s2, jet.address), a.referrer);
}

fun phaseFinish(a: Actors, gram: PaymentChannel, minter: JettonMinter, jet: PaymentChannel) {
    val f1 = settled("finish close (GRAM)", gram.sendFinishClose(a.owner.address, { value: grams("0.02") }));
    report("finish close (GRAM)", f1, channelGas(f1, gram.address));
    println("GRAM channel deployed now: {}", scripts.isContractDeployed(gram.address));

    val opBefore = scripts.fetchAccountBalance(a.op.address);
    val ownerBefore = scripts.fetchAccountBalance(a.owner.address);
    val f2 = settled("finish close (jetton)", jet.sendFinishClose(a.owner.address, { value: grams("0.2") }));
    report("finish close (jetton)", f2, channelGas(f2, jet.address));
    println(
        "FORCED jetton finish: owner GRAM {:grams} -> {:grams}; operator GRAM {:grams} -> {:grams} (must not grow)",
        ownerBefore,
        scripts.fetchAccountBalance(a.owner.address),
        opBefore,
        scripts.fetchAccountBalance(a.op.address),
    );
    println("owner test jettons after: {:grams} (expected 98.88)", walletOf(minter, a.owner.address).getJettonBalance());
}

fun phaseDestroy(a: Actors, jet: PaymentChannel) {
    val before = scripts.fetchAccountBalance(a.owner.address);
    val x = settled("destroy closed by owner", jet.sendDestroyClosed(a.owner.address, { value: grams("0.02") }));
    report("destroy closed by owner (jetton)", x, channelGas(x, jet.address));
    println("owner GRAM {:grams} -> {:grams}", before, scripts.fetchAccountBalance(a.owner.address));
    println("jetton channel deployed now: {}", scripts.isContractDeployed(jet.address));
}

fun main(phase: int, validUntil: int, nonce: int) {
    val owner = scripts.wallet("kai-owner");
    val opw = scripts.wallet("kai-operator");
    val a = actorsFor(owner, opw);
    val minter = minterFor(a, nonce);
    val gram = channelFor(a, gramOptions(nonce));
    val jet = channelFor(a, jettonOptions(minter, nonce));
    println("phase {}: GRAM channel {}, jetton channel {}", phase, gram.address, jet.address);

    if (phase == 0 || phase == 1) {
        phaseOpen(a, gram, minter, jet, validUntil);
    }
    if (phase == 0) {
        testing.setNow(validUntil + SHORT_TIMEOUT);
    }
    if (phase == 0 || phase == 2) {
        phaseFinish(a, gram, minter, jet);
    }
    if (phase == 0) {
        testing.setNow(validUntil + 2 * SHORT_TIMEOUT + 60);
    }
    if (phase == 0 || phase == 3) {
        phaseDestroy(a, jet);
    }
    println("DONE phase {}", phase);
}
