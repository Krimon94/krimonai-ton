import react from '@vitejs/plugin-react'
import { readFileSync } from 'node:fs'
import { defineConfig, loadEnv } from 'vite'

// `npm run dev -- --mode stand` adds the test wallet of the local stand (dev/wallet.js).
// It is put into the page here, so no build of the site can contain it.
const stand = {
  name: 'stand',
  apply: 'serve',
  transformIndexHtml: () => [{ tag: 'script', attrs: { src: '/dev/wallet.js' }, injectTo: 'head-prepend' }],
}

// The Content-Security-Policy of a build. It is a <meta> tag (the site is a folder of files, with
// no server to send a header) and only in a build: the dev server needs inline scripts.
// connect-src: our gateway, the chain's API, the wallets list and the bridges that TON Connect
// knows without the list (read from its own package). A wallet whose bridge is in neither
// cannot connect until the release adds it: VITE_CSP_CONNECT, space separated origins.
function policy(mode) {
  const env = loadEnv(mode, process.cwd(), 'VITE_')
  const origin = (u) => {
    try {
      return new URL(u).origin
    } catch {
      return null
    }
  }
  const sdk = readFileSync('node_modules/@tonconnect/sdk/lib/esm/index.mjs', 'utf8')
  const bridges = [...sdk.matchAll(/^\s+url: '(https:\/\/[^']+)'/gm)].map((m) => origin(m[1]))
  const connect = new Set([
    "'self'",
    origin(env.VITE_API),
    origin(env.VITE_CHAIN || 'https://toncenter.com/api/v3'),
    'https://config.ton.org',
    ...bridges,
    ...(env.VITE_CSP_CONNECT || '').split(/\s+/),
  ])
  connect.delete(null)
  connect.delete('')
  return [
    "default-src 'none'",
    "script-src 'self'",
    // TON Connect's own window styles itself.
    "style-src 'self' 'unsafe-inline'",
    // Wallet icons come from the wallets list.
    "img-src 'self' https: data: blob:",
    "font-src 'self' data:",
    `connect-src ${[...connect].join(' ')}`,
    "base-uri 'none'",
    "form-action 'none'",
    "object-src 'none'",
  ].join('; ')
}
const csp = (mode) => ({
  name: 'csp',
  apply: 'build',
  transformIndexHtml: () => [
    { tag: 'meta', attrs: { 'http-equiv': 'Content-Security-Policy', content: policy(mode) }, injectTo: 'head-prepend' },
  ],
})

export default defineConfig(({ mode }) => ({
  plugins: [react(), mode === 'stand' && stand, csp(mode)],
  // Relative addresses: the site is a folder of files, also in TON Storage.
  base: './',
  server: {
    host: '127.0.0.1',
    port: 5173,
    strictPort: true,
    // The documents of the site are read from docs/legal.
    fs: { allow: ['.', '../docs/legal'] },
    proxy: {
      '/api': 'http://127.0.0.1:8081',
      '/v1': 'http://127.0.0.1:8081',
      '/stand': 'http://127.0.0.1:8082',
    },
  },
}))
