// Helpers for the round-2 attack tests (docs/attack-review-contract-2.md). Not a test file.

import "@acton/crypto"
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

const DAY2 = 86400

/// Anything the owner or an attacker may send: a body cell, from anyone, with any value.
fun a2say(ch: PaymentChannel, from: address, body: cell, value: coins, bounce: bool = true): SendResultList {
    return net.send(from, createMessage({ bounce, value, dest: ch.address, body }));
}

fun a2words(text: string): cell {
    return beginCell().storeUint(0, 32).storeSlice(text.beginParse()).endCell();
}

/// Deterministic pseudo-random numbers for the sequence tests (no VM random state needed).
struct Lcg {
    s: int
}

fun Lcg.next(mutate self, limit: int): int {
    self.s = (self.s * 6364136223846793005 + 1442695040888963407) % 18446744073709551616;
    return (self.s >> 20) % limit;
}

/// All GRAM that left the channel to the three payees, as they see it (accounts start empty).
fun paidToPayees(a: Actors): coins {
    return testing.getAccountBalance(a.opsWallet) + testing.getAccountBalance(a.feeWallet)
        + testing.getAccountBalance(a.referrer);
}
