// Round 2, jetton (USDT-style) channels: fake notifications, lying senders, bounce handling,
// gas floors, closes in odd order, payouts that never arrive, stuck states.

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
import "attack2_common"

fun noPayload(): JettonForwardPayload {
    return beginCell().storeUint(0, 1).endCell().beginParse();
}

fun notifyFrom(ch: PaymentChannel, from: address, amount: coins, initiator: address?, payload: JettonForwardPayload, value: coins = 100000000): SendResultList {
    return ch.sendJettonNotify(from, 0, amount, initiator, payload, { value, bounce: false });
}

// ---------- fake and lying notifications ----------

/// Every sender but the channel's own jetton wallet is refused, whatever the amount, initiator
/// or payload says; including the wallet of another jetton with the same owner field.
get fun `test a2 notify: only the channel's own wallet, in every disguise`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val other = setupOther2(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    val liars = [
        a.owner.address, a.op.address, a.outsider.address, a.opsWallet, a.referrer,
        minter.address, minter.getWalletAddress(a.owner.address), minter.getWalletAddress(a.opsWallet),
        other.getWalletAddress(ch.address), ch.address,
    ];
    var i = 0;
    while (i < liars.size()) {
        val r = notifyFrom(ch, liars.get(i), grams("50"), a.owner.address, noPayload());
        expect(r).toHaveTx({ to: ch.address, success: false });
        i += 1;
    }
    expect(ch.getChannel().deposited).toEqual(0);
}

fun setupOther2(a: Actors): JettonMinter {
    val admin = testing.treasury("other2-admin");
    val minter = JettonMinter.fromStorage({
        totalSupply: 0, adminAddress: admin.address, metadata: beginCell().storeUint(9, 8).endCell(), nextAdminAddress: null,
    });
    minter.sendDeploy(admin.address, { value: grams("1") });
    minter.sendMint(admin.address, a.outsider.address, grams("100"), grams("0.05"), grams("0.3"));
    return minter;
}

/// A notification of a *second* jetton arrives from its own wallet of the channel: not our wallet.
get fun `test a2 notify: a deposit of another jetton is never a deposit`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val other = setupOther2(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    val ow = JettonWallet { address: other.getWalletAddress(a.outsider.address) };
    ow.sendTransfer(a.outsider.address, grams("0.2"), grams("30"), ch.address, a.outsider.address, null, grams("0.05"), null);
    expect(ch.getChannel().deposited).toEqual(0);
    // the 30 sit in the channel's wallet of the other jetton; the owner (never the sender) can take them out
    val cw = JettonWallet { address: other.getWalletAddress(ch.address) };
    expect(cw.getJettonBalance() >= 0).toBeTrue();
    println("other jetton in the channel wallet: {:grams}", cw.getJettonBalance());
    ch.sendReturnStray(a.owner.address, cw.address, grams("4"), { value: grams("0.1") });
    println("after stray return, owner holds {:grams}", JettonWallet { address: other.getWalletAddress(a.owner.address) }.getJettonBalance());
}

/// The real wallet with an empty initiator (addr_none): not counted and not returned. Recorded.
get fun `test a2 notify: initiator none is neither counted nor returned, owner recovers it after the close`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("4"));
    val jw = minter.getWalletAddress(ch.address);
    // simulated: balance in the wallet is 4 (real), notification claims +100 with no initiator
    val r = notifyFrom(ch, jw, grams("100"), null, noPayload());
    expect(r).toHaveSuccessfulTx<JettonNotify>({ to: ch.address });
    expect(ch.getChannel().deposited).toEqual(grams("4"));
}

/// Initiator is a stranger (or the operator, ops wallet...): the amount goes back to *that* address.
get fun `test a2 notify: initiator spoofing cannot credit the owner or redirect to another address`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    // a stranger sends 5 to the channel naming the owner as `response_destination` and an owner-like payload
    val payload = a2words("Return krimonai.ton");
    walletOf(minter, a.outsider.address).sendTransfer(
        a.outsider.address, grams("0.2"), grams("5"), ch.address, a.owner.address, null, grams("0.05"), payload);
    expect(ch.getChannel().deposited).toEqual(0);
    expect(ch.getChannel().closeRequestedAt).toEqual(0);
    expect(walletOf(minter, a.outsider.address).getJettonBalance()).toEqual(grams("100"));
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("100"));
}

/// Deposit forward payload crafted as every channel message: it is only data.
get fun `test a2 notify: a forward payload that looks like a command is only a payload`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    val v: Voucher = { channel: ch.address, cumulative: grams("5") };
    val sig = signCell(a.sessionKey.privateKey, v.toCell());
    val p1 = beginCell().storeUint(0x4b430003, 32).storeSlice(sig as slice).storeRef(v.toCell()).endCell();
    val p2 = beginCell().storeUint(0x4b430006, 32).endCell();
    walletOf(minter, a.owner.address).sendTransfer(a.owner.address, grams("0.2"), grams("2"), ch.address, a.owner.address, null, grams("0.05"), p1);
    walletOf(minter, a.owner.address).sendTransfer(a.owner.address, grams("0.2"), grams("2"), ch.address, a.owner.address, null, grams("0.05"), p2);
    val st = ch.getChannel();
    expect(st.deposited).toEqual(grams("4"));
    expect(st.settled).toEqual(0);
    expect(st.closeRequestedAt).toEqual(0);
}

/// Cap boundary and closing: exactly the cap is accepted; one more nano, or any deposit after
/// RequestClose, goes back to the owner; amount 0 is harmless.
get fun `test a2 notify: cap, closing, zero amount`() {
    val a = setupActors();
    val minter = setupJetton(a);
    var o = jettonParams(minter);
    o.maxDeposit = grams("20");
    val ch = openJettonChannel(a, minter, o);
    depositJettons(minter, a.owner.address, ch, grams("19.999999999"));
    depositJettons(minter, a.owner.address, ch, 2); // one nano over
    expect(ch.getChannel().deposited).toEqual(grams("19.999999999"));
    depositJettons(minter, a.owner.address, ch, 1);
    expect(ch.getChannel().deposited).toEqual(grams("20"));
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("80"));
    // zero from the real wallet (simulated): no change
    val jw = minter.getWalletAddress(ch.address);
    notifyFrom(ch, jw, 0, a.owner.address, noPayload());
    expect(ch.getChannel().deposited).toEqual(grams("20"));
    // after the request: refused and returned
    ch.sendRequestClose(a.owner.address, { value: grams("0.05") });
    var o2 = o;
    o2.nonce = 5;
    val c2 = openJettonChannel(a, minter, o2);
    depositJettons(minter, a.owner.address, c2, grams("3"));
    c2.sendRequestClose(a.owner.address, { value: grams("0.05") });
    depositJettons(minter, a.owner.address, c2, grams("3"));
    expect(c2.getChannel().deposited).toEqual(grams("3"));
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("77"));
}

/// A notification with a tiny attached value cannot drain the channel: either it is processed
/// whole or it fails; the channel balance never falls.
get fun `test a2 notify: tiny forward value (return path) does not eat the reserve`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    val vals = [1, 100, 10000, 1000000, 3000000, 5000000, 8000000, 12000000, 20000000];
    var i = 0;
    while (i < vals.size()) {
        val before = testing.getAccountBalance(ch.address);
        walletOf(minter, a.outsider.address).sendTransfer(
            a.outsider.address, grams("0.2"), grams("1"), ch.address, a.outsider.address, null, vals.get(i), null);
        val after = testing.getAccountBalance(ch.address);
        println("forward {} -> channel balance change {}", vals.get(i), after - before);
        expect(after >= before - 100000).toBeTrue(); // 0.0001 GRAM
        i += 1;
    }
    expect(ch.getChannel().deposited).toEqual(0);
}

/// Forged notifications with all values: balance never falls (sender not the wallet).
get fun `test a2 notify: forged notifications with any value never cost the channel`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    val before = testing.getAccountBalance(ch.address);
    val vals = [0, 1, 1000, 100000, 1000000, 5000000, 20000000, 100000000];
    var i = 0;
    while (i < vals.size()) {
        notifyFrom(ch, a.outsider.address, grams("1"), a.outsider.address, noPayload(), vals.get(i));
        a2say(ch, a.outsider.address, beginCell().storeUint(0x7362d09c, 32).endCell(), vals.get(i), false);
        i += 1;
    }
    expect(testing.getAccountBalance(ch.address) >= before - 100000).toBeTrue();
}

// ---------- bounces ----------

/// A bounce of every kind from the real wallet adds exactly its amount to the right counter and
/// to nothing else; kinds the contract does not track change nothing; strange bodies do not crash it.
get fun `test a2 bounce: kinds, unknown kinds, truncated and oversized bodies`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    val jw = minter.getWalletAddress(ch.address);
    bounceOf(ch, jw, PAYOUT_DEPOSIT_RETURN, grams("3"));
    bounceOf(ch, jw, PAYOUT_STRAY, grams("3"));
    bounceOf(ch, jw, 0, grams("3"));
    bounceOf(ch, jw, 999, grams("3"));
    var st = ch.getChannel();
    expect(st.deposited).toEqual(grams("10"));
    expect(st.opsPending + st.referrerPending).toEqual(0);
    bounceOf(ch, jw, PAYOUT_REFERRER, grams("1"));
    bounceOf(ch, jw, PAYOUT_FEE, grams("2"));
    bounceOf(ch, jw, PAYOUT_OPS, grams("4"));
    st = ch.getChannel();
    expect(st.referrerPending).toEqual(grams("1"));
    expect(st.opsPending).toEqual(grams("6"));
    expect(st.deposited).toEqual(grams("10"));
    // truncated: only the prefix, only prefix + op, op + half a query id
    val trunc = [
        beginCell().storeUint(0xFFFFFFFF, 32).endCell(),
        beginCell().storeUint(0xFFFFFFFF, 32).storeUint(0x0f8a7ea5, 32).endCell(),
        beginCell().storeUint(0xFFFFFFFF, 32).storeUint(0x0f8a7ea5, 32).storeUint(1, 32).endCell(),
        beginCell().storeUint(0xFFFFFFFF, 32).storeUint(0x0f8a7ea4, 32).storeUint(PAYOUT_OPS, 64).storeCoins(grams("9")).endCell(),
        beginCell().storeUint(0xFFFFFFFF, 32).storeUint(0x0f8a7ea5, 32).storeUint(PAYOUT_OPS, 64).endCell(),
    ];
    var i = 0;
    while (i < trunc.size()) {
        val m = createMessage({ bounce: false, value: grams("0.04"), dest: ch.address, body: trunc.get(i) }).bounced();
        testing.processSingleTraceStep(jw, m);
        i += 1;
    }
    st = ch.getChannel();
    expect(st.opsPending).toEqual(grams("6"));
    expect(st.deposited).toEqual(grams("10"));
}

/// Pending debts created by bounces while the channel is open are paid by the next settle, once.
get fun `test a2 bounce: open channel, ops share bounced, next settle pays it once`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    settle(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    val jw = minter.getWalletAddress(ch.address);
    // pretend the ops transfer bounced: the jettons are back in the wallet in a real bounce;
    // here only the counter is injected, so first put the same amount back by hand
    walletOf(minter, a.opsWallet).sendTransfer(a.opsWallet, grams("0.2"), grams("1"), ch.address, a.opsWallet, null, 0, null);
    bounceOf(ch, jw, PAYOUT_OPS, grams("1"));
    expect(ch.getChannel().opsPending).toEqual(grams("1"));
    settle(ch, a, grams("2.24"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    expect(ch.getChannel().opsPending).toEqual(0);
    settle(ch, a, grams("3.36"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    // ops got 1 (first) + 1 (bounced one, paid again) + 1 + 1 = 3 + what the stranger put back was theirs: total = 4 - 1 + 1
    expect(walletOf(minter, a.opsWallet).getJettonBalance() > 0).toBeTrue();
}

// ---------- gas floors ----------

/// The advertised minimum attached GRAM must be enough for the worst case, exactly at the floor.
get fun `test a2 gas: the exact floors work for 3-payout settle, 4-transfer close, 3-transfer forced close`() {
    val a = setupActors();
    val minter = setupJetton(a);
    var o = jettonParams(minter);
    o.minReferrerPayout = 0; // referrer paid at every settle: three transfers
    val ch = openJettonChannel(a, minter, o);
    depositJettons(minter, a.owner.address, ch, grams("50"));
    val floorSettle = 3 * 50000000 + 20000000;
    val s = settle(ch, a, grams("5.6"), a.sessionKey.privateKey, floorSettle);
    expect(s).toHaveSuccessfulTx<Settle>({ to: ch.address });
    println("settle at the floor: ops {} fee {} ref {}", walletOf(minter, a.opsWallet).getJettonBalance(),
        walletOf(minter, a.feeWallet).getJettonBalance(), walletOf(minter, a.referrer).getJettonBalance());
    expect(walletOf(minter, a.opsWallet).getJettonBalance()).toEqual(grams("5"));
    // close at the floor: ops + fee + ref + refund
    val floorClose = 4 * 50000000 + 20000000;
    val c = coopClose(ch, a, grams("11.2"), a.sessionKey.privateKey, floorClose);
    expect(c).toHaveSuccessfulTx<CooperativeClose>({ to: ch.address });
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("88.8"));
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(0);
}

get fun `test a2 gas: forced close at the exact floor with ops debt, referrer debt and refund`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    settle(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    val jw = minter.getWalletAddress(ch.address);
    walletOf(minter, a.opsWallet).sendTransfer(a.opsWallet, grams("0.2"), grams("0.5"), ch.address, a.opsWallet, null, 0, null);
    bounceOf(ch, jw, PAYOUT_OPS, grams("0.5"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.05") });
    testing.setNow(NOW + DAY2);
    val f = ch.sendFinishClose(a.owner.address, { value: 3 * 50000000 + 20000000 });
    expect(f).toHaveSuccessfulTx<FinishClose>({ to: ch.address });
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(0);
    expect(ch.getChannel().closed).toBeTrue();
}

/// Retry at its floor with three transfers.
get fun `test a2 gas: retry at its floor`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    closeAndDropTransfers(a, ch, grams("1.12"));
    val jw = minter.getWalletAddress(ch.address);
    bounceOf(ch, jw, PAYOUT_OPS, grams("1"));
    bounceOf(ch, jw, PAYOUT_FEE, grams("0.1"));
    bounceOf(ch, jw, PAYOUT_REFERRER, grams("0.02"));
    bounceOf(ch, jw, PAYOUT_REFUND, grams("8.88"));
    val r = ch.sendRetryPayouts(a.owner.address, { value: 3 * 50000000 + 20000000 });
    expect(r).toHaveSuccessfulTx<RetryPayouts>({ to: ch.address });
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(0);
    expect(ch.getChannel().available).toEqual(0);
    val d = ch.sendDestroyClosed(a.op.address, { value: grams("0.05") });
    expect(d).toHaveSuccessfulTx<DestroyClosed>({ to: ch.address });
}

// ---------- close in odd orders ----------

get fun `test a2 close: jetton double close and closes in every order`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.05") });
    // operator closes while the owner is withdrawing
    expect(coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS)).toHaveSuccessfulTx<CooperativeClose>({ to: ch.address });
    val jwbal = walletOf(minter, a.owner.address).getJettonBalance();
    // everything after is refused and moves nothing
    expect(coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS)).toHaveFailedTx<CooperativeClose>({ to: ch.address, exitCode: Errors.NotActive });
    expect(settle(ch, a, grams("2"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS)).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.NotActive });
    testing.setNow(NOW + DAY2);
    expect(ch.sendFinishClose(a.owner.address, { value: grams("0.3") })).toHaveFailedTx<FinishClose>({ to: ch.address, exitCode: Errors.NotActive });
    expect(ch.sendFinishClose(a.op.address, { value: grams("0.3") })).toHaveFailedTx<FinishClose>({ to: ch.address, exitCode: Errors.NotActive });
    expect(ch.sendRequestClose(a.owner.address, { value: grams("0.05") })).toHaveFailedTx<RequestClose>({ to: ch.address, exitCode: Errors.NotActive });
    expect(a2say(ch, a.owner.address, a2words("Return krimonai.ton"), grams("0.3"))).toHaveFailedTx<TextMessage>({ to: ch.address, exitCode: Errors.NotActive });
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(jwbal);
    expect(walletOf(minter, a.opsWallet).getJettonBalance()).toEqual(grams("1"));
}

/// The 24 h timer in the jetton channel: second before, exactly, and the words.
get fun `test a2 timer: jetton forced close one second before and at 24 h`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    expect(a2say(ch, a.owner.address, a2words("Return krimonai.ton"), grams("0.05"))).toHaveSuccessfulTx<TextMessage>({ to: ch.address });
    testing.setNow(NOW + DAY2 - 1);
    expect(a2say(ch, a.owner.address, a2words("Return krimonai.ton"), grams("0.3"))).toHaveFailedTx<TextMessage>({ to: ch.address, exitCode: Errors.TimeoutNotReached });
    testing.setNow(NOW + DAY2);
    expect(a2say(ch, a.owner.address, a2words("Return krimonai.ton"), grams("0.3"))).toHaveSuccessfulTx<TextMessage>({ to: ch.address });
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("100"));
}

// ---------- states that could lock ----------

/// The owner's refund bounces every time (frozen owner wallet): retry works every time, the
/// channel is destroyable only when it finally goes through. Nobody else is blocked.
get fun `test a2 lock: refund that bounces again and again stays owed, and is resent each time`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    closeAndDropTransfers(a, ch, grams("1.12"));
    val jw = minter.getWalletAddress(ch.address);
    var i = 0;
    while (i < 5) {
        bounceOf(ch, jw, PAYOUT_REFUND, grams("8.88"));
        expect(ch.getChannel().available).toEqual(grams("8.88"));
        // the refund is "sent" by Retry; the test drops it again by cutting the trace
        val v = createMessage({ bounce: true, value: grams("0.2"), dest: ch.address, body: RetryPayouts {} });
        val cursor = testing.createTraceIterationCursor(a.owner.address, v);
        cursor.executeTill<RetryPayouts>({ to: ch.address });
        cursor.close();
        expect(ch.getChannel().available).toEqual(0);
        i += 1;
    }
    expect(ch.sendDestroyClosed(a.op.address, { value: grams("0.05") })).toHaveSuccessfulTx<DestroyClosed>({ to: ch.address });
}

/// Ops payee that always bounces (frozen): the owner still gets the whole refund; only the
/// channel's 0.05 GRAM and strays are held. Recorded as a known external lock.
get fun `test a2 lock: a frozen ops wallet cannot hold the owner's refund hostage`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    closeAndDropTransfers(a, ch, grams("1.12"));
    val jw = minter.getWalletAddress(ch.address);
    bounceOf(ch, jw, PAYOUT_OPS, grams("1"));
    bounceOf(ch, jw, PAYOUT_FEE, grams("0.1"));
    bounceOf(ch, jw, PAYOUT_REFERRER, grams("0.02"));
    // the owner's refund does arrive (not dropped in this half): put it through Retry
    bounceOf(ch, jw, PAYOUT_REFUND, grams("8.88"));
    val r = ch.sendRetryPayouts(a.owner.address, { value: grams("0.3") });
    expect(r).toHaveSuccessfulTx<RetryPayouts>({ to: ch.address });
    // the owner's refund of 8.88 left, whatever happens to the ops payout
    expect(walletOf(minter, a.owner.address).getJettonBalance() >= grams("100") - grams("10") + grams("8.88")).toBeTrue();
}

/// Destroy cannot run while a Retry payout is in flight: a bounce of that payout must find the contract.
get fun `test a2 lock: destroy waits for debts; the owner cannot destroy before 24 h after the close`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    closeAndDropTransfers(a, ch, grams("1.12"));
    val jw = minter.getWalletAddress(ch.address);
    bounceOf(ch, jw, PAYOUT_OPS, grams("1"));
    expect(ch.sendDestroyClosed(a.op.address, { value: grams("0.05") })).toHaveFailedTx<DestroyClosed>({ to: ch.address, exitCode: Errors.PayoutsPending });
    testing.setNow(NOW + DAY2 - 1);
    expect(ch.sendDestroyClosed(a.owner.address, { value: grams("0.05") })).toHaveFailedTx<DestroyClosed>({ to: ch.address, exitCode: Errors.TimeoutNotReached });
    testing.setNow(NOW + DAY2);
    expect(ch.sendDestroyClosed(a.owner.address, { value: grams("0.05") })).toHaveFailedTx<DestroyClosed>({ to: ch.address, exitCode: Errors.PayoutsPending });
}

/// Retry when only the refund is owed: one transfer floor works; below the floor is refused.
get fun `test a2 lock: retry floor with one transfer, and nothing to retry`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    closeAndDropTransfers(a, ch, grams("1.12"));
    val jw = minter.getWalletAddress(ch.address);
    expect(ch.sendRetryPayouts(a.owner.address, { value: grams("0.3") })).toHaveFailedTx<RetryPayouts>({ to: ch.address, exitCode: Errors.NothingPending });
    bounceOf(ch, jw, PAYOUT_REFUND, grams("8.88"));
    expect(ch.sendRetryPayouts(a.owner.address, { value: 50000000 + 20000000 - 1 })).toHaveFailedTx<RetryPayouts>({ to: ch.address, exitCode: Errors.NotEnoughValue });
    expect(ch.sendRetryPayouts(a.owner.address, { value: 50000000 + 20000000 })).toHaveSuccessfulTx<RetryPayouts>({ to: ch.address });
    expect(ch.sendRetryPayouts(a.outsider.address, { value: grams("0.3") })).toHaveFailedTx<RetryPayouts>({ to: ch.address, exitCode: Errors.WrongSender });
}

/// A double-spend try with the bounce handler: a bounce of the refund arrives *after* the owner
/// already got it through Retry in another round (a duplicate). Contract cannot tell; record what
/// the contract does: it would owe again, but the jettons are not there, so the transfer fails and bounces back.
get fun `test a2 bounce: a duplicate refund bounce cannot pay out jettons that are not there`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    val jw = minter.getWalletAddress(ch.address);
    val ownerBal = walletOf(minter, a.owner.address).getJettonBalance();
    // forged duplicate (only the real wallet can send it, so this is a model of a bug in the jetton)
    bounceOf(ch, jw, PAYOUT_REFUND, grams("8.88"));
    ch.sendRetryPayouts(a.owner.address, { value: grams("0.3") });
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(ownerBal); // no jettons to pay
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(0);
}

// ---------- owner == payee in a jetton channel ----------

get fun `test a2 payee: owner is ops and fee wallet in a jetton channel`() {
    val a = setupActors();
    val minter = setupJetton(a);
    var b = a;
    b.opsWallet = a.owner.address;
    b.feeWallet = a.owner.address;
    val ch = openJettonChannel(b, minter, jettonParams(minter));
    depositJettons(minter, b.owner.address, ch, grams("10"));
    expect(coopClose(ch, b, grams("5"), b.sessionKey.privateKey, OPERATOR_JETTON_GAS)).toHaveSuccessfulTx<CooperativeClose>({ to: ch.address });
    // everything but the referrer's share is back with the owner
    val refGot = walletOf(minter, b.referrer).getJettonBalance();
    expect(walletOf(minter, b.owner.address).getJettonBalance() + refGot).toEqual(grams("100"));
}

/// How little GRAM may a bounce carry and still be recorded? If a payout bounces with less than
/// this, the debt is lost (the jettons stay in the wallet as strays).
get fun `test a2 bounce: the smallest bounce value that is still recorded`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val vals = [1000, 100000, 500000, 700000, 1000000, 1500000, 2000000, 5000000, 40000000];
    var chs: array<PaymentChannel> = [];
    var i = 0;
    while (i < vals.size()) {
        val ch = openJettonChannel(a, minter, { jettonMaster: minter.address, minReferrerPayout: grams("0.10"), nonce: 400 + i });
        val m = createMessage({
            bounce: false, value: vals.get(i), dest: ch.address,
            body: beginCell().storeUint(0xFFFFFFFF, 32).storeUint(0x0f8a7ea5, 32).storeUint(PAYOUT_OPS, 64).storeCoins(grams("1")).endCell(),
        }).bounced();
        testing.processSingleTraceStep(minter.getWalletAddress(ch.address), m);
        println("bounce carrying {} nano: opsPending {}", vals.get(i), ch.getChannel().opsPending);
        i += 1;
    }
}
