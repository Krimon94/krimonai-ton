// Round 2, randomized sequences. Deterministic: a fixed list of seeds, a small LCG, no VM randomness.
// After every step the invariants of the accounting must hold, and at the end the owner must
// be able to get out without the service.

import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@acton/testing/fuzz"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "@wrappers/testjetton/JettonMinter.gen"
import "@wrappers/testjetton/JettonWallet.gen"
import "@wrappers/testjetton/utils"
import "jetton-utils"
import "utils"
import "attack2_common"

fun ix(arr: array<int>, i: int): int {
    return arr.get(i % arr.size());
}

fun pickActor(a: Actors, r: int): address {
    val k = r % 3;
    if (k == 0) { return a.owner.address; }
    if (k == 1) { return a.op.address; }
    return a.outsider.address;
}

fun garbage(r: int, ch: PaymentChannel, a: Actors): cell {
    val k = r % 12;
    if (k == 0) { return beginCell().storeUint(0x4b430006, 32).endCell(); }
    if (k == 1) { return beginCell().storeUint(0x4b430007, 32).endCell(); }
    if (k == 2) { return beginCell().storeUint(0x4b430002, 32).endCell(); }
    if (k == 3) { return a2words("Return krimonai.ton"); }
    if (k == 4) { return beginCell().storeUint(0x4b430008, 32).endCell(); }
    if (k == 5) { return beginCell().storeUint(0x4b430009, 32).endCell(); }
    if (k == 6) { return beginCell().storeUint(r, 32).storeUint(r, 64).endCell(); }
    if (k == 7) { return beginCell().endCell(); }
    if (k == 8) { return beginCell().storeUint(0x7362d09c, 32).storeUint(0, 64).storeCoins(r).storeUint(0, 2).storeUint(0, 1).endCell(); }
    if (k == 9) { return beginCell().storeUint(0x4b430001, 32).endCell(); }
    if (k == 10) { return a2words("hello"); }
    return beginCell().storeUint(0x4b43000a, 32).endCell();
}

fun runGram(seed: int, withBadReferrerShape: bool) {
    val a = setupActors();
    val o: ParamOptions = {
        nonce: seed,
        feeBps: ix([1200, 1200, 600, 0, 1], seed % 5),
        referrerBps: ix([200, 1200, 100, 0, 1], seed % 5),
        minReferrerPayout: ix([20000000, 0, 5000, 1, 1000000000], seed % 5),
        maxDeposit: grams("40"),
    };
    testing.topUp(a.opsWallet, grams("1"));
    testing.topUp(a.feeWallet, grams("1"));
    testing.topUp(a.referrer, grams("1"));
    val base = paidToPayees(a);
    val ch = openGramChannel(a, grams("10"), o);
    var clock = NOW;
    var rng: Lcg = { s: seed * 7919 + 13 };
    var maxVoucher = 0;
    var step = 0;
    var alive = true;
    while (step < 60 && alive) {
        val kind = rng.next(10);
        val r = rng.next(1000000007);
        if (kind == 0) {
            ch.sendTopUp(a.owner.address, { value: ix([1, 5000000, 10000000, 100000000, 3000000000, 40000000000], r % 6) });
        } else if (kind == 1 || kind == 2) {
            val st = ch.getChannel();
            val room = st.deposited + (r % 3 == 0 ? 3 : 0) - st.settled; // sometimes above the deposit
            val cum = st.settled + (r % 5 == 0 ? 0 : (r % 3 == 1 ? 1 : (r % 1000000007) % (room + 1)));
            if (cum > maxVoucher) { maxVoucher = cum; }
            settle(ch, a, cum, a.sessionKey.privateKey, ix([50000000, 20000000, 8000000, 3000000, 0], r % 5));
        } else if (kind == 3) {
            ch.sendRequestClose(pickActor(a, r), { value: grams("0.02") });
        } else if (kind == 4) {
            clock += (r % 30) * 3600 + (r % 7);
            testing.setNow(clock);
        } else if (kind == 5) {
            ch.sendFinishClose(pickActor(a, r), { value: ix([20000000, 5000000, 100000000], r % 3) });
        } else if (kind == 6) {
            val st = ch.getChannel();
            val cum = st.settled + (r % 4 == 0 ? 0 : (r % (st.deposited - st.settled + 1)));
            if (cum > maxVoucher) { maxVoucher = cum; }
            coopClose(ch, a, cum, a.sessionKey.privateKey, ix([50000000, 100000000, 7000000], r % 3));
        } else if (kind == 7) {
            a2say(ch, pickActor(a, r), garbage(r, ch, a), ix([1, 10000000, 50000000, 1000000000], r % 4), r % 2 == 0);
        } else if (kind == 8) {
            a2say(ch, pickActor(a, r), a2words("Return krimonai.ton"), 20000000, r % 2 == 0);
        } else {
            // a voucher for another channel / another kind, or a stale one
            val v: Voucher = { channel: pickActor(a, r), cumulative: r % 1000 };
            ch.sendSettle(a.op.address, signCell(a.sessionKey.privateKey, v.toCell()), v, { value: grams("0.05") });
        }
        alive = testing.isDeployed(ch.address) && ch.getChannel().active;
        if (alive) {
            val st = ch.getChannel();
            expect(st.settled <= st.deposited).toBeTrue();
            expect(st.settled <= maxVoucher).toBeTrue();
            // conservation: what left to payees + what is owed to the referrer == settled
            val diff = st.settled - (paidToPayees(a) - base + st.referrerPending);
            expect(diff >= -20000 && diff <= 20000).toBeTrue(); // storage fees of the payee accounts
            // solvency: the balance covers what is still owed to the owner and the referrer
            expect(testing.getAccountBalance(ch.address) >= st.deposited - st.settled + st.referrerPending).toBeTrue();
            expect(st.deposited <= grams("40")).toBeTrue();
        }
        step += 1;
    }
    expect(paidToPayees(a) - base <= maxVoucher).toBeTrue();
    // the owner can always leave without us
    if (testing.isDeployed(ch.address)) {
        val st = ch.getChannel();
        if (st.active) {
            if (st.closeRequestedAt == 0) {
                expect(ch.sendRequestClose(a.owner.address, { value: grams("0.02") })).toHaveSuccessfulTx<RequestClose>({ to: ch.address });
            }
            clock += DAY2;
            testing.setNow(clock);
            expect(ch.sendFinishClose(a.owner.address, { value: grams("0.05") })).toHaveSuccessfulTx<FinishClose>({ to: ch.address });
            expect(testing.isDeployed(ch.address)).toBeFalse();
        }
    }
    expect(paidToPayees(a) - base <= maxVoucher + 1).toBeTrue();
}

@test.fuzz(60)
get fun `test a2 fuzz: GRAM channel random sequences keep the books and the exit`(seed: int) {
    runGram(fuzz.bound(seed, 1, 1000000000), false);
}

// ---------- jetton ----------

fun runJetton(seed: int) {
    val a = setupActors();
    val minter = setupJetton(a);
    var o = jettonParams(minter);
    o.nonce = seed;
    o.maxDeposit = grams("40");
    o.feeBps = ix([1200, 1200, 600, 0, 1], seed % 5);
    o.referrerBps = ix([200, 1200, 100, 0, 1], seed % 5);
    o.minReferrerPayout = ix([100000000, 0, 5000, 1, 1000000000], seed % 5);
    val ch = openJettonChannel(a, minter, o);
    val jw = minter.getWalletAddress(ch.address);
    var clock = NOW;
    var rng: Lcg = { s: seed * 104729 + 7 };
    var maxVoucher = 0;
    var step = 0;
    while (step < 40 && ch.getChannel().active) {
        val kind = rng.next(9);
        val r = rng.next(1000000007);
        if (kind == 0) {
            depositJettons(minter, a.owner.address, ch, 1 + r % grams("12"));
        } else if (kind == 1) {
            depositJettons(minter, a.outsider.address, ch, 1 + r % grams("3"));
        } else if (kind == 2 || kind == 3) {
            val st = ch.getChannel();
            val cum = st.settled + (r % 3 == 0 ? 0 : (r % (st.deposited - st.settled + 1)));
            if (cum > maxVoucher) { maxVoucher = cum; }
            settle(ch, a, cum, a.sessionKey.privateKey, ix([170000000, 300000000, 100000000, 400000000], r % 4));
        } else if (kind == 4) {
            ch.sendRequestClose(pickActor(a, r), { value: grams("0.05") });
        } else if (kind == 5) {
            clock += (r % 30) * 3600;
            testing.setNow(clock);
        } else if (kind == 6) {
            ch.sendFinishClose(pickActor(a, r), { value: ix([170000000, 300000000, 100000000], r % 3) });
        } else if (kind == 7) {
            // forged notification from somebody else, or from the wallet with a lying amount is NOT tried:
            // only the wallet can speak for itself; anybody else is refused
            ch.sendJettonNotify(pickActor(a, r), 0, 1 + r, a.owner.address, noPayloadF(), { value: 100000000 });
        } else {
            a2say(ch, pickActor(a, r), garbage(r, ch, a), ix([1, 10000000, 100000000, 300000000], r % 4), r % 2 == 0);
        }
        val st = ch.getChannel();
        // books: the wallet holds exactly what is owed (available + referrer + ops debts) while open
        if (st.active) {
            val held = walletOf(minter, ch.address).getJettonBalance();
            expect(held).toEqual(st.deposited - st.settled + st.referrerPending + st.opsPending);
            expect(st.settled <= st.deposited && st.settled <= maxVoucher).toBeTrue();
        }
        // supply never changes: 100+100 minted to owner and outsider
        var total = walletOf(minter, a.owner.address).getJettonBalance() + walletOf(minter, a.outsider.address).getJettonBalance()
            + walletOf(minter, ch.address).getJettonBalance() + walletOf(minter, a.opsWallet).getJettonBalance()
            + walletOf(minter, a.feeWallet).getJettonBalance() + walletOf(minter, a.referrer).getJettonBalance();
        expect(total).toEqual(grams("200"));
        step += 1;
    }
    // the owner leaves without us
    var st = ch.getChannel();
    if (st.active) {
        if (st.closeRequestedAt == 0) {
            expect(ch.sendRequestClose(a.owner.address, { value: grams("0.05") })).toHaveSuccessfulTx<RequestClose>({ to: ch.address });
        }
        clock += DAY2;
            testing.setNow(clock);
        expect(ch.sendFinishClose(a.owner.address, { value: grams("0.2") })).toHaveSuccessfulTx<FinishClose>({ to: ch.address });
    }
    st = ch.getChannel();
    expect(st.closed).toBeTrue();
    expect(walletOf(minter, ch.address).getJettonBalance()).toEqual(0);
    expect(st.available).toEqual(0);
    clock += DAY2;
            testing.setNow(clock);
    expect(ch.sendDestroyClosed(a.owner.address, { value: grams("0.05") })).toHaveSuccessfulTx<DestroyClosed>({ to: ch.address });
    expect(testing.isDeployed(ch.address)).toBeFalse();
}

fun noPayloadF(): JettonForwardPayload {
    return beginCell().storeUint(0, 1).endCell().beginParse();
}

@test.fuzz(25)
get fun `test a2 fuzz: jetton channel random sequences keep the books, the supply and the exit`(seed: int) {
    runJetton(fuzz.bound(seed, 1, 1000000000));
}
