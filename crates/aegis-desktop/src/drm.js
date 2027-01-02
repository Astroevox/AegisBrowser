// Contenuti protetti (DRM), uguale su Windows, Linux e macOS. Se la pagina chiede
// un sistema di protezione e nessuno di quelli provati è disponibile nel motore
// (WebKitGTK non ha Widevine), Aegis lo segnala e propone un altro browser.
;(() => {
  if (window !== window.top || !window.ipc) return
  const ask = window.ipc.postMessage
  const nav = Navigator.prototype
  const original = nav.requestMediaKeySystemAccess
  // Motore senza l'API: il sito non chiede nemmeno e mostra il suo errore. Si
  // riconoscono i servizi più diffusi che funzionano solo con la protezione.
  if (typeof original !== 'function') {
    const known =
      /(^|\.)(open\.spotify\.com|netflix\.com|primevideo\.com|disneyplus\.com|music\.apple\.com|tv\.apple\.com|tidal\.com|max\.com|hulu\.com|paramountplus\.com|nowtv\.it|dazn\.com)$/
    if (known.test(location.hostname)) setTimeout(() => ask('drm:none'), 1500)
    return
  }
  let granted = false
  let refused = ''
  let timer = 0
  const report = () => {
    if (!granted && refused) ask('drm:' + refused)
  }
  function requestMediaKeySystemAccess(system, configs) {
    const request = original.call(this, system, configs)
    request.then(
      () => {
        granted = true
      },
      () => {
        // ClearKey non protegge nulla: un suo rifiuto non conta.
        if (granted || refused || system === 'org.w3.clearkey') return
        refused = String(system).slice(0, 60)
        // I siti provano più sistemi uno dopo l'altro: si aspetta l'ultimo.
        clearTimeout(timer)
        timer = setTimeout(report, 2500)
      },
    )
    return request
  }
  Object.defineProperty(requestMediaKeySystemAccess, 'length', { value: original.length })
  Object.defineProperty(nav, 'requestMediaKeySystemAccess', {
    ...Object.getOwnPropertyDescriptor(nav, 'requestMediaKeySystemAccess'),
    value: requestMediaKeySystemAccess,
  })
})()
