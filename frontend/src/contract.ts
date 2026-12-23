// What the site itself knows about the contract: contracts/contracts/types.tolk.
import type { Asset } from "./api.ts";

export interface Contract {
  stage: "open" | "closing" | "closed" | "gone";
  asset: Asset | null;
  /** What the owner gets. */
  rest: number;
  /** A payout came back and waits in the contract. */
  unpaid: boolean;
  /** When the next step opens, for `closing` and `closed`. */
  ready: number;
}

/** The order of `ChannelState` in contracts/contracts/types.tolk. */
export function contractOf(answer: {
  exit_code: number;
  stack: { type: string; value?: unknown }[];
}): Contract {
  // -13: nothing lives at this address.
  if (answer.exit_code === -13)
    return { stage: "gone", asset: null, rest: 0, unpaid: false, ready: 0 };
  if (answer.exit_code !== 0 || answer.stack.length < 15)
    throw new Error("not a channel");
  const number = (i: number) => {
    const { type, value } = answer.stack[i]!;
    const n =
      type === "num" && typeof value === "string"
        ? value.startsWith("-")
          ? -Number(value.slice(1))
          : Number(value)
        : NaN;
    if (Number.isNaN(n)) throw new Error("an odd answer");
    return n;
  };
  const master = answer.stack[1]!.value;
  const [rest, owedReferrer, owedOps, asked, timeout, active, closed] = [
    5, 6, 7, 8, 9, 10, 11,
  ].map(number) as [number, number, number, number, number, number, number];
  return {
    stage: closed ? "closed" : !active ? "gone" : asked ? "closing" : "open",
    // An empty address is a cell of a few bits, or nothing at all.
    asset: typeof master === "string" && master.length > 40 ? "usdt" : "gram",
    rest,
    unpaid: !!closed && rest + owedReferrer + owedOps > 0,
    ready: asked ? asked + timeout : 0,
  };
}

/** A cell that holds only an opcode, as a BoC in base64. */
export function opcode(op: number): string {
  const bytes = [
    0xb5,
    0xee,
    0x9c,
    0x72,
    1,
    1,
    1,
    1,
    0,
    6,
    0,
    0,
    8,
    op >>> 24,
    (op >> 16) & 255,
    (op >> 8) & 255,
    op & 255,
  ];
  return btoa(String.fromCharCode(...bytes));
}
