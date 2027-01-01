function usePackageIcon(button, src) {
  if (
    typeof src !== 'string' ||
    !/^data:image\/png;base64,[A-Za-z0-9+/=]+$/.test(src) ||
    src.length > 17000
  )
    return
  const img = elem('img', 'packageIcon')
  img.alt = ''
  img.onerror = () => img.replaceWith(icon('extensions'))
  img.src = src
  button.querySelector('svg')?.replaceWith(img)
}
// Icona di un sito: immagine vera, logo disegnato o iniziale. Serve anche ai
// pannelli sopra la pagina, che non vedono la cache della barra.
function markElement(m) {
  if (
    typeof m?.image === 'string' &&
    /^data:image\/png;base64,[A-Za-z0-9+/=]+$/.test(m.image)
  ) {
    const img = elem('img', 'favicon')
    img.alt = ''
    img.src = m.image
    return img
  }
  return m?.mark ? icon(m.mark) : elem('i', 'letter', m?.letter || '?')
}
function renderPanel(root, data, emit) {
  root.dataset.panel = data.type
  root.removeAttribute('role')
  root.removeAttribute('aria-label')
  root.removeAttribute('data-passive')
  root.replaceChildren()
  root.scrollTop = 0
  function entry(r) {
    if (r.type === 'line') {
      root.append(elem('hr'))
      return
    }
    if (r.type === 'zoom') {
      const row = elem('div', 'zoomRow')
      row.append(icon('zoom'), elem('span', '', 'Zoom'))
      for (let i = 0; i < 3; i++) {
        let b = btn(
          ['Riduci', 'Ripristina zoom', 'Ingrandisci'][i],
          ['minus', 'zoom', 'plus'][i],
          () => emit(r.ids[i]),
        )
        if (i === 1) b.textContent = r.value + '%'
        b.disabled =
          r.disabled ||
          (i === 0 && r.value <= 50) ||
          (i === 2 && r.value >= 300)
        row.append(b)
      }
      root.append(row)
      return
    }
    const b = btn(r.text, r.icon, () => emit(r.id))
    b.append(elem('span', '', r.text))
    if (r.hint) b.append(elem('kbd', '', r.hint))
    b.disabled = r.disabled
    root.append(b)
  }
  if (data.type === 'omnibox') {
    root.setAttribute('role', 'listbox')
    root.setAttribute('aria-label', 'Suggerimenti')
    // Parti uguali al testo scritto in grassetto, il resto normale.
    const marked = (text, term, rest = false) => {
      const out = elem('span')
      const lower = text.toLowerCase()
      const t = term.toLowerCase()
      if (rest) {
        // Ricerca già fatta: in grassetto ciò che si aggiunge allo scritto.
        const cut = lower.startsWith(t) ? t.length : 0
        out.append(text.slice(0, cut), elem('b', '', text.slice(cut)))
        return out
      }
      let at = 0
      while (t) {
        const i = lower.indexOf(t, at)
        if (i < 0) break
        out.append(text.slice(at, i), elem('b', '', text.slice(i, i + t.length)))
        at = i + t.length
      }
      out.append(text.slice(at))
      return out
    }
    root.syncOmnibox = (d) => {
      root.replaceChildren()
      for (const [i, r] of d.rows.entries()) {
        const row = elem('div', 'omniRow')
        row.dataset.kind = r.kind
        row.setAttribute('role', 'option')
        row.setAttribute('aria-selected', String(i === d.selected))
        row.classList.toggle('selected', i === d.selected)
        const symbol = elem('span', 'omniIcon')
        symbol.append(
          r.kind === 'search'
            ? icon('search')
            : r.kind === 'past'
              ? icon('history')
              : markElement(r),
        )
        const text = elem('span', 'omniText')
        if (r.kind === 'search') {
          text.append(
            elem('span', 'omniTitle', r.title),
            elem('span', 'omniHint', ' - Ricerca ' + r.engine),
          )
        } else if (r.kind === 'past') {
          text.append(marked(r.title, d.term, true))
          text.firstChild.className = 'omniTitle'
        } else {
          const title = marked(r.title, d.term)
          title.className = 'omniTitle'
          text.append(title)
          if (r.shown && r.shown !== r.title) {
            const url = marked(r.shown, d.term)
            url.className = 'omniUrl'
            text.append(elem('span', 'omniHint', ' - '), url)
          }
        }
        row.append(symbol, text)
        row.title = r.shown || r.title
        // Alla pressione: il focus resta nel campo e la scelta arriva prima del blur.
        row.onpointerdown = (e) => {
          if (e.button) return
          e.preventDefault()
          emit(r.id)
        }
        if (Number.isInteger(r.remove)) {
          const x = btn('Rimuovi dai suggerimenti', 'close', null)
          x.className = 'omniRemove'
          x.tabIndex = -1
          x.onpointerdown = (e) => {
            e.preventDefault()
            e.stopPropagation()
            emit(r.remove)
          }
          row.append(x)
        }
        root.append(row)
      }
    }
    root.syncOmnibox(data.extra)
    return
  }
  if (data.type === 'preview') {
    const card = elem('div', 'previewCard')
    const { title, url, image } = data.extra
    if (/^data:image\/jpeg;base64,[A-Za-z0-9+/=]+$/.test(image)) {
      const img = elem('img')
      img.alt = ''
      img.src = image
      card.append(img)
    }
    card.append(elem('strong', '', title), elem('small', '', url))
    root.append(card)
    return
  }
  if (data.type === 'downloads') {
    root.setAttribute('role', data.passive ? 'status' : 'dialog')
    root.setAttribute('aria-label', 'Download recenti')
    if (data.passive) root.dataset.passive = ''
    else {
      const heading = elem('h3', '', 'Download recenti')
      heading.append(btn('Chiudi', 'close', () => emit(-1)))
      root.append(heading)
    }
    const list = elem('div', 'downloadRows')
    root.append(list)
    let rows = []
    root.syncDownloads = (items) => {
      // Durante il trasferimento il pulsante sotto il mouse deve restare lo stesso.
      if (
        items.length &&
        items.length === rows.length &&
        items.every(
          (x, i) =>
            x.action === rows[i].action &&
            x.name === rows[i].name &&
            x.state === rows[i].state,
        )
      ) {
        items.forEach((item, i) => {
          const row = list.children[i]
          row.querySelector('small').textContent = item.status
          const progress = row.querySelector('progress')
          if (!progress) return
          if (item.percent === null) progress.removeAttribute('value')
          else progress.value = item.percent
        })
        return
      }
      rows = items
      const focused = list.contains(document.activeElement)
        ? document.activeElement.dataset.action
        : null
      list.replaceChildren()
      if (!items.length)
        list.append(elem('p', 'noDownloads', 'Nessun download.'))
      for (const item of items) {
        const row = elem('div', 'downloadRow')
        row.dataset.state = item.state
        const image = /\.(png|jpe?g|gif|webp|avif|svg)$/i.test(item.name)
        const symbol = elem('div', 'downloadSymbol')
        symbol.append(icon(image ? 'photo' : 'file'))
        const text = elem('div', 'downloadInfo')
        const name = elem('div', 'ellipsis', item.name)
        name.title = item.name
        name.dir = 'auto'
        text.append(name, elem('small', '', item.status))
        if (item.state === 'running') {
          const progress = elem('progress')
          progress.max = 100
          if (item.percent !== null) progress.value = item.percent
          progress.setAttribute('aria-label', item.name)
          text.append(progress)
        }
        row.append(symbol, text)
        if (Number.isInteger(item.action)) {
          const done = item.state === 'done'
          const button = btn(
            done ? 'Mostra nella cartella' : 'Annulla download',
            done ? 'folder' : 'close',
            () => emit(item.action),
          )
          button.dataset.action = item.action
          row.append(button)
        }
        list.append(row)
      }
      if (focused) {
        const action = list.querySelector('[data-action="' + focused + '"]')
        ;(action || root.querySelector('h3 button'))?.focus({
          preventScroll: true,
        })
      }
    }
    root.syncDownloads(data.extra.rows)
    if (!data.passive) {
      const all = btn('Mostra tutti i download', 'history', () =>
        emit(data.extra.history),
      )
      all.className = 'allDownloads'
      all.append(
        elem('span', '', 'Mostra tutti i download'),
        elem('kbd', '', 'Ctrl+J'),
      )
      root.append(all)
      root.querySelector('button').focus({ preventScroll: true })
    }
  } else if (data.type === 'addons') {
    const wrap = elem('div', 'addonList')
    const search = elem('label', 'filter'),
      box = elem('input'),
      empty = elem('p', 'translateHint', 'Nessun risultato')
    search.append(icon('search'), box)
    // Su Linux e macOS ci sono solo gli strumenti di Aegis.
    const heading = data.extra?.heading || 'Estensioni'
    box.placeholder = 'Cerca ' + heading.toLowerCase()
    box.setAttribute('aria-label', box.placeholder)
    root.append(elem('h3', '', heading), search, wrap)
    const entries = data.items
      .filter((r) => Number.isInteger(r.pin))
      .map((r) => {
        const row = elem('div', 'addonRow')
        const main = btn(r.text, r.icon, () => emit(r.id))
        const title = elem('span', '', r.text),
          detail = elem('small')
        title.append(detail)
        main.append(title)
        const pin = btn('Fissa', 'tack', () => emit(r.pin))
        row.append(main, pin)
        if (r.local) {
          row.classList.add('localRow')
          usePackageIcon(main, r.image)
          row.append(btn('Dettagli · ' + r.text, 'more', () => emit(r.details)))
        }
        wrap.append(row)
        return { main, pin, detail, r, row }
      })
    root.syncAddons = (state) =>
      entries.forEach(({ main, pin, detail, r }, i) => {
        const active = !!(state.mask & (1 << (r.index ?? i))),
          fixed = state.pins.includes(r.local ?? r.index ?? i)
        if (r.local) {
          detail.textContent = state.profile
            ? 'Attiva in questa scheda'
            : 'Attiva nelle nuove schede'
        } else if (r.action) {
          main.disabled = !state.onPage && !r.available
          detail.textContent = main.disabled
            ? 'Apri una pagina web'
            : 'Su richiesta'
        } else {
          main.disabled = state.disabled
          main.setAttribute('aria-pressed', String(active))
          main.title = main.ariaLabel =
            (active ? 'Disattiva ' : 'Attiva ') + r.text
          detail.textContent = state.disabled
            ? 'Non disponibile'
            : active
              ? 'Attiva'
              : 'Disattivata'
        }
        pin.title = pin.ariaLabel =
          (fixed ? 'Stacca dalla barra · ' : 'Fissa nella barra · ') + r.text
        pin.setAttribute('aria-pressed', String(fixed))
      })
    root.syncAddons(data.extra)
    wrap.append(empty)
    empty.hidden = true
    box.oninput = () => {
      const term = box.value.toLowerCase().trim()
      let matches = 0
      for (const { row, r } of entries) {
        row.hidden = !r.text.toLowerCase().includes(term)
        if (!row.hidden) matches++
      }
      empty.hidden = matches !== 0
      wrap.scrollTop = 0
    }
    box.onkeydown = (e) => {
      if (e.key === 'Enter')
        wrap
          .querySelector('.addonRow:not([hidden]) button:first-child:enabled')
          ?.click()
    }
    data.items.slice(entries.length).forEach(entry)
    root.querySelector('button:enabled')?.focus({ preventScroll: true })
  } else if (data.type === 'utility') {
    root.append(elem('h3', '', data.extra.title))
    if (data.extra.note)
      root.append(elem('p', 'translateHint', data.extra.note))
    if (data.extra.matrix) {
      const size = data.extra.matrix.length
      const canvas = elem('canvas'),
        mult = Math.max(1, Math.floor(248 / (size + 8)))
      canvas.width = canvas.height = (size + 8) * mult
      const c = canvas.getContext('2d')
      c.fillStyle = 'white'
      c.fillRect(0, 0, canvas.width, canvas.height)
      c.fillStyle = 'black'
      data.extra.matrix.forEach((row, y) => {
        for (let x = 0; x < size; x++)
          if (row[x] === '1')
            c.fillRect((x + 4) * mult, (y + 4) * mult, mult, mult)
      })
      root.append(canvas)
    }
    if (data.extra.copy) {
      const input = elem('textarea')
      input.readOnly = true
      input.value = data.extra.copy
      input.setAttribute('aria-label', 'Indirizzo pulito')
      const button = elem('button', 'primary', 'Copia indirizzo')
      button.onclick = async () => {
        input.focus()
        input.select()
        let copied = false
        try {
          copied = document.execCommand('copy')
        } catch {}
        if (!copied)
          try {
            await navigator.clipboard.writeText(input.value)
            copied = true
          } catch {}
        button.textContent = copied ? 'Copiato' : 'Premi Ctrl+C'
      }
      root.append(input, button)
    }
    if (data.extra.memo !== undefined) {
      const input = elem('textarea')
      input.id = 'memo'
      input.maxLength = 5000
      input.setAttribute('aria-label', 'Nota del sito')
      input.value = data.extra.memo
      root.append(input)
      input.focus()
    }
    data.items.forEach(entry)
  } else if (data.type === 'passwords') {
    renderPasswords(root, data, emit)
  } else if (data.type === 'languages') {
    root.append(elem('h3', '', data.extra.title))
    root.append(elem('p', 'translateHint', data.extra.note))
    data.items.forEach(entry)
    root.querySelector('button:enabled')?.focus({ preventScroll: true })
  } else if (data.type === 'search') {
    let label = elem('label', 'filter'),
      input = elem('input'),
      rows = elem('div')
    const palette = !!data.extra?.palette
    input.placeholder = data.extra?.placeholder || 'Cerca una scheda'
    input.setAttribute('aria-label', input.placeholder)
    input.id = 'tabquery'
    rows.id = 'findRows'
    label.append(icon('search'), input)
    root.append(label, rows)
    function filter() {
      rows.replaceChildren()
      // Ogni parola scritta deve comparire; la palette mostra al massimo 60 righe.
      const words = input.value.trim().toLowerCase().split(/\s+/).filter(Boolean)
      let shown = 0
      for (let item of data.items) {
        const text = (item.text + ' ' + item.url).toLowerCase()
        if (!words.every((w) => text.includes(w))) continue
        if (palette && ++shown > 60) break
        let b = btn(item.text, item.icon, () => emit(item.id)),
          s = elem('span', '', item.text)
        s.append(elem('small', '', item.url || 'Aegis'))
        b.append(s)
        b.classList.toggle('selected', item.selected)
        rows.append(b)
      }
      if (!rows.childElementCount)
        rows.append(elem('div', 'empty', palette ? 'Nessun risultato' : 'Nessuna scheda trovata'))
    }
    input.oninput = filter
    input.onkeydown = (e) => {
      if (e.key === 'Enter') {
        e.preventDefault()
        rows.querySelector('button')?.click()
      }
    }
    filter()
    input.focus()
  } else {
    data.items.forEach(entry)
    root.querySelector('button:enabled')?.focus({ preventScroll: true })
  }
  root.onkeydown = (e) => {
    if (e.key === 'Escape') {
      e.preventDefault()
      e.stopPropagation()
      emit(-1)
      return
    }
    if (['ArrowDown', 'ArrowUp', 'Tab'].includes(e.key)) {
      e.preventDefault()
      e.stopPropagation()
      if (e.target.matches('textarea') && e.key !== 'Tab') return
      const rows = [
        ...root.querySelectorAll('textarea,input,button:enabled'),
      ].filter((el) => el.offsetWidth)
      const delta =
        e.key === 'ArrowUp' || (e.key === 'Tab' && e.shiftKey) ? -1 : 1
      rows[
        (rows.indexOf(document.activeElement) + delta + rows.length) %
          rows.length
      ]?.focus()
    }
  }
}
