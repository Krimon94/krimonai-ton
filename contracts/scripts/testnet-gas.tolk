// Testnet gas run: one GRAM channel and one jetton (test USDT) channel, full lifecycle.
// Prints the fees of every trace, like tests/gas.test.tolk, but on a real network.
// Referrer payouts carry a text comment and are paid at every settlement (threshold 0).
//
// Wallets (acton wallet new, mnemonics in the macOS Keychain): "kai-owner", "kai-operator".
// Dry run, local, no money:   acton script --fork-net testnet scripts/testnet-gas.tolk <validUntil> <nonce>
// Real testnet run:           acton script --net testnet scripts/testnet-gas.tolk <validUntil> <nonce>
// validUntil: unix time, e.g. now + 3600. nonce: any new number per run (gives fresh channel addresses).
//
// Testnet only. Operator and session keys come from fixed test seeds below, never use them on mainnet.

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
import "testnet-utils"

fun gramChannel(a: Actors, validUntil: int, nonce: int) {
    var o: ParamOptions = { nonce, minReferrerPayout: 0, referrerComment: referrerComment() };
    val ch = channelFor(a, o);
    println("GRAM channel: {}", ch.address);

    val dep = settled("deploy+activate (GRAM)", deployAndActivate(
        ch, a.owner.address, grams("0.3") + RESERVE, payloadFor(ch, validUntil), a.operatorKey.privateKey,
    ));
    report("deploy+activate (GRAM)", dep, channelGas(dep, ch.address));

    val s = settled("settle (GRAM)", settle(ch, a, grams("0.112"), a.sessionKey.privateKey));
    report("settle (GRAM, 3 payouts)", s, channelGas(s, ch.address));

    val storageYear = scripts.fetchAccountStorageFee(ch.address, 365 * 24 * 3600);
    if (storageYear != null) {
        println("GAS storage rent for 1 year (GRAM channel): {:grams}", storageYear!);
    }

    val c = settled("cooperative close (GRAM)", coopClose(ch, a, grams("0.224"), a.sessionKey.privateKey));
    report("cooperative close (GRAM)", c, channelGas(c, ch.address));
}

fun jettonChannel(a: Actors, validUntil: int, nonce: int) {
    val minter = JettonMinter.fromStorage({
        totalSupply: 0,
        adminAddress: a.op.address,
        metadata: beginCell().storeUint(nonce, 32).endCell(), // fresh minter address per run
        nextAdminAddress: null,
    });
    println("Test jetton minter: {}", minter.address);
    settled("minter deploy", minter.sendDeploy(a.op.address, { value: grams("0.1") }));
    settled("mint", minter.sendMint(a.op.address, a.owner.address, grams("100"), grams("0.05"), grams("0.15")));

    var o = jettonParams(minter);
    o.nonce = nonce;
    o.minReferrerPayout = 0; // threshold 0: referrer paid at every settlement (decided 2026-12-18)
    o.referrerComment = referrerComment();
    val ch = channelFor(a, o);
    val jw = minter.getWalletAddress(ch.address);
    println("Jetton channel: {} (its jetton wallet {})", ch.address, jw);

    val dep = settled("deploy+activate (jetton)", deployAndActivate(
        ch, a.owner.address, grams("0.1"), payloadFor(ch, validUntil, jw), a.operatorKey.privateKey,
    ));
    report("deploy+activate (jetton)", dep, channelGas(dep, ch.address));

    val d = settled("jetton deposit", depositJettons(minter, a.owner.address, ch, grams("10")));
    report("jetton deposit (transfer + notify)", d, channelGas(d, ch.address));

    val s = settled("settle (jetton)", settle(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS));
    reportJetton("settle (jetton, 3 transfers)", s, channelGas(s, ch.address), a.referrer);

    val c = settled("cooperative close (jetton)", coopClose(ch, a, grams("2.24"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS));
    reportJetton("cooperative close (jetton, to CLOSED)", c, channelGas(c, ch.address), a.referrer);

    val x = settled("destroy closed", ch.sendDestroyClosed(a.op.address, { value: grams("0.05") }));
    report("destroy closed (jetton)", x, channelGas(x, ch.address));
}

fun main(validUntil: int, nonce: int) {
    val owner = scripts.wallet("kai-owner");
    val opw = scripts.wallet("kai-operator");
    println("owner {} balance {:grams}", owner.address, scripts.fetchAccountBalance(owner.address));
    println("operator {} balance {:grams}", opw.address, scripts.fetchAccountBalance(opw.address));

    val a = actorsFor(owner, opw);
    gramChannel(a, validUntil, nonce);
    jettonChannel(a, validUntil, nonce);
    println("DONE");
}
