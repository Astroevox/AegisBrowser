// Contenuto del pannello delle password. Sta in una vista nativa sopra la
// pagina: il sito non può leggerlo né cliccarlo al posto dell'utente.
function renderPasswords(root, data, emit) {
  const { ask, title } = data.extra
  root.setAttribute('role', 'dialog')
  root.setAttribute('aria-label', title)
  root.append(elem('h3', '', title))
  if (ask) {
    root.append(
      elem('p', 'passwordSite', ask.site),
      elem('p', 'passwordUser', ask.user || 'Senza nome utente'),
    )
  }
  const list = elem('div', ask ? 'passwordAsk' : 'passwordRows')
  for (const row of data.items) {
    if (row.type === 'line') {
      list.append(elem('hr'))
      continue
    }
    const b = ask ? elem('button', row.icon, row.text) : btn(row.text, row.icon, null)
    b.type = 'button'
    if (!ask) b.append(elem('span', 'ellipsis', row.text))
    // Un clic già partito quando il pannello appare non deve scegliere nulla.
    const born = performance.now()
    b.onclick = () => performance.now() - born > 250 && emit(row.id)
    list.append(b)
  }
  root.append(list)
  if (!data.passive) root.querySelector('button')?.focus({ preventScroll: true })
}
