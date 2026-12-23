// Jetton channel after close: CLOSED state, bounced payouts, retry, destroy (contracts-spec 11).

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

/// Open a jetton channel with 10 jettons and close it cooperatively at `cumulative`.
fun closedChannel(a: Actors, minter: JettonMinter, cumulative: coins): PaymentChannel {
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    val res = coopClose(ch, a, cumulative, a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    expect(res).toHaveSuccessfulTx<CooperativeClose>({ to: ch.address });
    return ch;
}

get fun `test closed: jetton close keeps the contract, returns operator GRAM`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    val res = coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    expect(res).toHaveSuccessfulTx<CooperativeClose>({ to: ch.address });
    // unused operator GRAM comes back to the operator
    expect(res).toHaveTx({
        from: ch.address,
        to: a.op.address,
        value: fun(v: coins): bool {
            return v > grams("0.05");
        },
    });

    val st = ch.getChannel();
    expect(st.closed).toBeTrue();
    expect(st.active).toBeFalse();
    expect(st.closeRequestedAt).toEqual(NOW);
    expect(st.available).toEqual(0);
    expect(testing.isDeployed(ch.address)).toBeTrue();
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("98.88"));
    // the storage reserve stays on the channel
    expect(testing.getAccountBalance(ch.address) >= RESERVE - grams("0.01")).toBeTrue();
}

get fun `test closed: no settle, close, activate or deposit after close`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = closedChannel(a, minter, grams("1.12"));

    val s = settle(ch, a, grams("2"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    expect(s).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.NotActive });
    val c = coopClose(ch, a, grams("2"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    expect(c).toHaveFailedTx<CooperativeClose>({ to: ch.address, exitCode: Errors.NotActive });
    val r = ch.sendRequestClose(a.owner.address, { value: grams("0.05") });
    expect(r).toHaveFailedTx<RequestClose>({ to: ch.address, exitCode: Errors.NotActive });

    val payload = goodPayload(ch, minter.getWalletAddress(ch.address));
    val act = ch.sendActivate(
        a.owner.address,
        signCell(a.operatorKey.privateKey, payload.toCell()),
        payload,
        { value: grams("0.1") },
    );
    expect(act).toHaveFailedTx<Activate>({ to: ch.address, exitCode: Errors.NotActive });

    // a deposit after close is sent back
    depositJettons(minter, a.owner.address, ch, grams("5"));
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("98.88"));
    expect(ch.getChannel().available).toEqual(0);
}

get fun `test closed: bounced refund is owed, owner retries, gateway destroys`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    closeAndDropTransfers(a, ch, 0);
    expect(ch.getChannel().closed).toBeTrue();
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(grams("10"));

    val jw = minter.getWalletAddress(ch.address);
    val b = bounceOf(ch, jw, PAYOUT_REFUND, grams("10"));
    expect(ch.getChannel().available).toEqual(grams("10"));

    // nothing can be destroyed while the refund is owed
    val early = ch.sendDestroyClosed(a.op.address, { value: grams("0.05") });
    expect(
        early,
    ).toHaveFailedTx<DestroyClosed>({ to: ch.address, exitCode: Errors.PayoutsPending });

    val retry = ch.sendRetryPayouts(a.owner.address, { value: grams("0.1") });
    expect(retry).toHaveSuccessfulTx<RetryPayouts>({ to: ch.address });
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("100"));
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(0);
    expect(ch.getChannel().available).toEqual(0);

    val res = ch.sendDestroyClosed(a.op.address, { value: grams("0.05") });
    expect(res).toHaveSuccessfulTx<DestroyClosed>({ to: ch.address });
    // the GRAM reserve goes to the owner
    expect(res).toHaveTx({
        from: ch.address,
        to: a.owner.address,
        value: fun(v: coins): bool {
            return v >= RESERVE - grams("0.01");
        },
    });
    expect(testing.isDeployed(ch.address)).toBeFalse();
}

get fun `test closed: bounced ops payout is owed, operator retries`() {
    val a = setupActors();
    val minter = setupJetton(a);
    var o = jettonParams(minter);
    o.withReferrer = false;
    o.referrerBps = 0;
    val ch = openJettonChannel(a, minter, o);
    depositJettons(minter, a.owner.address, ch, grams("10"));
    closeAndDropTransfers(a, ch, grams("1.12"));

    val jw = minter.getWalletAddress(ch.address);
    bounceOf(ch, jw, PAYOUT_OPS, grams("1"));
    bounceOf(ch, jw, PAYOUT_FEE, grams("0.12"));
    bounceOf(ch, jw, PAYOUT_REFUND, grams("8.88"));
    val st = ch.getChannel();
    expect(st.opsPending).toEqual(grams("1.12"));
    expect(st.available).toEqual(grams("8.88"));

    val retry = ch.sendRetryPayouts(a.op.address, { value: grams("0.2") });
    expect(retry).toHaveSuccessfulTx<RetryPayouts>({ to: ch.address });
    // bounced fee share is paid to the ops wallet together with ops (opsPending)
    expect(walletOf(minter, a.opsWallet).getJettonBalance()).toEqual(grams("1.12"));
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("98.88"));
    expect(ch.getChannel().opsPending).toEqual(0);
    expect(ch.getChannel().available).toEqual(0);
}

get fun `test closed: forged bounce from a stranger is ignored`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = closedChannel(a, minter, grams("1.12"));
    bounceOf(ch, a.outsider.address, PAYOUT_REFUND, grams("50"));
    expect(ch.getChannel().available).toEqual(0);
    val res = ch.sendDestroyClosed(a.op.address, { value: grams("0.05") });
    expect(res).toHaveSuccessfulTx<DestroyClosed>({ to: ch.address });
}

get fun `test closed: retry checks sender, state, debt and gas`() {
    val a = setupActors();
    val minter = setupJetton(a);
    var o = jettonParams(minter);
    o.nonce = 1; // a second channel of the same owner
    val open = openJettonChannel(a, minter, o);
    val r0 = open.sendRetryPayouts(a.owner.address, { value: grams("0.1") });
    expect(r0).toHaveFailedTx<RetryPayouts>({ to: open.address, exitCode: Errors.NotClosed });

    val ch = closedChannel(a, minter, grams("1.12"));
    val r1 = ch.sendRetryPayouts(a.outsider.address, { value: grams("0.1") });
    expect(r1).toHaveFailedTx<RetryPayouts>({ to: ch.address, exitCode: Errors.WrongSender });
    val r2 = ch.sendRetryPayouts(a.owner.address, { value: grams("0.1") });
    expect(r2).toHaveFailedTx<RetryPayouts>({ to: ch.address, exitCode: Errors.NothingPending });

    val jw = minter.getWalletAddress(ch.address);
    bounceOf(ch, jw, PAYOUT_REFUND, grams("1"));
    val r3 = ch.sendRetryPayouts(a.owner.address, { value: grams("0.05") });
    expect(r3).toHaveFailedTx<RetryPayouts>({ to: ch.address, exitCode: Errors.NotEnoughValue });
}

get fun `test closed: owner may destroy only after the timeout, outsider never`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = closedChannel(a, minter, grams("1.12"));

    val o1 = ch.sendDestroyClosed(a.outsider.address, { value: grams("0.05") });
    expect(o1).toHaveFailedTx<DestroyClosed>({ to: ch.address, exitCode: Errors.WrongSender });
    val early = ch.sendDestroyClosed(a.owner.address, { value: grams("0.05") });
    expect(
        early,
    ).toHaveFailedTx<DestroyClosed>({ to: ch.address, exitCode: Errors.TimeoutNotReached });

    testing.setNow(NOW + 86400);
    val res = ch.sendDestroyClosed(a.owner.address, { value: grams("0.05") });
    expect(res).toHaveSuccessfulTx<DestroyClosed>({ to: ch.address });
    expect(testing.isDeployed(ch.address)).toBeFalse();
}

get fun `test closed: GRAM channels have no CLOSED state`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("1"));
    val d = ch.sendDestroyClosed(a.op.address, { value: grams("0.05") });
    expect(d).toHaveFailedTx<DestroyClosed>({ to: ch.address, exitCode: Errors.NotClosed });
    coopClose(ch, a, grams("0.5"), a.sessionKey.privateKey);
    expect(testing.isDeployed(ch.address)).toBeFalse();
}
