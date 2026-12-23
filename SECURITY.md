# Security

## Report a vulnerability

Please report privately, not in a public issue and not in a public chat. Use GitHub private vulnerability reporting: it needs no e-mail and no handle from either side.

- **GitHub:** open this repository's "Security" tab and choose "Report a vulnerability" (private vulnerability reporting).

Say what you found, how to repeat it, and what it could do. A test on testnet or in the emulator is best.

## Scope

In scope:

- **The contract** (`contracts/`): anything that lets someone take or lock money that is not theirs, break the 24-hour wait, raise the fee above 12%, or stop the return by words.
- **The gateway** (`gateway/`): login, vouchers, payments, receipts, API keys, leaking chats or wallets, bypassing the check of a payment.
- **The site** (`frontend/`, `landing/`): anything that makes the wallet sign something the page did not show, loads foreign code, or leaks data.

Out of scope: attacks on other people's wallets or on TON itself, denial of service by volume, social engineering, spam, and findings that need a broken device.

## What we promise

- We acknowledge your report within a few days.
- We tell you what we decided and, when it is fixed, we say so publicly, with your name if you like.
- There is **no bounty yet**. The service has had no outside audit; the balance of one channel is capped at 100 USD for this reason.

## Safe harbour

If you act in good faith, test only your own channel and wallet, touch no one else's money or data, and give us time to fix before you publish, we will not take legal action against you and will not ask a platform to remove your report.
