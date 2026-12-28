# API

KrimonAi.ton has an OpenAI-compatible API. Any app or agent that can talk to a "custom OpenAI-compatible
provider" (OpenCode, Dictator, the OpenAI SDKs, curl) can use it.

| | |
|---|---|
| Base URL | `https://krimonai.com/v1` |
| Chat | `POST /v1/chat/completions` (streaming supported, `reasoning_effort` passed to models that support it) |
| Models | `GET /v1/models` (public: ids, context length, output limit and prices) |
| Not available | `/v1/responses` |
| Auth | `Authorization: Bearer <API key>` |

## Get a key and pay

There is no email, password or card. Your account is your TON wallet.

1. Open `krimonai.ton` in Telegram's browser, or in a browser with a wallet that opens `.ton` sites, and connect your wallet (TON Connect).
2. Open a **payment channel**: you fund it once from your wallet in GRAM or USDT (minimum about 1 USD, maximum 100 USD per channel for now). Each request is paid from this balance; whatever is left you take back when you close the channel.
3. In your profile, create an **API key**. It is shown in full once.

A key works only while the account has an open channel with enough balance. Without one the API answers with the error `channel_required`; a key can be created before that, but it will not be able to spend.

## Use it

```bash
export KRIMONAI_API_KEY=...   # the key from your profile
curl https://krimonai.com/v1/chat/completions \
  -H "Authorization: Bearer $KRIMONAI_API_KEY" -H "Content-Type: application/json" \
  -d '{"model":"kai-deepseek-v4-pro","messages":[{"role":"user","content":"Hello"}]}'
```

## OpenCode

Once KrimonAi.ton is in the OpenCode catalog: run `/connect`, choose **KrimonAi.ton** and paste your key (env var `KRIMONAI_API_KEY`).

It works today without the catalog. First give OpenCode your key through the environment variable `KRIMONAI_API_KEY` (see below), then add this to `opencode.jsonc` (format of the OpenCode docs, section "Custom"; check it against your OpenCode version):

```jsonc
{
  "$schema": "https://opencode.ai/config.json",
  "providers": {
    "krimonai": {
      "name": "KrimonAi.ton",
      "env": ["KRIMONAI_API_KEY"],
      "package": "@opencode/ai/providers/openai-compatible",
      "settings": { "baseURL": "https://krimonai.com/v1" },
      "models": {
        "kai-deepseek-v4-pro": { "name": "DeepSeek V4 Pro" },
        "kai-gpt-oss-20b": { "name": "gpt-oss-20b" }
      }
    }
  }
}
```

Then pick `krimonai/kai-deepseek-v4-pro` (stronger, for code) or `krimonai/kai-gpt-oss-20b` (small and cheap) in the model list. Any id from the table below works the same way.

### Where to keep the key

Do not write the key into `opencode.jsonc` or any file you share or put in git. Keep it in an environment variable:

- **Windows (PowerShell):** `setx KRIMONAI_API_KEY "your-key"`, then close the terminal and open a new one. If OpenCode still does not see it, sign out of Windows or restart.
- **macOS and Linux:** add `export KRIMONAI_API_KEY="your-key"` to `~/.zshrc` (macOS) or `~/.bashrc` (Linux), then open a new terminal.
- Or use `/connect` in OpenCode and you do not need the variable. OpenCode keeps the key in its own local database in your user profile, readable only by your account on macOS and Linux; on Windows it relies on the permissions of your profile folder. It does not use the system keychain (based on OpenCode's source code, December 2026; this can change).

Anyone who has the key can spend your channel balance. If it leaks, delete it in your profile on the site and create a new one.

## Models

Prices are not listed here, because they change. The live list with prices per token, context and output limits is `GET /v1/models` (no key needed): that is the only source to trust.

| Model id | Name | Context | Max output |
|---|---|---|---|
| `kai-deepseek-v4-pro` | DeepSeek V4 Pro | 1,048,576 | 131,072 |
| `kai-deepseek-v4.1-flash` | DeepSeek V4.1 Flash | 1,048,576 | 131,072 |
| `kai-gemma-4-26b` | Gemma 4 26B | 262,144 | 131,072 |
| `kai-gemma-4-31b` | Gemma 4 31B | 262,144 | 131,072 |
| `kai-gpt-oss-120b` | gpt-oss-120b | 131,072 | 16,384 |
| `kai-gpt-oss-20b` | gpt-oss-20b | 131,072 | 16,384 |
| `kai-mimo-v2.6-flash` | MiMo V2.6 Flash | 1,048,576 | 131,072 |
| `kai-mimo-v2.6-pro` | MiMo V2.6 Pro | 1,048,576 | 131,072 |
| `kai-qwen3-coder-next` | Qwen3 Coder Next | 262,144 | 8,192 |
| `kai-qwen3.5-397b` | Qwen3.5 397B | 262,144 | 65,536 |
| `kai-qwen3.8-27b` | Qwen3.8 27B | 1,048,576 | 32,768 |
| `kai-qwen4-35b` | Qwen4 35B | 1,048,576 | 32,768 |

Models that think take `reasoning_effort`; the levels each one accepts are in `reasoning_efforts` of `GET /v1/models` (for example `none`, `low`, `high`). A level outside that list is refused with a clear error. Without the field the model uses its own default.

`GET /v1/models` also lists more models, image models and aliases such as `kai-fast`, `kai-smart` and `kai-code`, which point at a model we choose and may change over time.
