// DNS cifrato, rapporti di arresto e profili su WebView2 reale, con dati temporanei.
//   cargo build -p aegis-desktop --release --features qa --target-dir target/qa
//   node installer/features-e2e.cjs dns|crash|profiles [percorso dell'eseguibile]
const fs = require('node:fs')
const path = require('node:path')
const { spawn, spawnSync } = require('node:child_process')
const assert = require('node:assert/strict')
const { setTimeout: delay } = require('node:timers/promises')

const exe = path.resolve(process.argv[3] || 'target/qa/release/aegis-desktop.exe')
const root = path.resolve('target/features-e2e-' + process.argv[2] + '-' + process.pid)
const data = path.join(root, 'AegisBrowser')
const shots = path.resolve('target/ui-qa')
const children = []
const sockets = []

async function until(what, fn, timeout = 30000) {
  const end = Date.now() + timeout
  let last
  do {
    try {
      const result = await fn()
      if (result) return result
    } catch (e) {
      last = e
    }
    await delay(120)
  } while (Date.now() < end)
  throw Error('Tempo scaduto: ' + what + (last ? ' (' + last.message + ')' : ''))
}

async function connect(target) {
  const socket = new WebSocket(target.webSocketDebuggerUrl)
  await new Promise((ok, fail) => {
    socket.onopen = ok
    socket.onerror = fail
  })
  sockets.push(socket)
  let id = 0
  const pending = new Map()
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data)
    pending.get(message.id)?.(message)
    pending.delete(message.id)
  }
  const call = (method, params = {}) =>
    new Promise((ok, fail) => {
      const timer = setTimeout(() => fail(Error('Senza risposta: ' + method)), 10000)
      pending.set(++id, (message) => {
        clearTimeout(timer)
        if (message.error) fail(Error(message.error.message))
        else ok(message.result)
      })
      socket.send(JSON.stringify({ id, method, params }))
    })
  const run = async (expression) => {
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
  const shot = async (name) => {
    const { data } = await call('Page.captureScreenshot')
    fs.writeFileSync(path.join(shots, name + '.png'), Buffer.from(data, 'base64'))
  }
  return { id: target.id, call, run, shot }
}

const engine = (base) => path.join(base, 'WebProfile/EBWebView')

/// Avvia Aegis senza mostrarlo e collega la sua barra.
async function open(args = [], base = data) {
  const file = path.join(engine(base), 'DevToolsActivePort')
  const known = new Set((await targets(file).catch(() => [])).map((t) => t.id))
  const child = spawn(exe, args, {
    windowsHide: true,
    env: {
      ...process.env,
      LOCALAPPDATA: root,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=0',
    },
  })
  children.push(child)
  return { child, ...(await attach(file, known)) }
}
async function targets(file) {
  const port = parseInt(fs.readFileSync(file, 'utf8'))
  return (await fetch('http://127.0.0.1:' + port + '/json/list')).json()
}
async function attach(file, known = new Set()) {
  const ui = await until('barra di Aegis', async () => {
    const target = (await targets(file)).find(
      (t) => t.url === 'http://aegis.localhost/' && !known.has(t.id),
    )
    return target && connect(target)
  })
  await until('barra pronta', () =>
    ui.run("typeof features==='object' && !!document.querySelector('#dnsHelp').textContent"),
  )
  const page = async (url) => {
    await ui.run('go(' + JSON.stringify(url) + ')')
    return until('pagina ' + url, async () => {
      if (await ui.run('current().loading')) return
      const target = (await targets(file)).find(
        (t) => t.type === 'page' && t.url.startsWith(url),
      )
      return target && connect(target)
    })
  }
  return { ui, page, file }
}
async function exited(app) {
  await until('chiusura', () => app.child.exitCode !== null || app.child.signalCode, 15000)
  return app.child.exitCode
}
async function quit(app) {
  await app.ui.run("send('quit')").catch(() => {})
  return exited(app)
}
const choose = (ui, value) =>
  ui.run(`(() => {
    const field = document.querySelector('#dnsMode')
    field.value = ${JSON.stringify(value)}
    field.dispatchEvent(new Event('change'))
  })()`)
const help = (ui, text) =>
  until('stato DNS ' + text, async () =>
    (await ui.run("document.querySelector('#dnsHelp').textContent")).includes(text),
  )
const state = () =>
  JSON.parse(fs.readFileSync(path.join(engine(data), 'Local State'), 'utf8'))

async function dns() {
  let app = await open()
  await help(app.ui, 'Decide il motore')
  await app.ui.run("library('settings')")
  await choose(app.ui, 'custom')
  for (const bad of ['', 'http://dns.example/', 'https://a.example/ --no-sandbox']) {
    await app.ui.run(
      `document.querySelector('#dnsUrl').value=${JSON.stringify(bad)};document.querySelector('#dnsHelp').textContent='';document.querySelector('#dnsSave').click()`,
    )
    await help(app.ui, 'Indirizzo non valido')
  }
  await app.ui.run(
    "document.querySelector('#dnsUrl').value='https://doh.invalid/dns-query';document.querySelector('#dnsSave').click()",
  )
  await help(app.ui, 'Chiudi tutte le finestre')
  // Una finestra nuova deve aprirsi con le opzioni in uso, non con quelle salvate.
  await app.ui.run("send('compact','off')")
  const second = await open(['--window'])
  await help(second.ui, 'Chiudi tutte le finestre')
  console.log('Finestra aggiuntiva con opzioni cambiate OK')
  await quit(second)
  await quit(app)
  // Riavvio immediato: il motore precedente può essere ancora in chiusura.
  app = await open()
  await help(app.ui, 'Attivo')
  assert.deepEqual(state().dns_over_https, {
    mode: 'secure',
    templates: 'https://doh.invalid/dns-query',
  })
  assert.ok(state().os_crypt?.encrypted_key, 'La chiave dei cookie è rimasta')
  await app.ui.run("go('https://example.org/')")
  await until('errore DNS', async () =>
    (await targets(app.file)).some((t) => t.type === 'page' && t.title === 'example.org'),
  )
  await delay(1500)
  assert.ok(
    !(await targets(app.file)).some((t) => t.title === 'Example Domain'),
    'Con un server inesistente la pagina non deve aprirsi',
  )
  console.log('Server inesistente: nessun ritorno al DNS in chiaro')
  await app.ui.run("library('settings')")
  await choose(app.ui, 'cloudflare')
  await help(app.ui, 'Chiudi tutte le finestre')
  await quit(app)
  app = await open()
  await help(app.ui, 'Attivo')
  const page = await app.page('https://one.one.one.one/help')
  const report = await until(
    'pagina di prova Cloudflare',
    async () => {
      const text = await page.run('document.body.innerText')
      return /DNS over HTTPS \(DoH\)\s+(Yes|No)/.exec(text)
    },
    40000,
  )
  console.log('Cloudflare dice: ' + report[0].replace(/\s+/g, ' '))
  assert.equal(report[1], 'Yes')
  await app.ui.run("library('settings');document.querySelector('#dnsMode').scrollIntoView({block:'center'})")
  await choose(app.ui, 'off')
  await help(app.ui, 'Chiudi tutte le finestre')
  await app.ui.shot('features-dns')
  await quit(app)
  app = await open()
  await help(app.ui, 'DNS di Windows')
  assert.equal(state().dns_over_https.mode, 'off')
  await quit(app)
}

const crashes = () => {
  const dir = path.join(data, 'crash')
  return fs.existsSync(dir)
    ? fs.readdirSync(dir).filter((n) => n.endsWith('.txt')).sort()
    : []
}
const noticed = (ui) => ui.run("!document.querySelector('#notice').hidden")

async function crash() {
  let app = await open()
  assert.equal(await noticed(app.ui), false)
  await quit(app)
  assert.deepEqual(crashes(), [], 'Una chiusura normale non è un arresto')
  app = await open()
  app.ui.run("send('crashTest','prova e2e')").catch(() => {})
  assert.notEqual(await exited(app), 0)
  assert.equal(crashes().length, 1)
  const report = fs.readFileSync(path.join(data, 'crash', crashes()[0]), 'utf8')
  assert.match(report, /^AegisBrowser \d+\.\d+\.\d+\nOra \(UTC\): \d{4}-\d\d-\d\d \d\d:\d\d:\d\d/)
  assert.match(report, /Messaggio: Arresto di prova: prova e2e/)
  assert.match(report, /Posizione: .*commands\.rs:\d+/)
  console.log('Backtrace, prime righe:\n' + report.split('Backtrace:\n')[1].split('\n').slice(0, 8).join('\n'))
  app = await open()
  await until('avviso', () => noticed(app.ui))
  // Gli appunti del computer non si toccano: si controlla solo il testo copiato.
  await app.ui.run(`Object.defineProperty(navigator,'clipboard',{value:{writeText:async t=>{window.copied=t}}});
    [...document.querySelectorAll('#noticeActions button')].find(b=>b.textContent==='Copia rapporto').click()`)
  assert.equal(await until('copia', () => app.ui.run('window.copied')), report)
  const page = await app.page('https://example.org/')
  const box = await page.run('[innerWidth,innerHeight]')
  const bar = await app.ui.run('innerHeight-88-38')
  // Un pixel di scarto con le scale dello schermo non intere.
  const near = (value, wanted) => Math.abs(value - wanted) <= 1
  assert.ok(near(box[1], bar), 'La pagina sta sotto l’avviso: ' + box[1] + ' / ' + bar)
  const tops = await app.ui.run(
    "[...document.querySelectorAll('#notice button')].map(b=>b.getBoundingClientRect()).map(r=>r.top>=88&&r.bottom<=126)",
  )
  assert.deepEqual(tops, [true, true, true], 'I pulsanti stanno dentro l’avviso')
  await app.ui.shot('features-crash')
  await app.ui.run("document.querySelector('#noticeClose').click()")
  await until('pagina di nuovo intera', async () => near(await page.run('innerHeight'), bar + 38))
  // Arresto del processo della pagina.
  page.call('Page.crash').catch(() => {})
  await until('rapporto della pagina', () => crashes().some((n) => n.endsWith('-webview.txt')))
  assert.equal(await app.ui.run('typeof features'), 'object')
  const web = fs.readFileSync(path.join(data, 'crash', crashes().at(-1)), 'utf8')
  console.log(web.trim())
  assert.ok(!web.includes('example.org'), 'Niente indirizzi nel rapporto')
  await quit(app)
  app = await open()
  await until('avviso della pagina', () => noticed(app.ui))
  await quit(app)
  app = await open()
  assert.equal(await noticed(app.ui), false, 'L’avviso compare una volta sola')
  await quit(app)
  assert.equal(crashes().length, 2)
}

const profiles = async () => {
  const personal = await open()
  assert.equal(await personal.ui.run("document.querySelector('#profileChip').hidden"), true)
  await personal.ui.run(`library('settings');document.querySelector('#profileNew').click();
    document.querySelector('#profileName').value='Lavoro';document.querySelector('#profileColor').value='#d97706';
    document.querySelector('#profileForm').requestSubmit()`)
  await until('profilo creato', () =>
    personal.ui.run("!document.querySelector('#profileDialog').open && !document.querySelector('#profileChip').hidden"),
  )
  const first = await personal.page('https://example.org/')
  await first.run("document.cookie='chi=personale; max-age=99999; path=/; secure'")
  await personal.ui.run('favorite()')
  const base = path.join(data, 'Profiles/lavoro')
  const work = await open(['--profile=lavoro'], base)
  assert.match(await work.ui.run("document.querySelector('#profileChip').title"), /Lavoro/)
  const second = await work.page('https://example.org/')
  assert.equal(await second.run('document.cookie'), '')
  await second.run("document.cookie='chi=lavoro; max-age=99999; path=/; secure'")
  assert.equal(await first.run('document.cookie'), 'chi=personale')
  assert.equal(await work.ui.run('saved.length'), 0)
  assert.equal(await personal.ui.run('saved.length'), 1)
  console.log('Cookie e preferiti separati OK')
  // Un secondo avvio dello stesso profilo passa l'indirizzo alla finestra giusta.
  const again = spawn(exe, ['--profile=lavoro', 'https://example.com/'], {
    windowsHide: true,
    env: { ...process.env, LOCALAPPDATA: root },
  })
  children.push(again)
  await until('indirizzo inoltrato', () =>
    work.ui.run("pages.some(p=>tabUrl(p)==='https://example.com/')"),
  )
  assert.equal(await personal.ui.run('pages.some(p=>tabUrl(p)==="https://example.com/")'), false)
  await personal.ui.run("window.confirm=()=>true;library('settings')")
  const remove = () =>
    personal.ui.run("document.querySelector('#profileList [title=\"Elimina Lavoro\"]').click()")
  await remove()
  await until('rifiuto', () =>
    personal.ui.run("/Chiudi le finestre/.test(document.querySelector('#profileError').textContent)"),
  )
  assert.equal(await second.run('document.cookie'), 'chi=lavoro')
  await personal.ui.run("document.querySelector('#profileBox').scrollIntoView({block:'center'})")
  await personal.ui.shot('features-profiles')
  await quit(personal)
  // Resta aperto solo l'altro profilo: il setup deve comunque aspettare.
  const lock = path.join(data, 'Updates/windows.lock')
  const taken = spawnSync('powershell.exe', [
    '-NoProfile',
    '-Command',
    `try{[IO.File]::Open('${lock}','Open','ReadWrite','None').Close();'libero'}catch{'occupato'}`,
  ])
  assert.equal(String(taken.stdout).trim(), 'occupato')
  await quit(work)
  const last = await open()
  await last.ui.run("window.confirm=()=>true;library('settings')")
  // Il pulsante avvia un processo vero, con il profilo giusto.
  await last.ui.run("document.querySelector('[aria-label=\"Apri il profilo Lavoro\"]').click()")
  const back = await attach(path.join(engine(base), 'DevToolsActivePort'))
  assert.match(await back.ui.run("document.querySelector('#profileChip').title"), /Lavoro/)
  assert.equal(await (await back.page('https://example.org/')).run('document.cookie'), 'chi=lavoro')
  await back.ui.run("send('quit')").catch(() => {})
  await until('eliminazione', async () => {
    await last.ui.run("document.querySelector('#profileList [title=\"Elimina Lavoro\"]')?.click()")
    return !fs.existsSync(base)
  })
  assert.equal(await (await last.page('https://example.org/')).run('document.cookie'), 'chi=personale')
  assert.equal(await last.ui.run('saved.length'), 1)
  console.log('Eliminazione e profilo predefinito intatto OK')
  await quit(last)
}

const suites = { dns, crash, profiles }
;(async () => {
  const suite = suites[process.argv[2]]
  if (!suite) throw Error('Indica una prova: ' + Object.keys(suites).join(', '))
  fs.mkdirSync(root, { recursive: true })
  const start = Date.now()
  try {
    await suite()
    console.log(process.argv[2] + ' OK in ' + Math.round((Date.now() - start) / 1000) + ' s')
  } finally {
    sockets.forEach((s) => s.close())
    // Solo i processi avviati qui: i loro motori escono da soli.
    children.forEach((c) => c.exitCode === null && c.kill())
    await delay(3000)
    try {
      fs.rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 })
    } catch {
      console.error('Cartella temporanea rimasta: ' + root)
    }
  }
})().catch((e) => {
  console.error(e)
  process.exitCode = 1
})
