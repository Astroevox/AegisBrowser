// Pannello laterale: misura quanto spazio chiede la pagina. Resta inerte finché
// Aegis non chiama __aegisFit, e lo fa solo nella vista del pannello.
;(() => {
  if (window !== window.top || !window.ipc) return
  const ask = window.ipc.postMessage.bind(window.ipc)
  let timers = []
  const scroller = (s) => s === 'auto' || s === 'scroll'
  function measure() {
    const root = document.documentElement
    let need = Math.max(root.scrollWidth, document.body?.scrollWidth || 0)
    const all = document.querySelectorAll('body *')
    // Oltre 6000 nodi la misura costa troppo: basta la pagina intera.
    if (all.length <= 6000)
      for (const el of all) {
        const style = getComputedStyle(el)
        const min = parseFloat(style.minWidth)
        if (min > 0 && style.minWidth.endsWith('px'))
          need = Math.max(need, min + el.getBoundingClientRect().left)
        // Contenitori grandi quanto la pagina che scorrono di lato: la pagina
        // vera è più larga del pannello. Le strisce di immagini sono basse.
        if (
          scroller(style.overflowX) &&
          el.clientWidth >= innerWidth * 0.9 &&
          el.clientHeight >= innerHeight * 0.6
        )
          need = Math.max(need, el.scrollWidth)
      }
    ask('sideFit:' + Math.round(Math.min(need, 1600)))
  }
  Object.defineProperty(window, '__aegisFit', {
    value() {
      for (const t of timers) clearTimeout(t)
      // Le app web completano la pagina a più riprese.
      timers = [400, 2000, 6000].map((ms) => setTimeout(measure, ms))
    },
  })
})()
