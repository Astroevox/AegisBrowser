// Blocco di pubblicità e tracker nel WebView2 reale. Un server HTTPS locale
// risponde a tutti i nomi (regole del resolver di WebView2) e registra ogni
// richiesta: quello che il blocco ferma non deve mai arrivarci.
// Uso: node installer/blocker-e2e.cjs  (dopo cargo build -p aegis-desktop --features qa)
const fs = require('node:fs')
const https = require('node:https')
const os = require('node:os')
const path = require('node:path')
const { execFileSync, spawn } = require('node:child_process')
const assert = require('node:assert/strict')
const { setTimeout: delay } = require('node:timers/promises')

async function until(fn, timeout = 20000) {
  const end = Date.now() + timeout
  do {
    const result = await fn()
    if (result) return result
    await delay(100)
  } while (Date.now() < end)
  throw Error('Tempo scaduto per ' + fn.toString().slice(0, 130))
}

async function connect(target) {
  const socket = new WebSocket(target.webSocketDebuggerUrl)
  await new Promise((ok, fail) => {
    socket.onopen = ok
    socket.onerror = fail
  })
  let id = 0
  const pending = new Map()
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data)
    if (pending.has(message.id)) {
      pending.get(message.id)(message)
      pending.delete(message.id)
    }
  }
  const call = (method, params) =>
    new Promise((ok, fail) => {
      const timer = setTimeout(() => fail(Error('Timeout ' + method)), 8000)
      pending.set(++id, (message) => {
        clearTimeout(timer)
        if (message.error) fail(Error(message.error.message))
        else ok(message.result)
      })
      socket.send(JSON.stringify({ id, method, params }))
    })
  const evaluate = async (expression) => {
    const reply = await call('Runtime.evaluate', {
      expression,
      returnByValue: true,
      userGesture: true,
      awaitPromise: true,
    })
    if (reply.exceptionDetails) throw Error(reply.exceptionDetails.exception?.description)
    return reply.result?.value
  }
  return { evaluate, call, close: () => socket.close() }
}

// Certificato usa e getta per 127.0.0.1: WebView2 lo accetta con
// --ignore-certificate-errors, Aegis (build qa) con AEGIS_QA_CA.
function certificate() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'aegis-cert-'))
  const key = path.join(dir, 'key.pem'),
    cert = path.join(dir, 'cert.pem')
  // OpenSSL di Git per Windows, se non è nel PATH.
  const git = 'C:/Program Files/Git/mingw64/bin/openssl.exe'
  const openssl = process.env.OPENSSL || (fs.existsSync(git) ? git : 'openssl')
  execFileSync(
    openssl,
    [
      'req',
      '-x509',
      '-newkey',
      'rsa:2048',
      '-nodes',
      '-days',
      '1',
      '-keyout',
      key,
      '-out',
      cert,
      '-subj',
      '/CN=aegis-test',
      '-addext',
      'subjectAltName=IP:127.0.0.1,DNS:*.example,DNS:*.example.net,DNS:*.doubleclick.net,DNS:adnxs.com,DNS:trackmetrics.example',
      '-addext',
      'basicConstraints=critical,CA:FALSE',
    ],
    { stdio: 'ignore' },
  )
  return { dir, key: fs.readFileSync(key), cert: fs.readFileSync(cert), file: cert }
}

// Risorse della pagina di prova. `kind` decide cosa deve succedere.
const RESOURCES = [
  // Lista interna (blocklist.txt): ferma sempre i domini di terze parti.
  { id: 'doubleclick', tag: 'script', url: 'https://stats.g.doubleclick.net/t.js', blocked: true },
  { id: 'adnxs', tag: 'img', url: 'https://adnxs.com/px.gif', blocked: true },
  // Lista di filtri in stile EasyList, preparata dal test.
  { id: 'listed', tag: 'script', url: 'https://trackmetrics.example/collect.js', blocked: true },
  { id: 'banner', tag: 'img', url: 'https://img.example.net/banner-ads/top.gif', blocked: true },
  // Siti normali: devono caricarsi.
  { id: 'cdn', tag: 'script', url: 'https://cdn.example.net/lib.js', blocked: false },
  { id: 'photo', tag: 'img', url: 'https://img.example.net/photos/cat.gif', blocked: false },
  { id: 'own', tag: 'script', url: '/app.js', blocked: false },
]
const LIST = `! Lista di prova in formato EasyList
||trackmetrics.example^$third-party
/banner-ads/*
`
// Lista dei banner dei cookie: una regola cosmetica generica come in Fanboy.
const COOKIES = `! Lista di prova dei banner dei cookie
###AcceptCookie
`
const GIF = Buffer.from('R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7', 'base64')

function page(visit) {
  const items = RESOURCES.map(
    (r) =>
      `load(${JSON.stringify(r.id)}, ${JSON.stringify(r.tag)}, ${JSON.stringify(
        r.url + '?v=' + visit,
      )})`,
  ).join(';')
  return `<!doctype html><meta charset="utf-8"><title>Prova blocco</title>
<h1>Prova blocco</h1><div id="AcceptCookie">Accetta i cookie</div><script>
window.result = {}
function load(id, tag, src) {
  const el = document.createElement(tag)
  el.onload = () => (result[id] = 'loaded')
  el.onerror = () => (result[id] = 'blocked')
  el.src = src
  document.body.append(el)
}
${items}
</script>`
}

function server(tls) {
  const hits = []
  const srv = https.createServer({ key: tls.key, cert: tls.cert }, (req, res) => {
    const url = new URL(req.url, 'https://' + req.headers.host)
    hits.push({ host: url.hostname, path: url.pathname, v: url.searchParams.get('v') })
    if (url.pathname === '/') {
      res.setHeader('Content-Type', 'text/html; charset=utf-8')
      return res.end(page(url.searchParams.get('v') || '0'))
    }
    if (url.pathname.endsWith('.gif')) {
      res.setHeader('Content-Type', 'image/gif')
      return res.end(GIF)
    }
    if (url.pathname.endsWith('.js')) {
      res.setHeader('Content-Type', 'text/javascript')
      return res.end('void 0')
    }
    res.writeHead(404).end()
  })
  return new Promise((ok) =>
    srv.listen(0, '127.0.0.1', () => ok({ srv, hits, port: srv.address().port })),
  )
}

async function run() {
  const started = Date.now()
  const tls = certificate()
  const { srv, hits, port } = await server(tls)
  const listFile = path.join(tls.dir, 'easylist.txt')
  fs.writeFileSync(listFile, LIST)
  const cookieFile = path.join(tls.dir, 'cookies.txt')
  fs.writeFileSync(cookieFile, COOKIES)
  const child = spawn(
    path.resolve('target/debug/aegis-desktop.exe'),
    ['--check-shell', '--site=example.org'],
    {
      windowsHide: true,
      env: {
        ...process.env,
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
          '--remote-debugging-port=0 --ignore-certificate-errors ' +
          `--host-resolver-rules="MAP * 127.0.0.1:${port}, EXCLUDE localhost, EXCLUDE aegis.localhost"`,
        AEGIS_QA_CA: tls.file,
        AEGIS_QA_LISTS: listFile,
        AEGIS_QA_COOKIES: cookieFile,
      },
    },
  )
  const sockets = []
  try {
    const folder = await until(() =>
      fs
        .readdirSync(process.env.TEMP)
        .find((n) => n.startsWith('AegisQA-' + child.pid + '-') && +n.split('-').at(-1) >= started),
    )
    const profile = path.join(process.env.TEMP, folder)
    const devtools = await until(() => {
      try {
        return parseInt(fs.readFileSync(path.join(profile, 'EBWebView/DevToolsActivePort'), 'utf8'))
      } catch {}
    })
    const list = async () =>
      await (await fetch('http://127.0.0.1:' + devtools + '/json/list')).json()
    const ui = await connect(
      await until(async () => (await list()).find((t) => t.url === 'http://aegis.localhost/')),
    )
    sockets.push(ui)
    await until(() => ui.evaluate('!!window.mediaQA'))
    // Il motore compila la lista di prova in un thread a parte.
    await until(
      () => fs.readdirSync(path.join(profile, 'lists')).some((n) => n.startsWith('engine-')),
      30000,
    )
    await delay(500)

    let visit = 0
    // Apre il sito e aspetta l'esito di ogni risorsa, visto dalla pagina.
    async function visitSite(host) {
      const v = String(++visit)
      const url = `https://${host}/?v=${v}`
      await ui.evaluate(`go(${JSON.stringify(url)})`)
      await until(() =>
        ui.evaluate(`current().url === ${JSON.stringify(url)} && !current().loading`),
      )
      const target = await until(async () => (await list()).find((t) => t.url === url))
      const tab = await connect(target)
      const result = await until(
        () =>
          tab.evaluate(
            `Object.keys(window.result || {}).length === ${RESOURCES.length} && window.result`,
          ),
        15000,
      )
      // Il banner dei cookie: nascosto quando il blocco è attivo sul sito.
      const bannerHidden = async () =>
        await tab.evaluate(
          'getComputedStyle(document.getElementById("AcceptCookie")).display === "none"',
        )
      let hidden = false
      try {
        hidden = await until(bannerHidden, 4000)
      } catch {}
      tab.close()
      await delay(300)
      const reached = (r) =>
        hits.some(
          (h) =>
            (h.v === v && r.url.includes(h.host + h.path)) ||
            (r.url.startsWith('/') && h.v === v && h.host === host && h.path === r.url),
        )
      return { v, result, reached, hidden }
    }
    function expect(state, blocking, label) {
      assert.equal(state.hidden, blocking, `${label}: banner dei cookie nascosto`)
      for (const r of RESOURCES) {
        const stop = blocking && r.blocked
        assert.equal(
          state.result[r.id],
          stop ? 'blocked' : 'loaded',
          `${label}: ${r.id} nella pagina`,
        )
        assert.equal(
          state.reached(r),
          !stop,
          `${label}: ${r.id} ${stop ? 'arrivato al server' : 'mai arrivato al server'}`,
        )
      }
    }

    // 1. Blocco attivo: annunci e tracker non partono, il resto si carica.
    expect(await visitSite('news.example'), true, 'news.example')
    console.log(
      'Blocco attivo: 4 richieste di annunci e tracker mai arrivate al server, banner dei cookie nascosto, 3 risorse normali caricate OK',
    )

    // 2. Interruttore per sito: su news.example il blocco si spegne.
    assert.equal(await ui.evaluate('shieldLabel()'), 'Disattiva il blocco su questo sito')
    await ui.evaluate('toggleSiteShield()')
    assert.equal(await ui.evaluate('shieldLabel()'), 'Riattiva il blocco su questo sito')
    await delay(800)
    expect(await visitSite('news.example'), false, 'news.example escluso')
    console.log('Sito escluso: tutte le richieste arrivano, compresi annunci e tracker OK')

    // 3. Gli altri siti restano protetti.
    expect(await visitSite('shop.example'), true, 'shop.example')
    console.log('Altro sito: blocco ancora attivo OK')

    // 4. Riattivato: di nuovo bloccato.
    await visitSite('news.example')
    await ui.evaluate('toggleSiteShield()')
    assert.equal(await ui.evaluate('shieldLabel()'), 'Disattiva il blocco su questo sito')
    await delay(800)
    expect(await visitSite('news.example'), true, 'news.example riattivato')
    console.log('Interruttore riattivato: blocco di nuovo attivo OK')
  } catch (error) {
    console.error('richieste:', JSON.stringify(hits.map((h) => h.host + h.path + '#' + h.v)))
    throw error
  } finally {
    for (const socket of sockets) socket.close()
    if (child.exitCode === null) child.kill()
    srv.closeAllConnections?.()
    srv.close()
    fs.rmSync(tls.dir, { recursive: true, force: true })
  }
}

run().catch((e) => {
  console.error(e)
  process.exitCode = 1
})
