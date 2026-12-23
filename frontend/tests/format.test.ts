import assert from 'node:assert/strict'
import { test } from 'node:test'
import { NAME_DELAYS, brief, count, csv, cut, friendly, inTelegram, keepName, paid, shareUrl, short, sumText, tail, usd } from '../src/format.ts'
import { TEXTS, fill } from '../src/texts.ts'

test('money', () => {
  const cases = { 0: '$0.00', 5.841: '$5.84', 100: '$100.00', 0.3: '$0.30', 0.004: '$0.004', 0.00412: '$0.0041', 0.02: '$0.02', 0.000412: '$0.00041', 1e-9: '<$0.000001' }
  for (const [n, text] of Object.entries(cases)) assert.equal(usd(n), text)
})

test('what was paid is not rounded down', () => {
  assert.equal(paid(139_770_601, 'gram'), '0.1398 GRAM')
  assert.equal(paid(110_000, 'usdt'), '0.11 USDT')
  assert.equal(paid(4_200, 'usdt'), '0.0042 USDT')
})

test('sizes', () => assert.deepEqual([500, 32000, 128000, 1_048_576].map(short), ['500', '32K', '128K', '1M']))

test('characters as people see them', () => {
  assert.equal(count('你好👍🏽'), 3)
  assert.equal(cut('👩‍👩‍👧abc', 2), '👩‍👩‍👧a')
})

// Example of the TON documentation on addresses.
test('friendly address', () => {
  const raw = '0:ca6e321c7cce9ecedf0a8ca2492ec8592494aa5fb5ce0387dff96ef6af982a3e'
  assert.equal(friendly(raw), 'UQDKbjIcfM6ezt8KjKJJLshZJJSqX7XOA4ff-W72r5gqPuwA')
  assert.equal(brief(raw), 'UQ…gqPuwA')
})

test('every language fills the same gaps', () => {
  const gaps = (s: string) => (s.match(/\{\d\}/g) ?? []).sort().join()
  for (const key of Object.keys(TEXTS.en) as (keyof typeof TEXTS.en)[])
    for (const l of ['ru', 'zh'] as const) {
      assert.ok(TEXTS[l][key], `${l} ${key}`)
      assert.equal(gaps(TEXTS[l][key]), gaps(TEXTS.en[key]), `${l} ${key}`)
    }
  assert.equal(fill('{0} and {1}', ['a', 2]), 'a and 2')
})

test('share in Telegram', () => {
  const at = (url: string) => inTelegram(new URL(url))
  assert.ok(at('tonsite://krimonai.ton/?r=a1b2c3'))
  assert.ok(at('https://krimonai-dton.gateway.example/'))
  for (const url of ['http://krimonai.ton/', 'http://127.0.0.1:5173/', 'https://example.com/']) assert.ok(!at(url))
  const asked = new URL(shareUrl('krimonai.ton/?r=a1b2c3', 'Чат & 5%')).searchParams
  assert.deepEqual([...asked], [['url', 'krimonai.ton/?r=a1b2c3'], ['text', 'Чат & 5%']])
})

test('a table for a spreadsheet', () => {
  assert.equal(csv([['a', 'say "hi", you'], ['=1+1', '-5']]), '\ufeff"a","say ""hi"", you"\r\n"\'=1+1","\'-5"\r\n')
})

test('a typed sum keeps digits and one point, two decimals at most', () => {
  assert.equal(sumText('12,5'), '12.5')
  assert.equal(sumText('1a2b'), '12')
  assert.equal(sumText('1.2.3'), '1.23')
  assert.equal(sumText('0.1234'), '0.12')
  assert.equal(sumText('-5 $'), '5')
  assert.equal(sumText(''), '')
  assert.equal(sumText('12345678'), '123456')
})

test('the chip shows four and four letters, a known name stays', () => {
  const raw = '0:ca6e321c7cce9ecedf0a8ca2492ec8592494aa5fb5ce0387dff96ef6af982a3e'
  assert.equal(tail(raw), 'UQDK…PuwA')
  const named = { address: 'a', dns: 'x.ton' }
  assert.equal(keepName(named, { address: 'a' }).dns, 'x.ton')
  assert.equal(keepName(named, { address: 'b' }).dns, undefined)
  assert.equal(keepName(null, { address: 'a' }).dns, undefined)
  assert.equal(keepName(named, { address: 'a', dns: 'y.ton' }).dns, 'y.ton')
  assert.deepEqual(NAME_DELAYS, [3000, 10000, 30000, 60000, 60000])
})
