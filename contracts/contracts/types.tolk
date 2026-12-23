// KrimonAi.ton PaymentChannel: storage, messages, errors.
// Spec: docs/contracts-spec.md. Licence: FSL-1.1-ALv2.
// ---------- Errors (contracts-spec 7) ----------

enum Errors {
    NotActive = 100      // not active / already active
    WrongSender = 101    // not owner / not operator / not jettonWallet
    BadOperatorSignature = 102
    BadSessionSignature = 103
    WrongChannel = 104   // voucher or payload for another channel
    NotAboveSettled = 105
    AboveDeposit = 106
    DepositCap = 107
    Closing = 108
    TimeoutNotReached = 109
    ActivationExpired = 110
    UnknownOpcode = 111
    BadParams = 112      // fee / referrer / asset parameters invalid
    NotEnoughValue = 113 // attached GRAM below reserve or gas need
    WrongAsset = 114     // GRAM message to a jetton channel or the reverse
    NotClosing = 115
    NotClosed = 116      // retry / destroy on a channel that is not CLOSED
    NothingPending = 117 // retry with nothing owed
    PayoutsPending = 118 // destroy or return of counted jettons while something is still owed
    WrongNetwork = 119   // Activate signed for another network (global_id differs)
}

// ---------- Storage ----------

/// Fixed at creation, part of the initial data, so it defines the address.
/// The operator signs Activate for exactly this address, so these values are operator-approved.
/// Split into cells because one cell holds at most 1023 bits.
struct ChannelParams {
    owner: address
    jettonMaster: address? // null = native GRAM channel
    operatorAddress: address
    feeBps: uint16         // 1200 = 12%; 0 = fee-exempt wallet
    referrerBps: uint16    // part of feeBps for the referrer
    closeTimeout: uint32   // seconds
    nonce: uint64          // lets one owner have several channels
    limits: Cell<ChannelLimits>
    payees: Cell<Payees>
}

struct ChannelLimits {
    operatorKey: uint256
    sessionKey: uint256      // signs vouchers; made and held by the gateway, one per channel, never changes
    maxDeposit: coins
    minReferrerPayout: coins // referrer dust threshold in asset units
}

struct Payees {
    opsWallet: address
    feeWallet: address
    referrer: address?
    // Text comment body (32 zero bits + UTF-8 text) attached to every referrer payout;
    // the gateway picks the referrer's language. null = no comment. (decided 2026-12-18)
    referrerComment: cell?
}

struct Storage {
    params: Cell<ChannelParams>
    jettonWallet: address?
    deposited: coins
    settled: coins
    referrerPending: coins
    opsPending: coins // jetton payouts to us that bounced; paid with the next settlement
    // 0 = open. While active: when the owner requested the close.
    // Jetton channel after close (active = false): when it closed (state CLOSED, contracts-spec 11).
    closeRequestedAt: uint32
    active: bool
}

/// CLOSED: a jetton channel that paid out and now waits for its transfers to be confirmed.
/// While CLOSED, `deposited - settled` is the refund still owed to the owner (bounced refund).
fun Storage.isClosed(self): bool {
    return !self.active && self.closeRequestedAt != 0;
}

/// CLOSED: every payout and the refund have left.
fun Storage.nothingOwed(self): bool {
    return self.deposited == self.settled && self.opsPending == 0 && self.referrerPending == 0;
}

fun Storage.load(): Storage {
    return Storage.fromCell(contract.getData());
}

fun Storage.save(self) {
    contract.setData(self.toCell());
}

/// Initial data for a new channel: the site computes the address from this.
fun Storage.initial(params: ChannelParams): Storage {
    return {
        params: params.toCell(),
        jettonWallet: null,
        deposited: 0,
        settled: 0,
        referrerPending: 0,
        opsPending: 0,
        closeRequestedAt: 0,
        active: false,
    };
}

// ---------- Signed payloads (signature is over the cell hash) ----------

struct (0x41435456) ActivatePayload {
    // "ACTV"
    channel: address
    jettonWallet: address?
    validUntil: uint32
    globalId: int32        // network: -239 mainnet, -3 testnet; must equal config param 19
}

struct (0x56434852) Voucher {
    // "VCHR"
    channel: address
    cumulative: coins
}

struct (0x434c4f53) FinalVoucher {
    // "CLOS"
    channel: address
    cumulative: coins
}

// ---------- Incoming messages ----------

struct (0x4b430001) Activate {
    opSig: bits512
    payload: Cell<ActivatePayload>
}

struct (0x4b430002) TopUp {}

struct (0x4b430003) Settle {
    sessionSig: bits512
    voucher: Cell<Voucher>
}

struct (0x4b430004) CooperativeClose {
    sessionSig: bits512
    voucher: Cell<FinalVoucher>
}

// 0x4b430005 was RotateSessionKey, removed 2026-12-19 (contracts-spec 4.6); do not reuse.

struct (0x4b430006) RequestClose {}

struct (0x4b430007) FinishClose {}

/// CLOSED jetton channel: send again every payout and refund that bounced.
struct (0x4b430008) RetryPayouts {}

/// CLOSED jetton channel: nothing is owed any more; destroy, the GRAM goes to the owner.
struct (0x4b430009) DestroyClosed {}

/// Jettons on the channel that it never counted (sent by mistake, before Activate, or a bounced
/// return) go to the owner. `jettonWallet` is the channel's own wallet of that jetton.
struct (0x4b43000a) ReturnStray {
    jettonWallet: address
    amount: coins
}

/// A text message as wallets send it: 32 zero bits and the words.
/// `Return krimonai.ton` from the owner: RequestClose, and FinishClose once the wait is over.
struct (0x00000000) TextMessage {
    text: RemainingBitsAndRefs
}

// ---------- Jetton messages (TEP-74) ----------

type JettonForwardPayload = RemainingBitsAndRefs

struct (0x7362d09c) JettonNotify {
    queryId: uint64
    jettonAmount: coins
    transferInitiator: address?
    forwardPayload: JettonForwardPayload
}

struct (0x0f8a7ea5) JettonTransfer {
    queryId: uint64
    jettonAmount: coins
    transferRecipient: address
    sendExcessesTo: address?
    customPayload: cell?
    forwardTonAmount: coins
    forwardPayload: JettonForwardPayload
}

// queryId of our outgoing jetton transfers says what the payout was (used on bounce)
const PAYOUT_OPS = 1
const PAYOUT_FEE = 2
const PAYOUT_REFERRER = 3
const PAYOUT_REFUND = 4
const PAYOUT_DEPOSIT_RETURN = 5
const PAYOUT_STRAY = 6

// ---------- Get-method reply ----------

struct ChannelState {
    owner: address
    jettonMaster: address?
    jettonWallet: address?
    deposited: coins
    settled: coins
    available: coins
    referrerPending: coins
    opsPending: coins
    closeRequestedAt: uint32
    closeTimeout: uint32
    active: bool
    closed: bool
    sessionKey: uint256
    feeBps: uint16
    referrerBps: uint16
}
