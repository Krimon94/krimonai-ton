import assert from 'node:assert/strict'
import { test } from 'node:test'
import type { Model } from '../src/api.ts'
import { away, makerName, offered, visible } from '../src/gptclaude.ts'
import { TEXTS } from '../src/texts.ts'

const model = (id: string, more: Partial<Model> = {}) => ({ id, name: id, ...more }) as Model
const open = model('kai-glm')
const claude = model('kai-claude', { maker: 'anthropic', here: true, site_only: true })
const gpt = model('kai-gpt', { maker: 'openai', here: false, site_only: true })

test('GPT and Claude are shown only to those who asked', () => {
  assert.deepEqual(visible([open, claude, gpt], false), [open])
  assert.deepEqual(visible([open, claude, gpt], true), [open, claude, gpt])
  assert.equal(visible(null, true), null)
  assert.equal(visible(null, false), null)
  assert.deepEqual(visible([open, claude, gpt], false, true), [open, claude, gpt], 'a guest sees them all')
})

test('a model the maker does not allow here is grey; open models never', () => {
  assert.equal(away(claude), false)
  assert.equal(away(gpt), true)
  assert.equal(away(open), false)
  assert.equal(away(model('kai-x', { here: false })), false, 'no maker: not GPT or Claude')
})

test('the row says GPT or Claude, not "closed model"', () => {
  assert.equal(makerName(claude), 'Claude')
  assert.equal(makerName(gpt), 'GPT')
  assert.equal(makerName(open), 'kai-glm')
})

test('every language explains that it is the makers who require it', () => {
  for (const lang of ['en', 'ru', 'zh'] as const) {
    const t = TEXTS[lang]
    for (const key of ['gptClaudeWant', 'optional', 'gptClaudeWhy1', 'gptClaudeWhy2', 'gptClaudeWhy3', 'gptClaudeWhy4', 'gptClaudeOn', 'gptClaudeOff', 'notHere', 'e_model_not_in_your_country'] as const)
      assert.ok(t[key], `${lang} ${key}`)
    assert.ok(/GPT/.test(t.e_model_not_in_your_country) && /Claude/.test(t.e_model_not_in_your_country), lang)
    assert.ok(!/closed model|закрытая модель|闭源模型/i.test(JSON.stringify(t)), `${lang}: no "closed model" words for people`)
  }
})

test('a chosen closed model goes away with the switch; its open kin takes its place', () => {
  const groups = [{ task: 'code', icon: '', title: '', alias: '', best: 'kai-glm', cheaper: null, closed: 'kai-claude' }]
  const all = [open, claude]
  assert.equal(offered(all, groups, true, false, 'kai-claude')?.id, 'kai-claude')
  assert.equal(offered(all, groups, false, false, 'kai-claude')?.id, 'kai-glm')
  assert.equal(offered(all, [], false, false, 'kai-claude'), undefined, 'no kin: the caller falls back')
  assert.equal(offered(all, groups, false, true, 'kai-claude')?.id, 'kai-claude', 'a guest sees all')
})
