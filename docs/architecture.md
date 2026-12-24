# KrimonAi.ton — Architecture

Status: draft v0.2, 2026-12-17. Labels used below: **decided** (owner decision), **docs** (confirmed in official docs), **hypothesis** (our design, to be validated).

## 1. Goals

- Chat with open AI models on a `.ton` website, after connecting a TON wallet. Models come from one OpenAI-compatible upstream provider (MVP); Cocoon is a possible future upstream, not active now. (decided 2026-12-16)
- Pay-as-you-go: the user's money stays in the user's own payment channel; we take only the price of each request: the model's list price + network and payment costs + our fee. (decided; texts never say "real cost")
- Our fee: 12% on top of the provider cost. With a referrer: 10% to us, 2% to the referrer. Without: 12% to us. (decided)
- OpenAI-compatible API with API keys, usable from Dictator's "Custom (OpenAI-compatible)" provider today and as a named connector later. (decided)
- Code open for audit, not for copying: everything FSL-1.1-ALv2, contracts included (decided 2026-12-18; contracts were Apache-2.0). On-chain code is public anyway; the licence protects legally, not technically.

Non-goals for v1: Telegram bot or Mini App (decided: no Stars), multiple upstream providers at once, mobile apps, Claude/GPT models.

## 2. Components

```mermaid
flowchart LR
  U[User: Telegram browser / TON wallet browser] -->|krimonai.ton| FE[Frontend<br/>TypeScript + React<br/>TON Site, static]
  FE -->|TON Connect| W[User wallet]
  W -->|open / top up / close| CH[(PaymentChannel<br/>per user)]
  FE -->|HTTPS or ADNL<br/>chat + signed vouchers| GW[Gateway<br/>Rust, our server]
  D[Dictator / other agents] -->|HTTPS<br/>OpenAI API + API key| GW
  GW -->|HTTPS, OpenAI-compatible| UP[Upstream AI provider]
  GW -->|settle vouchers| CH
  CH -->|spent amount| FS[(FeeSplitter)]
  FS -->|provider cost| OPS[(Ops wallet)]
  FS -->|10-12%| T[(Treasury, GRAM and USDT)]
  FS -->|0-2%| R[Referrer wallet]
  OPS -->|swaps| DEX[TON DEXes]
  OPS -->|prepaid balance, topped up privately| UP
```

| Component | Where it runs | Language | Notes |
|---|---|---|---|
| Frontend | TON Site (ADNL, TON Proxy), `krimonai.ton` | TypeScript + React (Vite, static build), see 9 | Static files only; our server answers for the TON Site address (checked 2026-12-23: the DNS record is an ADNL site address, no storage bag is set). TON Connect via the official JS SDK. |
| Gateway | Our server | Rust (axum, tokio, ton-rs) | Auth, API keys, pricing, vouchers, settlement, OpenAI-compatible API. |
| Upstream adapter | Gateway module | Rust | Generic OpenAI-compatible client; base URL and key come from secrets, never from code (see 10). |
| PaymentChannel | TON | Tolk | One per user per purpose (web, API). |
| FeeSplitter | TON | Tolk | Splits each settlement. |
| ReferralRegistry | TON | Tolk | Maps user to referrer; accrues referral balances; referrer claims. |
| Database | Our server | SQLite to start | Channels, vouchers, API key hashes, usage receipts. No prompt storage. |

## 3. Payment channel (core design)

Based on TON whitepaper 5.1 (docs), simplified to a **one-way channel**: only the user pays, only we receive. (hypothesis: our contract; reference code: ton-blockchain/payment-channels, FunC, 2022, unaudited.)

### 3.1 Contract state

| Field | Meaning |
|---|---|
| `owner` | User wallet address. Can top up and close. |
| `payee` | Gateway's settlement address. Can settle vouchers. |
| `session_key` | Public key allowed to sign vouchers. Made and held by the gateway, one per channel (decided 2026-12-18, section 3.3). |
| `deposit` | Total ever deposited. |
| `settled` | Total already paid out to `payee`. |
| `seqno` | Last settled voucher number. |
| `close_requested_at` | Start of the unilateral close timer, or 0. |
| `referrer` | Optional, fixed at channel creation (from the user's referral link). |
| `referrer_share` | Referrer's share of the fee at creation, default 2% of provider cost. |

### 3.2 Voucher

`sign(session_key, { channel_address, seqno, cumulative_amount })`

`cumulative_amount` only grows. The payee can claim at most `cumulative_amount - settled`, never more than `deposit - settled`.

### 3.3 Flows

**Open (one wallet confirmation).**
1. The gateway makes a session key pair for this channel and keeps the private key in its secret store; the frontend gets the public key (decided 2026-12-18: one key per channel, held by the gateway, for site and API alike).
2. The user picks a limit, e.g. 5 TON. The frontend sends one TON Connect `sendTransaction`: deploy the channel with `owner`, `payee`, `session_key`, `referrer`, and the deposit.
3. The gateway sees the deployed channel and enables chat.

**Each request (no wallet popup).**
1. The gateway quotes `max_price` = estimated cost × 1.15 (safety buffer) × 1.12 (fee).
2. The gateway holds `max_price` in its database, at the rate of this moment. Parallel requests never use the same money.
3. The gateway serves the request, then returns a usage receipt: tokens, final price, fee, new `actual_total`.
4. The hold is replaced by the final price. Changed 2026-12-19: a voucher is signed only to settle or close, for the exact total, so a buffer can never be charged. Details: `gateway-plan.md`, slice 4.

**Settlement.** The gateway submits a voucher at about 1 USD unsettled and at close. The channel sends `cumulative - settled` to FeeSplitter. Each on-chain operation costs gas, so settlements are batched.

**Top up (decided 2026-12-17).** When the balance is short, the user tops up the **existing** channel in the same asset (one confirmation): no new deploy gas, the same session key and voucher sequence, and one close returns everything. A new channel is opened only for another asset. Top up is rejected while a unilateral close is pending; the site then offers a new channel after the close ends.

**Close.**
- Cooperative: the user presses Close; the gateway signs a final voucher for the exact `actual_total`, settles it and closes; the rest goes back to the owner at once.
- **Close gas (decided by Denis 2026-12-19):** we pay the gas of a cooperative close (testnet: ~0.0018 GRAM for a GRAM channel, ~0.0066 GRAM for USDT) from the operator wallet; it is part of the overhead in the price formula. The user gets the rest to the last unit: "no withdrawal fee". Abuse guard in the gateway only: a wallet that opens and closes channels with no paid request more than 3 times in 30 days gets the close gas added to its final voucher (taken from its refund). Opening a channel costs the user about as much gas as the close costs us, so the abuse cannot earn anything.
- **Forced close is not shortened by us (decided by Denis 2026-12-19):** when the gateway sees a `RequestClose`, it only settles its latest voucher and does not send `FinishClose`; it does not shorten the wait. (Claude's proposal to finish at once was declined.) **Since 2026-12-20 (Denis: one confirmation instead of two)** the gateway sends `FinishClose` itself once the 24 h are over, and pays its gas; the owner's own button stays for the case that the gateway is gone.
- Unilateral by owner ("forced close"): `request_close` starts a 24 h timer (decided 2026-12-17). UI: hidden in normal use, offered by itself when the gateway is unreachable or a cooperative close fails (decided 2026-12-19, user-journey 4.0). During it the gateway can submit its latest voucher. After the timer, the rest returns to the owner. Protects the user if our gateway is down.

**One key per channel, held by the gateway (decided by Denis 2026-12-18; replaces the separate API channel).** Site and API requests spend from the same GRAM / USDT channels; there are no API limits. The gateway signs every voucher, so the user trusts us up to the deposit (at most 100 USD until the audit). What still holds: the contract pays only our fixed addresses and the owner, never more than the deposit; every charge has a receipt and an on-chain settlement; the owner can close at any time (forced close after 24 h without us). A stolen gateway key cannot send money to the thief, only to us, and we refund. Gains: a new device needs only a login (no key rotation transaction), the browser holds no secret, API keys need no channel of their own. Confirmed by Denis 2026-12-19: the key is fixed for the life of a channel, the contract has no key rotation (contracts-spec 4.6). A browser-held key stays possible later as an opt-in strict mode, in a new contract version.

### 3.4 Fee split

For a settlement of amount `S` with provider cost `P` and `S = P × 1.12`:

| Recipient | Without referrer | With referrer |
|---|---|---|
| Ops wallet (provider cost) | `P` | `P` |
| Treasury | `0.12 × P` | `0.10 × P` |
| Referrer (paid at each settlement, with a comment) | 0 | `0.02 × P` |

**Referral payout (decided 2026-12-17).** No claim step: FeeSplitter pushes the referrer's share straight to the referrer's address at each settlement. Settlement runs when the unsettled amount reaches a threshold (proposal 1 USD) and at channel close; the channel itself never closes automatically (decided 2026-12-17, replaces 'once a day'). We pay the gas of daily settlements and cooperative closes from our fee; a user who force-closes pays their own transaction. Decided 2026-12-18 (replaces the dust rule): the referrer is paid at every settlement, no accumulation; each payout carries a text comment "Referral income from krimonai.ton" in the referrer's language, without the invited user's code (contracts-spec 5).

12% is the maximum the client ever pays. Every referral share comes out of it. The default share is 2%; partners agreed with us can have a higher rate, stored per referrer and written into each new channel. (decided)

### 3.4.1 Fee-exempt wallets (decided 2026-12-17)

Some wallets use the service without our 12% fee: the owner's own wallets. They pay only the model's list price and our overhead.

- **Allow-list in the gateway.** A list of fee-exempt wallet addresses, managed only by the owner. It lives in the gateway's private config or secret store, never in this repo (addresses are personal data). Every change is logged.
- **Applied at channel creation.** When an exempt wallet opens a channel, the operator signs `Activate` with `feeBps = 0`, `referrerBps = 0` and no referrer. The contract needs no special code: the split gives `cost = delta`, `fee = 0` (contracts-spec 5). Adding a wallet to the list affects its next channel; removing it does not change channels already open.
- **Price for exempt wallets:** `upstream + overhead`, no `× 1.12`. Overhead stays, because it is real gas and swap cost (proposal: keep it).
- **No referral share.** An exempt wallet has no referrer, even if it arrived through a referral link.
- **UI:** the site and the API card show "fee 0%" for these channels; everything else (limits, receipts, API keys) works as for any user.

### 3.5 Referral links (decided 2026-12-16)

**Format (changed 2026-12-20): `krimonai.ton/?r=<code>`,** because a static TON Site may not answer for a path without a file. The site still understands the path form. Original decision: **a path, `krimonai.ton/<code>`.** Not a subdomain (`<code>.krimonai.ton`), because:
- a path is plain HTTP routing on our site: no on-chain records, no gas, works wherever `krimonai.ton` opens;
- each subdomain in TON DNS is a `dns_next_resolver` delegation; a wildcard needs a custom resolver contract, and support for subdomain sites in Telegram's browser is undocumented (docs: TEP-81);
- TON apps lowercase domain names, which breaks case-sensitive address characters.
Vanity subdomains for big partners can be added later.

**Code: derived from the wallet address, but not its first characters.** In a user-friendly address the first 2 characters encode flags and workchain (`UQ`/`EQ` for almost every wallet) and the third is half fixed (docs: address formats), so `UQB_` would be shared by many users. Use the **last 6 characters** of the user-friendly address (the part wallets show after `...`), checked for uniqueness; on a clash, extend to 7. Length is tunable.

**Rules.**
1. After the first TON Connect login every wallet gets its code and link.
2. A wallet that has never opened a channel and arrives through `krimonai.ton/<code>` is bound to that referrer. The referrer is written into the user's PaymentChannel at creation and cannot change (first touch, permanent).
3. A wallet that arrives without a code, or uses its own code: no referrer, all 12% go to the treasury.
4. Code → address lookup is served by the gateway (off-chain, cheap). The binding that moves money is on-chain in the channel, so it is verifiable.
5. Known limit: a user can refer their own second wallet and get 2% back. Treated as an accepted discount, capped by the referral share.

Decided 2026-12-18: treasury is a plain address from our treasury wallet (no multisig, replaces the 2026-12-17 multisig decision). Decided 2026-12-17: referral dust thresholds 0.02 GRAM / 0.10 USDT, all pending paid at close (contracts-spec 5). Open: whether binding expires.

### 3.6 Assets and money flow (decided 2026-12-16)

**Assets.** A channel holds exactly one asset. MVP: native GRAM (formerly TON) and official USDT (jetton master `EQCxE6mUtQJKFnGfaROTKOt1lZbDiiX1kCixRv7Nw2Id_sDs`, 6 decimals; confirm with `get_jetton_data`). More jettons can be added later through an allow-list we control. A user may hold one open channel per asset and switch, close and reopen any time.

**Channel fields added:** `asset` (native or jetton master address) and `jetton_wallet` (the channel's own jetton wallet, found at deploy via TEP-89 `provide_wallet_address`). Incoming jettons are accepted only from that wallet's `transfer_notification`; anything else is rejected, because fake notifications are possible (docs: on-chain jetton processing).

**Pricing.** Prices are kept in USD (the model source bills in USD). Each quote is converted to the channel's asset at request time, GRAM by three sources (`gateway-plan.md`, slice 4); vouchers are in asset units. USDT ≈ USD; GRAM uses the live rate.

**Money flow, per settlement:**
1. Channel → FeeSplitter, in the channel's asset.
2. FeeSplitter → treasury (10–12%) and ReferralRegistry (0–2%), same asset.
3. FeeSplitter → ops wallet: the provider cost.
4. Ops wallet → model source: the model source is paid in advance. Its balance is kept small and topped up by a private duty process that is not part of this repository.
   - With the balance almost empty the gateway refuses new requests before it takes money for them.
   - A second provider, connected beforehand, is the answer to a closed account.

**Treasury and referral assets (decided 2026-12-16).**
- **Replaced 2026-12-21 (Denis): no swap.** The treasury gets the fee of every channel in its own coin: GRAM channels pay it in GRAM, USDT channels in USDT (`fee_wallet` = `KAI_TREASURY` for both, gateway/src/balance.rs; no contract change, new channels only). The ops wallet gets the cost part and keeps the model source and the operator wallet funded through a private duty process. The swap.coffee notes below are kept for later. Earlier (2026-12-16/18): treasury USDT only, GRAM share swapped.
- Referrers are paid in **the channel's own asset**, no conversion (GRAM channel → GRAM, USDT channel → USDT).
- Swap costs (DEX fee, slippage, gas, jetton transfer gas) are part of our cost: the USDT → GRAM swap for the provider share is priced into the provider cost quote; the GRAM → USDT treasury swap is paid from the treasury share. Swaps are batched to save gas.
- Aggregator (decided 2026-12-17): **swap.coffee**. Checked in docs:
  - REST API `https://backend.swap.coffee`: `POST /v1/route` builds the best route across TON DEXes (DeDust, STON.fi, …); the transactions endpoint returns ready messages for a `sender_address`; our ops wallet signs and sends them itself (server-side swap works); a status endpoint reports the result. Token prices endpoint can feed our USD → GRAM quotes.
  - API key: made in the Developer Portal by connecting a wallet (TON Connect proof), no e-mail or password. Free plan 7 200 requests/hour, forever; Pro 100 GRAM / 30 days adds complex routes and a partner referral. Keyless access: ~1 request/second per IP.
  - No swap.coffee fee on plain swaps in docs; costs are DEX pool fees, slippage and gas. Partner custom fees exist (half goes to swap.coffee); not needed.
  - MCP: docs server `https://docs.swap.coffee/mcp` (no key) and trading agent `https://backend.swap.coffee/mcp` (API key). Use for development and ops by agents; production swaps go through the REST API from our code.
  - Terms: US users/operators prohibited; automated access only through their provided tools (API, MCP), which is our case.
  - Caveat (docs): multi-hop routes can fail midway and leave an intermediate token; use direct GRAM ↔ USDT routes (`max_length: 2`) and a set slippage.

**Gas (estimates, to verify on testnet).** Docs give formulas, not typical numbers. Expected order: deploy + deposit ~0.02–0.05 GRAM; each settle ~0.01–0.03 GRAM; close ~0.01–0.03 GRAM; jetton transfers attach extra GRAM, most returned as excess. Whole channel lifecycle roughly 0.05–0.15 GRAM. User pays open/close; we pay settlements from fees.

**Deposit limits (decided 2026-12-16).** Minimum 1 USD equivalent, maximum 100 USD per channel until the contracts are audited, then raised. The site shows the gas estimate before opening; the minimum is re-checked once real gas is measured. USDT users still need a little GRAM for gas; gasless USDT (W5 + relayer) is a later option.

## 4. Gateway

- **Login:** TON Connect `ton_proof` → session token of one account (4.5).
- **API keys:** random secret shown once; we store only its hash; any number per user, with names; every key spends from the user's channels by the same rules as the site (active channel, automatic switch); no limits (Denis), except 50 answers at the same time per account (Denis, 2026-12-20).
- **API:** OpenAI-compatible `POST /v1/chat/completions` (with streaming SSE) and `GET /v1/models`; usage in every response. This is the format Dictator's proxy allows (docs: Dictator architecture allows chat/completions, models, generation, key).
- **Pricing:** from the upstream's per-model prices, refreshed daily; see 4.4.
- **Endpoints:** HTTPS on a normal domain (needed by Dictator, which cannot resolve `.ton`) and ADNL for the `.ton` site. (decided: API over HTTPS)
- **Stored:** receipts, and the site's chats with their files, encrypted (4.5, decided 2026-12-19). API requests are not saved as chats. Server logs never contain prompts or answers.

### 4.1 API connection card (decided 2026-12-16)

On the site, each API key gets a card where every field has a one-click **Copy** button. Fields match Dictator's "Custom (OpenAI-compatible)" form (observed, screenshot 2026-12-16):

| Card field | Dictator field | Value |
|---|---|---|
| Name | Name (optional) | `KrimonAi` |
| Base URL | Address | `https://api.<domain>/v1` |
| API type | API: Auto / Chat Completions / Responses | `Chat Completions` (Responses later) |
| API key | API key | shown in full once at creation, then masked |
| Model | Model (empty picks the first) | default model id, plus a list of all ids |
| Context window | Context window: Auto / Manual | per model, in tokens |
| Reasoning effort | Send reasoning effort | supported: yes/no per model |

Also on the card: channel limit, spent, remaining, and a "Copy all as text" button with a ready setup snippet. Server requirements that follow:
- `GET /v1/models` returns `context_length` and pricing per model, so Dictator's "Check & Connect" and "Auto" context work;
- `POST /v1/chat/completions` accepts `reasoning_effort` and passes it to models that support it;
- `POST /v1/responses` is a later addition.

### 4.2 Access gating (decided 2026-12-17)

| State | What the user can do |
|---|---|
| No wallet connected | See the landing page, models and prices. Chat input, attachments and media tools are locked with "Connect wallet". |
| Wallet connected, no open channel | Settings, referral link, API keys page (keys can be created, but answer `channel_required` until a channel is funded). Chat stays locked with "Open a payment channel". |
| Channel open, balance ≥ estimated cost of the next request | Everything. |
| Balance below the estimate | Chat locked again with "Top up" (same channel, see 3.3). The check runs before each request on the server, not only in the UI. |

### 4.3 API errors (decided 2026-12-17)

Every error is OpenAI-shaped so clients like Dictator show it as is: `{"error": {"message": "<human-readable, with the fix>", "type": "<class>", "code": "<stable machine code>", "param": null}}`.

| HTTP | code | message (example) |
|---|---|---|
| 401 | `invalid_api_key` | "API key is invalid or revoked. Create a new key at krimonai.ton." |
| 401 | `wrong_key_type` | "This is not a KrimonAi API key. Use the key from your API card." |
| 402 | `insufficient_balance` | "Not enough money for this request: about 0.30 USD needed, 0.12 USD left in USDT and 0.00 in GRAM. Top up at krimonai.ton." |
| 402 | `channel_required` | "There is no money here yet. Top up at krimonai.ton." Also while the only channel is being withdrawn |
| 404 | `model_not_found` | "Model 'x' is not available. See GET /v1/models." |
| 400 | `context_length_exceeded` | "Prompt is 140 000 tokens; model limit is 128 000." |
| 400 | `content_refused` | "This request breaks the content rules. You were not charged." |
| 429 | `too_many_requests` | "Too many requests. Try again in a minute." (with `Retry-After`) |
| 502/503 | `upstream_error` / `upstream_unavailable` | "The model is temporarily unavailable. You were not charged." |

The site chat shows the same `message`, translated (EN/RU/ZH). The upstream's own error text is never passed through (it may name the provider); it is mapped to these codes.

### 4.4 Price estimate shown before sending (decided 2026-12-17)

Under the input, like mf0.ai: "Approximate request cost: $0.01" plus "AI models can make mistakes. Verify important information." Updated live as the user types and attaches files.

`estimate = (upstream_cost + overhead) × 1.12` (formula decided 2026-12-17: the contract derives the split from the charged amount, so it is checkable on-chain; see contracts-spec 5)
- `upstream_cost`: from the provider's per-model prices (input tokens counted locally, output assumed from recent average or `max_tokens`; per image or per second for media models).
- `× 1.12`: our fee, on upstream cost and overhead; how it splits (treasury / referrer) does not change the price.
- `overhead`: per-request share of our on-chain costs: settlement gas, swap.coffee route gas and DEX fees, jetton transfer gas. Computed as a rate from the last 7 days of real ops costs, recalculated daily, shown inside the estimate.
- The receipt after the answer shows the final price; the voucher covers estimate × 1.15 buffer, and only the final price is charged (3.3).

### 4.5 Accounts and chat storage (storage and "one account = one wallet" decided by Denis 2026-12-19; tables and key handling: proposal)

**Account.** One account = one wallet address, fixed for good. Channels (`owner` in the contract), referral code, API keys and chats belong to the account. Ways to log in are separate records attached to it, so a new way can be added without touching the rest.

| Table | Fields | MVP |
|---|---|---|
| `accounts` | id, `wallet_address` (unique, never changes), language, created_at | yes |
| `credentials` | id, account_id, kind (`ton_wallet`, later `passkey`), public data, created_at, last_used_at | one `ton_wallet` row |
| `sessions` | token hash, account_id, credential_id, created_at, expires_at | yes |
| `key_wraps` | account_id, kind (`server`, later `passkey_prf`), wrapped data key | one `server` row |
| `chats`, `messages`, `files` | account_id, encrypted content, time | yes |

**Encryption at rest.**
- Each account gets its own random data key. Chats and files are encrypted with it (authenticated encryption).
- The data key is stored only wrapped by a master key in the same hardware-backed secret store that holds the channel session keys.
- The gateway unwraps it only for a live session of that account and keeps it in memory, never on disk.
- **What this gives:** a stolen database or backup is useless. **What it does not give:** protection from us or from someone who controls the running gateway. "Opens after login" is a rule of our code, not mathematics. Privacy (S14) says so.
- Delete all my chats: delete the rows, files and the data key, then make a new key. Old backups become unreadable only if wrapped keys are backed up apart from the chats and kept for a short time (gateway-plan.md).

**Another wallet connects.** The rule is the same now and with passkeys later:
1. The session stays with its account. A TON Connect answer with another address never changes it and never merges accounts.
2. The site compares addresses right after the wallet connects and shows S1d: connect the right wallet, or leave this account and open the other wallet's own account.
3. The gateway checks again: the address in `ton_proof` must equal `accounts.wallet_address`.
4. Every transaction request names the sender (TON Connect field `from`; how each wallet treats a mismatch is to be tested).
5. Last line: the contract accepts top ups only from `owner` (contracts-spec 4.2, 4.3). Money sent from another wallet comes back, minus network fees.

### 4.6 Passkey login, later (direction by Denis 2026-12-19; details: proposal)

Not in the MVP. 4.5 is made so that a passkey is one more `credentials` row, with no migration.

- **Creating:** only inside an account, after a fresh `ton_proof` of its wallet. No passkey without a wallet.
- **Passkey login opens:** chats, balance, channels, receipts, API keys, and requests paid from channels that are already open (the gateway signs vouchers, no wallet needed). Withdraw all works too: the contract can only pay the owner's wallet.
- **Needs the wallet of this account:** open a channel, top up, withdraw without the service, add another passkey. When money is short: "Connect alex.ton to top up". Another address → S1d, rules of 4.5.
- **Wallet lost, passkey kept:** chats stay readable and the rest can be spent, but a withdrawal always goes to the lost wallet. Say this when the passkey is created. Moving an account to a new wallet is not supported.
- **End-to-end option:** a `passkey_prf` wrap of the same data key; the user may then remove the `server` wrap. Chats are not encrypted again. Without any passkey left such chats are lost.

**Blocker to check first.** Browsers allow passkeys only on secure pages (HTTPS or localhost) and tie each passkey to the domain (docs: Chromium, `content/browser/webauth/origins.md`). A `.ton` site is served without ordinary HTTPS, and each app opens it in its own way, so passkeys on `krimonai.ton` itself may not work or may not carry over between apps (hypothesis). Test in the hosting spike: `window.isSecureContext`, `location.origin` and creating a passkey in Telegram (iOS, Android, macOS), MyTonWallet, Tonkeeper and Chrome with an extension. If it fails: a small login page on our HTTPS domain that returns a one-time code to the site. The domain is part of every passkey, so choose it before the first one is created. Do not announce passkeys before this test.

## 5. Privacy: what is and is not confidential

**Prompts and media pass through our server in plain text and then to the upstream provider.** Users must be told this honestly. Steps to close the gap, in order:
1. v1: chats encrypted at rest (4.5), no prompts in logs, open gateway code, published build.
2. Later: run the gateway itself in a TEE with remote attestation, so users can verify the exact code that handles their prompts. (hypothesis)
3. Later: Cocoon as an upstream, if its network gets workers again: it keeps prompts confidential between its client and the GPU (docs). What it would solve and what not: `README.md`, "Where the answers come from".

## 6. Hosting and domains

- `krimonai.ton`: TON DNS record `site` with the ADNL address of our TON reverse proxy (checked 2026-12-23; the domain is valid until 2027-12-23, renew it). Opens in Telegram's built-in browser (docs: telegram.org blog, 2024-07-31) and TON wallet browsers.
- Gateway server: VPS with a public IP for ADNL and HTTPS; also runs a TON Storage daemon (no bag is published yet).
- API domain: a normal domain for HTTPS (to choose).

## 7. Open questions

1. Upstream account: model list and real prices.
2. TON Connect inside Telegram's built-in browser: works? Test first.
3. Contract language: decided Tolk (official TON language per docs.ton.org; Tact is not in the official docs; Tolk cuts gas 33-57% vs FunC in tolk-bench).
4. Unilateral close timer length and settlement frequency.
5. Minimum channel deposit and who pays deploy gas.
6. API domain name.
7. Legal: taking a fee on payments; check jurisdiction.
8. Contract audit before mainnet.

## 8. MVP scope and milestones

**Release path (decided 2026-12-16):** contract tests in a local TVM emulator (Acton, TON's current official toolchain; Blueprint sandbox as fallback) → one short testnet run to measure real gas → mainnet beta with the 100 USD cap. Audit before the cap is raised.

### 8.1 MVP: in (decided 2026-12-17)

- `krimonai.ton` static TON Site (TypeScript + React, Vite); languages EN, RU, ZH. Screens and states: `docs/user-journey.md`.
- Login with TON Connect (`ton_proof`); referral code and link shown after login.
- PaymentChannel in GRAM and USDT: open, top up, cooperative close, unilateral close; limits 1–100 USD.
- Chat with streaming answers on open models via the model source, plus what the model source offers: attach media (vision models), generate images/media, download results. Chats and generated media are kept encrypted with the account (4.5; replaces "never stored", decided 2026-12-19).
- Usage receipt per message (tokens or units, cost, fee).
- API, minimal: API keys (spend from the same channels), web2 HTTPS domain, `POST /v1/chat/completions` (SSE), `GET /v1/models`, API card with copy buttons.
- Referral binding at channel creation (on-chain); per-referrer share; referrer paid automatically, no claim step (see 3.4, mechanics pending).
- Settlement through FeeSplitter; treasury in USDT.
- Ops: keeping the model source funded and DEX swaps run by private duty scripts, semi-manual at first.

### 8.2 MVP: out (later)

- Claude/GPT models (after provider approval).
- Passkey login and end-to-end chat storage (4.6).
- Gasless USDT, more jettons, gateway in TEE, named Dictator connector, `/v1/responses`.

### 8.3 Milestones

| # | Result |
|---|---|
| M0 | Spike: TON Connect inside Telegram's built-in browser and in a wallet browser (blocks the frontend plan). the model source account; model list and real prices. |
| M1 | Contracts in Tolk with Blueprint sandbox tests: PaymentChannel (GRAM + USDT), FeeSplitter, ReferralRegistry. |
| M2 | Testnet run: deploy, open, settle, close in both assets; measure gas; confirm the 1 USD minimum. |
| M3 | Gateway (Rust, axum): `ton_proof` login, pricing, vouchers, the model source proxy with streaming, receipts, settlement job. |
| M4 | Frontend: connect wallet, open channel, chat with media, receipts, top up, close; EN/RU/ZH. |
| M5 | Hosting: VPS, TON reverse proxy, `krimonai.ton` DNS record; private ops scripts. |
| M6 | API: keys, web2 domain, card; Dictator via Custom provider as first client. |
| M7 | Mainnet beta, 100 USD cap; first users through Telegram. |
| M8 | Audit, cap raised, public repo. |

## 9. Frontend look (decided 2026-12-17)

Reference design: the open-source Telegram/Wallet design work. Usable assets found (checked 2026-12-17):
- `wallet_animations` (MIT, React 19 + Vite + SCSS modules + motion + lottie): Telegram Wallet style components and prototypes. Directly useful: `StreamingText`, `Markdown`, `Cells`, `SectionList`, `SegmentedControl`, `ModalView`, `Snackbar`, `TabBar`, `TextField`, `Skeleton`, `WalletCard`, `GramWallet` prototype. Built for Telegram WebView (hash routing); theme comes from Telegram Mini App params, which a plain `.ton` site does not get, so we set our own light/dark tokens.
- `figma-skills` (Claude Code skills for Figma design systems via the Figma MCP): useful if we keep a Figma file.
- No public Figma UI kit of his found on GitHub; Figma Community not checked.
Decision (Denis, 2026-12-17): frontend in **TypeScript + React** (Vite static build: light, fast, easy to update). That work is a **reference only**: we build **our own visual style** (own tokens, colors, type, motion), borrowing component patterns and code under MIT with notice. Mood research later (e.g. a Pinterest MCP).

## 10. Upstream stays out of the code (decided 2026-12-17)

- Code names no provider: the gateway talks to "upstream" through a generic OpenAI-compatible adapter; base URL, key and model map come from secrets/config on the server. Provider-specific logic stays outside this repository.
