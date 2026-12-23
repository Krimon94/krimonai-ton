// The person's money: payments from the wallet, what is on its way, the way out without us.
import {
  Trouble,
  call,
  codeOf,
  type Asset,
  type Balance,
  type Channel,
} from "./api.ts";
import { loadBalance } from "./chat.ts";
import {
  MIN_TOPUP,
  USDT,
  addressOf,
  cellOf,
  checkOpening,
  checkTopUp,
  masterOf,
  type Ask,
} from "./check.ts";
import { contractOf, opcode, type Contract } from "./contract.ts";
import { coins, friendly, rawOf, sliceOf } from "./format.ts";
import { drop, loadWallets, problem } from "./session.ts";
import { get, memory, say, set, t } from "./store.ts";
import { TRUST } from "./trust.ts";

const now = () => Math.floor(Date.now() / 1000);
const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** The public TON Center; `VITE_CHAIN` points a build to the testnet one. */
const MAINNET = "https://toncenter.com/api/v3";
const CHAIN: string =
  import.meta.env.VITE_CHAIN ||
  (import.meta.env.MODE === "stand" ? "/stand/chain" : MAINNET);

/** Where everybody can look at a contract. */
export const explorer = (address: string) =>
  `https://${CHAIN.startsWith("https://testnet.") ? "testnet." : ""}tonviewer.com/${address}`;

// ---- the wallet

interface Message {
  address: string;
  amount: string;
  payload?: string;
  stateInit?: string;
}

interface Offer {
  id: string;
  valid_until: number;
  messages: Message[];
}

/** The wallet of `owner`, connected. After a login on this device it is there already. */
async function walletOf(owner: string) {
  const ui = await loadWallets();
  await ui.connectionRestored;
  if (!ui.connected) {
    let stop: (() => void)[] = [];
    const done = new Promise<boolean>((done) => {
      stop.push(
        ui.onStatusChange(
          (w) => w && done(true),
          () => {},
        ),
      );
      stop.push(
        ui.onModalStateChange(
          (m) =>
            m.status === "closed" &&
            m.closeReason === "action-cancelled" &&
            done(false),
        ),
      );
    });
    await ui.openModal();
    const connected = await done;
    stop.forEach((s) => s());
    if (!connected) throw new Trouble("not_confirmed");
  }
  if (ui.wallet?.account.address.toLowerCase() !== owner.toLowerCase()) {
    // So the next try asks for a wallet.
    await drop(ui);
    throw new Trouble("other_wallet");
  }
  return ui;
}

/** The wallet asks the person and sends. A refusal and silence look the same here. */
async function pay(
  owner: string,
  offer: () => Promise<{ validUntil: number; messages: Message[] }>,
) {
  const ui = await walletOf(owner);
  const { validUntil, messages } = await offer();
  try {
    await ui.sendTransaction(
      { validUntil, messages, network: ui.wallet!.account.chain },
      { modals: ["before"], notifications: [] },
    );
  } catch {
    throw new Trouble("not_confirmed");
  }
}

// ---- money on its way. Kept on the device, so it survives a closed page.

export interface Pending {
  id: string;
  asset: Asset;
  /** Units that were sent; for `leaving`: that come back. */
  amount: number;
  /** `second`: the USDT balance is open, but its USDT did not come. The person sends it again. */
  step: "opening" | "second" | "adding" | "leaving";
  at: number;
  /** `deposited` before the payment. */
  before: number;
}

/** The gateway gives up an unopened address after 25 minutes; nothing can come later. */
const LOST = 30 * 60;
export const SLOW = 5 * 60;
/** USDT that was sent with the opening is here long before. */
const LATE = 3 * 60;

function keep(pending: Pending[]) {
  set({ pending });
  memory.set(
    "pending",
    pending.length
      ? JSON.stringify({ owner: get().account?.address, pending })
      : null,
  );
}

const without = (id: string) => get().pending.filter((p) => p.id !== id);
const remember = (p: Pending) => keep([...without(p.id), p]);

/** What this device remembers of an account. */
export function recall<T>(key: string, owner: string | undefined): T | null {
  try {
    const saved = JSON.parse(memory.get(key) ?? "null");
    return saved && saved.owner === owner ? (saved[key] as T) : null;
  } catch {
    return null;
  }
}

/** Compares the new balance with what is on its way. */
export function follow(balance: Balance) {
  const { account } = get();
  if (!account) return;
  const old = get().pending.length
    ? get().pending
    : (recall<Pending[]>("pending", account.address) ?? []);
  const left: Pending[] = [];
  for (const p of old) {
    const c = balance.channels.find((c) => c.id === p.id);
    const lost = now() > p.at + LOST;
    if (p.step === "opening") {
      // Its USDT was sent with the opening and comes a moment later.
      if (c && p.asset === "usdt" && c.deposited === 0)
        left.push({ ...p, step: "adding" });
      else if (c) say(t("arrived", coins(p.amount, p.asset)));
      else if (lost) say(t("notArrived", coins(p.amount, p.asset)));
      else left.push(p);
    } else if (p.step === "second") {
      if (c?.stage === "open" && c.deposited === 0) left.push(p);
    } else if (p.step === "adding") {
      if (c?.stage === "open" && c.deposited === 0 && now() > p.at + LATE)
        left.push({ ...p, step: "second" });
      else if (c && c.deposited > p.before)
        say(t("arrived", coins(c.deposited - p.before, p.asset)));
      else if (!c || lost) say(t("notArrived", coins(p.amount, p.asset)));
      else left.push(p);
    } else if (!c || c.stage === "closed") {
      set({ returned: { id: p.id, asset: p.asset, amount: p.amount } });
    } else if (c.stage === "open" && lost) {
      // Half an hour on, the contract still takes money: the return never started.
    } else {
      left.push(p);
    }
  }
  if (old.length || get().pending.length) keep(left);
  // For the way out when the service is gone.
  const known = recall<Known[]>("contracts", account.address) ?? [];
  const contracts = balance.channels.map(({ id, asset }) => ({
    ...known.find((k) => k.id === id),
    id,
    asset,
  }));
  const gone = known.filter((k) => !contracts.some((c) => c.id === k.id));
  memory.set(
    "contracts",
    JSON.stringify({
      owner: account.address,
      contracts: [...contracts, ...gone].slice(0, 6),
    }),
  );
}

export const busyWith = (id: string) => get().pending.find((p) => p.id === id);

// ---- adding and taking back

/** The owner's wallet of a jetton, from its master: the only place a USDT payment may go. */
async function jettonWalletOf(master: string, owner: string): Promise<string> {
  await turn();
  const answer = await fetch(CHAIN + "/runGetMethod", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      address: master,
      method: "get_wallet_address",
      stack: [{ type: "slice", value: sliceOf(owner) }],
    }),
    credentials: "omit",
    referrerPolicy: "no-referrer",
  });
  if (!answer.ok) throw new Error("no answer");
  const { exit_code, stack } = await answer.json();
  const value = stack?.[0]?.value;
  if (exit_code !== 0 || typeof value !== "string")
    throw new Error("no wallet");
  const wallet = walletFrom(value);
  if (!wallet) throw new Error("no wallet");
  return wallet;
}

/** The jetton master of a channel: on the mainnet the USDT one; on a testnet what it says. */
async function masterOfChannel(id: string): Promise<string | null> {
  if (CHAIN === MAINNET) return USDT;
  await turn();
  const answer = await fetch(CHAIN + "/runGetMethod", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ address: id, method: "get_channel", stack: [] }),
    credentials: "omit",
    referrerPolicy: "no-referrer",
  });
  if (!answer.ok) throw new Error("no answer");
  const value = (await answer.json()).stack?.[1]?.value;
  return typeof value === "string" ? walletFrom(value) : null;
}

/** An address in the answer of a get-method: a cell (base64) or already an address. */
function walletFrom(value: string): string | null {
  const known = rawOf(value);
  if (known) return known;
  try {
    return addressOf(cellOf(value));
  } catch {
    return null;
  }
}

/** What the check needs besides the offer. Mainnet: all of it, or the payment is refused. */
async function askFor(
  owner: string,
  asset: Asset,
  amount: number,
  master: string | null,
): Promise<Ask> {
  const testnet = CHAIN !== MAINNET;
  // USDT on the mainnet has one master. On a testnet it is the one in the contract.
  const wallet =
    asset === "usdt" && master ? await jettonWalletOf(master, owner) : null;
  const rate = asset === "usdt" ? 1 : (get().balance?.gram_rate ?? null);
  return { owner, asset, testnet, amount, trust: TRUST, wallet, rate };
}

export async function open(asset: Asset, amount: number) {
  const owner = get().account!.address;
  let id = "";
  await pay(owner, async () => {
    const o = await call<Offer>("POST", "/api/balance/open", { asset, amount });
    id = o.id;
    try {
      const init = o.messages[0]?.stateInit;
      const master =
        asset !== "usdt"
          ? null
          : CHAIN === MAINNET
            ? USDT
            : init
              ? masterOf(init)
              : null;
      checkOpening(o, await askFor(owner, asset, amount, master));
    } catch (e) {
      console.error(e);
      throw new Trouble("odd_contract");
    }
    return { validUntil: o.valid_until, messages: o.messages };
  });
  remember({ id, asset, amount, step: "opening", at: now(), before: 0 });
  set({ returned: null });
}

export async function topUp(c: Channel, amount: number) {
  if (c.asset === "gram" && BigInt(amount) < MIN_TOPUP)
    throw new Trouble("amount_out_of_range");
  const owner = get().account!.address;
  await pay(owner, async () => {
    const o = await call<Offer>("POST", "/api/balance/top-up", {
      id: c.id,
      amount,
    });
    try {
      const master = c.asset === "usdt" ? await masterOfChannel(c.id) : null;
      checkTopUp(o, c.id, await askFor(owner, c.asset, amount, master));
    } catch (e) {
      console.error(e);
      throw new Trouble("odd_contract");
    }
    return { validUntil: o.valid_until, messages: o.messages };
  });
  remember({
    id: c.id,
    asset: c.asset,
    amount,
    step: "adding",
    at: now(),
    before: c.deposited,
  });
  set({ returned: null });
}

export async function withdraw(c: Channel) {
  await call("POST", "/api/balance/withdraw", { id: c.id });
  remember({
    id: c.id,
    asset: c.asset,
    amount: c.available,
    step: "leaving",
    at: now(),
    before: c.deposited,
  });
  set({ sheet: null, returned: null });
  loadBalance().catch(() => {});
}

// ---- the way out without us: the site, the wallet and the contract, nothing else

export interface Known {
  id: string;
  asset: Asset;
  /** Set while the owner takes the money back without us: how much comes. */
  back?: number;
  /** The contract is empty: the page need not ask the chain again. `link`: the payment. */
  done?: boolean;
  link?: string;
}

/** The owner has just confirmed a return without us. The gateway sees it on the chain only a
 *  few seconds later; until then this device already shows the balance as on its way out, so
 *  nobody spends from it or adds to it in that gap. */
export function leaving(id: string, asset: Asset, amount: number) {
  remember({ id, asset, amount, step: "leaving", at: now(), before: 0 });
}

/** The contracts this device has seen, for the person who is or was logged in here. */
export function contracts(): Known[] {
  const owner = get().account?.address ?? memory.get("address") ?? undefined;
  return recall<Known[]>("contracts", owner) ?? [];
}

/** The chain says that nothing is left there, so nobody needs to look at it again. */
export function forget(id: string) {
  const owner = get().account?.address ?? memory.get("address") ?? undefined;
  const left = contracts().filter((k) => k.id !== id);
  memory.set("contracts", JSON.stringify({ owner, contracts: left }));
}

/** The return is over. Kept for the list of past ones. */
export function finished(id: string, link?: string) {
  const owner = get().account?.address ?? memory.get("address") ?? undefined;
  const all = contracts();
  const old = all.find((k) => k.id === id);
  if (!old) return;
  // With a link alone the contract may still hold the network reserve.
  const next = link ? { ...old, link } : { ...old, done: true };
  if (next.link === old.link && next.done === old.done) return;
  memory.set(
    "contracts",
    JSON.stringify({
      owner,
      contracts: all.map((k) => (k.id === id ? next : k)),
    }),
  );
}

/** Keeps what comes back, so the page can say it when the contract is gone. */
export function expect(id: string, asset: Asset, back: number) {
  const owner = get().account?.address ?? memory.get("address") ?? undefined;
  const all = contracts();
  if (all.find((k) => k.id === id)?.back === back) return;
  // In its old place, so the rows on the page do not jump.
  const next = all.some((k) => k.id === id)
    ? all.map((k) => (k.id === id ? { ...k, back } : k))
    : [{ id, asset, back }, ...all];
  memory.set(
    "contracts",
    JSON.stringify({ owner, contracts: next.slice(0, 6) }),
  );
}

const PACE = 1100; // the public service takes one question a second
let last = 0;

async function turn() {
  const wait = last + PACE - Date.now();
  last = Math.max(Date.now(), last + PACE);
  if (wait > 0) await pause(wait);
}

/** Where everybody can see the transaction that paid the owner. Null: not known yet. */
export async function payout(address: string): Promise<string | null> {
  await turn();
  const answer = await fetch(
    `${CHAIN}/transactions?account=${encodeURIComponent(address)}&limit=10&sort=desc`,
    { credentials: "omit", referrerPolicy: "no-referrer" },
  );
  if (!answer.ok) return null;
  const { transactions } = (await answer.json()) as {
    transactions: {
      hash: string;
      in_msg?: { opcode?: string | null } | null;
    }[];
  };
  const hash = transactions.find((t) =>
    PAID.includes(t.in_msg?.opcode ?? ""),
  )?.hash;
  if (!hash) return null;
  const hex = Array.from(atob(hash), (c) =>
    c.charCodeAt(0).toString(16).padStart(2, "0"),
  ).join("");
  return explorer("transaction/" + hex);
}
/** CooperativeClose, FinishClose */
const PAID = ["0x4b430004", "0x4b430007"];

/** Reads `get_channel` (contracts-spec 4.8). Throws when there is no clear answer. */
export async function read(address: string): Promise<Contract> {
  await turn();
  const answer = await fetch(CHAIN + "/runGetMethod", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ address, method: "get_channel", stack: [] }),
    credentials: "omit",
    referrerPolicy: "no-referrer",
  });
  if (!answer.ok) throw new Error("no answer");
  return contractOf(await answer.json());
}

const STEPS = {
  /** RequestClose */
  start: { op: 0x4b430006, gram: 20_000_000, usdt: 20_000_000 },
  /** FinishClose: USDT needs gas for up to three transfers. */
  finish: { op: 0x4b430007, gram: 20_000_000, usdt: 200_000_000 },
  /** RetryPayouts */
  again: { op: 0x4b430008, gram: 200_000_000, usdt: 200_000_000 },
  /** DestroyClosed */
  reserve: { op: 0x4b430009, gram: 20_000_000, usdt: 20_000_000 },
};
export type Step = keyof typeof STEPS;

/** The GRAM that the wallet will show. */
export const gasOf = (list: { asset: Asset }[], which: Step) =>
  list.reduce((sum, { asset }) => sum + STEPS[which][asset], 0);

/** One confirmation, also for several contracts. */
export async function step(list: { id: string; asset: Asset }[], which: Step) {
  const owner = get().account?.address ?? memory.get("address");
  const { op } = STEPS[which];
  const messages = list.map(({ id, asset }) => ({
    address: friendly(id, "bounce"),
    amount: String(STEPS[which][asset]),
    payload: opcode(op),
  }));
  const ask = async () => ({ validUntil: now() + 300, messages });
  if (owner) return pay(owner, ask);
  // Nobody is logged in here: any wallet may try, the contract listens only to its owner.
  const ui = await loadWallets();
  await ui.connectionRestored;
  if (!ui.connected) {
    await ui.openModal();
    throw new Trouble("connect_first");
  }
  return pay(ui.wallet!.account.address, ask);
}

export const complain = (e: unknown) =>
  codeOf(e) !== "connect_first" && say(problem(codeOf(e)));
