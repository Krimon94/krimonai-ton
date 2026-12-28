# KrimonAi.ton — user journey

v0.10, 2026-12-19. Source: Denis, screen by screen, with mf0.ai mobile screenshots as a reference ("same idea, more beautiful, more functional, web3 rules"), then Denis's reviews of mockups v0.1 and v0.2 and Dictator's review of missing states. Lines marked **Proposal** are Claude's and wait for Denis's decision; everything else is decided by Denis. Gateway and frontend are designed around this file; on conflict, the Anytype project page wins.

Mockups (rough, no final look, dark and light): mobile [`docs/mockups/user-journey.html`](mockups/user-journey.html), 52 screens; desktop [`docs/mockups/user-journey-desktop.html`](mockups/user-journey-desktop.html), 51 screens. The desktop file is built from the mobile one: change texts in the mobile file, then run `python3 docs/mockups/build-desktop.py`. Screen S5 on mobile is D5 on desktop.

## 0. Where and on what

| Entry | Device | How the user arrives | Login |
|---|---|---|---|
| Telegram in-app browser | mobile (main), desktop apps | `tonsite://krimonai.ton` link, ads, referral link | TON Connect; Wallet in Telegram stays inside Telegram (spike M0) |
| TON wallet in-app browser (MyTonWallet, Tonkeeper, …) | mobile | wallet's browser tab | TON Connect, injected wallet |
| Chromium browser + TON wallet extension (MyTonWallet, TON Wallet) | desktop (best for heavy AI use) | typing `krimonai.ton` | TON Connect, extension |
| Harness agents (Dictator and others) | any | API key from the site | API key; spends from the same GRAM / USDT channels (section 7) |

**Design order: mobile first.** The narrow screen and app-to-app wallet hops are the hard case; desktop gets the same screens, wider (section 11). UI parts come from the Telegram iOS UI Kit in Figma (section 12), with our own colours and logo. Every screen exists in **dark and light** themes.

## 1. User states

| State | What works |
|---|---|
| **Guest** (no wallet) | Home with logo, theme and language switches, **Models and prices** (S2), "Connect wallet". Input visible but locked. |
| **Connected, no channel** | Chats, profile, referral link, API keys (answer `channel_required` until a channel is funded). Input unlocked for typing and attachments; Send is locked and "Top up" is offered. |
| **Connected, balance ≥ estimate** | Everything. |
| **Connected, active channel short** | The site switches to the other channel if it covers the estimate (section 4.1). If neither does: Send locked, "Top up" either channel. Checked on the server too (architecture 4.2). |

## 1a. All paths, screen by screen

| Path | Screens |
|---|---|
| Guest looks around | S1 → S2 → model card S3d → "Connect wallet to start" |
| First visit to first answer | S1 → S1a confirm the rules → S1b choose wallet → S1c login signature → S3n no money yet → S5e first top up → S9 wallet → S5f on the way → S3a new chat → S3f answer → S3 |
| Return on the same or another device | S1 → S1b → S1c → S3a, chats in S4 |
| Session ended | S1e → S1c → S3a; another wallet connected → S1d |
| Attach, generate | S3e attachment; S3j video and audio; S3 image with Download |
| Change model or coin | S3c picker → S3d card; coin button; S3b automatic switch |
| Money runs short | S3g → S5 top up, or a cheaper model |
| What did it cost | "receipt ›" → S3h |
| Request fails | S3i: cut answer, model down, content rules |
| Chats | S4 → S4c menu → S4r rename, S4d delete; S4e search; S4b empty; S6d delete all |
| Top up fails | S9b rejected or timed out; S5g no GRAM for the network fee |
| Take money back | S5 → S5b menu → S5c confirm → S5d done |
| Take money back without us | S10 or S5b → S11 → S9 → S12 (24 h) → S12b → S9 → GRAM: done; USDT: S12c (reserve, 24 h more or our gateway sooner) → S12d → S9 → done |
| User is offline | S10b (no offer to withdraw: the problem is on the user's side) |
| Invite friends | S6 → S7b nobody yet → S7 |
| Connect Dictator | S6 → S8 → S8b key shown once; S8c revoke |
| Settings and leaving | S6 → S6b language, theme; S6c log out → S1 |
| Documents | S6 or S1a → S13 Terms, S14 Privacy |

## 2. Home (S1 guest, S3 connected)

**Top bar:**
- **Guest:** logo (left), theme switch, language code, **Connect**.
- **Connected:** logo, language code, balance pill, domain or short address. The theme switch moves into Profile (Denis: the bar was too tight).
- The theme button shows what a tap gives: a sun in the dark theme, a moon in the light theme. In Telegram's browser the theme follows the system (`prefers-color-scheme`); a plain `.ton` site does not get Mini App theme params (architecture 9).
- Language as a code, **EN / RU / ZH**, not a flag (decided 2026-12-18). Tap → short list.
- Balance pill: total in USD over the open channels (GRAM and USDT). Tap → Balance (section 4).
- Domain or short address (`UQ…abc123`). Tap → Profile (section 5).

**Second row:** **New chat** and **Chats**. For a guest both open TON Connect. The two buttons stay visible on every screen: Models, Balance, Profile, Referrals, API and the wallet sheet open below them (Denis). Looked at again on the iPhone, 2026-12-20: they stay (Denis). Idea for later: an A/B test, one group without them in Balance, Profile and the other sections.

**Middle area:**
- Guest: the logo ring around `krimonai.ton`, centred in the free area between the top rows and the input (v0.1 sat too high), one line on what this is, and **"See models and prices"** → S2.
- Connected, empty chat: prepared prompts as small chips (below).
- In a chat: messages, streaming answer, a receipt under each answer (tokens, final price in USD, which channel paid).
- **Generated media** (image, video, audio): one **Download** button under the media (the file goes through the OS save dialog). No separate Share: it duplicated what the OS offers after download. Files are kept with the chat (section 13.1).

**Prepared prompts:** 4–6 short chips above the input; they vanish when the user types; only what the current models really do; one chip "What is krimonai.ton?" (section 10); context-aware (attached photo → "Describe", "Extract text"); hidden for guests.

**Input (Write Bar), left to right:**
1. **Attach** — Telegram-style paperclip (thin outline, tilted, no emoji). Tap opens the **system file picker** of the platform (iOS, Android, macOS, Windows, Linux) through a plain `<input type="file">`: photo library, camera, files, as the OS offers.
2. **Channel switch** — the official **GRAM or USDT coin icon** of the channel that pays the next request. Tap → switches to the other channel (one tap, per request, no confirmation). With one channel it shows its icon, inactive.
3. Text field, model picker (tap → S3c, section 2b).
4. **Send** — active only when the active channel covers the estimate with all costs (upstream price, overhead, fee, safety margin). Icon: **arrow up** (Denis, 2026-12-18), the same for every user.

**Proportions:** every control has a 34 px tap area. Send is the only filled 34 px circle; the clip and the coin are 21–22 px glyphs inside their areas, so Send : secondary icons ≈ 34 : 21 ≈ 1.62 (golden ratio). A coin drawn at full 30 px read as a second primary button (Denis's review of v0.2).

Under the input, live while typing: "≈ $0.004 · $0.02 at most · your balance $4.20" and "AI models can make mistakes. Verify important information." Always in USD. The gateway sends `max_tokens` so the worst case fits the balance (**Proposal**, kept from v0.1). The maximum is the most the model can take, all fees included (Denis, 2026-12-20). When it is above the balance, a second line says that a very long answer may be cut off, with "Top up"; the request can still be sent and never costs more than the balance. When even a usual answer does not fit: "Not enough: about $0.20 needed, your balance is $0.05" and "Top up". A text too long for the model says so and cannot be sent.

## 2a. Models and prices (S2, open to guests)

Reached from "See models and prices" on the guest home and from the model picker.
- Search field; filters: Text, Image, Video, Audio.
- One row per model: name, what it does (icons), context size, **price in USD** per 1M input / output tokens (per image, per second of video). Prices are ours (upstream × 1.12, rounded up), never the upstream's name.
- Tap a row → short card: strengths, context, price, "Start chat with this model" (guest → TON Connect).
- Footer: "Prices are per request, paid from your own channel. Withdraw unspent money any time."

## 2b. Model picker (S3c)

Tap the model name in the input → a sheet from below over the chat.
- Search field; filters All / Text / Image / Video / Audio.
- **Recent** (last 3 used) first, then **All models**; a check on the current one.
- Each row: name, capability tags (TEXT, CODE, REASON, PHOTO IN, IMAGE, VIDEO), one line on what it is good at, context size, price as **"≈ $0.004 per message"** (typical length) or per image / per second. Exact per-token prices live in the model card (ⓘ or long press) and on S2.
- The choice applies to the current chat; a new chat starts with the last used model.
- Guests see the same list on S2, without the sheet.

**Model card (S3d)**, from ⓘ or a long press in the picker, or a tap on S2:
- Name, who made the model (e.g. "by DeepSeek · open model"; never where we buy it), tags, languages.
- "Good at" and "Not for" in one line each.
- Our USD prices per 1M input / output tokens, a typical message (≈ $ for a ~500-word answer), context in tokens and in pages.
- Model ID for the API with Copy.
- Button "Start chat with this model" (guest: "Connect wallet to start").

## 3. Login

1. Tap Connect / New chat / Chats / the input → **Confirm the rules (S1a)**: who may use the service, Terms and Privacy. Denis, 2026-12-19: the person confirms this when connecting. Two empty boxes and the place before the wallet choice: **Proposal**, details in `legal/README.md`. Then the TON Connect sheet: Wallet in Telegram first, then Tonkeeper, MyTonWallet, extensions on desktop.
2. Wallet signs `ton_proof`; the gateway issues a session.
3. Back on the site: chips appear, input unlocks, balance pill, domain or short address. Past chats load (section 13.1).
4. First login through `krimonai.ton/<code>` binds the referrer at the first channel (architecture 3.5).

5. **One account = one wallet address** (DECIDED, Denis, 2026-12-19). A different wallet is a different account with its own chats and channels; nothing is merged. If the connected address is not the one this account belongs to, the site stops and asks (S1d): "Connect alex.ton" or "Use UQ…x7y8z9 instead". Rules in architecture 4.5. (The session-ended screen S1e is a **Proposal**.)

## 3a. Waiting and error states (Dictator's review, 2026-12-18)

**Wallet confirmation sheet (S9)** is not a page: it slides over Balance after Top up, Open channel, Start the return or Get my money, while the wallet app asks the user to confirm. Return to wallet needs no wallet confirmation (contracts-spec 4.5). It closes by itself when the wallet answers.

| Case | What the user sees |
|---|---|
| Waiting for the wallet | Sheet "Confirm in your wallet" with the wallet's name; on iOS inside Telegram: "After confirming, come back to Telegram" (Tonkeeper and MyTonWallet do not return by themselves). |
| Wallet rejected or timed out | "Not confirmed. Nothing was sent." + Try again. |
| Transaction sent, not yet on-chain | Balance row "Opening… / Topping up…" with a spinner; Send stays locked until the gateway sees it; tap → explorer link. |
| Stream cut mid-answer | Keep the received part, mark "Answer interrupted", charge only the tokens received; Retry. |
| Balance runs out during an answer | Cannot happen by design: `max_tokens` is capped to the balance before the request starts. |
| Stop pressed during an answer (S3f) | Keep the received part, charge the question and the part written until then, also before the first word (Denis, 2026-12-20). |
| Model does not answer (S3i) | "Nothing was charged." Retry / Other model. |
| Chat too long for the model | "This chat is too long for the model. Start a new chat or choose a model that reads longer texts." (Denis, 2026-12-20; no screen yet) |
| Content rules (S3i) | "Nothing was generated." + link to the rules (**Proposal**, with section 14). |
| No GRAM in the wallet for the network fee (S5g) | Checked before the wallet opens; offer the GRAM channel. |
| User offline (S10b) | "You are offline"; loaded chats stay readable; no word about withdrawing (**Proposal**). |
| Empty chat list (S4b) | Icon, "No chats yet", one line "Your chats will appear here. They follow your wallet: connect it on any device and they are back.", button "Start a new chat". Also after "Delete all my chats". Empty search: "Nothing found". |
| Gateway unreachable | Banner: "Service unreachable. Your money is safe in your channel contract. If this lasts, withdraw without the service: you can take the rest after 24 h." + button **Return without the service** (section 4.0). |
| Return to wallet not done within a few minutes | The same offer of Return without the service (section 4.0). |

## 3b. Limits for names (DECIDED, Denis, 2026-12-19)

| Name | Limit | Default |
|---|---|---|
| Chat | 60 characters | Made from the first message, cut at a whole word, up to 40 characters |
| API key | 32 characters | None: the user must type a name |

- The field stops at the limit. The counter "26 / 60" is shown while the user edits.
- Spaces at the ends are removed; line breaks become spaces. An empty name cannot be saved. The same name twice is allowed.
- Count characters as the user sees them: an emoji or a Chinese character is one. The gateway checks the same limits, plus 1 KB per name.
- Long names are cut with "…" in lists (one line); the full name is in the rename window.

## 4. Balance (S5)

Opened from the balance pill, "Top up", or Profile → Balance.

- **Total in USD** over both channels, and per channel: real coin icon (GRAM, USDT), amount, ≈ USD, **active** mark on the channel that pays now.
- Each channel row has **⋯**: **Top up**, **Return to wallet**. (Denis asked whether these are one function: no. Top up adds money to the channel; Return to wallet returns the whole unspent part to the wallet and closes the channel; the contract has no partial withdrawal. Both live here, so Profile needs one "Balance" entry only.)
- **Top up / open:** presets in USD ($1, $5, $10, $20, $50) and **Custom** (Denis): an amount in the chosen asset, 2 decimals, shown with ≈ USD, limits 1–100 USD per channel until the audit; asset GRAM / USDT; existing channel → top up (one confirmation), none → open (one confirmation). Network fee shown before confirming (~0.004 GRAM to open, testnet).
- **USDT needs a little GRAM** for gas; if the wallet has none, say so and offer the GRAM channel.
- **"Your wallet will now show" (Denis, 2026-12-20):** before each payment a card says in plain words what the wallet is going to show: the money, the new contract (= the balance), the GRAM for the network and how much of it comes back. USDT payments carry a public comment, "Balance top-up krimonai.ton", in the person's language; the card says that everybody sees it. A GRAM payment cannot carry one: its body is the command to the contract.
- **Two amounts under the coin buttons (Denis, 2026-12-20):** "In your wallet" and, once a channel is open, "Balance, in your USDT contract", each for the chosen coin. The wallet is asked again each time the balance opens and after every payment in or out.
- **"Real pay-as-you-go" note** (2–3 lines): "Your money stays in your own channel contract, not with us. Each request takes only its price: the model, network costs and our fee. Withdraw unspent money any time."
- **Labels (decided by Denis 2026-12-19):** the site talks about money, not about channels. "Close" stays in the contract and developer docs only.

| On the site (EN) | RU | Contract / docs term |
|---|---|---|
| Return to wallet | Вернуть в кошелёк | cooperative close |
| Return without the service | Вернуть без сервиса | forced close |
| Start the return | Начать вывод | `RequestClose` |
| Withdrawing | Выводится | state CLOSING |
| Get my money | Забрать деньги | `FinishClose` |
| Network reserve (**Proposal**) | Сетевой резерв | GRAM left in a CLOSED jetton channel |
| Take back the reserve (**Proposal**) | Забрать резерв | `DestroyClosed` |

- **"Return", not "withdraw" (Denis, 2026-12-20):** the money is the person's own and goes back. Beside "Return without the service" an (i) opens a card that compares the two ways. The line "returned to your wallet" can be closed.
- **Return to wallet asks once on the site:** "The whole rest, 4.20 USDT, returns to your wallet at once. No fee. The channel closes; you can open a new one any time."

### 4.0 Forced close (decided by Denis 2026-12-19)
The normal **Return to wallet** needs our gateway (it signs the final voucher and sends the close). The forced close is the path that does not need us: if the gateway is down, broken, gone, or the user disputes our charges. It is what makes "your money is in your contract, you can always take the rest" true.
- **Hidden in normal use.** In the channel's **⋯** a small grey item **Return without the service** (mockup S5b) opens a short explanation and the button (S11). Banner: S10. Withdrawing state with countdown and Get my money: S12.
- **Offered by itself when needed:** the site cannot reach the gateway, or Return to wallet did not finish within a few minutes → banner with the button.
- **Flow:** **Start the return** (one wallet confirmation, `RequestClose`, user pays gas) → the row shows "Withdrawing, ready in <time>" → after 24 h a working gateway sends `FinishClose` and the rest arrives; if it does not within 2 minutes, or is silent, the **Get my money** button (one more confirmation) → the row says what came back and links to the transaction. Two coins can be started, and fetched, with one confirmation. Top up is disabled meanwhile.
- **Third step, USDT only** (S12c, S12d; labels and layout: **Proposal**): the USDT arrives at Get my money, but the channel keeps its GRAM reserve, about 0.05 GRAM, until `DestroyClosed`. Our gateway sends that as soon as it works again; otherwise the owner can, 24 h after Get my money: button **Take back the reserve**, one more confirmation, attach 0.02 GRAM. The reserve is shown as its own row, outside the balance, because it cannot pay for requests. A GRAM channel has no such step. A new USDT channel can be opened meanwhile: it has another address.
- **If a payout bounced** the channel still owes money and `DestroyClosed` fails (118): the site then offers `RetryPayouts` first. Rare; no screen yet.
- **The money does not need our server:** the return by words works from the contract alone. The site itself is a static TON Site served by our server (checked 2026-12-23: the DNS record is an ADNL address, no storage bag yet); a mirror in TON Storage is planned, so that anyone can host a copy.
- **Last resort without the site:** a short guide in the public repo on sending `RequestClose` / `FinishClose` to the contract directly.

### 4.1 Which channel pays (decided by Denis 2026-12-18)
- The user picks the active channel with the coin button in the input (or by tapping a row in Balance). Change it any time, per request.
- If the active channel cannot cover the next estimate, the site **switches to the other channel automatically** and shows a snackbar "Paying with USDT now: GRAM channel is low".
- If neither covers it: Send locked, sheet "Top up GRAM or USDT".
- Default for a new user: the channel opened first.

## 5. Profile (S6)

Opened by tapping the domain or address.

**Guest profile (Denis, 2026-12-25).** Before a wallet is connected the top button says "Profile" (not "Connect") and opens a short profile: Balance, Referral programme, API, language, models, the GitHub and Telegram icons, Terms and Privacy. Nothing asks the gateway for anything personal. Balance shows only what it is and a "Connect wallet" button where the top-up would be; Referrals shows the description and the three steps; API shows the description, base URL and type, and "Connect wallet" instead of the keys. After the login the person lands on the same page with everything it has (`guest.tsx`, `wantLogin(page)`). History, Logins and Admin stay behind the login.

1. **Balance** — one row with the total; opens Balance (no separate Top up / Withdraw row).
2. **Referral programme** → S7.
3. **API** → S8.
4. Settings: **Theme** (System / Light / Dark), Language, **Delete all my chats** (asks once, S6d).
5. **Log out** (red) → section 8.
6. Footer: **official** Telegram and GitHub icons (`assets/brand/`; GitHub after the repo opens) and the words **Terms & Privacy**, each a link (`krimonai.ton/terms`, `krimonai.ton/privacy`); no addresses written out (Denis).

**Terms and Privacy** (Denis: they belong to krimonai.ton): static pages `krimonai.ton/terms` and `krimonai.ton/privacy` inside the same static site. The whole site is static already, so these pages never touch our server. No subdomains (Denis, 2026-12-18): paths only, `krimonai.ton/terms`, `krimonai.ton/privacy`. To check in the hosting spike: a static bag serves `terms/index.html` for `/terms`, but probably not arbitrary paths, so referral links may need `krimonai.ton/?r=<code>` instead of `krimonai.ton/<code>`.

Left out for MVP: mf0's achievements, gallery, memory, analytics, news, import (decided: short menu).

## 6. Referrals (S7)

- Link `krimonai.ton/?r=<code>`, copied and shared as `http://krimonai.ton/?r=<code>` so that it opens from anywhere. The code stays in the address until the person has logged in (2026-12-20: a static TON Site may not answer for `/<code>`; the site understands both).
- **Share:** inside Telegram's browser one button **Share** opens Telegram's share sheet (`https://t.me/share/url?url=…&text=…`). Everywhere else one button **Copy** only (Denis).
- How it works: "Invite people with your link. From every payment they make you get 2%, sent straight to your wallet by the contract, with the note 'Referral income from krimonai.ton'. Nothing to withdraw."
- Our own share is not shown here (Denis); the Terms say in general words that prices include a service fee (it is visible on-chain anyway).
- Stats: invited, active (paid request in the last 30 days, **Proposal**), paid to you in USDT and GRAM.
- "Run a big channel? Get 4% instead of 2%: write to @krimon in Telegram."

## 7. API (S8)

**No separate API channel (Denis, 2026-12-18).** API keys spend from the same GRAM / USDT channels as the site, by the same rules (active channel, automatic switch). A user can log out of the site and keep using us from Dictator; every request there is paid from these 1–2 channels. This needs a contract change, see 13.2.

- **Keys:** name + Create key; full key shown once; list with name, masked key, last used, ⋯ (Rename, Revoke).
- **No API limits** (Denis, 2026-12-18): the user decides how much to deposit and can withdraw any time; the deposit is the limit. One exception (Denis, 2026-12-20): at most 50 answers at the same time per account.
- **Connection card** with Copy on every field and Copy all (architecture 4.1). No model table: clients read `GET /v1/models`.
- **Works with Dictator:** a small visual line "krimonai.ton × Dictator × Telegram" and one sentence: "Dictator → Providers → Custom (OpenAI-compatible) → paste the card." Dictator confirms the card is enough (review 2026-12-18).
- **Errors in human words, inside the client's own UI.** Every error body carries a plain-language `message` the harness shows as is (architecture 4.3), e.g. `401 invalid_api_key` → "This API key is invalid or revoked. Create a new one at krimonai.ton → Profile → API." `402 insufficient_balance` → "Not enough money for this request: about $0.30 needed, $0.12 left in USDT and $0.00 in GRAM. Top up at krimonai.ton." Messages in the language of the key's owner (EN/RU/ZH).

## 8. Log out

Red button in Profile. Disconnects the wallet and the gateway session and clears this device: cached chats, attachments, keys. **Nothing is lost:** after connecting the same wallet again, on this or any device, chats and channels come back (section 13.1).

**Log out on all devices (Denis, 2026-12-20):** second button in the same sheet, with a question. Ends every login of the account at once; API keys stay, and the text says so. For a lost phone or a foreign computer.

**Removing the site in the wallet logs out too (Denis, 2026-12-20).** The site says why. With the page open it happens at once, with the page closed at the next visit. Limit: a wallet on a phone tells us through a relay that keeps the word for 5 minutes (MyTonWallet, by its public code); a page closed for longer does not learn of it, and that login ends by itself after 30 days. Browser extensions have no such limit.

## 9. Harness agents (API path, short)

1. On the site: log in, open or top up a channel, create a key, copy the card.
2. In Dictator (or any OpenAI-compatible client): Custom provider, paste, Check & Connect; models arrive from `/v1/models`.
3. Use. Each request is paid from the active channel; receipts on the site.
4. Errors arrive as plain sentences in the client (section 7).

## 10. The assistant knows about us

Asked about krimonai.ton, the assistant explains our strengths: payment channels, everything on-chain and checkable, referral payouts at every settlement, real pay-as-you-go. A short service note goes into the system prompt **in the site chat only**; nothing is injected into API requests (decided by Denis 2026-12-20).

## 11. Desktop

Layout approved by Denis 2026-12-19. Same screens and states.
- **Left:** logo, New chat, Search, the chat list (always visible, so there is no Chats button).
- **Middle:** the chat, message column at most 720 px wide; language, balance and domain top right. Models and prices, Terms and Privacy fill the middle.
- **Right:** one panel at a time: Balance, Profile, Referrals, API, wallet confirmation. The chat moves over and keeps working.
- Questions (delete, log out, withdraw all, new key) are dialogs; the model picker opens above the input.
- Connect shows browser extensions first and a QR code for a wallet on the phone.
- File picker and download use the OS dialogs.
- Telegram on macOS must get the desktop layout (Denis, 2026-12-19). Its window opened in a phone's shape. To check on the real site: the width the page gets, and whether the window can be widened; three columns do not fit a narrow window.

## 12. Figma: Telegram iOS UI Kit components

Navigation Bar, Button (Filled / Tinted / Gray / Disabled; Small Circled for the pill and the coin switch), Segmented Control (asset, presets, theme), List Item (channels, chats, models, profile), Section header/footer, Write Bar (input with attach), Snackbar ("Copied", "Paying with USDT now"), Main Button (Pay / Connect), Text Field (key name, model search), Placeholder (empty states), Tabs (model filters). Colours from "TWA Palette" (light and dark) as a start.

**Brand assets** (official files, unchanged, sources and owners' rules in `assets/brand/SOURCES.md`): Gram circular badge and diamond mark (ton.org/media), USDT circle (tether.to/en/media), Telegram logo (telegram.org/press), GitHub mark (GitHub's octicons). Downloaded 2026-12-18 with Denis's OK.

## 13. Architecture consequences

### 13.1 Chats follow the wallet (decided by Denis: reconnect must bring chats back)
Replaces the 2026-12-18 rule "nothing stored but the address and language". Facts checked:
- **TON Storage does not encrypt.** A bag is found by its BagID through the DHT; nothing in the docs limits who downloads it. A bag's ID is the hash of its content, so every new message would make a new bag, and each bag needs a paid storage-provider contract. It fits archives, not a live chat list.
- **A key cannot be derived from a TON Connect signature.** `signData` and `ton_proof` sign a timestamp set by the wallet, so the signature differs each time.

**DECIDED (Denis, 2026-12-19): points 1 and 2; passkey later.** Design: architecture 4.5 and 4.6.
1. Chats and generated media are stored on our gateway, **encrypted at rest** with a per-wallet key; the key is unlocked only after a fresh `ton_proof` login of that wallet. Honest wording in Privacy (S14): encrypted on our server, not end-to-end, the server handles the text while the user works; we do not read or sell chats; delete them any time.
2. Profile → "Delete all my chats" removes them for good.
3. Later: **passkey login** to the same account, and opt-in **end-to-end** storage on top of it (WebAuthn PRF). Not in the MVP, but the data model is ready for it. Not to be announced before the check in architecture 4.6 passes.
4. Later, "Archive to TON Storage" as an export of an encrypted bundle.

### 13.2 API from the same channels (decided by Denis; contract change)
Today a channel trusts one key, the browser's session key; API requests have no browser to sign vouchers. Denis decided: no API limits. Then a second, unlimited gateway key would make the browser key pointless (the gateway could spend the deposit through either), so:

**DECIDED (Denis, 2026-12-18):** each channel trusts **one session key made and held by the gateway** (per channel, in a hardware-backed secret store). Site and API spend through it alike.
- Gains: any device works right after login (no rotation transaction, 13.3 goes away); the API needs nothing extra; the browser keeps no secret.
- Cost, said honestly in the Terms: the gateway could charge up to the whole deposit. Limits: deposit at most 100 USD until the audit; the contract still pays only our fixed addresses and never more than the deposit; every charge has a receipt and a settlement on-chain; the user can close at any time (cooperative at once, or forced after 24 h).
- Needs: spec update, tests, gas run (the contract itself barely changes: `session_key` is the gateway's key).

### 13.3 Second device
With the gateway key (13.2, decided) a new device needs only a TON Connect login.

### 13.4 Other
- Balance in USD needs the gateway's live GRAM rate (swap.coffee prices).
- Referral stats need an indexer of our settlements.
- Generated media are fetched from the upstream at once and stored with the chat (upstream links may expire).
- Content rules and Terms, section 14.

## 14. Terms and content (draft points, for a lawyer's review)

The Terms and Privacy texts: [`legal/`](legal/).

**Who we are and why web3** (Denis): what krimonai.ton is; your account is your wallet (TON Connect), the site lives on TON (TON Sites, TON Storage), payments go through your own channel contract; no e-mail, no password, no card; unspent money can be withdrawn any time; contracts are public and verifiable.

**Responsibility:** the user is responsible for prompts and for how answers are used; answers can be wrong; no professional advice. This limits our liability but does not remove it: a service that sells access to models must still forbid clearly illegal use and act when it knows of it.

**Moderation (Proposal):**
- Upstream models differ: open models from several providers. Our model list is chosen by us, so the choice is ours too.
- Check requests before they are sent, at least for image and video generation (flagged input is not generated and costs only the check), and keep a short Acceptable Use list (CSAM, real-person sexual content, weapons of mass harm, malware against others, fraud).
