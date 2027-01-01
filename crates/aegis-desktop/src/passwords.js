// Gestore delle password: pulsante nella barra, suggerimenti, richiesta di
// salvataggio e pagina di gestione. Le password restano nel programma: qui ne
// arriva una sola alla volta, quando l'utente la chiede, e non viene mai salvata.
const passwords = (() => {
  const key = $('#passwordKey'),
    list = $('#passwordList'),
    dialog = $('#passwordDialog'),
    secret = $('#passwordValue')
  const PAGE = 200,
    VISIBLE = 20000,
    EXPIRES = 300000
  let rows = [],
    never = [],
    opened = false,
    editing = null,
    revealed = null,
    limit = PAGE

  // Il sito del pannello laterale riceve le password come una scheda.
  const SIDE_VIEW = 900000000
  const side = { id: SIDE_VIEW }
  const run = (command, tab = id) => post('passwords', tab, JSON.stringify(command))
  const find = (tab) => (tab === SIDE_VIEW ? side : pages.find((p) => p.id === tab))
  const host = (site) => String(site).replace(/^https:\/\//, '')
  const origin = (url) => {
    try {
      return new URL(url).origin
    } catch {
      return ''
    }
  }

  // --- pulsante nella barra degli indirizzi ---
  function stateOf(p) {
    return p?.login && !p.library && p.login.site === origin(p.url) ? p.login : null
  }
  function changed() {
    const p = current()
    const asking = !!p?.passwordAsk && !p.library
    key.hidden = !(asking || stateOf(p)?.logins.length)
    key.classList.toggle('asking', asking)
    key.title = asking ? 'Salva la password' : 'Password per questo sito'
    key.setAttribute('aria-label', key.title)
    const here = p?.library === 'passwords'
    $('#passwords').hidden = !here
    if (here === opened) return
    opened = here
    hide()
    if (here) {
      $('#passwordStatus').textContent = ''
      $('#passwordFilter').value = ''
      limit = PAGE
      run({ do: 'list' })
    } else {
      // Fuori dalla pagina non resta nulla in memoria.
      rows = never = []
      list.replaceChildren()
    }
  }
  function tab(n, state) {
    const p = find(n)
    if (!p) return
    p.login = state
    if (p === current()) changed()
  }

  // --- pannelli ---
  const mine = () => menuActive?.type === 'passwords'
  const free = () =>
    !$('dialog[open]') && !current().library && (!menuActive || menuActive.passive || mine())

  function choices(logins, box, tab = id) {
    const passive = !!box
    const rect = key.getBoundingClientRect()
    const fresh = box?.fresh
    const height =
      56 + 34 * Math.min(6, logins.length) + (fresh ? 34 : 0) + 45
    let y = Math.round(rect.bottom + 6)
    if (box) {
      const below = box.bottom + 4
      y =
        below + height > innerHeight - 6 && box.top - height - 4 > 88
          ? box.top - height - 4
          : below
    }
    const m = panel('passwords', {
      x: box ? box.x : Math.round(rect.right - 298),
      y,
      passive,
      height,
      extra: { title: fresh ? 'Password nuova' : 'Password salvate' },
    })
    if (fresh)
      m.item('shield', 'Genera una password robusta', () =>
        run({ do: 'fresh', length: box.max }, tab),
      )
    for (const login of logins)
      m.item('key', login.user || 'Senza nome utente', () =>
        run({ do: 'fill', id: login.id }, tab),
      )
    m.line()
    m.item('settings', 'Gestisci le password', () => library('passwords'))
    m.show()
  }
  // Il campo ha ricevuto il focus: il pannello appare sotto, senza rubarlo.
  function suggest(n, state, box) {
    const p = find(n)
    if (!p) return
    p.login = state
    if (p !== current() && p !== side) return
    if (p !== side) changed()
    if ((!state.logins.length && !box.fresh) || !free() || p.passwordAsk) return
    choices(state.logins, box, p.id)
    menuActive.suggestion = true
  }
  function leave(n) {
    if ((n === id || n === SIDE_VIEW) && mine() && menuActive.suggestion) dismiss()
  }

  function ask(n, model, open) {
    const p = find(n)
    if (!p) return
    p.passwordAsk = model
    clearTimeout(p.passwordTimer)
    p.passwordTimer = setTimeout(() => settle(p), EXPIRES)
    if (p === side) return void (open && free() && question(p, true))
    if (p !== current()) return
    changed()
    if (open && free()) question(p, true)
  }
  function settle(p) {
    clearTimeout(p.passwordTimer)
    delete p.passwordAsk
    if (p === current()) changed()
  }
  function question(p, passive) {
    const model = p.passwordAsk
    const rect = key.getBoundingClientRect()
    const answer = (command) => () => {
      if (command !== 'keep') settle(p)
      run({ do: command }, p.id)
    }
    const m = panel('passwords', {
      x: Math.round(rect.right - 298),
      y: Math.round(rect.bottom + 6),
      passive,
      height: 154,
      extra: {
        title: model.update ? 'Aggiornare la password?' : 'Salvare la password?',
        ask: { site: 'per ' + host(model.site), user: model.user },
      },
    })
    m.item('primary', model.update ? 'Aggiorna' : 'Salva', answer('keep'))
    m.item('outline', 'Mai per questo sito', answer('never'))
    m.item('outline', 'Non ora', answer('later'))
    m.show()
  }
  function kept(n, error) {
    if (error) return inform('Password', error)
    const p = find(n)
    if (p) settle(p)
  }

  // --- pagina di gestione ---
  function notice(text, bad) {
    if (!opened) return bad ? inform('Password', text) : undefined
    const status = $('#passwordStatus')
    status.textContent = text
    status.classList.toggle('bad', !!bad)
  }
  function hide() {
    if (!revealed) return
    clearTimeout(revealed.timer)
    const row = list.querySelector('[data-id="' + revealed.id + '"]')
    row?.querySelector('.passwordText')?.remove()
    revealed = null
  }
  function empty(text) {
    return elem('div', 'empty', text)
  }
  function render() {
    hide()
    const term = $('#passwordFilter').value.trim().toLowerCase()
    const found = rows.filter((x) =>
      (host(x.site) + '\n' + x.user).toLowerCase().includes(term),
    )
    list.replaceChildren(
      ...found.slice(0, limit).map((item) => {
        const row = elem('div', 'row'),
          text = elem('span', 'ellipsis', host(item.site)),
          who = item.user || 'Senza nome utente',
          of = ' · ' + host(item.site)
        row.dataset.id = item.id
        text.append(elem('small', '', who))
        text.title = who
        row.append(
          siteIcon(item.site + '/'),
          text,
          btn('Mostra o nascondi' + of, 'eye', () => {
            if (revealed?.id === item.id) return hide()
            if (
              confirm(
                'Mostrare la password di «' + who + '» per ' + host(item.site) +
                  '? Resterà visibile per 20 secondi.',
              )
            )
              run({ do: 'reveal', id: item.id })
          }),
          btn('Copia la password' + of, 'copy', () => run({ do: 'copy', id: item.id })),
          btn('Modifica' + of, 'edit', () => edit(item)),
          btn('Elimina' + of, 'trash', () => {
            if (confirm('Eliminare la password di «' + who + '» per ' + host(item.site) + '?'))
              run({ do: 'delete', id: item.id })
          }),
        )
        return row
      }),
    )
    if (found.length > limit) {
      const more = elem('button', 'outline', 'Mostra altre ' + (found.length - limit))
      more.type = 'button'
      more.onclick = () => {
        limit += PAGE
        render()
      }
      list.append(more)
    }
    if (!found.length)
      list.append(
        empty(
          term
            ? 'Nessun risultato'
            : 'Nessuna password salvata. Aegis ti chiede di salvarla dopo un accesso.',
        ),
      )
    $('#passwordNever').hidden = !never.length
    $('#neverList').replaceChildren(
      ...never.map((site) => {
        const row = elem('div', 'row')
        row.append(
          elem('span', 'ellipsis', host(site)),
          btn('Torna a chiedere per ' + host(site), 'trash', () =>
            run({ do: 'allow', site }),
          ),
        )
        return row
      }),
    )
  }
  function showList(data) {
    if (!opened) return
    const usable = !data.private && !data.error
    for (const name of ['#passwordAdd', '#passwordImport', '#passwordExport', '#passwordFilter'])
      $(name).disabled = !usable
    rows = data.logins || []
    never = data.never || []
    render()
    if (data.private)
      list.replaceChildren(
        empty('Nelle finestre private le password non si salvano e non si leggono.'),
      )
    if (data.error) {
      const box = empty(data.error),
        reset = elem('button', 'outline', 'Metti da parte e ricomincia')
      reset.type = 'button'
      reset.onclick = () => {
        if (
          confirm(
            'Il file illeggibile resterà nella cartella del profilo e ne verrà creato uno nuovo, vuoto. Continuare?',
          )
        )
          run({ do: 'reset' })
      }
      box.append(elem('p'), reset)
      list.replaceChildren(box)
    }
  }
  function shown(n, text) {
    const row = opened && list.querySelector('[data-id="' + n + '"]')
    if (!row) return
    hide()
    row.append(elem('code', 'passwordText', text))
    revealed = { id: n, timer: setTimeout(hide, VISIBLE) }
  }

  // --- aggiunta e modifica ---
  function edit(item) {
    editing = item
    $('#passwordTitle').textContent = item ? 'Modifica password' : 'Aggiungi password'
    $('#passwordSite').value = item ? host(item.site) : ''
    $('#passwordUser').value = item?.user || ''
    secret.type = 'password'
    secret.value = ''
    secret.required = !item
    secret.placeholder = item ? 'Vuoto per non cambiarla' : ''
    $('#passwordError').textContent = ''
    dialog.showModal()
  }
  function saved(error) {
    $('#passwordError').textContent = error || ''
    if (!error) dialog.close()
  }
  function generated(text) {
    if (!dialog.open) return
    secret.type = 'text'
    secret.value = text
    secret.select()
  }

  key.onclick = () => {
    const p = current()
    if (p.passwordAsk) question(p, false)
    else if (stateOf(p)) choices(p.login.logins)
  }
  $('#passwordSettings').onclick = () => library('passwords')
  $('#passwordFilter').oninput = () => {
    limit = PAGE
    render()
  }
  $('#passwordAdd').onclick = () => edit(null)
  $('#passwordCancel').onclick = () => dialog.close()
  dialog.addEventListener('close', () => {
    secret.value = ''
    editing = null
  })
  $('#passwordLength').oninput = (e) =>
    ($('#passwordLengthText').textContent = e.target.value)
  $('#passwordMake').onclick = () =>
    run({
      do: 'generate',
      length: Number($('#passwordLength').value),
      symbols: $('#passwordSymbols').checked,
    })
  $('#passwordForm').onsubmit = (e) => {
    e.preventDefault()
    const site = $('#passwordSite').value.trim()
    run({
      do: 'save',
      id: editing?.id ?? null,
      // «http://localhost» conserva lo schema; il resto è HTTPS.
      site: editing && host(editing.site) === site ? editing.site : site,
      user: $('#passwordUser').value,
      password: secret.value,
    })
  }
  $('#passwordImport').onclick = () => run({ do: 'import' })
  $('#passwordExport').onclick = () => {
    if (
      confirm(
        'Il file CSV conterrà tutte le password in chiaro, leggibili da chiunque lo apra. Continuare?',
      )
    )
      run({ do: 'export' })
  }
  // Un clic nella barra chiude il suggerimento; la domanda resta nel pulsante.
  document.addEventListener(
    'mousedown',
    (e) => {
      if (mine() && menuActive.passive && !e.target.closest('#sheet,#passwordKey')) dismiss()
    },
    true,
  )

  return {
    changed,
    tab,
    suggest,
    leave,
    ask,
    kept,
    notice,
    list: showList,
    shown,
    saved,
    generated,
  }
})()
