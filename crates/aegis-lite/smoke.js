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

    // Scheda nuova su una vista già avviata: nessuna attesa del processo di WebKit
    // e nessuna pagina vuota nella cronologia.
    {
      await wait(3000)
      const spare = await new Promise((resolve) => {
        window.qaAnswer = resolve
        send('qaSpare')
      })
      check('vista di riserva pronta', spare === true)
      const started = performance.now()
      add('https://example.org/?scheda=3')
      while (!current().visited && performance.now() - started < 20000) await wait(25)
      const ms = Math.round(performance.now() - started)
      const depth = await probe('history.length')
      say({ newTab: ms, depth })
      check('scheda dalla riserva caricata', current().visited && /example/i.test(current().title))
      check('cronologia senza pagina vuota', depth === 1)
      closeTab(current().id)
      await wait(2500)
    }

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
    library('extensions')
    await wait(4000)
    const tab = $('[data-mode="extensions"]')
    check('pagina strumenti', !$('#extensions').hidden && /Strumenti/.test(tab.textContent) && !!tab.querySelector('svg'))
    check('strumenti elencati', $('#actionList').children.length >= 7 && !$('#mvList').offsetParent)
    say({ shot: 'strumenti' })
    await wait(5000)
    add('')
    await wait(7000)
    say({ shot: 'nuova scheda' })
    await wait(5000)
    select(pages[0].id)
    await wait(3000)
    check('ritorno alla prima scheda', current().url.includes('example.org'))

    // Funzioni portate da Windows: stili, strumenti, anteprime, traduzione.
    const until = async (test, seconds) => {
      for (let i = 0; i < seconds * 2; i++) {
        const value = await test()
        if (value) return value
        await wait(500)
      }
      return null
    }
    await wait(5000)
    const mono = 1 << 6
    send('styles', String(mono))
    await wait(1500)
    const probeMask = `["links","reading","motion","focus","night","warm","mono","large","column","images","ads","cinema","font","wrap","printlinks","contrast"].reduce((mask,n,i)=>
      mask | ((getComputedStyle(document.documentElement).getPropertyValue('--aegis-'+n).trim()==='1') << i),0)`
    check('stile applicato alla pagina', ((await probe(probeMask)) & mono) === mono)
    send('styles', String(styleMask))
    await wait(1500)
    check('stile tolto', ((await probe(probeMask)) & mono) === 0)

    const results = {}
    const utility = utilityResult
    utilityResult = (source, request, data) => (results[request] = data)
    send('utility', JSON.stringify([901, 'stats', 0]))
    send('utility', JSON.stringify([902, 'qr', 0]))
    await until(() => results[901] && results[902], 20)
    utilityResult = utility
    say({ utility: results[901] })
    check('strumento statistiche', results[901] && typeof results[901] === 'object')
    check('codice QR', Array.isArray(results[902]) && results[902].length >= 21)

    let shot = null
    const thumbnail = studio.thumbnail
    studio.thumbnail = (key, data) => {
      shot = data
      thumbnail(key, data)
    }
    send('thumb')
    await until(() => shot, 20)
    studio.thumbnail = thumbnail
    check('anteprima della scheda', /^data:image\/png;base64,/.test(shot || ''))

    check('pulsante traduci', !$('#translate').hidden)
    const before = await probe('document.body.innerText')
    translateLocal(current())
    await until(() => !current().job, 120)
    const translated = await probe('document.body.innerText')
    say({ before: before.slice(0, 200), translated: translated.slice(0, 200) })
    check(
      'traduzione locale',
      !!current().translated && !/This domain is for use/.test(translated) && /dominio/i.test(translated),
    )
    if (!current().translated)
      say({ translationError: current().translationError || 'nessuna risposta' })

    if (document.body.classList.contains('os-linux')) {
      let status = null
      const engine = engineStatus
      engineStatus = (...args) => {
        status = args
        engine(...args)
      }
      send('compact', 'on')
      await until(() => status, 10)
      check('modalità leggera salvata', status?.[1] === true && status?.[2] === false)
      status = null
      send('compact', 'off')
      await until(() => status, 10)
      check('modalità leggera tolta', status?.[1] === false)
      engineStatus = engine

      // Un file grande, annullato mentre arriva.
      const seen = []
      const event = downloadEvent
      downloadEvent = (item) => {
        seen.push(item)
        event(item)
      }
      // 335 MB a indirizzo fisso: WebKit non mostra un tar, lo scarica.
      go('https://static.rust-lang.org/dist/rust-1.80.0-x86_64-unknown-linux-gnu.tar.gz')
      const running = await until(
        () => seen.find((x) => x.state === 'running' && x.received > 0),
        40,
      )
      check('download avviato', !!running)
      if (!running) say({ downloads: seen, url: current().url, page: await probe('location.href') })
      if (running) {
        send('downloadCancel', String(running.key))
        const stopped = await until(
          () => seen.find((x) => x.key === running.key && x.state !== 'running'),
          20,
        )
        say({ download: stopped?.state || 'nessuna risposta' })
        check('download annullato', stopped?.state === 'cancelled')
      }
      downloadEvent = event
    } else if (document.body.classList.contains('os-macos')) {
      // Su macOS il download non si annulla: deve arrivare in fondo.
      const seen = []
      const event = downloadEvent
      downloadEvent = (item) => {
        seen.push(item)
        event(item)
      }
      go('https://static.rust-lang.org/rustup/archive/1.27.1/x86_64-apple-darwin/rustup-init')
      const done = await until(() => seen.find((x) => x.state !== 'running'), 60)
      say({ download: done || seen.slice(-3) })
      check('download completato', done?.state === 'done' && done.received === 8370416)
      // Avanzamento letto dalla dimensione del file mentre arriva.
      go('https://static.rust-lang.org/dist/rust-1.80.0-x86_64-unknown-linux-gnu.tar.gz')
      const moving = await until(
        () => seen.find((x) => x.name.startsWith('rust-1.80') && x.state === 'running' && x.received > 0),
        60,
      )
      say({ progress: moving ? moving.received : seen.slice(-4) })
      check('avanzamento download', !!moving)
      downloadEvent = event

      // Lettura ad alta voce: WebKit su macOS ha la sintesi vocale del sistema.
      await probe('speechSynthesis.getVoices().length')
      await wait(3000)
      const voices = await probe('speechSynthesis.getVoices().length')
      say({ voices })
      check('voci per la lettura', voices > 0)
      let speaking = null
      const spoke = studio.speaking
      studio.speaking = (key, on) => {
        speaking = on
        spoke(key, on)
      }
      send('speak')
      await until(() => speaking !== null, 10)
      check('lettura avviata', speaking === true)
      send('speak', 'stop')
      await wait(1000)
      studio.speaking = spoke

    }

    // Produttività: stesso codice su Windows, Linux e macOS.
    dismiss()
    commandPalette()
    await wait(3000)
    check('palette comandi', menuActive?.type === 'search')
    dismiss()
    await wait(1000)
    if (!document.body.classList.contains('os-windows')) {
      // Impostazioni per sito, provate su una pagina vera.
      const W = 'https://en.wikipedia.org/wiki/Italy'
      const state = `(()=>({cls:(document.documentElement.className.match(/client-(no)?js/)||[''])[0],
        img:[...document.images].filter(i=>i.complete&&i.naturalWidth>0&&!i.currentSrc.startsWith('data:')).length,
        width:innerWidth}))()`
      const loaded = async (test) => {
        let last = null
        for (let i = 0; i < 8; i++) {
          await wait(4000)
          last = await probe(state)
          if (test(last)) break
        }
        return last
      }
      go(W)
      await wait(8000)
      const normal = await loaded((x) => x.cls === 'client-js' && x.img > 0)
      say({ normal })
      check('pagina con JavaScript e immagini', normal.cls === 'client-js' && normal.img > 0)
      site.set(W, 'js', false)
      site.set(W, 'images', false)
      // Le regole delle immagini si ricompilano: si ricarica finché valgono.
      let off = null
      for (let i = 0; i < 6; i++) {
        send('reload', 'hard')
        off = await loaded((x) => x.cls === 'client-nojs' && x.img === 0)
        if (off.cls === 'client-nojs' && off.img === 0) break
      }
      say({ off })
      check('JavaScript spento per il sito', off.cls === 'client-nojs')
      check('immagini spente per il sito', off.img === 0)
      // Zoom ricordato su un'altra pagina dello stesso sito.
      current().zoom = 1.5
      send('zoom', '1.5')
      site.zoomChanged(current())
      // Rome a 150% fa cadere WebKitGTK sul runner (asserzione di harfbuzz, con o
      // senza JavaScript e impronta): si usa un altro indirizzo della stessa pagina.
      go('https://en.wikipedia.org/wiki/Italy?zoom=1')
      await wait(8000)
      const zoomed = await loaded((x) => normal.width / x.width > 1.4)
      say({ zoomed, before: normal.width })
      check('zoom ricordato per il sito', normal.width / zoomed.width > 1.4 && current().zoom === 1.5)
      site.set(W, 'js', undefined)
      site.set(W, 'images', undefined)
      site.set(W, 'zoom', undefined)
      send('reload', 'hard')
      let back = null
      for (let i = 0; i < 6; i++) {
        back = await loaded((x) => x.cls === 'client-js' && x.img > 0)
        if (back.cls === 'client-js' && back.img > 0) break
        send('reload', 'hard')
      }
      say({ back })
      check('impostazioni del sito tolte', back.cls === 'client-js' && back.img > 0)
      site.set(W, 'mute', true)
      post('siteMute', current().id, 'on')
      await wait(1500)
      // I video aggiunti dopo si spengono quando partono.
      await probe(`(()=>{window.__a=new Audio();__a.play().catch(()=>{});
        const v=document.createElement('video');document.body.append(v);v.play().catch(()=>{});return 1})()`)
      await wait(1000)
      const muted = await probe(`[__a.muted,[...document.querySelectorAll('video')].every(x=>x.muted)]`)
      post('siteMute', current().id, 'off')
      await wait(1500)
      const unmuted = await probe(`[...document.querySelectorAll('video')].some(x=>x.muted)`)
      site.set(W, 'mute', undefined)
      say({ muted, unmuted })
      check('audio spento per il sito', muted[0] === true && muted[1] === true && unmuted === false)
    }
    // Spazi di lavoro: le schede restano nel loro spazio.
    if (spaces.names().includes('Prova')) spaces.remove('Prova')
    const tabsBefore = pages.map((p) => tabUrl(p)).filter(Boolean).length
    spaces.create('Prova')
    spaces.open('Prova')
    await wait(3000)
    check('spazio nuovo vuoto', spaces.active() === 'Prova' && pages.length === 1 && !pages[0].url)
    spaces.open(spaces.names()[0])
    await wait(3000)
    check('schede dello spazio ritrovate', pages.map((p) => tabUrl(p)).filter(Boolean).length === tabsBefore)
    spaces.remove('Prova')
    check('spazio eliminato', !spaces.names().includes('Prova'))

    // Screenshot dell'intera pagina: più alto della finestra, salvato tra i download.
    if (!document.body.classList.contains('os-windows')) {
      go('https://en.wikipedia.org/wiki/Italy')
      await until(() => current().visited && /Italy/.test(current().title) && !current().loading, 40)
      await wait(3000)
      const [viewW, viewH] = await probe('[innerWidth, innerHeight]')
      let shotItem = null
      const event = downloadEvent
      downloadEvent = (item) => {
        if (item.run === 'shot') shotItem = item
        event(item)
      }
      screenshot()
      await until(() => shotItem, 60)
      downloadEvent = event
      say({ screenshot: shotItem && { name: shotItem.name, width: shotItem.width, height: shotItem.height, size: shotItem.received }, viewW, viewH })
      check(
        'screenshot della pagina intera',
        shotItem?.state === 'done' && /^Screenshot en\.wikipedia\.org /.test(shotItem.name) &&
          shotItem.width >= viewW * 0.9 && shotItem.height > viewH * 3,
      )
    }

    // Contenuti protetti: WebKitGTK non ha Widevine, quindi su Linux Spotify mostra
    // l'avviso con un altro browser; su macOS (FairPlay) nessun avviso.
    if (!document.body.classList.contains('os-windows')) {
      let drm = null
      const blocked = drmBlocked
      drmBlocked = (...args) => {
        drm = args
        blocked(...args)
      }
      go('https://open.spotify.com/')
      await until(() => drm, 25)
      drmBlocked = blocked
      const shown = $('#notice').hidden ? null : $('#noticeText').textContent
      say({ drm, shown })
      if (document.body.classList.contains('os-linux'))
        check('avviso contenuti protetti', !!drm && /Widevine/.test(shown || ''))
      else check('nessun avviso falso sui contenuti protetti', !drm)
      drmClosed()
    }

    // Privacy: banner dei cookie, impronta digitale, dati cancellati alla chiusura.
    if (!document.body.classList.contains('os-windows')) {
      const E = 'https://example.org/'
      const open = async () => {
        add(E)
        await until(() => current().visited && /example/i.test(current().title) && !current().loading, 40)
        await wait(2000)
      }
      await open()
      const banner = await probe(`(()=>{const d=document.createElement('div');d.id='AcceptCookie';
        d.textContent='cookie';document.body.append(d);return getComputedStyle(d).display})()`)
      await wait(1500)
      const bannerLater = await probe(`getComputedStyle(document.getElementById('AcceptCookie')).display`)
      say({ banner, bannerLater })
      check('banner dei cookie nascosto', banner === 'none' || bannerLater === 'none')

      // Un rettangolo di un solo colore: senza rumore tutti i pixel sono uguali.
      const canvas = `(()=>{const c=document.createElement('canvas');c.width=200;c.height=60;
        const x=c.getContext('2d');x.fillStyle='#f60';x.fillRect(0,0,200,60);
        const d=x.getImageData(0,0,200,60).data;let n=0;
        for(let i=0;i<d.length;i+=4)if(d[i]!==d[0]||d[i+1]!==d[1]||d[i+2]!==d[2])n++;return n})()`
      const guarded = await probe(`[navigator.hardwareConcurrency, ${canvas}]`)
      site.toggle('fp')
      await wait(8000)
      const free = await probe(`[navigator.hardwareConcurrency, ${canvas}]`)
      site.toggle('fp')
      await wait(6000)
      say({ guarded, free })
      check('impronta protetta', guarded[0] === 4)
      check('canvas con rumore', guarded[1] > 0)
      check('sito escluso dalla protezione', free[1] === 0)

      const box = $('#clearFlag')
      box.checked = true
      box.onchange({ target: box })
      await probe(`document.cookie='aegis=1; max-age=3600; path=/'; localStorage.setItem('aegis','1'); 1`)
      const stored = await probe(`[document.cookie, localStorage.getItem('aegis')]`)
      closeTab(current().id)
      await wait(5000)
      await open()
      const after = await probe(`[document.cookie, localStorage.getItem('aegis')]`)
      say({ stored, after })
      check('dati salvati dal sito', /aegis=1/.test(stored[0]) && stored[1] === '1')
      check('dati cancellati alla chiusura', !/aegis=/.test(after[0]) && after[1] === null)
      // Con l'eccezione i dati restano.
      site.toggle('keep')
      await probe(`document.cookie='aegis=2; max-age=3600; path=/'; localStorage.setItem('aegis','2'); 1`)
      closeTab(current().id)
      await wait(5000)
      await open()
      const kept = await probe(`[document.cookie, localStorage.getItem('aegis')]`)
      say({ kept })
      check('dati tenuti con eccezione', /aegis=2/.test(kept[0]) && kept[1] === '2')
      site.toggle('keep')
      box.checked = false
      box.onchange({ target: box })
    }
  } catch (error) {
    check('errore: ' + error, false)
  }
  say({ done: true, failed })
  await wait(2000)
  send('qaQuit')
})()
