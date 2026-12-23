import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { forPeople } from '../src/legal.ts'

test('our notes are taken out, the text stays', () => {
  assert.equal(forPeople('## 4. Money `[BUILD: whole section]`\n\nText. `[LAWYER]` `[DECIDE + BUILD: x]`'), '## 4. Money\n\nText.')
  assert.equal(forPeople('Срок `[ЮРИСТ: срок]` и `[ПОСТРОИТЬ]`, дальше.'), 'Срок и, дальше.')
  assert.equal(forPeople('Code `npm test` stays.'), 'Code `npm test` stays.')
  assert.equal(forPeople('See [Privacy](privacy.ru.md) and [Terms](terms.en.md).'), 'See [Privacy](#/privacy) and [Terms](#/terms).')
})

test('no note is left in the real texts', () => {
  for (const name of ['terms.en', 'terms.ru', 'privacy.en', 'privacy.ru']) {
    const text = forPeople(readFileSync(new URL(`../../docs/legal/${name}.md`, import.meta.url), 'utf8'))
    assert.doesNotMatch(text, /\[(LAWYER|BUILD|DECIDE|ЮРИСТ|ПОСТРОИТЬ|РЕШИТЬ)/u, name)
    assert.doesNotMatch(text, /\.md\)|Denis|Денис/u, name)
  }
})
