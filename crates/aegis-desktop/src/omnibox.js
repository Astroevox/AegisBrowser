// Suggerimenti della barra degli indirizzi e della ricerca della nuova scheda:
// completamento in linea, ricerca, siti aperti, preferiti e cronologia con
// le loro icone, ricerche già fatte. Sostituisce l'elenco di sistema.
const omnibox = (() => {
  const most = 8
  // Id fissi: riga i → i, la sua X → 100 + i. Così il pannello nativo,
  // creato una volta sola, resta valido mentre l'elenco cambia.
  const removeBase = 100
  const removeIds = Array.from({ length: most }, (_, i) => removeBase + i)
  let state = null
  let blurTimer = 0
  let skipSelect = false

  // Indirizzo da mostrare: senza https://, www. e barra finale.
  function display(u) {
    try {
      const url = new URL(u)
      const host = url.hostname.replace(/^www\./, '')
      const rest = (url.pathname + url.search).replace(/\/$/, '')
      return host + (url.port ? ':' + url.port : '') + rest
    } catch {
      return u
    }
  }
  function same(a, b) {
    return display(a).toLowerCase() === display(b).toLowerCase()
  }
  // Testo cercato in una pagina di risultati dei motori conosciuti.
  function searchOf(u) {
    try {
      const url = new URL(u)
      const host = url.hostname.replace(/^www\./, '')
      const known =
        (host === 'google.com' || /^google\.[a-z.]+$/.test(host)) &&
        url.pathname === '/search'
          ? true
          : host === 'duckduckgo.com'
            ? true
            : host === 'bing.com' && url.pathname === '/search'
      const term = known && url.searchParams.get('q')
      return term ? term.trim().slice(0, 200) : ''
    } catch {
      return ''
    }
  }
  // Pagine d'errore salvate in cronologia: non si suggeriscono.
  function broken(title) {
    return /^(404|403|500|502|503)\b|not found|pagina non trovata|non disponibile/i.test(
      title || '',
    )
  }

  function score(x, term) {
    const shown = display(x.url).toLowerCase()
    const host = shown.split(/[/:?]/)[0]
    const title = (x.title || '').toLowerCase()
    if (host.startsWith(term)) return 100
    if (shown.startsWith(term)) return 95
    // it.wikipedia.org con «wiki»: conta l'inizio di ogni parte del nome.
    if (host.split('.').some((part) => part.startsWith(term))) return 92
    if (host.includes(term)) return 60
    if (title.split(/[^\p{L}\p{N}]+/u).some((w) => w && w.startsWith(term)))
      return 50
    if (title.includes(term)) return 40
    if (shown.includes(term)) return 30
    return 0
  }

  function candidates(term) {
    const found = new Map()
    const add = (x, bonus, kind) => {
      if (!x || !web(x.url) || broken(x.title) || searchOf(x.url)) return
      const base = score(x, term)
      if (!base) return
      const key = display(x.url).toLowerCase()
      const value = base + bonus
      const old = found.get(key)
      if (!old || old.value < value)
        found.set(key, { url: x.url, title: x.title || '', value, kind })
    }
    pages.forEach((x) => add(x, 8, 'tab'))
    saved.forEach((x) => add(x, 6, 'saved'))
    recent.forEach((x, i) => add(x, Math.max(0, 10 - i / 25), 'history'))
    shortcuts.forEach((x) => add(x, 4, 'saved'))
    return [...found.values()].sort((a, b) => b.value - a.value)
  }
  function pastSearches(term) {
    const seen = new Set()
    const out = []
    for (const x of recent) {
      const s = searchOf(x.url)
      const key = s.toLowerCase()
      if (!s || seen.has(key) || !key.startsWith(term) || key === term) continue
      seen.add(key)
      out.push(s)
      if (out.length === 2) break
    }
    return out
  }

  function build(typed) {
    const term = typed.trim().toLowerCase()
    const matches = candidates(term)
    const rows = []
    const site = (m) => ({
      kind: 'site',
      title: m.title || display(m.url),
      url: m.url,
      shown: display(m.url),
      ...siteMark(m.url),
      removable: m.kind === 'history',
    })
    const best = matches[0]?.value >= 90 ? matches.shift() : null
    if (best) rows.push(site(best))
    rows.push({ kind: 'search', title: typed.trim(), engine })
    // Un indirizzo scritto a mano che nessuna pagina conosciuta copre.
    const target = normalizeAddress(typed)
    const isSearch = Object.values(engines).some((e) => target.startsWith(e))
    if (target && !isSearch && !(best && same(best.url, target)))
      rows.splice(best ? 1 : 0, 0, {
        kind: 'url',
        title: display(target),
        url: target,
        shown: display(target),
        ...siteMark(target),
      })
    for (const s of pastSearches(term))
      rows.push({ kind: 'past', title: s, removable: true })
    for (const m of matches) {
      if (rows.length >= most) break
      if (rows.some((r) => r.url && same(r.url, m.url))) continue
      rows.push(site(m))
    }
    return { rows: rows.slice(0, most), best }
  }

  // Ciò che il pannello disegna: nessuna funzione, solo dati.
  function model() {
    return {
      term: state.typed.trim(),
      selected: state.selected,
      rows: state.rows.map((r, i) => ({
        id: i,
        remove: r.removable ? removeBase + i : null,
        kind: r.kind,
        title: r.title,
        shown: r.shown || '',
        engine: r.engine || '',
        image: r.image || null,
        mark: r.mark || null,
        letter: r.letter || null,
      })),
    }
  }

  function run(row) {
    const field = state?.field || addr
    close()
    if (!row) return
    if (row.kind === 'search') go(row.title, field)
    else if (row.kind === 'past') go(row.title, field)
    else go(row.url, field)
    if (field === q) q.value = ''
  }

  function forget(row) {
    if (!row?.removable) return
    if (row.kind === 'past') {
      const key = row.title.toLowerCase()
      recent = recent.filter((x) => searchOf(x.url).toLowerCase() !== key)
    } else {
      recent = recent.filter((x) => !same(x.url, row.url))
      closed = closed.filter((x) => !same(x.url, row.url))
    }
    saveHistory()
    if (current()?.library === 'recent') showState()
    refresh(state.typed, false)
  }

  function actions() {
    const list = []
    state.rows.forEach((row, i) => {
      list[i] = () => run(row)
      list[removeBase + i] = () => forget(row)
    })
    return list
  }

  function place(field) {
    const box = (field === addr ? $('#location') : $('#search')).getBoundingClientRect()
    return {
      x: Math.round(box.left),
      y: Math.round(box.bottom + 4),
      width: Math.round(box.width),
    }
  }

  // Righe da 40 px, 6 px di margine sopra e sotto, 1 px di bordo.
  function height(count) {
    return 14 + count * 40
  }
  // Nel campo, l'icona della riga scelta: il sito che si aprirà o la ricerca.
  function statusIcon() {
    if (state?.field !== addr) return
    const row = state.rows[state.selected]
    $('#statusIcon').replaceChildren(
      row && (row.kind === 'site' || row.kind === 'url')
        ? markElement(row)
        : icon(row?.kind === 'past' ? 'history' : 'search'),
    )
  }

  function sync() {
    if (!state) return
    statusIcon()
    const data = model()
    if (!menuActive || menuActive.token !== state.token) {
      const where = place(state.field)
      const m = panel('omnibox', {
        ...where,
        passive: true,
        height: height(data.rows.length),
        keep: removeIds,
        extra: data,
      })
      m.show()
      state.token = menuActive?.token
      if (!menuActive) return
    }
    menuActive.actions = actions()
    menuActive.keep = removeIds
    menuActive.passive = true
    const size = height(data.rows.length)
    if (menuActive.external)
      send(
        'panelSync',
        JSON.stringify({ token: menuActive.token, state: { ...data, height: size } }),
      )
    else sheet.syncOmnibox?.(data)
  }

  function close() {
    clearTimeout(blurTimer)
    if (!state) return
    const token = state.token
    if (state.field === addr)
      $('#statusIcon').replaceChildren(icon(current()?.url ? 'globe' : 'search'))
    state = null
    if (menuActive && menuActive.token === token) dismiss()
  }

  function refresh(typed, complete) {
    const field = state?.field || document.activeElement
    if (!typed.trim() || !$('#suggestFlag').checked) return close()
    const { rows, best } = build(typed)
    prefetch(rows[0])
    state = {
      ...(state || {}),
      field,
      typed,
      rows,
      best,
      selected: 0,
      completed: false,
    }
    // Completamento in linea: il resto dell'indirizzo resta selezionato.
    const shown = best ? display(best.url) : ''
    if (
      complete &&
      best &&
      shown.toLowerCase().startsWith(typed.toLowerCase()) &&
      shown.length > typed.length &&
      !/\s/.test(typed)
    ) {
      field.value = typed + shown.slice(typed.length)
      field.setSelectionRange(typed.length, field.value.length)
      state.completed = true
    }
    sync()
  }

  // Il motore risolve in anticipo il nome della prima proposta: un sito già
  // visitato o salvato, oppure il motore di ricerca. Mai un nome solo scritto.
  let prefetched = ''
  function prefetch(row) {
    let host = ''
    try {
      if (row?.kind === 'site') host = new URL(row.url).hostname
      else if (row?.kind === 'search' || row?.kind === 'past') host = new URL(engines[engine]).hostname
    } catch {}
    if (!host || host === prefetched || aegisMode === 'private') return
    prefetched = host
    send('prefetch', host)
  }

  function input(field, e) {
    field.setCustomValidity('')
    state = state && state.field === field ? state : { field }
    const typed = field.value
    const adding = !!e?.inputType?.startsWith('insert') && !e.isComposing
    refresh(typed, adding && field.selectionStart === field.value.length)
  }

  function move(delta) {
    const count = state.rows.length
    state.selected = (state.selected + delta + count) % count
    const row = state.rows[state.selected]
    const field = state.field
    // Il campo mostra la riga scelta, come nei browser più diffusi.
    field.value =
      row.kind === 'search' || row.kind === 'past'
        ? row.title
        : state.selected === 0
          ? state.typed
          : display(row.url)
    state.completed = false
    sync()
  }

  function keydown(field, e) {
    if (!state || state.field !== field) return
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      move(e.key === 'ArrowDown' ? 1 : -1)
    } else if (e.key === 'Enter' && !e.isComposing) {
      e.preventDefault()
      e.stopPropagation()
      const row = state.rows[state.selected]
      // Prima riga senza completamento: vale ciò che c'è scritto nel campo.
      if (row && (state.selected > 0 || state.completed)) run(row)
      else {
        const value = field.value
        close()
        if (go(value, field) && field === q) q.value = ''
      }
    } else if (e.key === 'Escape') {
      e.preventDefault()
      e.stopPropagation()
      field.value = state.typed
      close()
    } else if (e.key === 'Delete' && e.shiftKey) {
      const row = state.rows[state.selected]
      if (row?.removable) {
        e.preventDefault()
        forget(row)
      }
    } else if (e.key === 'Backspace' && state.completed) {
      // Toglie solo il completamento, non l'ultima lettera scritta.
      e.preventDefault()
      field.value = state.typed
      state.completed = false
      refresh(state.typed, false)
    }
  }

  for (const field of [addr, q]) {
    field.removeAttribute('list')
    field.setAttribute('autocomplete', 'off')
    field.setAttribute('role', 'combobox')
    field.setAttribute('aria-autocomplete', 'both')
    field.addEventListener('input', (e) => input(field, e))
    field.addEventListener('keydown', (e) => keydown(field, e), true)
    field.addEventListener('focus', () => {
      clearTimeout(blurTimer)
      if (skipSelect) {
        skipSelect = false
        const end = field.value.length
        setTimeout(() => field.setSelectionRange(end, end))
      }
    })
    // Il clic su una riga del pannello arriva subito dopo la perdita del focus.
    field.addEventListener('blur', () => {
      clearTimeout(blurTimer)
      blurTimer = setTimeout(() => {
        if (state?.field === field && document.activeElement !== field) close()
      }, 300)
    })
  }

  return {
    close,
    isOpen: () => !!state,
    // Righe mostrate adesso: le legge la diagnostica.
    rows: () => state?.rows || [],
    // Dopo il clic su una X del pannello nativo il focus torna alla barra.
    keepTyping() {
      clearTimeout(blurTimer)
      skipSelect = true
    },
  }
})()
