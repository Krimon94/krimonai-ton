// The gateway's own messages (Rust) against the real contract: a whole life of a GRAM and a
// USDT channel, sent by the gateway's operator wallet (v5r1).
// The files are made by `gateway/tests/contract.rs`; that test says how to renew them.

import "@acton/boc"
import "@acton/fs"
import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "@wrappers/testjetton/JettonMinter.gen"
import "@wrappers/testjetton/JettonWallet.gen"
import "jetton-utils"
import "utils"

fun file(path: string): cell {
    val bytes = fs.readBytes(path);
    expect(bytes != null).toBeTrue();
    return boc.decode(bytes!)!;
}

/// A channel at the address that the gateway's StateInit gives, opened with its Activate.
fun openFromFiles(
    a: Actors,
    init: cell,
    activate: cell,
    value: coins,
    bounce: bool,
): PaymentChannel {
    var s = init.beginParse();
    s.skipBits(5);
    val stateInit: ContractState = { code: s.loadRef(), data: s.loadRef() };
    val ch = PaymentChannel.fromStorage(Storage.fromCell(stateInit.data));
    // the gateway's code and address are the ones Acton builds
    expect(stateInit.code.hash()).toEqual(ch.stateInit!.code.hash());
    expect(ch.address.getWorkchainAndHash().1).toEqual(init.hash());
    val m = createMessage({
        bounce,
        value,
        dest: { workchain: BASECHAIN, stateInit },
        body: activate,
    });
    net.send(a.owner.address, m);
    return ch;
}

/// The operator wallet's address is inside its own message.
fun operatorSends(path: string): SendResultList {
    val message = file(path);
    var s = message.beginParse();
    s.skipBits(4);
    val dest = s.loadAddress();
    if (testing.getAccountBalance(dest) < grams("1")) {
        testing.topUp(dest, grams("3"));
    }
    val res = net.sendExternal({ messageCell: message, dest });
    expect(res).toBeAccepted();
    return res.unwrap();
}

get fun `test gateway: whole life of both channels`() {
    val a = setupActors();
    val minter = setupJetton(a);
    val gram = openFromFiles(
        a,
        file("tests/gateway/gram-init.boc"),
        file("tests/gateway/gram-activate.boc"),
        grams("10") + RESERVE,
        true,
    );
    expect(gram.getChannel().active).toBeTrue();
    expect(gram.getChannel().deposited).toEqual(grams("10"));
    gram.sendAny(a.owner.address, file("tests/gateway/gram-top-up.boc"), { value: grams("2") });
    expect(gram.getChannel().deposited).toEqual(grams("12") - 5000000);

    val usdt = openFromFiles(
        a,
        file("tests/gateway/usdt-init.boc"),
        file("tests/gateway/usdt-activate.boc"),
        RESERVE,
        true,
    );
    expect(usdt.getChannel().jettonWallet!).toEqual(minter.getWalletAddress(usdt.address));
    val deposit = createMessage({
        bounce: true,
        value: grams("0.2"),
        dest: minter.getWalletAddress(a.owner.address),
        body: file("tests/gateway/usdt-deposit.boc"),
    });
    expect(net.send(a.owner.address, deposit)).toHaveAllSuccessfulTxs();
    expect(usdt.getChannel().deposited).toEqual(grams("5"));

    // payouts go to addresses without a wallet here, so the state is checked, not each transaction
    operatorSends("tests/gateway/operator-1-settle.boc");
    expect(gram.getChannel().settled).toEqual(grams("1.12"));
    expect(usdt.getChannel().settled).toEqual(grams("1.12"));
    expect(walletOf(minter, a.opsWallet).getWalletData().jettonBalance).toEqual(grams("1"));
    expect(walletOf(minter, a.feeWallet).getWalletData().jettonBalance).toEqual(grams("0.1"));

    operatorSends("tests/gateway/operator-2-close.boc");
    expect(testing.isDeployed(gram.address)).toBeFalse();
    expect(usdt.getChannel().closed).toBeTrue();
    expect(usdt.getChannel().available).toEqual(0);
    // 100 at the start, 5 into the channel, 2.24 spent
    expect(walletOf(minter, a.owner.address).getWalletData().jettonBalance).toEqual(grams("97.76"));

    operatorSends("tests/gateway/operator-3-destroy.boc");
    expect(testing.isDeployed(usdt.address)).toBeFalse();
}

get fun `test gateway: a late Activate returns the money`() {
    val a = setupActors();
    testing.setNow(NOW + 601);
    val before = testing.getAccountBalance(a.owner.address);
    val ch = openFromFiles(
        a,
        file("tests/gateway/gram-init.boc"),
        file("tests/gateway/gram-activate.boc"),
        grams("10") + RESERVE,
        true,
    );
    // the empty contract stays at the address, but nobody can activate it any more
    expect(ch.getChannel().active).toBeFalse();
    expect(testing.getAccountBalance(ch.address)).toEqual(0);
    expect(before - testing.getAccountBalance(a.owner.address) < grams("0.02")).toBeTrue();
}
