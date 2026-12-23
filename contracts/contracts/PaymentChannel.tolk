// KrimonAi.ton PaymentChannel: one-way payment channel (user pays, we receive).
// Spec: docs/contracts-spec.md. Licence: FSL-1.1-ALv2.
//
// Lifecycle: deploy + Activate -> OPEN -> (Settle)* -> CooperativeClose -> destroyed (GRAM)
//                                      \-> RequestClose -> CLOSING -> FinishClose -> destroyed (GRAM)
// A jetton channel does not destroy itself at close: it goes to CLOSED, keeps its GRAM reserve,
// and records any payout or refund that bounces. CLOSED -> (RetryPayouts)* -> DestroyClosed.
// The channel never closes by itself. Only the owner starts a close, with a code or with words.
// There is no admin key, no pause and no way to replace the code.

import "types"

contract PaymentChannel {
    author: "KrimonAi.ton"
    version: "1.0.1"
    description: "One-way payment channel with on-chain fee and referral split"
    storage: Storage
    incomingMessages: AllowedMessage
}

type AllowedMessage =
    | Activate
    | TopUp
    | Settle
    | CooperativeClose
    | RequestClose
    | FinishClose
    | RetryPayouts
    | DestroyClosed
    | ReturnStray
    | TextMessage
    | JettonNotify

/// GRAM kept on the channel for storage rent; returned to the owner at close. (verify with getStorageFee)
const STORAGE_RESERVE = 50000000 // 0.05 GRAM
/// GRAM attached to each outgoing jetton transfer; excess returns to the sender of the message.
const JETTON_PAYOUT_VALUE = 50000000 // 0.05 GRAM
/// Minimum GRAM the operator attaches to Settle / CooperativeClose on top of jetton payouts.
const OPERATOR_GAS = 20000000 // 0.02 GRAM
/// GRAM of every TopUp that pays its own gas: counted out of `deposited`, so that the balance
/// always covers `deposited` (contracts-spec F2). Measured TopUp gas is well below this.
const TOPUP_COST = 5000000 // 0.005 GRAM
/// Smallest GRAM TopUp (value, before TOPUP_COST). Stops dust floods.
const MIN_TOPUP = 10000000 // 0.01 GRAM
const BPS = 10000
/// Rules of the contract, whatever the operator signs.
const MAX_CLOSE_TIMEOUT = 86400 // 24 hours
const MAX_FEE_BPS = 1200 // 12%
/// The owner's text message that starts, and after the wait finishes, a return without us.
const RETURN_WORDS = "Return krimonai.ton"
/// major * 10000 + minor * 100 + patch
const VERSION = 10001

/// global_id of the network we run on (config param 19): -239 mainnet, -3 testnet.
fun currentGlobalId(): int {
    return blockchain.configParam(19)!.beginParse().loadInt(32);
}

// ---------- Entry points ----------

fun onInternalMessage(in: InMessage) {
    val msg = lazy AllowedMessage.fromSlice(in.body);

    match (msg) {
        Activate => onActivate(in.senderAddress, in.valueCoins, msg),
        TopUp => onTopUp(in.senderAddress, in.valueCoins),
        Settle => onSettle(in.senderAddress, in.valueCoins, msg),
        CooperativeClose => onCooperativeClose(in.senderAddress, in.valueCoins, msg),
        RequestClose => onRequestClose(in.senderAddress, in.valueCoins),
        FinishClose => onFinishClose(in.senderAddress, in.valueCoins),
        RetryPayouts => onRetryPayouts(in.senderAddress, in.valueCoins),
        DestroyClosed => onDestroyClosed(in.senderAddress),
        ReturnStray => onReturnStray(in.senderAddress, in.valueCoins, msg),
        TextMessage => onTextMessage(in.senderAddress, in.valueCoins, msg),
        JettonNotify => onJettonNotify(in.senderAddress, in.valueCoins, msg),
        else => {
            // plain GRAM transfers without a body are refused: deposits go through TopUp
            throw Errors.UnknownOpcode;
        }
    }
}

/// A payout jetton transfer bounced from our own jetton wallet: the jettons are still ours,
/// so the amount is owed again. Referrer share goes back to pending, our shares to opsPending,
/// a refund to the owner back to `deposited - settled` (only sent at close, so CLOSED).
fun onBouncedMessage(in: InMessageBounced) {
    in.bouncedBody.skipBouncedPrefix();
    val op = in.bouncedBody.loadUint(32);
    if (op != 0x0f8a7ea5) {
        return;
    }
    val queryId = in.bouncedBody.loadUint(64);
    val amount = in.bouncedBody.loadCoins();

    var storage = Storage.load();
    if (storage.jettonWallet == null || in.senderAddress != storage.jettonWallet!) {
        return;
    }
    if (queryId == PAYOUT_REFERRER) {
        storage.referrerPending += amount;
    } else if (queryId == PAYOUT_OPS || queryId == PAYOUT_FEE) {
        storage.opsPending += amount;
    } else if (queryId == PAYOUT_REFUND) {
        storage.deposited += amount;
    }
    storage.save();
}

// ---------- Handlers ----------

fun onActivate(sender: address, value: coins, msg: Activate) {
    var storage = Storage.load();
    assert (!storage.active) throw Errors.NotActive;
    assert (!storage.isClosed()) throw Errors.NotActive;

    val params = storage.params.load();
    val limits = params.limits.load();
    val payees = params.payees.load();
    assert (
        isSignatureValid(msg.payload.hash(), msg.opSig as slice, limits.operatorKey)
    ) throw Errors.BadOperatorSignature;

    val payload = msg.payload.load();
    assert (payload.channel == contract.getAddress()) throw Errors.WrongChannel;
    assert (blockchain.now() <= payload.validUntil) throw Errors.ActivationExpired;
    // the operator signs for one network only: one key may serve mainnet and testnet
    assert (payload.globalId == currentGlobalId()) throw Errors.WrongNetwork;

    assert (params.referrerBps <= params.feeBps) throw Errors.BadParams;
    assert (params.feeBps <= MAX_FEE_BPS) throw Errors.BadParams;
    assert (params.closeTimeout <= MAX_CLOSE_TIMEOUT) throw Errors.BadParams;
    if (payees.referrer != null) {
        assert (payees.referrer! != params.owner) throw Errors.BadParams;
    } else {
        assert (params.referrerBps == 0) throw Errors.BadParams;
    }

    assert (value >= STORAGE_RESERVE) throw Errors.NotEnoughValue;

    if (params.jettonMaster == null) {
        assert (payload.jettonWallet == null) throw Errors.BadParams;
        // everything above the storage reserve is the first deposit
        val firstDeposit = value - STORAGE_RESERVE;
        assert (firstDeposit <= limits.maxDeposit) throw Errors.DepositCap;
        storage.deposited = firstDeposit;
    } else {
        // jetton channel: the attached GRAM is the storage reserve only; jettons come by notification
        assert (payload.jettonWallet != null) throw Errors.BadParams;
        storage.jettonWallet = payload.jettonWallet;
    }

    storage.active = true;
    storage.save();
}

fun onTopUp(sender: address, value: coins) {
    var storage = Storage.load();
    val params = storage.params.load();
    assert (sender == params.owner) throw Errors.WrongSender;
    assert (storage.active) throw Errors.NotActive;
    assert (storage.closeRequestedAt == 0) throw Errors.Closing;
    assert (params.jettonMaster == null) throw Errors.WrongAsset;

    assert (value >= MIN_TOPUP) throw Errors.NotEnoughValue;

    val newDeposit = storage.deposited + (value - TOPUP_COST);
    assert (newDeposit <= params.limits.load().maxDeposit) throw Errors.DepositCap;
    storage.deposited = newDeposit;
    storage.save();
}

fun onJettonNotify(sender: address, value: coins, msg: JettonNotify) {
    var storage = Storage.load();
    // anyone can send transfer_notification: only our own jetton wallet is trusted
    assert (storage.jettonWallet != null) throw Errors.WrongSender;
    assert (sender == storage.jettonWallet!) throw Errors.WrongSender;

    val params = storage.params.load();
    val newDeposit = storage.deposited + msg.jettonAmount;
    val accepted = storage.active && storage.closeRequestedAt == 0 &&
        msg.transferInitiator != null &&
        msg.transferInitiator! == params.owner &&
        newDeposit <= params.limits.load().maxDeposit;

    if (accepted) {
        storage.deposited = newDeposit;
        storage.save();
        return;
    }

    // a notification cannot bounce jettons: send them back to whoever sent them
    if (msg.transferInitiator != null) {
        sendJettons(
            storage.jettonWallet!,
            msg.transferInitiator!,
            msg.jettonAmount,
            PAYOUT_DEPOSIT_RETURN,
            0,
            params.operatorAddress,
            SEND_MODE_CARRY_ALL_REMAINING_MESSAGE_VALUE,
        );
    }
}

fun onSettle(sender: address, value: coins, msg: Settle) {
    var storage = Storage.load();
    val params = storage.params.load();
    assert (sender == params.operatorAddress) throw Errors.WrongSender;
    assert (storage.active) throw Errors.NotActive;
    params.checkSessionSignature(msg.voucher.hash(), msg.sessionSig as slice);

    val voucher = msg.voucher.load();
    assert (voucher.channel == contract.getAddress()) throw Errors.WrongChannel;
    assert (voucher.cumulative > storage.settled) throw Errors.NotAboveSettled;
    assert (voucher.cumulative <= storage.deposited) throw Errors.AboveDeposit;

    val delta = voucher.cumulative - storage.settled;
    storage.settled = voucher.cumulative;

    val isJetton = params.jettonMaster != null;
    if (isJetton) {
        assert (value >= 3 * JETTON_PAYOUT_VALUE + OPERATOR_GAS) throw Errors.NotEnoughValue;
    }

    // keep everything that was on the channel before this message, minus native payouts
    val nativeBefore = contract.getOriginalBalance() - value;
    val nativePaid = storage.payOut(params, delta, false, sender);
    storage.save();

    // gas of owner messages comes out of the storage reserve; if it is used up, the operator's
    // GRAM covers the difference instead of blocking the settlement
    reserveGramsOnBalance(max(0, nativeBefore - nativePaid), RESERVE_MODE_EXACT_AMOUNT);
    // the rest of the operator's GRAM goes back to the operator
    val excess = createMessage({ bounce: BounceMode.NoBounce, dest: params.operatorAddress, value: 0 });
    excess.send(SEND_MODE_CARRY_ALL_BALANCE | SEND_MODE_IGNORE_ERRORS);
}

fun onCooperativeClose(sender: address, value: coins, msg: CooperativeClose) {
    var storage = Storage.load();
    val params = storage.params.load();
    assert (sender == params.operatorAddress) throw Errors.WrongSender;
    assert (storage.active) throw Errors.NotActive;
    params.checkSessionSignature(msg.voucher.hash(), msg.sessionSig as slice);

    val voucher = msg.voucher.load();
    assert (voucher.channel == contract.getAddress()) throw Errors.WrongChannel;
    assert (voucher.cumulative >= storage.settled) throw Errors.NotAboveSettled;
    assert (voucher.cumulative <= storage.deposited) throw Errors.AboveDeposit;

    if (params.jettonMaster != null) {
        assert (value >= 4 * JETTON_PAYOUT_VALUE + OPERATOR_GAS) throw Errors.NotEnoughValue;
    }

    val delta = voucher.cumulative - storage.settled;
    storage.settled = voucher.cumulative;
    storage.finalize(params, delta, sender, value);
}

fun onRequestClose(sender: address, value: coins) {
    var storage = Storage.load();
    val params = storage.params.load();
    assert (sender == params.owner) throw Errors.WrongSender;
    assert (storage.active) throw Errors.NotActive;
    assert (storage.closeRequestedAt == 0) throw Errors.Closing;

    storage.closeRequestedAt = blockchain.now();
    storage.save();
}

fun onFinishClose(sender: address, value: coins) {
    var storage = Storage.load();
    val params = storage.params.load();
    assert (storage.active) throw Errors.NotActive;
    assert (storage.closeRequestedAt != 0) throw Errors.NotClosing;

    if (sender == params.owner) {
        assert (
            blockchain.now() >= storage.closeRequestedAt + params.closeTimeout
        ) throw Errors.TimeoutNotReached;
    } else {
        assert (sender == params.operatorAddress) throw Errors.WrongSender;
    }

    if (params.jettonMaster != null) {
        assert (value >= 3 * JETTON_PAYOUT_VALUE + OPERATOR_GAS) throw Errors.NotEnoughValue;
    }

    storage.finalize(params, 0, sender, value);
}

/// Words instead of a code, so that the owner can return the money from any wallet without the site:
/// the first message works as RequestClose, the next one as FinishClose (refused before the time).
fun onTextMessage(sender: address, value: coins, msg: TextMessage) {
    assert (
        msg.text.remainingRefsCount() == 0 && msg.text.bitsEqual(RETURN_WORDS.beginParse())
    ) throw Errors.UnknownOpcode;

    val storage = Storage.load();
    // FinishClose is open to the operator at any time; the words are the owner's only
    assert (sender == storage.params.load().owner) throw Errors.WrongSender;
    if (storage.closeRequestedAt == 0) {
        onRequestClose(sender, value);
    } else {
        onFinishClose(sender, value);
    }
}

/// Jettons that the channel never counted, always to the owner. The caller's GRAM pays for it:
/// only what came with this message is sent on, so the deposit and the reserve stay.
fun onReturnStray(sender: address, value: coins, msg: ReturnStray) {
    val storage = Storage.load();
    val params = storage.params.load();
    assert (sender == params.owner || sender == params.operatorAddress) throw Errors.WrongSender;
    assert (msg.amount > 0) throw Errors.BadParams;
    assert (value >= JETTON_PAYOUT_VALUE + OPERATOR_GAS) throw Errors.NotEnoughValue;

    if (params.jettonMaster != null) {
        // Before Activate the counted wallet is unknown: USDT returned while its notification is
        // on the way would be counted as a deposit and already be gone.
        assert (storage.jettonWallet != null) throw Errors.NotActive;
        if (msg.jettonWallet == storage.jettonWallet!) {
            assert (storage.isClosed()) throw Errors.NotClosed;
            assert (storage.nothingOwed()) throw Errors.PayoutsPending;
            // The owner waits, as with DestroyClosed: a payout of the close may still bounce.
            assert (
                sender == params.operatorAddress ||
                blockchain.now() >= storage.closeRequestedAt + params.closeTimeout
            ) throw Errors.TimeoutNotReached;
        }
    }

    sendJettons(
        msg.jettonWallet,
        params.owner,
        msg.amount,
        PAYOUT_STRAY,
        0,
        sender,
        SEND_MODE_CARRY_ALL_REMAINING_MESSAGE_VALUE,
    );
}

fun onRetryPayouts(sender: address, value: coins) {
    var storage = Storage.load();
    val params = storage.params.load();
    assert (sender == params.owner || sender == params.operatorAddress) throw Errors.WrongSender;
    assert (storage.isClosed()) throw Errors.NotClosed;

    val refund = storage.deposited - storage.settled;
    val referrerOwed = storage.referrerPending; // stays 0 without a referrer
    var transfers = 0;
    if (refund > 0) {
        transfers += 1;
    }
    if (storage.opsPending > 0) {
        transfers += 1;
    }
    if (referrerOwed > 0) {
        transfers += 1;
    }
    assert (transfers > 0) throw Errors.NothingPending;
    assert (value >= transfers * JETTON_PAYOUT_VALUE + OPERATOR_GAS) throw Errors.NotEnoughValue;

    val nativeBefore = contract.getOriginalBalance() - value;
    // opsPending and referrerPending are sent in full (close mode), then the refund
    storage.payOut(params, 0, true, sender);
    storage.sendRefund(params, sender);
    storage.save();

    reserveGramsOnBalance(nativeBefore, RESERVE_MODE_EXACT_AMOUNT);
    val excess = createMessage({ bounce: BounceMode.NoBounce, dest: sender, value: 0 });
    excess.send(SEND_MODE_CARRY_ALL_BALANCE | SEND_MODE_IGNORE_ERRORS);
}

fun onDestroyClosed(sender: address) {
    val storage = Storage.load();
    val params = storage.params.load();
    assert (storage.isClosed()) throw Errors.NotClosed;
    if (sender == params.owner) {
        // fallback if the gateway is gone: the owner may destroy after the close timeout
        assert (
            blockchain.now() >= storage.closeRequestedAt + params.closeTimeout
        ) throw Errors.TimeoutNotReached;
    } else {
        assert (sender == params.operatorAddress) throw Errors.WrongSender;
    }
    assert (storage.nothingOwed()) throw Errors.PayoutsPending;

    val rest = createMessage({ bounce: BounceMode.NoBounce, dest: params.owner, value: 0 });
    rest.send(SEND_MODE_CARRY_ALL_BALANCE | SEND_MODE_DESTROY);
}

// ---------- Internals ----------

/// The gateway holds the session key (one per channel). It is fixed for the life of the channel:
/// if the owner could replace it, vouchers we already hold would stop working.
fun ChannelParams.checkSessionSignature(self, hash: uint256, signature: slice) {
    assert (
        isSignatureValid(hash, signature, self.limits.load().sessionKey)
    ) throw Errors.BadSessionSignature;
}

/// Split `delta` and send payouts (contracts-spec 5). Returns the GRAM paid out of the channel
/// (native channels only; jetton payouts carry operator GRAM as gas).
/// `excessesTo` gets the unused GRAM of jetton transfers: whoever sent this message paid for it.
fun Storage.payOut(
    mutate self,
    params: ChannelParams,
    delta: coins,
    isClose: bool,
    excessesTo: address,
): coins {
    val payees = params.payees.load();
    val cost = delta * BPS / (BPS + params.feeBps);
    val fee = delta - cost;
    val refShare = (payees.referrer == null) ? 0 : cost * params.referrerBps / BPS;
    val ourShare = fee - refShare;

    self.referrerPending += refShare;
    var refPayout = 0;
    if (payees.referrer != null && self.referrerPending > 0) {
        if (isClose || self.referrerPending >= params.limits.load().minReferrerPayout) {
            refPayout = self.referrerPending;
            self.referrerPending = 0;
        }
    }

    val opsPayout = cost + self.opsPending;
    self.opsPending = 0;

    if (params.jettonMaster == null) {
        sendGrams(payees.opsWallet, opsPayout);
        sendGrams(payees.feeWallet, ourShare);
        if (refPayout > 0) {
            sendGramsWithComment(payees.referrer!, refPayout, payees.referrerComment);
        }
        return opsPayout + ourShare + refPayout;
    }

    val jw = self.jettonWallet!;
    if (opsPayout > 0) {
        sendJettons(
            jw,
            payees.opsWallet,
            opsPayout,
            PAYOUT_OPS,
            JETTON_PAYOUT_VALUE,
            excessesTo,
            SEND_MODE_PAY_FEES_SEPARATELY,
        );
    }
    if (ourShare > 0) {
        sendJettons(
            jw,
            payees.feeWallet,
            ourShare,
            PAYOUT_FEE,
            JETTON_PAYOUT_VALUE,
            excessesTo,
            SEND_MODE_PAY_FEES_SEPARATELY,
        );
    }
    if (refPayout > 0) {
        sendJettons(
            jw,
            payees.referrer!,
            refPayout,
            PAYOUT_REFERRER,
            JETTON_PAYOUT_VALUE,
            excessesTo,
            SEND_MODE_PAY_FEES_SEPARATELY,
            payees.referrerComment,
        );
    }
    return 0;
}

/// Pay the last delta and everything pending, refund the rest to the owner.
/// GRAM channel: destroy, all GRAM to the owner.
/// Jetton channel: go to CLOSED and keep the GRAM that was on the channel, so a bounced
/// transfer finds the contract; the caller's unused GRAM goes back to the caller.
fun Storage.finalize(
    mutate self,
    params: ChannelParams,
    delta: coins,
    sender: address,
    value: coins,
) {
    val nativeBefore = contract.getOriginalBalance() - value;
    self.payOut(params, delta, true, sender);

    if (params.jettonMaster == null) {
        // all remaining GRAM (unspent deposit, storage reserve) goes to the owner
        val rest = createMessage({ bounce: BounceMode.NoBounce, dest: params.owner, value: 0 });
        rest.send(SEND_MODE_CARRY_ALL_BALANCE | SEND_MODE_DESTROY);
        self.closeRequestedAt = 0;
        self.active = false;
        self.save();
        return;
    }

    self.sendRefund(params, sender);
    self.active = false;
    self.closeRequestedAt = blockchain.now(); // CLOSED since
    self.save();

    reserveGramsOnBalance(nativeBefore, RESERVE_MODE_EXACT_AMOUNT);
    val excess = createMessage({ bounce: BounceMode.NoBounce, dest: sender, value: 0 });
    excess.send(SEND_MODE_CARRY_ALL_BALANCE | SEND_MODE_IGNORE_ERRORS);
}

/// Jetton channel: send `deposited - settled` to the owner and mark it paid.
/// A bounce adds it back to `deposited` (onBouncedMessage).
fun Storage.sendRefund(mutate self, params: ChannelParams, excessesTo: address) {
    val refund = self.deposited - self.settled;
    if (refund <= 0) {
        return;
    }
    sendJettons(
        self.jettonWallet!,
        params.owner,
        refund,
        PAYOUT_REFUND,
        JETTON_PAYOUT_VALUE,
        excessesTo,
        SEND_MODE_PAY_FEES_SEPARATELY,
    );
    self.deposited = self.settled;
}

fun sendGrams(dest: address, amount: coins) {
    if (amount <= 0) {
        return;
    }
    // non-bounceable: payees are wallets and may not be deployed yet
    val m = createMessage({ bounce: BounceMode.NoBounce, dest, value: amount });
    m.send(SEND_MODE_PAY_FEES_SEPARATELY);
}

/// GRAM payout with a text comment that wallets show (body = 32 zero bits + text).
fun sendGramsWithComment(dest: address, amount: coins, comment: cell?) {
    if (comment == null) {
        sendGrams(dest, amount);
        return;
    }
    if (amount <= 0) {
        return;
    }
    val m = createMessage({ bounce: BounceMode.NoBounce, dest, value: amount, body: comment! });
    m.send(SEND_MODE_PAY_FEES_SEPARATELY);
}

/// With a comment, 1 nanoGRAM is forwarded so the recipient gets a transfer notification
/// carrying the comment, which wallets show next to the jetton transfer.
fun sendJettons(
    jettonWallet: address,
    recipient: address,
    amount: coins,
    kind: int,
    gramValue: coins,
    excessesTo: address,
    mode: int,
    comment: cell? = null,
) {
    val m = createMessage({
        bounce: BounceMode.Only256BitsOfBody,
        dest: jettonWallet,
        value: gramValue,
        body: JettonTransfer {
            queryId: kind,
            jettonAmount: amount,
            transferRecipient: recipient,
            sendExcessesTo: excessesTo,
            customPayload: null,
            forwardTonAmount: (comment == null) ? 0 : 1,
            forwardPayload: (comment == null)
                ? beginCell().storeUint(0, 1).endCell().beginParse()
                : beginCell().storeUint(1, 1).storeRef(comment!).endCell().beginParse(),
        },
    });
    m.send(mode);
}

// ---------- Get-methods ----------

get fun get_channel(): ChannelState {
    val storage = Storage.load();
    val params = storage.params.load();
    return {
        owner: params.owner,
        jettonMaster: params.jettonMaster,
        jettonWallet: storage.jettonWallet,
        deposited: storage.deposited,
        settled: storage.settled,
        available: storage.deposited - storage.settled,
        referrerPending: storage.referrerPending,
        opsPending: storage.opsPending,
        closeRequestedAt: storage.closeRequestedAt,
        closeTimeout: params.closeTimeout,
        active: storage.active,
        closed: storage.isClosed(),
        sessionKey: params.limits.load().sessionKey,
        feeBps: params.feeBps,
        referrerBps: params.referrerBps,
    };
}

/// 10000 = 1.0.0
get fun get_version(): int {
    return VERSION;
}
