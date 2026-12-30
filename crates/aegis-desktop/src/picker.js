// Menu a tendina di Aegis al posto di quello di sistema: segue tema e accento.
// Il <select> resta nel documento: valore, eventi change e accessibilità non cambiano.
const picker = (() => {
  let open = null

  function close(restore = true) {
    if (!open) return
    const { select, list } = open
    open = null
    list.remove()
    select.removeAttribute('aria-expanded')
    removeEventListener('resize', onResize)
    document.removeEventListener('scroll', onResize, true)
    if (restore) select.focus({ preventScroll: true })
  }
  // Lo scorrimento dell'elenco stesso non lo chiude, quello della pagina sì.
  function onResize(e) {
    if (e?.type === 'scroll' && open?.list.contains(e.target)) return
    close(false)
  }

  function choose(index) {
    if (!open) return
    const { select } = open
    close()
    if (select.selectedIndex === index) return
    select.selectedIndex = index
    select.dispatchEvent(new Event('input', { bubbles: true }))
    select.dispatchEvent(new Event('change', { bubbles: true }))
  }

  function mark(index) {
    if (!open) return
    open.active = index
    for (const [i, row] of [...open.list.children].entries()) {
      row.classList.toggle('active', i === index)
      if (i === index) row.scrollIntoView({ block: 'nearest' })
    }
  }

  function show(select) {
    close(false)
    if (select.disabled || !select.options.length) return
    const list = elem('div', 'picker')
    list.setAttribute('role', 'listbox')
    list.setAttribute('aria-label', select.getAttribute('aria-label') || select.title || '')
    for (const [i, option] of [...select.options].entries()) {
      const row = elem('div', 'pickerRow')
      row.setAttribute('role', 'option')
      row.setAttribute('aria-selected', String(i === select.selectedIndex))
      row.append(icon('check'), elem('span', '', option.textContent))
      if (option.disabled) row.classList.add('disabled')
      // mousedown: il campo non perde il focus prima della scelta.
      row.onmousedown = (e) => {
        e.preventDefault()
        if (!option.disabled) choose(i)
      }
      row.onmouseenter = () => mark(i)
      list.append(row)
    }
    // Dentro un dialogo modale, altrimenti finirebbe sotto lo strato in primo piano.
    ;(select.closest('dialog[open]') || document.body).append(list)
    // Sotto il campo, o sopra se in basso non c'è posto.
    const box = select.getBoundingClientRect()
    const width = Math.max(box.width, list.offsetWidth)
    const below = innerHeight - box.bottom - 8
    const height = Math.min(list.scrollHeight, 320)
    const up = below < height && box.top > below
    list.style.width = width + 'px'
    list.style.maxHeight = Math.max(120, (up ? box.top : below) - 6) + 'px'
    list.style.left =
      Math.max(6, Math.min(innerWidth - width - 6, box.left)) + 'px'
    list.style.top = up
      ? Math.max(6, box.top - Math.min(height, box.top - 12) - 4) + 'px'
      : box.bottom + 4 + 'px'
    select.setAttribute('aria-expanded', 'true')
    open = { select, list, active: select.selectedIndex }
    mark(select.selectedIndex)
    addEventListener('resize', onResize)
    document.addEventListener('scroll', onResize, true)
  }

  function step(delta) {
    const { select, active } = open
    let next = active
    for (let n = 0; n < select.options.length; n++) {
      next = (next + delta + select.options.length) % select.options.length
      if (!select.options[next].disabled) break
    }
    mark(next)
  }

  document.addEventListener(
    'mousedown',
    (e) => {
      const select = e.target.closest?.('select')
      if (open && !open.list.contains(e.target) && select !== open.select)
        close(false)
      if (!select || e.button || select.multiple || select.size > 1) return
      e.preventDefault()
      if (open?.select === select) return close()
      select.focus({ preventScroll: true })
      show(select)
    },
    true,
  )

  document.addEventListener(
    'keydown',
    (e) => {
      const select = e.target.closest?.('select')
      if (!open) {
        if (!select || select.multiple) return
        const opens =
          e.key === ' ' ||
          e.key === 'F4' ||
          (e.altKey && (e.key === 'ArrowDown' || e.key === 'ArrowUp'))
        if (opens) {
          e.preventDefault()
          show(select)
        }
        return
      }
      if (e.key === 'Escape' || e.key === 'Tab') {
        e.preventDefault()
        e.stopPropagation()
        close()
      } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault()
        step(e.key === 'ArrowDown' ? 1 : -1)
      } else if (e.key === 'Home' || e.key === 'End') {
        e.preventDefault()
        mark(e.key === 'Home' ? 0 : open.select.options.length - 1)
      } else if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault()
        e.stopPropagation()
        choose(open.active)
      } else if (e.key.length === 1) {
        // Iniziale: salta alla prossima voce che comincia così.
        const letter = e.key.toLowerCase()
        const options = [...open.select.options]
        const order = options
          .map((_, i) => (open.active + 1 + i) % options.length)
          .find((i) => options[i].textContent.trim().toLowerCase().startsWith(letter))
        if (order !== undefined) mark(order)
      }
    },
    true,
  )

  document.addEventListener('focusout', (e) => {
    if (open && e.target === open.select)
      setTimeout(() => {
        if (open && document.activeElement !== open.select) close(false)
      })
  })

  return { close, isOpen: () => !!open }
})()
