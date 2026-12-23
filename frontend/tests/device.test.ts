import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { test } from 'node:test'
import { APPS, DEVICES, cardName, cardTitle, deviceOf } from '../src/device.ts'

// The cards in public/wallets are made from src/device.ts with:
//   node --input-type=module -e 'import { DEVICES, APPS, cardName, cardTitle } from "./src/device.ts"; import { writeFileSync } from "node:fs"; for (const device of DEVICES) for (const app of APPS) writeFileSync(`public/wallets/${cardName({ device, app })}.json`, JSON.stringify({ url: "https://krimonai.com", name: cardTitle({ device, app }), iconUrl: "https://krimonai.com/icon.png" }, null, 2) + "\n")'

const iphone = 'Mozilla/5.0 (iPhone; CPU iPhone OS 26_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148'
const mac = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36'

test('every device and app is told apart', () => {
  const cases: [string, boolean, boolean, string][] = [
    [iphone, false, true, 'iphone-telegram'],
    [iphone + ' Safari/604.1', false, false, 'iphone-safari'],
    [mac, true, false, 'mac-brave'],
    [mac, false, false, 'mac-chrome'],
    [mac.replace('Chrome/143.0.0.0 ', '').replace('537.36', '605.1.15') + ' Version/26.2', false, false, 'mac-safari'],
    ['Mozilla/5.0 (iPad; CPU OS 26_2 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148 Safari/604.1', false, false, 'ipad-safari'],
    ['Mozilla/5.0 (Linux; Android 16; Pixel 10) AppleWebKit/537.36 Chrome/143.0 Mobile Safari/537.36', false, false, 'android-chrome'],
    ['Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36 Chrome/143.0 Mobile Safari/537.36 Telegram-Android/12.3', false, false, 'android-telegram'],
    ['Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/143.0 Safari/537.36 Edg/143.0', false, false, 'windows-edge'],
    ['Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:146.0) Gecko/20100101 Firefox/146.0', false, false, 'windows-firefox'],
    ['Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/143.0 Safari/537.36', false, false, 'linux-chrome'],
    [iphone + ' MyTonWallet/4.2', false, false, 'iphone-mytonwallet'],
    ['Mozilla/5.0 (Linux; Android 16) Tonkeeper/5.0', false, false, 'android-tonkeeper'],
    ['curl/8', false, false, 'other-other'],
  ]
  for (const [ua, brave, telegram, name] of cases) assert.equal(cardName(deviceOf(ua, brave, telegram)), name, ua)
})

test('a card for every device and app, with its name', () => {
  const files = readdirSync(new URL('../public/wallets', import.meta.url))
  assert.equal(files.length, DEVICES.length * APPS.length)
  for (const device of DEVICES)
    for (const app of APPS) {
      const card = JSON.parse(readFileSync(new URL(`../public/wallets/${cardName({ device, app })}.json`, import.meta.url), 'utf8'))
      assert.deepEqual(card, { url: 'https://krimonai.com', name: cardTitle({ device, app }), iconUrl: 'https://krimonai.com/icon.png' })
    }
  assert.equal(cardTitle({ device: 'mac', app: 'brave' }), 'krimonai.ton · Mac · Brave')
  assert.equal(cardTitle({ device: 'other', app: 'other' }), 'krimonai.ton')
})

test('a login shows its device in words, and nothing for words that are not ours', async () => {
  const { deviceTitle } = await import('../src/device.ts')
  assert.equal(deviceTitle('iphone-telegram'), 'iPhone · Telegram')
  assert.equal(deviceTitle('mac-brave'), 'Mac · Brave')
  assert.equal(deviceTitle('other-chrome'), 'Chrome')
  assert.equal(deviceTitle('other-other'), null)
  assert.equal(deviceTitle('phone-x'), null)
  assert.equal(deviceTitle(null), null)
})
