// Local, deterministic scenes. Nothing is downloaded on a new tab.
const canvas = document.querySelector('#landscape')
// Scene sempre notturne: i testi della nuova scheda restano chiari.
const NIGHT_SCENES = ['aurora', 'city']
let lastScene = ''
function paintScene() {
  const W = canvas.clientWidth,
    H = canvas.clientHeight
  if (!W || !H || wall.value === 'plain') {
    if (lastScene) {
      canvas.width = canvas.height = 1
      lastScene = ''
    }
    return
  }
  const scene = wall.value,
    dark = document.body.classList.contains('dark') || NIGHT_SCENES.includes(scene),
    sunset = scene === 'sun'
  const key = [W, H, scene, dark, devicePixelRatio].join('/')
  if (key === lastScene) return
  lastScene = key
  const d = Math.min(2, devicePixelRatio)
  canvas.width = W * d
  canvas.height = H * d
  const c = canvas.getContext('2d')
  c.scale(d, d)
  let seed = 127
  const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647
  const gradient = (y0, y1, stops) => {
    let g = c.createLinearGradient(0, y0, 0, y1)
    for (const [v, col] of stops) g.addColorStop(v, col)
    return g
  }
  const stars = (count, top) => {
    for (let i = 0; i < count; i++) {
      c.fillStyle = 'rgba(255,255,255,' + (0.15 + rnd() * 0.55) + ')'
      c.fillRect(rnd() * W, rnd() * H * top, 1, 1)
    }
  }
  const disc = (x, y, r, col, halo, reach) => {
    const glow = c.createRadialGradient(x, y, 0, x, y, reach)
    glow.addColorStop(0, halo)
    glow.addColorStop(1, halo.slice(0, 7) + '00')
    c.fillStyle = glow
    c.fillRect(x - reach, y - reach, reach * 2, reach * 2)
    c.fillStyle = col
    c.beginPath()
    c.arc(x, y, r, 0, 2 * Math.PI)
    c.fill()
  }
  const scenes = { dune: dunes, sea, city }
  if (scenes[scene]) return scenes[scene]({ c, W, H, dark, rnd, gradient, stars, disc })
  const colors = PALETTES[scene]?.[dark ? 1 : 0] || (dark
    ? sunset
      ? [
          '#211e36',
          '#4b405e',
          '#c07978',
          '#805174',
          '#573f63',
          '#402e50',
          '#261f3a',
          '#19172a',
          '#100f20',
        ]
      : [
          '#0b172b',
          '#253e5a',
          '#6e94ae',
          '#466784',
          '#304f6c',
          '#1d3955',
          '#102e42',
          '#0a1e2d',
          '#071521',
        ]
    : sunset
      ? [
          '#eddde0',
          '#fff2dd',
          '#ffc39c',
          '#d6988a',
          '#b87972',
          '#925f69',
          '#594a60',
          '#393c52',
          '#202839',
        ]
      : [
          '#c6e1ef',
          '#e9f4f4',
          '#fff4d8',
          '#a7c7ce',
          '#79a6b0',
          '#518590',
          '#305f70',
          '#18444e',
          '#0f303b',
        ])
  const horizon = H * 0.81,
    px = 0.815 * W,
    py = 0.625 * H,
    r = Math.min(W * 0.035, H * 0.054)
  c.fillStyle = gradient(0, horizon, [
    [0, colors[0]],
    [0.65, colors[1]],
    [1, colors[2]],
  ])
  c.fillRect(0, 0, W, H)
  if (dark) stars(scene === 'aurora' ? 260 : 130, 0.58)
  if (scene === 'aurora') aurora(c, W, H)
  const glow = c.createRadialGradient(px, py, 0, px, py, H * 0.38)
  glow.addColorStop(0, dark ? '#fbf8d52c' : '#ffeba099')
  glow.addColorStop(1, '#ffecb200')
  c.fillStyle = glow
  c.fillRect(0, 0, W, horizon)
  c.fillStyle = dark ? '#f8f5de' : '#fffdf1'
  c.beginPath()
  c.arc(px, py, r, 0, 2 * Math.PI)
  c.fill()
  function ridge(points, col, rough) {
    const pts = points.map(([x, y]) => [x * W, y * H])
    c.beginPath()
    c.moveTo(0, horizon + 2)
    function segment(a, b, noise) {
      if (b[0] - a[0] < 2) {
        c.lineTo(...b)
        return
      }
      const mid = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2 + (rnd() - 0.5) * noise]
      segment(a, mid, noise * 0.63)
      segment(mid, b, noise * 0.63)
    }
    c.lineTo(...pts[0])
    for (let i = 1; i < pts.length; i++) segment(pts[i - 1], pts[i], rough * H)
    c.lineTo(W, horizon + 2)
    c.closePath()
    c.fillStyle = col
    c.fill()
  }
  ridge(
    [
      [0, 0.49],
      [0.09, 0.57],
      [0.125, 0.54],
      [0.16, 0.6],
      [0.195, 0.57],
      [0.25, 0.65],
      [0.28, 0.63],
      [0.39, 0.72],
      [0.48, 0.69],
      [0.51, 0.73],
      [0.56, 0.71],
      [0.62, 0.73],
      [0.72, 0.63],
      [0.75, 0.67],
      [0.78, 0.65],
      [0.815, 0.695],
      [0.88, 0.59],
      [0.91, 0.61],
      [0.98, 0.49],
      [1, 0.52],
    ],
    colors[3],
    0.038,
  )
  if (scene === 'fog') mist(c, W, H, dark, 0.5)
  ridge(
    [
      [0, 0.55],
      [0.07, 0.6],
      [0.14, 0.65],
      [0.23, 0.7],
      [0.3, 0.68],
      [0.38, 0.74],
      [0.45, 0.75],
      [0.56, 0.79],
      [0.66, 0.72],
      [0.72, 0.69],
      [0.79, 0.73],
      [0.86, 0.66],
      [0.92, 0.645],
      [1, 0.56],
    ],
    colors[4],
    0.027,
  )
  if (scene === 'fog') mist(c, W, H, dark, 0.6)
  ridge(
    [
      [0, 0.59],
      [0.1, 0.68],
      [0.16, 0.7],
      [0.23, 0.74],
      [0.31, 0.76],
      [0.4, 0.8],
      [0.48, 0.815],
      [0.55, 0.8],
      [0.61, 0.8],
      [0.72, 0.74],
      [0.82, 0.77],
      [0.94, 0.665],
      [1, 0.65],
    ],
    colors[5],
    0.022,
  )
  if (scene === 'fog') mist(c, W, H, dark, 0.69)
  c.fillStyle = gradient(horizon, H, [
    [0, colors[2]],
    [0.22, colors[3]],
    [1, colors[5]],
  ])
  c.fillRect(0, horizon, W, H)
  if (scene === 'fog') mist(c, W, H, dark, 0.78)
  for (let i = 0; i < 1300; i++) {
    let t = rnd(),
      x = rnd() * W
    c.fillStyle = (rnd() > 0.5 ? colors[2] : colors[6]) + '26'
    c.fillRect(x, horizon + t * (H - horizon), rnd() * (5 + 35 * t), 0.6)
  }
  function pine(x, y, h) {
    c.beginPath()
    c.moveTo(x, y - h)
    for (let s of [1, -1]) {
      c.moveTo(x, y - h)
      for (let i = 1; i <= 13; i++) {
        let a = i / 13,
          w = (0.17 + rnd() * 0.1) * a * h * s
        c.lineTo(x + w * 0.24, y - h + a * h * 0.81)
        c.lineTo(x + w * 0.6, y - h + a * h)
      }
      c.lineTo(x, y)
      c.closePath()
    }
    c.fill()
  }
  for (let side of [0, 1]) {
    c.save()
    if (side) {
      c.translate(W, 0)
      c.scale(-1, 1)
    }
    for (let j = 0; j < 3; j++) {
      let n = [0.43, 0.3, 0.18][j] * W * (side ? 0.83 : 1)
      c.fillStyle = colors[6 + j]
      c.beginPath()
      c.moveTo(0, H)
      let forest = []
      for (let i = 0; i <= Math.ceil(n); i++) {
        let t = i / n,
          y =
            H *
            (0.823 +
              j * 0.084 -
              (1 - t) ** 1.4 * (0.13 + 0.078 * j) +
              Math.sin(t * 12 + side + j) * 0.009)
        c.lineTo(i, y)
        if (t < 0.99 && rnd() < [0.49, 0.28, 0.14][j])
          forest.push([
            i,
            y + 2,
            H * (0.01 + (1 - t) ** 1.5 * (0.014 + 0.046 * j) * (0.3 + rnd())),
          ])
      }
      c.lineTo(n * 1.04, H * (0.835 + j * 0.084))
      c.quadraticCurveTo(
        n * 0.47,
        H * (0.84 + j * 0.09),
        0,
        H * (0.864 + j * 0.105),
      )
      c.fill()
      forest.forEach((args) => pine(...args))
    }
    c.restore()
  }
}
let paintFrame
new ResizeObserver(() => {
  cancelAnimationFrame(paintFrame)
  paintFrame = requestAnimationFrame(paintScene)
}).observe(canvas)

// Tavolozze delle altre scene con lo stesso paesaggio: [chiaro, scuro].
const PALETTES = (() => {
  const aurora = ['#030914', '#0a1f33', '#1c4d55', '#183241', '#122836', '#0d1f2b', '#08161f', '#050f16', '#03090e']
  return {
    aurora: [aurora, aurora],
    fog: [
      ['#c9d3d8', '#e2e7e8', '#f0f2ef', '#b3c0c3', '#97a8ac', '#7c9094', '#50646a', '#3b4f55', '#2a3a40'],
      ['#12181f', '#262f38', '#46525a', '#38434b', '#2e3840', '#242d34', '#192127', '#11171c', '#0a0f13'],
    ],
  }
})()

// Aurora boreale: tende di luce con il bordo basso più vivo, sommate al cielo.
function aurora(c, W, H) {
  c.save()
  c.globalCompositeOperation = 'lighter'
  const bands = [
    [0.3, 0.055, 0.2, '96,255,170', 0.34],
    [0.36, 0.04, 0.15, '70,210,255', 0.22],
    [0.24, 0.035, 0.11, '180,110,255', 0.16],
  ]
  for (const [base, amp, tall, rgb, alpha] of bands)
    for (let x = 0; x < W; x += 2) {
      const t = x / W
      const y = H * (base + Math.sin(t * 5.3 + base * 19) * amp + Math.sin(t * 17 + base * 7) * amp * 0.3)
      const h = H * tall * (0.55 + 0.45 * Math.sin(t * 8.7 + base * 11) ** 2)
      const strength = alpha * (0.45 + 0.55 * Math.abs(Math.sin(t * 3.1 + base * 5)))
      const g = c.createLinearGradient(0, y - h, 0, y)
      g.addColorStop(0, 'rgba(' + rgb + ',0)')
      g.addColorStop(0.82, 'rgba(' + rgb + ',' + strength.toFixed(3) + ')')
      g.addColorStop(1, 'rgba(' + rgb + ',0)')
      c.fillStyle = g
      c.fillRect(x, y - h, 2, h)
    }
  c.restore()
}

// Banco di nebbia che sale dal fondo valle fino all'altezza indicata.
function mist(c, W, H, dark, top) {
  // Sotto il banco la nebbia resta piena: la cresta successiva la copre.
  const y0 = H * (top - 0.09),
    y1 = H * (top + 0.05)
  const g = c.createLinearGradient(0, y0, 0, y1)
  const col = dark ? '70,82,92' : '240,243,241'
  g.addColorStop(0, 'rgba(' + col + ',0)')
  g.addColorStop(1, 'rgba(' + col + ',' + (dark ? 0.5 : 0.72) + ')')
  c.fillStyle = g
  c.fillRect(0, y0, W, H * 0.83 - y0)
}

// Deserto: dune morbide a strati, con il lato in ombra più scuro.
function dunes({ c, W, H, dark, rnd, gradient, stars, disc }) {
  const sky = dark ? ['#070b1c', '#1d2140', '#4a3f5e'] : ['#79b2dc', '#cfe0e6', '#f6dcb4']
  const layers = dark
    ? ['#3e3553', '#342c48', '#2a233b', '#201b2f', '#161224']
    : ['#e9bf92', '#dfa673', '#d08e5a', '#ba7441', '#9b5a2e']
  c.fillStyle = gradient(0, H * 0.66, [
    [0, sky[0]],
    [0.6, sky[1]],
    [1, sky[2]],
  ])
  c.fillRect(0, 0, W, H)
  if (dark) stars(220, 0.6)
  const r = Math.min(W * 0.032, H * 0.05)
  if (dark) disc(0.8 * W, 0.2 * H, r * 0.8, '#f3efd8', '#fdf9dc30', H * 0.25)
  else disc(0.8 * W, 0.5 * H, r, '#fff8e4', '#fff0c4aa', H * 0.4)
  layers.forEach((col, k) => {
    const base = H * (0.6 + k * 0.085),
      amp = H * (0.025 + k * 0.012),
      f1 = 1.5 + rnd() * 2,
      f2 = 4 + rnd() * 4,
      p1 = rnd() * 6,
      p2 = rnd() * 6
    const y = (x) => base - amp * (Math.sin((x / W) * f1 * Math.PI + p1) + 0.35 * Math.sin((x / W) * f2 * Math.PI + p2))
    c.beginPath()
    c.moveTo(0, H)
    for (let x = 0; x <= W; x += 3) c.lineTo(x, y(x))
    c.lineTo(W, H)
    c.closePath()
    c.fillStyle = gradient(base - amp * 1.4, H, [
      [0, col],
      [1, layers[Math.min(layers.length - 1, k + 1)]],
    ])
    c.fill()
    // Ombra morbida sul versante che scende verso destra, lontano dal sole.
    c.save()
    c.clip()
    const shade = c.createLinearGradient(0, base - amp * 1.4, 0, base + amp * 2.2)
    shade.addColorStop(0, dark ? 'rgba(4,2,10,0.42)' : 'rgba(105,50,20,0.3)')
    shade.addColorStop(1, 'rgba(0,0,0,0)')
    c.fillStyle = shade
    for (let x = 0; x < W; x += 2) {
      const slope = (y(x + 2) - y(x)) / 2
      if (slope <= 0) continue
      c.globalAlpha = Math.min(1, slope * 3)
      c.fillRect(x, y(x), 2, base + amp * 2.2 - y(x))
    }
    c.globalAlpha = 1
    // Luce sulla cresta.
    c.strokeStyle = dark ? 'rgba(200,190,255,0.08)' : 'rgba(255,240,215,0.45)'
    c.lineWidth = 1.2
    c.beginPath()
    for (let x = 0; x <= W; x += 3) c.lineTo(x, y(x) + 0.6)
    c.stroke()
    c.restore()
  })
  // Increspature della sabbia in primo piano.
  c.strokeStyle = dark ? 'rgba(255,255,255,0.05)' : 'rgba(255,235,200,0.22)'
  c.lineWidth = 1
  for (let i = 0; i < 70; i++) {
    const x = rnd() * W,
      yy = H * (0.9 + rnd() * 0.1),
      w = 20 + rnd() * 60
    c.beginPath()
    c.moveTo(x, yy)
    c.quadraticCurveTo(x + w / 2, yy - 3, x + w, yy)
    c.stroke()
  }
}

// Mare aperto: orizzonte basso, un'isola lontana e il riflesso del sole sulle onde.
function sea({ c, W, H, dark, rnd, gradient, stars, disc }) {
  const horizon = H * 0.64,
    sx = 0.78 * W,
    sy = H * (dark ? 0.24 : 0.5),
    r = Math.min(W * 0.03, H * 0.048)
  c.fillStyle = gradient(0, horizon, dark
    ? [[0, '#050c1c'], [0.7, '#15294a'], [1, '#2b4463']]
    : [[0, '#6aa8d8'], [0.7, '#bcd9ea'], [1, '#f8e6c8']])
  c.fillRect(0, 0, W, horizon)
  if (dark) stars(170, 0.55)
  // Nuvole basse, appena accennate.
  for (let i = 0; i < 9; i++) {
    const x = rnd() * W,
      y = horizon * (0.35 + rnd() * 0.5),
      w = W * (0.08 + rnd() * 0.16)
    const g = c.createRadialGradient(x, y, 0, x, y, w)
    g.addColorStop(0, dark ? 'rgba(120,140,170,0.12)' : 'rgba(255,255,255,0.5)')
    g.addColorStop(1, 'rgba(255,255,255,0)')
    c.fillStyle = g
    c.save()
    c.translate(x, y)
    c.scale(1, 0.18)
    c.translate(-x, -y)
    c.fillRect(x - w, y - w, w * 2, w * 2)
    c.restore()
  }
  if (dark) disc(sx, sy, r * 0.8, '#f4f1dc', '#fffbe038', H * 0.26)
  else disc(sx, sy, r, '#fffbef', '#ffe9b8aa', H * 0.36)
  // Isola all'orizzonte.
  c.fillStyle = dark ? '#0c1a2c' : '#6f8ea0'
  c.beginPath()
  c.moveTo(W * 0.06, horizon + 1)
  for (let x = W * 0.06; x <= W * 0.3; x += 3) {
    const t = (x - W * 0.06) / (W * 0.24)
    c.lineTo(x, horizon - H * 0.045 * Math.sin(Math.PI * t) ** 0.7 * (1 + 0.15 * Math.sin(t * 23)))
  }
  c.lineTo(W * 0.3, horizon + 1)
  c.fill()
  c.fillStyle = gradient(horizon, H, dark
    ? [[0, '#1d3554'], [0.3, '#0e2038'], [1, '#040b16']]
    : [[0, '#8fb6cc'], [0.3, '#4f87a8'], [1, '#1b4a66']])
  c.fillRect(0, horizon, W, H - horizon)
  // Onde: tratti sottili che si allungano verso chi guarda.
  for (let i = 0; i < 1600; i++) {
    const t = rnd() ** 1.6,
      y = horizon + t * (H - horizon),
      x = rnd() * W,
      w = 4 + 40 * t * rnd()
    c.fillStyle = rnd() > 0.5 ? (dark ? 'rgba(140,170,210,0.12)' : 'rgba(255,255,255,0.2)') : (dark ? 'rgba(0,0,0,0.2)' : 'rgba(10,50,80,0.15)')
    c.fillRect(x, y, w, 0.5 + t * 1.5)
  }
  // Riflesso: una colonna spezzata sotto il sole o la luna.
  for (let i = 0; i < 420; i++) {
    const t = rnd(),
      y = horizon + 2 + t * (H - horizon),
      spread = W * (0.015 + 0.09 * t),
      x = sx + (rnd() - 0.5) * 2 * spread * rnd()
    c.fillStyle = dark ? 'rgba(250,245,215,' + (0.25 * (1 - t) + 0.05) + ')' : 'rgba(255,248,225,' + (0.55 * (1 - t) + 0.1) + ')'
    c.fillRect(x, y, 6 + 30 * t * rnd(), 0.7 + t * 1.6)
  }
}

// Città di notte: tre file di palazzi con finestre accese, riflessi nell'acqua.
function city({ c, W, H, rnd, gradient, stars, disc }) {
  const horizon = H * 0.74
  c.fillStyle = gradient(0, horizon, [
    [0, '#060a1c'],
    [0.55, '#1c1c3c'],
    [1, '#4b3354'],
  ])
  c.fillRect(0, 0, W, horizon)
  stars(120, 0.45)
  disc(0.8 * W, 0.18 * H, Math.min(W * 0.022, H * 0.036), '#f2eedb', '#fffbe030', H * 0.2)
  const lights = []
  const rows = [
    ['#1f2040', 0.1, 0.24, 0],
    ['#15162d', 0.14, 0.32, 0.18],
    ['#0b0c1b', 0.2, 0.42, 0.32],
  ]
  for (const [col, minW, maxH, lit] of rows) {
    let x = -rnd() * 30
    while (x < W) {
      const w = W * minW * (0.25 + rnd() * 0.35),
        h = H * maxH * (0.25 + rnd() * 0.75) * (Math.abs(x / W - 0.5) < 0.2 ? 0.75 : 1),
        top = horizon - h
      c.fillStyle = col
      c.fillRect(x, top, w, h + 1)
      if (rnd() < 0.18) c.fillRect(x + w * 0.45, top - h * 0.18, Math.max(1.5, w * 0.06), h * 0.18)
      if (lit)
        for (let wy = top + 6; wy < horizon - 6; wy += 9)
          for (let wx = x + 4; wx < x + w - 5; wx += 7)
            if (rnd() < lit) {
              const warm = rnd() < 0.8
              c.fillStyle = warm ? 'rgba(255,208,130,' + (0.45 + rnd() * 0.5) + ')' : 'rgba(170,210,255,0.7)'
              c.fillRect(wx, wy, 3, 4)
              if (wy > horizon - H * 0.12) lights.push([wx, warm])
            }
      x += w + rnd() * 4
    }
  }
  // Alone delle luci sopra i tetti.
  c.fillStyle = gradient(horizon - H * 0.2, horizon, [
    [0, 'rgba(255,170,120,0)'],
    [1, 'rgba(255,170,120,0.12)'],
  ])
  c.fillRect(0, horizon - H * 0.2, W, H * 0.2)
  c.fillStyle = gradient(horizon, H, [
    [0, '#151630'],
    [1, '#04050c'],
  ])
  c.fillRect(0, horizon, W, H - horizon)
  for (const [x, warm] of lights) {
    const len = H * (0.03 + rnd() * 0.12)
    for (let y = horizon + 2; y < horizon + len; y += 2 + rnd() * 3) {
      c.fillStyle = warm ? 'rgba(255,200,120,' + 0.35 * (1 - (y - horizon) / len) + ')' : 'rgba(170,210,255,0.2)'
      c.fillRect(x - 1 + (rnd() - 0.5) * 3, y, 3 + rnd() * 4, 1)
    }
  }
}
