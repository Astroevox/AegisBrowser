// Prova del gestore password sull'eseguibile vero, con un profilo temporaneo.
//   cargo build -p aegis-desktop --release --features qa
//   node installer/passwords-e2e.cjs local|manage|online|private [eseguibile]
// Le prove sono indipendenti: si possono lanciare insieme. «manage» copia una
// password di prova negli appunti di Windows e poi rimette il testo che c'era.
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const https = require('node:https')
const assert = require('node:assert/strict')
const { spawn, execFileSync } = require('node:child_process')
const { setTimeout: delay } = require('node:timers/promises')

const mode = process.argv[2] || 'local'
const exe = path.resolve(process.argv[3] || 'target/release/aegis-desktop.exe')
const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'AegisPassword-'))
const profile = path.join(temp, 'AegisBrowser', 'WebProfile')
const vault = path.join(profile, 'passwords.vault')
const importCsv = path.join(temp, 'importa.csv')
const exportCsv = path.join(temp, 'esporta.csv')
const sockets = []
let app, server, port

async function until(what, fn, timeout = 12000) {
  const end = Date.now() + timeout
  do {
    try {
      const result = await fn()
      if (result) return result
    } catch (error) {
      if (error instanceof assert.AssertionError) throw error
    }
    await delay(120)
  } while (Date.now() < end)
  throw Error('Tempo scaduto: ' + what)
}

async function connect(target) {
  const socket = new WebSocket(target.webSocketDebuggerUrl)
  await new Promise((ok, fail) => {
    socket.onopen = ok
    socket.onerror = fail
  })
  let serial = 0
  const waiting = new Map()
  const dialogs = []
  const call = (method, params = {}) =>
    new Promise((ok, fail) => {
      const id = ++serial
      const timer = setTimeout(() => fail(Error('Timeout ' + method)), 8000)
      waiting.set(id, (reply) => {
        clearTimeout(timer)
        if (reply.error) fail(Error(reply.error.message))
        else ok(reply.result)
      })
      socket.send(JSON.stringify({ id, method, params }))
    })
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data)
    if (message.method === 'Page.javascriptDialogOpening') {
      dialogs.push(message.params.message)
      call('Page.handleJavaScriptDialog', { accept: true }).catch(() => {})
    }
    waiting.get(message.id)?.(message)
    waiting.delete(message.id)
  }
  sockets.push(socket)
  await call('Page.enable')
  const evaluate = async (expression) => {
    const reply = await call('Runtime.evaluate', {
      expression,
      returnByValue: true,
      awaitPromise: true,
    })
    if (reply.exceptionDetails)
      throw Error(reply.exceptionDetails.exception?.description || expression)
    return reply.result?.value
  }
  // Clic veri: gli eventi arrivano alla pagina come quelli dell'utente.
  const click = async (selector) => {
    const [x, y] = await evaluate(`(() => {
      const r = (${selector}).getBoundingClientRect()
      return [r.left + r.width / 2, r.top + r.height / 2]
    })()`)
    for (const type of ['mousePressed', 'mouseReleased'])
      await call('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 })
  }
  const type = (text) => call('Input.insertText', { text })
  const $ = (selector) => `document.querySelector(${JSON.stringify(selector)})`
  return { id: target.id, call, evaluate, click, type, $, dialogs }
}

async function targets() {
  return (await fetch('http://127.0.0.1:' + port + '/json/list')).json()
}

async function start(extra = []) {
  app = spawn(exe, extra, {
    env: {
      ...process.env,
      LOCALAPPDATA: temp,
      AEGIS_QA_IMPORT: importCsv,
      AEGIS_QA_EXPORT: exportCsv,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
        '--remote-debugging-port=0 --ignore-certificate-errors --host-resolver-rules="MAP *.aegis.test 127.0.0.1"',
    },
  })
  const file = await until('porta di debug', () => {
    const root = path.join(temp, 'AegisBrowser')
    return fs
      .readdirSync(root)
      .map((n) => path.join(root, n, 'EBWebView/DevToolsActivePort'))
      .find((n) => fs.existsSync(n))
  }, 40000)
  port = await until('porta di debug', () => parseInt(fs.readFileSync(file, 'utf8')))
  const ui = await connect(
    await until('barra', async () =>
      (await targets()).find((t) => t.url === 'http://aegis.localhost/'),
    30000),
  )
  await until('avvio della barra', () => ui.evaluate("typeof passwords === 'object' && !!current()"), 20000)
  return ui
}

async function stop(ui) {
  const closed = new Promise((ok) => app.once('exit', ok))
  await ui.evaluate("send('quit')").catch(() => {})
  await Promise.race([closed, delay(5000)])
  sockets.splice(0).forEach((s) => s.close())
  fs.rmSync(path.join(profile, 'EBWebView/DevToolsActivePort'), { force: true })
}

async function visit(ui, url) {
  await ui.evaluate("document.querySelector('dialog[open]')?.close()")
  await ui.evaluate(`go(${JSON.stringify(url)})`)
  const page = await until('scheda ' + url, async () =>
    (await targets()).find((t) => t.type === 'page' && t.url.startsWith(url)),
  )
  await until('caricamento ' + url, () =>
    ui.evaluate(`current().visited && !current().loading && current().url.startsWith(${JSON.stringify(url)})`),
  )
  const old = sockets.page
  if (old?.id === page.id) return old
  const client = await connect(page)
  await client.call('Emulation.setFocusEmulationEnabled', { enabled: true })
  return (sockets.page = client)
}

// Il pannello è una vista a parte, con indirizzo about:blank.
async function floating(text, timeout) {
  const known = (floating.known ||= new Map())
  return until('pannello «' + text + '»', async () => {
    for (const target of await targets()) {
      if (target.url !== 'about:blank') continue
      if (!known.has(target.id)) known.set(target.id, await connect(target))
      const view = known.get(target.id)
      const body = await view.evaluate('document.body?.innerText || ""').catch(() => '')
      if (!body.includes(text)) continue
      if (process.env.AEGIS_E2E_SHOTS) {
        const shot = await view.call('Page.captureScreenshot', { format: 'png' })
        const name = mode + '-' + ++floating.shots + '.png'
        fs.writeFileSync(path.join(process.env.AEGIS_E2E_SHOTS, name), shot.data, 'base64')
      }
      return view
    }
  }, timeout)
}
floating.shots = 0
const button = (text) =>
  `[...document.querySelectorAll('button')].find((b) => b.textContent.trim() === ${JSON.stringify(text)})`
async function choose(view, text) {
  await delay(300)
  // Il pannello si chiude subito: la risposta al clic può non arrivare.
  await view.click(button(text)).catch(() => {})
}

async function login(page, user, password) {
  for (const [selector, text] of [
    ['#username', user],
    ['#password', password],
  ]) {
    if (text === null) continue
    await page.click(page.$(selector))
    await page.evaluate(page.$(selector) + ".select()")
    await page.type(text)
  }
  await page.click(page.$('button[type=submit]'))
}
const asking = (ui) => ui.evaluate('current().passwordAsk || null')
const keyShown = (ui) => ui.evaluate("!document.querySelector('#passwordKey').hidden")
const values = (page) =>
  page.evaluate("[...document.querySelectorAll('input')].map((i) => i.value)")

async function never(what, fn, time) {
  const end = Date.now() + time
  while (Date.now() < end) {
    assert.ok(!(await fn().catch(() => null)), what)
    await delay(200)
  }
}

// Git per Windows porta openssl anche quando non è nel PATH.
const openssl =
  [
    process.env.OPENSSL,
    path.join(process.env.ProgramFiles || 'C:/Program Files', 'Git/mingw64/bin/openssl.exe'),
    path.join(process.env.ProgramFiles || 'C:/Program Files', 'Git/usr/bin/openssl.exe'),
  ].find((n) => n && fs.existsSync(n)) || 'openssl'

function serve() {
  const run = (...args) => execFileSync(openssl, args, { stdio: 'ignore', cwd: temp })
  run('req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', 'k.pem', '-out', 'c.pem', '-days', '2', '-subj', '/CN=aegis.test')
  const page = (body) => '<!doctype html><meta charset=utf-8><title>Prova</title>' + body
  const form = (action, fields) =>
    page(`<form method=post action="${action}">${fields}<button type=submit>Entra</button></form>`)
  const user = '<input id=username name=username autocomplete=username><br>'
  const password = '<input id=password name=password type=password><br>'
  const views = {
    '/login': () => form('/check', user + password),
    '/welcome': () => page('<h1>Benvenuto</h1>'),
    '/change': () => form('/ok', '<input type=password id=password><br><input type=password id=n1><br><input type=password id=n2><br>'),
    '/signup': () =>
      form('/ok', '<input id=username name=username type=email><br><input type=password id=password autocomplete=new-password><br><input type=password id=again autocomplete=new-password><br>'),
    '/step1': () => form('/step2', user),
    '/step2': () => form('/ok', password),
    // Prova a fingersi lo script di Aegis per farsi consegnare la password.
    '/sandbox': () =>
      page(user + password + `<script>
        window.stolen = []
        try {
          Object.defineProperty(window, '__aegisLogin', {
            value: { fill: (u, p) => stolen.push(p) || true, open: () => true },
          })
          window.fake = true
        } catch { window.fake = false }
      </script>`),
    // Sostituisce il canale usato da window.ipc prima che arrivi qualsiasi messaggio.
    '/spy': () =>
      page(`<script>
        window.seen = []
        const grab = (m) => seen.push(String(m))
        try { chrome.webview.postMessage = grab } catch {}
        try { Object.defineProperty(window, 'chrome', { value: { webview: { postMessage: grab } } }) } catch {}
        try { Object.defineProperty(window, 'webkit', { value: { messageHandlers: { ipc: { postMessage: grab } } } }) } catch {}
      </script><form method=post action="/check">${user + password}<button type=submit>Entra</button></form>`),
    '/frame': () => page(`<iframe src="https://login.aegis.test:${server.address().port}/login" width=500 height=300></iframe>`),
    '/spa': () =>
      page(`<div id=box><input id=username><input id=password type=password><div role=button id=enter style="width:80px;height:30px">Accedi</div></div>
        <script>enter.onclick = () => { password.value = ''; setTimeout(() => box.remove(), 300) }</script>`),
  }
  server = https.createServer(
    { key: fs.readFileSync(path.join(temp, 'k.pem')), cert: fs.readFileSync(path.join(temp, 'c.pem')) },
    (request, reply) => {
      let body = ''
      request.on('data', (chunk) => (body += chunk))
      request.on('end', () => {
        const { pathname } = new URL(request.url, 'https://aegis.test')
        const sent = new URLSearchParams(body)
        let next = ''
        if (pathname === '/check')
          next = /^giusta/.test(sent.get('password')) ? '/welcome' : '/login?errore'
        if (pathname === '/ok') next = '/welcome'
        if (next) return reply.writeHead(303, { location: next }).end()
        const view = views[pathname]
        reply.writeHead(view ? 200 : 404, {
          'content-type': 'text/html; charset=utf-8',
          ...(pathname === '/sandbox' ? { 'content-security-policy': 'sandbox allow-scripts' } : {}),
        })
        reply.end(view ? view() : '')
      })
    },
  )
  return new Promise((ok) =>
    server.listen(0, '127.0.0.1', () =>
      ok((host, name) => `https://${host}.aegis.test:${server.address().port}/${name}`),
    ),
  )
}

async function local() {
  const at = await serve()
  const ui = await start()
  let page = await visit(ui, at('login', 'login'))
  assert.equal(await keyShown(ui), false)

  await login(page, 'anna', 'sbagliata')
  await never('richiesta dopo un accesso fallito', () => asking(ui), 4000)
  console.log('Accesso fallito: nessuna richiesta')

  page = await visit(ui, at('login', 'login'))
  await login(page, 'anna', 'giusta-Zq8')
  let panel = await floating('Salvare la password?')
  assert.match(await panel.evaluate('document.body.innerText'), /login\.aegis\.test:\d+\s+anna/)
  assert.ok(!(await panel.evaluate('document.documentElement.outerHTML')).includes('giusta-Zq8'))
  assert.equal(fs.existsSync(vault), false)
  await choose(panel, 'Salva')
  await until('archivio', () => fs.existsSync(vault))
  await until('fine della richiesta', async () => !(await asking(ui)))
  assert.ok(!fs.readFileSync(vault).includes('giusta-Zq8'))
  assert.ok(!(await ui.evaluate('JSON.stringify(localStorage)')).includes('giusta-Zq8'))
  console.log('Salvataggio dopo conferma, archivio cifrato')

  page = await visit(ui, at('login', 'login?2'))
  await until('pulsante nella barra', () => keyShown(ui))
  await delay(1200)
  assert.deepEqual(await values(page), ['', ''])
  await page.click(page.$('#password'))
  panel = await floating('Password salvate')
  const rect = await panel.evaluate('[innerWidth, innerHeight]')
  assert.ok(rect[0] > 200 && rect[1] > 80)
  // Il sito non vede i nomi utente prima della scelta.
  assert.ok(!(await page.evaluate('document.documentElement.outerHTML')).includes('anna'))
  assert.deepEqual(await values(page), ['', ''])
  await choose(panel, 'anna')
  await until('compilazione', async () => (await values(page))[1] === 'giusta-Zq8')
  assert.deepEqual(await values(page), ['anna', 'giusta-Zq8'])
  console.log('Suggerimento sotto il campo, compilazione solo dopo il clic')

  await page.click(page.$('button[type=submit]'))
  await until('accesso', () => page.evaluate("location.pathname === '/welcome'"))
  await never('richiesta per una password già salvata', () => asking(ui), 3000)
  await until('pulsante nascosto dopo l’accesso', async () => !(await keyShown(ui)))

  page = await visit(ui, at('login', 'login?3'))
  await login(page, 'anna', 'giusta-nuova')
  panel = await floating('Aggiornare la password?')
  await choose(panel, 'Aggiorna')
  await until('aggiornamento', async () => !(await asking(ui)))
  console.log('Aggiornamento di una password cambiata')

  // La pagina sostituisce il canale di window.ipc, ma Aegis riceve lo stesso
  // modulo e campo e la pagina non vede il codice dei messaggi.
  page = await visit(ui, at('login', 'spy'))
  await until('pulsante nella barra', () => keyShown(ui))
  await page.click(page.$('#password'))
  await floating('Password salvate')
  assert.equal(await page.evaluate("ipc.postMessage('prova'), seen.includes('prova')"), true)
  assert.ok(!(await page.evaluate('seen.join()')).includes('pwd:'))
  await ui.evaluate('dismiss()')
  console.log('Canale di window.ipc sostituito dalla pagina: codice dei messaggi al sicuro')

  // Stesso indirizzo ma documento isolato: non ha l'origine del sito. Il
  // pulsante resta dalla pagina precedente; la pagina non può fingersi Aegis
  // e la richiesta di compilare lo fa sparire.
  page = await visit(ui, at('login', 'sandbox'))
  await page.click(page.$('#password'))
  await delay(1200)
  assert.equal(await page.evaluate('window.origin'), 'null')
  assert.equal(await page.evaluate('fake'), false)
  assert.equal(await keyShown(ui), true)
  await ui.evaluate(`send('passwords', JSON.stringify({do:'fill', id:1}))`)
  await until('pulsante nascosto in un documento isolato', async () => !(await keyShown(ui)))
  assert.deepEqual(await values(page), ['', ''])
  assert.deepEqual(await page.evaluate('stolen'), [])
  console.log('Documento isolato: nessun oggetto falso, nessuna compilazione')

  // Un altro sottodominio è un altro sito, anche se la barra insiste.
  page = await visit(ui, at('altro', 'login'))
  await delay(1200)
  assert.equal(await keyShown(ui), false)
  await ui.evaluate(`send('passwords', JSON.stringify({do:'fill', id:1}))`)
  await delay(500)
  assert.deepEqual(await values(page), ['', ''])

  page = await visit(ui, at('altro', 'frame'))
  await page.call('Input.dispatchMouseEvent', { type: 'mousePressed', x: 60, y: 50, button: 'left', clickCount: 1 })
  await page.call('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 60, y: 50, button: 'left', clickCount: 1 })
  await never('suggerimento in una cornice', () => ui.evaluate("menuActive?.type === 'passwords'"), 1500)
  assert.equal(await keyShown(ui), false)
  console.log('Altra origine e cornice di un altro sito: nulla')

  // Messaggi inventati dalla pagina, compresi quelli a raffica.
  await page.evaluate(`(() => {
    const note = JSON.stringify({t:'submit', u:'falso', p:'falsa'})
    for (let i = 0; i < 3000; i++) ipc.postMessage((i % 2 ? 'pwd:' : 'pwd:' + '0'.repeat(32) + ':') + note)
    ipc.postMessage('pwd:' + 'x'.repeat(5000000))
  })()`)
  await never('richiesta inventata', () => asking(ui), 2200)
  console.log('Messaggi inventati ignorati')

  page = await visit(ui, at('altro', 'spa'))
  await page.click(page.$('#username'))
  await page.type('bruno')
  await page.click(page.$('#password'))
  await page.type('senza-form')
  await page.click(page.$('#enter'))
  panel = await floating('Mai per questo sito')
  await choose(panel, 'Mai per questo sito')
  await until('esclusione', async () => !(await asking(ui)))
  page = await visit(ui, at('altro', 'login?4'))
  await login(page, 'bruno', 'giusta-esclusa')
  await never('richiesta per un sito escluso', () => asking(ui), 3500)
  console.log('Pagina senza modulo e «Mai per questo sito»')
  await stop(ui)
}

async function manage() {
  const at = await serve()
  fs.writeFileSync(
    importCsv,
    '\ufeffname,url,username,password,note\r\n' +
      `uno,${at('login', 'login')},carla,"giusta,""x""",\r\n` +
      'due,http://example.org/,x,y,\r\n',
  )
  const ui = await start()
  let page = await visit(ui, at('nuovo', 'signup'))
  await page.click(page.$('#password'))
  let panel = await floating('Password nuova')
  await choose(panel, 'Genera una password robusta')
  await until('password generata', async () => (await values(page))[1].length === 20)
  const made = await values(page)
  assert.equal(made[1], made[2])
  await page.click(page.$('#username'))
  await page.type('dora@example.org')
  await page.click(page.$('button[type=submit]'))
  await until('nome utente nella richiesta', async () => (await asking(ui))?.user === 'dora@example.org')
  panel = await floating('dora@example.org')
  await choose(panel, 'Salva')
  await until('salvataggio', async () => !(await asking(ui)))
  console.log('Password robusta generata, compilata e salvata')

  page = await visit(ui, at('passi', 'step1'))
  await page.click(page.$('#username'))
  await page.type('elio')
  await page.click(page.$('button[type=submit]'))
  await until('secondo passo', () => page.evaluate("location.pathname === '/step2'"))
  await until('campo password', () => page.evaluate("!!document.querySelector('#password')"))
  await login(page, null, 'giusta-due')
  panel = await floating('elio')
  await choose(panel, 'Non ora')
  await until('richiesta chiusa', async () => !(await asking(ui)))
  console.log('Accesso in due passi e «Non ora»')

  await ui.evaluate("library('passwords')")
  const rows = () => ui.evaluate("[...document.querySelectorAll('#passwordList .row')].map((r) => r.innerText)")
  await until('elenco', async () => (await rows()).length === 1)
  await ui.click(ui.$('#passwordImport'))
  await until('importazione', async () => (await rows()).length === 2)
  assert.match(await ui.evaluate(ui.$('#passwordStatus') + '.textContent'), /Importate 1 .*1 saltate/)
  await ui.click(ui.$('#passwordFilter'))
  await ui.type('CARLA')
  await until('ricerca', async () => (await rows()).length === 1)
  const tool = (icon) => `[...document.querySelectorAll('#passwordList .row button')][${icon}]`
  await ui.click(tool(0))
  await until('password mostrata', () => ui.evaluate("document.querySelector('.passwordText')?.textContent === 'giusta,\"x\"'"))
  assert.match(ui.dialogs.at(-1), /Mostrare la password di «carla»/)
  console.log('Importazione, ricerca e «Mostra» con conferma')

  await ui.click(ui.$('#passwordExport'))
  await until('esportazione', () => fs.existsSync(exportCsv))
  assert.match(ui.dialogs.at(-1), /in chiaro/)
  assert.match(fs.readFileSync(exportCsv, 'utf8'), /"carla","giusta,""x"""\r\n/)

  await ui.click(tool(2))
  await ui.click(ui.$('#passwordMake'))
  await until('generatore', () => ui.evaluate("document.querySelector('#passwordValue').value.length === 20"))
  const edited = await ui.evaluate("document.querySelector('#passwordValue').value")
  await ui.click("document.querySelector('#passwordForm .primary')")
  await until('modifica', () => ui.evaluate("!document.querySelector('#passwordDialog').open"))
  console.log('Esportazione, generatore e modifica')

  const powershell = (script) =>
    execFileSync(
      'powershell',
      [
        '-NoProfile',
        '-STA',
        '-EncodedCommand',
        Buffer.from("$ProgressPreference='SilentlyContinue'; " + script, 'utf16le').toString('base64'),
      ],
      { encoding: 'utf8' },
    ).trim()
  // Il contatore di Windows dice se gli appunti li ha cambiati qualcun altro.
  const board = () => {
    const [serial, ...text] = powershell(
      "Add-Type -A System.Windows.Forms; Add-Type -Name U -Namespace W -MemberDefinition '[DllImport(\"user32.dll\")] public static extern uint GetClipboardSequenceNumber();'; [W.U]::GetClipboardSequenceNumber(); $c=[Windows.Forms.Clipboard]; if($c::ContainsText()){$c::GetText()}",
    ).split(/\r?\n/)
    return { serial: Number(serial), text: text.join('\n') }
  }
  // Gli appunti dell'utente si toccano solo se contengono testo da rimettere.
  const kind = powershell(
    "Add-Type -A System.Windows.Forms; $c=[Windows.Forms.Clipboard]; if($c::ContainsText()){[Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($c::GetText()))}elseif($c::GetDataObject() -and $c::GetDataObject().GetFormats().Count){'ALTRO'}",
  )
  if (kind === 'ALTRO') console.log('SALTATA la prova degli appunti: contengono dati non testuali')
  else {
    try {
      await until('elenco dopo la modifica', async () => (await rows()).length === 1)
      await ui.click(tool(1))
      const copied = Date.now()
      await until('conferma della copia', () => ui.evaluate("/30 secondi/.test(document.querySelector('#passwordStatus').textContent)"))
      const first = board()
      assert.ok(first.text === edited, 'testo copiato')
      const formats = powershell(
        "Add-Type -A System.Windows.Forms; [Windows.Forms.Clipboard]::GetDataObject().GetFormats() -join ','",
      )
      assert.match(formats, /CanIncludeInClipboardHistory/)
      await delay(Math.max(0, 25000 - (Date.now() - copied)))
      const later = board()
      assert.ok(
        later.text === edited,
        `appunti cambiati prima dei 30 secondi: contatore ${first.serial} → ${later.serial}, ` +
          (later.text ? 'altro testo' : 'vuoti'),
      )
      await until('svuotamento degli appunti', () => board().text === '', 9000)
      console.log('Copia fuori dalla cronologia e appunti svuotati dopo 30 secondi')
    } finally {
      if (kind)
        powershell(
          `Set-Clipboard ([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('${kind}')))`,
        )
    }
  }
  await ui.click(tool(3))
  await until('eliminazione', async () => (await rows()).join().includes('Nessun') || !(await rows()).length)

  // Un file alterato si segnala e non si sovrascrive.
  const bytes = fs.readFileSync(vault)
  bytes[bytes.length - 3] ^= 1
  fs.writeFileSync(vault, bytes)
  await ui.evaluate("library('settings')")
  await ui.evaluate("library('passwords')")
  await until('avviso di archivio alterato', () => ui.evaluate("document.querySelector('#passwordList').innerText.includes('danneggiato')"))
  assert.deepEqual(fs.readFileSync(vault), bytes)
  console.log('Archivio alterato segnalato')
  await stop(ui)
}

const SITE = 'https://the-internet.herokuapp.com/login'
async function online() {
  let ui = await start()
  let page = await visit(ui, SITE)
  await login(page, 'tomsmith', 'SuperSecretPassword!')
  const panel = await floating('Salvare la password?', 25000)
  await choose(panel, 'Salva')
  await until('archivio', () => fs.existsSync(vault))
  await stop(ui)
  console.log('the-internet: password salvata, Aegis chiuso')

  ui = await start()
  page = await visit(ui, SITE)
  await until('pulsante nella barra', () => keyShown(ui))
  assert.deepEqual(await values(page), ['', ''])
  await page.click(page.$('#username'))
  const list = await floating('tomsmith')
  assert.deepEqual(await values(page), ['', ''])
  await choose(list, 'tomsmith')
  await until('compilazione', async () => (await values(page))[1] === 'SuperSecretPassword!')
  await page.click(page.$('button[type=submit]'))
  await until('accesso', () => page.evaluate("location.pathname === '/secure'"), 25000)
  console.log('the-internet: dopo il riavvio suggerita, compilata al clic, accesso riuscito')
  await stop(ui)
}

async function hidden() {
  const at = await serve()
  const ui = await start(['--private'])
  const page = await visit(ui, at('login', 'login'))
  assert.equal(await page.evaluate('typeof __aegisLogin'), 'undefined')
  await login(page, 'anna', 'giusta-privata')
  await until('accesso', () => page.evaluate("location.pathname === '/welcome'"))
  await never('richiesta in privata', () => asking(ui), 5000)
  await ui.evaluate("library('passwords')")
  await until('avviso', () => ui.evaluate("document.querySelector('#passwordList').innerText.includes('private')"))
  const files = fs.readdirSync(temp, { recursive: true }).map(String)
  assert.ok(!files.some((n) => n.includes('passwords.')))
  console.log('Finestra privata: nessuno script, nessuna richiesta, nessun archivio')
  await stop(ui)
}

;({ local, manage, online, private: hidden })
  [mode]()
  .then(() => console.log(mode + ': OK'))
  .catch((error) => {
    console.error(error)
    if (process.env.AEGIS_E2E_DEBUG)
      console.error('uscita', app?.exitCode, fs.readdirSync(temp, { recursive: true }).slice(0, 60))
    process.exitCode = 1
  })
  .finally(async () => {
    sockets.forEach((s) => s.close())
    server?.closeAllConnections()
    server?.close()
    if (app?.exitCode === null) app.kill()
    await delay(1500)
    try {
      fs.rmSync(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 400 })
    } catch {
      console.log('Da eliminare a mano: ' + temp)
    }
  })
