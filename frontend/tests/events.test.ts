import assert from 'node:assert/strict'
import { test } from 'node:test'
import { events } from '../src/events.ts'

/** A stream that comes in pieces of `size` bytes, so letters and events are cut in the middle. */
const body = (text: string, size: number) =>
  new ReadableStream<Uint8Array>({
    start(c) {
      const bytes = new TextEncoder().encode(text)
      for (let i = 0; i < bytes.length; i += size) c.enqueue(bytes.slice(i, i + size))
      c.close()
    },
  })

const all = async (text: string, size = 1000) => {
  const list = []
  for await (const e of events(body(text, size))) list.push(e)
  return list
}

test('events come whole, whatever the pieces', async () => {
  const text = ': wait\n\ndata: {"a":"Привет 👍"}\n\n: wait\n\ndata: {"a":"你好"}\n\ndata: [DONE]\n\n'
  for (const size of [1, 2, 3, 7, 1000]) assert.deepEqual(await all(text, size), [{ a: 'Привет 👍' }, { a: '你好' }])
})

test('nothing is read after the end', async () => {
  assert.deepEqual(await all('data: 1\n\ndata: [DONE]\n\ndata: 2\n\n'), [1])
})

test('a stream that breaks off gives its whole events only', async () => {
  assert.deepEqual(await all('data: {"a":1}\n\ndata: {"a":'), [{ a: 1 }])
})
