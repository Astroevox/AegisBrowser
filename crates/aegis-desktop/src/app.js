for (let e of document.querySelectorAll('[data-icon]'))
  e.prepend(icon(e.dataset.icon))
for (const el of document.querySelectorAll('button[title]')) {
  if (!el.textContent.trim() && !el.hasAttribute('aria-label'))
    el.setAttribute('aria-label', el.title)
}
for (let op of ['min', 'max', 'quit', 'back', 'forward'])
  $('#' + op).onclick = () => send(op)
$('#reload').onclick = stopOrReload
$('#home').onclick = home
$('#newTab').onclick = () => add()
// Un link lasciato sulla barra delle schede si apre in una scheda nuova:
// dopo la scheda su cui cade, altrimenti in fondo.
{
  const bar = $('header')
  const isLink = (e) =>
    !e.dataTransfer.types.includes('application/x-aegis-tab') &&
    (e.dataTransfer.types.includes('text/uri-list') ||
      e.dataTransfer.types.includes('text/plain'))
  const target = (e) => e.target.closest?.('.tab')
  const clear = () => {
    bar.classList.remove('linkDrop')
    for (const t of bar.querySelectorAll('.linkTarget'))
      t.classList.remove('linkTarget')
  }
  bar.addEventListener('dragover', (e) => {
    if (!isLink(e)) return
    e.preventDefault()
    e.dataTransfer.dropEffect = 'link'
    bar.classList.add('linkDrop')
    const over = target(e)
    for (const t of bar.querySelectorAll('.linkTarget'))
      if (t !== over) t.classList.remove('linkTarget')
    over?.classList.add('linkTarget')
  })
  bar.addEventListener('dragleave', (e) => {
    if (!bar.contains(e.relatedTarget)) clear()
  })
  bar.addEventListener('drop', (e) => {
    if (!isLink(e)) return
    e.preventDefault()
    const after = Number(target(e)?.dataset.id) || 0
    clear()
    const list = e.dataTransfer.getData('text/uri-list')
    const url = (
      list.split(/\r?\n/).find((l) => l && !l.startsWith('#')) ||
      e.dataTransfer.getData('text/plain')
    )
      .trim()
      .slice(0, 8192)
    if (url && !/\s/.test(url)) add(url, after)
  })
}
$('#more').onclick = mainMenu
$('#tabSearch').onclick = searchTabs
$('#star').removeAttribute('aria-label')
$('#star').onclick = favorite
$('#bookmarks').onclick = () => library('saved')
$('#customize').onclick = () => library('settings')
$('#repo').onclick = () => add('https://github.com/Astroevox/AegisBrowser')
$('#location').onsubmit = (e) => {
  e.preventDefault()
  go(addr.value)
}
$('#search').onsubmit = (e) => {
  e.preventDefault()
  if (go(q.value, q)) q.value = ''
}
addr.onfocus = () => addr.select()
addr.onblur = () => {
  const p = current()
  if (!p) return
  addr.value = p.pending || p.url
  addr.setCustomValidity('')
  $('#suggestions').replaceChildren()
}
let lastPress = 0
$('#space').onmousedown = (e) => {
  if (e.button) return
  let now = Date.now()
  send(now - lastPress < 350 ? 'max' : 'drag')
  lastPress = now
}
document.addEventListener(
  'mousedown',
  (e) => {
    if (e.button || editor.open || !popup.hidden) return
    let d =
      (e.clientY < 4
        ? 'n'
        : innerHeight > 88 && e.clientY >= innerHeight - 4
          ? 's'
          : '') + (e.clientX < 4 ? 'w' : e.clientX >= innerWidth - 4 ? 'e' : '')
    if (d) {
      e.stopPropagation()
      e.preventDefault()
      send('resize', d)
    }
  },
  true,
)
document.addEventListener('contextmenu', (e) => {
  if (!e.target.closest('input,textarea')) e.preventDefault()
})
const styleFields = [
  ...document.querySelectorAll('#extensions input[type=checkbox]'),
]
let styleMask = read('styles', 0)
if (!Number.isInteger(styleMask) || styleMask < 0 || styleMask > 65535)
  styleMask = 0
function renderStyles() {
  styleFields.forEach((f, i) => (f.checked = !!(styleMask & (1 << i))))
  const count = styleFields.filter((f) => f.checked).length
  $('#styleCount').textContent =
    count === 0
      ? 'Nessuno stile attivo'
      : count === 1
        ? '1 stile attivo'
        : count + ' stili attivi'
  $('#resetStyles').disabled = !count
  drawPins()
}
function stylesUnavailable() {
  $('#styleWarning').hidden = false
  styleFields.forEach((f) => (f.disabled = true))
  $('#resetStyles').disabled = true
  $('#styleCount').textContent = 'Stili non disponibili'
  drawPins()
}
function chooseStyles(next) {
  if (persist('styles', next)) {
    styleMask = next
    send('styles', String(styleMask))
  }
  renderStyles()
}
styleFields.forEach(
  (f, i) =>
    (f.onchange = () =>
      chooseStyles(f.checked ? styleMask | (1 << i) : styleMask & ~(1 << i))),
)
$('#resetStyles').onclick = () => chooseStyles(0)
initTools()
initActions()
localExtensions.init()
initReading()
renderStyles()
initExtras()
studio.init()
features.init()
spaces.init()
site.render()
site.sync()
$('#sideAddCurrent').onclick = () => {
  const p = current()
  const url = web(p?.url)
  if (!url) return alert('Apri prima il sito nella scheda.')
  const name = (studio.shortName({ title: tabTitle(p), url }) || hostOf(url)).slice(0, 30)
  if (!studio.addSide(name, new URL(url).origin + '/'))
    alert('Il sito è già nel pannello, oppure ce ne sono già 20.')
}
send('styles', String(styleMask))
function engineStatus(active, selected, failed) {
  $('#compactFlag').checked = selected
  $('#compactHelp').textContent = failed
    ? 'Impossibile salvare la modifica. Riprova.'
    : active !== selected
      ? 'Chiudi tutte le finestre di Aegis e riapri il browser per applicare la modifica.'
      : 'Il minimo di RAM: spegne la GPU, quindi video e siti 3D usano di più la CPU. Vale dal prossimo avvio.'
}
$('#compactFlag').onchange = (event) =>
  send('compact', event.target.checked ? 'on' : 'off')
setupPrefs()
loadHistory()
begin()
memoryPreference()
if (!current().url && !current().library) q.focus({ preventScroll: true })
send('ready')
