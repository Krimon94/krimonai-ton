// The jetton that plays USDT when the gateway and the site run on testnet: 6 decimals,
// minted to one wallet. Running it again mints more of the same jetton.
//
// Wallet: "kai-operator" (its words are in the macOS Keychain).
// Dry run: acton script --fork-net testnet scripts/testnet-usdt.tolk <recipient> <whole coins>
// Real run: the same with --net testnet. It prints KAI_TEST_JETTON.
// Take KAI_TEST_JETTON from the real run: in the dry run the wallet, and so the jetton, has another address.

import "@acton/io"
import "@acton/emulation/network"
import "@acton/emulation/scripts"
import "@acton/emulation/testing"
import "@acton/testing/expect"
import "@contracts/types"
import "@tests/jetton-utils"
import "@tests/utils"
import "@wrappers/PaymentChannel.gen"
import "@wrappers/testjetton/JettonMinter.gen"
import "@wrappers/testjetton/JettonWallet.gen"
import "@wrappers/testjetton/utils"
import "testnet-utils"

fun entry(value: string): cell {
    return beginCell().storeUint(0, 8).storeString(value).endCell();
}

/// On-chain description (TEP-64). Without `decimals` wallets would assume 9.
fun description(): cell {
    var fields = createEmptyMap<uint256, cell>();
    fields.set("name".sha256(), entry("Test USDT"));
    fields.set("symbol".sha256(), entry("tUSDT"));
    fields.set("decimals".sha256(), entry("6"));
    return beginCell().storeUint(0, 8).storeAny(fields).endCell();
}

fun main(recipient: address, coinsWhole: int) {
    val admin = scripts.wallet("kai-operator");
    val minter = JettonMinter.fromStorage({
        totalSupply: 0,
        adminAddress: admin.address,
        metadata: description(),
        nextAdminAddress: null,
    });
    println("admin balance before {:grams}", scripts.fetchAccountBalance(admin.address));
    println("KAI_TEST_JETTON {}", minter.address);
    if (scripts.fetchAccountBalance(minter.address) == 0) {
        expect(
            settled("deploy", minter.sendDeploy(admin.address, { value: grams("0.05") })),
        ).toHaveAllSuccessfulTxs();
    }
    val purse = JettonWallet { address: minter.getWalletAddress(recipient) };
    val before = scripts.fetchAccountBalance(purse.address) == 0
        ? 0
        : purse.getWalletData().jettonBalance as int;
    // The minter refuses the returned GRAM message, so the trace is not all green. The balance tells.
    settled(
        "mint",
        minter.sendMint(admin.address, recipient, coinsWhole * 1000000, 0, grams("0.05")),
    );
    expect(purse.getWalletData().jettonBalance).toEqual((before + coinsWhole * 1000000) as coins);
    println("jetton wallet {} holds {} units", purse.address, purse.getWalletData().jettonBalance);
    println("admin balance after {:grams}", scripts.fetchAccountBalance(admin.address));
}
