// Referrer payouts carry a text comment (decided 2026-12-18), GRAM and jetton channels.

import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/types/message"
import "@acton/types/transaction"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "@wrappers/testjetton/JettonMinter.gen"
import "@wrappers/testjetton/JettonWallet.gen"
import "@wrappers/testjetton/utils"
import "jetton-utils"
import "utils"

const COMMENT_TEXT = "Referral income from krimonai.ton"

struct (0x00000000) TextComment {
    text: RemainingBitsAndRefs
}

fun commentCell(): cell {
    return beginCell().storeUint(0, 32).storeString(COMMENT_TEXT).endCell();
}

fun textHash(s: slice): int {
    return beginCell().storeSlice(s).endCell().hash();
}

get fun `test comment: GRAM referrer payout carries the comment`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"), { referrerComment: commentCell() });
    val res = settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    expect(res).toHaveTx({ from: ch.address, to: a.referrer, value: grams("0.02") });

    val tx = res.findTransaction({ from: ch.address, to: a.referrer })!;
    val body = tx.loadBody<TextComment>();
    expect(textHash(body.text)).toEqual(beginCell().storeString(COMMENT_TEXT).endCell().hash());

    // payouts to us stay without a comment
    val toOps = res.findTransaction({ from: ch.address, to: a.opsWallet })!;
    expect(toOps.loadInMsg<RemainingBitsAndRefs>().loadBody().remainingBitsCount()).toEqual(0);
}

get fun `test comment: no comment when none is set`() {
    val a = setupActors();
    val ch = openGramChannel(a, grams("10"));
    val res = settle(ch, a, grams("1.12"), a.sessionKey.privateKey);
    val tx = res.findTransaction({ from: ch.address, to: a.referrer })!;
    expect(tx.loadInMsg<RemainingBitsAndRefs>().loadBody().remainingBitsCount()).toEqual(0);
}

get fun `test comment: jetton referrer gets a notification with the comment`() {
    val a = setupActors();
    val minter = setupJetton(a);
    var o = jettonParams(minter);
    o.minReferrerPayout = 0;
    o.referrerComment = commentCell();
    val ch = openJettonChannel(a, minter, o);
    depositJettons(minter, a.owner.address, ch, grams("10"));

    val res = settle(ch, a, grams("1.12"), a.sessionKey.privateKey, OPERATOR_JETTON_GAS);
    expect(res).toHaveSuccessfulTx<Settle>({ to: ch.address });
    expect(walletOf(minter, a.referrer).getJettonBalance()).toEqual(grams("0.02"));

    val notify = res.findTransaction<JettonNotify>({ to: a.referrer })!;
    val n = notify.loadBody<JettonNotify>();
    var fp = n.forwardPayload;
    expect(fp.loadUint(1)).toEqual(1);
    expect(fp.loadRef().hash()).toEqual(commentCell().hash());

    // no notification to us: our payouts forward nothing
    expect(res).toNotHaveTx<JettonNotify>({ to: a.opsWallet });
}
