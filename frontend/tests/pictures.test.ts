import assert from 'node:assert/strict'
import { test } from 'node:test'
import { fileName, safeSrc, toBlob } from '../src/pictures.ts'
import { TEXTS } from '../src/texts.ts'

const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='

test('a picture from the gateway becomes a file of its type', async () => {
  const blob = toBlob(PNG, 'image/png')!
  assert.equal(blob.type, 'image/png')
  const bytes = new Uint8Array(await blob.arrayBuffer())
  assert.deepEqual([...bytes.slice(1, 4)], [...Buffer.from('PNG')])
  // Not a picture type, not base64, or nothing: no file.
  assert.equal(toBlob(PNG, 'text/html'), null)
  assert.equal(toBlob(PNG, 'image/svg+xml'), null)
  assert.equal(toBlob('%%%', 'image/png'), null)
  assert.equal(toBlob('', 'image/png'), null)
})

test('pictures are drawn only from this device', () => {
  assert.ok(safeSrc('blob:https://example.com/0b1c'))
  assert.ok(safeSrc('data:image/png;base64,' + PNG))
  for (const src of [
    'https://example.com/cat.png',
    'http://127.0.0.1/cat.png',
    '//example.com/cat.png',
    'data:image/svg+xml;base64,PHN2Zz4=',
    'data:text/html;base64,PGI+',
    'javascript:alert(1)',
  ])
    assert.ok(!safeSrc(src), src)
})

test('a downloaded picture is named after its prompt', () => {
  assert.equal(fileName('A red cat, on a roof!', 'image/png'), 'krimonai-a-red-cat-on-a-roof.png')
  assert.equal(fileName('Кот в сапогах', 'image/jpeg'), 'krimonai-кот-в-сапогах.jpg')
  assert.equal(fileName('***', 'image/webp'), 'krimonai-picture.webp')
  assert.ok(fileName('x'.repeat(200), 'image/png').length < 60)
})

test('the picture texts are there in every language', () => {
  for (const key of ['perPicture', 'drawing', 'download', 'pictureElsewhere', 'receiptPictures', 'e_wrong_model_kind'] as const)
    for (const [language, texts] of Object.entries(TEXTS)) assert.ok(texts[key], `${language}: ${key}`)
})
