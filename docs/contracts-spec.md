# KrimonAi.ton — Contracts specification (Tolk)

Status: draft v0.2, 2026-12-17; implementation v0.1 in section 11. Labels: **decided** (owner decision), **docs** (confirmed in docs.ton.org), **proposal** (our design, open for Denis), **verify** (must be checked in tests).
Language: Tolk (decided). Toolchain: Acton (official), Blueprint as fallback. Licence: FSL-1.1-ALv2 (decided 2026-12-18, was Apache-2.0).

## 0. Summary

**One contract: `PaymentChannel`.** (decided 2026-12-17) The earlier draft had three (PaymentChannel, FeeSplitter, ReferralRegistry). The channel can split each settlement itself, and referral dust can wait inside the channel, so the other two are not needed for the MVP. One contract means less gas per settlement (no extra hop), a smaller audit and fewer failure modes. Ops is an ordinary wallet; treasury is a plain address from our treasury wallet, only Denis has access (decided 2026-12-18, replaces the 2-of-3 multisig of 2026-12-17).

**Reference.** Ideas from `ton-blockchain/payment-channels` (FunC, 2022): signed states, top up, cooperative and unilateral close with a grace period. That repository has **no licence file**, so we take design ideas only and write our own code. Our channel is simpler: one-way (user pays, we receive), one signer for payments (the session key), no conditional payments.

**Channel never closes by itself (decided 2026-12-17).** A user can deposit and forget: the channel stays open for weeks. Only the user closes it (cooperative close from the site, or forced close). Settlement (paying us from the deposit) does not touch the user's remaining balance.

**Settlement trigger (decided 2026-12-17):** the gateway settles when the unsettled amount reaches a threshold (proposal 1 USD equivalent), when the user closes, or when a `RequestClose` is seen. No daily settlement: referrers and we wait until the threshold; that is accepted. Our risk is bounded by the threshold.

## 1. Roles and keys

| Role | What it is | Can do |
|---|---|---|
| `owner` | User's wallet address | Deploy, top up, request close, finish close. |
| `session key` | Ed25519 key made and held by the gateway, one per channel, fixed for its life (decided 2026-12-18, confirmed 2026-12-19; site and API share it) | Sign vouchers and the cooperative close. Never moves money by itself. |
| `operator` | Our settlement wallet address + operator public key | Authorises channel creation (signature), submits vouchers, closes cooperatively, pays gas for those. |
| `ops wallet` | Our wallet | Receives provider cost (and the treasury share of GRAM channels, to swap). |
| `treasury` | our treasury wallet address (plain wallet, no multisig) | Receives the fee share of USDT channels directly at each settlement; the fee share of GRAM channels arrives as USDT after the ops wallet swaps it. |
| `referrer` | Referrer's wallet, optional | Receives its share directly. |

## 2. Lifecycle

```
            deploy + Activate (operator-signed params)
 (none) ───────────────────────────────────────────► OPEN
 OPEN  ── TopUp / JettonNotify ─► OPEN (deposit grows, capped)
 OPEN  ── Settle(voucher) ─► OPEN (payouts sent)
 OPEN  ── CooperativeClose(final voucher) ─► GRAM: destroyed (refund) | jetton: CLOSED
 OPEN  ── RequestClose (owner) ─► CLOSING (timer starts)
 CLOSING ── Settle(voucher) ─► CLOSING (operator may still settle)
 CLOSING ── FinishClose (owner after timer, or operator any time) ─► GRAM: destroyed | jetton: CLOSED
 CLOSED ── bounce of a payout or refund ─► CLOSED (amount owed again)
 CLOSED ── RetryPayouts (owner or operator) ─► CLOSED (owed transfers sent again)
 CLOSED ── DestroyClosed (operator; owner after timeout), nothing owed ─► destroyed (GRAM to owner)
```
CLOSED exists only for jetton (USDT) channels (decided 2026-12-18, variant B): see 4.9.

## 3. Storage

```tolk
struct ChannelParams {          // fixed at creation, signed by operator
    owner: address
    asset: Asset                // native GRAM or a jetton master from the allow-list
    sessionKey: uint256
    operator: address
    operatorKey: uint256
    opsWallet: address
    feeWallet: address          // treasury for USDT channels, ops wallet for GRAM channels (swap to USDT)
    referrer: address?          // null = no referrer
    referrerComment: cell?      // text comment on referrer payouts (32 zero bits + UTF-8); null = none
    feeBps: uint16              // 1200 = 12%
    referrerBps: uint16         // part of feeBps for the referrer, default 200 = 2%; feeBps - referrerBps to us
    maxDeposit: coins           // cap in asset units (100 USD at creation), decided limit
    closeTimeout: uint32        // seconds, 86 400 (24 h), decided 2026-12-17
    nonce: uint64               // lets one owner have several channels (web / API, re-open)
}

struct Storage {
    params: Cell<ChannelParams>
    jettonWallet: address?      // channel's own jetton wallet (jetton channels)
    deposited: coins            // total ever deposited
    settled: coins              // total cumulative amount already paid out
    referrerPending: coins      // referrer dust kept until worth sending
    closeRequestedAt: uint32    // 0 = open
    active: bool                // set by Activate
}
```

The contract address is derived from code + initial data. Initial data holds `params` and zeros, so each (owner, asset, nonce, …) gives a distinct, predictable address that the site computes before deploy (docs: addresses come from StateInit).

`Asset`: `native` or `jetton { master: address }`. Allow-list (MVP): GRAM and official USDT master `EQCxE6mUtQJKFnGfaROTKOt1lZbDiiX1kCixRv7Nw2Id_sDs`. The allow-list lives in the gateway; the operator signature (4.1) is what enforces it on-chain.

## 4. Messages

Opcodes below are placeholders; final values = CRC32 of the TL-B constructor, fixed at implementation. All operator- and session-signed data is a separate cell (signature over its hash; cheap, docs: "signed data as cell").

### 4.1 `Activate` (sent by the user's wallet together with StateInit)

```
activate#0001 opSig:bits512 payload:^ActivatePayload = InMsg;
_ tag:uint32 = 0x41435456 channel:address jettonWallet:(Maybe address) validUntil:uint32 globalId:int32 = ActivatePayload;
```
- `opSig` = operator signature over `ActivatePayload`. The payload names this channel's own address, so a signature cannot be reused for another channel. (docs pattern: "server-controlled operations", telemint)
- `globalId` (version 1.0.1) is the network the operator signs for: `-239` mainnet, `-3` testnet. The contract reads its own network from config param 19 and refuses a different value (`WrongNetwork` 119). So one operator key can serve both networks and a signature never works on the other one. The code, and so the code hash, is the same on both networks. The Activate body is unchanged: `0x4b430001`, `opSig:bits512`, ref to the payload cell; the signature is over the payload cell hash.
- Checks: not active yet; `validUntil ≥ now`; `globalId` equals the network; signature valid for `operatorKey`; `channel == contract address`; `referrerBps ≤ feeBps`; `referrer != owner`.
- Effects: `active = true`; store `jettonWallet` (computed off-chain by the gateway from the jetton master; docs: "manual wallet management" — the jetton wallet cannot be in StateInit because it depends on the channel address).
- The attached GRAM: for native channels everything above the storage reserve counts as the first deposit; for jetton channels it is the gas/storage reserve only.
- Why the operator signs: it fixes `feeBps`, `referrerBps`, `opsWallet`, `feeWallet`, `maxDeposit` and the asset. Without it a user could deploy a channel with a 12% referrer share to their own second wallet, or with a fake asset.

### 4.2 `TopUp` (GRAM channels)

```
top_up#0002 = InMsg;   // value minus TOPUP_COST is the deposit
```
- 1.0.1: `value` must be at least `MIN_TOPUP` = 0.01 GRAM (else `NotEnoughValue` 113, the message bounces if the wallet set the bounce flag); `TOPUP_COST` = 0.005 GRAM is kept out of `deposited`. The owner's TopUp gas comes out of the channel balance; counting `value − TOPUP_COST` keeps `balance ≥ deposited − settled` whatever the owner sends, so a settlement of the whole deposit always works (F2 closed). Measured TopUp gas is below 0.005 GRAM.
- Jetton (USDT) deposits have no minimum: a jetton deposit is a jetton transfer that costs the sender the transfer fees and a notification of at least the forward amount, and the channel's GRAM does not stand behind jetton `deposited`, so a flood cannot block a settlement. A dust deposit only costs the sender.
- Sender must be `owner`. State must be OPEN and active.
- `deposited + value ≤ maxDeposit`, otherwise the whole message bounces (money returns).

### 4.3 `JettonNotify` (jetton channels: deposit and top up)

```
transfer_notification#7362d09c query_id:uint64 amount:Coins sender:address forward_payload:(Either Cell ^Cell) = InMsg;  // docs: TEP-74
```
- Accept only if `in.senderAddress == jettonWallet` (docs: anyone can forge this message; check the sender).
- `sender` (the jetton transfer initiator) must be `owner`; state OPEN; cap respected.
- On any failure the contract **sends the jettons back** to `sender` (a jetton transfer from `jettonWallet`), because a jetton notification cannot bounce money by itself. (verify: gas for the refund comes from the notification's forward amount; the site sets `forward_ton_amount` ≥ refund cost)

### 4.4 `Settle` (operator)

```
settle#0003 sessionSig:bits512 voucher:^Voucher = InMsg;
_ tag:uint32 = 0x56434852 channel:address cumulative:Coins = Voucher;
```
- Sender must be `operator`. State OPEN or CLOSING.
- `sessionSig` valid for `sessionKey`; `voucher.channel == contract address` (no cross-channel replay).
- `cumulative > settled` and `cumulative ≤ deposited` (otherwise reject: a voucher can never take more than was deposited).
- `delta = cumulative - settled`; `settled = cumulative`; then payouts (section 5).
- Replay is impossible: `cumulative` only grows; an old voucher has `cumulative ≤ settled`.

### 4.5 `CooperativeClose` (operator)

```
coop_close#0004 sessionSig:bits512 final:^FinalVoucher = InMsg;
_ tag:uint32 = 0x434c4f53 channel:address cumulative:Coins = FinalVoucher;
```
- The gateway signs the final voucher with the session key when the user presses Close: **no wallet popup**. The different tag means a normal voucher can never be used as a close.
- Same checks as `Settle` but `cumulative ≥ settled` is allowed (nothing new to pay).
- Effects: settle the delta, pay the referrer everything pending, refund `deposited - settled` to `owner`. GRAM channel: all remaining GRAM to `owner` with mode "carry all balance + destroy". Jetton channel: jetton transfers, then state CLOSED (4.9); the operator's unused GRAM comes back to the operator. Gas: paid by operator (decided; confirmed 2026-12-19 with a gateway-side abuse guard, architecture 3.3: no contract change, the final voucher may include the close gas for a wallet that opens and closes without paid requests).

### 4.6 `RotateSessionKey` — removed (decided 2026-12-19)

The gateway holds the session key, so a new device needs no rotation, and an owner who could change the key could cancel vouchers we already hold (section 12, F1). The key is now a fixed parameter of the channel. Opcode `0x4b430005` is not reused. If a gateway key leaks: the gateway closes the channel cooperatively and the user opens a new one; the leaked key alone can do nothing, because only the operator wallet may send vouchers. A browser-held key ("strict mode") would be a new contract version.

### 4.7 `RequestClose` and `FinishClose`

```
request_close#0006 = InMsg;   // owner
finish_close#0007 = InMsg;    // owner after timeout, or operator any time
```
- `RequestClose`: owner only, state OPEN → CLOSING, `closeRequestedAt = now`. Top ups are rejected from now on.
- During CLOSING the operator can `Settle` its latest voucher (the gateway watches every channel for this).
- `FinishClose`: owner if `now ≥ closeRequestedAt + closeTimeout`, or operator at any time. Pays pending referrer share, refunds the rest to `owner`; GRAM channel is destroyed, jetton channel goes to CLOSED (4.9). Owner pays gas for a forced close (decided).

### 4.9 CLOSED (jetton channels) — `RetryPayouts`, `DestroyClosed`

```
retry_payouts#0008 = InMsg;   // owner or operator, state CLOSED
destroy_closed#0009 = InMsg;  // operator; owner after closeTimeout; state CLOSED
```
- Why: a jetton channel that destroyed itself right after sending its transfers could not receive a bounce, so jettons from a failed transfer would stay in its jetton wallet with nobody able to move them.
- At close a jetton channel keeps its GRAM (storage reserve), sets `active = false`, `closeRequestedAt = now` (= closed since) and marks the refund paid (`deposited = settled`).
- A bounced transfer from our own jetton wallet makes the amount owed again: refund → `deposited` (so `available` = refund owed), ops and fee shares → `opsPending`, referrer share → `referrerPending`.
- `RetryPayouts`: sends everything owed again (ops wallet, referrer, owner). Attach 0.05 GRAM per transfer + 0.02; unused GRAM returns to the sender. Fails with 117 if nothing is owed.
- `DestroyClosed`: only when nothing is owed (else 118). The gateway sends it once the close transfers are confirmed; the owner may send it after `closeTimeout` if the gateway is gone. All GRAM goes to `owner`.
- In CLOSED every other message fails (`NotActive`); a jetton deposit is sent back. GRAM channels are unchanged: a GRAM payout is non-bounceable and cannot get stuck.

### 4.8 Get-methods

`get_channel()` returns params and state (owner, asset, jettonWallet, deposited, settled, available = deposited − settled, referrerPending, opsPending, closeRequestedAt, closeTimeout, active, closed, session keys). In CLOSED, `available` is the refund still owed. The site and gateway read balances only from here.

## 5. Settlement split

For `delta` (asset units), all integer maths, rounding down, remainder to us:

```
cost      = delta * 10000 / (10000 + feeBps)        // provider cost + overhead (see note)
fee       = delta - cost                            // 12% of cost
refShare  = referrer == null ? 0 : cost * referrerBps / 10000
ourShare  = fee - refShare
```
Payouts: `cost → opsWallet`, `ourShare → feeWallet`, `refShare → referrer` (or into `referrerPending`, below).

**Fee-exempt channels (decided 2026-12-17).** `feeBps = 0` is valid: the operator signs it for wallets on the gateway's fee-exempt list (architecture 3.4.1). Then `fee = 0`, all of `delta` goes to `opsWallet`, and the contract sends no zero-value payouts. `Activate` requires `referrerBps = 0` and no referrer when `feeBps = 0` (follows from `referrerBps ≤ feeBps`).

**Price formula (decided 2026-12-17): `(upstream + overhead) × 1.12`.** The contract cannot see the provider's price, so it derives the split from the charged amount. That only works if every charge is `(upstream cost + overhead) × 1.12`, i.e. overhead also carries the 12%. The alternative (`upstream × 1.12 + overhead`, as written in architecture 4.4) needs the gateway to declare the cost part in each settlement, which the user cannot verify on-chain. Architecture 4.4 now uses `(upstream + overhead) × 1.12`; the difference for the user is 12% of the overhead, i.e. fractions of a cent.

**Referrer payout at every settlement (decided 2026-12-18, replaces the dust thresholds below).** The gateway signs `minReferrerPayout = 0` for every new channel, so the referrer gets its share at each settlement, nothing waits. Cost: one more transfer per settlement (~0.0015 GRAM for USDT), paid by us. The mechanism stays in the code (a bounced referrer payout still returns to `referrerPending`).

**Referrer payout comment (decided 2026-12-18).** Every referrer payout carries a text comment with no user code, e.g. "Referral income from krimonai.ton" / "Реферальный доход сервиса krimonai.ton" / "krimonai.ton 推荐收益"; the gateway picks the referrer's language (default English) and signs it into `Payees.referrerComment` at Activate. GRAM payout: the comment is the message body. Jetton payout: `forward_ton_amount = 1` nanoGRAM and the comment in `forward_payload`, so the referrer's wallet shows it. Payouts to us carry no comment. Extra cost per settlement (emulator): GRAM ~0.00002 GRAM, USDT ~0.0002 GRAM.

**Referrer dust (decided 2026-12-17; superseded 2026-12-18 by threshold 0).** A payout to the referrer is sent only if it is above `minReferrerPayout` (GRAM: ~0.02 GRAM; USDT: ~0.10 USDT, because a jetton transfer needs ~0.05 GRAM of gas; verify on testnet). Smaller amounts add to `referrerPending` and go out with the next settlement that crosses the threshold. At close the pending amount is always sent, whatever its size (we pay that gas once). So the referrer never loses money and we never pay more gas than the share is worth during normal operation.

**Jetton payouts.** Each payout from a jetton channel is a `transfer` from `jettonWallet` with `forward_ton_amount = 0` and excess back to the operator. The operator attaches enough GRAM for up to three transfers (verify exact gas). A failed jetton transfer bounces back to the channel's jetton wallet; the channel must then not count it as paid. (verify: handle bounced `transfer` and restore `referrerPending` / log an event)

## 6. Gas and storage

- The channel keeps a small GRAM reserve for storage rent (proposal 0.05 GRAM; verify with `getStorageFee` for our cell size and 1 year), returned at close.
- Operator messages (`Settle`, `CooperativeClose`) carry their own gas; excess returns to the operator.
- Owner messages carry their own gas; the site shows the estimate before the wallet confirmation.
- **GRAM close (found with a real wallet, 2026-12-20):** the channel sends everything to the owner, so the unused part of our 0.05 GRAM went to the person too, about 0.048 per close; many closes could drain the operator wallet. The gateway now attaches 0.01, and 0.05 only when the channel lacks GRAM for its last payments. The contract is unchanged. A new contract version could return the rest to the operator.
- Measured costs (testnet 2026-12-18, section 11): deploy + activate ~0.004 GRAM; settle GRAM ~0.002; settle USDT (3 jetton transfers) ~0.005 GRAM net. The operator still attaches 0.17 / 0.22 GRAM to jetton settle / close; the unused part returns as excess.

## 7. Error codes

| Code | Meaning |
|---|---|
| 100 | not active / already active |
| 101 | wrong sender (not owner / not operator / not jettonWallet) |
| 102 | bad operator signature |
| 103 | bad session signature |
| 104 | voucher for another channel |
| 105 | voucher amount not above settled |
| 106 | voucher above deposit |
| 107 | deposit cap exceeded |
| 108 | channel is closing |
| 109 | close timeout not reached |
| 110 | activation expired (`validUntil`) |
| 111 | unknown opcode |

The gateway maps them to the API errors in architecture 4.3.

## 8. Security notes

1. **Max loss for the user** = one request's buffer, only if the gateway cheats with the last voucher (architecture 3.3). The cap (100 USD) bounds everything else.
2. **Max loss for us** = unpaid usage between the last settled voucher and a forced close where the gateway failed to settle in time. Mitigation: settle at the threshold and the moment a `RequestClose` is seen; 24 h timeout.
3. **Session key theft** (gateway compromised): the thief can only sign vouchers that pay us, never withdraw to himself; we refund, close the channel and open a new one, or the user closes. Funds cannot go to anyone except our fixed wallets and the owner.
4. **Operator key theft**: allows creating channels with wrong fee parameters for new users only; existing channels are unaffected. Keep the operator key in a hardware-backed secret store; rotate by deploying new code version.
5. **Forged jetton notifications**: rejected by the `jettonWallet` sender check (docs).
6. **Upgradability**: none. Code is immutable; a new version is a new contract for new channels. Simpler to audit; no admin backdoor.
7. **Ordering risk (verify)**: for USDT, deploy+activate and the first jetton transfer go in one wallet transaction (two messages). The direct deploy message should land before the jetton notification (two hops), but this is not guaranteed by the protocol. If the notification arrives before `Activate`, the jettons sit in the channel's jetton wallet unaccounted. Options: (a) deploy and deposit as two steps on the site; (b) let `Activate` accept a `startDeposit` that is reconciled with the first notification. Test (a) first.
   **One confirmation (Denis, 2026-12-20, after trying (a) with a real wallet):** both messages go together, opening first. It has one hop, the USDT notification three. If the USDT is late or was not sent, the site asks for it again after 3 minutes. **Before mainnet:** a contract rule that credits or returns jettons which came before `Activate`; today they would stay in the channel's jetton wallet.

### 8.1 Can anybody change the 24 hours? (checked 2026-12-20)

- **In a channel that exists: nobody.** `closeTimeout` is in `params`, which no handler writes, and the contract has no message that replaces its code. The operator cannot start, stop or restart the wait either: only the owner sends `RequestClose`, and a second one is refused.
- **In a new channel: whoever controls the gateway or the site.** The contract does not limit the value (`uint32`, up to 136 years), and the site does not check it before the wallet asks. **Before mainnet:** (a) `Activate` refuses a `closeTimeout` above 24 hours; (b) the site reads the period, the owner and the code hash out of `stateInit` and refuses a wrong one. Neither helps against a thief who controls the site itself.
- **Words in the wallet (Denis, 2026-12-20, proposal before mainnet):** wallets show text only when a message begins with 32 zero bits, and `RequestClose` begins with its opcode, so a comment cannot be added to it. The contract could also accept a text message from the owner, such as "Return krimonai.ton", as `RequestClose` / `FinishClose`. The wallet then shows the words, and a person can start the return from any wallet without the site. Until then the site explains it in a card.
- **During the wait** the gateway may still settle, up to the whole deposit: the contract sees our signature, not whether an answer was given (12). The money can go only to our fixed wallets and the referrer.
- **Testnet** may use a shorter period (`KAI_TEST_CLOSE_TIMEOUT`, 300 to 86400 seconds). On mainnet the gateway does not start when it is set.

### 8.2 Version 1.0.0: changes before mainnet (2026-12-20, local only, not deployed)

**State:** points 1 to 5 are in the contract, 7 in the gateway, 6 in `frontend/src/check.ts`. What differs from the plan: section 13.

**Denis's answers, 2026-12-20:** 1 and 2 (24 hours, 12%): yes. 3 (words instead of a code): yes, and the way to do it must be written down in the public repo. 6 (the site checks the contract itself): "probably yes", taken as yes. 4 (jettons that nobody counted): yes, as a message of its own, and other jettons or coins sent by mistake must be returned too. 5 and 7 (version) are technical and were not asked separately.

**In the contract:**

1. **24 hours at the most.** `Activate` refuses `closeTimeout > 86400`. Shorter stays possible, for testnet.
2. **12% at the most.** `Activate` refuses `feeBps > 1200`; today it allows up to 100%. Then "never more than 12%" is a rule of the contract and not only our word.
3. **Words instead of a code.** A text message from the owner, exactly `Return krimonai.ton`: the first one works as `RequestClose`, one after the 24 hours as `FinishClose`. Too early, from somebody else or another text: refused. The wallet shows the words, and the return works from any wallet without the site. For USDT the last step still needs 0.2 GRAM attached. The steps are written for people in the README of the public repo and on the page "Withdraw without the service", in EN, RU and ZH, so that they can be found when the site is down.
4. **Jettons that nobody counted.** USDT that arrives before the contract exists cannot be noticed by any rule: there is no code yet. So a way back instead: a new message `ReturnStray { jettonWallet, amount }`, from the owner or the operator, always to the owner. Allowed in a USDT channel only when it is CLOSED and nothing is owed, so counted money cannot be touched; in a GRAM channel any time, because it counts no jettons. The reserve is protected. It also covers returns that bounced (11, known limits) and other jettons sent by mistake. `DestroyClosed` by the gateway waits until it has looked at the balance of the jetton wallet.
   - **Other jettons in a USDT channel (after Denis's answer):** allowed at any time, not only when CLOSED, because `jettonWallet` in the message is not the one the channel counts. To be attacked in the tests: a made-up wallet address, our own wallet in another spelling, the reserve.
   - **Always to the owner, also when somebody else sent them:** who sent a foreign jetton is known only from a notification, and anybody can fake one.
   - **GRAM** needs no message: a transfer without a known body is refused and comes back if it allows a bounce. Without a bounce it stays in the balance; a test must show that the owner gets it at the close.
   - **Who sends it:** for USDT the gateway by itself. For other jettons the owner, with a button on the site: if the gateway paid for each, anybody could empty our gas wallet by sending junk. (proposal)
   - **Out of reach:** what arrives after the contract is destroyed.
5. **Version.** A get-method `get_version`, and version 1.0.0, so that the site and the gateway know which code they talk to.

**In the site and the gateway:**

6. Before the wallet opens, the site reads `stateInit` itself and refuses: another code hash, another owner, a wait other than 24 hours, a fee above the one shown.
7. The gateway knows both code versions; channels on testnet with the old code live on.

**Order:** tests first (each rule: allowed, refused, attacked; text in closing, closed and gone; stray jettons with a bounce) → contract → gas measured again → second attack review → gateway and site → testnet run (yes needed) → code frozen → external audit (Denis decides, costs money) → mainnet with a limit of 100 USD.

**Not proposed:** a way to replace the code, a pause button, an admin key. Each would let us, or a thief with our key, touch people's money.

## 9. Tests (Acton, local emulator)

- Activate: valid, wrong signature, expired, wrong channel in payload, twice.
- Top up GRAM and USDT: within cap, above cap (bounce / jetton refund), from non-owner, while closing.
- Forged `transfer_notification` from a non-jetton-wallet sender.
- Settle: valid; replayed; above deposit; fee-exempt channel (`feeBps = 0`: one payout, nothing to feeWallet or referrer); from non-operator; split maths with and without referrer, rounding, dust accumulation and release.
- Cooperative close: refund exact, contract destroyed, pending referrer paid.
- Forced close: before and after timeout; operator settles during CLOSING; operator finishes early.
- Session key: the owner cannot replace it (`attack.test.tolk`, F1).
- Gas: measure each operation for GRAM and USDT channels; record in this file; confirm the 1 USD minimum.

## 10. Open questions for Denis

1. One contract instead of three (section 0). DECIDED 2026-12-17.
2. Price formula `(upstream + overhead) × 1.12` so the split is enforced on-chain (section 5). DECIDED 2026-12-17.
3. Forced-close timeout 24 h. DECIDED 2026-12-17.
4. Referrer payouts: threshold 0, the referrer is paid at every settlement, with a text comment (section 5). DECIDED 2026-12-18 (replaces thresholds 0.02 GRAM / 0.10 USDT of 2026-12-17).
5. Treasury: DECIDED 2026-12-18 (replaces the 2-of-3 multisig of 2026-12-17): a plain address from our treasury wallet. No contract change: USDT channels use it as `feeWallet`; GRAM channels use the ops wallet as `feeWallet`, which swaps GRAM → USDT and forwards to the treasury. `feeWallet` is fixed per channel at Activate, so a new treasury address applies to new channels only.

## 11. Implementation v0.1 (2026-12-17)

Code: `contracts/contracts/PaymentChannel.tolk`, `contracts/contracts/types.tolk`. Tests: `contracts/tests/` (68 passing on 2026-12-19, Acton 1.2.1 emulator; `closed.test.tolk` covers CLOSED, `attack.test.tolk` the attacks of section 12). Run `acton test` in `contracts/`.

**Differences from sections 3–7 (decided while coding; open for review):**
- Storage is split into cells (one cell holds at most 1023 bits): `ChannelParams` keeps owner, asset, operator address, fee bps, timeout, nonce; `ChannelLimits` (operator key, deposit cap, referrer dust threshold) and `Payees` (ops, fee, referrer wallets) are refs. The session key is in `ChannelLimits` since 2026-12-19, so it is part of the address and never changes.
- `minReferrerPayout` is a channel parameter signed by the operator; since 2026-12-18 the gateway sets it to 0. `Payees.referrerComment` (added 2026-12-18) is the comment on referrer payouts; tests in `tests/comment.test.tolk`.
- Opcodes: `0x4b430001`..`0x4b430009` (Activate, TopUp, Settle, CooperativeClose, (0005 removed), RequestClose, FinishClose, RetryPayouts, DestroyClosed). Signed payload tags: `ACTV`, `VCHR`, `CLOS`.
- Native channel: first deposit = attached value − 0.05 GRAM storage reserve. Owner messages that are not deposits (request close) leave their spare GRAM on the channel; it returns to the owner at close.
- `FinishClose` works only in CLOSING (owner after the timeout, operator any time). An open channel is closed cooperatively instead.
- Jetton payouts carry `queryId` = payout kind (1 ops, 2 fee, 3 referrer, 4 refund, 5 deposit return). If a payout transfer bounces, the referrer share returns to `referrerPending` and our shares to `opsPending`, paid with the next settlement; after close, a bounced refund returns to `deposited` and everything owed is sent by `RetryPayouts` (4.9).
- Jetton deposits from anyone but the owner, above the cap, or while closing are sent back to the sender.
- Extra error codes: 112 bad params, 113 not enough GRAM attached, 114 wrong asset, 115 not closing, 116 not CLOSED, 117 nothing owed, 118 payouts still owed.
- CLOSED needs no new storage fields: `active = false` with `closeRequestedAt ≠ 0` marks it, and the owed refund is `deposited − settled`.
- Operator must attach at least 0.17 GRAM to a jetton `Settle` (3 × 0.05 for transfers + 0.02) and 0.22 GRAM to a jetton close; the unused part comes back.

**Gas, contract of 2026-12-18 (current figures: section 12); emulator and testnet (testnet run 2026-12-18, `scripts/testnet-gas.tolk`, Acton 1.2.1):**

Gas units in the channel were identical on testnet and in the emulator. Testnet fees include the sending wallet's own transaction (one more tx per trace); emulator fees do not.

| Operation | Gas in channel | Fees, emulator | Fees, testnet (with wallet tx) |
|---|---|---|---|
| Deploy + Activate, GRAM | 4 748 | 0.0003 GRAM | 0.0037 GRAM |
| Deploy + Activate, jetton | 4 717 | 0.0003 GRAM | 0.0038 GRAM |
| Jetton deposit (transfer + notify) | 4 680 | 0.0015 GRAM | 0.0021 GRAM |
| Settle, GRAM, 3 payouts | 11 744 | 0.0009 GRAM | 0.0020 GRAM |
| Settle, jetton, 3 transfers | 16 122 | 0.0043 GRAM | 0.0050 GRAM |
| Cooperative close, GRAM | 12 872 | 0.0010 GRAM | 0.0017 GRAM |
| Cooperative close, jetton (to CLOSED) | 18 946 | 0.0055 GRAM | 0.0063 GRAM |
| Destroy CLOSED jetton channel | 4 525 | 0.0003 GRAM | 0.0009 GRAM |
| Settle with referrer comment, GRAM (2026-12-18) | 13 413 | 0.0011 GRAM | 0.0018 GRAM |
| Settle with referrer comment, jetton (2026-12-18) | 16 911 | 0.0046 GRAM | 0.0053 GRAM |
| Close with referrer comment, GRAM (2026-12-18) | 13 155 | 0.0011 GRAM | 0.0018 GRAM |
| Close with referrer comment, jetton (2026-12-18) | 19 992 | 0.0058 GRAM | 0.0066 GRAM |
| Storage rent, 1 year | — | — | 0.0030 GRAM (reserve 0.05) |

Testnet setup: two v5r1 wallets (`kai-owner`, `kai-operator`, mnemonics in the macOS Keychain, `wallets.toml` not committed), test jetton minted by our own test minter, referrer = operator wallet (Activate rejects referrer == owner). Fixed test seeds for the operator and session keys: testnet only.

Referrer-comment run (testnet 2026-12-18, nonces 3 and 4, threshold 0, comment "Реферальный доход сервиса krimonai.ton"): full lifecycle of both channels passed; gas in the channel again identical to the emulator. On a real network the referrer is a plain wallet: the jetton payout with a comment sends it a transfer notification carrying 1 nanoGRAM, the wallet gets no gas and that one transaction shows "compute skipped (no gas), aborted". The jettons arrive anyway; this is the usual way a wallet receives jettons with a comment. The emulator tests did not show it because their referrer is a test treasury. The script accepts exactly this failure and no other.

Confirmed on testnet: the most expensive operation (jetton close) costs ~0.0063 GRAM, a settlement well under 1 cent; the 1 USD minimum and the referrer thresholds are safe. The thresholds could go lower later (a jetton transfer costs ~0.0015 GRAM).

**Known limits (to review before audit; see also section 12):**
- ~~Jetton channel destroyed at close before its transfers are confirmed~~ — resolved 2026-12-18 by CLOSED (4.9). The gateway must send `DestroyClosed` after the close transfers are confirmed, otherwise the 0.05 GRAM reserve waits for the owner's own `DestroyClosed` after the timeout.
- A bounced deposit return (payout kind 5, jettons from a stranger or above the cap) is not tracked; such jettons would stay in the channel's jetton wallet. Same failure condition as before (too little GRAM), low risk.
- Ordering: the first jetton deposit must come after Activate (the site does deploy and deposit as two steps), otherwise the notification is rejected and the jettons stay in the channel's jetton wallet (section 8.7, option a).
- No get-method yet for the gateway to compute the address off-chain from params; the site builds the StateInit itself (same as the tests do).

## 12. Attack review (2026-12-19, Claude; tests in `contracts/tests/attack.test.tolk`)

This is our own review, not an audit. The attacks run in the emulator; the fixed contract then passed both full lifecycles on testnet (2026-12-19, below).

| No. | Finding | Who gains | State |
|---|---|---|---|
| F1 | The owner can call `RotateSessionKey` twice. The gateway's key is then neither current nor previous, so its vouchers fail (103) and usage not settled yet cannot be collected. Also breaks Withdraw all for that channel. | Owner, up to the unsettled amount (threshold about 1 USD plus requests in flight) per channel | **Fixed**: `RotateSessionKey` removed, the key is fixed (Denis, 2026-12-19) |
| F2 | Gas of owner messages comes out of the channel while the full message value counts as deposit. Many tiny top ups use up the 0.05 GRAM reserve; then a settlement of the whole deposit failed with a range error. | Nobody; it could block our last settlement | **Fixed**: the operator's GRAM covers the gap |
| F3 | In a forced USDT close, and in `RetryPayouts` by the owner, unused GRAM of the jetton transfers (about 0.0485 GRAM per transfer) went to the operator, not to the owner who attached it. | Us, by mistake | **Fixed**: it goes back to whoever sent the message |
| F4 | A closed and destroyed channel can be deployed again at the same address while the `Activate` signature is valid; `settled` starts from 0, so old vouchers fit again. | Only the operator can send them | **Gateway rule**: new nonce for every channel, never serve an address twice, short `validUntil` (10 min) |

What holds (tested): a thief with the session key alone can do nothing; with the session key and the operator wallet he can charge up to the deposit, but the money goes only to our fixed addresses and the referrer; an outsider cannot use any owner or operator message.

**Testnet run of the fixed contract (2026-12-19, observed).** Normal life: `scripts/testnet-gas.tolk`, nonce 10. Withdrawal without the service: `scripts/testnet-forced.tolk`, nonce 20, with a 60 s timer instead of 24 h. Every step passed, and gas in the channel was the same as in the emulator. Fees include the sender's wallet transaction.

| Operation | Gas in channel | Fees, testnet |
|---|---|---|
| Deploy + Activate, GRAM | 4 792 | 0.0037 GRAM |
| Deploy + Activate, jetton | 4 761 | 0.0037 GRAM |
| Jetton deposit | 4 398 | 0.0021 GRAM |
| Settle, GRAM | 13 295 | 0.0018 GRAM |
| Settle, jetton | 16 837 | 0.0053 GRAM |
| Cooperative close, GRAM | 12 316 | 0.0017 GRAM |
| Cooperative close, jetton | 19 289 | 0.0065 GRAM |
| DestroyClosed by the operator | 4 209 | 0.0009 GRAM |

Withdrawal without the service, fees paid by the owner:

| Step | GRAM channel | USDT channel |
|---|---|---|
| RequestClose | 0.0007 GRAM | 0.0007 GRAM |
| FinishClose | 0.0011 GRAM | 0.0024 GRAM |
| DestroyClosed (returns the GRAM reserve) | not needed | 0.0009 GRAM |
| **All steps** | **0.0018 GRAM** | **0.0040 GRAM** |

The owner's balance fell by 0.0030 GRAM at the USDT `FinishClose`, a little more than the trace fees, so the site says about 0.005 for all steps. Also seen on testnet: the operator still settled its last voucher after `RequestClose`; the owner got back exactly the unspent 8.88 test jettons; the operator's balance did not change when the owner finished (F3); both channels were gone at the end.

For the site:
- USDT: `FinishClose` needs at least 0.17 GRAM attached (send 0.2); about 0.1976 comes back. The wallet shows 0.2, so the screen must say that it returns.
- USDT: the GRAM reserve stays in the channel until `DestroyClosed`: 24 h more if the owner does it alone, at once if our gateway is back.
- Attach as little as possible to `RequestClose` (0.02): what is left stays in the channel until the end.

## 13. Version 1.0.0 and the second attack review (2026-12-20, Claude)

Our own review in the emulator, not an audit. **Testnet run (2026-12-20, MyTonWallet, a wait of 10 minutes):** both openings passed the site's check; top up, settlement, normal return in GRAM; return of USDT by words alone with the gateway switched off, to the last unit; then the gateway destroyed the channel and the reserve came back. Gas was the same as in the emulator. Two texts from advertising bots were refused (111) and their GRAM went back. Not run on testnet: `ReturnStray`, the words for a GRAM channel. Tests: `contracts/tests/rules.test.tolk`; 95 in all. New opcode `0x4b43000a` `ReturnStray { jettonWallet, amount }`; text messages have the opcode 0. `get_version` gives 10000 (1.0.0). Storage is laid out as before.

**1.0.1 (2026-12-21):** TopUp counts `value − TOPUP_COST` (0.005 GRAM) and needs ≥ `MIN_TOPUP` (0.01 GRAM); `ActivatePayload` gets `globalId:int32` at the end, checked against config param 19 (`WrongNetwork` 119); `get_version` gives 10001. Code hash `623a272a2c41db59aa301ab11b8d61dffc503032516fb2932450a5c20caea77d` (1.0.0 was `1f917da8…`). Storage layout unchanged. Tests: F2 now runs 500 TopUps of the minimum and `Settle(deposited)` with 0.05 GRAM passes; a top up under the minimum and an Activate for the wrong network are refused. The two gateway-fixture tests (`gateway.test.tolk`) need the fixtures renewed by `gateway/tests/contract.rs` for the new code and payload.

| No. | Finding | State |
|---|---|---|
| F5 | Before `Activate` a USDT channel does not know its own jetton wallet. An owner who returns USDT then, while its notification is on the way, would get a deposit that is counted and already gone. | **Fixed**: `ReturnStray` in a USDT channel is refused (100) before `Activate` |
| F6 | Right after a close our payout may still bounce. An owner who is faster than the bounce could take that USDT as uncounted. | **Fixed**: the owner waits `closeTimeout` after the close, as with `DestroyClosed`; the operator may at once, and the gateway does it only after the payouts had time to come back |
| F7 | `FinishClose` is open to the operator at any time, so words from the operator would skip the wait. | **Fixed**: the words work for the owner only |

Also tried, nothing found: made-up jetton wallets (the owner's wallet, the channel itself, the minter, somebody else's wallet), 50 times each: only the GRAM of the message is sent on, deposit and reserve stay; our own wallet as an anycast or variable address (the message cannot be read); other workchains; faked bounces; the words as a comment on a jetton transfer; other spellings of the words, an extra bit or cell.

Good to know:
- Words sent again before the 24 hours are refused and do not start the wait again. Wallets that send without a bounce leave that GRAM in the channel; the owner gets it at the end. **After a GRAM channel is gone, GRAM sent to its address without a bounce is lost**, so the instructions must say: stop after the second message.
- USDT: the words do not do the third step (the 0.05 GRAM reserve, `DestroyClosed`); the gateway does it, or the site's page.
- Jettons that reach a GRAM channel after it is gone can be returned: deploy the same StateInit with `ReturnStray`. For a USDT channel that is gone this does not work (F5).
- The gateway returns uncounted USDT from one cent up, tries three times, then destroys the channel.

| Operation | Gas in channel | Fees, emulator |
|---|---|---|
| Deploy + Activate, GRAM / jetton | 4 957 / 4 926 | 0.0003 GRAM |
| Settle, GRAM / jetton | 13 395 / 16 873 | 0.0010 / 0.0043 GRAM |
| Cooperative close, GRAM / jetton | 12 416 / 19 325 | 0.0009 / 0.0056 GRAM |
| Words: first message | 5 003 | 0.0003 GRAM |
| Words: last message, GRAM / jetton | 9 964 / 13 295 | 0.0007 / 0.0020 GRAM |
| ReturnStray | 5 621 | 0.0014 GRAM |
| DestroyClosed | 4 432 | 0.0003 GRAM |
| Storage rent, 1 year | | 0.0033 GRAM (reserve 0.05) |
