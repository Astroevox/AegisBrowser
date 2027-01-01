// Protezione dall'impronta digitale, uguale su Windows, Linux e macOS.
// Hardware, WebGL e API dei caratteri rispondono con valori generici; canvas,
// audio e misure del testo ricevono un rumore minimo, fisso per sito e sessione:
// le pagine funzionano, ma l'impronta cambia a ogni avvio e tra un sito e l'altro.
;(() => {
  const exempt = __EXEMPT__
  // Il sito è quello della scheda, anche dentro i riquadri di altri siti.
  let top = location.hostname
  try {
    const chain = location.ancestorOrigins
    if (chain && chain.length) top = new URL(chain[chain.length - 1]).hostname
  } catch {}
  top = top.replace(/^www\./, '')
  if (!top || exempt.some((h) => top === h || top.endsWith('.' + h))) return

  // Numeri pseudocasuali ripetibili: stesso sito e sessione, stesso rumore.
  let seed = __SEED__ >>> 0
  for (let i = 0; i < top.length; i++) seed = Math.imul(seed ^ top.charCodeAt(i), 16777619) >>> 0
  const random = (salt) => {
    let x = (seed ^ Math.imul(salt >>> 0, 2654435761)) >>> 0
    x ^= x << 13
    x ^= x >>> 17
    x ^= x << 5
    return (x >>> 0) / 4294967296
  }
  // Sostituisce un metodo o un getter mantenendo nome e lunghezza.
  const wrap = (proto, name, make) => {
    const d = proto && Object.getOwnPropertyDescriptor(proto, name)
    if (!d) return
    if (typeof d.value === 'function') {
      const next = make(d.value)
      Object.defineProperty(next, 'name', { value: name })
      Object.defineProperty(next, 'length', { value: d.value.length })
      Object.defineProperty(proto, name, { ...d, value: next })
    } else if (d.get) {
      const get = make(d.get)
      Object.defineProperty(get, 'name', { value: 'get ' + name })
      Object.defineProperty(proto, name, { ...d, get })
    }
  }

  // --- hardware ---
  wrap(self.Navigator?.prototype, 'hardwareConcurrency', () => function () { return 4 })
  wrap(self.Navigator?.prototype, 'deviceMemory', () => function () { return 8 })
  // Elenco dei caratteri installati: non disponibile.
  wrap(self.Window?.prototype, 'queryLocalFonts', () =>
    function () { return Promise.reject(new DOMException('Permission denied', 'NotAllowedError')) })

  // --- canvas ---
  // Cambia il bit più basso di pochi pixel; la posizione dipende da sito e contenuto.
  const noise = (data, width, height) => {
    const pixels = width * height
    if (!pixels) return
    const count = Math.max(1, Math.min(64, pixels >>> 9))
    let salt = pixels
    for (let i = 0; i < data.length; i += Math.max(4, (data.length >>> 6) & ~3)) salt = Math.imul(salt ^ data[i], 31) >>> 0
    for (let n = 0; n < count; n++) {
      const at = Math.floor(random(salt + n) * pixels) * 4
      if (data[at + 3] === 0) continue
      data[at + (n % 3)] ^= 1
    }
  }
  const C2D = self.CanvasRenderingContext2D?.prototype
  const getImageData = C2D?.getImageData
  wrap(C2D, 'getImageData', (original) =>
    function (...args) {
      const image = original.apply(this, args)
      noise(image.data, image.width, image.height)
      return image
    })
  // Per esportare si lavora su una copia: la tela della pagina resta com'è.
  const copy = (canvas) => {
    if (!getImageData || !canvas.width || !canvas.height) return null
    try {
      const out = document.createElement('canvas')
      out.width = canvas.width
      out.height = canvas.height
      const ctx = out.getContext('2d')
      ctx.drawImage(canvas, 0, 0)
      const image = getImageData.call(ctx, 0, 0, out.width, out.height)
      noise(image.data, image.width, image.height)
      ctx.putImageData(image, 0, 0)
      return out
    } catch {
      return null
    }
  }
  const Canvas = self.HTMLCanvasElement?.prototype
  wrap(Canvas, 'toDataURL', (original) =>
    function (...args) {
      return original.apply(copy(this) || this, args)
    })
  wrap(Canvas, 'toBlob', (original) =>
    function (...args) {
      return original.apply(copy(this) || this, args)
    })

  // --- WebGL: il processore grafico vero resta nascosto ---
  for (const GL of [self.WebGLRenderingContext, self.WebGL2RenderingContext]) {
    wrap(GL?.prototype, 'getParameter', (original) =>
      function (name) {
        // UNMASKED_VENDOR_WEBGL e UNMASKED_RENDERER_WEBGL: come senza l'estensione.
        if (name === 0x9245) return original.call(this, 0x1f00)
        if (name === 0x9246) return original.call(this, 0x1f01)
        return original.apply(this, arguments)
      })
  }

  // --- audio ---
  const touched = new WeakSet()
  wrap(self.AudioBuffer?.prototype, 'getChannelData', (original) =>
    function (...args) {
      const data = original.apply(this, args)
      if (!touched.has(data)) {
        touched.add(data)
        for (let i = 0; i < data.length; i += 100) data[i] += (random(i) - 0.5) * 1e-7
      }
      return data
    })
  wrap(self.AnalyserNode?.prototype, 'getFloatFrequencyData', (original) =>
    function (array) {
      original.call(this, array)
      for (let i = 0; i < array.length; i += 10) array[i] += (random(i) - 0.5) * 1e-4
    })

  // --- misure del testo, usate per riconoscere i caratteri ---
  wrap(C2D, 'measureText', (original) =>
    function (text) {
      const metrics = original.apply(this, arguments)
      let salt = 0
      const key = String(text) + this.font
      for (let i = 0; i < key.length; i++) salt = Math.imul(salt ^ key.charCodeAt(i), 31) >>> 0
      const width = metrics.width + (random(salt) - 0.5) * 0.02
      try {
        Object.defineProperty(metrics, 'width', { value: width })
      } catch {}
      return metrics
    })
})()
