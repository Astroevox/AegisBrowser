// DNS cifrato, avviso dopo un arresto anomalo, profili separati.
const features = (() => {
  const NOTICE = 38
  let dnsState = { selected: 'auto', active: 'auto', applied: true },
    profileState = { current: 'default', list: [] },
    editing = '',
    pending = false

  // --- avviso sotto la barra ---
  function notice(text, actions) {
    $('#noticeText').textContent = $('#noticeText').title = text
    $('#noticeActions').replaceChildren(
      ...actions.map(([label, run]) => {
        const b = elem('button', 'outline', label)
        b.type = 'button'
        b.onclick = () => run(b)
        return b
      }),
    )
    $('#notice').hidden = false
    studio.relayout()
  }
  function closeNotice() {
    $('#notice').hidden = true
    studio.relayout()
  }

  // --- arresti anomali ---
  function crash(count, found) {
    $('#crashCount').textContent = count
      ? 'Rapporti salvati: ' + count + '. Restano su questo PC, al massimo 10.'
      : 'Nessun rapporto. Restano su questo PC, al massimo 10.'
    if (!found) return
    notice(
      found.panic
        ? 'Aegis si è chiuso per un errore nella sessione precedente.'
        : 'Una pagina o un processo del motore si è arrestato nella sessione precedente.',
      [
        ['Apri cartella', () => send('crashFolder')],
        [
          'Copia rapporto',
          async (button) => {
            try {
              await navigator.clipboard.writeText(found.text)
              button.textContent = 'Copiato'
            } catch {
              button.textContent = 'Copia non riuscita'
            }
          },
        ],
      ],
    )
  }

  // --- DNS cifrato ---
  const DNS = ['off', 'auto', 'cloudflare', 'quad9', 'google']
  function dnsHelp() {
    if (dnsState.failed)
      return 'Indirizzo non valido o impossibile da salvare. Serve un solo server, con https://.'
    if (dnsState.active !== dnsState.selected)
      return 'Chiudi tutte le finestre di questo profilo e riapri Aegis per applicare la modifica.'
    if (!dnsState.applied)
      return 'Il motore non ha accettato la scelta: le pagine usano ancora l’impostazione precedente. Chiudi tutte le finestre e riapri Aegis.'
    if (dnsState.active === 'off')
      return 'Le pagine usano il DNS di Windows, di solito non cifrato. Vale dal prossimo avvio.'
    if (dnsState.active === 'auto')
      return 'Decide il motore, che può usare il DNS normale. Vale dal prossimo avvio.'
    return 'Attivo: gli indirizzi dei siti passano solo dal server scelto. Se non risponde le pagine non si aprono.'
  }
  function dns(state) {
    dnsState = state
    const custom = !DNS.includes(state.selected)
    // Un indirizzo rifiutato resta nel campo, così si può correggere.
    if (!state.failed) {
      $('#dnsMode').value = custom ? 'custom' : state.selected
      $('#dnsCustom').hidden = !custom
      if (custom) $('#dnsUrl').value = state.selected
    }
    $('#dnsHelp').textContent = dnsHelp()
    if (!state.applied && !state.failed && aegisMode !== 'private')
      notice('Il DNS cifrato scelto non è attivo in questa sessione.', [
        ['Impostazioni', () => library('settings')],
      ])
  }

  // --- profili ---
  function mark(profile) {
    const badge = elem('span', 'profileMark', [...profile.name][0].toUpperCase())
    badge.setAttribute('aria-hidden', 'true')
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(profile.color.slice(i, i + 2), 16))
    badge.style.setProperty('--profile', profile.color)
    badge.style.setProperty(
      '--profile-ink',
      r * 0.299 + g * 0.587 + b * 0.114 > 150 ? '#111' : '#fff',
    )
    return badge
  }
  function profiles(state) {
    profileState = state
    const mine = state.list.find((p) => p.id === state.current)
    const chip = $('#profileChip')
    chip.hidden = state.list.length < 2 || !mine
    if (mine) {
      chip.replaceChildren(mark(mine))
      chip.title = 'Profilo: ' + mine.name
      chip.setAttribute('aria-label', chip.title)
    }
    $('#profileList').replaceChildren(
      ...state.list.map((p) => {
        const row = elem('div', 'row'),
          name = elem('span', 'ellipsis', p.name)
        row.append(mark(p), name)
        if (p.id === state.current) name.append(elem('small', '', 'Questa finestra'))
        else {
          const open = elem('button', 'outline', 'Apri')
          open.type = 'button'
          open.setAttribute('aria-label', 'Apri il profilo ' + p.name)
          open.onclick = () => send('profileOpen', p.id)
          row.append(open)
        }
        row.append(btn('Modifica ' + p.name, 'edit', () => edit(p)))
        if (p.id !== 'default' && p.id !== state.current)
          row.append(btn('Elimina ' + p.name, 'trash', () => remove(p)))
        return row
      }),
    )
    const dialog = $('#profileDialog')
    if (dialog.open && pending) {
      if (state.error) $('#profileProblem').textContent = state.error
      else dialog.close()
    } else if (state.error) $('#profileError').textContent = state.error
    pending = false
  }
  function edit(profile) {
    editing = profile?.id || ''
    $('#profileTitle').textContent = profile ? 'Modifica profilo' : 'Nuovo profilo'
    $('#profileName').value = profile?.name || ''
    $('#profileColor').value = profile?.color || '#22a06b'
    $('#profileProblem').textContent = $('#profileError').textContent = ''
    studio.showOverlay($('#profileDialog'))
    $('#profileName').focus()
  }
  function remove(profile) {
    $('#profileError').textContent = ''
    if (
      confirm(
        'Eliminare il profilo «' +
          profile.name +
          '»? Cookie, accessi, cronologia, preferiti, password ed estensioni di questo profilo verranno cancellati da questo PC. Non si può annullare.',
      )
    )
      send('profileDelete', profile.id)
  }
  function menu() {
    const box = $('#profileChip').getBoundingClientRect()
    const m = panel('profiles', { x: box.right - 298, y: Math.round(box.bottom + 5) })
    for (const p of profileState.list) {
      const here = p.id === profileState.current
      m.item(here ? 'check' : 'windows', p.name, () => send('profileOpen', p.id), here)
    }
    m.line()
    m.item('settings', 'Gestisci profili', () => {
      library('settings')
      $('#profileBox').scrollIntoView({ block: 'center' })
    })
    m.show()
  }

  function init() {
    // Il server personalizzato sta sotto la scelta, nello stesso riquadro.
    $('#dnsMode').closest('label').after($('#dnsCustom'))
    $('#noticeClose').onclick = closeNotice
    $('#crashOpen').onclick = () => send('crashFolder')
    $('#dnsMode').onchange = (e) => {
      const custom = e.target.value === 'custom'
      $('#dnsCustom').hidden = !custom
      if (custom) $('#dnsUrl').focus()
      else send('dns', e.target.value)
    }
    $('#dnsSave').onclick = () => send('dns', $('#dnsUrl').value.trim() || '-')
    $('#dnsUrl').onkeydown = (e) => {
      if (e.key === 'Enter') $('#dnsSave').click()
    }
    $('#profileChip').onclick = menu
    $('#profileNew').onclick = () => edit(null)
    $('#profileCancel').onclick = () => $('#profileDialog').close()
    $('#profileForm').onsubmit = (e) => {
      e.preventDefault()
      if (pending) return
      pending = true
      send(
        'profileSave',
        JSON.stringify([editing, $('#profileName').value, $('#profileColor').value]),
      )
    }
    // Un'altra finestra può aver cambiato l'elenco.
    addEventListener('focus', () => {
      if (current()?.library === 'settings') send('profileList')
    })
  }

  return {
    init,
    crash,
    dns,
    profiles,
    noticeHeight: () => ($('#notice').hidden ? 0 : NOTICE),
    notice,
    closeNotice,
  }
})()
