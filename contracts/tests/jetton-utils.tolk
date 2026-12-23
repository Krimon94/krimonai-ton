// Helpers for jetton (USDT-style) channel tests.

import "@acton/emulation/network"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/types"
import "@wrappers/PaymentChannel.gen"
import "@wrappers/testjetton/JettonMinter.gen"
import "@wrappers/testjetton/JettonWallet.gen"
import "@wrappers/testjetton/utils"
import "utils"

const OPERATOR_JETTON_GAS = 300000000 // 0.3 GRAM attached by the operator to jetton settlements

fun setupJetton(a: Actors): JettonMinter {
    val admin = testing.treasury("usdt-admin");
    val minter = JettonMinter.fromStorage({
        totalSupply: 0,
        adminAddress: admin.address,
        metadata: beginCell().endCell(),
        nextAdminAddress: null,
    });
    minter.sendDeploy(admin.address, { value: grams("1") });
    minter.sendMint(admin.address, a.owner.address, grams("100"), grams("0.05"), grams("0.3"));
    minter.sendMint(admin.address, a.outsider.address, grams("100"), grams("0.05"), grams("0.3"));
    return minter;
}

fun walletOf(minter: JettonMinter, owner: address): JettonWallet {
    return JettonWallet { address: minter.getWalletAddress(owner) };
}

fun jettonParams(minter: JettonMinter): ParamOptions {
    return { jettonMaster: minter.address, minReferrerPayout: grams("0.10") };
}

fun openJettonChannel(a: Actors, minter: JettonMinter, o: ParamOptions): PaymentChannel {
    val ch = channelFor(a, o);
    val jw = minter.getWalletAddress(ch.address);
    val res = deployAndActivate(
        ch,
        a.owner.address,
        grams("0.1"),
        goodPayload(ch, jw),
        a.operatorKey.privateKey,
    );
    expect(res).toHaveSuccessfulDeploy({ to: ch.address });
    return ch;
}

fun depositJettons(
    minter: JettonMinter,
    from: address,
    ch: PaymentChannel,
    amount: coins,
): SendResultList {
    return walletOf(minter, from).sendTransfer(
        from,
        grams("0.2"),
        amount,
        ch.address,
        from,
        null,
        grams("0.05"),
        null,
    );
}

/// Deliver to the channel the bounce of one of its jetton transfers, from `from`.
fun bounceOf(ch: PaymentChannel, from: address, kind: int, amount: coins): SendResult {
    val m = createMessage({
        bounce: false,
        value: grams("0.04"),
        dest: ch.address,
        body: beginCell()
            .storeUint(0xFFFFFFFF, 32)
            .storeUint(0x0f8a7ea5, 32)
            .storeUint(kind, 64)
            .storeCoins(amount)
            .endCell(),
    }).bounced();
    return testing.processSingleTraceStep(from, m);
}

/// Close cooperatively but stop after the channel's own transaction: the jetton transfers it
/// sent are dropped, so the jettons stay in the channel's jetton wallet (as after a bounce).
fun closeAndDropTransfers(a: Actors, ch: PaymentChannel, cumulative: coins) {
    val v: FinalVoucher = { channel: ch.address, cumulative };
    val m = createMessage({
        bounce: true,
        value: OPERATOR_JETTON_GAS,
        dest: ch.address,
        body: CooperativeClose {
            sessionSig: signCell(a.sessionKey.privateKey, v.toCell()),
            voucher: v.toCell(),
        },
    });
    val cursor = testing.createTraceIterationCursor(a.op.address, m);
    val first = cursor.executeTill<CooperativeClose>({ to: ch.address });
    expect(first).toHaveSuccessfulTx<CooperativeClose>({ to: ch.address });
    cursor.close();
}
