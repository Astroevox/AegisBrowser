// WebView2 reale, profilo temporaneo. Usiamo CDP direttamente: Playwright
// intercetta i download e può sottrarre l'evento alla barra di Aegis.
const fs = require('node:fs')
const path = require('node:path')
const { spawn } = require('node:child_process')
const assert = require('node:assert/strict')
const { setTimeout: delay } = require('node:timers/promises')

async function until(fn, timeout = 12000) {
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
      const timer = setTimeout(
        () => fail(Error('Timeout ' + method + ': ' + params.expression)),
        8000,
      )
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
  return { id: target.id, evaluate, close: () => socket.close() }
}

async function run() {
  const started = Date.now()
  const privateMode = process.argv.includes('--private')
  const child = spawn(
    path.resolve('target/debug/aegis-desktop.exe'),
    [
      '--check-shell',
      '--site=example.org',
      ...(privateMode ? ['--private'] : []),
    ],
    {
      windowsHide: true,
      env: {
        ...process.env,
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=0',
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
    const port = await until(() => {
      try {
        return parseInt(
          fs.readFileSync(
            path.join(profile, 'EBWebView/DevToolsActivePort'),
            'utf8',
          ),
        )
      } catch {}
    })
    const target = async (find) => {
      const tab = await until(async () =>
        (
          await (await fetch('http://127.0.0.1:' + port + '/json/list')).json()
        ).find(find),
      )
      const client = await connect(tab)
      sockets.push(client)
      return client
    }
    const ui = await target((t) => t.url === 'http://aegis.localhost/')
    await until(() => ui.evaluate('!!window.mediaQA'))
    // Un avviso costruito in JavaScript non può autorizzare il setup.
    await ui.evaluate(`updateResult({state:'new',version:'v0.0.0'},false);
      document.getElementById('updateOpen').click()`)
    await until(() =>
      ui.evaluate(
        "document.getElementById('updateOpen').textContent === 'Riprova'",
      ),
    )
    assert.equal(await ui.evaluate('pages.length'), 1)
    await ui.evaluate("document.getElementById('updateLater').click()")
    await ui.evaluate("go('https://example.org/')")
    const page = await target((t) => t.url.startsWith('https://example.org/'))
    await until(() => ui.evaluate('current().visited && !current().loading'))
    // Usiamo una sessione nuova per evitare la richiesta di download multipli.
    if (process.argv.includes('--cancel')) {
      // Interrompiamo un trasferimento reale appena la barra rileva l'avvio.
      // Il blob riusa lo stesso blocco per non allocare tutto il file in JS.
      const stopName = 'Aegis-stop-' + child.pid + '.txt'
      await ui.evaluate(`(() => {
        const observer = new MutationObserver(() => {
          const item = downloads.find(x => x.name === '${stopName}' && x.state === 'running')
          if (!item) return
          observer.disconnect()
          send('downloadCancel', String(item.key))
        })
        observer.observe(document.querySelector('#downloadButton'), {attributes:true})
      })()`)
      await page.evaluate(`(() => {
        const chunk = new Blob([new Uint8Array(1024 * 1024)])
        const link = document.createElement('a')
        link.href = URL.createObjectURL(new Blob(Array(64).fill(chunk), {type:'text/plain'}))
        link.download = '${stopName}'
        link.click()
      })()`)
      const stopped = await until(() =>
        ui.evaluate(
          `downloads.find(d => d.name === '${stopName}' && d.state !== 'running')`,
        ),
      )
      assert.equal(stopped.state, 'cancelled')
      assert.equal(fs.existsSync(path.join(profile, stopName)), false)
      await ui.evaluate("document.getElementById('downloadButton').click()")
      const recent = await target((t) => t.url === 'about:blank')
      await until(async () =>
        (await recent.evaluate('document.body?.innerText || ""')).includes(
          'Annullato',
        ),
      )
      console.log('Annullamento reale e stato nel pannello OK')
      return
    }
    const name = 'Aegis-QA-' + child.pid + '.txt'
    await page.evaluate(`(() => {
      const link = document.createElement('a')
      link.href = URL.createObjectURL(new Blob(['Aegis QA'], {type:'text/plain'}))
      link.download = '${name}'
      link.click()
      return true
    })()`)
    const file = await until(() =>
      ui.evaluate("downloads.find(d => d.state === 'done')"),
    )
    assert.equal(file.name, name)
    assert.equal(path.resolve(file.path), path.join(profile, name))
    assert.equal(file.received, 8)
    assert.equal(fs.readFileSync(file.path, 'utf8'), 'Aegis QA')
    assert.equal(
      await ui.evaluate("localStorage.getItem('aegis.downloads') === null"),
      privateMode,
    )
    assert.equal(await ui.evaluate('menuActive?.passive'), true)
    const preview = await target((t) => t.url === 'about:blank')
    await until(async () =>
      (await preview.evaluate('document.body?.innerText || ""')).includes(name),
    )
    console.log('File e anteprima temporanea OK')
    await ui.evaluate("document.getElementById('downloadButton').click()")
    const flyout = await target(
      (t) => t.url === 'about:blank' && t.id !== preview.id,
    )
    await until(() =>
      flyout.evaluate("document.querySelector('.allDownloads') !== null"),
    )
    assert.match(await flyout.evaluate('document.body.innerText'), /8 B · Fine/)
    for (const [state, bytes] of [
      ['running', 30],
      ['done', 100],
    ]) {
      await ui.evaluate(
        `downloadEvent({run:1,key:25,name:'test.bin',path:'',state:'${state}',received:${bytes},total:100})`,
      )
      const expected = state === 'done' ? '100 B · Fine' : '30% di 100 B'
      await until(async () =>
        (await flyout.evaluate('document.body.innerText')).includes(expected),
      )
    }
    await flyout
      .evaluate("document.querySelector('.allDownloads').click()")
      .catch(() => {})
    await until(() => ui.evaluate("current().library === 'downloads'"))
    assert.equal(
      await ui.evaluate(
        "document.querySelectorAll('#downloadList .row').length",
      ),
      2,
    )
    console.log(
      'WebView2 OK: file reale, anteprima, progressi ed elenco completo',
    )
  } finally {
    for (const socket of sockets) socket.close()
    if (child.exitCode === null) child.kill()
  }
}

run().catch((e) => {
  console.error(e)
  process.exitCode = 1
})
