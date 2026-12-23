// Gas and storage report. Prints what each operation costs; asserts loose upper bounds.
// Run: acton test tests/gas.test.tolk

import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/big_array"
import "@acton/types/transaction"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "@wrappers/testjetton/JettonMinter.gen"
import "@wrappers/testjetton/JettonWallet.gen"
import "@wrappers/testjetton/utils"
import "jetton-utils"
import "utils"

/// Sum of fees of every transaction in the trace: what the operation costs the network in total.
fun traceFees(res: SendResultList): coins {
    var total = 0;
    var i = 0;
    while (i < res.size()) {
        total += res.at(i).tx.load().totalFees.grams;
        i += 1;
    }
    return total;
}

fun report(name: string, res: SendResultList, gas: int): coins {
    val fees = traceFees(res);
    println("GAS {}: {} gas units in the channel; all fees of the trace {:grams}", name, gas, fees);
    return fees;
}

get fun `test gas: GRAM channel lifecycle`() {
    val a = setupActors();
    val ch = channelFor(a);

    val dep = deployAndActivate(
        ch,
        a.owner.address,
        grams("10") + RESERVE,
        goodPayload(ch),
        a.operatorKey.privateKey,
    );
    val deployFees = report(
        "deploy+activate (GRAM)",
        dep,
        dep.getUsedGas<Activate>({ to: ch.address }),
    );
    expect(deployFees < grams("0.02")).toBeTrue();

    val s = settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    val settleFees = report(
        "settle (GRAM, 3 payouts)",
        s,
        s.getUsedGas<Settle>({ to: ch.address }),
    );
    expect(settleFees < grams("0.02")).toBeTrue();

    val storageYear = testing.getAccountStorageFee(ch.address, 365 * 24 * 3600)!;
    println("GAS storage rent for 1 year: {:grams} (reserve kept: {:grams})", storageYear, RESERVE);
    expect(storageYear < RESERVE).toBeTrue();

    val c = coopClose(ch, a, grams("2.24"), a.sessionKey.privateKey);
    val closeFees = report(
        "cooperative close (GRAM)",
        c,
        c.getUsedGas<CooperativeClose>({ to: ch.address }),
    );
    expect(closeFees < grams("0.02")).toBeTrue();
}

get fun `test gas: jetton channel`() {
    val a = setupActors();
    val minter = setupJetton(a);
    var o = jettonParams(minter);
    o.minReferrerPayout = 0; // force all three jetton payouts
    val ch = channelFor(a, o);
    val jw = minter.getWalletAddress(ch.address);
    val dep = deployAndActivate(
        ch,
        a.owner.address,
        grams("0.1"),
        goodPayload(ch, jw),
        a.operatorKey.privateKey,
    );
    report("deploy+activate (jetton)", dep, dep.getUsedGas<Activate>({ to: ch.address }));

    val d = depositJettons(minter, a.owner.address, ch, grams("10"));
    val depositFees = report(
        "jetton deposit (transfer + notify)",
        d,
        d.getUsedGas<JettonNotify>({ to: ch.address }),
    );
    expect(depositFees < grams("0.1")).toBeTrue();

    val s = settle(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    val settleFees = report(
        "settle (jetton, 3 transfers)",
        s,
        s.getUsedGas<Settle>({ to: ch.address }),
    );
    expect(settleFees < grams("0.15")).toBeTrue();

    val c = coopClose(ch, a, grams("2.24"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    val closeFees = report(
        "cooperative close (jetton, 4 transfers)",
        c,
        c.getUsedGas<CooperativeClose>({ to: ch.address }),
    );
    expect(closeFees < grams("0.2")).toBeTrue();

    val d2 = ch.sendDestroyClosed(a.op.address, { value: grams("0.05") });
    val destroyFees = report(
        "destroy closed (jetton)",
        d2,
        d2.getUsedGas<DestroyClosed>({ to: ch.address }),
    );
    expect(destroyFees < grams("0.01")).toBeTrue();
    expect(testing.isDeployed(ch.address)).toBeFalse();
}

get fun `test gas: referrer payouts with a comment`() {
    val a = setupActors();
    val comment = beginCell()
        .storeUint(0, 32)
        .storeString("Реферальный доход сервиса krimonai.ton")
        .endCell();
    var g: ParamOptions = { referrerComment: comment, minReferrerPayout: 0 };
    val ch = openGramChannel(a, grams("10"), g);
    val s = settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    report("settle (GRAM, referrer comment)", s, s.getUsedGas<Settle>({ to: ch.address }));

    val minter = setupJetton(a);
    var o = jettonParams(minter);
    o.minReferrerPayout = 0;
    o.referrerComment = comment;
    o.nonce = 1;
    val jch = openJettonChannel(a, minter, o);
    depositJettons(minter, a.owner.address, jch, grams("10"));
    val js = settle(jch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    val fees = report(
        "settle (jetton, referrer comment)",
        js,
        js.getUsedGas<Settle>({ to: jch.address }),
    );
    expect(fees < grams("0.15")).toBeTrue();
}

get fun `test gas: return by words, stray jettons`() {
    val a = setupActors();
    val words = beginCell().storeUint(0, 32).storeSlice("Return krimonai.ton".beginParse()).endCell();
    val minter = setupJetton(a);
    val gram = openGramChannel(a, grams("10"));
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    depositJettons(minter, a.outsider.address, gram, grams("1"));

    val s = gram.sendReturnStray(
        a.owner.address,
        minter.getWalletAddress(gram.address),
        grams("1"),
        { value: grams("0.1") },
    );
    report("return stray jettons", s, s.getUsedGas<ReturnStray>({ to: gram.address }));
    val r1 = gram.sendAny(a.owner.address, words, { value: grams("0.02") });
    report("words: request (GRAM)", r1, r1.getUsedGas({ to: gram.address }));
    ch.sendAny(a.owner.address, words, { value: grams("0.02") });
    testing.setNow(NOW + 86400);
    val f1 = gram.sendAny(a.owner.address, words, { value: grams("0.02") });
    report("words: finish (GRAM)", f1, f1.getUsedGas({ to: gram.address }));
    val f2 = ch.sendAny(a.owner.address, words, { value: grams("0.2") });
    report("words: finish (jetton)", f2, f2.getUsedGas({ to: ch.address }));
    expect(ch.getChannel().closed).toBeTrue();
}
