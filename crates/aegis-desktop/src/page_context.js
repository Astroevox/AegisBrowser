// A page can only request a menu. The host pulls coordinates from a trusted event.
;(() => {
  // Escape also works in a full-screen embedded video document.
  window.addEventListener(
    'keydown',
    (event) => {
      if (
        event.isTrusted &&
        event.key === 'Escape' &&
        document.fullscreenElement
      )
        document.exitFullscreen().catch(() => {})
    },
    true,
  )
  if (window !== window.top) return
  // Filtri estetici. La pagina può solo chiedere i selettori per sé stessa:
  // Rust li calcola dall'indirizzo vero della vista e ignora il resto.
  if (
    location.protocol === 'https:' &&
    location.href.length < 32768 &&
    window.ipc
  ) {
    const host = location.hostname
    const ask = window.ipc.postMessage
    const later = setTimeout.bind(window)
    const seen = new Set()
    let names = { c: [], i: [] }
    let roots = []
    let sheet, timer, watching
    const note = (kind, name) => {
      const key = kind + name
      if (!name || name.length > 200 || seen.has(key) || seen.size > 20000)
        return
      seen.add(key)
      names[kind].push(name)
    }
    const read = (el) => {
      for (const name of el.classList) note('c', name)
      note('i', el.getAttribute('id'))
    }
    const flush = () => {
      timer = 0
      // Molti nodi nuovi: una sola lettura del documento costa meno.
      const list = roots.length > 50 ? [document] : roots
      roots = []
      for (const root of list) {
        if (root.classList) read(root)
        root.querySelectorAll?.('[class],[id]').forEach(read)
      }
      while (names.c.length || names.i.length) {
        const part = { c: names.c.splice(0, 500), i: names.i.splice(0, 500) }
        ask('cosmetic:' + JSON.stringify(part))
      }
    }
    const queue = (root) => {
      if (roots.length <= 50) roots.push(root)
      timer ||= later(flush, 100)
    }
    const watch = () => {
      if (watching) return
      watching = new MutationObserver((changes) => {
        for (const change of changes) {
          if (change.type === 'attributes') read(change.target)
          else
            for (const node of change.addedNodes)
              if (node.nodeType === 1) queue(node)
        }
        if (names.c.length || names.i.length) timer ||= later(flush, 100)
      })
      watching.observe(document, {
        subtree: true,
        childList: true,
        attributes: true,
        attributeFilter: ['class', 'id'],
      })
      queue(document)
      flush()
    }
    Object.defineProperty(window, '__aegisHide', {
      value: (name, selectors, generic) => {
        // La risposta può arrivare quando il documento è già cambiato.
        if (name !== host) return
        if (selectors.length) {
          sheet ||= new CSSStyleSheet()
          for (const selector of selectors)
            try {
              // Una regola alla volta: un selettore non valido scarta solo sé stesso.
              sheet.insertRule(selector + '{display:none!important}')
            } catch {}
          // Il sito può aver sostituito l'elenco dei fogli.
          if (!document.adoptedStyleSheets.includes(sheet))
            document.adoptedStyleSheets = [
              ...document.adoptedStyleSheets,
              sheet,
            ]
        }
        if (generic) watch()
      },
    })
    ask('cosmetic')
  }
  // The Web Store changes listings with same-document navigation.
  if (location.origin === 'https://chromewebstore.google.com') {
    // The Web Store's native installer is not available in WebView2.
    // Ask the trusted toolbar for a review. A click never grants permissions.
    window.addEventListener(
      'click',
      (event) => {
        if (
          !event.isTrusted ||
          event.button !== 0 ||
          !window.ipc ||
          !/^\/detail\/(?:[^/]+\/)?[a-p]{32}\/?$/.test(location.pathname)
        )
          return
        const button = event
          .composedPath()
          .find(
            (node) =>
              node instanceof Element && node.matches('button,[role="button"]'),
          )
        if (!button || button.matches(':disabled,[aria-disabled="true"]'))
          return
        const label =
          /^(?:aggiungi(?: a (?:google chrome|chrome|microsoft edge|edge))?|installa(?: estensione)?|add to (?:google chrome|chrome|microsoft edge|edge)|install(?: extension)?|ajouter à chrome|zu chrome hinzufügen|añadir a chrome|adicionar ao chrome)$/i
        if (
          ![button.innerText, button.getAttribute('aria-label')].some(
            (s) => s && label.test(s.trim().replace(/\s+/g, ' ')),
          )
        )
          return
        event.preventDefault()
        event.stopImmediatePropagation()
        window.ipc.postMessage('storeOffer')
      },
      true,
    )
    let timer
    const notify = () => {
      clearTimeout(timer)
      timer = setTimeout(() => window.ipc?.postMessage('storeChanged'), 100)
    }
    window.navigation?.addEventListener('currententrychange', notify)
    window.addEventListener('popstate', notify)
  }
  let point
  const time = performance.now.bind(performance)
  Object.defineProperty(window, '__aegisReadPoint', {
    value: () => {
      const p = point
      point = null
      return p && time() - p.at < 1500 ? [p.x, p.y] : null
    },
  })
  window.addEventListener('contextmenu', (e) => {
    if (!e.isTrusted || e.defaultPrevented || e.shiftKey || !window.ipc) return
    if (
      e
        .composedPath()
        .some(
          (el) =>
            el instanceof Element &&
            (el.isContentEditable ||
              el.matches(
                'a[href],input,textarea,select,option,img,video,audio,canvas,object,embed,[role="textbox"]',
              )),
        )
    )
      return
    if (!getSelection()?.isCollapsed) return
    e.preventDefault()
    point = {
      x: Math.max(0, Math.round((e.clientX / Math.max(1, innerWidth)) * 10000)),
      y: Math.max(
        0,
        Math.round((e.clientY / Math.max(1, innerHeight)) * 10000),
      ),
      at: time(),
    }
    window.ipc.postMessage('context')
  })
})()
