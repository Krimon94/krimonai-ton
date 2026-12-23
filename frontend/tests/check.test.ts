import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import {
  CODE_HASH,
  RESERVE,
  cellOf,
  checkOpening,
  checkTopUp,
  sha256,
  type Ask,
} from "../src/check.ts";

// Made by the gateway's own code: gateway/tests/contract.rs.
const file = (name: string) =>
  readFileSync(
    new URL(`../../contracts/tests/gateway/${name}.boc`, import.meta.url),
  ).toString("base64");
const owner =
  "0:dc6a3176dadb2e1265af25fe311b5a1a3e290aa623e3ecc86ca80e755e2984b9";
const id = (init: string) =>
  "0:" + Buffer.from(cellOf(init).hash).toString("hex");
const gram = file("gram-init");
const usdt = file("usdt-init");

test("sha256", () => {
  for (const n of [0, 1, 55, 56, 63, 64, 65, 1000]) {
    const data = new Uint8Array(n).map((_, i) => i * 7);
    assert.equal(
      Buffer.from(sha256(data)).toString("hex"),
      createHash("sha256").update(data).digest("hex"),
    );
  }
});

test("the same code as the gateway", () => {
  const rust = readFileSync(
    new URL("../../gateway/src/channel.rs", import.meta.url),
    "utf8",
  );
  assert.ok(rust.includes(`pub const CODE_HASH: &str = "${CODE_HASH}"`));
});

// The service's own values, read from the fixture (made in gateway/tests/contract.rs).
const hexAt = (c: ReturnType<typeof cellOf>, at: number, n: number) => {
  let v = 0n;
  for (let i = at; i < at + n; i++)
    v = (v << 1n) | BigInt((c.bytes[i >> 3]! >> (7 - (i & 7))) & 1);
  return v.toString(16).padStart(n / 4, "0");
};
const params = cellOf(gram).refs[1]!.refs[0]!;
const operator = "0:" + hexAt(params, 269 + 11, 256);
const [limits, payees] = params.refs as [typeof params, typeof params];
const operatorKey = hexAt(limits, 0, 256);
const ops = "0:" + hexAt(payees, 11, 256);
const treasury = "0:" + hexAt(payees, 267 + 11, 256);
const full = { operator, operatorKey, ops, treasury };

/** The Activate fixture with another network id and, if asked, another channel (the signature is
 * the contract's to check, so it may stay as it is). The fixtures carry -239, the emulator's. */
function permit(boc: string, net: number, channel?: string) {
  const b = Buffer.from(boc, "base64");
  const inner = cellOf(boc).refs[0]!;
  const base = b.indexOf(inner.bytes);
  const set = (at: number, bits: number, n: bigint) => {
    for (let i = 0; i < bits; i++) {
      const [place, mask] = [base + ((at + i) >> 3), 0x80 >> ((at + i) & 7)];
      b[place] =
        (n >> BigInt(bits - 1 - i)) & 1n ? b[place]! | mask : b[place]! & ~mask;
    }
  };
  set(inner.size - 32, 32, BigInt.asUintN(32, BigInt(net)));
  if (channel) set(32 + 11, 256, BigInt("0x" + channel.slice(2)));
  return b.toString("base64");
}
const MAIN = -239;
const TEST = -3;
const AMOUNT = 5_000_000_000;
const ask = (over: Partial<Ask> = {}): Ask => ({
  owner,
  asset: "gram",
  testnet: false,
  amount: AMOUNT,
  trust: full,
  rate: 1,
  ...over,
});
const gramMsg = (init = gram, over: object = {}, net = MAIN) => ({
  address: id(init),
  amount: String(RESERVE + BigInt(AMOUNT)),
  stateInit: init,
  payload: permit(file("gram-activate"), net, id(init)),
  ...over,
});
const usdtWallet = "0:" + "ab".repeat(32);

test("the fixture values are the real ones", () => {
  assert.equal(
    operatorKey,
    "7211cff28ac41be3307e08d6c403e06c2599dabcd794df83c94dec11f66989a0",
  );
  assert.equal(
    ops,
    "0:c4bf80f6723b9f86451613da92fa6dda284bd6d851697d8dc1d7390e8727fad0",
  );
  assert.equal(
    treasury,
    "0:6bb705dabbb0712d2c15e93004cc26c9e2f2858892b33d5af8dfd3d7464186d8",
  );
});

test("a right contract passes", () => {
  checkOpening({ id: id(gram), messages: [gramMsg()] }, ask());
  const usdtMsgs = [
    {
      address: id(usdt),
      amount: "60000000",
      stateInit: usdt,
      payload: permit(file("usdt-activate"), TEST),
    },
    { address: usdtWallet, amount: "200000000", payload: file("usdt-deposit") },
  ];
  checkOpening(
    { id: id(usdt), messages: usdtMsgs },
    ask({ asset: "usdt", testnet: true, wallet: usdtWallet, rate: 0.001 }),
  );
});

test("the money must go where the offer says", () => {
  const us = ask();
  const refused = (messages: object[], why: RegExp, who = us) =>
    assert.throws(() => checkOpening({ id: id(gram), messages }, who), why);
  refused([gramMsg(gram, { address: owner })], /another address/);
  refused(
    [gramMsg(gram, { amount: String(RESERVE + BigInt(AMOUNT) + 1n) })],
    /another sum/,
  );
  refused([gramMsg(gram, { amount: "1" })], /another sum/);
  refused([gramMsg()], /limit/, ask({ amount: 10 ** 12 }));
  refused([gramMsg()], /rate/, ask({ rate: null }));
  for (const key of ["operator", "operatorKey", "ops", "treasury"] as const) {
    refused(
      [gramMsg()],
      /another|not set/,
      ask({
        trust: {
          ...full,
          [key]:
            key === "operatorKey" ? "00".repeat(32) : "0:" + "11".repeat(32),
        },
      }),
    );
    refused(
      [gramMsg()],
      /not set in this build/,
      ask({ trust: { ...full, [key]: undefined } }),
    );
    // A testnet or stand build may leave a value out; a wrong one is still refused.
    checkOpening(
      { id: id(gram), messages: [gramMsg(gram, {}, TEST)] },
      ask({ testnet: true, rate: null, trust: { ...full, [key]: undefined } }),
    );
  }
  refused(
    [gramMsg(gram, {}, TEST)],
    /another/,
    ask({ testnet: true, trust: { ...full, ops: "0:" + "11".repeat(32) } }),
  );
});

test("USDT: the payment goes from the owner's wallet, with this sum", () => {
  const msgs = (wallet: string, amount = "200000000") => [
    {
      address: id(usdt),
      amount: "60000000",
      stateInit: usdt,
      payload: permit(file("usdt-activate"), TEST),
    },
    { address: wallet, amount, payload: file("usdt-deposit") },
  ];
  const us = ask({
    asset: "usdt",
    testnet: true,
    wallet: usdtWallet,
    amount: 5_000_000_000,
    rate: 0.001,
  });
  checkOpening({ id: id(usdt), messages: msgs(usdtWallet) }, us);
  assert.throws(
    () =>
      checkOpening(
        { id: id(usdt), messages: msgs("0:" + "cd".repeat(32)) },
        us,
      ),
    /somebody else/,
  );
  assert.throws(
    () =>
      checkOpening(
        { id: id(usdt), messages: msgs(usdtWallet, "200000001") },
        us,
      ),
    /gas/,
  );
  assert.throws(
    () =>
      checkOpening(
        { id: id(usdt), messages: msgs(usdtWallet) },
        { ...us, amount: 5_000_000_001 },
      ),
    /another sum/,
  );
  assert.throws(
    () =>
      checkOpening(
        { id: id(usdt), messages: msgs(usdtWallet) },
        { ...us, owner: "0:" + "22".repeat(32) },
      ),
    /owner/,
  );
  // Without the wallet only a testnet build goes on; the mainnet refuses (also for the test coin).
  checkOpening(
    { id: id(usdt), messages: msgs(usdtWallet) },
    { ...us, wallet: null },
  );
  assert.throws(
    () =>
      checkOpening(
        { id: id(usdt), messages: msgs(usdtWallet) },
        { ...us, wallet: null, testnet: false },
      ),
    /coin|network/,
  );
});

test("top-up", () => {
  const to = id(gram);
  const ok = {
    id: to,
    messages: [
      { address: to, amount: "10000000", payload: file("gram-top-up") },
    ],
  };
  checkTopUp(ok, to, ask({ amount: 10_000_000 }));
  const bad = (messages: object[], why: RegExp, over: Partial<Ask> = {}) =>
    assert.throws(
      () =>
        checkTopUp(
          { id: to, messages },
          to,
          ask({ amount: 10_000_000, ...over }),
        ),
      why,
    );
  bad([{ ...ok.messages[0]!, address: owner }], /another address/);
  bad([{ ...ok.messages[0]!, amount: "10000001" }], /another sum/);
  bad([{ ...ok.messages[0]!, amount: "9999999" }], /small/, {
    amount: 20_000_000,
  });
  bad([{ ...ok.messages[0]!, stateInit: gram }], /contract/);
  bad([{ ...ok.messages[0]!, payload: file("gram-activate") }], /not a top-up/);
  bad([ok.messages[0]!, ok.messages[0]!], /other messages/);
  assert.throws(
    () =>
      checkTopUp(
        { id: id(usdt), messages: ok.messages },
        to,
        ask({ amount: 10_000_000 }),
      ),
    /another address/,
  );
  const pay = {
    address: usdtWallet,
    amount: "200000000",
    payload: file("usdt-deposit"),
  };
  checkTopUp(
    { id: id(usdt), messages: [pay] },
    id(usdt),
    ask({
      asset: "usdt",
      testnet: true,
      wallet: usdtWallet,
      amount: 5_000_000_000,
    }),
  );
  assert.throws(
    () =>
      checkTopUp(
        { id: id(usdt), messages: [pay] },
        id(usdt),
        ask({
          asset: "usdt",
          wallet: usdtWallet,
          amount: 5_000_000_000,
          testnet: true,
          owner: "0:" + "22".repeat(32),
        }),
      ),
    /change/,
  );
});

/** The contract with one part changed, as a thief would send it: with its own right address. */
function forged(
  change: (params: Buffer, data: Buffer, code: Buffer) => void,
  net = MAIN,
) {
  const b = Buffer.from(gram, "base64");
  const init = cellOf(gram);
  const [code, data] = init.refs as [typeof init, typeof init];
  const spot = (c: typeof init) =>
    b.subarray(b.indexOf(c.bytes), b.indexOf(c.bytes) + c.bytes.length);
  change(spot(data.refs[0]!), spot(data), spot(code));
  const text = b.toString("base64");
  return { id: id(text), messages: [gramMsg(text, {}, net)] };
}

test("a changed contract is refused", () => {
  const us = ask();
  const refused = (
    offer: Parameters<typeof checkOpening>[0],
    why: RegExp,
    who = us,
  ) => assert.throws(() => checkOpening(offer, who), why);
  const params = cellOf(gram).refs[1]!.refs[0]!;
  // owner 267 bits, no jetton 2, operator 267, then fee 16, share 16, wait 32
  const put = (b: Buffer, at: number, bits: number, n: number) => {
    for (let i = 0; i < bits; i++) {
      const [place, mask] = [(at + i) >> 3, 0x80 >> ((at + i) & 7)];
      b[place] =
        (n / 2 ** (bits - 1 - i)) & 1 ? b[place]! | mask : b[place]! & ~mask;
    }
  };
  assert.equal(params.size, 267 + 2 + 267 + 16 + 16 + 32 + 64);
  checkOpening(
    forged(() => {}),
    us,
  );
  refused(
    forged((p) => put(p, 536, 16, 0)),
    /share/,
  );
  checkOpening(
    forged((p) => (put(p, 536, 16, 0), put(p, 552, 16, 0))),
    us,
  );
  refused(
    forged((p) => put(p, 536, 16, 1201)),
    /fee/,
  );
  refused(
    forged((p) => put(p, 568, 32, 86_401)),
    /wait/,
  );
  refused(
    forged((p) => put(p, 568, 32, 600)),
    /wait/,
  );
  checkOpening(
    forged((p) => put(p, 568, 32, 600), TEST),
    { ...us, testnet: true },
  );
  refused(
    forged((p) => put(p, 100, 8, 1)),
    /owner/,
  );
  refused(
    forged((p) => put(p, 300, 8, 1)),
    /operator/,
  );
  refused(
    forged((_, __, c) => put(c, 20, 1, 1 - ((c[2]! >> 3) & 1))),
    /code/,
  );
  refused(
    forged((_, d) => put(d, 50, 1, 1)),
    /not a new/,
  );
  refused({ ...forged(() => {}), id: id(usdt) }, /address/);
  refused({ id: id(gram), messages: [{}] }, /no contract/);
  // A permission for the other network, either way, and one for another contract.
  refused(
    { id: id(gram), messages: [gramMsg(gram, {}, TEST)] },
    /another network/,
  );
  refused({ id: id(gram), messages: [gramMsg()] }, /another network/, {
    ...us,
    testnet: true,
  });
  refused(
    {
      id: id(gram),
      messages: [gramMsg(gram, { payload: file("gram-activate") }, MAIN)].map(
        (m) => ({
          ...m,
          payload: permit(file("gram-activate"), MAIN, id(usdt)),
        }),
      ),
    },
    /another contract/,
  );
  refused({ id: id(gram), messages: [gramMsg(), gramMsg()] }, /other messages/);
  refused({ id: id(gram), messages: [gramMsg()] }, /coin|sum/, {
    ...us,
    asset: "usdt" as never,
  });
});
