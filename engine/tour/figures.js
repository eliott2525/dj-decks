// The drawings inside the lesson. Where it says so, the engine itself calculates the lines.
import './deck.js'
import { $, C, canvas, choose, clamp, dot, line, near, seen, soft, still, words } from './canvas.js'
import { RATE } from './music.js'
import { deck, loaded, on, plain, track } from './sound.js'
import { running, setTempo } from './player.js'
import * as F from './facts.js'

const html = (el, text) => { el.innerHTML = text }
const minus = (n) => String(n).replace('-', '−')
const easeOut = (x) => 1 - (1 - clamp(x, 0, 1)) ** 3

// ---------------------------------------------------------------- the six parts
{
  const svg = $('#plan'), text = $('#part-text')
  const box = (id, x, y, w, h, title, sub, extra = '') => `<g class="part ${extra}" data-part="${id}" tabindex="0" role="button" aria-label="${title}"><rect x="${x}" y="${y}" width="${w}" height="${h}" rx="14"/><text x="${x + 18}" y="${y + 34}" class="t">${title}</text><text x="${x + 18}" y="${y + 59}">${sub}</text></g>`
  const wire = (id, d, extra = '') => `<path class="wire ${extra}" id="w-${id}" d="${d}"/>`
  html(svg, `
    <rect class="calm" x="0" y="0" width="560" height="392" rx="18"/>
    <rect class="hard" x="0" y="396" width="560" height="404" rx="18"/>
    <text x="280" y="376" text-anchor="middle" class="zone">May take its time</text><text x="280" y="430" text-anchor="middle" class="zone light">Never waits</text>
    ${wire('hands-app', 'M145 44V84')}${wire('file-decode', 'M415 44V84')}${wire('app-live', 'M145 160V206')}${wire('decode-track', 'M415 160V206')}
    ${wire('live-core', 'M145 282V466')}${wire('track-core', 'M415 282V466')}${wire('core-card', 'M280 648V684')}${wire('card-speaker', 'M280 748V774')}<text x="280" y="794" text-anchor="middle" class="zone light">Speaker</text>
    ${wire('core-decode', 'M532 540H546V122H532', 'back')}
    <text x="145" y="32" text-anchor="middle" class="end">Your hands</text><text x="415" y="32" text-anchor="middle" class="end">Music file</text>
    ${box('app', 28, 84, 234, 76, 'The window', 'app')}${box('decode', 298, 84, 234, 76, 'Reading files', 'decode')}
    ${box('live', 28, 206, 234, 76, 'The clock', 'live')}${box('track', 298, 206, 234, 76, 'Track in memory', 'read only')}
    <g class="queue"><rect x="118" y="318" width="54" height="26" rx="13"/><circle cx="133" cy="331" r="4"/><circle cx="145" cy="331" r="4"/><circle cx="157" cy="331" r="4"/></g>
    ${box('core', 28, 466, 504, 182, 'The engine', 'core')}
    <g class="inner"><text x="46" y="568">Presses</text><text x="46" y="594">Places</text><text x="46" y="620">Reading, volume</text></g>
    ${box('stretch', 306, 546, 206, 82, 'Key lock', 'stretch', 'in')}
    ${box('card', 166, 684, 228, 64, 'Sound card', '', 'out')}
    <circle class="ball" r="9" cx="-40" cy="-40"/>`)
  const ball = svg.querySelector('.ball'), tabs = [...document.querySelectorAll('[data-journey]')]
  const pick = (id) => {
    const [title, name, size, what, why, from] = F.PARTS[id]
    html(text, `<h3>${title}</h3><p class="meta"><code>${name}</code><span>${size}</span></p><p>${what}</p><p>${why}</p><p>${from}</p>`)
    svg.querySelectorAll('.part').forEach((p) => p.classList.toggle('is-on', p.dataset.part === id))
    tabs.forEach((b) => b.setAttribute('aria-pressed', false))
  }
  svg.querySelectorAll('.part').forEach((p) => {
    const go = () => { run++; clear(); pick(p.dataset.part) }
    p.onclick = go
    p.onkeydown = (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); go() } }
  })
  let run = 0
  const clear = () => { ball.classList.remove('is-out'); svg.querySelectorAll('.wire').forEach((w) => w.classList.remove('is-on')) }
  const travel = (id, ms, mine) => new Promise((done) => {
    const path = svg.querySelector('#w-' + id), long = path.getTotalLength()
    path.classList.add('is-on'); ball.classList.add('is-out')
    let from
    const step = (t) => {
      if (mine !== run) return done(false)
      from ??= t
      const x = still.matches ? 1 : clamp((t - from) / ms, 0, 1), p = path.getPointAtLength(long * soft(x))
      ball.setAttribute('cx', p.x); ball.setAttribute('cy', p.y)
      x < 1 ? requestAnimationFrame(step) : done(true)
    }
    requestAnimationFrame(step)
  })
  const wait = (ms) => new Promise((f) => setTimeout(f, ms))
  tabs.forEach((b) => {
    b.setAttribute('aria-pressed', false)
    b.onclick = async () => {
      const mine = ++run, [title, steps] = F.JOURNEYS[b.dataset.journey]
      clear()
      tabs.forEach((o) => o.setAttribute('aria-pressed', o === b))
      svg.querySelectorAll('.part').forEach((p) => p.classList.remove('is-on'))
      html(text, `<h3>${title}</h3><ol class="way-list">${steps.map(([, t]) => `<li>${t}</li>`).join('')}</ol>`)
      const items = [...text.querySelectorAll('li')]
      for (const [i, [id]] of steps.entries()) {
        items.forEach((li, k) => li.classList.toggle('is-on', k === i))
        if (!await travel(id, 1100, mine)) return
        await wait(still.matches ? 300 : 1500)
        if (mine !== run) return
      }
      items.forEach((li) => li.classList.add('is-on'))
    }
  })
  pick('core')
  // A press on the real deck goes through the drawing, quicker.
  on('press', async (name) => {
    if (tabs.some((b) => b.getAttribute('aria-pressed') === 'true') || still.matches) return
    const mine = ++run
    clear()
    for (const id of ['hands-app', 'app-live', 'live-core', 'core-card', 'card-speaker']) if (!await travel(id, 260, mine)) return
    await wait(500)
    if (mine === run) clear()
  })
}

// ---------------------------------------------------------------- one block
{
  const art = [
    '<circle cx="14" cy="20" r="5"/><circle cx="32" cy="20" r="5" class="o"/><circle cx="50" cy="20" r="5" class="o"/>',
    '<path d="M6 34 58 6"/><path d="M14 34v-4M26 34v-9M38 34V20M50 34V10" class="o"/>',
    '<path d="M4 34C20 34 22 6 32 6S44 34 60 34"/><path d="M32 34V6" class="o"/>',
    '<path d="M4 32C10 8 22 8 28 32M20 32C26 8 38 8 44 32M36 32C42 8 54 8 60 32"/>',
    '<path d="M4 34 20 8H44L60 34"/>',
    '<path d="M4 20h44M40 11l9 9-9 9"/>',
  ]
  html($('#work'), F.WORK.map(([t, s], i) => `<li><svg viewBox="0 0 64 40" aria-hidden="true">${art[i]}</svg><b>${t}</b><span>${s}</span></li>`).join(''))
}

// ---------------------------------------------------------------- which number comes next: the engine draws
const make = () => loaded.then(() => new globalThis.TourDeck(deck.module, RATE, track))
{
  const again = canvas($('#place-chart'), draw, () => made && at < 1)
  const T = [
    { name: 'Play and Pause', tempo: 0, keys: [[.3, 'play', 0, 'Play'], [2.2, 'play', 0, 'Pause'], [3, 'play', 0, 'Play']], say: 'While it plays, the line climbs. Each second of time is one second of music. Pause makes it flat, and it goes back a little, to the sound you were hearing.' },
    { name: 'Cue', keys: [[.3, 'play', 0, 'Play'], [1.8, 'cueDown', 0, 'Cue'], [1.9, 'cueUp'], [2.7, 'play', 0, 'Play']], say: 'Cue makes the line jump back to the cue point, and wait there. The jump itself makes no sound: the volume falls in 10 ms, and the rest happens in silence.' },
    { name: 'Loop', keys: [[.05, 'play', 0, 'Play'], [.55, 'loopIn', 0, 'Loop in'], [1.5, 'loopOut', 0, 'Loop out'], [3.7, 'exit', 0, 'Exit']], say: 'At the end of the loop, the line jumps back by exactly two beats. Each jump is audible, so it needs a blend. After Exit, the line goes on.' },
    { name: 'Tempo', keys: [[.05, 'play', 0, 'Play'], [1.5, 'tempo', .16, '+16%'], [3.2, 'tempo', -.16, '−16%']], say: 'Tempo changes how steep the line is. It bends over 10 ms, because a sudden corner clicks. Key lock keeps the notes, and the line stays the same.' },
    { name: 'The hand', keys: [[.05, 'play', 0, 'Play'], [1.5, 'hand', 0, 'Touch'], [3.2, 'let', 0, 'Let go']], say: 'Under the hand, the line follows your finger, also backwards. When you let go, the deck’s own speed comes back in 10 ms.' },
  ]
  let made, at = 0, from = 0, now = 0
  const cache = []
  async function pick(i) {
    now = i
    html($('#place-say'), T[i].say)
    try { cache[i] ??= await simulate(T[i]) } catch { return again() }
    if (now !== i) return
    made = cache[i]; at = 0; from = performance.now(); again()
  }
  async function simulate({ keys }) {
    const d = await make(), beat = track.beat, step = 441, list = [], delay = 220
    d.press('keyLock', 0, 0, 0); d.press('quantize', 1, 0, 0)
    let k = 0, touching = null
    for (let n = 0; n < 480; n++) {
      const f = n * step, t = f / RATE
      while (keys[k] && keys[k][0] <= t) {
        const [, name, value] = keys[k++]
        if (name === 'hand') touching = t
        else if (name === 'let') { d.hand(1, f + delay, way(t - touching), false); touching = null } else d.press(name, value, f + delay, Math.max(0, f - 256))
      }
      if (touching !== null) d.hand(1, f + delay, way(t - touching), true)
      d.render(step)
      list.push(d.status().position / beat)
    }
    return { list, keys: keys.filter((x) => x[3]) }
  }
  const way = (t) => -.42 * Math.sin(t * 5.4) * soft(t / .3)
  function draw(c, w, h, time) {
    const left = 34, right = w - 10, top = 34, bottom = h - 30
    const X = (n) => left + n / 480 * (right - left)
    if (!made) return words(c, deck.broken ? 'The engine draws here. It isn’t in the page yet.' : 'The engine is loading', left, h / 2, C.text)
    const high = Math.ceil(Math.max(...made.list) + .3), Y = (b) => bottom - b / high * (bottom - top)
    for (let b = 0; b <= high; b++) { c.fillStyle = b % 4 ? '#2b3438' : C.line; c.fillRect(left, Y(b), right - left, 1); if (b % 2 === 0) words(c, b, left - 8, Y(b) + 4, C.dim, 'right', 12) }
    words(c, 'Place in the track, in beats', left, 16, C.dim, 'left', 12)
    words(c, 'Time, 4.8 seconds', right, h - 8, C.dim, 'right', 12)
    at = still.matches ? 1 : clamp((time - from) / 3200, 0, 1)
    const upTo = Math.floor(at * 479), points = []
    for (let n = 0; n <= upTo; n++) {
      if (n && made.list[n] < made.list[n - 1] - .5) { line(c, [[X(n - 1), Y(made.list[n - 1])], [X(n), Y(made.list[n])]], C.other, 1.5, [3, 5]); points.push(null) }
      points.push([X(n), Y(made.list[n])])
    }
    line(c, points, C.ours, 3)
    made.keys.forEach(([t, , , label], i) => {
      const n = t * 100
      if (n > upTo) return
      c.fillStyle = 'rgba(243,171,23,.35)'; c.fillRect(X(n), top - 8, 1, bottom - top + 8)
      dot(c, X(n), Y(made.list[n | 0]), 5, C.wait)
      words(c, label, clamp(X(n) + 5, left, right - 50), top - 4 + (i % 2) * 15, C.text, 'left', 12)
    })
    dot(c, X(upTo), Y(made.list[upTo]), 6, '#fff')
  }
  choose($('#place-tabs'), T.map((t) => t.name), pick)
  near($('#place'), () => pick(0))
  on('status', () => { if (deck.broken) again() })
}

// ---------------------------------------------------------------- a press happens in the past
{
  const input = $('#card-delay'), wave = Array.from({ length: 900 }, (_, i) => (i > 450 ? Math.exp(-(i - 450) / 130) * Math.sin(Math.sqrt(i - 450) * 2.4) : .05 * Math.sin(i * .5)))
  const again = canvas($('#press-chart'), (c, w, h) => {
    const d = +input.value, small = w < 560, zero = w * (small ? .2 : .26), per = (w - zero - (small ? 16 : 90)) / 72, y = h * .5
    c.beginPath()
    for (let x = 0; x < w; x++) { const v = wave[clamp(Math.round(450 + (x - zero) / per * 6), 0, 899)] * h * .22; x ? c.lineTo(x, y - v) : c.moveTo(x, y - v) }
    c.strokeStyle = '#7f8d93'; c.lineWidth = 2; c.stroke()
    const e = zero + (d + 5.8) * per
    c.fillStyle = 'rgba(37,88,214,.1)'; c.fillRect(zero, y - h * .28, e - zero, h * .56)
    c.fillStyle = '#12934c'; c.fillRect(zero - 1.5, y - h * .32, 3, h * .64)
    c.fillStyle = '#2558d6'; c.fillRect(e - 1.5, y - h * .36 - 12, 3, h * .68 + 12)
    words(c, small ? 'You hear this' : 'You hear this, and press Pause', small ? 4 : zero, y - h * .36, '#23292c', small ? 'left' : 'center')
    words(c, 'The engine is here', clamp(e, 110, w - 8), y - h * .36 - 20, '#23292c', e > w * .7 ? 'right' : 'center')
    const a = y + h * .36
    line(c, [[e, a], [zero + 6, a]], '#12934c', 2.5); line(c, [[zero + 13, a - 6], [zero + 5, a], [zero + 13, a + 6]], '#12934c', 2.5)
    words(c, `back by ${(d + 5.8).toFixed(1)} ms`, Math.max(zero + 14, (zero + e) / 2 - 40), a + 19, '#23292c')
  })
  const show = () => {
    const d = +input.value
    $('#card-out').textContent = `${d} ms`
    html($('#press-say'), `With the easy way, the pause lands ${(d + 5.8).toFixed(1)} ms after the kick that you meant. Our deck goes back to it. A new sound after Play comes ${(d + 5.8 + 3).toFixed(1)} ms after your finger: the card, one block of 5.8 ms, and 3 ms of our own.`)
    again()
  }
  input.oninput = show; show()
}

// ---------------------------------------------------------------- a start
{
  const pad = (t) => .34 * Math.sin(t * .69 + 1.3) + .2 * Math.sin(t * 1.38 + .4)
  const kick = (t) => t < 0 ? 0 : (.75 * Math.sin(2 * Math.PI * (.047 * t + 5.4 * (1 - Math.exp(-t * .034)))) + .5 * Math.sin(t * 5.1) * Math.exp(-t * 1.1)) * Math.exp(-t * .02)
  const ways = [
    { name: 'Cut', gain: (t) => +(t >= 0), color: C.wrong, say: 'The sound begins at full volume. The wave jumps from silence to a high value at once. You hear that jump as a click.' },
    { name: 'Rise on the kick', gain: (t) => soft(t / 5), color: C.other, say: 'No jump. But the first 5 ms of the kick are quiet, and those are its attack. The kick feels soft.' },
    { name: 'Start 2 ms before', gain: (t) => soft((t + 2) / 2), color: C.ours, say: 'The rise is over when the kick begins. Nothing jumps, and the whole attack is there.' },
  ]
  let i = 0, shown = { ...ways[0] }, blend = 1, old = ways[0], from = 0
  const again = canvas($('#start-chart'), (c, w, h, time) => {
    blend = still.matches ? 1 : clamp((time - from) / 380, 0, 1)
    const left = 12, right = w - 12, X = (t) => left + (t + 5) / 19 * (right - left), y = h * .5, tall = h * .29
    const gain = (t) => old.gain(t) + (ways[i].gain(t) - old.gain(t)) * easeOut(blend)
    c.fillStyle = 'rgba(243,171,23,.13)'; c.fillRect(X(0), 24, X(5) - X(0), h - 48)
    c.fillStyle = C.wait; c.fillRect(X(0) - 1, 24, 2, h - 48)
    words(c, 'Cue point', X(0) + 7, 18, C.text, 'left', 12)
    words(c, 'attack of the kick', X(0) + 7, h - 30, '#c3b27f', 'left', 12)
    const list = (f) => Array.from({ length: 500 }, (_, k) => { const t = -5 + k / 499 * 19; return [X(t), y - f(t) * tall] })
    line(c, list((t) => pad(t) + kick(t)), '#4a565c', 1.5)
    line(c, list((t) => gain(t)), ways[i].color, 1.5, [5, 5])
    line(c, list((t) => gain(t) * (pad(t) + kick(t))), '#eef2f3', 2.5)
    words(c, 'volume', X(12.2), y - tall - 7, C.dim, 'left', 12)
    for (let t = -4; t <= 12; t += 4) words(c, t === 0 ? '0 ms' : minus(t), X(t), h - 6, C.dim, 'center', 12)
  }, () => blend < 1)
  const press = choose($('#start-tabs'), ways.map((w) => w.name), (k) => { old = ways[i]; i = k; from = performance.now(); blend = 0; html($('#start-say'), ways[k].say); again() })
  press(0)
}

// ---------------------------------------------------------------- between two numbers
{
  const f = 15000 / RATE, song = (n) => Math.sin(2 * Math.PI * f * n + .6), N = 35
  const weight = (d) => { const x = Math.abs(d) < 1e-9 ? 1 : Math.sin(Math.PI * d) / Math.PI / d, a = clamp(d / N, -1, 1); return x * (.42 + .5 * Math.cos(Math.PI * a) + .08 * Math.cos(2 * Math.PI * a)) }
  const read = [(p) => { const i = Math.floor(p); return song(i) + (song(i + 1) - song(i)) * (p - i) }, (p) => { let s = 0; for (let n = Math.floor(p) - N + 1; n <= Math.floor(p) + N; n++) s += song(n) * weight(p - n); return s }]
  let way = 0
  const input = $('#between-at')
  const again = canvas($('#between-chart'), (c, w, h) => {
    const p = 2 + input.value / 1000 * 8, y = h * .42, tall = h * .3, X = (n) => 14 + n / 12 * (w - 28)
    line(c, Array.from({ length: 600 }, (_, k) => { const n = k / 50; return [X(n), y - song(n) * tall] }), '#5b686e', 1.5)
    const curve = Array.from({ length: 481 }, (_, k) => { const n = k / 40; return [X(n), y - read[way](n) * tall] })
    line(c, curve, way ? C.ours : C.wrong, 2.5)
    const low = h * .86
    for (let n = 0; n <= 12; n++) {
      const g = way ? weight(p - n) : Math.max(0, 1 - Math.abs(p - n))
      c.fillStyle = way ? C.ours : C.wrong; c.fillRect(X(n) - 4, g > 0 ? low - g * h * .13 : low, 8, Math.abs(g) * h * .13)
      dot(c, X(n), y - song(n) * tall, 4.5, '#eef2f3')
    }
    words(c, way ? 'Weight of each number. 58 more lie outside.' : 'Weight of each number', 14, h - 6, C.dim, 'left', 12)
    c.fillStyle = 'rgba(243,171,23,.4)'; c.fillRect(X(p) - .5, 10, 1, low - 10)
    dot(c, X(p), y - song(p) * tall, 5, C.screen, '#dfe6e8'); dot(c, X(p), y - read[way](p) * tall, 6, C.wait)
    const off = Math.abs(read[way](p) - song(p)) * 100
    $('#between-out').textContent = off < .05 ? 'less than 0.1% off' : `${off.toFixed(off < 10 ? 1 : 0)}% off`
  })
  input.oninput = again
  choose($('#between-tabs'), ['A line between two', 'All 70 neighbours'], (k) => { way = k; again() })
}

// ---------------------------------------------------------------- the jump of a loop
{
  const input = $('#blend'), sizes = [0, 5, 10, 15, 20, 40], button = $('#loop-listen')
  const says = [
    'A cut. The wave jumps at the beat. On many loops you hear that as a click.',
    'Short, and already without a click on most music. You gave it 5 points out of 5.',
    'Our choice. No click, and the end of the loop keeps its rhythm. You gave it 5 points out of 5.',
    'Also 5 points out of 5. It mixes a bit more of two places.',
    'Now the end of the loop fades early, and the next kick already begins to sound under it. You gave it 3 points.',
    'Our own score liked this most. You heard that the rhythm gets blurred, and gave it 3 points.',
  ]
  const ms = () => sizes[input.value]
  let START = 0, LENGTH = 0, size = 1
  const mix = (n, side) => track.samples[2 * Math.round(n) + side] || 0
  const mono = (n) => (mix(n, 0) + mix(n, 1)) / 2
  let shown = 10, goal = 10
  const again = canvas($('#loop-chart'), (c, w, h) => {
    shown += (goal - shown) * (still.matches ? 1 : .2)
    if (Math.abs(goal - shown) < .05) shown = goal
    if (!track) return words(c, 'The music is loading', 14, h / 2, C.dim)
    const X = (t) => 12 + (t + 50) / 75 * (w - 24), rows = [h * .2, h * .5, h * .82], tall = h * .15, end = START + LENGTH
    const up = (t) => shown < .3 ? +(t >= 0) : soft((t + shown) / shown)
    c.fillStyle = 'rgba(255,255,255,.07)'; c.fillRect(X(-shown), 0, X(0) - X(-shown), h - 18)
    const wave = (y, f, gain, color, width) => { const p = []; for (let x = 12; x < w - 12; x += .75) { const t = (x - 12) / (w - 24) * 75 - 50; p.push([x, y - f(t * RATE / 1000) * gain(t) * tall * size]) } line(c, p, color, width) }
    wave(rows[0], (n) => mono(end + n), () => 1, '#475359', 1); wave(rows[1], (n) => mono(START + n), () => 1, '#475359', 1)
    wave(rows[0], (n) => mono(end + n), (t) => 1 - up(t), C.other, 1.8); wave(rows[1], (n) => mono(START + n), up, C.ours, 1.8)
    const p = []
    for (let x = 12; x < w - 12; x += .75) { const t = (x - 12) / (w - 24) * 75 - 50, n = t * RATE / 1000; p.push([x, rows[2] - (mono(end + n) * (1 - up(t)) + mono(START + n) * up(t)) * tall * size]) }
    line(c, p, '#eef2f3', 1.8)
    c.fillStyle = C.wait; c.fillRect(X(0) - 1, 0, 2, h - 18)
    words(c, 'End of this lap', 14, rows[0] - tall - 4, C.text, 'left', 12); words(c, 'Start of the next lap', 14, rows[1] - tall - 4, C.text, 'left', 12); words(c, 'What you hear', 14, rows[2] - tall - 4, C.text, 'left', 12)
    words(c, 'the beat', X(0), h - 4, C.dim, 'center', 12)
    if (w > 480 || ms() < 30) words(c, '−40 ms', X(-40), h - 4, C.dim, 'center', 12)
  }, () => shown !== goal)
  let source, turn = 0
  const stop = () => { turn++; source?.stop(); source = null; button.setAttribute('aria-pressed', false); button.textContent = 'Listen to this loop' }
  const listen = async () => {
    const mine = ++turn
    const c = await plain()
    if (mine !== turn) return
    if (deck.status.state === 'playing') await running(false)
    const n = Math.round(LENGTH), b = c.createBuffer(2, n, RATE), N = Math.round(ms() * RATE / 1000)
    for (const side of [0, 1]) {
      const out = b.getChannelData(side)
      for (let i = 0; i < n; i++) { const g = N && i >= n - N ? soft((i - n + N) / N) : 0; out[i] = .8 * (mix(START + i, side) * (1 - g) + (g ? mix(START + i - n, side) * g : 0)) }
    }
    const next = c.createBufferSource()
    next.buffer = b; next.loop = true; next.connect(c.destination); source?.stop(); next.start(); source = next
    button.setAttribute('aria-pressed', true); button.textContent = 'Stop'
  }
  button.onclick = () => source ? stop() : listen()
  on('press', () => { if (source) stop() })
  new IntersectionObserver(([e]) => { if (!e.isIntersecting && source) stop() }).observe($('#loop-chart'))
  const show = () => { goal = ms(); $('#blend-out').textContent = goal ? `${goal} ms` : 'none'; html($('#loop-say'), says[input.value]); if (source) listen(); again() }
  input.oninput = show; show()
  on('track', ({ beat, loop }) => { START = loop.start * beat; LENGTH = loop.beats * beat; size = 0; for (let t = -50; t < 25; t += .05) size = Math.max(size, Math.abs(mono(START + t * RATE / 1000)), Math.abs(mono(START + LENGTH + t * RATE / 1000))); size = .95 / (size || 1); if (source) stop(); again() })
}

// ---------------------------------------------------------------- key lock
{
  const input = $('#grain-tempo')
  const again = canvas($('#grain-chart'), (c, w, h) => {
    const speed = 1 + input.value / 100, small = w < 560, count = small ? 7 : 11, gap = (w - 60) / count, size = gap * 1.9, up = h * .28, down = h * .76, tall = h * .13
    const hit = (n) => ((n % 3.5) + 3.5) % 3.5 // a drum each 3.5 grains of the track
    const wave = (n) => { const k = hit(n); return .3 * Math.sin(n * 9) + .75 * Math.exp(-k * 2.6) * Math.sin(k * 17) }
    words(c, 'The track', 12, up - tall - 26, C.text, 'left', 12); words(c, 'What you hear', 12, down - tall - 26, C.text, 'left', 12)
    const strip = (y, place, color, a = 12, b = w - 12) => { const p = []; for (let x = a; x < b; x++) p.push([x, y - wave(place(x)) * tall]); line(c, p, color, 1.5) }
    strip(up, (x) => (x - 30) / gap, '#5b686e')
    for (let i = 0; i < count; i++) {
      const out = 30 + (i + .5) * gap, from = 30 + (i + .5) * speed * gap
      if (from > w + size) continue
      const drum = [...Array(20).keys()].some((k) => Math.abs(k * 3.5 - (from - 30) / gap) < .55)
      const color = drum ? C.wait : C.ours
      line(c, [[from, up + tall + 6], [out, down - tall - 14]], color, drum ? 2.5 : 1.5)
      const hump = (x, y) => { const p = []; for (let k = 0; k <= 30; k++) p.push([x - size / 2 + size * k / 30, y - tall - 4 - 12 * Math.sin(Math.PI * k / 30) ** 2]); line(c, p, color, drum ? 2.5 : 1.5) }
      hump(from, up); hump(out, down)
    }
    strip(down, (x) => { const n = (x - 30) / gap; return n * speed }, '#eef2f3')
    words(c, small ? 'Yellow: a drum attack' : 'Yellow grains hold a drum attack. They are copied as they are.', w - 12, h - 6, C.dim, 'right', 12)
  })
  const show = () => { const v = +input.value; $('#grain-out').textContent = v ? `${v > 0 ? '+' : '−'}${Math.abs(v)}%` : '0%'; again() }
  input.oninput = () => { show(); if (deck.status.state === 'playing') setTempo(+input.value) }
  show()
  $('#hear-lock').onclick = async () => { await running(true); setTempo(+input.value, true) }
  $('#hear-free').onclick = async () => { await running(true); setTempo(+input.value, false) }
  on('status', (s) => { const plays = s.state === 'playing' && s.tempo; $('#hear-lock').setAttribute('aria-pressed', !!plays && s.keyLock); $('#hear-free').setAttribute('aria-pressed', !!plays && !s.keyLock) })
  html($('#exam'), `<p class="bars-head"><span></span><span>Points in the exam, fewer is better</span><span>Your ears, of 25</span></p>` + F.EXAM.map(([n, v, ears], i) => `<p class="bar${i ? '' : ' ours'}"><span>${n}</span><span class="track"><i style="--w:${v / 26 * 100}%"></i><b>${v.toFixed(1)}</b></span><span class="n">${ears}</span></p>`).join(''))
  seen($('#exam'), () => $('#exam').classList.add('go'))
}

// ---------------------------------------------------------------- the hand
{
  const strip = $('#strip'), LONG = 1300
  let reports = [], truth = [], chase = [], ours = [], t0 = performance.now() - LONG - 200, ran = 0, place = 0, real = 0, goalOfHand = 0, half = 0, held = null, lastReport = 0, auto = true, nextGap = 12
  const path = (t) => { // the straight line between reports
    let i = reports.length - 1
    while (i > 0 && reports[i][0] > t) i--
    const a = reports[i], b = reports[i + 1]
    return !a ? 0 : !b || t < a[0] ? a[1] : a[1] + (b[1] - a[1]) * (t - a[0]) / (b[0] - a[0])
  }
  const tick = () => {
    const now = performance.now() - t0
    if (now - ran > LONG + 5000) ran = now - 20
    else if (now - ran > LONG + 400) ran = now - LONG - 200
    for (; ran < now; ran++) {
      // A browser tells the mouse in uneven steps. A finger moves smoothly, so the drawing does too.
      if (!auto) { half += (goalOfHand - half) * .05; real += (half - real) * .05 }
      if (auto) real = 62 * Math.sin(ran / 260) + 26 * Math.sin(ran / 97)
      if (ran - lastReport >= nextGap) { lastReport = ran; nextGap = 8 + Math.random() * 8; reports.push([ran, real]) }
      const goal = reports.at(-1)?.[1] ?? 0
      place += (goal - place) * .16
      let sum = 0, all = 0
      for (let k = 0; k <= 14; k += 2) { const x = k / 14, g = 30 * x * x * (1 - x) ** 2; sum += g * path(ran - 17 - k); all += g }
      chase.push([ran, place]); ours.push([ran, sum / all])
    }
    const old = ran - LONG - 60
    for (const l of [chase, ours, reports]) { let k = 0; while (l[k] && l[k][0] < old) k++; if (k > 100 || l === reports && k > 5) l.splice(0, k - 2) }
  }
  const fast = (l, i) => l[i - 3] ? (l[i][1] - l[i - 3][1]) / 3 : 0
  canvas($('#hand-chart'), (c, w, h) => {
    tick()
    const X = (t) => w - 14 - (ran - t) / LONG * (w - 14), mid = h * .27, low = h * .76, a = h * .22 / 95, b = h * .19 / 1.6
    c.fillStyle = C.line; c.fillRect(0, h * .53, w, 1); c.fillRect(0, low, w, 1)
    words(c, 'Place', 10, 17, C.dim, 'left', 12); words(c, 'Speed', 10, h * .53 + 18, C.dim, 'left', 12)
    line(c, chase.map(([t, v]) => [X(t), mid - clamp(v, -100, 100) * a]), C.wrong, 1.5)
    line(c, ours.map(([t, v]) => [X(t), mid - clamp(v, -100, 100) * a]), C.ours, 2.5)
    for (const [t, v] of reports) dot(c, X(t), mid - clamp(v, -100, 100) * a, 2.6, '#eef2f3', null)
    line(c, chase.map(([t], i) => [X(t), low - clamp(fast(chase, i), -1.8, 1.8) * b]), C.wrong, 1.5)
    line(c, ours.map(([t], i) => [X(t), low - clamp(fast(ours, i), -1.8, 1.8) * b]), C.ours, 2.5)
    strip.style.backgroundPositionX = `${real}px`
  }, () => !still.matches || held !== null)
  strip.onpointerdown = (e) => { strip.setPointerCapture(e.pointerId); held = [e.clientX, goalOfHand = half = real = clamp(real, -90, 90)]; auto = false }
  strip.onpointermove = (e) => { if (held) goalOfHand = clamp(held[1] + (e.clientX - held[0]) * .7, -95, 95) }
  strip.onpointerup = strip.onpointercancel = () => { held = null; const back = setInterval(() => { if (held) return clearInterval(back); goalOfHand *= .93; if (Math.abs(goalOfHand) < 1) { clearInterval(back); setTimeout(() => { if (!held) { auto = true } }, 2500) } }, 16) }
}

// ---------------------------------------------------------------- slip
{
  let from = 0, x = 0
  const again = canvas($('#slip-chart'), (c, w, h, time) => {
    x = still.matches ? 1 : clamp((time - from) / 5200, 0, 1)
    const left = 14, right = w - 14, top = 30, bottom = h - 30, X = (t) => left + t / 10 * (right - left), Y = (p) => bottom - p / 10 * (bottom - top)
    c.fillStyle = 'rgba(255,255,255,.05)'; c.fillRect(X(3), top - 6, X(7) - X(3), bottom - top + 12)
    words(c, 'Loop with slip on', X(3) + 6, top + 8, C.dim, 'left', 12)
    const T = x * 10, real = [], ghost = []
    const heard = (t) => t < 3 || t > 7 ? t : 2 + ((t - 2) % 1)
    let before = 0
    for (let t = 0; t <= T; t += .02) {
      const p = heard(t)
      if (Math.abs(p - before) > .5) real.push(null)
      real.push([X(t), Y(p)]); before = p
      if (t > 2.9 && t < 7.05) ghost.push([X(t), Y(t)])
    }
    line(c, ghost, C.other, 2, [2, 6]); line(c, real, C.ours, 3)
    dot(c, X(T), Y(heard(T)), 6, '#fff')
    if (T > 3.1 && T < 7) dot(c, X(T), Y(T), 5, C.other)
    if (T > 5.4) words(c, 'the silent place', X(5.2), Y(5.9) - 8, C.text, 'right', 12)
    if (T > 4.6) words(c, 'what you hear', X(4.2), Y(1.1), C.text, 'left', 12)
    if (T > 7.6) words(c, 'let go: both meet', X(7), Y(7) - 16, C.text, 'right', 12)
    words(c, 'Place in the track', left, 16, C.dim, 'left', 12); words(c, 'Time', right, h - 8, C.dim, 'right', 12)
  }, () => x < 1)
  const go = () => { from = performance.now(); x = 0; again() }
  seen($('#slip-chart'), go)
  $('#slip-again').onclick = go
}

// ---------------------------------------------------------------- the trade-offs
F.TRADES.forEach(([title, a, b, ours, left, right, middle], i) => {
  const el = document.createElement('div')
  el.className = 'trade'
  html(el, `<h3 id="tr-${i}">${title}</h3><div class="fader"><i class="mark" style="--at:${ours}"></i><input type="range" min="0" max="100" value="${ours}" aria-labelledby="tr-${i}"><p class="ends"><span>${a}</span><span>${b}</span></p></div><div class="both" aria-live="polite"><p class="gain"></p><p class="lose"></p></div>`)
  const input = el.querySelector('input'), spots = middle ? [[0, left], [ours, middle], [100, right]] : [[0, left], [100, right]]
  let now
  const show = () => {
    const v = +input.value, best = spots.reduce((x, y) => Math.abs(y[0] - v) < Math.abs(x[0] - v) ? y : x)
    const home = Math.abs(v - ours) < 9
    el.classList.toggle('home', home)
    if (best === now) return
    now = best
    el.querySelector('.gain').textContent = best[1][0]; el.querySelector('.lose').textContent = best[1][1]
    input.setAttribute('aria-valuetext', best[1].join(' '))
  }
  input.oninput = show
  input.onchange = () => { if (Math.abs(input.value - ours) < 9) input.value = ours; show() }
  show()
  $('#faders').append(el)
})

// ---------------------------------------------------------------- faults
{
  const X = (v) => (v + 120) / 120 * 100
  html($('#db'), F.CLICKS.map(([t, a, b]) => `<div class="fall"><p>${t}</p><div class="lane"><i class="was" style="--w:${X(a)}%"></i><i class="is" style="--w:${X(b)}%"></i></div><p class="nums"><span>before <b>${minus(a)} dB</b></span><span>now <b>${minus(b)} dB</b></span></p></div>`).join('') + '<p class="limit" aria-hidden="true"><span>limit</span></p>')
  seen($('#db'), () => $('#db').classList.add('go'))
  html($('#cases'), F.CASES.map(([t, s]) => `<li><b>${t}</b>${s}</li>`).join(''))
  html($('#ears'), F.EARS.map(([n, v]) => `<div class="ear${n === '10 ms' ? ' ours' : ''}"><div class="five" role="img" aria-label="${v} of 5">${[5, 4, 3, 2, 1].map((k) => `<i class="${k <= v ? 'on' : ''}" style="--k:${k}"></i>`).join('')}</div><b>${v}</b><span>${n}</span></div>`).join(''))
  html($('#steps'), F.STEPS.map(([s, t, d], i) => `<li class="${s}"><i class="lamp">${i}</i><b>${t}</b><span>${d}</span></li>`).join(''))
}

// ---------------------------------------------------------------- a random test, really run
{
  const button = $('#proof-go'), say = $('#proof-say')
  let sound, far
  const again = canvas($('#proof-chart'), (c, w, h) => {
    const rows = [h * .2, h * .52, h * .84]
    ;['Blocks of 512', 'Blocks of random sizes', 'Difference'].forEach((t, i) => { c.fillStyle = C.line; c.fillRect(12, rows[i], w - 24, 1); words(c, t, 12, rows[i] - h * .12, C.text, 'left', 12) })
    if (!sound) return
    for (let r = 0; r < 3; r++) {
      const list = r < 2 ? sound[r] : far
      c.fillStyle = [C.other, C.ours, C.wrong][r]
      for (let x = 12; x < w - 12; x += 2) { let v = 0; const a = Math.floor((x - 12) / (w - 24) * list.length), b = Math.floor((x - 10) / (w - 24) * list.length); for (let k = a; k < b; k++) v = Math.max(v, Math.abs(list[k])); v *= h * .11; if (v > .3) c.fillRect(x, rows[r] - v, 1.5, 2 * v) }
    }
  })
  button.onclick = async () => {
    button.disabled = true; html(say, 'The engine runs twice.')
    try { await loaded } catch { html(say, 'The engine isn’t in the page yet. This test comes with it.'); button.disabled = false; return }
    await new Promise((f) => setTimeout(f, 40))
    const total = RATE * 10, keys = [[300, 'play', 0]], names = ['play', 'cueDown', 'cueUp', 'loopIn', 'loopOut', 'exit', 'tempo', 'keyLock']
    for (let at = 9000; at < total - 9000; at += 2000 + Math.random() * 30000) { const n = names[Math.random() * names.length | 0]; keys.push([Math.round(at), n, n === 'tempo' ? Math.round(Math.random() * 320 - 160) / 1000 : +(Math.random() > .4)]) }
    try {
      const run = async (size) => {
        const d = await make(), out = new Float32Array(total)
        let f = 0, k = 0
        while (f < total) {
          const n = Math.min(size(), total - f)
          while (keys[k] && keys[k][0] < f + 6000) { const [at, name, value] = keys[k++]; d.press(name, value, at, at - 600 < 0 ? 0 : at - 600) }
          const got = d.render(n)
          for (let i = 0; i < n; i++) out[f + i] = got[2 * i]
          f += n
        }
        return out
      }
      sound = [await run(() => 512), await run(() => 1 + Math.random() * 512 | 0)]
      far = sound[0].map((v, i) => v - sound[1][i])
      const most = far.reduce((a, v) => Math.max(a, Math.abs(v)), 0)
      html(say, `${keys.length} random presses in 10 seconds of music. ${total.toLocaleString('en')} numbers compared. ${most === 0 ? '<b>All are equal.</b>' : `The biggest difference is ${(20 * Math.log10(most)).toFixed(0).replace('-', '−')} dB.`}`)
      again()
    } catch (e) { console.error(e); html(say, 'The engine didn’t run. Reload the page and try again.') }
    button.disabled = false; button.textContent = 'Run another test'
  }
}

// ---------------------------------------------------------------- what came from others
{
  const svg = $('#bay'), text = $('#bay-text'), { left, right, links } = F.OTHERS
  const L = Object.keys(left), R = Object.keys(right), y1 = (i) => 62 + i * 102, y2 = (i) => 48 + i * 77.5
  html(svg, links.map(([a, b, kind = 'idea']) => { const p = y1(L.indexOf(a)), q = y2(R.indexOf(b)); return `<path class="cable ${kind}" data-a="${a}" d="M232 ${p}C310 ${p} 310 ${q} 386 ${q}"/>` }).join('')
    + L.map((id, i) => `<g class="src" data-id="${id}" tabindex="0" role="button" aria-label="${left[id][0]}"><rect x="4" y="${y1(i) - 34}" width="228" height="68" rx="12"/><text x="22" y="${y1(i) + 7}">${left[id][0]}</text><circle cx="232" cy="${y1(i)}" r="8"/></g>`).join('')
    + R.map((id, i) => `<g class="dst" data-id="${id}"><circle cx="386" cy="${y2(i)}" r="8"/><text x="404" y="${y2(i) + 7}">${right[id]}</text></g>`).join(''))
  const pick = (id) => {
    svg.querySelectorAll('.cable').forEach((p) => p.classList.toggle('is-on', p.dataset.a === id))
    svg.querySelectorAll('.src').forEach((g) => g.classList.toggle('is-on', g.dataset.id === id))
    svg.querySelectorAll('.dst').forEach((g) => g.classList.toggle('is-on', links.some(([a, b]) => a === id && b === g.dataset.id)))
    const [t, ...rest] = left[id]
    html(text, `<h3>${t}</h3>${rest.map((p) => `<p>${p}</p>`).join('')}`)
  }
  svg.querySelectorAll('.src').forEach((g) => { g.onclick = () => pick(g.dataset.id); g.onkeydown = (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); pick(g.dataset.id) } } })
  pick('mixxx')
}
