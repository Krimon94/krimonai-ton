import "@acton/crypto"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "utils"

get fun `test activate: deploy and activate in one message`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val st = ch.getChannel();
    expect(st.active).toBeTrue();
    expect(st.deposited).toEqual(grams("10"));
    expect(st.settled).toEqual(0);
    expect(st.owner).toEqual(a.owner.address);
    expect(st.sessionKey).toEqual(a.sessionKey.publicKey);
}

get fun `test activate: wrong operator signature`() {
    val a = setupActors();
    val ch = channelFor(a);
    val wrongKey = crypto.seedToKeyPair(0xdead);
    val res = deployAndActivate(
        ch,
        a.owner.address,
        grams("1"),
        goodPayload(ch),
        wrongKey.privateKey,
    );
    expect(res).toHaveFailedTx({ to: ch.address, exitCode: Errors.BadOperatorSignature });
}

get fun `test activate: expired payload`() {
    val a = setupActors();
    val ch = channelFor(a);
    var p = goodPayload(ch);
    p.validUntil = NOW - 1;
    val res = deployAndActivate(ch, a.owner.address, grams("1"), p, a.operatorKey.privateKey);
    expect(res).toHaveFailedTx({ to: ch.address, exitCode: Errors.ActivationExpired });
}

get fun `test activate: payload signed for another channel`() {
    val a = setupActors();
    val ch = channelFor(a);
    var p = goodPayload(ch);
    p.channel = randomAddress("other-channel");
    val res = deployAndActivate(ch, a.owner.address, grams("1"), p, a.operatorKey.privateKey);
    expect(res).toHaveFailedTx({ to: ch.address, exitCode: Errors.WrongChannel });
}

get fun `test activate: second activation rejected`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("1"));
    val res = deployAndActivate(
        ch,
        a.owner.address,
        grams("1"),
        goodPayload(ch),
        a.operatorKey.privateKey,
    );
    expect(res).toHaveFailedTx({ to: ch.address, exitCode: Errors.NotActive });
}

get fun `test activate: first deposit above cap`() {
    val a = setupActors();
    val ch = channelFor(a, { maxDeposit: grams("5") });
    val res = deployAndActivate(
        ch,
        a.owner.address,
        grams("6"),
        goodPayload(ch),
        a.operatorKey.privateKey,
    );
    expect(res).toHaveFailedTx({ to: ch.address, exitCode: Errors.DepositCap });
}

get fun `test activate: referrer share above fee`() {
    val a = setupActors();
    val ch = channelFor(a, { feeBps: 100, referrerBps: 200 });
    val res = deployAndActivate(
        ch,
        a.owner.address,
        grams("1"),
        goodPayload(ch),
        a.operatorKey.privateKey,
    );
    expect(res).toHaveFailedTx({ to: ch.address, exitCode: Errors.BadParams });
}

get fun `test activate: value below storage reserve`() {
    val a = setupActors();
    val ch = channelFor(a);
    val res = deployAndActivate(
        ch,
        a.owner.address,
        RESERVE - 1,
        goodPayload(ch),
        a.operatorKey.privateKey,
    );
    expect(res).toHaveFailedTx({ to: ch.address, exitCode: Errors.NotEnoughValue });
}

get fun `test activate: different nonce gives a different address`() {
    val a = setupActors();
    val ch1 = channelFor(a, { nonce: 1 });
    val ch2 = channelFor(a, { nonce: 2 });
    expect(ch1.address == ch2.address).toBeFalse();
}

get fun `test top up: owner adds GRAM`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val res = ch.sendTopUp(a.owner.address, { value: grams("5") });
    expect(res).toHaveSuccessfulTx<TopUp>({ to: ch.address });
    expect(ch.getChannel().deposited).toEqual(grams("14.995"));
}

get fun `test top up: above cap bounces`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"), { maxDeposit: grams("12") });
    val res = ch.sendTopUp(a.owner.address, { value: grams("5"), bounce: true });
    expect(res).toHaveFailedTx<TopUp>({ to: ch.address, exitCode: Errors.DepositCap });
    expect(res).toHaveTx({ from: ch.address, to: a.owner.address, bounced: true });
    expect(ch.getChannel().deposited).toEqual(grams("10"));
}

get fun `test top up: non-owner rejected`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val res = ch.sendTopUp(a.outsider.address, { value: grams("1") });
    expect(res).toHaveFailedTx<TopUp>({ to: ch.address, exitCode: Errors.WrongSender });
}

get fun `test top up: rejected while closing`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    ch.sendRequestClose(a.owner.address, { value: grams("0.05") });
    val res = ch.sendTopUp(a.owner.address, { value: grams("1") });
    expect(res).toHaveFailedTx<TopUp>({ to: ch.address, exitCode: Errors.Closing });
}

get fun `test unknown message and plain transfer rejected`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("1"));
    val res = ch.sendAny(
        a.outsider.address,
        beginCell().storeUint(0x12345678, 32).endCell(),
        { value: grams("0.1") },
    );
    expect(res).toHaveFailedTx({ to: ch.address, exitCode: Errors.UnknownOpcode });
    val plain = net.send(
        a.outsider.address,
        createMessage({ bounce: true, value: grams("1"), dest: ch.address }),
    );
    expect(plain).toHaveFailedTx({ to: ch.address, exitCode: Errors.UnknownOpcode });
}
