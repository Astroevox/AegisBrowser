// Impostazioni per sito, spazi di lavoro e palette comandi. Stesso codice su
// Windows, Linux e macOS: il motore riceve solo gli elenchi che gli servono.

// --- impostazioni per sito ---
const site = (() => {
  // { "host": { zoom: 0.5–3, js: false, images: false, mute: true } }
  let prefs = clean(read('sitePrefs', {}))
  function clean(value) {
    const out = {}
    if (!value || typeof value !== 'object') return out
    for (const [host, entry] of Object.entries(value).slice(0, 500)) {
      if (!/^[a-z0-9.-]{1,253}$/i.test(host) || !entry || typeof entry !== 'object') continue
      const item = {}
      if (Number.isFinite(entry.zoom) && entry.zoom >= 0.5 && entry.zoom <= 3)
        item.zoom = entry.zoom
      if (entry.js === false) item.js = false
      if (entry.images === false) item.images = false
      if (entry.mute === true) item.mute = true
      if (entry.fp === false) item.fp = false
      if (entry.keep === true) item.keep = true
      if (Object.keys(item).length) out[host.toLowerCase()] = item
    }
    return out
  }
  const get = (url) => prefs[hostOf(url)] || {}
  // Zoom delle pagine senza una scelta per il sito (impostazioni, Aspetto).
  const defaultZoom = () => {
    const z = Number($('#zoomDefault').value)
    return Number.isFinite(z) && z >= 0.5 && z <= 3 ? z : 1
  }
  function defaultZoomChanged() {
    for (const p of pages) if (p.url && !p.library && !p.sleeping && get(p.url).zoom === undefined) visited(p, true)
  }
  let fingerprint = read('fingerprint', true) !== false
  let clearData = read('clearData', false) === true
  // Il motore applica JavaScript, immagini e protezione dall'impronta; zoom e audio restano qui.
  function sync() {
    const hosts = (key) => Object.keys(prefs).filter((h) => prefs[h][key] === false)
    send(
      'sitePrefs',
      JSON.stringify({ js: hosts('js'), images: hosts('images'), fp: hosts('fp'), fingerprint }),
    )
  }

  // --- dati dei siti alla chiusura dell'ultima scheda ---
  // Contano come aperti anche il pannello laterale e le schede degli altri spazi.
  const seen = new Set()
  let open = new Set()
  function hostsOpen() {
    const out = new Set()
    const note = (url) => {
      const host = web(url) && hostOf(url)
      if (host) out.add(host)
    }
    for (const p of pages) note(tabUrl(p))
    note(studio.sideUrl())
    for (const items of spaces.saved()) for (const item of items) note(item.url)
    return out
  }
  function checkClosed() {
    const now = hostsOpen()
    for (const host of now) seen.add(host)
    const closed = [...open].filter((host) => !now.has(host))
    open = now
    if (!clearData || aegisMode === 'private' || !closed.length) return
    const keep = Object.keys(prefs).filter((host) => prefs[host].keep)
    // Il motore confronta i siti registrabili: mail.esempio.it tiene aperto esempio.it.
    send(
      'siteClosed',
      JSON.stringify({ closed, open: [...now], keep, seen: [...seen].slice(-500) }),
    )
  }
  function set(url, key, value) {
    const host = hostOf(url)
    if (!host) return
    const next = structuredClone(prefs)
    const entry = { ...next[host], [key]: value }
    if (value === undefined || (key === 'zoom' && value === defaultZoom())) delete entry[key]
    if (Object.keys(entry).length) next[host] = entry
    else delete next[host]
    if (!persist('sitePrefs', next)) return
    prefs = clean(next)
    if (key === 'js' || key === 'images' || key === 'fp') sync()
    render()
  }
  // Pagina caricata: zoom del sito e, se scelto, audio spento.
  function visited(p, zoomOnly = false) {
    const entry = get(p.url)
    const zoom = entry.zoom ?? defaultZoom()
    if ((p.zoom || 1) !== zoom) {
      p.zoom = zoom
      post('zoom', p.id, String(zoom))
    }
    if (!zoomOnly && entry.mute) post('siteMute', p.id, 'on')
  }
  function zoomChanged(p) {
    if (p.url) set(p.url, 'zoom', p.zoom)
  }
  function toggle(key) {
    const p = current()
    if (!p?.url) return
    const entry = get(p.url)
    if (key === 'mute') {
      set(p.url, 'mute', entry.mute ? undefined : true)
      post('siteMute', p.id, entry.mute ? 'off' : 'on')
      return
    }
    if (key === 'keep') return set(p.url, 'keep', entry.keep ? undefined : true)
    set(p.url, key, entry[key] === false ? undefined : false)
    // JavaScript, immagini e impronta cambiano dal caricamento successivo; senza cache,
    // perché le immagini già in memoria non passerebbero dal filtro.
    send('reload', 'hard')
  }
  function menu() {
    const p = current()
    if (!p?.url) return
    const entry = get(p.url)
    const anchor = $('#shield').getBoundingClientRect()
    const m = panel('site', { x: anchor.right - 298, y: 83 })
    m.item('globe', hostOf(p.url), () => {}, true)
    m.item(entry.js === false ? 'close' : 'check', entry.js === false ? 'JavaScript bloccato' : 'JavaScript consentito', () => toggle('js'))
    m.item(entry.images === false ? 'close' : 'check', entry.images === false ? 'Immagini bloccate' : 'Immagini consentite', () => toggle('images'))
    m.item(entry.mute ? 'mute' : 'check', entry.mute ? 'Audio spento' : 'Audio consentito', () => toggle('mute'))
    if (fingerprint)
      m.item(entry.fp === false ? 'close' : 'shield', entry.fp === false ? 'Impronta non protetta' : 'Impronta protetta', () => toggle('fp'))
    if (clearData)
      m.item(entry.keep ? 'check' : 'trash', entry.keep ? 'Dati tenuti alla chiusura' : 'Dati cancellati alla chiusura', () => toggle('keep'))
    m.item('search', 'Zoom ' + Math.round((entry.zoom ?? defaultZoom()) * 100) + '% · ripristina', () => {
      set(p.url, 'zoom', undefined)
      p.zoom = defaultZoom()
      send('zoom', String(p.zoom))
    }, entry.zoom === undefined)
    m.show()
  }
  const labels = (entry) =>
    [
      entry.js === false && 'JavaScript bloccato',
      entry.images === false && 'immagini bloccate',
      entry.mute && 'audio spento',
      entry.fp === false && 'impronta non protetta',
      entry.keep && 'dati tenuti',
      entry.zoom !== undefined && 'zoom ' + Math.round(entry.zoom * 100) + '%',
    ]
      .filter(Boolean)
      .join(' · ')
  function render() {
    const box = $('#siteList')
    if (!box) return
    const hosts = Object.keys(prefs).sort()
    box.replaceChildren(
      ...hosts.map((host) => {
        const row = elem('div', 'row'),
          text = elem('span', 'ellipsis', host)
        text.append(elem('small', '', labels(prefs[host])))
        const reset = btn('Ripristina ' + host, 'close', () => {
            const next = { ...prefs }
            delete next[host]
            if (!persist('sitePrefs', next)) return
            prefs = next
            sync()
            render()
        })
        reset.classList.add('outline')
        row.append(text, reset)
        return row
      }),
    )
    if (!hosts.length)
      box.append(elem('div', 'empty', 'Nessun sito con impostazioni proprie. Cambiale dallo scudo nella barra degli indirizzi.'))
  }
  function init() {
    const flag = (selector, value, change) => {
      const box = $(selector)
      box.checked = value
      box.onchange = () => change(box.checked) === false && (box.checked = !box.checked)
    }
    flag('#fingerprintFlag', fingerprint, (on) => {
      if (!persist('fingerprint', on)) return false
      fingerprint = on
      sync()
    })
    flag('#clearFlag', clearData, (on) => {
      if (!persist('clearData', on)) return false
      clearData = on
      open = hostsOpen()
    })
    flag('#cookieFlag', shield.cookies !== false, (on) => {
      const next = { ...shield, cookies: on }
      if (!persist('shield', next)) return false
      shield = next
      sendShield()
    })
    render()
    sync()
  }
  return { get, visited, zoomChanged, defaultZoom, defaultZoomChanged, menu, toggle, render, sync, set, init, checkClosed }
})()

// Chiamata da studio.js, dove `site` indica il sito del pannello.
function siteDataCheck() {
  site.checkClosed()
}

// --- spazi di lavoro ---
const spaces = (() => {
  const LIMIT = 12
  let state = load()
  function load() {
    const raw = read('spaces', null)
    const out = { active: 'Personale', list: { Personale: [] } }
    if (!raw || typeof raw !== 'object' || !raw.list || typeof raw.list !== 'object') return out
    for (const [name, items] of Object.entries(raw.list).slice(0, LIMIT)) {
      if (typeof name !== 'string' || !name.trim() || name.length > 24 || !Array.isArray(items))
        continue
      out.list[name] = items.filter((x) => web(x?.url)).slice(0, 100)
    }
    if (typeof raw.active === 'string' && Object.hasOwn(out.list, raw.active))
      out.active = raw.active
    return out
  }
  const names = () => Object.keys(state.list)
  // Le schede aperte, nel formato della sessione: si riaprono senza caricarle.
  function capture() {
    const urls = pages.filter(tabUrl)
    return urls.map((x) => ({
      url: tabUrl(x),
      title: tabTitle(x),
      pin: x.pin,
      zoom: x.zoom,
      group: x.group,
      active: x === current(),
    }))
  }
  function save(next) {
    if (!persist('spaces', next)) return false
    state = next
    label()
    return true
  }
  function open(name) {
    if (!Object.hasOwn(state.list, name) || name === state.active || aegisMode) return
    const next = { ...state, list: { ...state.list, [state.active]: capture() }, active: name }
    if (!save(next)) return
    dismiss()
    // Si chiudono le schede senza metterle tra quelle chiuse di recente.
    const old = pages
    studio.forget(old.map((p) => p.id))
    for (const p of old) {
      clearIdle(p)
      forgetTranslation(p)
      send('drop', String(p.id))
    }
    pages = []
    let active
    for (const item of state.list[name]) {
      const p = sleepingTab(item)
      if (!p) continue
      if (item.active) active = p
      pages.push(p)
    }
    pages.sort((a, b) => Number(b.pin) - Number(a.pin))
    if (active || pages.length) select((active || pages[0]).id)
    else add()
    snapshot()
    site.checkClosed()
  }
  function create(name, empty = true) {
    name = String(name || '').trim().slice(0, 24)
    if (!name || Object.hasOwn(state.list, name) || names().length >= LIMIT) return false
    if (!save({ ...state, list: { ...state.list, [name]: empty ? [] : capture() } })) return false
    return true
  }
  function remove(name) {
    if (name === state.active || !Object.hasOwn(state.list, name)) return
    const list = { ...state.list }
    delete list[name]
    save({ ...state, list })
  }
  function ask() {
    const dialog = $('#spaceDialog')
    $('#spaceName').value = ''
    $('#spaceHelp').textContent = ''
    studio.showOverlay(dialog)
    $('#spaceName').focus()
  }
  function menu(anchor) {
    const box = anchor?.getBoundingClientRect()
    const m = panel('spaces', box ? { x: box.left, y: box.bottom + 2 } : undefined)
    for (const name of names())
      m.item(name === state.active ? 'check' : 'windows', name, () => open(name), false,
        name === state.active ? 'Attivo' : (state.list[name].length || 0) + ' schede')
    m.line()
    m.item('plus', 'Nuovo spazio…', ask, names().length >= LIMIT || !!aegisMode)
    if (names().length > 1)
      for (const name of names().filter((n) => n !== state.active))
        m.item('close', 'Elimina «' + name + '»', () => {
          if (confirm('Eliminare lo spazio «' + name + '» e le sue schede salvate?')) remove(name)
        })
    m.show()
  }
  // Il nome dello spazio attivo accanto all'elenco delle schede.
  function label() {
    const b = $('#spaceButton')
    if (!b) return
    b.hidden = names().length < 2 || !!aegisMode
    b.querySelector('span').textContent = state.active
    b.title = 'Spazio di lavoro: ' + state.active
  }
  function init() {
    $('#spaceButton').onclick = (e) => menu(e.currentTarget)
    $('#spaceForm').onsubmit = (e) => {
      e.preventDefault()
      const name = $('#spaceName').value.trim()
      if (!name) return void ($('#spaceHelp').textContent = 'Scrivi un nome.')
      if (Object.hasOwn(state.list, name))
        return void ($('#spaceHelp').textContent = 'C’è già uno spazio con questo nome.')
      if (!create(name, !$('#spaceKeep').checked))
        return void ($('#spaceHelp').textContent = 'Al massimo ' + LIMIT + ' spazi.')
      $('#spaceDialog').close()
      open(name)
    }
    $('#spaceCancel').onclick = () => $('#spaceDialog').close()
    label()
  }
  // Le schede salvate degli spazi non attivi.
  const saved = () => names().filter((n) => n !== state.active).map((n) => state.list[n])
  return { open, create, remove, menu, names, init, saved, active: () => state.active }
})()

// --- palette comandi (Ctrl+K) ---
function commandPalette() {
  const m = panel('search', {
    x: (innerWidth - 390) / 2,
    y: 40,
    extra: { placeholder: 'Cerca schede, comandi, preferiti e impostazioni', palette: true },
  })
  const row = (text, url, icon, fn, selected = false) =>
    m.items.push({ text, url, icon, selected, id: m.push(fn) })
  for (const p of pages)
    row(tabTitle(p), 'Scheda · ' + (tabUrl(p) || 'Aegis'), p.library ? 'book' : p.url ? 'globe' : 'logo', () => select(p.id), p.id === id)
  const commands = [
    ['plus', 'Nuova scheda', () => add()],
    ['windows', 'Nuova finestra', () => openWindow()],
    ['hide', 'Finestra privata', () => openWindow('', true)],
    ['reload', 'Riapri la scheda chiusa', reopen],
    ['star', 'Aggiungi ai preferiti', favorite],
    ['history', 'Cronologia', () => library('recent')],
    ['book', 'Preferiti', () => library('saved')],
    ['download', 'Download', () => library('downloads')],
    ['key', 'Password', () => library('passwords')],
    ['shield', 'Privacy', () => library('privacy')],
    ['extensions', document.body.classList.contains('lite') ? 'Strumenti' : 'Estensioni', () => library('extensions')],
    ['settings', 'Impostazioni', () => library('settings')],
    ['globe', 'Impostazioni del sito', () => site.menu()],
    ['windows', 'Spazi di lavoro', () => spaces.menu()],
    ['print', 'Stampa', () => send('print')],
  ]
  commands.push(['photo', 'Screenshot della pagina intera', screenshot])
  for (const [icon, text, fn] of commands) row(text, 'Comando', icon, fn)
  for (const name of spaces.names())
    if (name !== spaces.active()) row(name, 'Spazio di lavoro', 'windows', () => spaces.open(name))
  for (const s of studio.sideSites()) row(s.name, 'Pannello laterale · ' + s.url, 'globe', () => studio.openSide(s.name))
  addonDefs.forEach(([icon, text, key], i) => {
    if (document.body.classList.contains('lite') && ['save', 'vault'].includes(key)) return
    row(text, i < styleFields.length ? 'Stile della pagina' : 'Strumento', icon, () => activateAddon(i))
  })
  // Le voci delle impostazioni, lette dalla pagina: restano sempre allineate.
  for (const label of document.querySelectorAll('#settings label')) {
    if (getComputedStyle(label).display === 'none') continue
    const name = (label.querySelector('span')?.firstChild?.textContent || label.firstChild?.textContent || '').trim()
    if (!name) continue
    row(name, 'Impostazioni', 'settings', () => {
      library('settings')
      setTimeout(() => {
        label.scrollIntoView({ block: 'center' })
        label.querySelector('input,select,button')?.focus()
      }, 50)
    })
  }
  for (const item of saved.slice(0, 300)) row(item.title, 'Preferito · ' + item.url, 'star', () => go(item.url))
  for (const item of recent.slice(0, 300)) row(item.title || item.url, 'Cronologia · ' + item.url, 'history', () => go(item.url))
  m.show()
}

// Screenshot dell'intera pagina: il motore lo salva tra i download, con data e
// ora locali nel nome, e lo mostra nell'elenco come un file scaricato.
function screenshot() {
  const p = current()
  if (!p?.url || p.loading || p.library) return
  const d = new Date()
  const z = (n) => String(n).padStart(2, '0')
  const stamp = `${d.getFullYear()}-${z(d.getMonth() + 1)}-${z(d.getDate())} ${z(d.getHours())}.${z(d.getMinutes())}.${z(d.getSeconds())}`
  post('screenshot', p.id, stamp)
}
function screenshotFailed() {
  inform('Screenshot non riuscito', 'La pagina non si è lasciata catturare. Riprova a caricamento finito.')
}

// Contenuti protetti (Spotify, Netflix…) che il motore non riproduce: su Linux
// WebKitGTK non ha Widevine. L'avviso propone un browser installato che li riproduce.
let drmTab = 0
function drmBlocked(pageId, system, browser) {
  const p = pages.find((x) => x.id === pageId)
  if (!p || p.id !== id) return
  drmTab = pageId
  const text = document.body.classList.contains('os-linux')
    ? 'Questo sito usa contenuti protetti (DRM Widevine), che il motore WebKit di Linux non riproduce.'
    : 'Questo sito usa contenuti protetti che il motore non riesce a riprodurre.'
  if (!browser) return features.notice(text + ' Installa Brave, Chrome o Firefox per aprirlo.', [])
  features.notice(text, [
    [
      'Apri in ' + browser,
      () => {
        send('openElsewhere', tabUrl(p) || p.url)
        drmClosed()
      },
    ],
  ])
}
// L'avviso riguarda una sola scheda: cambiando scheda o sito sparisce.
function drmClosed(next) {
  if (!drmTab || (next && next === drmTab)) return
  drmTab = 0
  features.closeNotice()
}
