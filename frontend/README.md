# Site

TypeScript, React, Vite. Screens: [`docs/user-journey.md`](../docs/user-journey.md), mockups in `docs/mockups`. Calls: [`docs/gateway-plan.md`](../docs/gateway-plan.md).

```
npm ci              # versions are pinned; install scripts of packages are off (.npmrc)
npm run check       # types
npm test
npm run build       # into dist/
```

## Local stand

No wallet, no money, no real model, nothing leaves the computer except the list of wallets that TON Connect loads. Two terminals:

```
(cd gateway && cargo run --example stand)
(cd frontend && npm run dev -- --mode stand)      # http://127.0.0.1:5173
```

`--mode stand` adds a test wallet to the page (`dev/wallet.js`); it signs the login like a browser wallet. It also sends payments to a made-up chain, where they arrive after 4 seconds. Wallets 1 to 9: `?wallet=1` has money in both coins, `3` has very little here and almost no GRAM in the wallet, the others start with nothing here. Everything is in memory and gone when the stand stops.

```
curl -X POST 127.0.0.1:8082/stand/day       # 24 hours pass on the chain
curl -X POST 127.0.0.1:8082/stand/down      # the gateway goes away; again: it comes back
```

Without internet TON Connect cannot load its list of wallets and does not know the stand wallet: the login hangs at "Continue in Stand wallet". Then log in from the console: `/api/auth/challenge`, `/stand/connect` with that payload, `/api/auth/login`, and put the token in `localStorage['kai.token']` (done so 2026-12-22).

`window.standRefuses = true` in the browser console makes the wallet refuse. `standLeaves()` removes the site in the wallet.
The made-up model listens to words in the message: see `gateway/examples/made_up/mod.rs`.

## Testnet, with a real wallet

The gateway and the site on this computer, the contracts on testnet, the model made up. Every message to the chain is real (test coins). What must be in `~/.kai-testnet` is written in `deploy/testnet.sh`.

```
deploy/testnet.sh
(cd gateway && cargo run --offline --example model)
(cd frontend && VITE_CHAIN=https://testnet.toncenter.com/api/v3 npm run dev -- --mode testnet)
```

One answer costs about 0.1 USD, 1000 Cyrillic letters in the question about 0.06 USD more; `long` in the message makes it about 1 USD, enough for a settlement. The test USDT comes from `contracts/scripts/testnet-usdt.tolk`. With `VITE_CHAIN` on testnet the links lead to the testnet explorer. The wallet reads the manifest on https://krimonai.com (`deploy/landing.sh` puts it there): MyTonWallet loads it through its own server, so one on this computer is refused ("Connection declined").

## What is where

`store.ts` state, pages, language, theme · `api.ts`, `events.ts` calls and streams · `session.ts` login, TON Connect · `chat.ts` chats, answers, money · `texts.ts` every text · `flow.ts` lets the words of an answer come evenly, in every frame of the screen, without flickering marks · `check.ts` checks a new contract before the wallet opens (code, address, owner, 24 hours, 12%) · `money.ts`, `contract.ts` payments, and the contract read without the gateway · `*.tsx` screens · `style.css` colours and both layouts (900 px is the border).

Built (first part): guest home, rules, login, ended session, another wallet, log out; chats with search, rename, delete; talk with streaming, stop, retry, estimate, receipt, coin, model list and card; model picker by task (best choice and cheaper, the rest under All models, plain words on the card, in the page's language; a new chat starts with the first task's best choice); trouble and offline; profile with theme and language; Terms and Privacy from `docs/legal`.

Built (pictures MVP, 2026-12-21, stand only): a picture model from the "Pictures" group draws one picture from the text in the input (`/api/images`, not streamed), "≈ $X per picture" under the input, the picture in the chat with Download. The picture stays on this device only, in IndexedDB (`pictures.ts`), shown only from `blob:`; the chat on the server keeps the prompt and a line with the receipt, so another device shows where the picture is. Deleting a chat deletes its pictures here. The markdown of answers still turns a picture from an address into a link. No Stop while a picture is made: the source cannot be stopped. See `docs/media-plan.md`.

Built (second part): balance, top up, withdraw, payment history with receipts (`balance.tsx`); withdrawal without the service (`exit.tsx`, `#/exit`, also for guests and by a pasted address); API keys (`keys.tsx`); referrals (`referrals.tsx`).


`index.html` asks a script or style file of the site again when it does not come (up to 4 more times, 0.7 s, 1.4 s, ... apart): over TON about 3 loads of 10 ended with 504 (2026-12-22). After that it shows "The TON network is not answering right now" (EN/RU/ZH) and a Reload button instead of a white page. Tried in headless Brave against a server that failed the script 2 and 9 times. Before the word it asks the page itself anew once, past every cache (`?fresh=`): Telegram on an iPhone kept the page of an older release, whose files were gone, and showed only the word (2026-12-21). Since then the server sends the page with `no-cache`, keeps the files of the last releases, and answers 404 for a file it does not have.

Different from the mockups, on purpose:

- The choice of a wallet and "confirm in the wallet" (S1b, S1c) are TON Connect's own windows. They know Russian and English only.
- No type filters in the model list: `/v1/models` has text models only and says nothing about who made a model or what it is good at.
- Links lead to the contract in an explorer; only the exit page links to the transaction that paid.
- The referral link is shown as `krimonai.ton/?r=<code>`, copied and shared with `http://` in front: a site in TON Storage may not answer for `/<code>`. The site understands both.
- The exit page reads the contract through the public TON Center, since our gateway may be down.

The referral page has one button: Share in Telegram's own browser, Copy everywhere else (`inTelegram` in `format.ts`). Not tried in a real Telegram; on Android it rests on how Telegram's gateway names its host, and if that is wrong the button stays Copy.

Verified on testnet with MyTonWallet in a desktop browser (2026-12-20): login, referral, opening in GRAM and USDT with one confirmation, top up, settlement with the referrer's share, return, return without the service (a wait of 10 minutes instead of 24 hours) finished by the person and by the service, an empty address on `#/exit`.

Repeated the same day with contract 1.0.0: the check of the contract, opening and top up in USDT, settlement, return in GRAM, return by words without the site.

The same day on the deployed site, by Denis on an iPhone (Telegram, the `.ton` test domain, MyTonWallet): login with our icon, top up, a streamed answer, return, logging out by removing the site in the wallet with the page open and closed.

Not verified: Android, other wallets, the real 24 hours, payments on mainnet.

Before a deploy:

- `public/wallet.json` (the TON Connect manifest) must be on https. After a change it needs a **new name**: MyTonWallet's server gave out the old file for hours (seen 2026-12-20, also with `?v=2`), so the icon was missing. It names `icon.png` (180 x 180, no round corners: wallets cut them); `deploy/landing.sh` puts both there. A wallet lists every connection under the name in its card, so the site asks for `public/wallets/<device>-<app>.json` ("krimonai.ton · Mac · Brave", `src/device.ts`; only these words leave the device). The cards are made from `src/device.ts` by the command in `tests/device.test.ts`; a new device or app needs new cards and `deploy/landing.sh`. `KAI_DOMAINS` must hold the domain wallets sign for.
- The gateway's address and the manifest's are in `api.ts` and `session.ts`; `VITE_API` and `VITE_MANIFEST` change them for a build.
- Mainnet build must also set `VITE_OPERATOR` (operator wallet), `VITE_OPERATOR_KEY` (its public key, 64 hex), `VITE_OPS_WALLET`, `VITE_TREASURY`: `check.ts` compares the gateway's offer with them and refuses every payment if one is missing. Only a build with `VITE_CHAIN` off the mainnet (testnet, the local stand) may leave them out. `VITE_CSP_CONNECT` adds origins to the build's Content-Security-Policy (`vite.config.js`).
- The Terms and Privacy pages show the drafts with their marks.

TON Connect sends no statistics (`analytics: off`), but the wallet window loads its list and pictures from the TON Connect hosts, and its QR code opens connections to the relay servers of about 25 wallets. They see the visitor's IP address and the site's address. The exit page asks TON Center, which sees the IP address and the contract's address. Privacy says so.
