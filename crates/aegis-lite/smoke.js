// Prova guidata eseguita nella barra dalla CI (feature `qa`).
;(async () => {
  const wait = (ms) => new Promise((r) => setTimeout(r, ms))
  const say = (value) => send('qaLog', JSON.stringify(value))
  const probe = (script) =>
    new Promise((resolve) => {
      window.qaAnswer = (raw) => resolve(JSON.parse(raw))
      send('qaProbe', script)
    })
  const rulesActive = () =>
    new Promise((resolve) => {
      window.qaAnswer = resolve
      send('qaRules')
    })
  const failed = []
  const check = (name, ok) => {
    say({ check: name, ok: !!ok })
    if (!ok) failed.push(name)
  }
  try {
    go('https://example.org/')
    await wait(8000)
    check('pagina caricata', current().visited && /example/i.test(current().title))

    // Un tracciatore va fermato, un file normale di terze parti no.
    const load = `(()=>{if(!window.__aegis){window.__aegis={};
      for(const [k,u] of [['tracker','https://www.google-analytics.com/analytics.js'],
                          ['normal','https://code.jquery.com/jquery-3.7.1.min.js']]){
        const s=document.createElement('script');s.src=u;
        s.onload=()=>window.__aegis[k]='loaded';s.onerror=()=>window.__aegis[k]='blocked';
        document.head.append(s)}}
      return window.__aegis})()`
    if (!document.body.classList.contains('os-windows')) {
      let active = false
      for (let i = 0; i < 60 && !active; i++) {
        active = await rulesActive()
        if (!active) await wait(2000)
      }
      check('blocco attivo', active)
      await wait(3000)
      send('reload')
      await wait(8000)
    }
    await probe(load)
    await wait(10000)
    const result = await probe(load)
    say(result)
    if (document.body.classList.contains('os-windows'))
      say({ note: 'blocco non presente nel guscio di prova su Windows' })
    else {
      check('tracciatore bloccato', result.tracker === 'blocked')
      check('file normale caricato', result.normal === 'loaded')
    }

    // La stella alterna: con dati di un avvio precedente il preferito c'è già.
    if (!saved.some((x) => x.url.includes('example.org'))) favorite()
    check('preferito salvato', saved.some((x) => x.url.includes('example.org')))
    add('https://www.wikipedia.org/')
    for (let i = 0; i < 20 && !/wikipedia/i.test(current().title); i++)
      await wait(2000)
    check('seconda scheda', pages.length === 2 && /wikipedia/i.test(current().title))

    // A caricamento finito il sito sposta il cursore nella sua ricerca e il menu,
    // perdendo il focus, si chiuderebbe: si apre solo dopo.
    for (let i = 0; i < 20 && !current().visited; i++) await wait(2000)
    await wait(5000)

    mainMenu()
    await wait(6000)
    check('menu sopra la pagina', !!menuActive)
    dismiss()

    // Barra e pagina seguono la finestra quando cambia misura, anche oltre
    // quella iniziale (1240×820): prima restavano alla prima dimensione.
    for (const [w, h] of [[1000, 700], [1270, 850], [1100, 760]]) {
      send('qaResize', w + ',' + h)
      await wait(2500)
      // Un desktop vero ricalcola il layout più volte: qui lo si forza.
      send('qaRelayout')
      await wait(1500)
      const page = await probe('[innerWidth, innerHeight]')
      const near = (a, b) => Math.abs(a - b) <= 2
      const inset = (k) =>
        parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--in-' + k)) || 0
      const want = [w - inset('left') - inset('right'), h - 88 - inset('top')]
      say({ resize: [w, h], bar: [innerWidth, innerHeight], page, want })
      check(
        'misura ' + w + '×' + h,
        near(innerWidth, w) && near(innerHeight, h) && near(page[0], want[0]) && near(page[1], want[1]),
      )
    }

    for (const id of ['verticalFlag', 'barFlag']) {
      const box = document.getElementById(id)
      box.checked = true
      box.onchange({ target: box })
    }
    await wait(7000)
    say({ shot: 'schede verticali e barra' })
    await wait(6000)

    library('settings')
    await wait(7000)
    say({ shot: 'impostazioni' })
    await wait(5000)
    add('')
    await wait(7000)
    say({ shot: 'nuova scheda' })
    await wait(5000)
    select(pages[0].id)
    await wait(3000)
    check('ritorno alla prima scheda', current().url.includes('example.org'))
  } catch (error) {
    check('errore: ' + error, false)
  }
  say({ done: true, failed })
  await wait(2000)
  send('qaQuit')
})()
