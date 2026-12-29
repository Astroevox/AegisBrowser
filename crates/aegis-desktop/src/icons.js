// Icone su griglia 24: area viva 3-21, angoli raggio 1,5. Lo spessore lo decide
// browser.css, uguale a ogni dimensione.
const paths = {
  download:
    'M12 4v11m-4.5-4.5L12 15l4.5-4.5M4 17v1.5A1.5 1.5 0 0 0 5.5 20h13a1.5 1.5 0 0 0 1.5-1.5V17',
  folder:
    'M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z',
  file: 'M6.5 3H14l5 5v11.5a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 5 19.5v-15A1.5 1.5 0 0 1 6.5 3ZM14 3v5h5M9 13h6m-6 4h4',
  addPackage:
    'M12 2.5 3.5 7v10l8.5 4.5 2-1M3.5 7l8.5 4.5L20.5 7 12 2.5M12 11.5v10M20.5 7v4M18 14v7M14.5 17.5h7',
  vault:
    'M5.5 10h13a1.5 1.5 0 0 1 1.5 1.5v8a1.5 1.5 0 0 1-1.5 1.5h-13a1.5 1.5 0 0 1-1.5-1.5v-8a1.5 1.5 0 0 1 1.5-1.5ZM7.5 10V7.5a4.5 4.5 0 0 1 9 0V10M12 14v3',
  key: 'M14.5 9.5 21 3m-3 3 2.5 2.5M8.5 11a5 5 0 1 0 5 5 5 5 0 0 0-5-5',
  eye: 'M3 12c1-3 4-7 9-7s8 4 9 7c-1 3-4 7-9 7s-8-4-9-7ZM15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
  moon: 'M20 14A9 9 0 0 1 10 3a9 9 0 1 0 10 11Z',
  sun: 'M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0M12 2v3m0 14v3M2 12h3m14 0h3M5 5l2 2m10 10 2 2M5 19l2-2M17 7l2-2',
  mono: 'M7 3h10v18H7zM10 7v10m4-10v10',
  large: 'M2 19 8 4l6 15M4 14h8m3-4h7m-3.5-3.5v7',
  column: 'M3 4v16M21 4v16M7 6h10M7 10h10M7 14h10M7 18h8',
  photo:
    'M4.5 4h15a1.5 1.5 0 0 1 1.5 1.5v13a1.5 1.5 0 0 1-1.5 1.5h-15a1.5 1.5 0 0 1-1.5-1.5v-13a1.5 1.5 0 0 1 1.5-1.5ZM3.5 17l5-5 4 4 3-3 5 4.5M15.5 8.5h.01',
  hide: 'M4 4l16 16M9.9 5.2A9.6 9.6 0 0 1 12 5c5 0 8 4 9 7a12 12 0 0 1-2.5 3.9M6.6 6.7A12 12 0 0 0 3 12c1 3 4 7 9 7a9 9 0 0 0 4.3-1.1M9.9 9.9a3 3 0 0 0 4.2 4.2',
  cinema:
    'M4.5 5h15a1.5 1.5 0 0 1 1.5 1.5v11a1.5 1.5 0 0 1-1.5 1.5h-15a1.5 1.5 0 0 1-1.5-1.5v-11a1.5 1.5 0 0 1 1.5-1.5ZM10 9l5 3-5 3Z',
  font: 'M4 5h16M4 5v4M20 5v4M12 5v15M8 20h8',
  code: 'm8 7-5 5 5 5m8-10 5 5-5 5M13.5 5l-3 14',
  contrast: 'M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18v18m3-15v12m3-10v8',
  clean: 'M4 14h8l2 6H2zM8 14l4-11M16 9h6m-3-3v6',
  qr: 'M3 3h6v6H3z M15 3h6v6h-6z M3 15h6v6H3z M15 15h2v2h-2z M21 15v6h-5',
  list: 'M3 6h1m4 0h13M3 12h1m4 0h13M3 18h1m4 0h13',
  chart: 'M3 20h18M5 16v-6m7 6V4m7 12V8',
  speed: 'M3 17a10 10 0 1 1 18 0M12 14l5-6M7 18h10',
  mute: 'M11 5 6.5 9H3v6h3.5l4.5 4ZM16 9.5l5 5m0-5-5 5',
  note: 'M4 3h16v12l-6 6H4z M14 21v-6h6M8 8h8m-8 4h5',
  windows:
    'M4.5 8h10a1.5 1.5 0 0 1 1.5 1.5v10a1.5 1.5 0 0 1-1.5 1.5h-10a1.5 1.5 0 0 1-1.5-1.5v-10a1.5 1.5 0 0 1 1.5-1.5ZM8 5v-.5A1.5 1.5 0 0 1 9.5 3h10A1.5 1.5 0 0 1 21 4.5v10a1.5 1.5 0 0 1-1.5 1.5H19M3 12h13',
  translate:
    'M3 5.5h11M8.5 3v2.5M5 8.5c1.4 3 3.8 5 6.5 6M12 5.5c-.7 4.5-4 8-8.5 10.5M12 21l4.5-11L21 21m-7-3.5h5',
  tack: 'M15 3l6 6-2 2-1.6-.4-4.1 4.1.1 2.9-1.8 1.8-7-7 1.8-1.8 2.9.1 4.1-4.1L13 5Z M8 16l-5 5',
  check: 'm4 12 5 5 11-11',
  select:
    'M4 5H2V3h2m5 0h5m5 0h2v2M2 10v4m0 5v2h2m5 0h5m5 0h2v-2m0-5v-4M7 8h10v8H7Z',
  extensions:
    'M4 4h6a2.5 2.5 0 1 1 5 0h5v6a2.5 2.5 0 1 0 0 5v5h-6a2.5 2.5 0 1 0-5 0H4v-5a2.5 2.5 0 1 0 0-5Z',
  text: 'M4 5h16M4 10h12M4 15h16M4 20h12',
  motion: 'M9 5v14M15 5v14',
  focus: 'M9 4H4v5m11-5h5v5M4 15v5h5m6 0h5v-5M9 9h6v6H9Z',
  link: 'M10 14a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-2 2M14 10a5 5 0 0 0-7 0l-3 3a5 5 0 0 0 7 7l2-2',
  down: 'M6 9l6 6 6-6',
  plus: 'M5 12h14M12 5v14',
  minus: 'M5 12h14',
  square:
    'M7 5.5h10a1.5 1.5 0 0 1 1.5 1.5v10a1.5 1.5 0 0 1-1.5 1.5h-10a1.5 1.5 0 0 1-1.5-1.5v-10a1.5 1.5 0 0 1 1.5-1.5Z',
  close: 'M5 5l14 14M19 5 5 19',
  left: 'M20 12H4m7-7-7 7 7 7',
  right: 'M4 12h16m-7-7 7 7-7 7',
  reload: 'M20 10a8.3 8.3 0 1 0-.8 6M20 4v6h-6',
  home: 'M4 10.5 12 4l8 6.5V19a1 1 0 0 1-1 1h-4.5v-6h-5v6H5a1 1 0 0 1-1-1Z',
  search: 'M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0ZM15 15l6 6',
  star: 'M12 3.2L14.53 9.22L21.04 9.76L16.09 14.03L17.58 20.39L12 17L6.42 20.39L7.91 14.03L2.96 9.76L9.47 9.22Z',
  book: 'M12 6.5C10 5 7 4.5 3 5v13.5c4-.5 7 0 9 1.5 2-1.5 5-2 9-1.5V5c-4-.5-7 0-9 1.5ZV20',
  more: 'M12 5.5h.01M12 12h.01M12 18.5h.01',
  sliders:
    'M3 7h3m5 0h10M3 17h10m5 0h3M11 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0Zm7 10a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0Z',
  shield: 'M12 3 4.5 6v5.5c0 4.6 3.1 8 7.5 9.5 4.4-1.5 7.5-4.9 7.5-9.5V6Z',
  panel:
    'M5.5 4h13a1.5 1.5 0 0 1 1.5 1.5v13a1.5 1.5 0 0 1-1.5 1.5h-13a1.5 1.5 0 0 1-1.5-1.5v-13a1.5 1.5 0 0 1 1.5-1.5ZM15 4v16',
  speaker:
    'M11 5 6.5 9H3v6h3.5l4.5 4ZM15 9a4 4 0 0 1 0 6M17.8 6.2a8 8 0 0 1 0 11.6',
  history: 'M3 4v5h5M3 9a9 9 0 1 1 .5 7M12 7v5l3 2',
  tab: 'M4.5 5h15a1.5 1.5 0 0 1 1.5 1.5v11a1.5 1.5 0 0 1-1.5 1.5h-15a1.5 1.5 0 0 1-1.5-1.5v-11a1.5 1.5 0 0 1 1.5-1.5ZM3 9.5h18M10 5v4.5',
  settings:
    'M10.21 5.54L10.44 2.93L13.56 2.93L13.79 5.54L15.3 6.17L17.31 4.49L19.51 6.69L17.83 8.7L18.46 10.21L21.07 10.44L21.07 13.56L18.46 13.79L17.83 15.3L19.51 17.31L17.31 19.51L15.3 17.83L13.79 18.46L13.56 21.07L10.44 21.07L10.21 18.46L8.7 17.83L6.69 19.51L4.49 17.31L6.17 15.3L5.54 13.79L2.93 13.56L2.93 10.44L5.54 10.21L6.17 8.7L4.49 6.69L6.69 4.49L8.7 6.17ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0Z',
  print:
    'M7 8V4h10v4M7 17H4.5A1.5 1.5 0 0 1 3 15.5v-6A1.5 1.5 0 0 1 4.5 8h15A1.5 1.5 0 0 1 21 9.5v6a1.5 1.5 0 0 1-1.5 1.5H17M7 14h10v6H7Z',
  exit: 'M11 4H4v16h7m-1-8h11m-5-5 5 5-5 5',
  pin: 'M9 3h6v7l3 4H6l3-4ZM12 14v7M7 3h10',
  copy: 'M9.5 8h9a1.5 1.5 0 0 1 1.5 1.5v10a1.5 1.5 0 0 1-1.5 1.5h-9a1.5 1.5 0 0 1-1.5-1.5v-10a1.5 1.5 0 0 1 1.5-1.5ZM4 16V5.5A1.5 1.5 0 0 1 5.5 4H16',
  edit: 'M4 20l1-4L16.5 4.5a2.1 2.1 0 0 1 3 3L8 19ZM14.5 6.5l3 3',
  trash:
    'M4 6.5h16M9 6.5V4h6v2.5M6 6.5l.8 12A1.5 1.5 0 0 0 8.3 20h7.4a1.5 1.5 0 0 0 1.5-1.5l.8-12M10 10.5v6m4-6v6',
  globe: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M3 12h18M12 3q-8 9 0 18 8-9 0-18',
  zoom: 'M16 10a6 6 0 1 1-12 0 6 6 0 1 1 12 0Zm-1 5 6 6M7 10h6m-3-3v6',
}
const marks = {
  logo: '<path fill="currentColor" d="M1 21 10.1 3h3.8L23 21h-4.5L12 7.65 5.5 21Z"/><path fill="currentColor" d="m9.2 21 2.8-5.8 2.8 5.8Z"/>',
  Google:
    '<path fill="#4285f4" d="M22.6 12.2q0-1-.2-2H12v4.1h6a5.3 5.3 0 0 1-2.2 3.4l3.5 2.7c2-1.9 3.3-4.7 3.3-8.2"/> <path fill="#34a853" d="M12 23q4.5 0 7.3-2.6l-3.5-2.7c-3.5 2.2-8.4.8-10-3.5L2.2 17A11 11 0 0 0 12 23"/> <path fill="#fbbc05" d="M5.8 14.2a7 7 0 0 1 0-4.4L2.2 7a11 11 0 0 0 0 10Z"/><path fill="#ea4335" d="M12 5.3q2.6 0 4.6 1.8l3.1-3.1C14-1.5 5.4 1 2.2 7l3.6 2.8A6.6 6.6 0 0 1 12 5.3"/>',
  YouTube:
    '<rect x=".3" y="4" width="23.4" height="16" rx="4.6" fill="#ff0033"/><path fill="white" d="M10 8v8l6.5-4Z"/>',
  Wikipedia:
    '<text x="12" y="20" font-size="23" font-family="Georgia" text-anchor="middle" fill="#17191d">W</text>',
  GitHub:
    '<circle cx="12" cy="12" r="11" fill="#191c22"/><path fill="white" d="M7 9 6.8 5.8q1.6 0 3.2 1.3a11 11 0 0 1 4 0q1.6-1.3 3.2-1.3L17 9c3 3.6.1 7-3.3 7q.5.7.5 2v3h-4v-2q-3 .5-4-2l-1.3-1.4q1.2-.5 2.5 1.1 1.2 1.5 2.9.4l.4-1.1C7 16 4 12.6 7 9"/>',
  Maps: '<path fill="#e94539" d="M12 23C10 17 4 14 4 9a8 8 0 1 1 16 0c0 5-6 8-8 14Z"/><circle fill="white" cx="12" cy="9" r="3"/>',
}
function icon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
  svg.setAttribute('viewBox', '0 0 24 24')
  svg.setAttribute('aria-hidden', 'true')
  if (Object.hasOwn(marks, name)) {
    svg.classList.add('mark')
    svg.innerHTML = marks[name]
  } else {
    const path = document.createElementNS(svg.namespaceURI, 'path')
    path.setAttribute('d', paths[name] || paths.globe)
    if (name === 'more') path.setAttribute('stroke-width', '3.4')
    svg.append(path)
  }
  return svg
}
function elem(tag, cls = '', text = '') {
  const e = document.createElement(tag)
  e.className = cls
  e.textContent = text
  return e
}
function btn(label, ico, fn) {
  const b = elem('button')
  b.title = label
  b.type = 'button'
  b.setAttribute('aria-label', label)
  b.append(icon(ico))
  b.onclick = fn
  return b
}
