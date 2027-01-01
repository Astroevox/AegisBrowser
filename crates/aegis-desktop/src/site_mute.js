// Audio spento per sito: stesso script su Windows, Linux e macOS.
// Resta attivo anche per i video aggiunti dopo e per quelli fuori dalla pagina.
;((on) => {
  const key = Symbol.for('aegis.siteMute')
  const state = window[key] || (window[key] = { on: false, muted: new WeakSet() })
  state.on = on
  const apply = (media) => {
    if (state.on) {
      if (!media.muted) state.muted.add(media)
      media.muted = true
    } else if (state.muted.has(media)) {
      state.muted.delete(media)
      media.muted = false
    }
  }
  document.querySelectorAll('video,audio').forEach(apply)
  if (state.hooked) return
  state.hooked = true
  // I video creati con `new Audio()` non stanno nel documento: si passa da play().
  const play = HTMLMediaElement.prototype.play
  HTMLMediaElement.prototype.play = function (...args) {
    if (state.on) apply(this)
    return play.apply(this, args)
  }
  document.addEventListener(
    'play',
    (e) => state.on && e.target instanceof HTMLMediaElement && apply(e.target),
    true,
  )
})
