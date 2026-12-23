import "@acton/crypto"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "utils"

// 1.12 GRAM charged = 1.00 cost + 0.12 fee; referrer 2% of cost = 0.02, we keep 0.10.

get fun `test settle: split with referrer`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val res = settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(res).toHaveSuccessfulTx<Settle>({ from: a.op.address, to: ch.address });
    expect(res).toHaveTx({ from: ch.address, to: a.opsWallet, value: grams("1") });
    expect(res).toHaveTx({ from: ch.address, to: a.feeWallet, value: grams("0.10") });
    expect(res).toHaveTx({ from: ch.address, to: a.referrer, value: grams("0.02") });
    // operator's unused gas comes back
    expect(res).toHaveTx({ from: ch.address, to: a.op.address });

    val st = ch.getChannel();
    expect(st.settled).toEqual(grams("1.12"));
    expect(st.available).toEqual(grams("8.88"));
    expect(st.referrerPending).toEqual(0);
}

get fun `test settle: channel keeps the unsettled deposit`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    val balance = testing.getAccountBalance(ch.address);
    // remaining deposit + storage reserve, minus storage / gas dust
    expect(balance >= grams("8.88") + RESERVE - grams("0.01")).toBeTrue();
    expect(balance <= grams("8.88") + RESERVE).toBeTrue();
}

get fun `test settle: without referrer the whole fee goes to us`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"), { withReferrer: false, referrerBps: 0 });
    val res = settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(res).toHaveTx({ from: ch.address, to: a.opsWallet, value: grams("1") });
    expect(res).toHaveTx({ from: ch.address, to: a.feeWallet, value: grams("0.12") });
    expect(res).toNotHaveTx({ from: ch.address, to: a.referrer });
}

get fun `test settle: fee-exempt channel pays cost only`() {
    val a = setupActors();
    val ch = openGramChannel(
        a,
        grams("10"),
        {
            feeBps: 0,
            referrerBps: 0,
            withReferrer: false,
        },
    );
    val res = settle(ch, a, grams("1"), a.sessionKey.privateKey);
    expect(res).toHaveTx({ from: ch.address, to: a.opsWallet, value: grams("1") });
    expect(res).toNotHaveTx({ from: ch.address, to: a.feeWallet });
    expect(res).toNotHaveTx({ from: ch.address, to: a.referrer });
}

get fun `test settle: rounding goes to us, never above delta`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    // 1000 nano: cost = 1000*10000/11200 = 892, fee = 108, ref = 892*200/10000 = 17, ours = 91
    val res = settle(ch, a, 1000, a.sessionKey.privateKey);
    expect(res).toHaveTx({ from: ch.address, to: a.opsWallet, value: 892 });
    expect(res).toHaveTx({ from: ch.address, to: a.feeWallet, value: 91 });
    expect(ch.getChannel().referrerPending).toEqual(17);
}

get fun `test settle: referrer dust waits, then goes out over the threshold`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    // 0.56 GRAM: cost 0.5, referrer 0.01 < 0.02 threshold
    val r1 = settle(ch, a, grams("0.56"), a.sessionKey.privateKey);
    expect(r1).toNotHaveTx({ from: ch.address, to: a.referrer });
    expect(ch.getChannel().referrerPending).toEqual(grams("0.01"));

    // another 0.56: pending 0.02 reaches the threshold
    val r2 = settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(r2).toHaveTx({ from: ch.address, to: a.referrer, value: grams("0.02") });
    expect(ch.getChannel().referrerPending).toEqual(0);
}

get fun `test settle: replayed voucher rejected`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    val res = settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(res).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.NotAboveSettled });
}

get fun `test settle: voucher above deposit rejected`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val res = settle(ch, a, grams("10.01"), a.sessionKey.privateKey);
    expect(res).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.AboveDeposit });
}

get fun `test settle: only the operator can settle`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val v: Voucher = { channel: ch.address, cumulative: grams("1") };
    val res = ch.sendSettle(
        a.outsider.address,
        signCell(a.sessionKey.privateKey, v.toCell()),
        v,
        { value: grams("0.05") },
    );
    expect(res).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.WrongSender });
}

get fun `test settle: wrong session signature rejected`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val stranger = crypto.seedToKeyPair(0xbeef);
    val res = settle(ch, a, grams("1"), stranger.privateKey);
    expect(res).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.BadSessionSignature });
}

get fun `test settle: voucher for another channel rejected`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val v: Voucher = { channel: randomAddress("other"), cumulative: grams("1") };
    val res = ch.sendSettle(
        a.op.address,
        signCell(a.sessionKey.privateKey, v.toCell()),
        v,
        { value: grams("0.05") },
    );
    expect(res).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.WrongChannel });
}

get fun `test settle: close voucher cannot be used as a settle voucher`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    // signature over a FinalVoucher (different tag) attached to a Settle
    val fv: FinalVoucher = { channel: ch.address, cumulative: grams("1") };
    val v: Voucher = { channel: ch.address, cumulative: grams("1") };
    val res = ch.sendSettle(
        a.op.address,
        signCell(a.sessionKey.privateKey, fv.toCell()),
        v,
        { value: grams("0.05") },
    );
    expect(res).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.BadSessionSignature });
}
