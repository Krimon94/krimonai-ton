import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "utils"

get fun `test coop close: last delta paid, rest refunded, contract destroyed`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    settle(
        ch,
        a,
        grams("0.56"),
        a.sessionKey.privateKey,
    );                                                     // referrer 0.01 pending (below threshold)

    val res = coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(res).toHaveSuccessfulTx<CooperativeClose>({ from: a.op.address, to: ch.address });
    expect(res).toHaveTx({ from: ch.address, to: a.opsWallet, value: grams("0.5") });
    expect(res).toHaveTx({ from: ch.address, to: a.feeWallet, value: grams("0.05") });
    // at close the referrer gets everything pending, whatever the size
    expect(res).toHaveTx({ from: ch.address, to: a.referrer, value: grams("0.02") });
    // refund: unsettled 8.88 + reserve + operator gas leftovers
    expect(res).toHaveTx({
        from: ch.address,
        to: a.owner.address,
        value: fun(v: coins): bool {
            return v >= grams("8.88") && v <= grams("8.88") + RESERVE + grams("0.05");
        },
    });
    expect(testing.isDeployed(ch.address)).toBeFalse();
}

get fun `test coop close: nothing new to pay`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    val res = coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(res).toHaveSuccessfulTx<CooperativeClose>({ to: ch.address });
    expect(res).toNotHaveTx({ from: ch.address, to: a.opsWallet });
    expect(testing.isDeployed(ch.address)).toBeFalse();
}

get fun `test coop close: settle voucher cannot close`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val v: Voucher = { channel: ch.address, cumulative: grams("1") };
    val fv: FinalVoucher = { channel: ch.address, cumulative: grams("1") };
    val res = ch.sendCooperativeClose(
        a.op.address,
        signCell(a.sessionKey.privateKey, v.toCell()),
        fv,
        { value: grams("0.05") },
    );
    expect(
        res,
    ).toHaveFailedTx<CooperativeClose>({ to: ch.address, exitCode: Errors.BadSessionSignature });
}

get fun `test coop close: below settled rejected`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    settle(ch, a, grams("2"), a.sessionKey.privateKey);
    val res = coopClose(ch, a, grams("1"), a.sessionKey.privateKey);
    expect(
        res,
    ).toHaveFailedTx<CooperativeClose>({ to: ch.address, exitCode: Errors.NotAboveSettled });
}

get fun `test forced close: owner waits for the timeout`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.05") });
    expect(ch.getChannel().closeRequestedAt).toEqual(NOW);

    testing.setNow(NOW + 86399);
    val early = ch.sendFinishClose(a.owner.address, { value: grams("0.05") });
    expect(
        early,
    ).toHaveFailedTx<FinishClose>({ to: ch.address, exitCode: Errors.TimeoutNotReached });

    testing.setNow(NOW + 86400);
    val res = ch.sendFinishClose(a.owner.address, { value: grams("0.05") });
    expect(res).toHaveSuccessfulTx<FinishClose>({ to: ch.address });
    expect(res).toHaveTx({
        from: ch.address,
        to: a.owner.address,
        value: fun(v: coins): bool {
            return v >= grams("10");
        },
    });
    expect(testing.isDeployed(ch.address)).toBeFalse();
}

get fun `test forced close: operator settles during the timer, then finishes early`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.05") });

    val s = settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(s).toHaveSuccessfulTx<Settle>({ to: ch.address });

    val res = ch.sendFinishClose(a.op.address, { value: grams("0.05") });
    expect(res).toHaveSuccessfulTx<FinishClose>({ to: ch.address });
    expect(res).toHaveTx({
        from: ch.address,
        to: a.owner.address,
        value: fun(v: coins): bool {
            return v >= grams("8.88");
        },
    });
    expect(testing.isDeployed(ch.address)).toBeFalse();
}

get fun `test forced close: finish without request rejected`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("1"));
    val res = ch.sendFinishClose(a.op.address, { value: grams("0.05") });
    expect(res).toHaveFailedTx<FinishClose>({ to: ch.address, exitCode: Errors.NotClosing });
}

get fun `test forced close: outsider cannot finish`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("1"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.05") });
    testing.setNow(NOW + 100000);
    val res = ch.sendFinishClose(a.outsider.address, { value: grams("0.05") });
    expect(res).toHaveFailedTx<FinishClose>({ to: ch.address, exitCode: Errors.WrongSender });
}

get fun `test forced close: only owner requests, only once`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("1"));
    val r1 = ch.sendRequestClose(a.op.address, { value: grams("0.05") });
    expect(r1).toHaveFailedTx<RequestClose>({ to: ch.address, exitCode: Errors.WrongSender });
    ch.sendRequestClose(a.owner.address, { value: grams("0.05") });
    val r2 = ch.sendRequestClose(a.owner.address, { value: grams("0.05") });
    expect(r2).toHaveFailedTx<RequestClose>({ to: ch.address, exitCode: Errors.Closing });
}
