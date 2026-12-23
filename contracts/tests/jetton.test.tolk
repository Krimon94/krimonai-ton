// USDT-style channels, emulated with the standard test jetton (contracts/testjetton).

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

get fun `test jetton: deposit by transfer notification`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    val res = depositJettons(minter, a.owner.address, ch, grams("10"));
    expect(res).toHaveSuccessfulTx<JettonNotify>({ to: ch.address });

    val st = ch.getChannel();
    expect(st.deposited).toEqual(grams("10"));
    expect(st.jettonWallet!).toEqual(minter.getWalletAddress(ch.address));
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(grams("10"));
}

get fun `test jetton: forged notification rejected`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    val res = ch.sendJettonNotify(
        a.outsider.address,
        0,
        grams("50"),
        a.owner.address,
        beginCell().storeUint(0, 1).endCell().beginParse(),
        { value: grams("0.1") },
    );
    expect(res).toHaveFailedTx<JettonNotify>({ to: ch.address, exitCode: Errors.WrongSender });
    expect(ch.getChannel().deposited).toEqual(0);
}

get fun `test jetton: deposit from a stranger is sent back`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.outsider.address, ch, grams("5"));
    expect(ch.getChannel().deposited).toEqual(0);
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(0);
    expect(walletOf(minter, a.outsider.address).getJettonBalance()).toEqual(grams("100"));
}

get fun `test jetton: deposit above cap is sent back`() {
    val a = setupActors();
    val minter = setupJetton(a);
    var o = jettonParams(minter);
    o.maxDeposit = grams("20");
    val ch = openJettonChannel(a, minter, o);
    depositJettons(minter, a.owner.address, ch, grams("15"));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    expect(ch.getChannel().deposited).toEqual(grams("15"));
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("85"));
}

get fun `test jetton: GRAM top up refused`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    val res = ch.sendTopUp(a.owner.address, { value: grams("1") });
    expect(res).toHaveFailedTx<TopUp>({ to: ch.address, exitCode: Errors.WrongAsset });
}

get fun `test jetton: settle pays shares as jetton transfers`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));

    val res = settle(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    expect(res).toHaveSuccessfulTx<Settle>({ to: ch.address });
    expect(walletOf(minter, a.opsWallet).getJettonBalance()).toEqual(grams("1"));
    expect(walletOf(minter, a.feeWallet).getJettonBalance()).toEqual(grams("0.10"));
    // referrer share 0.02 is below the 0.10 jetton threshold: waits
    expect(walletOf(minter, a.referrer).getJettonBalance()).toEqual(0);
    expect(ch.getChannel().referrerPending).toEqual(grams("0.02"));
    // the channel still holds the unsettled 8.88 plus the pending referrer share
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(grams("8.90"));
}

get fun `test jetton: settle without enough GRAM for gas rejected`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    val res = settle(ch, a, grams("1.12"), a.sessionKey.privateKey, grams("0.1"));
    expect(res).toHaveFailedTx<Settle>({ to: ch.address, exitCode: Errors.NotEnoughValue });
}

get fun `test jetton: cooperative close refunds jettons and pays pending referrer`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    settle(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);

    val res = coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    expect(res).toHaveSuccessfulTx<CooperativeClose>({ to: ch.address });
    expect(walletOf(minter, a.referrer).getJettonBalance()).toEqual(grams("0.02"));
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(
        grams("90") + grams("8.88"),
    );
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(0);
    // jetton channel stays as CLOSED until the gateway destroys it (closed.test.tolk)
    expect(testing.isDeployed(ch.address)).toBeTrue();
    expect(ch.getChannel().closed).toBeTrue();
}

get fun `test jetton: forced close refunds jettons after timeout`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.05") });
    testing.setNow(NOW + 86400);
    val res = ch.sendFinishClose(a.owner.address, { value: grams("0.3") });
    expect(res).toHaveSuccessfulTx<FinishClose>({ to: ch.address });
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("100"));
}

get fun `test jetton: fee-exempt jetton channel`() {
    val a = setupActors();
    val minter = setupJetton(a);
    var o = jettonParams(minter);
    o.feeBps = 0;
    o.referrerBps = 0;
    o.withReferrer = false;
    val ch = openJettonChannel(a, minter, o);
    depositJettons(minter, a.owner.address, ch, grams("10"));
    settle(ch, a, grams("1"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    expect(walletOf(minter, a.opsWallet).getJettonBalance()).toEqual(grams("1"));
    expect(walletOf(minter, a.feeWallet).getJettonBalance()).toEqual(0);
}
