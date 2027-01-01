// Aspetto e funzioni aggiuntive: margini, schede verticali, barra dei preferiti,
// gruppi, schermo diviso, pannello laterale, temi, nuova scheda, scudo,
// importazione, lettura vocale e sincronizzazione.
const studio = (() => {
  const RAIL = 220,
    NARROW = 52,
    SIDE = 360,
    SIDE_MIN = 280,
    SIDE_MAX = 1000
  // Siti del pannello laterale. «Note» resta sempre per primo; gli altri si
  // aggiungono e si tolgono dalle impostazioni.
  const SIDE_DEFAULTS = [
    { name: 'Discord', url: 'https://discord.com/app' },
    { name: 'WhatsApp', url: 'https://web.whatsapp.com/' },
    { name: 'Telegram', url: 'https://web.telegram.org/' },
    { name: 'YouTube Music', url: 'https://music.youtube.com/' },
  ]
  const ZOOMS = ['auto', '0.5', '0.67', '0.75', '0.8', '0.9', '1', '1.1', '1.25']
  function sideSites() {
    const list = read('sideSites', null)
    if (!Array.isArray(list)) return SIDE_DEFAULTS.map((x) => ({ ...x, zoom: 'auto' }))
    return list
      .filter(
        (x) =>
          x &&
          typeof x.name === 'string' &&
          x.name.trim() &&
          x.name !== 'Note' &&
          typeof x.url === 'string' &&
          /^https:\/\//i.test(x.url),
      )
      .slice(0, 20)
      .map((x) => ({
        name: x.name.trim().slice(0, 30),
        url: x.url,
        zoom: ZOOMS.includes(x.zoom) ? x.zoom : 'auto',
      }))
  }
  const sideSite = (name) => sideSites().find((x) => x.name === name)
  // Larghezza scelta trascinando il bordo, sempre con spazio per la pagina.
  function sideWidth() {
    const room = Math.max(SIDE_MIN, Math.min(SIDE_MAX, innerWidth - 400))
    const chosen = Number(read('sideWidth', SIDE)) || SIDE
    return Math.round(Math.min(room, Math.max(SIDE_MIN, chosen)))
  }
  let dragWidth = 0
  const COLORS = ['#3b82f6', '#22c55e', '#f59e0b', '#ef4444', '#a855f7', '#14b8a6']
  const look = {
    vertical: false,
    narrow: false,
    // La barra dei preferiti si vede subito sotto la barra degli indirizzi.
    bar: true,
    oled: false,
    accent: '',
    siteColor: true,
    preview: true,
    autofill: true,
    ...read('look', {}),
  }
  const thumbs = new Map()
  const collapsed = new Set()
  let split = null,
    sideApp = null,
    lastLayout = '',
    hover = null,
    sources = [],
    blocked = { page: 0, total: 0, top: [] },
    groupTab = null,
    cover = false

  function save(key, value) {
    const next = { ...look, [key]: value }
    if (!persist('look', next)) return
    look[key] = value
    apply()
  }

  // --- margini riservati alle viste delle pagine ---
  function insets() {
    return {
      left: look.vertical ? (look.narrow ? NARROW : RAIL) : 0,
      top: (look.bar ? 32 : 0) + features.noticeHeight(),
      right: sideApp === null ? 0 : dragWidth || sideWidth(),
      split,
      cover,
    }
  }
  function sendLayout() {
    const next = insets()
    for (const key of ['left', 'top', 'right'])
      document.documentElement.style.setProperty('--in-' + key, next[key] + 'px')
    const data = JSON.stringify(next)
    if (data !== lastLayout) {
      lastLayout = data
      send('layoutChange', data)
    }
  }

  function apply() {
    const body = document.body
    body.classList.toggle('vertical', look.vertical)
    body.classList.toggle('narrow', look.vertical && look.narrow)
    body.classList.toggle('oled', look.oled)
    const root = document.body.style
    if (/^#[0-9a-f]{6}$/i.test(look.accent)) {
      root.setProperty('--accent', look.accent)
      root.setProperty('--tint', look.accent + '33')
    } else {
      root.removeProperty('--accent')
      root.removeProperty('--tint')
    }
    sendLayout()
    drawBar()
    paintFrame()
  }

  // --- colore del sito ---
  function paintFrame() {
    const color = current()?.color
    const usable = look.siteColor && color && !current().library && CSS.supports('color', color)
    document.body.style.setProperty('--site', usable ? color : 'transparent')
    document.body.classList.toggle('tinted', !!usable)
  }

  // --- barra dei preferiti e cartelle ---
  function folders() {
    return [...new Set(saved.map((x) => x.folder).filter(Boolean))].sort()
  }
  // Nome breve: la parte del titolo che nomina il sito, altrimenti il dominio.
  function shortName(item) {
    let host = ''
    try {
      host = new URL(item.url).hostname.replace(/^www\./, '')
    } catch {}
    const labels = host.split('.')
    const generic = ['co', 'com', 'org', 'net', 'gov', 'edu', 'ac']
    let brand = labels.length > 1 ? labels.at(-2) : labels[0] || ''
    if (labels.length > 2 && generic.includes(brand)) brand = labels.at(-3)
    const parts = String(item.title || '')
      .split(/\s+[|\-–—·:]\s+/)
      .map((s) => s.trim())
      .filter(Boolean)
    const key = (s) => s.toLowerCase().replace(/[^a-z0-9]/g, '')
    const named = brand && parts.find((p) => key(p).includes(key(brand)))
    let name = named || (parts.length > 1 ? parts.at(-1) : parts[0]) || brand
    if (name.length > 16 && brand) name = brand[0].toUpperCase() + brand.slice(1)
    return name.length > 16 ? name.slice(0, 15) + '…' : name
  }
  function drawBar() {
    const bar = $('#bookmarkBar')
    bar.hidden = !look.bar
    bar.replaceChildren()
    if (!look.bar) return
    for (const name of folders()) {
      const b = btn(name, 'book', (event) => folderMenu(name, event.currentTarget))
      b.append(elem('span', '', name))
      bar.append(b)
    }
    for (const item of saved.filter((x) => !x.folder).slice(0, 40)) {
      const b = btn(item.title, 'globe', () => go(item.url))
      b.querySelector('svg').replaceWith(siteIcon(item.url))
      b.title = item.title + '\n' + item.url
      b.append(elem('span', '', shortName(item)))
      b.onauxclick = (e) => e.button === 1 && add(item.url)
      bar.append(b)
    }
    if (!bar.childElementCount)
      bar.append(elem('small', '', 'Salva una pagina con la stella per vederla qui.'))
  }
  function folderMenu(name, anchor) {
    const box = anchor.getBoundingClientRect()
    const m = panel('folder', { x: box.left, y: box.bottom + 2 })
    for (const item of saved.filter((i) => i.folder === name).slice(0, 14))
      m.item('globe', item.title, () => go(item.url))
    m.item('book', 'Apri tutti i preferiti', () => library('saved'))
    m.show()
  }

  // --- gruppi di schede ---
  function decorate() {
    let previous = ''
    for (const tab of [...tabs.querySelectorAll('.tab')]) {
      const p = pages.find((x) => x.id === Number(tab.dataset.id))
      if (!p) continue
      tab.classList.toggle('inSplit', !!split?.includes(p.id))
      const name = p.group?.name || ''
      if (name) {
        tab.classList.add('grouped')
        tab.style.setProperty('--group', p.group.color)
        if (name !== previous) {
          const label = elem('button', 'groupLabel', name)
          label.type = 'button'
          label.title = collapsed.has(name) ? 'Espandi gruppo' : 'Comprimi gruppo'
          label.style.setProperty('--group', p.group.color)
          label.onclick = () => {
            if (!collapsed.delete(name)) collapsed.add(name)
            draw()
          }
          tab.before(label)
        }
        tab.hidden = collapsed.has(name) && p !== current()
      }
      previous = name
    }
  }
  function setGroup(p, group) {
    if (!group) delete p.group
    else {
      p.group = group
      const others = pages.filter((x) => x !== p && x.group?.name === group.name)
      if (others.length) {
        others.forEach((x) => (x.group = group))
        pages.splice(pages.indexOf(p), 1)
        pages.splice(pages.indexOf(others.at(-1)) + 1, 0, p)
      }
    }
    draw()
    snapshot()
  }
  function askGroup(p) {
    groupTab = p
    $('#groupName').value = p.group?.name || ''
    $('#groupNames').replaceChildren(
      ...[...new Set(pages.map((x) => x.group?.name).filter(Boolean))].map(
        (name) => new Option(name),
      ),
    )
    $('#groupColor').value = p.group?.color || COLORS[0]
    showOverlay($('#groupDialog'))
  }

  // Le pagine coprono la barra: si nascondono finché il dialogo resta aperto.
  function showOverlay(dialog) {
    cover = true
    sendLayout()
    dialog.addEventListener(
      'close',
      () => {
        cover = false
        sendLayout()
      },
      { once: true },
    )
    dialog.showModal()
  }

  // --- schermo diviso ---
  function splitWith(p) {
    const first = current()
    if (!first.url || !p.url || p === first) return
    select(p.id)
    split = [first.id, p.id]
    select(first.id)
    clearIdle(p)
    sendLayout()
    draw()
  }
  function unsplit() {
    split = null
    sendLayout()
    draw()
    pages.forEach((p) => scheduleIdle(p))
  }
  function forget(ids) {
    if (split?.some((x) => ids.includes(x))) unsplit()
    ids.forEach((x) => thumbs.delete(x))
    leave()
  }

  function tabItems(menu, p) {
    menu.item('book', p.group ? 'Cambia gruppo…' : 'Aggiungi a un gruppo…', () => askGroup(p))
    if (p.group) menu.item('minus', 'Togli dal gruppo', () => setGroup(p, null))
    if (split?.includes(p.id)) menu.item('square', 'Chiudi schermo diviso', unsplit)
    else
      menu.item(
        'square',
        'Affianca alla scheda attiva',
        () => splitWith(p),
        p === current() || !p.url || !current().url || !!current().library,
      )
  }

  // --- anteprima al passaggio del puntatore ---
  function preview(tab) {
    const p = pages.find((x) => x.id === Number(tab.dataset.id))
    if (!p || !look.preview || menuActive || p === current()) return
    const box = tab.getBoundingClientRect()
    const token = ++menuSerial
    const image = thumbs.get(p.id) || ''
    const data = {
      token,
      type: 'preview',
      items: [],
      keep: [],
      left: Math.round(look.vertical ? box.right + 6 : box.left),
      top: Math.round(look.vertical ? box.top : 42),
      width: 270,
      height: image ? 216 : 66,
      dark: document.body.classList.contains('dark'),
      extra: { title: tabTitle(p), url: tabUrl(p), image },
    }
    if (current().url && !current().library) {
      hover = { token, native: true }
      send('panel', JSON.stringify(data))
    } else {
      const card = $('#hoverCard')
      renderPanel(card, data, () => {})
      card.style.left = data.left + 'px'
      card.style.top = data.top + 'px'
      card.hidden = false
      hover = { token, native: false }
    }
  }
  function leave() {
    clearTimeout(leave.timer)
    if (hover?.native) send('hidePanel', String(hover.token))
    $('#hoverCard').hidden = true
    hover = null
  }
  function thumbnail(key, data) {
    // Ridotta subito: in memoria resta solo l'immagine piccola.
    const image = new Image()
    image.onload = () => {
      const canvas = document.createElement('canvas')
      canvas.width = 270
      canvas.height = 150
      const scale = canvas.width / image.width
      canvas.getContext('2d').drawImage(image, 0, 0, canvas.width, image.height * scale)
      thumbs.set(key, canvas.toDataURL('image/jpeg', 0.7))
      if (thumbs.size > 40) thumbs.delete(thumbs.keys().next().value)
    }
    image.src = data
  }
  function visited(p) {
    send('pageColor')
    post('pageColor', p.id)
    setTimeout(() => {
      if (current() === p && !p.loading && !menuActive) post('thumb', p.id)
    }, 1500)
  }
  function pageColor(key, color) {
    const p = pages.find((x) => x.id === key)
    if (!p) return
    p.color = color
    paintFrame()
  }

  // --- pannello laterale ---
  function openSide(name) {
    const site = name === 'Note' ? null : sideSite(name)
    if (!site) name = 'Note'
    sideApp = name
    $('#side').hidden = false
    for (const b of $('#sideApps').children) {
      b.setAttribute('aria-pressed', String(b.dataset.app === name))
      if (b.dataset.app === name) b.scrollIntoView({ block: 'nearest', inline: 'nearest' })
    }
    $('#notes').hidden = name !== 'Note'
    sendLayout()
    if (site) send('sideZoom', site.zoom)
    send('side', site ? site.url : '')
    // Il sito tolto dal pannello può essere l'ultimo aperto.
    if (typeof siteDataCheck === 'function') siteDataCheck()
  }
  function drawSideApps() {
    const box = $('#sideApps')
    box.replaceChildren()
    // La rotellina verticale fa scorrere la striscia in orizzontale.
    box.onwheel = (e) => {
      if (!e.deltaY || box.scrollWidth <= box.clientWidth) return
      e.preventDefault()
      box.scrollLeft += e.deltaY
    }
    for (const name of ['Note', ...sideSites().map((x) => x.name)]) {
      const b = elem('button', '', name)
      b.type = 'button'
      b.dataset.app = name
      b.setAttribute('aria-pressed', String(name === sideApp))
      b.onclick = () => {
        persist('sideApp', name)
        openSide(name)
      }
      box.append(b)
    }
  }
  function saveSideSites(list) {
    if (!persist('sideSites', list)) return
    drawSideApps()
    renderSideSettings()
    // Il sito aperto è stato tolto o il suo zoom è cambiato.
    if (sideApp !== null) openSide(sideApp)
  }
  function renderSideSettings() {
    const box = $('#sideSites')
    if (!box) return
    const list = sideSites()
    box.replaceChildren(
      ...list.map((site, i) => {
        const row = elem('div', 'sideSiteRow')
        const name = elem('span', 'sideSiteName')
        name.append(siteIcon(site.url), elem('b', '', site.name))
        name.append(elem('small', '', site.url.replace(/^https:\/\//, '').replace(/\/$/, '')))
        const zoom = document.createElement('select')
        zoom.setAttribute('aria-label', 'Zoom di ' + site.name)
        for (const z of ZOOMS) {
          const o = document.createElement('option')
          o.value = z
          o.textContent = z === 'auto' ? 'Adatta' : Math.round(z * 100) + '%'
          zoom.append(o)
        }
        zoom.value = site.zoom
        zoom.onchange = () => {
          const next = sideSites()
          next[i] = { ...next[i], zoom: zoom.value }
          saveSideSites(next)
        }
        const remove = btn('Togli ' + site.name, 'close', () =>
          saveSideSites(sideSites().filter((_, j) => j !== i)),
        )
        remove.classList.add('outline')
        row.append(name, zoom, remove)
        return row
      }),
    )
    if (!list.length) box.append(elem('p', '', 'Nessun sito: resta solo «Note».'))
  }
  function addSideSite() {
    const name = $('#sideNewName').value.trim().slice(0, 30)
    const typed = $('#sideNewUrl').value.trim()
    const url = normalizeAddress(typed)
    const help = $('#sideNewHelp')
    const list = sideSites()
    if (!name || name === 'Note') return void (help.textContent = 'Scrivi un nome.')
    if (!/^https:\/\//i.test(url || ''))
      return void (help.textContent = 'Serve un indirizzo https valido.')
    if (list.some((x) => x.name.toLowerCase() === name.toLowerCase()))
      return void (help.textContent = 'C’è già un sito con questo nome.')
    if (list.length >= 20) return void (help.textContent = 'Al massimo 20 siti.')
    help.textContent = ''
    $('#sideNewName').value = $('#sideNewUrl').value = ''
    saveSideSites([...list, { name, url, zoom: 'auto' }])
  }
  // Trascinando la striscia a sinistra del pannello se ne cambia la larghezza.
  function sideGrip() {
    const grip = $('#sideGrip')
    let frame = 0
    grip.onpointerdown = (e) => {
      if (e.button !== 0) return
      e.preventDefault()
      try {
        grip.setPointerCapture(e.pointerId)
      } catch {}
      document.body.classList.add('sizingSide')
      dragWidth = sideWidth()
    }
    grip.onpointermove = (e) => {
      if (!dragWidth) return
      const room = Math.max(SIDE_MIN, Math.min(SIDE_MAX, innerWidth - 400))
      dragWidth = Math.round(Math.min(room, Math.max(SIDE_MIN, innerWidth - e.clientX)))
      frame ||= requestAnimationFrame(() => {
        frame = 0
        sendLayout()
      })
    }
    const end = () => {
      if (!dragWidth) return
      persist('sideWidth', dragWidth)
      dragWidth = 0
      document.body.classList.remove('sizingSide')
      sendLayout()
    }
    grip.onpointerup = grip.onpointercancel = end
    // Doppio clic: torna alla larghezza predefinita.
    grip.ondblclick = () => {
      persist('sideWidth', SIDE)
      sendLayout()
    }
  }
  function closeSide() {
    sideApp = null
    $('#side').hidden = true
    send('side', '')
    sendLayout()
    if (typeof siteDataCheck === 'function') siteDataCheck()
  }
  function toggleSide() {
    if (sideApp === null) openSide(String(read('sideApp', 'Note')))
    else closeSide()
  }

  // --- scudo e pannello privacy ---
  function stats(data) {
    blocked = data
    const count = $('#shieldCount')
    count.textContent = data.page > 99 ? '99+' : String(data.page)
    count.hidden = !data.page
    $('#blockedTotal').textContent = data.total
      ? data.total + ' richieste di tracciamento fermate da quando hai aperto Aegis'
      : ''
    if (current()?.library === 'privacy') renderPrivacy()
  }
  function shieldMenu() {
    const m = panel('shield', {
      x: $('#shield').getBoundingClientRect().right - 298,
      y: 83,
    })
    m.item('hide', blocked.page + ' bloccati su questa pagina', () => {}, true)
    if (shield.on) m.item('globe', shieldLabel(), toggleSiteShield, !current().url)
    m.item('settings', 'Impostazioni del sito…', () => site.menu(), !current().url)
    m.item('settings', 'Pannello privacy', () => library('privacy'))
    m.show()
  }
  function renderPrivacy() {
    $('#privacyTotal').textContent = String(blocked.total)
    const list = $('#privacyTop')
    list.replaceChildren(
      ...blocked.top.map(([domain, count]) => {
        const row = elem('div', 'row'),
          text = elem('span', 'ellipsis', domain)
        row.append(text, elem('time', '', String(count)))
        return row
      }),
    )
    if (!blocked.top.length) list.append(elem('div', 'empty', 'Ancora niente di bloccato.'))
  }

  // --- lettura vocale ---
  function speaking(key, on) {
    const p = pages.find((x) => x.id === key)
    if (p) p.speaking = on
    showSpeak()
  }
  function showSpeak() {
    const p = current(),
      b = $('#speak')
    b.hidden = !p?.url || !!p.library
    b.classList.toggle('marked', !!p?.speaking)
    b.title = p?.speaking ? 'Ferma la lettura' : 'Leggi ad alta voce'
    b.setAttribute('aria-label', b.title)
  }

  // --- importazione dei preferiti ---
  function renderImporter() {
    const list = $('#importList')
    list.replaceChildren(
      ...sources.map((source, index) => {
        const row = elem('div', 'row'),
          open = btn(source.label, 'book', () => send('bookmarkImport', String(index)))
        open.append(elem('span', 'ellipsis', source.label))
        row.append(open)
        return row
      }),
    )
    if (!sources.length)
      list.append(elem('div', 'empty', 'Nessun browser rilevato: usa il file HTML.'))
  }
  function imported(found) {
    const known = new Set(saved.map((x) => x.url))
    const fresh = []
    for (const item of found) {
      const url = web(item.url)
      if (!url || known.has(url)) continue
      known.add(url)
      fresh.push({ url, title: item.title || url, folder: item.folder || '' })
    }
    const next = [...saved, ...fresh]
    if (!persist('saved', next)) return
    saved = next
    $('#importStatus').textContent = fresh.length
      ? 'Importati ' + fresh.length + ' preferiti.'
      : 'Nessun preferito nuovo.'
    drawBar()
  }

  // --- sincronizzazione ---
  // Le modifiche si ricavano dal confronto con l'ultima copia sincronizzata:
  // ciò che manca diventa una cancellazione.
  function records(key, items) {
    const before = new Map((read('synced', {})[key] || []).map((x) => [x.id, x]))
    const now = Date.now()
    const out = items.map((item, order) => {
      const old = before.get(item.url)
      const data = {
        id: item.url,
        title: item.title,
        folder: item.folder || '',
        order,
      }
      const same =
        old && !old.deleted && ['title', 'folder', 'order'].every((k) => old[k] === data[k])
      before.delete(item.url)
      return { ...data, updated: same ? old.updated : now }
    })
    for (const old of before.values())
      out.push(old.deleted ? old : { id: old.id, deleted: true, updated: now })
    return out
  }
  function syncNow() {
    if (aegisMode) return
    $('#syncState').textContent = 'Sincronizzazione…'
    send(
      'syncNow',
      JSON.stringify({
        bookmarks: records('bookmarks', saved),
        shortcuts: records('shortcuts', shortcuts),
      }),
    )
  }
  function synced(result) {
    if (result.error) {
      $('#syncState').textContent = result.error
      return
    }
    const data = result.data || {}
    const live = (key) =>
      (data[key] || [])
        .filter((x) => !x.deleted && web(x.id))
        .sort((a, b) => a.order - b.order)
        .map((x) => ({
          url: web(x.id),
          title: String(x.title || x.id),
          folder: x.folder || '',
        }))
    const nextSaved = live('bookmarks'),
      nextShortcuts = live('shortcuts').slice(0, 6)
    if (!persist('saved', nextSaved) || !persist('shortcuts', nextShortcuts)) return
    persist('synced', data)
    saved = nextSaved
    shortcuts = nextShortcuts
    drawLinks()
    drawBar()
    showState()
    $('#syncState').textContent = 'Sincronizzato alle ' + new Date().toLocaleTimeString('it-IT')
  }
  function syncStatus(status) {
    const on = !!status.url
    $('#syncUrl').value = status.url || $('#syncUrl').value
    $('#syncOff').hidden = $('#syncRun').hidden = !on
    $('#syncState').textContent = status.error || (on ? 'Attiva.' : 'Non configurata.')
    if (on && !status.error && (status.ready || !syncStatus.started)) {
      syncStatus.started = true
      syncNow()
    }
  }

  // --- nuova scheda ---
  function clock() {
    const now = new Date()
    $('#clock').textContent = now.toLocaleTimeString('it-IT', {
      hour: '2-digit',
      minute: '2-digit',
    })
    $('#today').textContent = now.toLocaleDateString('it-IT', {
      weekday: 'long',
      day: 'numeric',
      month: 'long',
    })
  }
  function wallpaper() {
    const image = read('wallImage', '')
    const ok = /^data:image\/jpeg;base64,[A-Za-z0-9+/=]+$/.test(image)
    start.classList.toggle('custom', ok)
    start.style.backgroundImage = ok ? 'url(' + image + ')' : ''
    $('#wallClear').hidden = !ok
  }
  function chooseWallpaper(file) {
    const reader = new FileReader()
    reader.onload = () => {
      const image = new Image()
      image.onload = () => {
        const scale = Math.min(1, 1920 / image.width)
        const canvas = document.createElement('canvas')
        canvas.width = Math.round(image.width * scale)
        canvas.height = Math.round(image.height * scale)
        canvas.getContext('2d').drawImage(image, 0, 0, canvas.width, canvas.height)
        if (persist('wallImage', canvas.toDataURL('image/jpeg', 0.82))) wallpaper()
      }
      image.src = reader.result
    }
    reader.readAsDataURL(file)
  }
  function dragShortcuts() {
    let from = -1
    const index = (event) => [...links.children].indexOf(event.target.closest('.shortcut'))
    links.addEventListener('dragstart', (e) => (from = index(e)))
    links.addEventListener('dragover', (e) => e.preventDefault())
    links.addEventListener('drop', (e) => {
      e.preventDefault()
      const to = index(e)
      if (from < 0 || to < 0 || from >= shortcuts.length || to >= shortcuts.length) return
      const next = shortcuts.slice()
      next.splice(to, 0, next.splice(from, 1)[0])
      from = -1
      if (!persist('shortcuts', next)) return
      shortcuts = next
      drawLinks()
    })
  }

  // --- collegamento con il resto della barra ---
  function changed() {
    sendLayout()
    paintFrame()
    showSpeak()
    drawBar()
    const p = current()
    $('#shield').hidden = !p?.url || !!p.library
    if (p?.library === 'privacy') {
      send('stats')
      send('permissionList')
      renderPrivacy()
    }
    if (p?.library === 'importer') send('bookmarkSources')
    if (p?.library === 'saved') $('#importButton').hidden = false
    else $('#importButton').hidden = true
    if (p?.library) $('#datalistFolders').replaceChildren(...folders().map((n) => new Option(n)))
  }

  function init() {
    for (const [id, key] of [
      ['#verticalFlag', 'vertical'],
      ['#barFlag', 'bar'],
      ['#oledFlag', 'oled'],
      ['#siteColorFlag', 'siteColor'],
      ['#previewFlag', 'preview'],
      ['#autofillFlag', 'autofill'],
    ]) {
      $(id).checked = !!look[key]
      $(id).onchange = (e) => {
        save(key, e.target.checked)
        if (key === 'autofill') send('autofill', e.target.checked ? 'on' : 'off')
      }
    }
    $('#accent').value = look.accent || '#5b8def'
    $('#accent').oninput = (e) => save('accent', e.target.value)
    $('#accentReset').onclick = () => save('accent', '')
    $('#railToggle').onclick = () => save('narrow', !look.narrow)
    $('#listsFlag').checked = shield.lists !== false
    $('#listsFlag').onchange = (e) => {
      const next = { ...shield, lists: e.target.checked }
      if (!persist('shield', next)) return
      shield = next
      sendShield()
    }
    $('#wallPick').onchange = (e) => e.target.files[0] && chooseWallpaper(e.target.files[0])
    $('#wallClear').onclick = () => {
      localStorage.removeItem('aegis.wallImage')
      wallpaper()
    }
    drawSideApps()
    renderSideSettings()
    sideGrip()
    $('#sideNewAdd').onclick = addSideSite
    $('#sideNewUrl').onkeydown = (e) => e.key === 'Enter' && addSideSite()
    $('#sideReset').onclick = () => {
      persist('sideWidth', SIDE)
      saveSideSites(SIDE_DEFAULTS.map((x) => ({ ...x, zoom: 'auto' })))
      sendLayout()
    }
    addEventListener('resize', () => sideApp !== null && sendLayout())
    $('#sideClose').onclick = closeSide
    $('#sideToggle').onclick = toggleSide
    $('#notes').value = String(read('notes', ''))
    $('#notes').oninput = (e) => persist('notes', e.target.value)
    $('#shield').onclick = shieldMenu
    $('#speak').onclick = () => send('speak', current().speaking ? 'stop' : 'start')
    $('#importSettingsBookmarks').onclick = $('#importButton').onclick = () => library('importer')
    $('#importFile').onclick = () => send('bookmarkImport', 'file')
    $('#privacyPermissions').onclick = () => library('permissions')
    $('#syncSave').onclick = () => {
      const phrase = $('#syncPhrase').value
      if (phrase.length < 10) {
        $('#syncState').textContent = 'La frase deve avere almeno 10 caratteri.'
        return
      }
      $('#syncState').textContent = 'Preparazione della chiave…'
      send('syncSetup', JSON.stringify([$('#syncUrl').value.trim(), phrase]))
      $('#syncPhrase').value = ''
    }
    $('#syncRun').onclick = syncNow
    $('#syncOff').onclick = () => {
      localStorage.removeItem('aegis.synced')
      send('syncSetup', '')
    }
    $('#groupForm').onsubmit = (e) => {
      e.preventDefault()
      const name = $('#groupName').value.trim()
      $('#groupDialog').close()
      if (groupTab && pages.includes(groupTab)) {
        setGroup(groupTab, name ? { name, color: $('#groupColor').value } : null)
        select(groupTab.id)
      }
    }
    $('#groupCancel').onclick = () => $('#groupDialog').close()
    tabs.addEventListener('mouseover', (e) => {
      const tab = e.target.closest('.tab')
      if (!tab || tab === preview.over) return
      preview.over = tab
      leave()
      leave.timer = setTimeout(() => preview(tab), 550)
    })
    tabs.addEventListener('mouseleave', () => {
      preview.over = null
      leave()
    })
    tabs.addEventListener('mousedown', leave)
    dragShortcuts()
    wallpaper()
    clock()
    setInterval(clock, 10000)
    setInterval(() => {
      const p = current()
      if (p && ((p.url && !p.library) || p.library === 'privacy')) send('stats')
    }, 2000)
    apply()
    send('autofill', look.autofill ? 'on' : 'off')
    if (!aegisMode) send('syncSetup', 'status')
  }

  return {
    init,
    changed,
    decorate,
    tabItems,
    forget,
    visited,
    thumbnail,
    pageColor,
    speaking,
    stats,
    imported,
    synced,
    syncStatus,
    sources(list) {
      sources = list
      renderImporter()
    },
    sideFailed: closeSide,
    openSide,
    // Indirizzo del sito aperto nel pannello, vuoto con le note o a pannello chiuso.
    sideUrl: () => (sideApp && sideApp !== 'Note' ? sideSite(sideApp)?.url || '' : ''),
    sideSites,
    // Aggiunge un sito al pannello; falso se il nome c'è già o la lista è piena.
    addSide(name, url) {
      const list = sideSites()
      if (!/^https:\/\//i.test(url) || list.length >= 20) return false
      if (list.some((x) => x.name.toLowerCase() === name.toLowerCase() || x.url === url)) return false
      saveSideSites([...list, { name: name.slice(0, 30), url, zoom: 'auto' }])
      return true
    },
    // Un sito (non le note) è visibile nel pannello: è una vista sopra la barra.
    sideShown: () => sideApp !== null && sideApp !== 'Note' && !cover,
    inSplit: (key) => !!split?.includes(key),
    showOverlay,
    relayout: sendLayout,
    shortName,
    drawBar,
  }
})()
