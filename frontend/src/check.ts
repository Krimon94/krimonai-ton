// The site reads the contract itself before the wallet opens, so a broken or stolen gateway
// cannot slip in another code, another owner, a longer wait or a higher fee (contracts-spec 8.2).
// It cannot help against a thief who controls the site.
import type { Asset } from "./api.ts";
import { rawOf } from "./format.ts";

/** PaymentChannel 1.0.1; the same as CODE_HASH in gateway/src/channel.rs (a test compares). */
export const CODE_HASH =
  "623a272a2c41db59aa301ab11b8d61dffc503032516fb2932450a5c20caea77d";
export const USDT =
  "0:b113a994b5024a16719f69139328eb759596c38a25f59028b146fecdc3621dfe";
const DAY = 86_400;
const MOST_FEE = 1200;
/** What the gateway attaches (gateway/src/channel.rs): the contract's reserve, the gas of a
 * later Destroy and the gas of a jetton transfer. The site accepts no more than these. */
export const RESERVE = 50_000_000n;
export const GAS_DESTROY = 10_000_000n;
export const GAS_DEPOSIT = 200_000_000n;
/** The least GRAM a TopUp may carry (MIN_TOPUP in the contract). */
export const MIN_TOPUP = 10_000_000n;
/** The network's global id, which the operator's Activate signature carries. */
const GLOBAL_ID = { mainnet: -239n, testnet: -3n };
/** The most one balance holds, in USD (the gateway says 100), and the room for a rate that moved. */
const MOST_USD = 100;
const RATE_ROOM = 1.25;

/** What the release knows by itself about the service: its operator and its wallets. A mainnet
 * build must have all four. Only a testnet or local stand build (`testnet`) may leave them out. */
export interface Trust {
  operator?: string;
  /** The operator's public key, 64 hex digits. */
  operatorKey?: string;
  ops?: string;
  treasury?: string;
}

/** What the person asked for, and what the site works out itself. */
export interface Ask {
  owner: string;
  asset: Asset;
  /** False on the mainnet: then nothing may be left unchecked. */
  testnet: boolean;
  /** Asked, in the coin's smallest units. */
  amount: number;
  trust: Trust;
  /** The owner's USDT wallet. Required for USDT on the mainnet. */
  wallet?: string | null;
  /** USD per coin, for the most a balance may hold. Required on the mainnet. */
  rate?: number | null;
}

interface Cell {
  bytes: Uint8Array;
  /** Length in bits. */
  size: number;
  refs: Cell[];
  hash: Uint8Array;
  depth: number;
}

const bad = (why: string): never => {
  throw new Error("contract check: " + why);
};
const hex = (b: Uint8Array) =>
  Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");

/** SHA-256. The browser's own one is missing on plain http pages, which .ton pages are. */
const K: number[] = [];
const START: number[] = [];
for (let n = 2; K.length < 64; n++) {
  let prime = true;
  for (let d = 2; d * d <= n; d++) if (n % d === 0) prime = false;
  if (!prime) continue;
  const part = (root: number) => ((root - Math.floor(root)) * 2 ** 32) | 0;
  if (START.length < 8) START.push(part(Math.sqrt(n)));
  K.push(part(Math.cbrt(n)));
}
export function sha256(data: Uint8Array): Uint8Array {
  const padded = new Uint8Array(Math.ceil((data.length + 9) / 64) * 64);
  padded.set(data);
  padded[data.length] = 0x80;
  const view = new DataView(padded.buffer);
  view.setUint32(padded.length - 4, data.length * 8);
  const h = [...START];
  const w = new Int32Array(64);
  const turn = (x: number, n: number) => (x >>> n) | (x << (32 - n));
  for (let at = 0; at < padded.length; at += 64) {
    for (let i = 0; i < 64; i++) {
      if (i < 16) w[i] = view.getInt32(at + i * 4);
      else {
        const [a, b] = [w[i - 15]!, w[i - 2]!];
        w[i] =
          w[i - 16]! +
          (turn(a, 7) ^ turn(a, 18) ^ (a >>> 3)) +
          w[i - 7]! +
          (turn(b, 17) ^ turn(b, 19) ^ (b >>> 10));
      }
    }
    let [a, b, c, d, e, f, g, k] = h as [
      number,
      number,
      number,
      number,
      number,
      number,
      number,
      number,
    ];
    for (let i = 0; i < 64; i++) {
      const one =
        (k +
          (turn(e, 6) ^ turn(e, 11) ^ turn(e, 25)) +
          ((e & f) ^ (~e & g)) +
          K[i]! +
          w[i]!) |
        0;
      const two =
        ((turn(a, 2) ^ turn(a, 13) ^ turn(a, 22)) +
          ((a & b) ^ (a & c) ^ (b & c))) |
        0;
      [k, g, f, e, d, c, b, a] = [
        g,
        f,
        e,
        (d + one) | 0,
        c,
        b,
        a,
        (one + two) | 0,
      ];
    }
    [a, b, c, d, e, f, g, k].forEach((x, i) => (h[i] = (h[i]! + x) | 0));
  }
  const out = new DataView(new ArrayBuffer(32));
  h.forEach((x, i) => out.setInt32(i * 4, x));
  return new Uint8Array(out.buffer);
}

/** The first cell of a BoC. Ordinary cells only. */
export function cellOf(boc: string): Cell {
  const b = Uint8Array.from(atob(boc), (c) => c.charCodeAt(0));
  let at = 0;
  const number = (bytes: number) => {
    let n = 0;
    for (let i = 0; i < bytes; i++) n = n * 256 + (b[at++] ?? bad("too short"));
    return n;
  };
  if (number(4) !== 0xb5ee9c72) bad("not a BoC");
  const flags = number(1);
  const wide = flags & 7;
  const offset = number(1);
  const count = number(wide);
  const roots = number(wide);
  if (number(wide) !== 0 || count > 1000 || roots < 1) bad("an odd BoC");
  number(offset);
  const root = number(wide);
  at += wide * (roots - 1) + (flags & 0x80 ? offset * count : 0);
  const raw = Array.from({ length: count }, () => {
    const [d1, d2] = [number(1), number(1)];
    if (d1 > 4) bad("an odd cell");
    const bytes = b.slice(at, (at += Math.ceil(d2 / 2)));
    return {
      d1,
      d2,
      bytes,
      refs: Array.from({ length: d1 }, () => number(wide)),
    };
  });
  const done: Cell[] = [];
  // Cells point only forward, so the last one is ready first.
  for (let i = count - 1; i >= 0; i--) {
    const { d1, d2, bytes, refs: places } = raw[i]!;
    const refs = places.map(
      (p) => (p > i ? done[p] : undefined) ?? bad("an odd order"),
    );
    const depth = refs.length ? 1 + Math.max(...refs.map((r) => r.depth)) : 0;
    const parts = [
      Uint8Array.of(d1, d2),
      bytes,
      ...refs.map((r) => Uint8Array.of(r.depth >> 8, r.depth & 255)),
      ...refs.map((r) => r.hash),
    ];
    const size =
      d2 % 2
        ? bytes.length * 8 - 1 - Math.log2(bytes.at(-1)! & -bytes.at(-1)!)
        : bytes.length * 8;
    done[i] = {
      bytes,
      size,
      refs,
      depth,
      hash: sha256(Uint8Array.from(parts.flatMap((p) => [...p]))),
    };
  }
  return done[root] ?? bad("no root");
}

function reader(c: Cell) {
  let at = 0;
  const uint = (bits: number) => {
    if (at + bits > c.size) bad("too short");
    let n = 0n;
    for (let i = 0; i < bits; i++, at++)
      n = (n << 1n) | BigInt((c.bytes[at >> 3]! >> (7 - (at & 7))) & 1);
    return n;
  };
  const coins = () => uint(Number(uint(4)) * 8);
  const maybe = () => {
    const kind = uint(2);
    if (kind === 0n) return null;
    at -= 2;
    return address();
  };
  const address = () => {
    const kind = uint(2);
    if (kind === 0n) return null;
    if (kind !== 2n || uint(1) !== 0n) bad("an odd address");
    const chain = BigInt.asIntN(8, uint(8));
    return `${chain}:${uint(256).toString(16).padStart(64, "0")}`;
  };
  return { uint, address, coins, maybe, left: () => c.size - at };
}

const raw = (a: string | undefined) => (a ? rawOf(a) : null);

/** A value baked into the build: it must be there, unless this is a testnet build. */
function known(
  value: string | null | undefined,
  name: string,
  testnet: boolean,
) {
  if (value) return value;
  if (testnet) return null;
  return bad(`${name} is not set in this build`);
}

/** An address stored alone in a cell. */
export const addressOf = (c: Cell) => reader(c).address();

/** The jetton master of a new contract, from its StateInit. */
export function masterOf(stateInit: string): string | null {
  const init = cellOf(stateInit);
  const p = reader(init.refs[1]!.refs[0]!);
  p.address();
  return p.address();
}

/** The message to the owner's USDT wallet: exactly this payment, to this contract. */
function payment(
  m: {
    address?: string;
    amount?: string;
    payload?: string;
    stateInit?: string;
  },
  id: string,
  { owner, amount, wallet, testnet }: Ask,
) {
  if (m.stateInit) bad("a contract in a payment");
  const to = raw(m.address);
  if (!to) bad("no payment address");
  const mine = wallet ? raw(wallet) : null;
  if (mine ? to !== mine : !testnet) bad("a payment from somebody else");
  if (BigInt(m.amount ?? bad("no payment sum")) > GAS_DEPOSIT)
    bad("a high gas");
  const t = reader(cellOf(m.payload ?? bad("no payment")));
  if (t.uint(32) !== 0x0f8a7ea5n) bad("not a payment");
  t.uint(64);
  if (t.coins() !== BigInt(amount)) bad("another sum");
  if (t.address() !== id.toLowerCase()) bad("a payment to somebody else");
  if (t.address() !== owner.toLowerCase()) bad("a change to somebody else");
}

/** Throws unless `messages` open exactly the contract that the site promises. */
export function checkOpening(
  {
    id,
    messages,
  }: {
    id: string;
    messages: {
      address?: string;
      amount?: string;
      stateInit?: string;
      payload?: string;
    }[];
  },
  ask: Ask,
) {
  const { owner, asset, testnet, amount, trust } = ask;
  const first = messages[0] ?? bad("no contract");
  const init = cellOf(first.stateInit ?? bad("no contract"));
  if (id.toLowerCase() !== "0:" + hex(init.hash)) bad("another address");
  if (raw(first.address) !== id.toLowerCase()) bad("money to another address");
  const cap = RESERVE + (asset === "usdt" ? GAS_DESTROY : BigInt(amount));
  const sent = BigInt(first.amount ?? bad("no sum"));
  if (sent < RESERVE || sent > cap) bad("another sum");
  if (
    init.size !== 5 ||
    init.bytes[0] !== 0b0011_0100 ||
    init.refs.length !== 2
  )
    bad("an odd contract");
  const [code, data] = init.refs as [Cell, Cell];
  if (hex(code.hash) !== CODE_HASH) bad("another code");
  // Nothing may be set beforehand: no wallet, no sums, not active.
  if (
    data.size !== 51 ||
    data.refs.length !== 1 ||
    reader(data).uint(51) !== 0n
  )
    bad("not a new contract");
  const params = data.refs[0]!;
  if (params.refs.length !== 2) bad("an odd contract");
  const p = reader(params);
  if (p.address() !== owner.toLowerCase()) bad("another owner");
  const master = p.address();
  if (asset === "gram" ? master : !master || (!testnet && master !== USDT))
    bad("another coin");
  const operator = p.address();
  const operatorWanted = raw(
    known(trust.operator, "the operator", testnet) ?? undefined,
  );
  if (operatorWanted && operator !== operatorWanted) bad("another operator");
  const [fee, share, wait] = [p.uint(16), p.uint(16), p.uint(32)];
  if (fee > MOST_FEE) bad("a higher fee");
  if (share > fee) bad("a higher share");
  if (wait > DAY || (!testnet && wait < DAY)) bad("another wait");
  p.uint(64); // the nonce
  if (p.left() !== 0) bad("an odd contract");
  const [limits, payees] = [reader(params.refs[0]!), reader(params.refs[1]!)];
  const key = known(trust.operatorKey, "the operator key", testnet);
  const operatorKey = limits.uint(256).toString(16).padStart(64, "0");
  if (key && operatorKey !== key.toLowerCase()) bad("another operator key");
  limits.uint(256); // the session key: made for this contract, nobody else knows it
  const most = limits.coins();
  if (most < BigInt(amount)) bad("a low limit");
  const unit = asset === "usdt" ? 1_000_000 : 1_000_000_000;
  if (ask.rate) {
    if (most > BigInt(Math.ceil((MOST_USD * RATE_ROOM * unit) / ask.rate)))
      bad("a high limit");
  } else if (!testnet) bad("no rate for the limit");
  if (limits.coins() !== 0n) bad("a referrer threshold");
  const [ops, treasury] = [payees.address(), payees.address()];
  const [opsWanted, treasuryWanted] = [
    raw(known(trust.ops, "the ops wallet", testnet) ?? undefined),
    raw(known(trust.treasury, "the treasury", testnet) ?? undefined),
  ];
  if (opsWanted && ops !== opsWanted) bad("another ops wallet");
  if (treasuryWanted && treasury !== treasuryWanted) bad("another treasury");
  const referrer = payees.maybe();
  if (referrer === owner.toLowerCase()) bad("the owner as a referrer");
  if (!referrer && share) bad("a share without a referrer");
  // The permission to open: for this contract, on this network. The signature is the
  // contract's to check; the site cannot (and a wrong network would only be refused there).
  const permit = reader(cellOf(first.payload ?? bad("no permission")));
  if (permit.uint(32) !== 0x4b430001n) bad("not an Activate");
  permit.uint(512);
  const signed = reader(cellOf(first.payload!).refs[0] ?? bad("no permission"));
  if (signed.uint(32) !== 0x41435456n) bad("an odd permission");
  if (signed.address() !== id.toLowerCase())
    bad("a permission for another contract");
  signed.maybe();
  signed.uint(32);
  if (
    BigInt.asIntN(32, signed.uint(32)) !==
    (testnet ? GLOBAL_ID.testnet : GLOBAL_ID.mainnet)
  )
    bad("a permission for another network");
  if (messages.length !== (asset === "usdt" ? 2 : 1)) bad("other messages");
  if (asset === "usdt") payment(messages[1]!, id, ask);
}

/** Throws unless `messages` add exactly `ask.amount` or less to the contract `id`. */
export function checkTopUp(
  {
    id,
    messages,
  }: {
    id: string;
    messages: {
      address?: string;
      amount?: string;
      stateInit?: string;
      payload?: string;
    }[];
  },
  channel: string,
  ask: Ask,
) {
  if (messages.length !== 1) bad("other messages");
  const m = messages[0]!;
  if (id.toLowerCase() !== channel.toLowerCase()) bad("another address");
  if (ask.asset === "usdt") return payment(m, id, ask);
  if (m.stateInit) bad("a contract in a top-up");
  if (raw(m.address) !== id.toLowerCase()) bad("money to another address");
  const sent = BigInt(m.amount ?? bad("no sum"));
  if (sent < MIN_TOPUP) bad("too small a top-up");
  if (sent > BigInt(ask.amount)) bad("another sum");
  // The opcode alone: 0x4b430002.
  const body = cellOf(m.payload ?? bad("no body"));
  if (
    body.size !== 32 ||
    body.refs.length ||
    reader(body).uint(32) !== 0x4b430002n
  )
    bad("not a top-up");
}
