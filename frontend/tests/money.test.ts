import assert from 'node:assert/strict'
import { test } from 'node:test'
import { contractOf, opcode } from '../src/contract.ts'
import { coins, friendly, rawOf, unitsFor, unitsOf } from '../src/format.ts'

test('amounts in a coin', () => {
  assert.equal(coins(4_200_000, 'usdt'), '4.20 USDT')
  assert.equal(coins(4_209_999, 'usdt'), '4.20 USDT')
  assert.equal(coins(290_000, 'usdt'), '0.29 USDT')
  assert.equal(coins(60_000, 'gram'), '0.00006 GRAM')
  assert.equal(coins(500, 'usdt'), '0.0005 USDT')
  assert.equal(coins(0, 'gram'), '0.00 GRAM')
  assert.equal(coins(1, 'gram'), '<0.000001 GRAM')
})

test('typed amounts', () => {
  assert.equal(unitsOf('12,5', 'usdt'), 12_500_000)
  assert.equal(unitsOf(' 0.07 ', 'gram'), 70_000_000)
  for (const bad of ['', 'x', '1.234', '-1', '1e3', '1.2.3']) assert.equal(unitsOf(bad, 'usdt'), null)
  assert.equal(unitsFor(1, 'gram', 0.5), 2_000_000_000)
  assert.equal(unitsFor(1, 'gram', 3), 340_000_000)
  assert.equal(unitsFor(10, 'usdt', 1), 10_000_000)
})

test('an address in both spellings', () => {
  const raw = '0:ca6e321c7cce9ecedf0a8ca2492ec8592494aa5fb5ce0387dff96ef6af982a3e'
  for (const kind of ['plain', 'bounce'] as const) assert.equal(rawOf(friendly(raw, kind)), raw)
  assert.equal(rawOf(raw.toUpperCase()), raw)
  assert.equal(rawOf('UQDKbjIcfM6ezt8KjKJJLshZJJSqX7XOA4ff-W72r5gqPuwB'), null)
  assert.equal(rawOf('hello'), null)
})

const ADDRESS = 'te6cckEBAQEAJAAAQ4AMiB/HjSggcHLHKKLniWIo834XNprhIcsO73tLA4XzMxC89RGs'
const channel = (rest: string, asked: string, active: boolean, closed: boolean, master: string | undefined = ADDRESS, ops = '0x0') => ({
  exit_code: 0,
  stack: [
    { type: 'cell', value: ADDRESS }, { type: 'cell', value: master }, { type: 'cell', value: ADDRESS },
    ...['0x989680', '0x0', rest, '0x0', ops, asked, '0x15180', active ? '-0x1' : '0x0', closed ? '-0x1' : '0x0', '0x1', '0x4b0', '0x0'].map((value) => ({ type: 'num', value })),
  ],
})

test('the contract as the public service shows it', () => {
  assert.deepEqual(contractOf(channel('0x64', '0x0', true, false)), { stage: 'open', asset: 'usdt', rest: 100, unpaid: false, ready: 0 })
  assert.deepEqual(contractOf(channel('0x64', '0x3e8', true, false)), { stage: 'closing', asset: 'usdt', rest: 100, unpaid: false, ready: 87_400 })
  assert.deepEqual(contractOf(channel('0x0', '0x3e8', false, true)), { stage: 'closed', asset: 'usdt', rest: 0, unpaid: false, ready: 87_400 })
  assert.equal(contractOf(channel('0x0', '0x3e8', false, true, ADDRESS, '0x1')).unpaid, true)
  assert.equal(contractOf({ ...channel('0x64', '0x0', true, false), stack: channel('0x64', '0x0', true, false).stack.with(1, { type: 'null' } as never) }).asset, 'gram')
  assert.equal(contractOf({ exit_code: -13, stack: [{ type: 'num', value: '0x1c3bf' }] }).stage, 'gone')
  assert.throws(() => contractOf({ exit_code: 11, stack: [] }))
})

test('a message with only an opcode', () => assert.equal(opcode(0x4b430006), 'te6ccgEBAQEABgAACEtDAAY='))

test("an address goes to TON Center as a one-cell slice, never as raw text", async () => {
  const { sliceOf } = await import("../src/format.ts");
  const { cellOf, addressOf, USDT } = await import("../src/check.ts");
  const boc = sliceOf(USDT);
  assert.ok(!boc.includes(":"));
  assert.equal(addressOf(cellOf(boc)), USDT);
  assert.throws(() => sliceOf("not an address"));
});
