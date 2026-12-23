# Gateway

Plan, API and rules: [`docs/gateway-plan.md`](../docs/gateway-plan.md).

```
cargo test
cargo clippy --all-targets
```

Run locally:

```
(umask 077; openssl rand -hex 32 > master.key)      # git-ignored; losing it loses all chats
KAI_DB=kai.db KAI_MASTER_KEY_FILE=master.key KAI_DOMAINS=localhost KAI_TERMS=draft-0.1 KAI_NETWORK=testnet cargo run
```

Paid requests need four more settings, all or none; `cargo run` without any setting lists them. The real model list (`models.json`) is git-ignored, because it names the models at the source. Format: [`models.example.json`](models.example.json), made-up values.

Mainnet needs a table of regions (`KAI_REGIONS`, made by `examples/regions.rs`); testnet runs without it, then every place is open.

Payments need three more, all or none. `cargo run --example rate` asks the real sources for the GRAM rate once (free).

`KAI_ORIGINS` lists the pages that may call the gateway from a browser (the site on `.ton`).

HTTPS to the model source uses the system's certificates (Debian: package `ca-certificates`).

Dependencies are pinned in `Cargo.lock`; SQLite is built from source inside `rusqlite`.
