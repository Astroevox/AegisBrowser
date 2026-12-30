// Download a più connessioni nel WebView2 reale, con un server locale:
// uno che accetta Range (e vuole il cookie della pagina), uno che non lo accetta.
// Uso: node installer/parallel-e2e.cjs  (dopo cargo build -p aegis-desktop --features qa)
const fs = require('node:fs')
const https = require('node:https')
const os = require('node:os')
const { execFileSync } = require('node:child_process')
const path = require('node:path')
const { spawn } = require('node:child_process')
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
    if (reply.exceptionDetails)
      throw Error(reply.exceptionDetails.exception?.description)
    return reply.result?.value
  }
  return { evaluate, call, close: () => socket.close() }
}

// Contenuto prevedibile: ogni byte dipende dalla posizione.
function body(size, seed) {
  const data = Buffer.alloc(size)
  for (let i = 0; i < size; i++) data[i] = (i * seed + (i >> 12)) & 255
  return data
}
const FILES = {
  '/range.bin': { data: body(12 * 1024 * 1024 + 4321, 31), ranges: true },
  '/slow.bin': { data: body(48 * 1024 * 1024, 7), ranges: true, slow: true },
  '/plain.bin': { data: body(5 * 1024 * 1024 + 99, 13), ranges: false },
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
  execFileSync(openssl, [
    'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1',
    '-keyout', key, '-out', cert, '-subj', '/CN=127.0.0.1',
    '-addext', 'subjectAltName=IP:127.0.0.1',
    '-addext', 'basicConstraints=critical,CA:FALSE',
  ], { stdio: 'ignore' })
  return { dir, key: fs.readFileSync(key), cert: fs.readFileSync(cert), file: cert }
}

function server(tls) {
  const stats = { open: 0, peak: 0, parts: [], noCookie: 0, full: [] }
  const srv = https.createServer({ key: tls.key, cert: tls.cert }, (req, res) => {
    const url = new URL(req.url, 'http://x')
    if (url.pathname === '/page') {
      res.setHeader('Set-Cookie', 'aegis=ok; Path=/; HttpOnly; SameSite=Lax')
      res.setHeader('Content-Type', 'text/html; charset=utf-8')
      return res.end('<!doctype html><title>Prova download</title><h1>Download</h1>')
    }
    const file = FILES[url.pathname]
    if (!file) return res.writeHead(404).end()
    if (!/(^|;\s*)aegis=ok(;|$)/.test(req.headers.cookie || '')) {
      stats.noCookie++
      return res.writeHead(403).end('cookie mancante')
    }
    const name = url.pathname.slice(1)
    const range = file.ranges && /^bytes=(\d+)-(\d*)$/.exec(req.headers.range || '')
    let start = 0,
      end = file.data.length - 1
    const head = {
      'Content-Type': 'application/octet-stream',
      'Content-Disposition': 'attachment; filename="' + name + '"',
    }
    if (file.ranges) {
      head['Accept-Ranges'] = 'bytes'
      head.ETag = '"' + name + '-v1"'
    }
    if (range) {
      start = +range[1]
      end = range[2] ? Math.min(+range[2], end) : end
      head['Content-Range'] = `bytes ${start}-${end}/${file.data.length}`
      if (!(start === 0 && end === 0)) stats.parts.push([name, start, end])
      res.writeHead(206, { ...head, 'Content-Length': end - start + 1 })
    } else {
      stats.full.push(name)
      res.writeHead(200, { ...head, 'Content-Length': file.data.length })
    }
    stats.open++
    stats.peak = Math.max(stats.peak, stats.open)
    let done = false
    const close = () => {
      if (!done) (done = true), stats.open--
    }
    res.on('close', close)
    // A blocchi con pause: le connessioni restano aperte insieme.
    let at = start
    const step = file.slow ? 16 * 1024 : 256 * 1024
    const pump = () => {
      if (res.destroyed) return
      if (at > end) return res.end()
      const next = Math.min(at + step, end + 1)
      res.write(file.data.subarray(at, next))
      at = next
      setTimeout(pump, file.slow ? 20 : 4)
    }
    pump()
  })
  return new Promise((ok) =>
    srv.listen(0, '127.0.0.1', () => ok({ srv, stats, port: srv.address().port })),
  )
}

async function run() {
  const started = Date.now()
  const tls = certificate()
  const { srv, stats, port } = await server(tls)
  const base = 'https://127.0.0.1:' + port
  const child = spawn(
    path.resolve('target/debug/aegis-desktop.exe'),
    ['--check-shell', '--site=example.org'],
    {
      windowsHide: true,
      env: {
        ...process.env,
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
          '--remote-debugging-port=0 --ignore-certificate-errors',
        AEGIS_QA_CA: tls.file,
      },
    },
  )
  const sockets = []
  try {
    const folder = await until(() =>
      fs
        .readdirSync(process.env.TEMP)
        .find(
          (n) =>
            n.startsWith('AegisQA-' + child.pid + '-') &&
            +n.split('-').at(-1) >= started,
        ),
    )
    const profile = path.join(process.env.TEMP, folder)
    const port2 = await until(() => {
      try {
        return parseInt(
          fs.readFileSync(path.join(profile, 'EBWebView/DevToolsActivePort'), 'utf8'),
        )
      } catch {}
    })
    const target = async (find) => {
      const tab = await until(async () =>
        (await (await fetch('http://127.0.0.1:' + port2 + '/json/list')).json()).find(find),
      )
      const client = await connect(tab)
      sockets.push(client)
      return client
    }
    const ui = await target((t) => t.url === 'http://aegis.localhost/')
    await until(() => ui.evaluate('!!window.mediaQA'))
    assert.equal(await ui.evaluate("document.getElementById('downloadConnections').value"), '8')

    // Ogni download parte da una pagina appena aperta: niente avviso dei download multipli.
    // La pagina imposta un cookie HttpOnly, come dopo un accesso, e il file lo richiede.
    let visit = 0
    async function download(file) {
      const here = base + '/page?v=' + ++visit
      await ui.evaluate(`go('${here}')`)
      await until(() => ui.evaluate(`current().url === '${here}' && !current().loading`))
      const page = await target((t) => t.url === here)
      await page.evaluate(`(() => {
        const a = document.createElement('a')
        a.href = '${file}'
        document.body.append(a)
        a.click()
        return true
      })()`)
      page.close()
    }
    const finished = (name) =>
      until(
        () =>
          ui.evaluate(
            `downloads.find(d => d.name === '${name}' && d.state !== 'running')`,
          ),
        60000,
      )

    // 1. Server con Range: 8 connessioni, stessi byte, cookie HttpOnly inoltrato.
    await download('/range.bin')
    const seen = await until(() =>
      ui.evaluate("downloads.find(d => d.name === 'range.bin' && d.connections > 1)"),
    )
    assert.equal(seen.connections, 8)
    const range = await finished('range.bin')
    assert.equal(range.state, 'done')
    assert.equal(range.connections, 8)
    assert.equal(path.resolve(range.path), path.join(profile, 'range.bin'))
    assert.ok(fs.readFileSync(range.path).equals(FILES['/range.bin'].data), 'byte diversi')
    assert.ok(stats.peak >= 4, 'connessioni insieme: ' + stats.peak)
    const rangeParts = stats.parts.filter((p) => p[0] === 'range.bin')
    assert.ok(rangeParts.length >= 8, 'parti: ' + rangeParts.length)
    assert.equal(stats.noCookie, 0)
    assert.equal(fs.existsSync(range.path + '.aegis-part'), false)
    const zone = fs.readFileSync(range.path + ':Zone.Identifier', 'utf8')
    assert.match(zone, /ZoneId=3/)
    console.log(
      `Con Range: 8 connessioni (${stats.peak} insieme, ${rangeParts.length} parti), file identico, cookie e Zone.Identifier OK`,
    )

    // 2. Server senza Range: scarica il motore, una connessione, stessi byte.
    stats.peak = 0
    await download('/plain.bin')
    const plain = await finished('plain.bin')
    assert.equal(plain.state, 'done')
    assert.equal(plain.connections, 1)
    assert.ok(fs.readFileSync(plain.path).equals(FILES['/plain.bin'].data), 'byte diversi')
    assert.equal(stats.parts.filter((p) => p[0] === 'plain.bin').length, 0)
    console.log('Senza Range: download singolo del motore, file identico OK')

    // 3. Impostazioni: 2 connessioni, salvate e rilette dal programma.
    await ui.evaluate(`(() => {
      const s = document.getElementById('downloadConnections')
      s.value = '2'
      s.dispatchEvent(new Event('change'))
    })()`)
    await until(() =>
      ui.evaluate("document.getElementById('connectionsHelp').textContent.includes('2 pezzi')"),
    )
    // Una scelta non valida fa rileggere quella salvata.
    await ui.evaluate(`document.getElementById('downloadConnections').value = '8'
      send('downloadConnections', '7')`)
    await until(() =>
      ui.evaluate(
        "document.getElementById('downloadConnections').value === '2' && document.getElementById('connectionsHelp').textContent.includes('non salvata')",
      ),
    )
    const before = stats.parts.length
    await download('/range.bin')
    const second = await finished('range (1).bin')
    assert.equal(second.state, 'done')
    assert.equal(second.connections, 2)
    assert.ok(fs.readFileSync(second.path).equals(FILES['/range.bin'].data))
    assert.ok(stats.parts.length - before >= 2)
    console.log('Impostazione a 2 connessioni salvata e usata, nome «range (1).bin» OK')

    // 4. Annullamento durante un download a più connessioni.
    await ui.evaluate(`(() => {
      const s = document.getElementById('downloadConnections')
      s.value = '8'
      s.dispatchEvent(new Event('change'))
    })()`)
    await until(() =>
      ui.evaluate("document.getElementById('connectionsHelp').textContent.includes('8 pezzi')"),
    )
    await download('/slow.bin')
    const running = await until(() =>
      ui.evaluate(
        "downloads.find(d => d.name === 'slow.bin' && d.state === 'running' && d.received > 0 && d.connections === 8)",
      ),
    )
    await ui.evaluate(`send('downloadCancel', '${running.key}')`)
    const stopped = await finished('slow.bin')
    assert.equal(stopped.state, 'cancelled')
    await until(() => stats.open === 0, 10000)
    assert.equal(fs.existsSync(path.join(profile, 'slow.bin')), false)
    assert.equal(fs.existsSync(path.join(profile, 'slow.bin.aegis-part')), false)
    console.log('Annullamento a più connessioni: connessioni chiuse, nessun file rimasto OK')
  } catch (error) {
    // Stato utile per capire dove si è fermato.
    const ui = sockets[0]
    console.error('download:', JSON.stringify(await ui?.evaluate('downloads').catch(() => null)))
    console.error('server:', JSON.stringify({ ...stats, parts: stats.parts.length }))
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
