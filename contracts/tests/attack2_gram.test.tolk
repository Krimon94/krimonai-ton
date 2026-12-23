// Round 2, GRAM channels: signatures across contracts and networks, cumulative edge cases,
// dust, caps, timers, closes, payee addresses, messages nobody should be able to send.

import "@acton/crypto"
import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "attack2_common"
import "utils"

// ---------- signatures across channels, kinds and networks ----------

/// One session key for two channels of the same owner (nonce 0 and 1): the voucher of one
/// is no money on the other.
get fun `test a2 sig: a voucher of channel A is refused by channel B with the same keys`() {
    val a = setupActors();
    val chA = openGramChannel(a, grams("10"));
    val chB = openGramChannel(a, grams("10"), { nonce: 1 });
    expect(chA.address == chB.address).toBeFalse();
    val v: Voucher = { channel: chA.address, cumulative: grams("5") };
    val sig = signCell(a.sessionKey.privateKey, v.toCell());
    val r = chB.sendSettle(a.op.address, sig, v, { value: grams("0.05") });
    expect(r).toHaveFailedTx<Settle>({ to: chB.address, exitCode: Errors.WrongChannel });
    val f: FinalVoucher = { channel: chA.address, cumulative: grams("5") };
    val r2 = chB.sendCooperativeClose(
        a.op.address, signCell(a.sessionKey.privateKey, f.toCell()), f, { value: grams("0.05") });
    expect(r2).toHaveFailedTx<CooperativeClose>({ to: chB.address, exitCode: Errors.WrongChannel });
    expect(chB.getChannel().settled).toEqual(0);
}

/// Same voucher bytes against a channel with other params but the same session key: the
/// channel address is inside the signed cell, so changing owner/operator/fee changes it.
get fun `test a2 sig: voucher cell cannot be re-pointed at another channel`() {
    val a = setupActors();
    val chA = openGramChannel(a, grams("10"));
    val chB = openGramChannel(a, grams("10"), { nonce: 7, feeBps: 0, referrerBps: 0 });
    val v: Voucher = { channel: chA.address, cumulative: grams("9") };
    val sig = signCell(a.sessionKey.privateKey, v.toCell());
    // swap the address in the cell: signature no longer matches
    val v2: Voucher = { channel: chB.address, cumulative: grams("9") };
    val r = chB.sendSettle(a.op.address, sig, v2, { value: grams("0.05") });
    expect(r).toHaveFailedTx<Settle>({ to: chB.address, exitCode: Errors.BadSessionSignature });
}

/// The operator key and the session key are different keys, but the operator's signature on an
/// Activate payload is a signature too: it is never a voucher, even if the keys were equal.
get fun `test a2 sig: an Activate signature is not a voucher, even with equal keys`() {
    val a = setupActors();
    var b = a;
    b.sessionKey = a.operatorKey; // misconfiguration: one key for both roles
    val ch = channelFor(b);
    val p = goodPayload(ch);
    val res = deployAndActivate(ch, b.owner.address, grams("10") + RESERVE, p, b.operatorKey.privateKey);
    expect(res).toHaveSuccessfulDeploy({ to: ch.address });
    // voucher slot filled with the signed ACTV cell
    val pc = p.toCell();
    val sig = signCell(b.operatorKey.privateKey, pc);
    val body = beginCell().storeUint(0x4b430003, 32).storeSlice(sig as slice).storeRef(pc).endCell();
    val r = a2say(ch, b.op.address, body, grams("0.05"));
    expect(r).toHaveTx({ to: ch.address, success: false });
    expect(ch.getChannel().settled).toEqual(0);
    // the same, as a close voucher
    val body2 = beginCell().storeUint(0x4b430004, 32).storeSlice(sig as slice).storeRef(pc).endCell();
    expect(a2say(ch, b.op.address, body2, grams("0.05"))).toHaveTx({ to: ch.address, success: false });
    expect(ch.getChannel().active).toBeTrue();
}

/// A settle voucher presented as a close voucher and back, same session key.
get fun `test a2 sig: settle and close vouchers do not cross in either direction`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val s: Voucher = { channel: ch.address, cumulative: grams("5") };
    val sSig = signCell(a.sessionKey.privateKey, s.toCell());
    val asClose = beginCell().storeUint(0x4b430004, 32).storeSlice(sSig as slice).storeRef(s.toCell()).endCell();
    expect(a2say(ch, a.op.address, asClose, grams("0.05"))).toHaveTx({ to: ch.address, success: false });
    val f: FinalVoucher = { channel: ch.address, cumulative: grams("5") };
    val fSig = signCell(a.sessionKey.privateKey, f.toCell());
    val asSettle = beginCell().storeUint(0x4b430003, 32).storeSlice(fSig as slice).storeRef(f.toCell()).endCell();
    expect(a2say(ch, a.op.address, asSettle, grams("0.05"))).toHaveTx({ to: ch.address, success: false });
    expect(ch.getChannel().settled).toEqual(0);
    expect(ch.getChannel().active).toBeTrue();
}

/// Signature bit flips, truncated and extended signatures, signature of the wrong cell.
get fun `test a2 sig: mangled signatures never pass`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val v: Voucher = { channel: ch.address, cumulative: grams("5") };
    val good = signCell(a.sessionKey.privateKey, v.toCell());
    var i = 0;
    while (i < 16) {
        // flip one bit of the signature
        var gs = good as slice;
        val hi = gs.loadUint(256);
        val lo = gs.loadUint(256) ^ (1 << (i * 16));
        val body = beginCell().storeUint(0x4b430003, 32).storeUint(hi, 256).storeUint(lo, 256).storeRef(v.toCell()).endCell();
        expect(a2say(ch, a.op.address, body, grams("0.05"))).toHaveTx({ to: ch.address, success: false });
        i += 1;
    }
    // zero signature, and a signature over the hash of another voucher
    expect(a2say(ch, a.op.address,
        beginCell().storeUint(0x4b430003, 32).storeUint(0, 256).storeUint(0, 256).storeRef(v.toCell()).endCell(), grams("0.05")))
        .toHaveTx({ to: ch.address, success: false });
    val other: Voucher = { channel: ch.address, cumulative: grams("6") };
    val r = ch.sendSettle(a.op.address, signCell(a.sessionKey.privateKey, other.toCell()), v, { value: grams("0.05") });
    expect(r).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.BadSessionSignature });
    expect(ch.getChannel().settled).toEqual(0);
    // the genuine one still works afterwards
    expect(ch.sendSettle(a.op.address, good, v, { value: grams("0.05") })).toHaveSuccessfulTx<Settle>({ to: ch.address });
}

/// Activate: the signed payload cannot be used for another channel, and the signature of a
/// payload for channel X is no good when the data of channel Y is deployed.
get fun `test a2 sig: Activate payload of another channel and network tags`() {
    val a = setupActors();
    val x = channelFor(a, { nonce: 11 });
    val y = channelFor(a, { nonce: 12 });
    val px = goodPayload(x);
    val r = deployAndActivate(y, a.owner.address, grams("5") + RESERVE, px, a.operatorKey.privateKey);
    expect(r).toHaveFailedTx<Activate>({ to: y.address, exitCode: Errors.WrongChannel });
    // network tags: every wrong id is refused, including the edges of int32
    val tags = [-3, 0, 1, -238, -240, 2147483647, -2147483648];
    var i = 0;
    while (i < tags.size()) {
        val c = channelFor(a, { nonce: 100 + i });
        var p = goodPayload(c);
        p.globalId = tags.get(i);
        val rr = deployAndActivate(c, a.owner.address, grams("5") + RESERVE, p, a.operatorKey.privateKey);
        expect(rr).toHaveFailedTx<Activate>({ to: c.address, exitCode: Errors.WrongNetwork });
        i += 1;
    }
}

/// validUntil boundary: valid at exactly validUntil, expired one second later.
get fun `test a2 activate: validUntil boundary`() {
    val a = setupActors();
    val c1 = channelFor(a, { nonce: 21 });
    testing.setNow(NOW + 600);
    expect(deployAndActivate(c1, a.owner.address, grams("5") + RESERVE, goodPayload(c1), a.operatorKey.privateKey))
        .toHaveSuccessfulDeploy({ to: c1.address });
    val c2 = channelFor(a, { nonce: 22 });
    testing.setNow(NOW + 601);
    expect(deployAndActivate(c2, a.owner.address, grams("5") + RESERVE, goodPayload(c2), a.operatorKey.privateKey))
        .toHaveFailedTx<Activate>({ to: c2.address, exitCode: Errors.ActivationExpired });
}

/// Activate with the owner as referrer, the operator-signed params otherwise broken, and a
/// deposit that is one nano above the cap: all refused; exactly the cap is accepted.
get fun `test a2 activate: owner as referrer, bad params, cap boundary`() {
    val a = setupActors();
    var b = a;
    b.referrer = a.owner.address;
    val c1 = channelFor(b, { nonce: 31 });
    expect(deployAndActivate(c1, a.owner.address, grams("5") + RESERVE, goodPayload(c1), a.operatorKey.privateKey))
        .toHaveFailedTx<Activate>({ to: c1.address, exitCode: Errors.BadParams });
    // referrer share without referrer
    val c2 = channelFor(a, { nonce: 32, withReferrer: false, referrerBps: 100 });
    expect(deployAndActivate(c2, a.owner.address, grams("5") + RESERVE, goodPayload(c2), a.operatorKey.privateKey))
        .toHaveFailedTx<Activate>({ to: c2.address, exitCode: Errors.BadParams });
    // maximal uint16 values
    val c3 = channelFor(a, { nonce: 33, feeBps: 65535, referrerBps: 65535 });
    expect(deployAndActivate(c3, a.owner.address, grams("5") + RESERVE, goodPayload(c3), a.operatorKey.privateKey))
        .toHaveFailedTx<Activate>({ to: c3.address, exitCode: Errors.BadParams });
    // cap: cap + 1 nano refused, cap accepted
    val c4 = channelFor(a, { nonce: 34, maxDeposit: grams("10") });
    expect(deployAndActivate(c4, a.owner.address, grams("10") + RESERVE + 1, goodPayload(c4), a.operatorKey.privateKey))
        .toHaveFailedTx<Activate>({ to: c4.address, exitCode: Errors.DepositCap });
    val c5 = channelFor(a, { nonce: 35, maxDeposit: grams("10") });
    expect(deployAndActivate(c5, a.owner.address, grams("10") + RESERVE, goodPayload(c5), a.operatorKey.privateKey))
        .toHaveSuccessfulDeploy({ to: c5.address });
    // a GRAM channel never accepts a jetton wallet in its payload, and value below the reserve fails
    val c6 = channelFor(a, { nonce: 36 });
    var p6 = goodPayload(c6, randomAddress("w"));
    expect(deployAndActivate(c6, a.owner.address, grams("5") + RESERVE, p6, a.operatorKey.privateKey))
        .toHaveFailedTx<Activate>({ to: c6.address, exitCode: Errors.BadParams });
    val c7 = channelFor(a, { nonce: 37 });
    expect(deployAndActivate(c7, a.owner.address, RESERVE - 1, goodPayload(c7), a.operatorKey.privateKey))
        .toHaveFailedTx<Activate>({ to: c7.address, exitCode: Errors.NotEnoughValue });
}

/// Second Activate on a live channel (replay of the deploy message) changes nothing and
/// the extra GRAM is not counted as deposit.
get fun `test a2 activate: replay of Activate on a live channel`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val p = goodPayload(ch);
    val r = ch.sendActivate(a.outsider.address, signCell(a.operatorKey.privateKey, p.toCell()), p, { value: grams("3") });
    expect(r).toHaveFailedTx<Activate>({ to: ch.address, exitCode: Errors.NotActive });
    expect(ch.getChannel().deposited).toEqual(grams("10"));
}

// ---------- nonce ----------

get fun `test a2 nonce: edge values give separate channels, none can use the other's voucher`() {
    val a = setupActors();
    val c0 = openGramChannel(a, grams("2"), { nonce: 0 });
    val cMax = openGramChannel(a, grams("2"), { nonce: 18446744073709551615 });
    val cMid = openGramChannel(a, grams("2"), { nonce: 4294967296 });
    expect(c0.address == cMax.address).toBeFalse();
    expect(cMid.address == cMax.address).toBeFalse();
    val v: Voucher = { channel: cMax.address, cumulative: grams("1") };
    val sig = signCell(a.sessionKey.privateKey, v.toCell());
    expect(c0.sendSettle(a.op.address, sig, v, { value: grams("0.05") }))
        .toHaveFailedTx<Settle>({ to: c0.address, exitCode: Errors.WrongChannel });
    expect(cMax.sendSettle(a.op.address, sig, v, { value: grams("0.05") }))
        .toHaveSuccessfulTx<Settle>({ to: cMax.address });
}

// ---------- cumulative edge cases ----------

get fun `test a2 cumulative: monotone, equal, lower, one nano above, huge`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    expect(settle(ch, a, grams("4"), a.sessionKey.privateKey)).toHaveSuccessfulTx<Settle>({ to: ch.address });
    expect(settle(ch, a, grams("4"), a.sessionKey.privateKey)).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.NotAboveSettled });
    expect(settle(ch, a, grams("3"), a.sessionKey.privateKey)).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.NotAboveSettled });
    expect(settle(ch, a, 0, a.sessionKey.privateKey)).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.NotAboveSettled });
    expect(settle(ch, a, grams("10") + 1, a.sessionKey.privateKey)).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.AboveDeposit });
    expect(settle(ch, a, 1329227995784915872903807060280344575, a.sessionKey.privateKey)).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.AboveDeposit });
    // skipping: any higher value is fine, no "next number" rule
    expect(settle(ch, a, grams("9.999999999"), a.sessionKey.privateKey)).toHaveSuccessfulTx<Settle>({ to: ch.address });
    expect(ch.getChannel().settled).toEqual(grams("9.999999999"));
    // the last nano
    expect(settle(ch, a, grams("10"), a.sessionKey.privateKey)).toHaveSuccessfulTx<Settle>({ to: ch.address });
    expect(ch.getChannel().available).toEqual(0);
}

get fun `test a2 cumulative: close with equal, lower, above; close at zero returns everything`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    settle(ch, a, grams("3"), a.sessionKey.privateKey);
    expect(coopClose(ch, a, grams("2"), a.sessionKey.privateKey)).toHaveFailedTx<CooperativeClose>({ to: ch.address, exitCode: Errors.NotAboveSettled });
    expect(coopClose(ch, a, grams("10") + 1, a.sessionKey.privateKey)).toHaveFailedTx<CooperativeClose>({ to: ch.address, exitCode: Errors.AboveDeposit });
    val before = testing.getAccountBalance(a.owner.address);
    expect(coopClose(ch, a, grams("3"), a.sessionKey.privateKey)).toHaveSuccessfulTx<CooperativeClose>({ to: ch.address });
    expect(testing.getAccountBalance(a.owner.address) - before >= grams("7") + RESERVE - grams("0.02")).toBeTrue();
    expect(testing.isDeployed(ch.address)).toBeFalse();
}

/// A voucher is a promise up to `deposited`; a top up raises what the same session can still spend,
/// but a voucher over the old deposit must not have been accepted before.
get fun `test a2 cumulative: a voucher above the deposit is refused until the top up arrives`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    expect(settle(ch, a, grams("11"), a.sessionKey.privateKey)).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.AboveDeposit });
    ch.sendTopUp(a.owner.address, { value: grams("2") });
    expect(settle(ch, a, grams("11"), a.sessionKey.privateKey)).toHaveSuccessfulTx<Settle>({ to: ch.address });
}

// ---------- TopUp accounting ----------

get fun `test a2 topup: value - cost is counted, cap boundary, minimum boundary, other senders`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"), { maxDeposit: grams("11") });
    expect(ch.sendTopUp(a.owner.address, { value: grams("0.01") - 1 })).toHaveFailedTx<TopUp>({ to: ch.address, exitCode: Errors.NotEnoughValue });
    expect(ch.sendTopUp(a.owner.address, { value: 0 })).toHaveTx({ to: ch.address, success: false });
    // to the cap exactly: 1 + 0.005 attached
    expect(ch.sendTopUp(a.owner.address, { value: grams("1.005") })).toHaveSuccessfulTx<TopUp>({ to: ch.address });
    expect(ch.getChannel().deposited).toEqual(grams("11"));
    expect(testing.getAccountBalance(ch.address) >= grams("11")).toBeTrue();
    // one nano more
    expect(ch.sendTopUp(a.owner.address, { value: grams("0.01") })).toHaveFailedTx<TopUp>({ to: ch.address, exitCode: Errors.DepositCap });
    // operator and others can not top up (and the GRAM goes back with the bounce)
    expect(ch.sendTopUp(a.op.address, { value: grams("1") })).toHaveFailedTx<TopUp>({ to: ch.address, exitCode: Errors.WrongSender });
    expect(ch.getChannel().deposited).toEqual(grams("11"));
}

/// Plain GRAM sent to the channel without a body (a "donation") is not counted, but the owner
/// gets it back at the close and nobody else can touch it.
get fun `test a2 topup: a plain transfer without TopUp is not a deposit`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val r = a2say(ch, a.owner.address, beginCell().endCell(), grams("3"), false); // non-bounceable, empty body
    expect(r).toHaveTx({ to: ch.address, success: false });
    expect(ch.getChannel().deposited).toEqual(grams("10"));
    val bal = testing.getAccountBalance(ch.address);
    expect(bal >= grams("13") - grams("0.01")).toBeTrue();
    // settle everything: payees get exactly delta, the donation is not spendable by the operator
    expect(settle(ch, a, grams("10"), a.sessionKey.privateKey)).toHaveSuccessfulTx<Settle>({ to: ch.address });
    expect(paidToPayees(a) + ch.getChannel().referrerPending).toEqual(grams("10"));
    expect(testing.getAccountBalance(ch.address) >= grams("3")).toBeTrue();
}

/// TopUp and RequestClose in either order: after the request, no TopUp; a TopUp sent first counts.
get fun `test a2 topup: top up after the close request and after the finish`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.02") });
    expect(ch.sendTopUp(a.owner.address, { value: grams("1") })).toHaveFailedTx<TopUp>({ to: ch.address, exitCode: Errors.Closing });
    testing.setNow(NOW + DAY2);
    expect(ch.sendFinishClose(a.owner.address, { value: grams("0.02") })).toHaveSuccessfulTx<FinishClose>({ to: ch.address });
    expect(testing.isDeployed(ch.address)).toBeFalse();
    // a bounceable TopUp to the gone channel comes back to the owner
    val before = testing.getAccountBalance(a.owner.address);
    ch.sendTopUp(a.owner.address, { value: grams("1") });
    println("owner balance change after a TopUp to a gone channel: {:grams}", testing.getAccountBalance(a.owner.address) - before);
    // (the emulator keeps the GRAM at the empty address; on the network a bounceable message returns)
}

// ---------- timers ----------

get fun `test a2 timer: exactly 24 h works, one second less does not (GRAM, words and codes)`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.02") });
    testing.setNow(NOW + DAY2 - 1);
    expect(ch.sendFinishClose(a.owner.address, { value: grams("0.02") })).toHaveFailedTx<FinishClose>({ to: ch.address, exitCode: Errors.TimeoutNotReached });
    expect(a2say(ch, a.owner.address, a2words("Return krimonai.ton"), grams("0.02"))).toHaveFailedTx<TextMessage>({ to: ch.address, exitCode: Errors.TimeoutNotReached });
    testing.setNow(NOW + DAY2);
    expect(a2say(ch, a.owner.address, a2words("Return krimonai.ton"), grams("0.02"))).toHaveSuccessfulTx<TextMessage>({ to: ch.address });
    expect(testing.isDeployed(ch.address)).toBeFalse();
}

get fun `test a2 timer: the timer starts at the request, not at the last settle; settle does not reset it`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.02") });
    testing.setNow(NOW + DAY2 - 10);
    expect(settle(ch, a, grams("5"), a.sessionKey.privateKey)).toHaveSuccessfulTx<Settle>({ to: ch.address });
    expect(ch.getChannel().closeRequestedAt).toEqual(NOW);
    testing.setNow(NOW + DAY2);
    val ownerBefore = testing.getAccountBalance(a.owner.address);
    expect(ch.sendFinishClose(a.owner.address, { value: grams("0.02") })).toHaveSuccessfulTx<FinishClose>({ to: ch.address });
    // the settled 5 went to the payees (the pending referrer share is paid at the close), 5 + reserve to the owner
    expect(paidToPayees(a)).toEqual(grams("5"));
    expect(testing.getAccountBalance(a.owner.address) - ownerBefore >= grams("5") + RESERVE - grams("0.03")).toBeTrue();
}

/// A second RequestClose cannot restart (or shorten) the wait.
get fun `test a2 timer: second RequestClose is refused and keeps the first time`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.02") });
    testing.setNow(NOW + 1000);
    expect(ch.sendRequestClose(a.owner.address, { value: grams("0.02") })).toHaveFailedTx<RequestClose>({ to: ch.address, exitCode: Errors.Closing });
    expect(a2say(ch, a.owner.address, a2words("Return krimonai.ton"), grams("0.02"))).toHaveFailedTx<TextMessage>({ to: ch.address, exitCode: Errors.TimeoutNotReached });
    expect(ch.getChannel().closeRequestedAt).toEqual(NOW);
}

/// closeTimeout 0 and 1 (allowed by the contract): the owner is not faster than the timeout says.
get fun `test a2 timer: timeout 0 and 1`() {
    val a = setupActors();
    val c0 = openGramChannel(a, grams("2"), { closeTimeout: 0, nonce: 41 });
    c0.sendRequestClose(a.owner.address, { value: grams("0.02") });
    expect(c0.sendFinishClose(a.owner.address, { value: grams("0.02") })).toHaveSuccessfulTx<FinishClose>({ to: c0.address });
    val c1 = openGramChannel(a, grams("2"), { closeTimeout: 1, nonce: 42 });
    c1.sendRequestClose(a.owner.address, { value: grams("0.02") });
    expect(c1.sendFinishClose(a.owner.address, { value: grams("0.02") })).toHaveFailedTx<FinishClose>({ to: c1.address, exitCode: Errors.TimeoutNotReached });
    testing.setNow(NOW + 1);
    expect(c1.sendFinishClose(a.owner.address, { value: grams("0.02") })).toHaveSuccessfulTx<FinishClose>({ to: c1.address });
}

// ---------- closes ----------

get fun `test a2 close: double close, close after close request, settle after close`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.02") });
    // operator closes cooperatively while the owner is "withdrawing": allowed, pays what is owed
    expect(coopClose(ch, a, grams("4"), a.sessionKey.privateKey)).toHaveSuccessfulTx<CooperativeClose>({ to: ch.address });
    expect(testing.isDeployed(ch.address)).toBeFalse();
    // anything after: bounces from an empty account, nothing is paid twice
    val paid = paidToPayees(a);
    val r = coopClose(ch, a, grams("4"), a.sessionKey.privateKey);
    expect(paidToPayees(a)).toEqual(paid);
    val r2 = settle(ch, a, grams("5"), a.sessionKey.privateKey);
    expect(paidToPayees(a)).toEqual(paid);
    testing.setNow(NOW + DAY2);
    ch.sendFinishClose(a.owner.address, { value: grams("0.02") });
    ch.sendFinishClose(a.op.address, { value: grams("0.02") });
    expect(paidToPayees(a)).toEqual(paid);
}

/// Operator FinishClose is open at any time while closing, and pays nothing new (delta 0).
get fun `test a2 close: operator FinishClose right after the request pays only what was settled`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    settle(ch, a, grams("2"), a.sessionKey.privateKey);
    val paid = paidToPayees(a);
    val ownerBefore = testing.getAccountBalance(a.owner.address);
    ch.sendRequestClose(a.owner.address, { value: grams("0.02") });
    expect(ch.sendFinishClose(a.op.address, { value: grams("0.02") })).toHaveSuccessfulTx<FinishClose>({ to: ch.address });
    expect(paidToPayees(a) - paid <= 0).toBeTrue(); // pending referrer share only moves at close
    expect(testing.getAccountBalance(a.owner.address) - ownerBefore >= grams("8") + RESERVE - grams("0.05") - grams("0.03")).toBeTrue();
}

/// Others cannot finish: not the outsider, not a payee.
get fun `test a2 close: outsider and payees cannot finish or request`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.02") });
    testing.setNow(NOW + DAY2 + 1000);
    expect(ch.sendFinishClose(a.outsider.address, { value: grams("0.02") })).toHaveFailedTx<FinishClose>({ to: ch.address, exitCode: Errors.WrongSender });
    expect(ch.sendFinishClose(a.opsWallet, { value: grams("0.02") })).toHaveFailedTx<FinishClose>({ to: ch.address, exitCode: Errors.WrongSender });
    expect(ch.sendFinishClose(a.referrer, { value: grams("0.02") })).toHaveFailedTx<FinishClose>({ to: ch.address, exitCode: Errors.WrongSender });
    expect(a2say(ch, a.outsider.address, a2words("Return krimonai.ton"), grams("0.02"))).toHaveFailedTx<TextMessage>({ to: ch.address, exitCode: Errors.WrongSender });
    expect(a2say(ch, a.op.address, a2words("Return krimonai.ton"), grams("0.02"))).toHaveFailedTx<TextMessage>({ to: ch.address, exitCode: Errors.WrongSender });
}

// ---------- return by words, edge cases ----------

get fun `test a2 words: variants that must not start a return`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val bad = [
        "", "Return krimonai.ton ", "return krimonai.ton", "Return krimonai.tol", "Return krimonai.to",
        "Return krimonai.ton\n", "Return  krimonai.ton", "Return krimonai.tonX",
    ];
    var i = 0;
    while (i < bad.size()) {
        expect(a2say(ch, a.owner.address, a2words(bad.get(i)), grams("0.02"))).toHaveFailedTx<TextMessage>({ to: ch.address, exitCode: Errors.UnknownOpcode });
        i += 1;
    }
    // the words in a reference instead of the cell itself, or with a spare reference
    val inRef = beginCell().storeUint(0, 32).storeRef(beginCell().storeSlice("Return krimonai.ton".beginParse()).endCell()).endCell();
    expect(a2say(ch, a.owner.address, inRef, grams("0.02"))).toHaveTx({ to: ch.address, success: false });
    val spare = beginCell().storeUint(0, 32).storeSlice("Return krimonai.ton".beginParse()).storeRef(beginCell().endCell()).endCell();
    expect(a2say(ch, a.owner.address, spare, grams("0.02"))).toHaveTx({ to: ch.address, success: false });
    // text opcode with only 31 bits, a bare zero word, and 0x00000000 followed by 1000 bits of junk
    expect(a2say(ch, a.owner.address, beginCell().storeUint(0, 31).endCell(), grams("0.02"))).toHaveTx({ to: ch.address, success: false });
    expect(a2say(ch, a.owner.address, beginCell().storeUint(0, 32).endCell(), grams("0.02"))).toHaveTx({ to: ch.address, success: false });
    expect(ch.getChannel().closeRequestedAt).toEqual(0);
    expect(ch.getChannel().active).toBeTrue();
    // and the exact words work, then a second exact word before time still refuses
    expect(a2say(ch, a.owner.address, a2words("Return krimonai.ton"), grams("0.02"))).toHaveSuccessfulTx<TextMessage>({ to: ch.address });
    expect(ch.getChannel().closeRequestedAt).toEqual(NOW);
}

/// Words with a huge attached value from the owner: all of it stays as channel balance until
/// the destroy, then goes back to the owner (nothing is counted as deposit, nothing is lost).
get fun `test a2 words: GRAM attached to the return goes back to the owner`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    a2say(ch, a.owner.address, a2words("Return krimonai.ton"), grams("5"), false);
    expect(ch.getChannel().deposited).toEqual(grams("10"));
    testing.setNow(NOW + DAY2);
    val before = testing.getAccountBalance(a.owner.address);
    a2say(ch, a.owner.address, a2words("Return krimonai.ton"), grams("0.02"), false);
    expect(testing.getAccountBalance(a.owner.address) - before >= grams("15") + RESERVE - grams("0.03")).toBeTrue();
}

// ---------- rounding, dust, conservation ----------

/// For small and awkward deltas, at all fee shapes: payees + referrer pending == settled exactly.
get fun `test a2 dust: every small delta is split without loss or gain`() {
    val a = setupActors();
    val shapes = [[1200, 200], [1200, 1200], [1200, 0], [1, 1], [1, 0], [0, 0], [333, 111], [9999 > 1200 ? 1200 : 0, 77]];
    var s = 0;
    while (s < shapes.size()) {
        val shape = shapes.get(s);
        val ch = openGramChannel(a, grams("1"), { feeBps: shape.get(0), referrerBps: shape.get(1), nonce: 200 + s, minReferrerPayout: 1000 });
        var cum = 0;
        var d = 1;
        val paid0 = paidToPayees(a);
        while (d <= 40 && cum + d <= grams("1")) {
            cum += d;
            val r = settle(ch, a, cum, a.sessionKey.privateKey, grams("0.05"));
            expect(r).toHaveSuccessfulTx<Settle>({ to: ch.address });
            d = d * 3 + 1; // 1, 4, 13, 40 ... then big ones below
        }
        val big = [999999999, 1000000001, 123456789, 500000000];
        var i = 0;
        while (i < big.size() && cum + big.get(i) <= grams("1")) {
            cum += big.get(i);
            expect(settle(ch, a, cum, a.sessionKey.privateKey, grams("0.05"))).toHaveSuccessfulTx<Settle>({ to: ch.address });
            i += 1;
        }
        expect(ch.getChannel().settled).toEqual(cum);
        expect(paidToPayees(a) - paid0 + ch.getChannel().referrerPending).toEqual(cum);
        s += 1;
    }
}

/// Fee-exempt channel (0%): the operator gets all, the fee wallet nothing, even with a referrer set.
get fun `test a2 dust: zero fee with a referrer set pays the referrer nothing`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("5"), { feeBps: 0, referrerBps: 0 });
    settle(ch, a, grams("5"), a.sessionKey.privateKey);
    expect(testing.getAccountBalance(a.opsWallet)).toEqual(grams("5"));
    expect(testing.getAccountBalance(a.feeWallet)).toEqual(0);
    expect(testing.getAccountBalance(a.referrer)).toEqual(0);
}

/// Dust below the referrer minimum waits; the final close pays it even if it is 1 nano.
get fun `test a2 dust: referrer dust waits, close pays it out whole`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"), { minReferrerPayout: grams("1") });
    settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(testing.getAccountBalance(a.referrer)).toEqual(0);
    expect(ch.getChannel().referrerPending).toEqual(grams("0.02"));
    coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(testing.getAccountBalance(a.referrer)).toEqual(grams("0.02"));
}

/// Large amounts: a million GRAM channel (cap raised) settles exactly and closes.
get fun `test a2 large: a million GRAM, cap near the coins maximum, no overflow`() {
    val a = setupActors();
    testing.topUp(a.owner.address, grams("2000000"));
    val ch = openGramChannel(a, grams("1000000"), { maxDeposit: 1000000000000000000000000000000, minReferrerPayout: 0 });
    expect(settle(ch, a, grams("1000000"), a.sessionKey.privateKey)).toHaveSuccessfulTx<Settle>({ to: ch.address });
    expect(paidToPayees(a) + ch.getChannel().referrerPending).toEqual(grams("1000000"));
    expect(testing.getAccountBalance(a.opsWallet)).toEqual(grams("1000000") * 10000 / 11200);
}

/// One nano channel and a zero-deposit channel.
get fun `test a2 small: one nano and zero deposit`() {
    val a = setupActors();
    val z = openGramChannel(a, 0, { nonce: 51 });
    expect(settle(z, a, 1, a.sessionKey.privateKey)).toHaveFailedTx<Settle>({ to: z.address, exitCode: Errors.AboveDeposit });
    expect(coopClose(z, a, 0, a.sessionKey.privateKey)).toHaveSuccessfulTx<CooperativeClose>({ to: z.address });
    val one = openGramChannel(a, 1, { nonce: 52 });
    expect(settle(one, a, 1, a.sessionKey.privateKey)).toHaveSuccessfulTx<Settle>({ to: one.address });
    expect(testing.getAccountBalance(a.feeWallet) + testing.getAccountBalance(a.opsWallet) + testing.getAccountBalance(a.referrer) >= 1).toBeTrue();
}

// ---------- gas of the operator: all or nothing ----------

/// With any attached value, a Settle either pays in full or changes nothing (no half-paid state).
get fun `test a2 gas: settle with too little GRAM is all-or-nothing`() {
    val a = setupActors();
    val vals = [0, 1, 1000, 100000, 1000000, 3000000, 5000000, 8000000, 12000000, 20000000];
    var i = 0;
    while (i < vals.size()) {
        val ch = openGramChannel(a, grams("10"), { nonce: 300 + i });
        val bal = testing.getAccountBalance(ch.address);
        val paid = paidToPayees(a);
        val r = settle(ch, a, grams("10"), a.sessionKey.privateKey, vals.get(i));
        val st = ch.getChannel();
        if (st.settled == 0) {
            expect(paidToPayees(a)).toEqual(paid);
            expect(st.deposited).toEqual(grams("10"));
        } else {
            expect(st.settled).toEqual(grams("10"));
            expect(paidToPayees(a) - paid + st.referrerPending).toEqual(grams("10"));
        }
        i += 1;
    }
}

// ---------- payee addresses that cannot receive ----------

/// A referrer in a workchain that does not exist: the payout cannot be sent, so Settle and
/// the closes fail whole. The gateway only takes referrers from wallet logins (workchain 0),
/// so this is a gateway rule, not a contract guarantee. See docs/attack-review-contract-2.md, finding 1.
get fun `test a2 payee: referrer in an unsupported workchain blocks the payout and the close`() {
    val a = setupActors();
    var b = a;
    b.referrer = address.fromWorkchainAndHash(7, 12345);
    val ch = openGramChannel(b, grams("10"), { minReferrerPayout: grams("0.05") });
    // dust path: the share stays pending below the minimum, so settles pass
    expect(settle(ch, b, grams("1"), b.sessionKey.privateKey)).toHaveSuccessfulTx<Settle>({ to: ch.address });
    expect(settle(ch, b, grams("2"), b.sessionKey.privateKey)).toHaveSuccessfulTx<Settle>({ to: ch.address });
    val pend = ch.getChannel().referrerPending;
    println("pending referrer share {:grams}", pend);
    expect(pend > 0).toBeTrue();
    // the next one crosses the minimum: the payout cannot leave
    val r = settle(ch, b, grams("3"), b.sessionKey.privateKey);
    println("settle crossing the minimum: exit {}", r.getUsedGas<Settle>({ to: ch.address }));
    expect(ch.getChannel().settled).toEqual(grams("2"));
    // the owner's forced close pays the pending share too: it fails, funds stay
    ch.sendRequestClose(b.owner.address, { value: grams("0.02") });
    testing.setNow(NOW + DAY2);
    val f = ch.sendFinishClose(b.owner.address, { value: grams("0.05") });
    println("forced close with an impossible referrer, deployed after: {}", testing.isDeployed(ch.address));
    expect(testing.isDeployed(ch.address)).toBeTrue(); // LOCKED: owner cannot get the money back
}

/// Same with a referrer in the masterchain: works (higher fee, paid out of the share).
get fun `test a2 payee: referrer in the masterchain still gets paid or nothing is lost`() {
    val a = setupActors();
    var b = a;
    b.referrer = address.fromWorkchainAndHash(-1, 12345);
    val ch = openGramChannel(b, grams("10"), { minReferrerPayout: 0 });
    val r = settle(ch, b, grams("5"), b.sessionKey.privateKey);
    println("masterchain referrer, settled after: {}", ch.getChannel().settled);
    // either it paid, or it failed whole; never half
    val st = ch.getChannel();
    if (st.settled > 0) {
        expect(testing.getAccountBalance(b.referrer) + st.referrerPending > 0).toBeTrue();
    }
}

/// Owner is also a payee (ops/fee wallet): fine, no double use of funds.
get fun `test a2 payee: owner is the ops wallet and the fee wallet`() {
    val a = setupActors();
    var b = a;
    b.opsWallet = a.owner.address;
    b.feeWallet = a.owner.address;
    val ch = openGramChannel(b, grams("10"));
    val before = testing.getAccountBalance(a.owner.address);
    expect(coopClose(ch, b, grams("5"), b.sessionKey.privateKey)).toHaveSuccessfulTx<CooperativeClose>({ to: ch.address });
    val got = testing.getAccountBalance(a.owner.address) - before;
    // everything except the referrer share and gas returns to the owner
    expect(got >= grams("10") + RESERVE - testing.getAccountBalance(a.referrer) - grams("0.02")).toBeTrue();
    expect(got <= grams("10") + RESERVE).toBeTrue();
}

// ---------- unknown opcodes, truncated bodies, external messages ----------

get fun `test a2 opcodes: unknown and truncated messages change nothing`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val who = [a.owner.address, a.op.address, a.outsider.address];
    val ops = [0x4b430005, 0x4b43000b, 0x4b4300ff, 0x4b430000, 0xffffffff, 0x7362d09b, 0x0f8a7ea4,
               0x0f8a7ea5, 0x7362d09c, 0xd53276db, 0x595f07bc, 0x4b430001, 0x4b430003, 0x4b430004,
               0x4b430009, 0x4b43000a, 1, 0x80000000];
    var w = 0;
    while (w < who.size()) {
        var i = 0;
        while (i < ops.size()) {
            a2say(ch, who.get(w), beginCell().storeUint(ops.get(i), 32).endCell(), grams("0.05"));
            a2say(ch, who.get(w), beginCell().storeUint(ops.get(i), 32).storeUint(7, 64).storeRef(beginCell().endCell()).endCell(), grams("0.05"));
            i += 1;
        }
        w += 1;
    }
    val st = ch.getChannel();
    expect(st.deposited).toEqual(grams("10"));
    expect(st.settled).toEqual(0);
    expect(st.closeRequestedAt).toEqual(0);
    expect(st.active).toBeTrue();
    expect(testing.getAccountBalance(ch.address) >= grams("10")).toBeTrue();
}

/// An external message (anyone on the network can send one) must never be accepted.
get fun `test a2 external: no external message is accepted`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val v: Voucher = { channel: ch.address, cumulative: grams("10") };
    val body = beginCell().storeUint(0x4b430003, 32)
        .storeSlice(signCell(a.sessionKey.privateKey, v.toCell()) as slice).storeRef(v.toCell()).endCell();
    val ext = net.createExternalMessage(ch.address, body);
    val r = net.sendExternal(ext);
    expect(r.isAccepted()).toBeFalse();
    expect(ch.getChannel().settled).toEqual(0);
}
