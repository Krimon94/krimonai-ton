// The rules of contracts-spec 8.2: 24 hours and 12% at the most, return by words, stray jettons.
// Each rule: allowed, refused, attacked.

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

const DAY = 86400

fun tryOpen(a: Actors, o: ParamOptions): (PaymentChannel, SendResultList) {
    val ch = channelFor(a, o);
    val res = deployAndActivate(
        ch,
        a.owner.address,
        grams("1"),
        goodPayload(ch),
        a.operatorKey.privateKey,
    );
    return (ch, res);
}

fun words(text: string): cell {
    return beginCell().storeUint(0, 32).storeSlice(text.beginParse()).endCell();
}

fun say(
    ch: PaymentChannel,
    from: address,
    body: cell,
    value: coins = 20000000,
    bounce: bool = true,
): SendResultList {
    return net.send(from, createMessage({ bounce, value, dest: ch.address, body }));
}

fun returnWords(): cell {
    return words("Return krimonai.ton");
}

/// A second jetton, nothing to do with the channel.
fun setupOther(a: Actors): JettonMinter {
    val admin = testing.treasury("other-admin");
    val minter = JettonMinter.fromStorage({
        totalSupply: 0,
        adminAddress: admin.address,
        metadata: beginCell().storeUint(7, 8).endCell(),
        nextAdminAddress: null,
    });
    minter.sendDeploy(admin.address, { value: grams("1") });
    minter.sendMint(admin.address, a.outsider.address, grams("100"), grams("0.05"), grams("0.3"));
    return minter;
}

/// Amounts stay below 4.29: Acton puts the body into the message cell itself, and one byte more
/// does not fit (1024 bits of 1023). A real network moves such a body into a cell of its own.
fun ret(
    ch: PaymentChannel,
    from: address,
    wallet: address,
    amount: coins,
    value: coins = 100000000,
): SendResultList {
    return ch.sendReturnStray(from, wallet, amount, { value });
}

/// USDT that arrived without a notification: the channel never hears of it.
fun depositSilently(minter: JettonMinter, from: address, ch: PaymentChannel, amount: coins) {
    walletOf(minter, from).sendTransfer(
        from,
        grams("0.2"),
        amount,
        ch.address,
        from,
        null,
        0,
        null,
    );
}

// ---------- 1 and 2: 24 hours, 12% ----------

get fun `test rules: 24 hours is the longest wait`() {
    val a = setupActors();
    val (ok, r1) = tryOpen(a, { closeTimeout: DAY, nonce: 1 });
    expect(r1).toHaveSuccessfulDeploy({ to: ok.address });
    val (short, r2) = tryOpen(a, { closeTimeout: 300, nonce: 2 });
    expect(r2).toHaveSuccessfulDeploy({ to: short.address });
    val (bad, r3) = tryOpen(a, { closeTimeout: DAY + 1, nonce: 3 });
    expect(r3).toHaveFailedTx<Activate>({ to: bad.address, exitCode: Errors.BadParams });
    val (worst, r4) = tryOpen(a, { closeTimeout: 0xFFFFFFFF, nonce: 4 });
    expect(r4).toHaveFailedTx<Activate>({ to: worst.address, exitCode: Errors.BadParams });
}

get fun `test rules: 12 percent is the highest fee`() {
    val a = setupActors();
    val (ok, r1) = tryOpen(a, { feeBps: 1200, nonce: 1 });
    expect(r1).toHaveSuccessfulDeploy({ to: ok.address });
    val (bad, r2) = tryOpen(a, { feeBps: 1201, nonce: 2 });
    expect(r2).toHaveFailedTx<Activate>({ to: bad.address, exitCode: Errors.BadParams });
    val (worst, r3) = tryOpen(a, { feeBps: 10000, nonce: 3 });
    expect(r3).toHaveFailedTx<Activate>({ to: worst.address, exitCode: Errors.BadParams });
    // the referrer's share is inside the fee, so it cannot add to it
    val (ref, r4) = tryOpen(
        a,
        {
            feeBps: 1200,
            referrerBps: 1201,
            nonce: 4,
        },
    );
    expect(r4).toHaveFailedTx<Activate>({ to: ref.address, exitCode: Errors.BadParams });
}

// ---------- 3: words instead of a code ----------

get fun `test words: the owner returns GRAM with two text messages`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    expect(say(ch, a.owner.address, returnWords())).toHaveSuccessfulTx({ to: ch.address });
    expect(ch.getChannel().closeRequestedAt).toEqual(NOW);

    testing.setNow(NOW + DAY - 1);
    expect(
        say(ch, a.owner.address, returnWords()),
    ).toHaveFailedTx({ to: ch.address, exitCode: Errors.TimeoutNotReached });
    // asking again does not start the wait again
    expect(ch.getChannel().closeRequestedAt).toEqual(NOW);

    testing.setNow(NOW + DAY);
    val res = say(ch, a.owner.address, returnWords());
    expect(res).toHaveTx({
        from: ch.address,
        to: a.owner.address,
        value: fun(v: coins): bool {
            return v > grams("10");
        },
    });
    expect(testing.isDeployed(ch.address)).toBeFalse();
}

get fun `test words: USDT needs the GRAM for the last step`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    say(ch, a.owner.address, returnWords());
    testing.setNow(NOW + DAY);
    expect(
        say(ch, a.owner.address, returnWords(), grams("0.02")),
    ).toHaveFailedTx({ to: ch.address, exitCode: Errors.NotEnoughValue });
    expect(
        say(ch, a.owner.address, returnWords(), grams("0.2")),
    ).toHaveSuccessfulTx({ to: ch.address });
    expect(ch.getChannel().closed).toBeTrue();
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("100"));

    // closed: the words do nothing more
    expect(
        say(ch, a.owner.address, returnWords(), grams("0.2")),
    ).toHaveFailedTx({ to: ch.address, exitCode: Errors.NotActive });
}

get fun `test words: words and codes mix`() {
    val a = setupActors();
    val one = openGramChannel(a, grams("1"), { nonce: 1 });
    val two = openGramChannel(a, grams("1"), { nonce: 2 });
    one.sendRequestClose(a.owner.address, { value: grams("0.02") });
    say(two, a.owner.address, returnWords());
    testing.setNow(NOW + DAY);
    say(one, a.owner.address, returnWords());
    two.sendFinishClose(a.owner.address, { value: grams("0.02") });
    expect(testing.isDeployed(one.address)).toBeFalse();
    expect(testing.isDeployed(two.address)).toBeFalse();
}

get fun `test words: nobody else can say them`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val bad = Errors.WrongSender;
    expect(
        say(ch, a.outsider.address, returnWords()),
    ).toHaveFailedTx({ to: ch.address, exitCode: bad });
    expect(say(ch, a.op.address, returnWords())).toHaveFailedTx({ to: ch.address, exitCode: bad });
    expect(ch.getChannel().closeRequestedAt).toEqual(0);
    // nor finish with them, not even the operator, who may finish with the code
    say(ch, a.owner.address, returnWords());
    testing.setNow(NOW + DAY);
    expect(
        say(ch, a.outsider.address, returnWords()),
    ).toHaveFailedTx({ to: ch.address, exitCode: bad });
    expect(say(ch, a.op.address, returnWords())).toHaveFailedTx({ to: ch.address, exitCode: bad });
    expect(testing.isDeployed(ch.address)).toBeTrue();
}

get fun `test words: another text is refused`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val texts = [
        words(""),
        words("return krimonai.ton"),
        words("Return krimonai.ton "),
        words("Return krimonai.to"),
        words("Return"),
        beginCell()
            .storeSlice(returnWords().beginParse())
            .storeRef(beginCell().endCell())
            .endCell(),
        beginCell().storeSlice(returnWords().beginParse()).storeUint(0, 1).endCell(),
    ];
    var i = 0;
    while (i < texts.size()) {
        expect(
            say(ch, a.owner.address, texts.get(i)),
        ).toHaveFailedTx({ to: ch.address, exitCode: Errors.UnknownOpcode });
        i += 1;
    }
    expect(ch.getChannel().closeRequestedAt).toEqual(0);
}

/// Words in the comment of a jetton transfer are not the owner's message to the channel.
get fun `test words: a deposit with the words as its comment is only a deposit`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    walletOf(minter, a.owner.address).sendTransfer(
        a.owner.address,
        grams("0.2"),
        grams("10"),
        ch.address,
        a.owner.address,
        null,
        grams("0.05"),
        returnWords(),
    );
    expect(ch.getChannel().deposited).toEqual(grams("10"));
    expect(ch.getChannel().closeRequestedAt).toEqual(0);
}

// ---------- 4: jettons nobody counted ----------

get fun `test stray: USDT that came before Activate goes back after the close`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = channelFor(a, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("4")); // nobody is there yet
    val jw = minter.getWalletAddress(ch.address);
    deployAndActivate(
        ch,
        a.owner.address,
        grams("0.1"),
        goodPayload(ch, jw),
        a.operatorKey.privateKey,
    );
    expect(ch.getChannel().deposited).toEqual(0);
    depositJettons(minter, a.owner.address, ch, grams("10"));

    // open: counted and uncounted money lie in one wallet, so nothing may leave
    expect(
        ret(ch, a.owner.address, jw, grams("4")),
    ).toHaveFailedTx<ReturnStray>({ to: ch.address, exitCode: Errors.NotClosed });
    ch.sendRequestClose(a.owner.address, { value: grams("0.02") });
    expect(
        ret(ch, a.op.address, jw, grams("4")),
    ).toHaveFailedTx<ReturnStray>({ to: ch.address, exitCode: Errors.NotClosed });

    coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(grams("4"));
    val before = testing.getAccountBalance(ch.address);
    expect(
        ret(ch, a.op.address, jw, grams("4")),
    ).toHaveSuccessfulTx<ReturnStray>({ to: ch.address });
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(0);
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("98.88"));
    expect(testing.getAccountBalance(ch.address) >= before - grams("0.0001")).toBeTrue();
}

get fun `test stray: the owner alone waits 24 hours after the close`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositSilently(minter, a.outsider.address, ch, grams("3"));
    coopClose(ch, a, 0, a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    val jw = minter.getWalletAddress(ch.address);
    expect(
        ret(ch, a.owner.address, jw, grams("3")),
    ).toHaveFailedTx<ReturnStray>({ to: ch.address, exitCode: Errors.TimeoutNotReached });
    testing.setNow(NOW + DAY);
    expect(
        ret(ch, a.owner.address, jw, grams("3")),
    ).toHaveSuccessfulTx<ReturnStray>({ to: ch.address });
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("103"));
}

get fun `test stray: nothing leaves the counted wallet while a payout is owed`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    val jw = minter.getWalletAddress(ch.address);
    bounceOf(ch, jw, PAYOUT_OPS, grams("1"));
    testing.setNow(NOW + DAY);
    expect(
        ret(ch, a.op.address, jw, grams("1")),
    ).toHaveFailedTx<ReturnStray>({ to: ch.address, exitCode: Errors.PayoutsPending });
    expect(
        ret(ch, a.owner.address, jw, grams("1")),
    ).toHaveFailedTx<ReturnStray>({ to: ch.address, exitCode: Errors.PayoutsPending });
}

get fun `test stray: the bounce of a stray return owes nothing`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    coopClose(ch, a, 0, a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    // more than there is: the jetton wallet refuses and bounces
    val jw = minter.getWalletAddress(ch.address);
    depositSilently(minter, a.outsider.address, ch, grams("1"));
    ret(ch, a.op.address, jw, grams("2"));
    val st = ch.getChannel();
    expect(st.available).toEqual(0);
    expect(st.opsPending).toEqual(0);
    expect(st.referrerPending).toEqual(0);
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(grams("1"));
    expect(
        ret(ch, a.op.address, jw, grams("1")),
    ).toHaveSuccessfulTx<ReturnStray>({ to: ch.address });
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("101"));
}

get fun `test stray: another jetton goes back at any time, always to the owner`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val other = setupOther(a);
    val usdt = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, usdt, grams("10"));
    depositJettons(other, a.outsider.address, usdt, grams("3")); // sent by somebody else
    expect(usdt.getChannel().deposited).toEqual(grams("10"));
    expect(
        ret(usdt, a.owner.address, other.getWalletAddress(usdt.address), grams("3")),
    ).toHaveSuccessfulTx<ReturnStray>({ to: usdt.address });
    expect(walletOf(other, a.owner.address).getJettonBalance()).toEqual(grams("3"));
    expect(walletOf(minter, usdt.address).getJettonBalance()).toEqual(grams("10"));

    val gram = openGramChannel(a, grams("10"));
    depositJettons(minter, a.outsider.address, gram, grams("4")); // USDT into a GRAM channel
    expect(
        ret(gram, a.owner.address, minter.getWalletAddress(gram.address), grams("4")),
    ).toHaveSuccessfulTx<ReturnStray>({ to: gram.address });
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("94"));
    expect(gram.getChannel().available).toEqual(grams("10"));
    expect(testing.getAccountBalance(gram.address) >= grams("10")).toBeTrue();
}

get fun `test stray: sender, GRAM attached and amount are checked`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val w = randomAddress("some-jetton-wallet");
    expect(
        ret(ch, a.outsider.address, w, 1),
    ).toHaveFailedTx<ReturnStray>({ to: ch.address, exitCode: Errors.WrongSender });
    expect(
        ret(ch, a.owner.address, w, 1, grams("0.069")),
    ).toHaveFailedTx<ReturnStray>({ to: ch.address, exitCode: Errors.NotEnoughValue });
    expect(
        ret(ch, a.owner.address, w, 0),
    ).toHaveFailedTx<ReturnStray>({ to: ch.address, exitCode: Errors.BadParams });
}

/// GRAM without a body and without a bounce stays in the balance and is the owner's at the close.
get fun `test stray: plain GRAM without a bounce reaches the owner at the close`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    net.send(
        a.outsider.address,
        createMessage({ bounce: false, value: grams("3"), dest: ch.address }),
    );
    expect(ch.getChannel().deposited).toEqual(grams("10"));
    settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(testing.getAccountBalance(ch.address) > grams("11.8")).toBeTrue();
    val res = coopClose(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(res).toHaveTx({
        from: ch.address,
        to: a.owner.address,
        value: fun(v: coins): bool {
            return v > grams("11.8");
        },
    });
}

get fun `test stray: plain GRAM in a USDT channel reaches the owner at the end`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    net.send(
        a.outsider.address,
        createMessage({ bounce: false, value: grams("3"), dest: ch.address }),
    );
    coopClose(ch, a, 0, a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    expect(
        ch.sendDestroyClosed(a.op.address, { value: grams("0.01") }),
    ).toHaveTx({
        from: ch.address,
        to: a.owner.address,
        value: fun(v: coins): bool {
            return v > grams("3");
        },
    });
}

// ---------- Attacks on ReturnStray ----------

/// Before Activate the channel does not know its own USDT wallet. If the owner could return USDT
/// then, while its notification is on the way, the deposit would be counted and already gone.
get fun `test stray attack: nothing leaves a USDT channel before Activate`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = channelFor(a, jettonParams(minter));
    val jw = minter.getWalletAddress(ch.address);
    depositSilently(minter, a.owner.address, ch, grams("4"));
    val res = net.send(
        a.owner.address,
        createMessage({
            bounce: true,
            value: grams("0.1"),
            dest: { workchain: BASECHAIN, stateInit: ch.stateInit! },
            body: ReturnStray {
                jettonWallet: jw,
                amount: grams("4"),
            },
        }),
    );
    expect(res).toHaveFailedTx<ReturnStray>({ to: ch.address, exitCode: Errors.NotActive });
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(grams("4"));
}

/// The counted wallet written with an anycast prefix: the same account, other bits.
get fun `test stray attack: our own wallet in another spelling`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("10"));
    val (_, hash) = minter.getWalletAddress(ch.address).getWorkchainAndHash();
    val top = hash >> 255;
    val anycast = beginCell()
        .storeUint(0x4b43000a, 32)
        .storeUint(0b101, 3) // addr_std with anycast
        .storeUint(1, 5) // depth 1
        .storeUint(top, 1)
        .storeInt(0, 8)
        .storeUint(hash, 256)
        .storeCoins(grams("10"))
        .endCell();
    val variable = beginCell()
        .storeUint(0x4b43000a, 32)
        .storeUint(0b110, 3) // addr_var without anycast
        .storeUint(256, 9)
        .storeInt(0, 32)
        .storeUint(hash, 256)
        .storeCoins(grams("10"))
        .endCell();
    // not an address for the contract at all: the message cannot be read
    val unread = fun(code: int): bool {
        return code == 9 || code == 5;
    };
    expect(
        say(ch, a.owner.address, anycast, grams("0.1")),
    ).toHaveFailedTx({ to: ch.address, exitCode: unread });
    expect(
        say(ch, a.owner.address, variable, grams("0.1")),
    ).toHaveFailedTx({ to: ch.address, exitCode: unread });
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(grams("10"));
    expect(ch.getChannel().available).toEqual(grams("10"));
}

/// Any address may be named. The message carries only the sender's own GRAM, so the deposit and
/// the reserve stay, whatever answers.
get fun `test stray attack: made-up wallets cannot touch the deposit or the reserve`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val gram = openGramChannel(a, grams("10"));
    val usdt = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, usdt, grams("10"));
    val gramBefore = testing.getAccountBalance(gram.address);
    val usdtBefore = testing.getAccountBalance(usdt.address);
    var i = 0;
    while (i < 50) {
        ret(gram, a.owner.address, a.owner.address, grams("4"));
        ret(gram, a.owner.address, gram.address, grams("4"));
        ret(gram, a.owner.address, a.opsWallet, grams("4"));
        ret(usdt, a.owner.address, a.owner.address, grams("4"));
        ret(usdt, a.owner.address, usdt.address, grams("4"));
        ret(usdt, a.owner.address, minter.address, grams("4"));
        ret(usdt, a.owner.address, minter.getWalletAddress(a.owner.address), grams("4"));
        i += 1;
    }
    expect(testing.getAccountBalance(gram.address) >= gramBefore - grams("0.001")).toBeTrue();
    expect(testing.getAccountBalance(usdt.address) >= usdtBefore - grams("0.001")).toBeTrue();
    expect(gram.getChannel().available).toEqual(grams("10"));
    expect(usdt.getChannel().available).toEqual(grams("10"));
    expect(walletOf(minter, usdt.address).getJettonBalance()).toEqual(grams("10"));
    expect(
        settle(gram, a, grams("10"), a.sessionKey.privateKey),
    ).toHaveSuccessfulTx<Settle>({ to: gram.address });
    expect(
        settle(usdt, a, grams("10"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS),
    ).toHaveSuccessfulTx<Settle>({ to: usdt.address });
}

/// A made-up wallet may bounce or notify: its word about money counts for nothing.
get fun `test stray attack: a made-up wallet cannot create a debt or a deposit`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    ret(ch, a.owner.address, a.outsider.address, grams("4"));
    bounceOf(ch, a.outsider.address, PAYOUT_REFUND, grams("10"));
    bounceOf(ch, a.outsider.address, PAYOUT_STRAY, grams("10"));
    bounceOf(ch, minter.getWalletAddress(ch.address), PAYOUT_STRAY, grams("10"));
    val st = ch.getChannel();
    expect(st.deposited).toEqual(0);
    expect(st.opsPending).toEqual(0);
    expect(st.referrerPending).toEqual(0);
}

/// An address in another workchain: the message cannot leave, the caller's GRAM comes back or
/// stays, the deposit does not move.
get fun `test stray attack: wallets in other workchains`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val before = testing.getAccountBalance(ch.address);
    val chains = [-1, 1, 100];
    var i = 0;
    while (i < chains.size()) {
        ret(ch, a.owner.address, address.fromWorkchainAndHash(chains.get(i), 12345), 1);
        i += 1;
    }
    expect(testing.getAccountBalance(ch.address) >= before - grams("0.0001")).toBeTrue();
    expect(ch.getChannel().available).toEqual(grams("10"));
}

/// The owner watches the close and asks for the USDT before a failed payout comes back.
get fun `test stray attack: the owner cannot overtake the bounce of our payout`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openJettonChannel(a, minter, jettonParams(minter));
    depositJettons(minter, a.owner.address, ch, grams("4"));
    closeAndDropTransfers(a, ch, grams("4")); // all spent; the payouts are on their way
    val jw = minter.getWalletAddress(ch.address);
    expect(
        ret(ch, a.owner.address, jw, grams("4")),
    ).toHaveFailedTx<ReturnStray>({ to: ch.address, exitCode: Errors.TimeoutNotReached });
    bounceOf(ch, jw, PAYOUT_OPS, grams("3"));
    testing.setNow(NOW + DAY);
    expect(
        ret(ch, a.owner.address, jw, grams("4")),
    ).toHaveFailedTx<ReturnStray>({ to: ch.address, exitCode: Errors.PayoutsPending });
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(grams("4"));
}

/// A GRAM channel that is gone can be put back empty to return jettons that came too late.
get fun `test stray: jettons that came after a GRAM channel was gone`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val ch = openGramChannel(a, grams("10"));
    coopClose(ch, a, 0, a.sessionKey.privateKey);
    expect(testing.isDeployed(ch.address)).toBeFalse();
    depositJettons(minter, a.outsider.address, ch, grams("2"));
    net.send(
        a.owner.address,
        createMessage({
            bounce: true,
            value: grams("0.1"),
            dest: { workchain: BASECHAIN, stateInit: ch.stateInit! },
            body: ReturnStray {
                jettonWallet: minter.getWalletAddress(ch.address),
                amount: grams("2"),
            }.toCell(),
        }),
    );
    expect(walletOf(minter, a.owner.address).getJettonBalance()).toEqual(grams("102"));
    expect(ch.getChannel().active).toBeFalse();
}

// ---------- 5: version ----------

get fun `test version: 1.0.1`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("1"));
    expect(ch.getVersion()).toEqual(10001);
}
