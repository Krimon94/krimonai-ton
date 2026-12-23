// A test wallet for the local stand, in the place where browser wallets put themselves.
// The stand signs for it (gateway/examples/stand.rs). Never part of a build: see vite.config.js.
(() => {
  const number = () => {
    const asked = new URLSearchParams(location.search).get('wallet')
    if (asked) localStorage.setItem('stand.wallet', asked)
    return Number(asked ?? localStorage.getItem('stand.wallet') ?? 1)
  }
  number()
  const refuse = (message) => ({ event: 'connect_error', id: Date.now(), payload: { code: 300, message } })
  const deviceInfo = {
    platform: 'browser', appName: 'standwallet', appVersion: '1.0', maxProtocolVersion: 2,
    features: ['SendTransaction', { name: 'SendTransaction', maxMessages: 4 }],
  }
  // Remembered like in a real browser wallet, so a reload keeps the connection.
  const last = {
    get: () => JSON.parse(localStorage.getItem('stand.last') ?? 'null'),
    set: (event) => localStorage.setItem('stand.last', JSON.stringify(event)),
  }
  window.standwallet = {
    tonconnect: {
      deviceInfo,
      walletInfo: { name: 'Stand wallet', app_name: 'standwallet', image: location.origin + '/icon.svg', about_url: location.origin, platforms: ['chrome', 'safari', 'firefox'], features: deviceInfo.features },
      protocolVersion: 2,
      isWalletBrowser: false,
      async connect(_version, message) {
        if (window.standRefuses) return refuse('The user said no')
        const proof = message.items.find((i) => i.name === 'ton_proof')
        const answer = await fetch('/stand/connect', {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({ wallet: number(), domain: location.hostname, payload: proof?.payload ?? '' }),
        })
        const items = await answer.json()
        const event = (items) => ({ event: 'connect', id: Date.now(), payload: { items, device: deviceInfo } })
        last.set(event(items.slice(0, 1)))
        return event(proof ? items : items.slice(0, 1))
      },
      async restoreConnection() {
        return last.get() ?? refuse('Unknown app')
      },
      /** Says yes after a second, or no while `standRefuses` is set. */
      async send({ method, params, id }) {
        if (method === 'disconnect') return last.set(null), { result: {}, id }
        await new Promise((r) => setTimeout(r, 1000))
        if (method !== 'sendTransaction' || window.standRefuses) return { error: { code: 300, message: 'The user said no' }, id }
        const answer = await fetch('/stand/send', {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({ wallet: number(), messages: JSON.parse(params[0]).messages }),
        })
        if (!answer.ok) return { error: { code: 1, message: 'A bad message' }, id }
        return { result: (await answer.json()).boc, id }
      },
      listen(hear) {
        // The person removes the site in the wallet.
        window.standLeaves = () => (last.set(null), hear({ event: 'disconnect', id: Date.now(), payload: {} }))
        return () => {}
      },
      disconnect: () => last.set(null),
    },
  }
})()
