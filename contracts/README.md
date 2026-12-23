# KrimonAi.ton contracts

Tolk smart contracts for KrimonAi.ton, built and tested with [Acton](https://github.com/ton-blockchain/acton). Licence: FSL-1.1-ALv2, same as the whole repo (`../LICENSE.md`); the test jetton in `contracts/testjetton/` is MIT. Design: `../docs/contracts-spec.md`.

## Setup (once per machine)

Acton is a single binary. Install the version pinned in `Acton.toml` (`[toolchain]`) from the official release, check the SHA-256 against the `.sha256` file next to it, and put `acton` on PATH (we use `~/.local/bin`). Then, in this folder:

```bash
acton init --stdlib-only   # restores .acton/ (standard library, not committed)
```

## Everyday commands (run in this folder)

```bash
acton build                # compile all contracts
acton test                 # run all tests in tests/ (local emulator, no network, no money)
acton fmt                  # format Tolk sources
acton check                # type-check without building
```

## Layout

- `contracts/PaymentChannel.tolk`, `contracts/types.tolk` — the channel (spec: `../docs/contracts-spec.md`, section 11 for implementation notes)
- `contracts/testjetton/` — standard jetton from the Acton template (MIT), used only by tests to emulate USDT
- `tests/gas.test.tolk` — prints gas and fees per operation: `acton test tests/gas.test.tolk`
- `tests/` tests in Tolk (`*.test.tolk`)
- `wrappers/` generated wrappers (`acton wrapper <Contract>`)
- `scripts/` deploy and maintenance scripts (Tolk)
- `scripts/testnet-gas.tolk` — full GRAM and jetton channel lifecycle on testnet with fees per step. Wallets `kai-owner` and `kai-operator` (`acton wallet new --local --secure true`, funded by `acton wallet airdrop --net testnet`). Dry run: `acton script --fork-net testnet scripts/testnet-gas.tolk <validUntil> <nonce>`; real run: `--net testnet`. Results: `../docs/contracts-spec.md` section 11.
- `scripts/testnet-forced.tolk` — withdrawal without the service on testnet, in three phases with a 60 s timer; how to run it is in the file header.
- `scripts/testnet-usdt.tolk` — the test USDT (6 decimals) for a testnet run of the gateway and the site.
- `scripts/testnet-close.tolk` — cooperatively close a GRAM test channel left open by that run: `acton script --net testnet scripts/testnet-close.tolk <nonce> <cumulative> <expected address>`.

## Rules

- No testnet or mainnet deploy without Denis's explicit yes. Wallet mnemonics and `.env` never go into git.
- Every contract change comes with tests; `acton test` must pass before a commit.
