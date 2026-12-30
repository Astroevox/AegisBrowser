// Blocco dei tracciatori, download, permessi, finestre e aggiornamenti.
// --- blocco pubblicità e tracciatori ---
let shield = read('shield', { on: true, off: [] })
if (typeof shield?.on !== 'boolean' || !Array.isArray(shield.off))
  shield = { on: true, off: [] }
function sendShield() {
  send('shield', JSON.stringify(shield))
}
function hostOf(url) {
  try {
    return new URL(url).hostname.replace(/^www\./, '')
  } catch {
    return ''
  }
}
function toggleSiteShield() {
  const host = hostOf(current().url)
  if (!host) return
  const off = shield.off.includes(host)
    ? shield.off.filter((x) => x !== host)
    : [...shield.off, host].slice(-200)
  const next = { ...shield, off }
  if (!persist('shield', next)) return
  shield = next
  sendShield()
  send('reload')
}
function shieldLabel() {
  return shield.off.includes(hostOf(current().url))
    ? 'Riattiva il blocco su questo sito'
    : 'Disattiva il blocco su questo sito'
}

// --- download ---
function downloadHistory() {
  const rows = aegisMode === 'private' ? [] : read('downloads', [])
  if (!Array.isArray(rows)) return []
  return rows
    .filter((x) => typeof x?.path === 'string' && typeof x.name === 'string')
    .slice(0, 200)
    .map((x) => (x.state === 'running' ? { ...x, state: 'failed' } : x))
}
let downloads = downloadHistory()
function saveDownloads() {
  // L'operazione nativa e il pulsante Annulla appartengono alla finestra di origine.
  if (aegisMode !== 'private')
    persist(
      'downloads',
      downloads.filter((x) => x.state !== 'running'),
    )
}
function downloadEvent(item) {
  const id = item.run + ':' + item.key
  const index = downloads.findIndex((x) => x.id === id)
  const previous = downloads[index]?.state
  const next = { ...item, id }
  // Il progresso non sposta la riga. Un file appena terminato torna in cima.
  if (index < 0) downloads.unshift(next)
  else if (previous !== item.state && item.state !== 'running') {
    downloads.splice(index, 1)
    downloads.unshift(next)
  } else downloads[index] = next
  if (item.state !== 'running') {
    let completed = 0
    downloads = downloads.filter(
      (x) => x.state === 'running' || ++completed <= 200,
    )
    saveDownloads()
  }
  refreshDownloads()
  if (
    (item.state === 'done' || item.state === 'failed') &&
    previous !== item.state &&
    (!menuActive || menuActive.passive) &&
    current() &&
    !current().library &&
    !$('dialog[open]')
  ) {
    $('#downloadButton').classList.add('fresh')
    downloadMenu(next)
  }
}
function refreshDownloads() {
  if (!updating) showDownloadActivity()
  menuActive?.refresh?.()
  if (current()?.library === 'downloads') renderDownloads()
}
function showDownloadActivity() {
  const active = downloads.filter((x) => x.state === 'running')
  // La barra rappresenta i byte complessivi di tutti i trasferimenti.
  const progress = active.some((x) => !(x.total > 0))
    ? null
    : downloadPercent({
        received: active.reduce((sum, x) => sum + x.received, 0),
        total: active.reduce((sum, x) => sum + x.total, 0),
      })
  const label = !active.length
    ? 'Download'
    : active.length > 1
      ? active.length +
        ' download in corso' +
        (progress === null ? '' : ' · ' + progress + '%')
      : 'Download in corso · ' + downloadStatus(active[0])
  downloadIndicator(label, active.length > 0, progress)
}
function downloadIndicator(label, running, progress) {
  const button = $('#downloadButton')
  button.title = label
  button.setAttribute('aria-label', label)
  button.classList.toggle('receiving', running)
  button.classList.toggle('indeterminate', running && progress === null)
  button.style.setProperty('--received', (progress ?? 0) + '%')
}
function downloadPercent(x) {
  return x.total > 0 && x.received >= 0
    ? Math.min(100, Math.floor((100 * x.received) / x.total))
    : null
}
function downloadSize(bytes) {
  if (!(bytes >= 0)) return ''
  if (bytes < 10240)
    return bytes.toLocaleString('it-IT', { useGrouping: true }) + ' B'
  const power = bytes < 1048576 ? 1 : bytes < 1073741824 ? 2 : 3
  return (
    (bytes / 1024 ** power).toLocaleString('it-IT', {
      maximumFractionDigits: 1,
    }) + [' B', ' KB', ' MB', ' GB'][power]
  )
}
// Scelta salvata nel programma, che la rimanda dopo ogni modifica.
function downloadConnections(count, failed) {
  $('#downloadConnections').value = String(count)
  $('#connectionsHelp').textContent = failed
    ? 'Scelta non salvata. Riprova.'
    : count > 1
      ? 'Se il server lo permette, i file più grandi di 2 MB si scaricano in ' +
        count +
        ' pezzi in parallelo. Altrimenti si usa una connessione sola.'
      : 'Ogni file si scarica con una connessione sola.'
}
function downloadStatus(x) {
  if (x.state === 'done')
    return [downloadSize(x.received), 'Fine'].filter(Boolean).join(' · ')
  if (x.state === 'failed') return 'Interrotto'
  if (x.state === 'cancelled') return 'Annullato'
  const lines = x.connections > 1 ? ' · ' + x.connections + ' connessioni' : ''
  return x.total > 0
    ? downloadPercent(x) + '% di ' + downloadSize(x.total) + lines
    : x.received > 0
      ? downloadSize(x.received) + ' · In corso'
      : 'In corso…'
}

function downloadAction(item) {
  if (item.state === 'done') return () => send('downloadReveal', item.path)
  if (item.state === 'running' && !document.body.classList.contains('lite'))
    return () => send('downloadCancel', String(item.key))
  return null
}

function downloadMenu(preview = null) {
  const button = $('#downloadButton')
  if (!preview) button.classList.remove('fresh')
  const point = {
    x: button.getBoundingClientRect().right - 332,
    y: Math.round(button.getBoundingClientRect().bottom + 5),
    passive: !!preview,
  }
  const menu = panel('downloads', point)
  const history = menu.push(() => library('downloads'))
  const actions = new Map()
  function rows() {
    const recent = preview ? [preview] : downloads.slice(0, 5)
    return recent.map((x) => {
      const key = x.id + ':' + x.state
      if (!actions.has(key)) {
        const action = downloadAction(x)
        if (action) actions.set(key, menu.push(action))
      }
      return {
        name: x.name,
        status: downloadStatus(x),
        state: x.state,
        percent: downloadPercent(x),
        action: actions.get(key),
      }
    })
  }
  point.extra = { rows: rows(), history }
  point.height = preview ? 76 : 96 + 62 * Math.max(1, point.extra.rows.length)
  if (!preview)
    point.refresh = () => {
      const { token, external } = menuActive
      if (external) send('panelSync', JSON.stringify({ token, state: rows() }))
      else sheet.syncDownloads(rows())
    }
  menu.show()
  if (preview) {
    const opened = menuActive
    opened.closeTimer = setTimeout(() => {
      if (opened === menuActive) dismiss()
    }, 5000)
  }
}
function renderDownloads() {
  const list = $('#downloadList')
  list.replaceChildren()
  for (const item of downloads) {
    const row = elem('div', 'row'),
      text = elem('span', 'ellipsis', item.name)
    text.append(elem('small', '', downloadStatus(item)))
    row.append(text)
    const action = downloadAction(item)
    if (action)
      row.append(
        item.state === 'done'
          ? btn('Mostra nella cartella', 'folder', action)
          : btn('Annulla download', 'close', action),
      )
    if (item.state !== 'running') {
      row.append(
        btn('Togli dall’elenco', 'trash', () => {
          downloads = downloads.filter((x) => x !== item)
          saveDownloads()
          refreshDownloads()
        }),
      )
    }
    list.append(row)
  }
  if (!downloads.length) list.append(elem('div', 'empty', 'Nessun download.'))
}

// --- permessi dei siti ---
const permissionNames = {
  1: 'Microfono',
  2: 'Fotocamera',
  3: 'Posizione',
  4: 'Notifiche',
  5: 'Sensori',
  6: 'Appunti',
  7: 'Download multipli',
  8: 'File del computer',
  9: 'Riproduzione automatica',
  10: 'Caratteri locali',
  11: 'Dispositivi MIDI',
  12: 'Gestione finestre',
}
function showPermissions(rows) {
  const list = $('#permissionList')
  list.replaceChildren()
  for (const item of rows || []) {
    const row = elem('div', 'row'),
      text = elem('span', 'ellipsis', item.origin)
    text.append(
      elem(
        'small',
        '',
        (permissionNames[item.kind] || 'Permesso ' + item.kind) +
          (item.allowed ? ' · consentito' : ' · bloccato'),
      ),
    )
    row.append(
      text,
      btn('Revoca: il sito dovrà chiedere di nuovo', 'trash', () =>
        send('permissionReset', JSON.stringify([item.kind, item.origin])),
      ),
    )
    list.append(row)
  }
  if (!list.childElementCount)
    list.append(
      elem(
        'div',
        'empty',
        rows
          ? 'Nessun permesso salvato.'
          : 'Apri una pagina web e torna qui per vedere i permessi.',
      ),
    )
}

// --- finestre ---
function openWindow(url = '', secret = aegisMode === 'private') {
  send(secret ? 'privateWindow' : 'newWindow', url)
}

// --- aggiornamenti ---
let pendingUpdate = null,
  updating = false
function updateResult(result, asked) {
  if (updating) return
  pendingUpdate = ['new', 'manual'].includes(result.state) ? result : null
  $('#more').classList.toggle('hasUpdate', !!pendingUpdate)
  $('#more').title = pendingUpdate
    ? 'Menu · disponibile la versione ' + result.version
    : 'Menu di Aegis'
  if (pendingUpdate) {
    dismiss()
    const manual = result.state === 'manual'
    $('#updateTitle').textContent =
      'È disponibile AegisBrowser ' + result.version.replace(/^v/i, '')
    $('#updateText').textContent = manual
      ? 'Apri la pagina della versione per scaricare l’aggiornamento.'
      : 'Salva il lavoro prima di continuare. Dopo il download Aegis installerà l’aggiornamento e si riavvierà.'
    $('#updateOpen').textContent = manual ? 'Apri pagina' : 'Scarica'
    if (!$('#updateDialog').open) studio.showOverlay($('#updateDialog'))
    return
  }
  if (!asked) return
  const texts = {
    off: 'Il controllo non è configurato: manca l’indirizzo degli aggiornamenti.',
    error: 'Impossibile controllare. Riprova più tardi.',
    current: 'Hai già la versione più recente.',
  }
  inform('Aggiornamenti', texts[result.state] || texts.error)
}

function updateProgress(state, percent, error) {
  if (!pendingUpdate) return
  const bar = $('#updateProgress')
  updating = state !== 'error'
  $('#updateLater').disabled = $('#updateOpen').disabled = updating
  bar.hidden = !updating
  if (Number.isFinite(percent)) bar.value = percent
  else bar.removeAttribute('value')
  if (state === 'error') {
    showDownloadActivity()
    $('#updateTitle').textContent = 'Aggiornamento non riuscito'
    $('#updateText').textContent =
      error || 'Controlla la connessione e riprova.'
    $('#updateOpen').textContent = 'Riprova'
    $('#updateOpen').focus()
    return
  }
  $('#updateTitle').textContent = 'Aggiornamento di AegisBrowser'
  $('#updateText').textContent =
    state === 'installing'
      ? 'Installazione in corso…'
      : Number.isFinite(percent)
        ? 'Download in corso · ' + percent + '%'
        : 'Avvio del download…'
  // Il setup è temporaneo e non deve finire nella cronologia dei file.
  downloadIndicator(
    $('#updateText').textContent,
    state === 'downloading',
    Number.isFinite(percent) ? percent : null,
  )
}

// Le finestre condividono il profilo: si tengono allineate tra loro.
addEventListener('storage', (event) => {
  if (event.key === 'aegis.saved') saved = storedList('saved', [])
  else if (event.key === 'aegis.shortcuts') {
    shortcuts = storedList('shortcuts', defaults).slice(0, 6)
    drawLinks()
  } else if (event.key === 'aegis.history') recent = read('history', [])
  else if (event.key === 'aegis.downloads' && aegisMode !== 'private') {
    downloads = downloads
      .filter((x) => x.state === 'running')
      .concat(downloadHistory())
    refreshDownloads()
  } else return
  if (current()) showState()
})

function initExtras() {
  if (aegisMode === 'private') {
    document.body.classList.add('private')
    for (const [id, value] of [
      ['#historyFlag', false],
      ['#restoreFlag', false],
    ]) {
      $(id).checked = value
      $(id).disabled = true
    }
  }
  if (aegisMode === 'window') $('#restoreFlag').disabled = true
  $('#shieldFlag').checked = shield.on
  $('#shieldFlag').onchange = (event) => {
    const next = { ...shield, on: event.target.checked }
    if (!persist('shield', next)) return void (event.target.checked = shield.on)
    shield = next
    sendShield()
  }
  $('#permissionSettings').onclick = () => library('permissions')
  $('#downloadSettings').onclick = () => library('downloads')
  $('#downloadConnections').onchange = (event) =>
    send('downloadConnections', event.target.value)
  $('#downloadButton').onclick = () => downloadMenu()
  $('#updateCheck').onclick = () => send('updateCheck')
  $('#updateLater').onclick = () => $('#updateDialog').close()
  $('#updateDialog').oncancel = (event) => {
    if (updating) event.preventDefault()
  }
  $('#updateOpen').onclick = () => {
    if (!pendingUpdate || updating) return
    if (pendingUpdate.state === 'manual') {
      $('#updateDialog').close()
      add(pendingUpdate.url)
      return
    }
    updateProgress('downloading')
    send('updateInstall', pendingUpdate.version)
  }
  sendShield()
}
