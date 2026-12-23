// Attacks on the channel: what each party can do with the keys it has, or with a stolen one.
// Findings are numbered as in contracts-spec 12.

import "@acton/crypto"
import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "@wrappers/testjetton/JettonMinter.gen"
import "@wrappers/testjetton/JettonWallet.gen"
import "@wrappers/testjetton/utils"
import "jetton-utils"
import "utils"

// ---------- Stolen session key ----------

get fun `test attack: thief with the session key cannot settle or close`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val v: Voucher = { channel: ch.address, cumulative: grams("10") };
    val r1 = ch.sendSettle(
        a.outsider.address,
        signCell(a.sessionKey.privateKey, v.toCell()),
        v,
        { value: grams("0.05") },
    );
    expect(r1).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.WrongSender });

    val fv: FinalVoucher = { channel: ch.address, cumulative: 0 };
    val r2 = ch.sendCooperativeClose(
        a.outsider.address,
        signCell(a.sessionKey.privateKey, fv.toCell()),
        fv,
        { value: grams("0.05") },
    );
    expect(r2).toHaveFailedTx<CooperativeClose>({ to: ch.address, exitCode: Errors.WrongSender });
    expect(ch.getChannel().settled).toEqual(0);
}

/// Worst case: session key and operator wallet both stolen. The whole deposit can be charged,
/// but only to our fixed addresses; the thief receives nothing but his own gas back.
get fun `test attack: thief with session key and operator wallet pays only our addresses`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("11.2"));
    val res = settle(ch, a, grams("11.2"), a.sessionKey.privateKey);
    expect(res).toHaveSuccessfulTx<Settle>({ to: ch.address });
    expect(res).toHaveTx({ from: ch.address, to: a.opsWallet, value: grams("10") });
    expect(res).toHaveTx({ from: ch.address, to: a.feeWallet, value: grams("1") });
    expect(res).toHaveTx({ from: ch.address, to: a.referrer, value: grams("0.2") });
    expect(res).toHaveTx({
        from: ch.address,
        to: a.op.address,
        value: fun(v: coins): bool {
            return v < grams("0.05"); // less than the gas he attached
        },
    });
}

// ---------- Malicious outsider ----------

get fun `test attack: outsider cannot use any owner or operator message`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val bad = Errors.WrongSender;
    expect(ch.sendTopUp(a.outsider.address, { value: grams("1") }))
        .toHaveFailedTx<TopUp>({ to: ch.address, exitCode: bad });
    expect(ch.sendRequestClose(a.outsider.address, { value: grams("0.05") }))
        .toHaveFailedTx<RequestClose>({ to: ch.address, exitCode: bad });
    expect(ch.sendRetryPayouts(a.outsider.address, { value: grams("0.5") }))
        .toHaveFailedTx<RetryPayouts>({ to: ch.address, exitCode: bad });
    expect(ch.sendDestroyClosed(a.outsider.address, { value: grams("0.05") }))
        .toHaveFailedTx<DestroyClosed>({ to: ch.address, exitCode: Errors.NotClosed });
    expect(ch.getChannel().available).toEqual(grams("10"));
}

// ---------- Malicious owner ----------

/// F1: the owner could rotate the session key twice and cancel vouchers the gateway held.
/// The message is gone (decided 2026-12-19): the key never changes and the voucher still works.
get fun `test attack F1: owner cannot replace the session key`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val mine = crypto.seedToKeyPair(SESSION_SEED_2);
    val m = createMessage({
        bounce: true,
        value: grams("0.05"),
        dest: ch.address,
        body: beginCell().storeUint(0x4b430005, 32).storeUint(mine.publicKey, 256).endCell(),
    });
    val res = net.send(a.owner.address, m);
    expect(res).toHaveTx({ to: ch.address, exitCode: Errors.UnknownOpcode });
    expect(ch.getChannel().sessionKey).toEqual(a.sessionKey.publicKey);

    // also while closing: the gateway collects its last voucher
    ch.sendRequestClose(a.owner.address, { value: grams("0.02") });
    val bad = settle(ch, a, grams("1"), mine.privateKey);
    expect(bad).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.BadSessionSignature });
    val s = settle(ch, a, grams("1"), a.sessionKey.privateKey);
    expect(s).toHaveSuccessfulTx<Settle>({ to: ch.address });
}

/// F2 (fixed in 1.0.1): gas of every owner message comes out of the channel balance, so TopUp counts
/// `value - TOPUP_COST` and refuses anything under MIN_TOPUP. 500 minimal top ups cannot put the
/// balance under `deposited`, and a whole settlement works with only 0.05 GRAM attached.
get fun `test attack F2: tiny top ups cannot block a full settle`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    var i = 0;
    while (i < 500) {
        ch.sendTopUp(a.owner.address, { value: grams("0.01") });
        i += 1;
    }
    val st = ch.getChannel();
    println("F2 deposited {:grams}, balance {:grams}", st.deposited, testing.getAccountBalance(ch.address));
    expect(st.deposited).toEqual(grams("10") + 500 * (grams("0.01") - 5000000));
    expect(testing.getAccountBalance(ch.address) >= st.deposited).toBeTrue();
    val s = settle(ch, a, st.deposited, a.sessionKey.privateKey, grams("0.05"));
    expect(s).toHaveSuccessfulTx<Settle>({ to: ch.address });
    expect(ch.getChannel().available).toEqual(0);
}

/// Under MIN_TOPUP nothing is counted (the old 0.0005 flood of the review).
get fun `test attack F2: a top up under the minimum is refused`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val res = ch.sendTopUp(a.owner.address, { value: grams("0.0005") });
    expect(res).toHaveFailedTx<TopUp>({ to: ch.address, exitCode: Errors.NotEnoughValue });
    expect(ch.getChannel().deposited).toEqual(grams("10"));
}

/// The minimum itself is accepted and counts value - TOPUP_COST.
get fun `test attack F2: the minimum top up counts value minus the cost`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val res = ch.sendTopUp(a.owner.address, { value: grams("0.01") });
    expect(res).toHaveSuccessfulTx<TopUp>({ to: ch.address });
    expect(ch.getChannel().deposited).toEqual(grams("10.005"));
}

/// F5 (1.0.1): the operator's signature names the network; an Activate signed for the other one fails.
get fun `test attack F5: Activate signed for another network is refused`() {
    val a = setupActors();
    val ch = channelFor(a);
    var p = goodPayload(ch);
    p.globalId = -3; // testnet tag, the emulator is mainnet
    val res = deployAndActivate(ch, a.owner.address, grams("5") + RESERVE, p, a.operatorKey.privateKey);
    expect(res).toHaveFailedTx<Activate>({ to: ch.address, exitCode: Errors.WrongNetwork });
}

// ---------- Replay after the channel is gone ----------

/// F4: a destroyed GRAM channel can be deployed again at the same address while the operator
/// signature of Activate is still valid, and `settled` starts from 0, so old vouchers fit again.
/// Only the operator can send them. Gateway rule: never serve a channel address twice, short validUntil.
get fun `test attack F4: redeploy after close needs a live operator signature`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(testing.isDeployed(ch.address)).toBeFalse();

    testing.setNow(NOW + 601);
    val late = deployAndActivate(
        ch,
        a.owner.address,
        grams("5") + RESERVE,
        goodPayload(ch),
        a.operatorKey.privateKey,
    );
    expect(late).toHaveFailedTx<Activate>({ to: ch.address, exitCode: Errors.ActivationExpired });
}

/// F4, the other half: inside the validity window an old voucher works on the new channel.
get fun `test attack F4: inside the window an old voucher fits the redeployed channel`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(testing.isDeployed(ch.address)).toBeFalse();

    val again = openGramChannel(a, grams("5"));
    expect(again.address).toEqual(ch.address);
    val s = settle(again, a, grams("1.12"), a.sessionKey.privateKey);
    expect(s).toHaveSuccessfulTx<Settle>({ to: again.address });
}

// ---------- Withdraw without the service: what the owner really pays ----------
// Test treasuries are credited but not debited, so cost = GRAM attached - GRAM that came back.
// The owner's wallet transaction (one per message) is not included.

get fun `test gas: forced close, GRAM`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val held = testing.getAccountBalance(ch.address);
    val before = testing.getAccountBalance(a.owner.address);
    val r = ch.sendRequestClose(a.owner.address, { value: grams("0.02") });
    testing.setNow(NOW + 86400);
    val f = ch.sendFinishClose(a.owner.address, { value: grams("0.02") });
    expect(f).toHaveSuccessfulTx<FinishClose>({ to: ch.address });
    val back = testing.getAccountBalance(a.owner.address) - before;
    val cost = held + grams("0.04") - back;
    println(
        "FORCED GRAM: request {} gas, finish {} gas; both steps cost the owner {:grams}",
        r.getUsedGas<RequestClose>({ to: ch.address }),
        f.getUsedGas<FinishClose>({ to: ch.address }),
        cost,
    );
    expect(cost < grams("0.005")).toBeTrue();
}

/// F3: unused GRAM of the owner's forced close must come back to the owner, not to the operator.
get fun `test attack F3: forced close of a jetton channel returns unused GRAM to the owner`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    val held = testing.getAccountBalance(ch.address);
    val before = testing.getAccountBalance(a.owner.address);
    val opBefore = testing.getAccountBalance(a.op.address);

    val r = ch.sendRequestClose(a.owner.address, { value: grams("0.02") });
    testing.setNow(NOW + 86400);
    val f = ch.sendFinishClose(a.owner.address, { value: grams("0.2") });
    expect(f).toHaveSuccessfulTx<FinishClose>({ to: ch.address });
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("100"));
    expect(testing.getAccountBalance(a.op.address) - opBefore).toEqual(0);

    val afterFinish = testing.getAccountBalance(a.owner.address) - before;
    val locked = testing.getAccountBalance(ch.address);
    testing.setNow(NOW + 2 * 86400);
    val d = ch.sendDestroyClosed(a.owner.address, { value: grams("0.02") });
    expect(d).toHaveSuccessfulTx<DestroyClosed>({ to: ch.address });
    val back = testing.getAccountBalance(a.owner.address) - before;
    val cost = held + grams("0.24") - back;
    println(
        "FORCED JETTON: request {} gas, finish {} gas; finish returns {:grams} of 0.2, {:grams} stays until destroy; all three steps cost the owner {:grams}",
        r.getUsedGas<RequestClose>({ to: ch.address }),
        f.getUsedGas<FinishClose>({ to: ch.address }),
        afterFinish,
        locked,
        cost,
    );
    expect(cost < grams("0.01")).toBeTrue();
}

