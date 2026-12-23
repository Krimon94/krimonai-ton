# Deploying

This is a general note. It has no server names or addresses. Run your own copy on your own machine.

## Parts

- **Gateway** (`gateway/`): one Rust binary, SQLite inside (built from source). It listens on `127.0.0.1` only and sits behind a reverse proxy. Everything is set by environment variables: run it once without settings and it lists what is missing (`gateway/README.md`).
- **Site** (`frontend/`): static files from `npm run build` (folder `dist/`), served by nginx. `.ton` sites need a TON proxy in front; the API is served on an ordinary https name, because Telegram's browser cuts long answers on `.ton` pages.
- **Landing** (`landing/`): plain HTML.

## What the gateway needs

- A master key, a file with mode 600, 32 random bytes in hex. Losing it loses all stored chats. Keep a copy outside the server.
- A database file in a folder only the gateway user can write.
- The TON network, the site's domains for the wallet's login (`KAI_DOMAINS`), and the pages that may call it from a browser (`KAI_ORIGINS`).
- A source of models that speaks the OpenAI format (address, key file, model list, overhead), and the wallets for the contract's operator and for the fee.
- A table of regions if you refuse some countries.
- Certificates (`ca-certificates` on Debian) for https to the source.

## Reverse proxy (nginx)

- Pass `/api/` and `/v1/` to the gateway; turn **proxy buffering off**, so that answers stream.
- Allow long answers (15 minutes for one) and questions up to 5 MB.
- Serve the site's files with `no-cache` for `index.html`, and keep the files of the last releases, so an old page does not meet missing files.
- Do not let any path answer with a redirect on the `.ton` name.

## The site's build

Set `VITE_API` and `VITE_MANIFEST` for your addresses. For mainnet also set `VITE_OPERATOR`, `VITE_OPERATOR_KEY`, `VITE_OPS_WALLET` and `VITE_TREASURY`: the site compares the gateway's offer with them and refuses to pay if one is missing. The TON Connect manifest must be on https, and a changed one needs a new file name. See `frontend/README.md`.

## Good habits

- Run the gateway as its own user without rights elsewhere, and stop it with SIGINT so running answers finish.
- Back up the database every hour, and the master key separately and by hand. A copy without the key is closed.
- Try a restore before you need it.
- Test on testnet first. The contract is checked by `acton test` (see `contracts/README.md`).
