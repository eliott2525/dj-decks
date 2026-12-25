'use strict'
// Invented songs for the drawing, with their covers and waveforms. Nothing is loaded.
const clamp = (x, a, b) => Math.min(b, Math.max(a, x))
const clock = s => Math.floor(s / 60) + ':' + String(Math.floor(s % 60)).padStart(2, '0')

// Parts of a song, in bars: k kick, h hats, c clap, b bass, s stabs, p pad.
const FORMS = [
  [[16, 'kh'], [16, 'khcb'], [8, 'hsp'], [32, 'khcbs'], [16, 'p'], [8, 'hp'], [32, 'khcbs'], [16, 'khc']],
  [[8, 'h'], [16, 'kh'], [32, 'khcb'], [16, 'sp'], [32, 'khcbs'], [8, 'p'], [24, 'khcbs'], [16, 'kh']],
  [[16, 'k'], [16, 'khb'], [24, 'khcbs'], [24, 'p'], [40, 'khcbs'], [16, 'khb'], [8, 'h']],
]
const SONGS = [
  ['The Crooked Station', 'Osmin Ferrin', 126, 'Gm', 49, 0, 'x..x..x...x..x..', '..x.....x..x....'],
  ['Late Light', 'Copper Assembly', 124, 'Bm', 61.7, 1, '..x...x...x...x.', 'x.....x.....x...'],
  ['Paper Motion', 'Runa Varga', 128, 'Am', 55, 2, '..xx..xx..xx..xx', '...x..x....x..x.'],
  ['Granite Hour', 'Tunnel Works', 132, 'C♯m', 69.3, 0, '.xxx.xxx.xxx.xxx', '......x.......x.'],
  ['Heavy Up (Extended Mix)', 'Levan Crow', 122, 'Cm', 65.4, 1, 'x.....x.x.....x.', '..x..x....x..x..'],
  ['Number of Cinder', 'Otis Morrow', 123, 'D', 36.7, 2, '..x..x..x.x..x..', 'x...x.....x.....'],
  ['Slow Memory (Dub)', 'Zelda Varga', 120, 'G', 49, 0, 'x.......x..x....', '....x.......x...'],
  ['Wake Me at Eleven', 'Saskia Brandt', 134, 'Em', 41.2, 1, '.x.x.x.x.x.x.x.x', '..x...x...x...x.'],
  ['Keep the Season', 'Ora Tarrow', 126, 'Fm', 43.7, 2, '..x...xx..x...xx', 'x..x..x.........'],
  ['Gravel Machine', 'Milo Korr', 130, 'Gm', 49, 0, 'xx.xxx.xxx.xxx.x', '........x...x...'],
  ['Late Fever', 'Neon Union', 127, 'Bm', 61.7, 1, '..x...x...x..xx.', '.x..x..x..x..x..'],
  ['Chase Me Under', 'Paloma Reyes', 125, 'Am', 55, 2, 'x..x..x.x..x..x.', '..xx......xx....'],
]
const RATE = 150
const songs = SONGS.map(([title, artist, bpm, key, root, form, bass, stab], id) => {
  const parts = FORMS[form].flatMap(([bars, has]) => Array(bars).fill(has))
  const beat = 60 / bpm, first = .2 + id * .03
  const song = { id, title, artist, bpm, key, root, bass, stab, parts, beat, first, seconds: first + parts.length * 4 * beat + 1.5 }
  shape(song)
  return song
})

// How loud each sound is at a moment. The drawing and the sound both come from this.
function loud(s, t, e) {
  e.k = e.b = e.s = e.p = e.h = e.c = 0
  const n = (t - s.first) / s.beat, has = n < 0 ? undefined : s.parts[Math.floor(n / 4)]
  if (!has) return
  const beat = Math.floor(n), tb = (n - beat) * s.beat, six = Math.floor(n * 4), t6 = (n * 4 - six) * s.beat / 4
  e.tb = tb
  if (has.includes('k')) e.k = Math.exp(-tb * 7.5)
  if (has.includes('b') && s.bass[six % 16] === 'x') e.b = .62 * Math.exp(-t6 * 5) * Math.min(1, t6 * 200) * (e.k ? Math.min(1, tb * 7) : 1)
  if (has.includes('s')) for (let j = 0; j < 4; j++) if (s.stab[(six - j + 16) % 16] === 'x') { e.s = .5 * Math.exp(-(t6 + j * s.beat / 4) * 9); break }
  if (has.includes('p')) e.p = .34 + .12 * Math.sin(n * Math.PI / 8)
  if (has.includes('h')) { const th = ((n + .5) % 1) * s.beat; e.h = .34 * Math.exp(-th * 20) + .1 * Math.exp(-t6 * 40) }
  if (has.includes('c') && beat % 2) e.c = .5 * Math.exp(-tb * 15)
}
function shape(s) {
  const n = Math.ceil(s.seconds * RATE), e = {}
  s.low = new Float32Array(n); s.mid = new Float32Array(n); s.high = new Float32Array(n)
  let seed = s.id * 7919 + 1
  for (let i = 0; i < n; i++) {
    loud(s, i / RATE, e)
    seed = seed * 16807 % 2147483647
    const r = .86 + .14 * seed / 2147483647
    s.low[i] = Math.max(e.k, e.b, e.p * .3) * r
    s.mid[i] = Math.max(e.k * e.k * .55, e.s, e.p, e.b * .5) * r
    s.high[i] = Math.max(e.h, e.c, e.s * .35, e.p * .3, e.k ** 6 * .4) * r
  }
}

const covers = songs.map((s, i) => {
  const c = document.createElement('canvas'), g = c.getContext('2d'), S = c.width = c.height = 320
  const [a, b, d] = [['#e8452c', '#f6d9b8', '#1b1b1e'], ['#101a3c', '#f2b632', '#f5efe2'], ['#efe9dd', '#1c1c1c', '#d8412f'], ['#5c6660', '#cfd4c5', '#20241f'],
    ['#ff7ab2', '#5b1036', '#ffd4e4'], ['#130f10', '#ff5a1f', '#ffc26a'], ['#0f766e', '#a7f0dd', '#06302c'], ['#5b3bf2', '#c9f24b', '#16104a'],
    ['#f3c613', '#1a1a1a', '#fff5c4'], ['#c9ccd1', '#23262b', '#6d747e'], ['#0c0c12', '#33e0ff', '#ff3ea5'], ['#8f1d2c', '#f7a8a0', '#34060e']][i]
  const dot = (x, y, r, f) => { g.fillStyle = f; g.beginPath(); g.arc(x, y, r, 0, 7); g.fill() }
  g.fillStyle = a; g.fillRect(0, 0, S, S)
  ;[
    () => { dot(160, 215, 105, b); g.fillStyle = d; for (let y = 215; y < 320; y += 22) g.fillRect(0, y, S, 9) },
    () => { for (let r = 210; r > 10; r -= 26) dot(90, 90, r, r / 26 % 2 < 1 ? b : a); dot(90, 90, 20, d) },
    () => { g.fillStyle = b; for (let y = 0; y < 8; y++) for (let x = 0; x < 8; x++) if ((x * 5 + y * 3) % 7 < 3) g.fillRect(x * 40, y * 40, 40, 40); g.fillStyle = d; g.fillRect(120, 80, 80, 160) },
    () => { g.fillStyle = b; g.beginPath(); g.moveTo(0, 320); g.lineTo(110, 60); g.lineTo(190, 210); g.lineTo(240, 130); g.lineTo(320, 320); g.fill(); dot(248, 66, 26, d) },
    () => { g.strokeStyle = b; g.lineWidth = 15; for (let k = -2; k < 13; k++) { g.beginPath(); for (let x = 0; x <= S; x += 8) g.lineTo(x, k * 30 + 28 * Math.sin(x / 42 + k * .5)); g.stroke() } },
    () => { const f = g.createRadialGradient(160, 330, 20, 160, 300, 260); f.addColorStop(0, d); f.addColorStop(.45, b); f.addColorStop(1, a); g.fillStyle = f; g.fillRect(0, 0, S, S) },
    () => { g.fillStyle = b; for (let k = 0; k < 6; k++) g.fillRect(40 + k * 7, 40 + k * 42, 240 - k * 40, 24); dot(238, 236, 42, d) },
    () => { g.fillStyle = b; g.beginPath(); for (let k = 0; k < 24; k++) { const r = k % 2 ? 62 : 140; g.lineTo(160 + r * Math.cos(k * Math.PI / 12), 160 + r * Math.sin(k * Math.PI / 12)) } g.fill(); dot(160, 160, 34, d) },
    () => { g.fillStyle = b; g.fillRect(0, 160, 160, 160); dot(160, 160, 100, c0(b)); g.fillStyle = a; g.beginPath(); g.moveTo(160, 160); g.arc(160, 160, 100, Math.PI / 2, Math.PI); g.fill() },
    () => { g.fillStyle = b; for (let k = 0; k < 40; k++) { const h = 40 + 130 * Math.abs(Math.sin(k * .7) * Math.cos(k * .23)); g.fillRect(k * 8 + 1, 160 - h, 5, 2 * h) } },
    () => { g.globalCompositeOperation = 'screen'; dot(130, 140, 92, b); dot(196, 190, 92, d) },
    () => { for (let k = 0; k < 9; k++) { g.save(); g.translate(160, 160); g.rotate(k * .22); g.strokeStyle = k % 2 ? b : d; g.lineWidth = 8; g.strokeRect(-140 + k * 14, -140 + k * 14, 280 - k * 28, 280 - k * 28); g.restore() } },
  ][i]()
  function c0(x) { return x }
  return `url(${c.toDataURL()})`
})

function fit(canvas) {
  const scale = window.devicePixelRatio || 1, w = Math.round(canvas.clientWidth * scale), h = Math.round(canvas.clientHeight * scale)
  if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h }
  const g = canvas.getContext('2d'); g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, w, h)
  return [g, w, h, scale]
}
const inks = new Map()
function ink(canvas, name) {
  if (!inks.has(canvas)) inks.set(canvas, {})
  return inks.get(canvas)[name] ??= getComputedStyle(canvas).getPropertyValue('--' + name).trim()
}
// One closed shape for each colour. `way`: 0 both sides, 1 up from the bottom, -1 down from the top.
function wave(g, song, start, span, w, h, way, soft = 0) {
  const step = span / w, i0 = Math.floor(start / step), per = step * RATE
  const base = way === 0 ? h / 2 : way === 1 ? h : 0, tall = way === 0 ? h / 2 - 1 : h - 2
  ;['low', 'mid', 'high'].forEach((name, band) => {
    const data = song[name], top = []
    for (let k = 0; k <= w + 1; k++) {
      const f = (i0 + k) * per
      let y = 0
      if (f >= 0 && f < data.length) {
        if (per > 1) {
          let sum = 0, n = 0
          for (let j = Math.floor(f), to = Math.min(data.length, Math.ceil(f + per)); j < to; j++) { if (data[j] > y) y = data[j]; sum += data[j]; n++ }
          y = y * (1 - soft) + sum / n * soft
        } else { const j = Math.floor(f), q = f - j; y = data[j] * (1 - q) + (data[j + 1] ?? 0) * q }
      }
      top.push(Math.min(1, y * (1 + soft * .75)) * tall * [.96, .8, .62][band])
    }
    const shift = -(start / step - i0)
    g.fillStyle = ink(g.canvas, name)
    g.beginPath(); g.moveTo(shift, base)
    for (let k = 0; k < top.length; k++) g.lineTo(k + shift, way === -1 ? top[k] : base - top[k])
    if (way) g.lineTo(top.length + shift, base)
    else for (let k = top.length - 1; k >= 0; k--) g.lineTo(k + shift, base + top[k])
    g.fill()
  })
}

// The whole song as thin bars.
function bars(g, song, w, h, scale) {
  const wide = 2 * scale, step = Math.max(3, Math.round(3.6 * scale)), n = Math.floor(w / step), per = song.low.length / n
  g.fillStyle = ink(g.canvas, 'bar'); g.beginPath()
  for (let k = 0; k < n; k++) {
    let sum = 0, m = 0
    for (let j = Math.floor(k * per), to = Math.min(song.low.length, (k + 1) * per); j < to; j += 3) { sum += song.low[j] * 1.5 + song.mid[j] * .7 + song.high[j] * .5; m++ }
    const x = Math.sin(k * 12.9898 + song.id * 7) * 43758, tall = Math.max(wide, Math.min(1, sum / m * (.72 + .5 * (x - Math.floor(x)))) * h)
    g.roundRect(k * step, (h - tall) / 2, wide, tall, wide / 2)
  }
  g.fill()
}

