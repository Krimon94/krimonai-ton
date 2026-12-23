import assert from 'node:assert/strict'
import { test } from 'node:test'
import { cut, mend, pieces, step } from '../src/flow.ts'

test('lumps become an even flow, and it keeps up', () => {
  // 40 letters every 200 ms, as from a source that sends in lumps; 60 frames a second.
  let state = { shown: 0, speed: 0 }
  const steps: number[] = []
  let all = 0
  for (let frame = 0; frame < 600; frame++) {
    if (frame % 12 === 0) all += 40
    const next = step(state.shown, state.speed, all, 1 / 60)
    if (frame > 120) steps.push(next.shown - state.shown)
    state = next
  }
  assert.ok(Math.max(...steps) < 2 * Math.min(...steps), `${Math.min(...steps)} to ${Math.max(...steps)} letters a frame`)
  assert.ok(all - state.shown < 150, 'less than a second behind')
  for (let frame = 0; frame < 180; frame++) state = step(state.shown, state.speed, all, 1 / 60)
  assert.equal(state.shown, all)
})

test('a sign is never cut in two', () => {
  assert.equal(cut('a😀b', 2), 'a😀')
  assert.equal(cut('a😀b', 1.9), 'a')
  assert.equal(cut('абв', 2), 'аб')
})

test('pieces are whole paragraphs, code and lists', () => {
  const code = '```\na\n\nb\n```\n\n'
  const list = '1. a\n\n2. b\n\n   more\n\n'
  for (const [text, parts] of [
    ['one\n\ntwo\nthree', ['one\n\n', 'two\nthree']],
    [code + 'end', [code, 'end']],
    [list + 'end', [list, 'end']],
    ['```\na\n\nb', ['```\na\n\nb']],
    ['', []],
  ] as [string, string[]][]) {
    assert.deepEqual(pieces(text), parts)
    assert.equal(pieces(text).join(''), text)
  }
})

test('the end of a growing text does not flicker', () => {
  for (const [text, seen] of [
    ['a **bo', 'a **bo**'],
    ['a **bold', 'a **bold**'],
    ['a **bold*', 'a **bold**'],
    ['a **bold**', 'a **bold**'],
    ['a *', 'a '],
    ['a **', 'a '],
    ['use `co', 'use `co`'],
    ['use `', 'use '],
    ['use `a*b` now', 'use `a*b` now'],
    ['see [the na', 'see the na'],
    ['see [name](https://x', 'see name'],
    ['see [name](https://x) ok', 'see [name](https://x) ok'],
    ['text\n-', 'text'],
    ['text\n2.', 'text'],
    ['text\n##', 'text'],
    ['text\n- item', 'text\n- item'],
    ['| a | b |\n|--', ''],
    ['| a | b |\n|---|---|\n| 1 |', '| a | b |\n|---|---|'],
    ['```js\nlet a = "**', '```js\nlet a = "**'],
    ['```js\nlet a\n``', '```js\nlet a'],
    ['2 * 3 = 6', '2 * 3 = 6'],
  ]) assert.equal(mend(text!), seen, JSON.stringify(text))
})
