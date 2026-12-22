// The deck at the top, the small one at the bottom, and the fader at the side that shows how deep you are.
import { RATE } from './music.js'
import { $, C, canvas, clamp } from './canvas.js'
import { choose, chosen, deck, hand, moving, on, position, press, songs, touchDown, track, wake } from './sound.js'

const HOP = 128
let peaks
const isPlaying = () => deck.status.state === 'playing'

// Three layers, as on a club player: bass, middle, highs.
on('track', ({ samples }) => {
  const n = Math.ceil(samples.length / 2 / HOP), low = new Float32Array(n), mid = new Float32Array(n), high = new Float32Array(n)
  let l = 0, m = 0
  for (let i = 0; i < samples.length / 2; i++) {
    const v = (samples[2 * i] + samples[2 * i + 1]) / 2, k = i / HOP | 0
    l += (v - l) * .022; m += (v - m) * .25
    const b = Math.abs(l), d = Math.abs(m - l), h = Math.abs(v - m)
    if (b > low[k]) low[k] = b
    if (d > mid[k]) mid[k] = d
    if (h > high[k]) high[k] = h
  }
  peaks = [[low, '#4d7cf0', 1.25], [mid, '#e0a13a', 1.1], [high, '#f2f4f4', 1.5]]
  redraw()
})

const waveAt = (seconds) => (c, w, h) => {
  const p = position(), perPixel = seconds * RATE / w, middle = w * .36, y = h / 2, s = deck.status
  const x = (frame) => middle + (frame - p) / perPixel
  if (s.loop) { c.fillStyle = 'rgba(34,168,102,.28)'; c.fillRect(x(s.loop.start), 0, s.loop.length / perPixel, h) }
  if (peaks) for (const [list, color, gain] of peaks) {
    c.fillStyle = color
    for (let i = 0; i < w; i += 2) {
      const from = Math.floor((p + (i - middle) * perPixel) / HOP), to = Math.max(from + 1, Math.floor((p + (i + 2 - middle) * perPixel) / HOP))
      let v = 0
      for (let k = from; k < to; k++) if (list[k] > v) v = list[k]
      v = Math.min(1, v * gain) * h * .44
      if (v > .4) c.fillRect(i, y - v, 1.6, v * 2)
    }
  }
  const BEAT = track?.beat ?? RATE / 2
  for (let b = Math.ceil((p - middle * perPixel) / BEAT); b * BEAT < p + (w - middle) * perPixel; b++) {
    if (b < 0) continue
    c.fillStyle = b % 4 ? 'rgba(255,255,255,.55)' : '#ff7d69'
    c.fillRect(x(b * BEAT) - .5, 0, b % 4 ? 1 : 2, 7); c.fillRect(x(b * BEAT) - .5, h - 7, b % 4 ? 1 : 2, 7)
  }
  if (s.mark !== null) { c.fillStyle = C.ours; c.fillRect(x(s.mark) - 1, 0, 2, h) }
  const q = x(s.cue)
  c.fillStyle = C.wait; c.beginPath(); c.moveTo(q - 6, h); c.lineTo(q + 6, h); c.lineTo(q, h - 9); c.fill()
  c.fillStyle = '#fff'; c.fillRect(middle - 1, 0, 2, h)
}
const drawWave = canvas($('#wave'), waveAt(5.2), moving)
const drawMini = canvas($('#m-wave'), waveAt(3), moving)
const drawOver = canvas($('#overview'), (c, w, h) => {
  if (!peaks) return
  const n = peaks[0][0].length, p = position() / HOP / n * w
  peaks.slice(0, 2).forEach(([list, color, gain]) => {
    for (let i = 0; i < w; i += 2) {
      let v = 0
      for (let k = i / w * n | 0, end = (i + 2) / w * n; k < end; k++) if (list[k] > v) v = list[k]
      c.globalAlpha = i < p ? .35 : 1
      c.fillStyle = color; c.fillRect(i, h - v * gain * h * .85, 1.5, h)
    }
  })
  c.globalAlpha = 1
  c.fillStyle = '#fff'; c.fillRect(p - 1, 0, 2, h)
}, moving)

// The platter turns at 33⅓ turns a minute at normal speed, so one turn is 1.8 seconds of music.
const TURN = 1.8, platter = $('#platter'), face = platter.firstElementChild
const spin = () => { face.style.transform = `rotate(${position() / RATE / TURN * 360}deg)`; if (moving()) requestAnimationFrame(spin); else spinning = false }
let spinning = false
function redraw() { drawWave(); drawMini(); drawOver(); if (!spinning) { spinning = true; requestAnimationFrame(spin) } }

const percent = (t) => `${t > 0 ? '+' : t < 0 ? '−' : ''}${Math.abs(t * 100).toFixed(1)}%`
function show() {
  const s = deck.status, beat = Math.floor(position() / (track?.beat ?? RATE / 2) + .02)
  $('#r-state').textContent = deck.broken ? 'No sound yet: the engine isn’t in the page' : s.hand ? 'Your hand moves the track' : { playing: 'Playing', previewing: 'Listening from the cue', paused: deck.ready ? 'Paused' : 'Press Play', empty: 'Getting ready' }[s.state]
  if (deck.broken) $('.deck figcaption').textContent = 'The real engine will play here: the same Rust code that makes the sound on the Mac. It isn’t in the page yet, so these controls don’t do anything. Below, the drawing of “One idea”, the two key lock buttons and the random test wait for it too.'
  $('#r-bar').textContent = `Bar ${Math.max(0, beat >> 2) + 1}, beat ${(Math.max(0, beat) & 3) + 1}`
  $('#r-tempo').textContent = track ? `${(track.bpm * (1 + s.tempo)).toFixed(1)} BPM, ${percent(s.tempo)}` : percent(s.tempo)
  for (const id of ['#b-play', '#m-play']) $(id).setAttribute('aria-pressed', isPlaying())
  for (const id of ['#b-cue', '#m-cue']) $(id).classList.toggle('lit', !isPlaying())
  $('#b-lock').setAttribute('aria-pressed', s.keyLock)
  $('#b-out').textContent = s.loop ? 'Exit loop' : 'Loop out'
  $('#b-out').classList.toggle('on', !!s.loop)
  $('#b-in').classList.toggle('on', !!s.loop || s.mark !== null)
  $('#m-text').textContent = s.loop ? 'Loop' : percent(s.tempo)
  redraw()
}
on('status', show); on('track', show); show()

// At the end of the track, Play starts again from the cue point.
export async function play() {
  if (!isPlaying() && peaks && position() > (peaks[0][0].length - 4) * HOP) { await press('cueDown'); await press('cueUp'); await new Promise((f) => setTimeout(f, 60)) }
  return press('play')
}
export async function running(want) { await wake(); if (isPlaying() !== want) await play() }
export async function setTempo(t, lock) {
  $('#tempo').value = t
  if (lock !== undefined) await press('keyLock', lock ? 1 : 0)
  await press('tempo', t / 100)
}
for (const id of ['#b-play', '#m-play']) $(id).onclick = play
for (const id of ['#b-cue', '#m-cue']) {
  const b = $(id)
  let held = false
  const down = () => { if (!held) { held = true; press('cueDown') } }, up = () => { if (held) { held = false; press('cueUp') } }
  b.onpointerdown = (e) => { b.setPointerCapture(e.pointerId); down() }
  b.onpointerup = b.onpointercancel = b.onblur = up
  b.onkeydown = (e) => { if ((e.key === ' ' || e.key === 'Enter') && !e.repeat) { e.preventDefault(); down() } }
  b.onkeyup = (e) => { if (e.key === ' ' || e.key === 'Enter') up() }
  b.oncontextmenu = (e) => e.preventDefault()
}
$('#b-in').onclick = () => press('loopIn')
$('#b-out').onclick = () => press(deck.status.loop ? 'exit' : 'loopOut')
$('#b-lock').onclick = () => press('keyLock', deck.status.keyLock ? 0 : 1)
$('#tempo').oninput = (e) => { let v = +e.target.value; if (Math.abs(v) < .25) v = e.target.value = 0; press('tempo', v / 100) }
$('#b-zero').onclick = () => setTempo(0)

// The songs: the one on the deck, and a list to take another one.
{
  const box = $('.songs'), now = $('#song-now'), list = $('#song-list'), note = $('#song-note')
  const open = (yes) => { list.hidden = !yes; now.setAttribute('aria-expanded', yes); $('#song-more').textContent = yes ? 'Close' : 'Change song' }
  now.onclick = () => open(list.hidden)
  on('songs', (problem = '') => {
    box.hidden = !songs.length
    if (!songs.length) return
    $('#music-note').textContent = 'The songs are yours, as official previews of 30 seconds.'
    $('#song-title').textContent = songs[chosen].title; $('#song-artist').textContent = songs[chosen].artist; note.textContent = problem
    if (!list.children.length) list.append(...songs.map((song, i) => {
      const row = document.createElement('li'), b = document.createElement('button'), parts = [['b', song.title], ['span', song.artist], ['i', Math.round(song.bpm)]]
      b.append(...parts.map(([tag, text]) => Object.assign(document.createElement(tag), { textContent: text })))
      b.onclick = () => { open(false); now.focus({ preventScroll: true }); if (i !== chosen) choose(i) }
      row.append(b)
      return row
    }))
    ;[...list.children].forEach((row, i) => i === chosen ? row.firstChild.setAttribute('aria-current', 'true') : row.firstChild.removeAttribute('aria-current'))
  })
}

// The hand. It sends its whole way since the touch, with the time of each report. No report means that it is still.
{
  let held = false, gone = 0, last = 0, keys = 0, then = 0, centre
  const angle = (e) => Math.atan2(e.clientY - centre[1], e.clientX - centre[0]) / 2 / Math.PI
  const begin = () => { held = true; gone = 0; touchDown(); hand(0, true); platter.classList.add('held') }
  const end = (e) => { if (held) { held = false; keys = 0; hand(gone, false, e?.timeStamp); platter.classList.remove('held') } }
  // A key turns the wheel evenly for as long as it is down.
  const turn = (t) => { if (!held || !keys) return; gone += keys * Math.min(50, t - then) / 1000; then = t; hand(gone, true, t); requestAnimationFrame(turn) }
  platter.onpointerdown = (e) => {
    const r = platter.getBoundingClientRect()
    centre = [r.x + r.width / 2, r.y + r.height / 2, r.width * .15]; platter.setPointerCapture(e.pointerId); last = angle(e); begin()
  }
  platter.onpointermove = (e) => {
    if (!held || keys) return
    for (const p of e.getCoalescedEvents?.().length ? e.getCoalescedEvents() : [e]) {
      let d = angle(p) - last; d -= Math.round(d)
      last += d
      // Close to the middle, a tiny movement is a big angle. There it counts less.
      gone += d * TURN * Math.min(1, Math.hypot(p.clientX - centre[0], p.clientY - centre[1]) / centre[2])
      hand(gone, true, p.timeStamp)
    }
  }
  platter.onpointerup = platter.onpointercancel = end
  platter.onkeydown = (e) => { const d = { ArrowRight: 1.4, ArrowLeft: -1.4 }[e.key]; if (d) { e.preventDefault(); if (!held) begin(); if (!keys) { then = performance.now(); requestAnimationFrame(turn) } keys = d } }
  platter.onkeyup = platter.onblur = end
}

// The small player comes when the big one is out of view, once there is sound.
const mini = $('#mini')
let away = false
const showMini = () => { mini.hidden = !(away && deck.ready) }
new IntersectionObserver(([e]) => { away = !e.isIntersecting; showMini() }).observe($('.deck'))
on('status', showMini)

// The fader at the side.
{
  const rail = $('.rail'), slot = $('.slot'), cap = $('.cap'), links = [...rail.querySelectorAll('a')]
  const places = links.map((a) => $(a.getAttribute('href')))
  const label = document.createElement('button')
  label.className = 'here-now'; label.setAttribute('aria-expanded', 'false'); label.setAttribute('aria-label', 'All parts of this page')
  rail.append(label)
  label.onclick = () => label.setAttribute('aria-expanded', rail.classList.toggle('open'))
  let now = -1
  const flat = () => slot.clientWidth > slot.clientHeight
  const spots = () => links.map((a, i) => flat() ? (i + .5) / links.length * slot.clientWidth : a.offsetTop + a.offsetHeight / 2 - slot.offsetTop)
  let at = []
  const measure = () => { at = spots(); follow() }
  const follow = () => {
    const y = innerHeight * .38, tops = places.map((p) => p.getBoundingClientRect().top)
    let i = tops.findLastIndex((t) => t <= y)
    if (i < 0) i = 0
    const next = tops[i + 1] ?? places[i].getBoundingClientRect().bottom, part = clamp((y - tops[i]) / Math.max(1, next - tops[i]), 0, 1)
    const v = at[i] + ((at[i + 1] ?? at[i]) - at[i]) * part
    cap.style.transform = flat() ? `translateX(${v}px)` : `translateY(${v}px)`
    if (i !== now) {
      now = i
      links.forEach((a, k) => k === i ? a.setAttribute('aria-current', 'true') : a.removeAttribute('aria-current'))
      label.textContent = links[i].textContent
    }
  }
  let waiting = false
  addEventListener('scroll', () => { if (!waiting) { waiting = true; requestAnimationFrame(() => { waiting = false; follow() }) } }, { passive: true })
  addEventListener('resize', measure); document.fonts?.ready.then(measure); measure()
  const slide = (e) => {
    const r = slot.getBoundingClientRect(), v = flat() ? e.clientX - r.x : e.clientY - r.y
    let i = at.findLastIndex((a) => a <= v)
    if (i < 0) i = 0
    const part = clamp((v - at[i]) / ((at[i + 1] ?? at[i] + 40) - at[i]), 0, 1)
    const top = places[i].offsetTop, end = places[i + 1]?.offsetTop ?? top + places[i].offsetHeight
    scrollTo({ top: top + (end - top) * part - innerHeight * .37, behavior: 'instant' })
  }
  slot.onpointerdown = (e) => { slot.setPointerCapture(e.pointerId); cap.classList.add('held'); slide(e) }
  slot.onpointermove = (e) => { if (slot.hasPointerCapture(e.pointerId)) slide(e) }
  slot.onpointerup = slot.onpointercancel = () => cap.classList.remove('held')
  links.forEach((a) => a.addEventListener('click', () => { rail.classList.remove('open'); label.setAttribute('aria-expanded', 'false') }))
}
