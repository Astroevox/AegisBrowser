// Moduli di accesso. La pagina avvisa Aegis che un modulo c'è, dove si trova e
// quando viene inviato; non riceve mai l'elenco delle password salvate. Tutto
// passa dal documento principale: le cornici interne sono escluse.
;(() => {
  // Le funzioni strict non si risalgono con .caller: la pagina non arriva al
  // testo di questo script, che contiene il codice dei messaggi.
  'use strict'
  if (window !== window.top) return
  // Un documento isolato con «sandbox» mostra l'indirizzo del sito senza averne
  // l'origine. Si controlla qui, prima che la pagina possa cambiare il valore.
  // Riceve un oggetto che non fa nulla: così non può definirne uno falso e
  // farsi consegnare una password.
  if (window.origin === 'null') {
    const none = () => false
    Object.defineProperty(window, '__aegisLogin', {
      value: Object.freeze({ fill: none, open: none }),
    })
    return
  }
  const { stringify } = JSON
  // Il canale nativo si prende prima che parta la pagina. window.ipc lo cerca a
  // ogni invio: sostituendo window.chrome o window.webkit si leggerebbe il codice.
  const channel = window.chrome?.webview || window.webkit?.messageHandlers?.ipc
  const native = channel?.postMessage?.bind(channel)
  const setValue = Object.getOwnPropertyDescriptor(
    HTMLInputElement.prototype,
    'value',
  ).set
  // Campi nati come password: restano tali anche con «mostra password».
  const secrets = new WeakSet()
  let last = null,
    shown = false,
    sent = '',
    sentAt = 0

  function post(note) {
    // Il motore allega l'indirizzo al messaggio e oltre i 64 KB non lo accetta.
    if (location.href.length >= 60000) return
    const text = 'pwd:__TOKEN__:' + stringify(note)
    if (native) native(text)
    else window.ipc?.postMessage(text)
  }
  function hints(el) {
    return (el.getAttribute('autocomplete') || '').toLowerCase().split(/\s+/)
  }
  function visible(el) {
    if (!el?.isConnected || el.disabled) return false
    const box = el.getBoundingClientRect()
    return (
      box.width > 8 && box.height > 8 && getComputedStyle(el).visibility !== 'hidden'
    )
  }
  function isSecret(el) {
    if (!(el instanceof HTMLInputElement)) return false
    // Codici delle carte e codici usa e getta non sono password.
    if (hints(el).some((h) => h.startsWith('cc-') || h === 'one-time-code'))
      return false
    if (el.type === 'password') secrets.add(el)
    return el.type === 'password' || (el.type === 'text' && secrets.has(el))
  }
  function isName(el) {
    return (
      el instanceof HTMLInputElement &&
      ['text', 'email', 'tel'].includes(el.type) &&
      !secrets.has(el)
    )
  }
  function scopeOf(el) {
    return el.form || el.getRootNode()
  }
  function inputs(scope) {
    return [...(scope.elements || scope.querySelectorAll('input'))]
  }
  function passwordsIn(scope) {
    return inputs(scope).filter((el) => isSecret(el) && visible(el))
  }
  function nameIn(scope) {
    const all = inputs(scope)
    const marked = all.find((el) => isName(el) && hints(el).includes('username'))
    if (marked) return marked
    const first = all.findIndex((el) => isSecret(el) && visible(el))
    const before = all
      .slice(0, first < 0 ? all.length : first)
      .filter((el) => isName(el) && visible(el))
    return before.findLast((el) => el.type === 'email') || before.at(-1) || null
  }
  // Con più campi conta quella nuova: ripetuta, dichiarata o la seconda.
  function chosen(fields) {
    const filled = fields.filter((el) => el.value)
    const values = filled.map((el) => el.value)
    return (
      values.find((v, i) => values.indexOf(v) !== i) ||
      filled.find((el) => hints(el).includes('new-password'))?.value ||
      values[1] ||
      values[0] ||
      ''
    )
  }
  function report(scope) {
    const p = chosen(passwordsIn(scope))
    const name = nameIn(scope)
    // Senza password interessa solo il primo passo di un accesso, mai una ricerca.
    if (!p && !(name && (onlyName(name) || name.type === 'email'))) return
    const u = (name?.value || '').trim()
    const note = p ? { t: 'submit', u, p } : { t: 'user', u }
    // Clic, Invio e submit descrivono spesso lo stesso gesto.
    const key = stringify(note)
    if ((!p && !u) || (key === sent && performance.now() - sentAt < 1500)) return
    sent = key
    sentAt = performance.now()
    post(note)
  }
  // Accessi in due passi: la prima pagina mostra solo il nome utente.
  function onlyName(el) {
    return (
      isName(el) &&
      hints(el).includes('username') &&
      visible(el) &&
      !passwordsIn(scopeOf(el)).length
    )
  }

  // --- presenza del modulo ---
  let announced = null
  function scan(final = false) {
    const found =
      [...document.querySelectorAll('input[type=password]')].some(
        (el) => isSecret(el) && visible(el),
      ) ||
      [...document.querySelectorAll('input[autocomplete~=username]')].some(onlyName)
    if (found === announced || (!found && !final)) return
    announced = found
    post({ t: 'form', on: found })
  }
  function watch() {
    scan()
    let timer = 0
    const observer = new MutationObserver(() => {
      if (!timer)
        timer = setTimeout(() => {
          timer = 0
          scan()
          if (announced) observer.disconnect()
        }, 400)
    })
    observer.observe(document, { childList: true, subtree: true })
    // I moduli aperti più tardi si riconoscono quando ricevono il focus.
    setTimeout(() => observer.disconnect(), 30000)
  }
  if (document.readyState === 'loading')
    document.addEventListener('DOMContentLoaded', watch, { once: true })
  else watch()
  window.addEventListener('load', () => setTimeout(() => scan(true), 500))
  window.addEventListener('pageshow', (event) => {
    if (!event.persisted) return
    announced = null
    scan(true)
  })

  // --- suggerimento sotto il campo ---
  function leave() {
    if (shown) post({ t: 'leave' })
    shown = false
  }
  function point(el) {
    const secret = isSecret(el)
    if (!visible(el) || (!secret && !isName(el))) return
    const scope = scopeOf(el)
    const fields = passwordsIn(scope)
    if (!secret && !onlyName(el) && !(fields.length && nameIn(scope) === el)) return
    last = el
    announced = true
    const box = el.getBoundingClientRect()
    const part = (value, whole) =>
      Math.max(0, Math.min(10000, Math.round((value / Math.max(1, whole)) * 10000)))
    const fresh =
      secret &&
      !hints(el).includes('current-password') &&
      (hints(el).includes('new-password') ||
        (fields.length === 2 && fields.every((x) => !x.value)))
    shown = true
    post({
      t: 'focus',
      x: part(box.left, innerWidth),
      top: part(box.top, innerHeight),
      bottom: part(box.bottom, innerHeight),
      fresh,
      max: el.maxLength > 0 ? Math.min(20, el.maxLength) : 20,
    })
  }
  const target = (event) => event.composedPath()[0]
  let pointed = 0
  function onPoint(event) {
    // Il clic su un campo arriva subito dopo il suo focus.
    if (!event.isTrusted || (shown && performance.now() - pointed < 400)) return
    pointed = performance.now()
    point(target(event))
  }
  window.addEventListener('focusin', onPoint, true)
  window.addEventListener('click', onPoint, true)
  window.addEventListener('focusout', () => {
    // Se il focus passa ad Aegis il suggerimento deve restare cliccabile.
    setTimeout(() => {
      if (document.hasFocus() && document.activeElement !== last) leave()
    }, 60)
  })
  window.addEventListener('scroll', leave, { capture: true, passive: true })
  window.addEventListener('resize', leave)
  window.addEventListener(
    'input',
    (event) => {
      isSecret(target(event))
      leave()
    },
    true,
  )

  // --- invio ---
  window.addEventListener(
    'submit',
    (event) => {
      if (event.isTrusted && event.target instanceof HTMLFormElement)
        report(event.target)
    },
    true,
  )
  window.addEventListener(
    'keydown',
    (event) => {
      if (event.isTrusted && event.key === 'Escape') leave()
      const el = target(event)
      if (event.isTrusted && event.key === 'Enter' && (isSecret(el) || isName(el)))
        report(scopeOf(el))
    },
    true,
  )
  // Molti siti inviano da JavaScript, senza un vero submit.
  const aside =
    /mostra|nascond|visib|show|hide|reveal|toggle|eye|chiud|close|annull|cancel|dimentic|forgot|reset|generate/i
  window.addEventListener(
    'click',
    (event) => {
      if (!event.isTrusted) return
      const button = event
        .composedPath()
        .find(
          (el) =>
            el instanceof Element &&
            el.matches('button,input[type=submit],input[type=button],input[type=image],[role=button]'),
        )
      if (!button) return
      const label = [
        button.innerText || button.value,
        button.getAttribute('aria-label'),
        button.title,
        button.id,
        button.getAttribute('class'),
      ].join(' ')
      if (button.type !== 'submit' && aside.test(label)) return
      const scope = scopeOf(button)
      if (chosen(passwordsIn(scope))) report(scope)
    },
    true,
  )

  // --- richieste di Aegis, sempre dopo un gesto nella sua interfaccia ---
  function put(el, value) {
    if (el.readOnly || el.disabled) return
    el.focus({ preventScroll: true })
    setValue.call(el, value)
    el.dispatchEvent(new InputEvent('input', { bubbles: true, composed: true }))
    el.dispatchEvent(new Event('change', { bubbles: true }))
  }
  // Restituisce false se non c'era nulla da compilare.
  function fill(user, password, fresh) {
    const start = visible(last)
      ? last
      : [
          ...document.querySelectorAll(
            'input[type=password],input[autocomplete~=username]',
          ),
        ].find((el) => visible(el) && (isSecret(el) || onlyName(el)))
    if (!start) return false
    const scope = scopeOf(start)
    const fields = passwordsIn(scope)
    shown = false
    if (fresh) {
      const marked = fields.filter((el) => hints(el).includes('new-password'))
      // Tre campi senza indicazioni: il primo è la password attuale.
      const plain = fields.slice(fields.length === 3 ? 1 : 0)
      const targets = marked.length ? marked : plain
      for (const el of targets) put(el, password)
      return targets.length > 0
    }
    const name = nameIn(scope)
    if (user && name && visible(name)) put(name, user)
    const field = isSecret(start)
      ? start
      : fields.find((el) => !hints(el).includes('new-password'))
    if (field) put(field, password)
    return !!field || (!!user && !!name)
  }
  Object.defineProperty(window, '__aegisLogin', {
    value: Object.freeze({
      fill,
      open: () =>
        visible(last) && isSecret(last)
          ? true
          : [...document.querySelectorAll('input[type=password]')].some(
              (el) => isSecret(el) && visible(el),
            ),
    }),
  })
})()
