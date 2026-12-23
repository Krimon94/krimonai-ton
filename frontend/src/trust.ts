// What a release knows by itself about the service, put into the build (Vite env). The checks of
// the contract (check.ts) compare the gateway's offer with these. A mainnet build without any of
// them refuses every payment; only a testnet build or the local stand (`npm run dev -- --mode stand`)
// may go without.
import type { Trust } from "./check.ts";

const env: Record<string, string | undefined> = import.meta.env ?? {};

export const TRUST: Trust = {
  /** The operator's wallet address, raw (0:…) or friendly. */
  operator: env.VITE_OPERATOR,
  /** The operator's public key, 64 hex digits. */
  operatorKey: env.VITE_OPERATOR_KEY,
  /** The wallet that gets the provider's cost. */
  ops: env.VITE_OPS_WALLET,
  /** The wallet that gets our fee. */
  treasury: env.VITE_TREASURY,
};
