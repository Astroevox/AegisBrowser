// Un link trascinato e lasciato dove nessuno lo accetta (oltre il bordo della
// finestra) chiede una finestra nuova. Rust apre solo se il puntatore è
// davvero sul bordo o fuori: la pagina da sola non può aprire niente.
;(() => {
  if (window !== window.top || !window.ipc) return
  const ask = window.ipc.postMessage.bind(window.ipc)
  let link = ''
  addEventListener(
    'dragstart',
    (event) => {
      const a =
        event.isTrusted &&
        event.composedPath().find((node) => node.localName === 'a' && node.href)
      link =
        a && /^https:\/\//i.test(a.href) && a.href.length < 8192 ? a.href : ''
    },
    true,
  )
  addEventListener(
    'dragend',
    (event) => {
      const url = link
      link = ''
      if (url && event.isTrusted && event.dataTransfer?.dropEffect === 'none')
        ask('dragOut:' + url)
    },
    true,
  )
})()
