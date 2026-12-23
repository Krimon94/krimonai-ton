# KrimonAi.ton

AI chat and an API on TON. You log in with your wallet, pay for each request, and take back what you did not spend.

I am Denis, and this is my project. I wanted an AI service without an email, a card or a subscription, where the money I put in stays mine until I use it. TON has the parts for that: wallets, smart contracts and sites on `.ton`.

**Live on TON mainnet since 23 December 2026. It is an MVP.** The contract has had no outside audit yet, so one balance is capped at 100 USD. When it is spent you can top it up again.

**English**

https://github.com/user-attachments/assets/a5004687-442d-4a5b-9caa-b0679f4a8855

**Русский**

https://github.com/user-attachments/assets/9dfeeba9-fc35-41f3-9034-5a865a8dd32a

## How to open it

- **Phone:** open `krimonai.ton` in Telegram's built-in browser.
- **Telegram on a computer:** open `tonsite://krimonai.ton`.
- **Browser on a computer:** [Brave](https://brave.com) with the MyTonWallet extension, which gives it a TON proxy.

## How it works for you

1. Open the site and log in with your TON wallet through [TON Connect](https://github.com/ton-blockchain/ton-connect). Your account is your wallet: no email, no password.
2. Put in 1 to 100 USD, in GRAM or USDT. The money goes into a small contract of your own, not to my wallet.
3. Ask. Before you send a message you see about what it will cost, and after it you get a receipt.
4. Programs can use the same balance through an API key.
5. Take the rest back whenever you like.

> **If our service is gone**
>
> Your contract listens to your wallet directly. Send `Return krimonai.ton` to it, wait 24 hours, send it again, and your money comes back, with no site and no server of ours. Step by step in English, Russian and Chinese: [`docs/return-by-words.md`](docs/return-by-words.md).

## What it costs

The price of a request is the model's list price plus network costs, plus 12%. If somebody invited you, they get 2% out of my 12%. You do not pay more because of it.

## What to know before you trust it

- **No outside audit.** I tested the contract, attacked it in tests and ran its whole life on testnet. That is not the same thing. One balance is capped at 100 USD.
- **Chats are stored encrypted on our server, but we hold the key.** This is not end-to-end encryption.
- **The text of a request goes to the company that runs the model.** Zero retention of the text is that company's commitment, not something I can check. By design it does not get your wallet or your IP address.
- **Fee: 12%** on top of the cost, and the contract refuses more.
- **Some places are refused** because of sanctions, and I take no payments from the United States. Reading your chats and withdrawing your money work from everywhere.
- **Only open-weight models** for text.

## How the repository is organised

| Folder | What is inside | Written in |
|---|---|---|
| [`contracts/`](contracts/README.md) | The contract that holds your balance | [Tolk](https://docs.ton.org/tolk/overview), with [Acton](https://github.com/ton-blockchain/acton) |
| [`gateway/`](gateway/README.md) | The server: login, chats, prices, payments, API | Rust |
| [`frontend/`](frontend/README.md) | The site | TypeScript, React |
| `landing/` | The start page | HTML |
| [`docs/`](docs/README.md) | How it works inside, and why | |

## The API

It speaks the OpenAI format. Use your own key from the site's API page.

```bash
curl https://krimonai.com/v1/chat/completions \
  -H "Authorization: Bearer <YOUR_API_KEY>" \
  -H "Content-Type: application/json" \
  -d '{"model": "<model id from /v1/models>", "messages": [{"role": "user", "content": "Hello"}]}'
```

`GET https://krimonai.com/v1/models` lists the models with our prices. Any client that takes a custom OpenAI-compatible provider works, [Dictator](https://github.com/TelegramMessenger/Dictator) included.

## Check the contract

Anyone can read the code in [`contracts/contracts/`](contracts/contracts) and run its tests on their own computer, with no network and no money:

```bash
cd contracts
acton init --stdlib-only
acton test
```

How to install Acton: [`contracts/README.md`](contracts/README.md). What the contract does and what we attacked: [`docs/contracts-spec.md`](docs/contracts-spec.md).

## Build and run it locally

You need Node and Rust. Two terminals; no wallet, no money, nothing real:

```bash
(cd gateway && cargo run --example stand)
(cd frontend && npm ci && npm run dev -- --mode stand)    # http://127.0.0.1:5173
```

More in [`frontend/README.md`](frontend/README.md), "Local stand". Deploying in general terms: [`deploy/README.md`](deploy/README.md).

## Cocoon

Today the answers come from one company that runs open models. If it stops or raises its prices, I have a problem. So the gateway can change its source, and the second one I look at is [Cocoon](https://cocoon.org), Telegram's network for private AI on TON ([code](https://github.com/TelegramMessenger/cocoon)). It is **not connected**, and the service does not depend on it. Before I connect it, its network must have workers that answer, its models and prices must fit, I must know its rules for resale and for countries, and its client must pass the same tests.

## License

[FSL-1.1-ALv2](LICENSE.md), contracts included. You may read it, check it and use it for anything except a competing commercial service. Two years after each release that version becomes Apache-2.0. The test coin in `contracts/contracts/testjetton/` comes from the [Acton](https://github.com/ton-blockchain/acton) template and is MIT.

## Security

Found a vulnerability? Please report it privately: [`SECURITY.md`](SECURITY.md).

## Contacts

Telegram channel: [t.me/krimonai](https://t.me/krimonai).
