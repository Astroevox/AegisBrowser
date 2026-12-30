// Adattamenti per Linux e macOS: si nasconde ciò che il motore WebKit non ha.
;(() => {
  document.body.classList.add('lite', 'os-__OS__')
  // Sessioni e Bitwarden dipendono da parti che esistono solo su Windows.
  const missing = ['save', 'vault']
  const unavailable = (i) => missing.includes(addonDefs[i]?.[2])
  const renamed = { Estensioni: 'Strumenti', 'Gestisci estensioni': 'Gestisci strumenti' }
  labels.extensions = 'Strumenti'
  // Solo il testo: l'icona del pulsante resta.
  for (const node of $('[data-mode="extensions"]').childNodes)
    if (node.nodeType === Node.TEXT_NODE && node.textContent.trim()) node.textContent = 'Strumenti'
  $('#addons').title = 'Strumenti'
  $('#searchAddons').placeholder = $('#searchAddons').ariaLabel = 'Cerca strumenti'
  for (const b of document.querySelectorAll('#actionList [data-action-pin]'))
    if (unavailable(Number(b.dataset.actionPin))) b.closest('.row').remove()
  savePins(pins.filter((i) => typeof i === 'number' && !unavailable(i)))
  const state = addonState
  addonState = () => ({ ...state(), heading: 'Strumenti' })
  const original = panel
  panel = (...args) => {
    const menu = original(...args)
    const item = menu.item
    menu.item = (icon, text, ...rest) => item(icon, renamed[text] || text, ...rest)
    const show = menu.show
    menu.show = () => {
      // Stesso elenco, modificato sul posto: il pannello lo legge da qui.
      for (let i = menu.items.length - 1; i >= 0; i--) {
        const row = menu.items[i]
        if (row.local || (row.index !== undefined && unavailable(row.index)))
          menu.items.splice(i, 1)
      }
      show()
    }
    return menu
  }
  // Su macOS le scorciatoie usano il tasto Comando.
  if ('__OS__' === 'macos')
    document.addEventListener('keydown', (e) => {
      if (!e.metaKey || e.altKey || e.isComposing) return
      if (shortcut(e.key.toLowerCase(), e.shiftKey)) e.preventDefault()
    })
})()
