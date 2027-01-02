// Filtri estetici generici, uguali su Windows, Linux e macOS. La pagina manda le
// classi e gli id che contiene e riceve solo i selettori che possono toccarla:
// un foglio con decine di migliaia di regole rallenterebbe ogni cambio di stile.
;(() => {
  if (window !== window.top) return
  // Rust calcola i selettori dall'indirizzo vero della vista e ignora il resto.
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
})()
