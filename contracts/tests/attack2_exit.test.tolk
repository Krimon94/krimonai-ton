// Round 2: the exit without the service. How little GRAM does the owner need, and what happens
// at the edge (message dies out of gas: is anything lost or locked?). Also a jetton channel
// with a referrer that cannot receive.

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

/// The owner's second step (FinishClose by words) with less and less GRAM, GRAM channel with a
/// referrer share pending (the most expensive case). Below the floor it must fail without any
/// effect on the funds; at and above it must pay out.
get fun `test a2 exit: GRAM channel, how little GRAM the owner needs for the second step`() {
    val a = setupActors();
    val vals = [1000000, 2000000, 3000000, 4000000, 5000000, 6000000, 8000000, 10000000, 20000000];
    val chs = [
        openGramChannel(a, grams("10"), { nonce: 70, minReferrerPayout: grams("5") }),
        openGramChannel(a, grams("10"), { nonce: 71, minReferrerPayout: grams("5") }),
        openGramChannel(a, grams("10"), { nonce: 72, minReferrerPayout: grams("5") }),
        openGramChannel(a, grams("10"), { nonce: 73, minReferrerPayout: grams("5") }),
        openGramChannel(a, grams("10"), { nonce: 74, minReferrerPayout: grams("5") }),
        openGramChannel(a, grams("10"), { nonce: 75, minReferrerPayout: grams("5") }),
        openGramChannel(a, grams("10"), { nonce: 76, minReferrerPayout: grams("5") }),
        openGramChannel(a, grams("10"), { nonce: 77, minReferrerPayout: grams("5") }),
        openGramChannel(a, grams("10"), { nonce: 78, minReferrerPayout: grams("5") }),
    ];
    var i = 0;
    while (i < vals.size()) {
        val ch = chs.get(i);
        settle(ch, a, grams("1.12"), a.sessionKey.privateKey); // referrer share 0.02 stays pending
        ch.sendRequestClose(a.owner.address, { value: grams("0.02") });
        i += 1;
    }
    testing.setNow(NOW + DAY2);
    i = 0;
    while (i < vals.size()) {
        val ch = chs.get(i);
        ch.sendFinishClose(a.owner.address, { value: vals.get(i) });
        val gone = !testing.isDeployed(ch.address);
        println("owner second step with {} nano: destroyed {}", vals.get(i), gone);
        if (!gone) {
            // failed: nothing moved, can retry with more
            expect(ch.getChannel().deposited).toEqual(grams("10"));
            expect(ch.sendFinishClose(a.owner.address, { value: grams("0.05") })).toHaveSuccessfulTx<FinishClose>({ to: ch.address });
        }
        i += 1;
    }
}

/// Same for the first step (RequestClose), words, with tiny values.
get fun `test a2 exit: first step with tiny value changes nothing but may fail`() {
    val a = setupActors();
    val vals = [1, 100000, 1000000, 2000000, 3000000, 5000000];
    var i = 0;
    while (i < vals.size()) {
        val ch = openGramChannel(a, grams("10"), { nonce: 80 + i });
        a2say(ch, a.owner.address, a2words("Return krimonai.ton"), vals.get(i));
        println("request with {} nano: closeRequestedAt {}", vals.get(i), ch.getChannel().closeRequestedAt);
        i += 1;
    }
}

/// Jetton channel, the second step needs more GRAM; find the floor.
get fun `test a2 exit: jetton channel, floor of the owner's second step`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val vals = [50000000, 100000000, 150000000, 169999999, 170000000, 200000000];
    var chs: array<PaymentChannel> = [];
    var i = 0;
    while (i < vals.size()) {
        val ch = openJettonChannel(a, minter, { jettonMaster: minter.address, minReferrerPayout: grams("0.10"), nonce: 90 + i });
        depositJettons(minter, a.owner.address, ch, grams("10"));
        settle(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
        ch.sendRequestClose(a.owner.address, { value: grams("0.05") });
        chs.push(ch);
        i += 1;
    }
    testing.setNow(NOW + DAY2);
    i = 0;
    while (i < vals.size()) {
        val ch = chs.get(i);
        ch.sendFinishClose(a.owner.address, { value: vals.get(i) });
        println("jetton second step with {} nano: closed {}", vals.get(i), ch.getChannel().closed);
        i += 1;
    }
}

/// A jetton channel whose referrer lives in a workchain that cannot be reached: the payout
/// bounces, becomes referrerPending, and the channel can never be destroyed (0.05 GRAM held).
/// The owner's USDT refund is not affected.
get fun `test a2 payee: jetton channel with an unreachable referrer`() {
    val a = setupActors();
    var b = a;
    b.referrer = address.fromWorkchainAndHash(7, 99);
    val minter = setupJetton(b);
    val ch = openJettonChannel(b, minter, jettonParams(minter));
    depositJettons(minter, b.owner.address, ch, grams("10"));
    val s = settle(ch, b, grams("5.6"), b.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    println("settle with an unreachable referrer: settled {}", ch.getChannel().settled);
    val c = coopClose(ch, b, grams("5.6"), b.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    val st = ch.getChannel();
    println("closed {} settled {} referrerPending {} owner jettons {}", st.closed, st.settled, st.referrerPending,
        walletOf(minter, b.owner.address).getJettonBalance());
}
