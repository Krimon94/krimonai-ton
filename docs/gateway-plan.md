# Gateway: module plan

2026-12-19. Code: `gateway/` (Rust, axum, SQLite). Design: `architecture.md` 3.3, 4, 10; contract rules: `contracts-spec.md` 4, 12. Where this file adds something new it says **proposal**.

One process behind two local proxies (the `.ton` proxy and, later, the https API domain). It listens on 127.0.0.1 only.

## Modules

| Slice | Module | Does | State |
|---|---|---|---|
| 1 | `ton` | Addresses, cells, public key from a wallet's StateInit | done |
| 1 | `proof` | `ton_proof`: signature, domain, time, network | done |
| 1 | `vault` | Master key, data key per account, encryption, login challenges | done |
| 1 | `store` | Accounts, sessions, chats, messages; migrations | done |
| 1 | `names` | Name limits (user-journey 3b) | done |
| 1 | `http` | Site API, error shape | done |
| 2 | `access` | Request limits, accepted Terms, wallets on sanctions lists | done |
| 2 | `regions` | Country rule | done, needs the https proxy to work for real |
| 3 | `upstream`, `models` | Generic OpenAI-compatible client, our model ids, prices, error mapping; nothing names the provider | done, tried with real requests (2026-12-19), not deployed |
| 3 | `pricing` | Estimate, `(upstream + overhead) × 1.12`, `max_tokens` cap | done |
| 4 | `cell`, `channel`, `wallet` | Cells, the contract's messages and data, the operator wallet | done, works on testnet |
| 4 | `asset`, `rate` | Units, the GRAM rate | done |
| 4 | `ledger` | Balance, holds, charges, which channel pays, what to settle | done |
| 4 | `chain` | Reads channels, sends settle / close / finish / retry / destroy | done; on testnet all but retry |
| 4 | `balance` | Site calls: open, top up, withdraw | done, works on testnet with a real wallet |
| 5 | `chat` | Every paid request from hold to charge; site chat with streaming, estimate, receipts | done, fake source only |
| 5 | `api`, `keys`, `texts` | `/v1/chat/completions`, `/v1/models`, API keys (hash only), errors in three languages | done, fake source only |
| later | | Files and pictures in the chat and the API | |
| 6 | `referrals` | Codes, who invited whom, stats, the referrer in new channels | done, works on testnet |
| 6 | `backup` | Encrypted backups; private duty processes | |

## Slice 1: login, accounts, chats (done)

| Call | Answer |
|---|---|
| `POST /api/auth/challenge` | `payload` for `ton_proof`, good for 10 min |
| `POST /api/auth/login` | `token` (30 days), account. Body: what TON Connect returned |
| `POST /api/auth/logout` | |
| `POST /api/auth/logout-everywhere` | Ends every login of the account, this one too. API keys stay |
| `GET /api/auth/logins` | The account's live logins: `id`, `device` (such as `iphone-telegram`, sent by the site at login; anything else is not kept), `created_at`, `current` |
| `DELETE /api/auth/logins/{id}` | Ends one login of the account; 404 if it has none such. The wallet stays connected to the site: only the wallet can disconnect it |
| `GET`, `PATCH /api/me` | address, language (en, ru, zh) |
| `GET`, `POST`, `DELETE /api/chats` | list, new, delete all |
| `PATCH`, `DELETE /api/chats/{id}` | rename, delete |
| `GET /api/chats/{id}/messages` | Messages are written only by the gateway while it serves a request (slice 5) |

Choices:
- **Challenge** carries its own expiry and our MAC, so strangers cannot fill the database. A successful login uses it up.
- **Public key** comes from the wallet's StateInit, whose hash is the address. Known codes: v3r1, v3r2, v4r2, v5r1, checked in tests against the code published by ton-org. Another version gets `wallet_not_supported`, and the log shows the code's hash.
- **Telegram's built-in wallet** (WalletTg, code hash `9149ae51…a768`) lets its owner change the key, so the one in the StateInit may be old and is never used. The StateInit still has to fit the address; then TON Center is asked on every login, without a cache: the account must be active with exactly this code hash, and `get_public_key` must give one number, which checks the signature. Only code we have read may use this way (`ton::WALLETS`). An account that does not exist yet (never sent anything; status missing, `uninit` or `nonexist`) logs in with the key in its StateInit (WalletTg stores it at bit 72: revision 8, seqno 32, subwallet 32): no contract means no rotation, and a deleted account would start again from that very StateInit (Denis, 2026-12-28). One cost: if TON Center wrongly leaves out an existing account, the anchor key is accepted, which matters only for a wallet whose owner has rotated away from a stolen anchor key. Frozen: `wallet_not_active`. No sure answer within 8 s, or a gateway without payments, which does not read the chain: `wallet_check_unavailable`, and nobody logs in.
- **Session token** goes in the `Authorization` header, not in a cookie: it works the same on `.ton`, where there is no https. The database keeps its hash. A script injected into the site could read it, so the site must never render answers as raw HTML.
- **Another wallet** inside a live session gets `409 other_wallet` (S1d). The database refuses to change an account's address.
- **Encryption**: XChaCha20-Poly1305, one random key per account, wrapped by the master key. Each text is bound to its chat, message and role. Titles are encrypted too. Not encrypted: wallet address, language, times, roles, sizes.
- **Deleting** overwrites the rows and empties SQLite's log. "Delete all" also replaces the data key.

Limits of this slice:
- Not yet tried with a real wallet: the tests sign with their own keys by the spec. First real login: on the server, or through a tunnel.
- The list of chats comes whole, because the search (S4e) runs on the site: titles are encrypted here. Messages come in pages since slice 5.
- Master key is a file with mode 600. On the proposed host the disk and memory are encrypted; a better store stays open (architecture 4.5).

## Slice 2, built part: limits, Terms, listed wallets (done)

| Call | Answer |
|---|---|
| `GET /api/terms` | `version`, the current one (`KAI_TERMS`) |
| `POST /api/terms` | Accept a new version inside a live session. Body: `version` |
| `POST /api/auth/login` | Now also needs `terms`, the version the person confirmed (S1a). Otherwise `409 terms_required`; the wallet's signature stays usable |
| `GET /api/me` | New field `blocked`: null, `terms_required` or `wallet_not_accepted` |

- **One gate:** `App::blocked` says why an account may not spend. Channels (slice 4) and paid requests (slice 5) ask it first. Reading and deleting chats never do, withdrawing will not either.
- **Terms:** the database keeps account, version, time, one row per change of version.
- **Listed wallets:** a file of raw addresses (`KAI_LISTED_WALLETS`), optional; a broken line stops the start. A listed wallet gets no new account. An account made earlier still opens, but cannot spend. No list is loaded yet: source and review schedule are open.
- **Limits** (numbers are proposals): 600 requests and 60 login calls a minute per visitor, then `429` with `Retry-After`. The visitor is the single `X-Adnl-Ip` header; none, two or a broken one means "unknown", and all unknown visitors share one count. For at most a minute the memory holds a keyed hash of the address, never the address. If many people turn out to share one proxy address, the numbers must grow.

## Slice 2: country rule (decided and built 2026-12-19)

**DECIDED (Denis, 2026-12-19).** The service must not be opened to the public before this works. The service must not be offered where it is not allowed.

- **Refused:** Iran, North Korea, Cuba, Crimea, the Donetsk and Luhansk regions; wallets on sanctions lists (built). The list is data with a date.
- **United States** (with its territories): not refused, but we take no payment. Login, reading and withdrawing work; opening, topping up and paid requests answer `403 payments_not_supported`.
- **Unknown country:** refused, like the list: `403 region_not_supported`. We do not hunt VPNs and give no advice on getting around the check.
- **Where:** `App::blocked` asks for the account and the place, so no paid call can forget it: at login, when a channel is opened or topped up, before every paid request, on the site and on the API.
- **Address of the visitor:** two ports, one per proxy. `KAI_LISTEN_HTTPS` takes `X-Real-Ip` from our https proxy, which **must overwrite** what the visitor sent. `KAI_LISTEN` (`.ton`) always counts as unknown, because a shared gateway may stand between. None, two or a broken header: unknown.
- **Privacy:** the country is found in memory for one request. IP addresses are not stored or logged.
- **Always works:** withdrawing, reading and deleting chats. So an account made earlier can still log in from a refused place (without it the money could not be taken out through the site); a new account is refused.
- **Text (approved):** «По вашему IP-адресу услуги KrimonAi не предоставляются. Если вы не находитесь в закрытом регионе, отключите VPN или прокси и попробуйте снова. Вывести деньги можно всегда.»
- **Database:** DB-IP City Lite, edition 2026-12, downloaded with Denis's yes; rebuilt 2026-12-21 with Kherson and Zaporizhzhia (3878 refused ranges, was 3532). CC BY 4.0: the site **must link to db-ip.com**. `examples/regions.rs` turns it into our table: only ranges and their rule, about 8 MB (git-ignored). It stops if one of the refused places is not in the source at all. The gateway does not start with a damaged table, and on mainnet not without one.
- **The Donetsk and Luhansk regions are refused whole:** the data is monthly and too coarse to split a region. The texts for people say the same.
- **Second list (Denis, 2026-12-19): networks of local providers.** The database alone was weak there: it knew about half of the addresses of six Crimean providers and none of two Donetsk providers; the rest was listed under Krasnodar, Rostov, Moscow. `gateway/regions/local-providers.txt` names 81 networks (how they were chosen is written there), `local_networks.py` gets their ranges from RIPE's public data, and all of them are refused whatever the database says.
- **What stays:** people of big mobile and national operators whose addresses are listed under another region still pass; customers of these 81 networks elsewhere (Krasnodar, Moscow, rented servers) are refused too.
- **Every month:** a new edition and new ranges (`local_networks.py`), a new table (`examples/regions.rs`), a restart. Once in a while: look for new local providers.

### Accepted Terms (built, see above; the idea is Denis's, the details are a proposal)

Login carries the version of the Terms the user accepted (S1a). The gateway stores account, version, time. Without the current version: `409 terms_required`. Withdrawing, reading and deleting chats work with a live session anyway. Reasons: `legal/README.md`.

## Slice 3: model source, models, prices (done)

Go-ahead from Denis, 2026-12-19. No new address for the site or the API yet: slices 4 and 5 call these modules. Tested against a fake source on localhost, and with real requests on 2026-12-19 (below).

**One paid request**, as slice 5 will run it:
1. `App::blocked`, then `Request::parse`: checks the body and counts the prompt.
2. `Rates::quote`: `estimate` to show, `hold` for the voucher, `max_tokens` for the source. Or a refusal: `402 insufficient_balance`, `400 context_length_exceeded`.
3. `Upstream::complete` or `Upstream::stream`.
4. `Rates::charge` with the tokens used, at most `hold`. After a cut stream, or when the reader left, `Stream::used` gives the tokens; None means nothing to charge.

**`upstream`**
- Address, key file, model list and overhead come from the configuration (`KAI_UPSTREAM_URL`, `KAI_UPSTREAM_KEY_FILE`, `KAI_MODELS`, `KAI_OVERHEAD_BPS`): all four or none. With them the check before sending is always on (`KAI_SCREEN_MODEL` changes its model). Without them everything else works. The address must be https; http only for localhost.
- **Requests are built anew.** Passed on: messages, tools of type `function`, and the usual settings. Unknown fields are dropped (`user`, `metadata`, plugins, ...), so nothing about the caller goes out and no paid extra gets in. Refused with `400 invalid_request`: `n` above 1, pictures and files (a later step), other kinds of tools.
- **Answers are built anew** from known fields: our ids (also of tool calls), our model id, our time. Headers, provider names, costs and fingerprints are dropped. The texts of the model pass unchanged: a model may still say who made it.
- **Errors**: our codes and sentences. The log gets a number and a few words of ours, never the source's text or address.

| What happens | Answer |
|---|---|
| Wrong parameters | `400 invalid_request` |
| Prompt too long | `400 context_length_exceeded` |
| Down, busy, too slow, refuses our key or balance, does not know the model | `503 upstream_unavailable`, not charged |
| Error 500, nonsense, empty answer | `502 upstream_error`, not charged |
| Stream breaks after the first words | `upstream_error` as the last event, only the received part is charged |

- **Time limits (proposal):** 10 s to connect, 120 s of silence in a stream, 15 min for the whole answer. No automatic second try: it could cost twice.
- **Missing or impossible usage numbers:** we count ourselves, roughly (below), and mark it (`counted_here`).

**`models`**
- A JSON file on the server, not in the repository, because it names the models at the source. Format: `gateway/models.example.json` (made-up values). A mistake in it stops the start.
- **Open-weight only:** each model states its licence; only MIT, Apache-2.0, Llama and the own licences of GLM-5.3 and Kimi K3 (read 2026-12-20, they leave out relaying) load. The statement is ours: check the real licence when a model is added. Other open licences (Modified MIT, for example) are added to the list in the code after reading them. Llama also asks for a notice on the site.
- `GET /v1/models` says in `architecture` what our API takes and gives (`input_modalities`, `output_modalities`), not what the model could do elsewhere. Text only until pictures are built (docs/models.md).
- Our ids start with `kai-`.

**Money for agents (Denis, 2026-12-21)**
- `GET /v1/balance` with an API key: every open channel (`amount` in the coin with all decimals, `available_usd`, `main`), `pays_with`, `total_usd`, `top_up` (links to the balance page, from `KAI_SITE`: Telegram's .ton first, then the web) and `message`, one sentence in the owner's language that an agent can show as it is.
- `PATCH /v1/balance` `{"asset": "gram"}`: the same as the coin button on the site. Without a channel of that coin it still becomes the main one, the other pays meanwhile, and `message` says so with the link.
- **One request from two channels (2026-12-21):** if neither is enough alone but both together are, the chosen one holds all it has and the other the rest. After the answer the first pays up to its hold, the second the rest; each channel's charges still add up to its own total, so settlements do not change. One receipt: the second channel's row points at the first (`charges.part_of`) and shows as `also`. Only between channels with the same fee. Never without the person's word (Denis, 2026-12-21): without it the request is refused with `both_channels_needed` (402) and nothing is held; the message says what each channel has and how to agree. The site learns it from the estimate (`also`) and asks "Pay from both channels?" Yes / No before sending; an agent asks its person and sends the same request again with `"both_channels": true`, or the header `X-Both-Channels: yes`.
- A new price needs a restart. The daily refresh (architecture 4.4) comes later.

**`pricing`**
- Unit: pUSD, a millionth of a micro-USD, as whole numbers. Prices in the file are text ("0.27" USD per million tokens, up to 6 decimals), so no floating point anywhere.
- `price = tokens × price per token × (1 + overhead) × 1.12`. Fee-exempt accounts: without the `× 1.12`. The exemption is fixed per channel (`feeBps`), so the private list of wallets comes with `channels`.
- **Rounding:** multiply first, divide once. Estimate and hold round up, the charge rounds down, so a person never pays more than cost + 12%. In messages, the money needed rounds up to a cent, the money left rounds down.
- **Overhead** is a share of the model's cost (**proposal**): settlements and swaps grow with the money that moves. **Temporary value: 2%** (`KAI_OVERHEAD_BPS=200`), an estimate until measured: about 1% for network fees, the rest is reserve.
- **Texts (DECIDED, Denis, 2026-12-19):** they promise the model's price + network costs + our fee, never "the real cost". Our prices use the list price.
- **Hold** = price × 1.15. `max_tokens` is the smallest of: the caller's limit, the model's limit, the room left in the context, what the money pays for. A request is refused only if the money does not cover an answer of usual length (`typical_output` of the model, **proposal**).
- **Counting the prompt: two counts** (2026-12-19, fitted to real numbers of the five models, about 50 kinds of text: code, data, 25 languages).
  - `most` is for the hold and the estimate: what the model that needs the most tokens would count. Digits cost a whole token each (Qwen counts so), signs 3/4, changes of case and non-Latin letters more. Plus 64 per request, 4 per message, and with tools 200 + 24 per tool.
  - `quarters` is a usual number (Latin 1/4, other alphabets 1/2, Chinese and emoji 1). People are charged by it, only when the source sends no numbers.
  - Result: every text stayed within the 15% margin. Two languages were outside it in the checks on new texts (Polish, Telugu) and Tamil just over; their weights were raised afterwards. A language or a format nobody measured can still be above.
  - Price of it: the hold and the estimate are too high for most texts: the prompt part by 10–60% as a rule, 2–3 times for Arabic, Thai and the scripts of India. The charge is not touched: it uses the real numbers.
  - A new model with another tokenizer needs the same check before it enters the list.

**Real requests (2026-12-19)**, 5 models × 9 requests through this client, by `gateway/examples/live.rs` (costs money, prints counts and prices only):
- Whole answers, streams, long answers and tool calls worked on all five. Every answer came with token numbers.
- Our cost equals the money taken from the balance to the last digit for four models. Qwen cost exactly twice the listed price: our account has its own price. **The daily price refresh must read the price our account pays, not the general list.**
- Real prompt tokens against our count (561 / 859 / 673 / 541 counted):

| Text | gpt-oss | Qwen4 | GLM Flash | DeepSeek (both) | Real / counted |
|---|---|---|---|---|---|
| English | 533 | 498 | 486 | 470 | 0.84–0.95 |
| Russian | 653 | 617 | 597 | 701 | 0.69–0.82 |
| Chinese | 708 | 433 | 477 | 421 | 0.63–1.05 |
| Rust code | 860 | 921 | 805 | 821 | **1.49–1.70** |
| One small tool (51 counted) | 130 | 177 | 164 | 275–284 | **2.5–5.6** |

- **FIXED the same day:** code was undercounted by up to 70% and tools by 80–230 tokens, above the 15% margin, so the hold capped the charge (three code requests paid 89–92% of the price). The table shows the old count; the new one is under "Counting the prompt".
- **GLM Flash can think without end:** the story request spent all 2,500 tokens on reasoning and returned no text, paid in full. `typical_output` of 500 is too small for thinking models, and the chat sets a low `reasoning_effort` by default (slice 5).
- First words after 0.4–3.2 s. Pictures are not a part of the gateway yet.

**For the next slices**
- `Store::hold` before the source is asked, then `charge` or `release`, also when the reader leaves.
- A reader who leaves pays too: `Stream::so_far`, see slice 5.

## Slice 4: channels (built 2026-12-19)

Tested in the emulator (the gateway's own messages against the real contract), against a made-up chain on localhost (silence, lost orders, restarts, parallel requests), not yet on testnet. No new dependencies.

| Call | Answer |
|---|---|
| `GET /api/balance` | Channels with stage, money, room left, fee, `ready_at` (when a withdrawal without us can be finished); total in USD (null while GRAM has no rate); GRAM rate |
| `GET /api/balance/wallet` | What the wallet itself holds: `gram`, `usdt` in units, null when unknown |
| `POST /api/balance/open` | Body: `asset` (`gram`, `usdt`), `amount` in units. Returns `id`, `valid_until` and `messages` for TON Connect |
| `POST /api/balance/top-up` | Body: `id`, `amount`. The same form. The first USDT comes with `open`: two messages, one confirmation |
| `POST /api/balance/withdraw` | Body: `id`. Works for blocked accounts too. No wallet confirmation |

Opening and topping up ask `App::blocked` first. Amounts: 1 to 100 USD; the cap is fixed in units at opening and counts everything ever put into the channel. One active channel per asset; one that waits for the owner's 24 hours does not count (2026-12-20). 20 unopened offers an hour per account.

**Money in the database (`ledger`)**
- A request first holds the most it can cost; parallel requests never use the same money. Then the hold is replaced by the charge, never above the hold.
- Holds are rows, not vouchers. A voucher is signed only to settle or close, for the exact total, so a hold can never be settled (simpler and stricter than the first design).
- The rate is fixed when the request starts. Every charge is added in billionths of a unit; only the total is rounded, down. A receipt's units are the difference of two rounded totals, so receipts add up to the settlement exactly.
- The preferred asset pays if it covers the request, otherwise the other one. One request is never split.
- A settlement is due at 1 USD unsettled, and on a forced close for any amount. If it does not go through for 30 minutes, the channel takes no new requests (`payments_paused`), so we risk little when the chain is down.
- Withdraw all waits for running requests, then closes. Holds forgotten for 30 minutes are dropped; a restart drops all.
- An offered address is kept for good and never served again.

**GRAM rate (`rate`), DECIDED**
- Sources: swap.coffee, tonapi, Kraken, once a minute. Kraken replaced CoinGecko, whose free access has no clear commercial licence. Kraken's terms for market data are **not checked yet**.
- At least two answers not older than 10 minutes and within 3% of the middle one; of these the highest counts, the best for the person. Otherwise `gram_rate_unavailable`: no new GRAM requests or channels. USDT, running answers, settlements and withdrawals go on. It ends by itself.
- USDT counts as 1 USD.

**Chain (`chain`)**
- TON Center API v3, all channels in a few questions, every 30 s (10 s while somebody waits). Not used if its last block is older than 5 minutes. **To check on testnet:** whether its answers are final.
- One order of the operator wallet at a time, up to 100 messages. It goes again only after its 2 minutes ran out; the contract refuses doubles.
- A closed or withdrawn channel is gone after 3 answers in a row without it, an open one after 30.
- Short of GRAM: sends what fits and logs it. The wallet needs a balance alarm (ops, slice 6).

**Configuration:** `cargo run` without settings lists it. It is a wallet of its own with 5-10 GRAM; income goes to other wallets, whose keys are not here. Denis makes it himself, and the TON Center key too.

**Left:** the testnet run.

## Slice 5: chat, receipts, API (built 2026-12-20)

Tested against a made-up model source on localhost: parallel requests, broken and slow streams, readers who leave (also over a real socket), no money, refused places. Not tried with a real model, a real wallet or our https proxy. No new crates.

| Call | Answer |
|---|---|
| `POST /api/chat` | Body: `chat` (none: a new one), `model`, `content`, optional `reasoning_effort`. Without `content` the last question is answered again (Retry). A stream of events, see below |
| `POST /api/estimate` | The same body. `estimate_usd`, `max_usd`, `full_usd` (the most if the balance were no limit), the `asset` that would pay, `error` if it would be refused now. Holds and saves nothing |
| `GET /api/chats/{id}/messages?before=` | Pages of 100, the newest first; `more`. Answers carry `ending` (`whole`, `limit`, `cut`, `stopped`) and `receipt` |
| `GET /api/receipts?before=`, `GET /api/receipts/{id}` | Pages of 50: model, tokens, price with its two parts, asset and units, rate, channel, `settled`, from the site or which key |
| `PATCH /api/balance` | The coin button: `asset` that pays first, for the site and for programs. `GET` shows it as `pays_with`; at first it is the channel opened first |
| `GET`, `POST /api/keys`, `PATCH`, `DELETE /api/keys/{id}` | Names and endings; the key itself only in the answer to `POST` |
| `GET /v1/models` | Open to guests (the site's price list). Our prices for one token, with everything in them. A wrong key is refused here too, because programs check their settings with this call. Also `task`, `title`, `description` in the key owner's language (guests: English or `?language=`), the aliases `kai-<task>` with `alias_of`, and `groups` for the site (docs/models.md, "Names by task"). An alias answers with the real model in `model` and on the receipt |
| `POST /v1/chat/completions` | OpenAI format, whole or streamed |

**Events of `/api/chat`:** first `chat`, `title` (of a new chat) and the saved `question`; then pieces in the OpenAI format; then `answer` with its `receipt`; then `[DONE]`. A broken answer has an `error` event before `answer`, and no `[DONE]`. Lines `: wait` are signs of life every 5 s.

**DECIDED (Denis, 2026-12-20):**
- **Who leaves pays** for the prompt and for what the model wrote until then, also before the first word: we are billed too, and otherwise anybody could drain us for free. If the source or we fail before the first word, it is free as before. Terms changed.
- **A chat too long for the model** is refused in plain words (new chat or another model). Nothing is dropped silently.
- **Little thinking by default** on the site (`reasoning_effort: low`, or the lowest level above `none` when the model has no `low`); the API passes on what the program says.
- **Levels of thinking (2026-12-28).** A reasoning model in `models.json` may list `efforts`, the levels it took when tried on the live API (`none`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max`). `GET /v1/models` shows them as `reasoning_efforts`. A level outside the list is refused with a plain `invalid_request` before the source is asked; without a list, any usual level passes. The site shows a menu next to the model when there are at least two levels, and keeps the choice per model on the device.
- **A short note about krimonai.ton** goes to the model with every message on the site, never through the API. Text: `NOTE` in `chat.rs`, about 150 tokens, paid by the person.

**Choices (Claude):**
- **A paid request runs in its own task.** It ends in a charge or a release also when the connection is gone. The source is cut off at once when a streaming reader leaves.
- **A whole answer (no stream) is paid in full** even if the program hung up: the source cannot be stopped in the middle.
- **The HTTP answer begins with the first word, or after 5 s.** So most failures still have a proper status. A failure before that leaves no question and no chat behind.
- **Charge, receipt and answer are saved in one step.** If the chat was deleted meanwhile, the charge stays.
- **Retry** replaces the earlier answer to the same question once the new one has something to pay for; both receipts stay.
- **One answer at a time per chat**; a second request waits up to 6 s (for a Stop to arrive), then `409 chat_busy`.
- **Thoughts of the model** are passed on while they come, but not saved. An answer that was only thoughts is saved empty.
- **Keys** look like `sk-kai-…`. A key opens only `/v1`, a session only `/api`. Last use is written once a minute at most. After a revoke the row is gone; receipts stay without the key's name.
- **Public ids of receipts are random**, so they do not tell how many requests we serve.
- **Errors on `/v1`** are in the language of the key's owner. `invalid_request` stays English (for programmers), like errors before the key is known. The Russian and Chinese texts are Claude's; a native speaker should read the Chinese ones.
- **Content rules** have a code, `400 content_refused`, recognised by the usual names of that error. What our real source sends is not known yet.
- **Check before sending (Terms 6, `screen.rs`, 2026-12-21, redone 2026-12-22).** Every paid request, on the site and through `/v1`, after the hold and before the model: the texts of all messages, newest first, at most 40,000 characters, go to a small classifier model as one ordinary chat call (model set by `KAI_SCREEN_MODEL`). Its system message is our policy (`screen::POLICY`, the list of Terms 6 with labels); it answers `{"violation": 0|1, "label": ...}`. Tried 2026-12-22 on 18 real requests in EN/RU/ZH (8 allowed: adult content, satire of politicians, a children's story with a horse, sex education, plain violence, history of an attack; 10 refused, one for each reason and language): all 18 as expected. Adult content, hate, harassment, plain violence, history and satire pass. Refused: `400 content_refused` with `reason` (`minors`, `animals`, `mass_harm`, `real_person`, `sexual_violence`, `threats`, `trafficking`) and a sentence in the key owner's language; the hold goes back. The check fails, is late (60 s) or its answer has no verdict or an unknown label: `503 upstream_unavailable`, nothing sent, nothing charged. We pay the check (about 0.0001 USD for a usual request). The gateway keeps the classifier warm with a harmless text every few minutes (`keep_warm`, about 0.01 USD a day) and waits up to 60 s. The log gets the rule that refused and every hundredth check the counts, never a text. The stand's made-up source answers the check too, by words (`minors`, `animals`, `bomb`, `unchecked`). Not yet: pictures (the classifier reads text only), a text for each reason on the site (it shows the general one with a link to the Terms), several messages in one call tried for real (only single requests were).
- **Closed models (Denis, 2026-12-20 and 2026-12-22).** GPT and Claude are on the site only: a model with `"closed": "<maker>"` in the model file is never given through `/v1` (`403 site_only`, and a program's `GET /v1/models` does not list it), never stands for an alias, and is the third row of its group (`"closed"` in the group, "Closed model" on the site). It answers only where its maker allows its API: the visitor's country by the real address (https way; on `.ton` there is none, so no) from `KAI_COUNTRIES`, a table made by `examples/countries.rs` from DB-IP Country Lite (CC BY 4.0, downloaded with Denis's yes 2026-12-22, git-ignored), against the maker's list in `gateway/closed/<maker>.txt` (OpenAI 208, Anthropic 185 countries, read 2026-12-22 from their pages). Elsewhere: `403 model_not_in_your_country`, nothing charged. Our own refused places come first as for every model. Without the table closed models answer nobody (on the stand without a table of regions: everybody). The site's requests come straight over https even when the page comes over `.ton` (`VITE_API`), so the gateway has the real address (or the person's VPN) for every request; the TON node's address is never used. The site shows GPT and Claude only to those who ask (an optional box in the rules, or the profile switch; kept in the browser only), and `GET /v1/models` gives each such model its `maker` and `here` (allowed where the visitor is now), so the site greys the others ("Not available in your country"). Everywhere people read "GPT" and "Claude", never "closed models", and the refusal says it is the makers' requirement (Denis, 2026-12-22). Open: occupied parts of the Kherson and Zaporizhzhia regions, which Anthropic excludes, are not told apart (the country table has no regions).
- **CORS:** `KAI_ORIGINS`, exact addresses only. Needed: `tonsite://` and `http://` with the site's name, and the `https://` host of Telegram's gateway on Android.
- A body of a chat request is at most 4 MB.

**Not yet:** files and pictures; a link to the settlement's transaction on a receipt (it shows the channel and `settled`); `/v1/responses`.

**When our prepaid money at the model source is almost gone** (2026-12-20): with `KAI_SOURCE_STATE`, a small state file written by a private duty process, less than 3 USD means `503 upstream_unavailable` before any money is held. A word older than 30 minutes is ignored.

**When it is full** (2026-12-20): at most `KAI_MAX_ANSWERS` answers at once, default 500, then `503 service_full`, not charged. One account at most `KAI_MAX_ANSWERS_EACH` of them, default 50 (Denis), then `429 too_many_answers`, not charged. The limits that systemd and nginx need are set at deploy.

**For the deploy:** nginx needs `client_max_body_size 4m`, `proxy_buffering off` for streams (we also send `X-Accel-Buffering: no`), and `proxy_read_timeout` of 15 minutes, because a whole answer is silent until it is ready. The gateway stops cleanly only on SIGINT: systemd must send that (`KillSignal=SIGINT`) and wait, otherwise running answers are lost unpaid.

## Slice 6, first part: referrals (built 2026-12-20)

| Call | Answer |
|---|---|
| `GET /api/referrals` | `code`, `share_bps` (200 or 400), `invited`, `active` (paid for something in 30 days), `paid` in units of each coin |
| `POST /api/referrals` | Body: `code`. Always `{}`, so nobody can find out which codes exist |

- The code is the last 6 characters of the `UQ…` address, longer if somebody has the same end. Made when first asked for, then fixed.
- The first link counts, and only before the account's first channel has opened. One's own code and unknown codes change nothing.
- The referrer, the share and the comment in the referrer's language are signed into each new channel. Exempt wallets have no referrer; a listed referrer gets nothing in new channels.
- A higher share (for example 4%): partners agreed with us; the share is set per partner on the server. Channels already open keep their share.
- `paid` is computed from settled sums by the contract's own formula, not read from payouts.

## Contract rules for slice 4

1. **F4:** a new nonce for every channel; an address that was ever served is never served again. The database keeps every channel address for good, with a UNIQUE constraint.
2. `validUntil` of `Activate` is 10 minutes ahead.
3. One session key per channel, made here, never changed, wrapped by the master key.
4. Vouchers only grow. The total is in the database before a voucher is signed, so a restart never signs a smaller one.
5. Settle at about 1 USD unsettled, at close, and when `RequestClose` is seen. On `RequestClose` the gateway settles; it sends `FinishClose` only after the owner's 24 h are over (changed 2026-12-20).
6. `DestroyClosed` as soon as the close transfers are confirmed; also after a forced close, which returns the user's GRAM reserve (S12c). The gateway sends it 5 minutes after the close; an owner's own `DestroyClosed` after that finds no contract and is refused. This is how the refusal seen once on the stand was repeated on 2026-12-20: `stand/day` also makes the gateway's 5 minutes pass, so it was 2 seconds faster. To try the owner's button on the stand, use `stand/down` first.
7. GRAM to attach: 0.17 for a jetton settle, 0.22 for a jetton close.
8. Close gas is ours, except for a wallet with more than 3 open-and-close cycles in 30 days without a paid request.

## Found while building

- **`.ton` alone is not enough in Telegram iOS** (2026-12-19). **DECIDED (Denis, 2026-12-19): the site stays on `.ton`; chat, login and the API go through an https domain in the background. He buys it before the release, Claude says when.** Consequences:
  - The site calls the gateway through our https API domain (with CORS for the `.ton` origins: `tonsite://` on iOS and macOS, the gateway's `https://` host on Android), at least where the `.ton` way cannot carry the request. So the https domain is needed for the first version, not only for the API stage. Where that domain is blocked, the site does not work in Telegram iOS.
  - **Chat answers stream only over https.** On `.ton` the whole answer comes at the end (Brave, tonutils-proxy) or not at all after 60 s (Telegram iOS, macOS, Android).
  - Telegram on Android carries a whole POST through `.ton`, so short API calls could go that way there. One way for all apps (https) is simpler.
  - **Who sees the address.** In Telegram the site sees Telegram's gateway; Telegram itself sees the visitor's address and the requests. With a TON proxy of one's own (Mac test) the site did see the visitor's address. Privacy texts must not promise more.
  - The site must not need a secure page: no `crypto.subtle`, clipboard API or `randomUUID` without a fallback. `crypto.getRandomValues` works.
  - The TON Connect manifest and icon live on the same https domain. `KAI_DOMAINS` then holds both names.
  - Limits by `X-Adnl-Ip` would hit everyone behind a shared gateway. On the https way the gateway sees the visitor's own address.
  - The country check rests on the https way; on `.ton` in Telegram the address says nothing.

- **Backups and "Delete all my chats".** Architecture 4.5 said old backups become unreadable after the data key is deleted. That is true only if the wrapped keys are not in the same backup, because we keep the master key. **Built instead (2026-12-20):** one copy with both, but no copy is kept longer than 7 days and the master key is never in it. Deleted chats are then gone everywhere after 7 days; Privacy (S14) should say so.
- **30 seconds.** The `.ton` proxy seems to give each request 30 s in total (its source code). Long answers may need to be continued by the site. The server test measures it.
- **Google closed picture models (2026-12-22, Denis).** Nano Banana 3, 2 Fast and Pro are closed picture models of maker `google` (`gateway/closed/google.txt`: 231 countries from aistudio.google.com/docs/available-regions, names turned into ISO codes by hand; not on it: Russia, Belarus, China, Hong Kong). They are priced by resolution (`images: {"2k": ..}`) and sent on as `size: "2k"` on the OpenAI-style call. Not verified with a real call: that the model source takes `size` so, and the aspect ratio (not used). Google's text Gemini models are not offered.
