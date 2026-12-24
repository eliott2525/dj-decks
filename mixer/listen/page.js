// The page around the mixer. It holds the players, the controls and the drawings. The sound is made in worklet.js.
import { NUMBER } from './controls.js'
import { amountWords, db, filterWords, knobDb, seconds, slide, sliderDb } from './words.js'

const $ = (id) => document.getElementById(id)
const make = (tag, props = {}, ...inside) => { const e = Object.assign(document.createElement(tag), props); e.append(...inside); return e }
const shape = (tag, props) => { const e = document.createElementNS('http://www.w3.org/2000/svg', tag); for (const k in props) e.setAttribute(k, props[k]); return e }
const RATE = 48000
const EQ_LEAST = 10 ** (-26 / 80)

// ---- The controls: one list of numbers, and everybody who wants to hear about it

const start = { sliderA: .85, sliderB: 0, main: .85, phones: .85, blend: 0, cueB: 1, level: .5, time: .5, echoAmount: .5, echoBeats: .5, reverbAmount: .5, reverbLength: .5, tempo: 125, resonance: .4, kill: 1 }
// `level` and `time` are knobs of this page. They turn controls of the mixer.
const values = Object.fromEntries([...Object.keys(NUMBER), 'level', 'time'].map((name) => [name, start[name] ?? 0]))
const shows = {}
let node = null
function turn(name, value) {
  values[name] = value
  if (name in NUMBER) node?.port.postMessage({ turn: [[NUMBER[name], value]] })
  for (const show of shows[name] ?? []) show(value)
  if (/^(gain|low|mid|high|filter|resonance|kill)/.test(name)) redraw()
}
const watch = (name, show) => { (shows[name] ??= []).push(show); show(values[name]) }

// ---- Knobs and sliders

/** Lets a mouse, a finger, the keys and the wheel move a control. `size` is the way from end to end in pixels. */
function hands(e, name, { low, size, title, words }) {
  const move = (v) => turn(name, Math.min(1, Math.max(low, v)))
  e.tabIndex = 0
  e.setAttribute('role', 'slider'); e.setAttribute('aria-label', title); e.setAttribute('aria-valuemin', low); e.setAttribute('aria-valuemax', 1)
  if (size > 160) e.setAttribute('aria-orientation', 'vertical')
  watch(name, (v) => { e.setAttribute('aria-valuenow', v.toFixed(2)); e.setAttribute('aria-valuetext', words(v)) })
  let from = null, last = -Infinity
  e.addEventListener('pointerdown', (p) => {
    p.preventDefault(); e.focus({ preventScroll: true }); e.setPointerCapture(p.pointerId)
    if (p.timeStamp - last < 320) { turn(name, start[name] ?? 0); last = -Infinity; return }
    last = p.timeStamp; from = { y: p.clientY, v: values[name] }
  })
  e.addEventListener('pointermove', (p) => {
    if (!from) return
    if (Math.abs(p.clientY - from.y) > 4) last = -Infinity
    let v = from.v + (from.y - p.clientY) / size * (1 - low) * (p.shiftKey ? .2 : 1)
    // The middle holds the hand a little, as the click of a real knob does.
    if (low < 0 && Math.abs(v) < .06 && Math.abs(p.clientY - from.y) > 4) v = 0
    move(v)
  })
  for (const over of ['pointerup', 'pointercancel']) e.addEventListener(over, () => { from = null })
  e.addEventListener('keydown', (k) => {
    const by = { ArrowUp: .05, ArrowRight: .05, ArrowDown: -.05, ArrowLeft: -.05, PageUp: .2, PageDown: -.2 }[k.key]
    if (by) move(Math.round((values[name] + by) * 100) / 100)
    else if (k.key === 'Home') move(low)
    else if (k.key === 'End') move(1)
    else if (k.key === 'Backspace' || k.key === 'Delete') turn(name, start[name] ?? 0)
    else return
    k.preventDefault()
  })
}

const point = (turnTo, r) => { const a = (turnTo * 135 - 90) * Math.PI / 180; return [31 + r * Math.cos(a), 31 + r * Math.sin(a)] }
const arc = (from, to, r = 27) => { if (from > to) [from, to] = [to, from]; const [x, y] = point(from, r), [u, v] = point(to, r); return `M${x} ${y}A${r} ${r} 0 ${(to - from) * 135 > 180 ? 1 : 0} 1 ${u} ${v}` }
function knob(name, title, words, middle = true) {
  const e = make('div', { className: 'knob' }), svg = shape('svg', { viewBox: '0 0 62 62', 'aria-hidden': 'true' })
  const now = shape('path', { class: 'now' }), mark = shape('line', { class: 'mark' }), out = make('output')
  svg.append(shape('path', { class: 'way', d: arc(-1, 1) }), now, shape('circle', { class: 'disc', cx: 31, cy: 31, r: 20 }), mark)
  e.append(make('b', { textContent: title }), svg, out)
  hands(e, name, { low: middle ? -1 : 0, size: 150, title, words })
  watch(name, (v) => {
    const place = middle ? v : 2 * v - 1, from = middle ? 0 : -1, [x1, y1] = point(place, 8), [x2, y2] = point(place, 17)
    now.setAttribute('d', Math.abs(place - from) < .004 ? '' : arc(from, place))
    for (const [k, n] of Object.entries({ x1, y1, x2, y2 })) mark.setAttribute(k, n)
    out.textContent = words(v)
  })
  return e
}
function press(name, title, kind = '') {
  const b = make('button', { textContent: title, className: kind, type: 'button', onclick: () => turn(name, values[name] ? 0 : 1) })
  watch(name, (v) => b.setAttribute('aria-pressed', v ? 'true' : 'false'))
  return b
}
/** A light from -30 to +6 dB. The mark at +5 dB is where the limiter begins. */
function light(flat = false) {
  const bar = make('u'), e = make('div', { className: flat ? 'light flat' : 'light' }, bar)
  e.setAttribute('aria-hidden', 'true')
  return { e, set(x) { const gone = 100 * (1 - Math.min(1, Math.max(0, (20 * Math.log10(x) + 30) / 36))); bar.style.clipPath = flat ? `inset(0 ${gone}% 0 0)` : `inset(${gone}% 0 0 0)` } }
}

// ---- The two channels

const eqWords = (v) => db(knobDb(v, 6, values.kill ? 0 : EQ_LEAST))
const TESTS = { noise: 'Test sound: noise', 60: 'Test sound: low note, 60 Hz', 440: 'Test sound: note, 440 Hz', 5000: 'Test sound: high note, 5,000 Hz' }
const lights = {}
const players = {}
for (const strip of document.querySelectorAll('.strip')) {
  const c = strip.dataset.c, audio = new Audio(), name = make('p', { className: 'name', textContent: 'No track yet' })
  audio.loop = true; audio.preload = 'auto'
  const file = make('input', { type: 'file', accept: 'audio/*' })
  const tests = make('select', { ariaLabel: `Test sound for ${c}` }, make('option', { value: '', textContent: 'Test sound: none' }), ...Object.entries(TESTS).map(([value, textContent]) => make('option', { value, textContent })))
  tests.value = c === 'A' ? 'noise' : '440'
  const go = make('button', { type: 'button', textContent: 'Play', disabled: true })
  const place = make('input', { type: 'range', min: 0, max: 1, step: .0001, value: 0, disabled: true, ariaLabel: `Place in track ${c}` })
  const p = players[c] = { audio, tests, gain: null, test: null }
  const say = (words, fault = false) => { name.textContent = words; name.classList.toggle('bad', fault) }
  const state = () => { const plays = !audio.paused; go.textContent = plays ? 'Pause' : 'Play'; go.setAttribute('aria-pressed', String(plays)) }
  let title = ''
  file.onchange = () => {
    const f = file.files[0]; if (!f) return
    if (audio.src) URL.revokeObjectURL(audio.src)
    title = f.name; say(title); audio.src = URL.createObjectURL(f)
    // So that the same file can be chosen again.
    file.value = ''; go.disabled = place.disabled = false; tests.value = ''; playTest(c)
    wake().then(() => audio.play()).catch(() => {}).finally(state)
  }
  audio.onerror = () => {
    if (!audio.src) return
    // A file that fails while it plays still counts as playing for the browser. Taking it out ends that.
    URL.revokeObjectURL(audio.src); audio.removeAttribute('src'); audio.load()
    go.disabled = place.disabled = true; place.value = 0; state()
    say(`This browser can\u2019t play \u201c${title}\u201d. Choose another file. MP3, WAV and M4A with AAC work in most browsers.`, true)
  }
  audio.onplay = audio.onpause = audio.onemptied = state
  audio.ontimeupdate = () => { if (audio.duration && document.activeElement !== place) place.value = audio.currentTime / audio.duration }
  place.oninput = () => { if (audio.duration) audio.currentTime = place.value * audio.duration }
  place.onchange = () => place.blur()
  go.onclick = () => wake().then(() => audio.paused ? audio.play() : audio.pause()).catch(() => {})
  tests.onchange = () => { if (tests.value) audio.pause(); wake().then(() => playTest(c)).catch(() => {}) }

  const slider = make('div', { className: 'track' }), cap = make('i'), level = make('output')
  slider.append(cap)
  hands(slider, `slider${c}`, { low: 0, size: 268, title: `Slider ${c}`, words: (v) => db(sliderDb(v)) })
  watch(`slider${c}`, (v) => { cap.style.bottom = `calc(${v} * (100% - 24px) + 4px)`; level.textContent = db(sliderDb(v)) })
  const l = lights[c] = light()
  strip.append(
    make('h2', { textContent: `Track ${c}` }),
    make('div', { className: 'source' }, make('label', { className: 'file' }, file, make('span', { textContent: 'Choose a track' })), name, make('div', { className: 'go' }, go), place, tests),
    make('div', { className: 'body' },
      make('div', { className: 'knobs' }, knob(`gain${c}`, 'Gain', (v) => db(knobDb(v, 9))), knob(`high${c}`, 'Treble', eqWords), knob(`mid${c}`, 'Middle', eqWords), knob(`low${c}`, 'Bass', eqWords), knob(`filter${c}`, 'Filter', filterWords)),
      make('div', { className: 'fader' }, make('div', { className: 'both' }, l.e, slider), level)),
    make('div', { className: 'on' }, press(`cue${c}`, 'Cue', 'cue')),
  )
}
watch('kill', () => { for (const c of 'AB') for (const k of ['low', 'mid', 'high']) for (const show of shows[k + c] ?? []) show(values[k + c]) })

// ---- The middle

const held = (e, x) => { e.textContent = x < .9995 ? `Limiter: holds back ${db(20 * Math.log10(x)).replace('\u2212', '')}` : 'Limiter: nothing to do' }
const roomLight = light(true), roomHeld = make('p'), earLight = light(true), earHeld = make('p')
const volume = (v) => db(40 * Math.log10(slide(v)))
$('room').append(knob('main', 'Volume', volume, false), make('div', { className: 'wide' }, roomLight.e, roomHeld))
$('phones').append(
  knob('blend', 'Blend', (v) => { const p = slide(v); return !p ? 'only Cue' : p === 1 ? 'only room' : `${Math.round(100 * p)}% to room` }, false),
  knob('phones', 'Volume', volume, false), make('div', { className: 'wide' }, earLight.e, earHeld))

// ---- The effect: one at a time, as on a DJM. First choose and set everything, then press ON/OFF.

const BEATS = [[.0625, '1/16'], [.125, '1/8'], [.25, '1/4'], [.5, '1/2'], [.75, '3/4'], [1, '1'], [2, '2'], [4, '4']]
const fx = { effect: 'echo', on: 'A', works: false }
const placeOf = (beats) => (Math.log2(beats) + 4) / 6
/** The knob goes from 1/16 of a beat to 4 beats. Near a beat number it takes exactly that one. */
const beatsOf = (v) => { const b = 2 ** (6 * v - 4); return BEATS.find(([n]) => Math.abs(Math.log2(b / n)) < .07)?.[0] ?? b }
const echoMs = (beats) => { let t = beats * 60000 / values.tempo; while (t > 4000) t /= 2; return Math.round(t) }
const beatWord = (beats) => BEATS.find(([n]) => n === beats)?.[1]
function effects() {
  for (const kind of ['echo', 'reverb']) for (const c of 'AB') {
    const v = fx.works && fx.effect === kind && (fx.on === c || fx.on === 'both') ? 1 : 0
    if (values[kind + c] !== v) turn(kind + c, v)
  }
  for (const show of fxShows) show()
}
const fxShows = []
function choice(key, title, picks) {
  const row = make('div', { className: 'choice', role: 'group', ariaLabel: title })
  for (const [value, word] of picks) {
    const b = make('button', { type: 'button', textContent: word, onclick: () => { fx[key] = value; effects() } })
    fxShows.push(() => b.setAttribute('aria-pressed', String(fx[key] === value))); row.append(b)
  }
  return make('div', { className: 'pickfx' }, make('b', { textContent: title }), row)
}
const time = knob('time', 'TIME', (v) => { const b = beatsOf(v), w = beatWord(b); return `${echoMs(b)} ms${w ? '' : ', off the beat'}` }, false)
const ring = knob('reverbLength', 'TIME', (v) => `${seconds(v).toFixed(1)} s`, false)
watch('time', (v) => { const b = beatsOf(v); if (values.echoBeats !== b) turn('echoBeats', b) })
watch('level', (v) => { for (const name of ['echoAmount', 'reverbAmount']) if (values[name] !== v) turn(name, v) })
const step = (by) => {
  const now = Math.log2(beatsOf(values.time)), all = by > 0 ? BEATS : BEATS.toReversed()
  const next = all.find(([n]) => (Math.log2(n) - now) * by > .01)
  if (next) turn('time', placeOf(next[0]))
}
const beat = make('output'), down = make('button', { type: 'button', textContent: '\u25c0', ariaLabel: 'Shorter beat', onclick: () => step(-1) }), up = make('button', { type: 'button', textContent: '\u25b6', ariaLabel: 'Longer beat', onclick: () => step(1) })
watch('time', (v) => { beat.textContent = beatWord(beatsOf(v)) ?? '\u2013' })
const speed = make('input', { type: 'number', min: 40, max: 250, step: .1, ariaLabel: 'Tempo of the music in beats per minute' })
speed.onchange = () => { const v = Number(speed.value); turn('tempo', v ? Math.min(250, Math.max(40, v)) : values.tempo) }
watch('tempo', (v) => { speed.value = Math.round(v * 10) / 10; for (const show of shows.time) show(values.time) })
let taps = []
const tap = make('button', { type: 'button', textContent: 'TAP', ariaLabel: 'Tap the beat', onclick: (e) => {
  const now = e.timeStamp
  taps = now - (taps.at(-1) ?? -1e9) > 2000 ? [now] : [...taps, now].slice(-9)
  if (taps.length > 2) turn('tempo', Math.min(250, Math.max(40, Math.round(600000 * (taps.length - 1) / (now - taps[0])) / 10)))
} })
const works = make('button', { type: 'button', className: 'works', textContent: 'ON/OFF', onclick: () => { fx.works = !fx.works; effects() } })
fxShows.push(() => {
  works.setAttribute('aria-pressed', String(fx.works))
  time.hidden = fx.effect !== 'echo'; ring.hidden = fx.effect !== 'reverb'
  // It keeps its room, so ON/OFF never moves under the hand.
  beatRow.inert = fx.effect !== 'echo'; beatRow.classList.toggle('away', beatRow.inert)
  for (const c of 'AB') $('fx').classList.toggle(`on${c}`, fx.works && (fx.on === c || fx.on === 'both'))
})
const beatRow = make('div', { className: 'beatrow' },
  make('div', { className: 'pickfx' }, make('b', { textContent: 'BEAT' }), make('div', { className: 'choice' }, down, beat, up)),
  make('div', { className: 'pickfx' }, make('b', { textContent: 'BPM' }), make('div', { className: 'choice' }, speed, tap)))
const burst = make('button', { type: 'button', className: 'quiet', textContent: 'Send one short noise into it', onclick: () => wake().then(() => node.port.postMessage({ burst: fx.on === 'B' ? 1 : 0 })).catch(() => {}) })
$('fx').append(
  make('div', { className: 'two-picks' }, choice('effect', 'Which one', [['echo', 'Echo'], ['reverb', 'Reverb']]), choice('on', 'Track', [['A', 'A'], ['B', 'B'], ['both', 'Both']])),
  beatRow,
  make('div', { className: 'turns' }, time, ring, knob('level', 'LEVEL/DEPTH', amountWords, false), works),
  burst)
effects()

// ---- What the ear decides

function ask(title, text, name, picks) {
  const row = make('div', { className: 'pick', role: 'group', ariaLabel: title })
  for (const [value, word] of picks) {
    const b = make('button', { type: 'button', textContent: word, onclick: () => turn(name, value) })
    watch(name, (v) => b.setAttribute('aria-pressed', Math.abs(v - value) < .001)); row.append(b)
  }
  $('ask').append(make('div', {}, make('h3', { textContent: title }), make('p', { textContent: text }), row))
}
ask('Should an EQ knob remove its part completely?', 'Turn the bass of a track fully to the left and compare. Club mixers from Pioneer have a switch for this.', 'kill', [[1, 'Completely'], [0, 'Only to \u221226 dB']])
ask('How strong is the edge of the filter?', 'Turn a filter slowly while you compare. A stronger edge sounds sharper and more electronic.', 'resonance', [[0, 'Flat'], [.4, 'Soft, +3 dB'], [.7, 'Strong, +7.5 dB'], [1, 'Hard, +12 dB']])
ask('How long should a reverb ring?', 'Choose Reverb, press ON/OFF, send one short noise into it and compare. This is what TIME does for the reverb.', 'reverbLength', [[.255, '0.8 s'], [.5, '1.8 s'], [.735, '3.7 s'], [1, '8 s']])

// ---- The sound

let context, waking
function wake() {
  if (context?.state === 'suspended') context.resume()
  return waking ??= (async () => {
    if (navigator.audioSession) navigator.audioSession.type = 'playback'
    if (!window.AudioWorkletNode) throw Error('This browser can\u2019t run the mixer here. It needs a new browser and an https address.')
    context = new AudioContext({ latencyHint: 'interactive', sampleRate: RATE })
    context.resume()
    const [bytes] = await Promise.all([code, context.audioWorklet.addModule('worklet.js')])
    node = new AudioWorkletNode(context, 'mixer', { numberOfInputs: 2, numberOfOutputs: 2, outputChannelCount: [2, 2], channelCount: 2, processorOptions: { bytes } })
    node.port.postMessage({ turn: Object.entries(NUMBER).map(([name, n]) => [n, values[name]]) })
    node.port.onmessage = ({ data }) => hear(data)
    node.onprocessorerror = () => fail(Error('The mixer stopped. Load the page again.'))
    const out = [new GainNode(context, { gain: 1 }), new GainNode(context, { gain: 0 })]
    out.forEach((g, i) => node.connect(g, i).connect(context.destination))
    const choose = () => { const ears = document.querySelector('[name=hear]:checked').value === 'phones'; out.forEach((g, i) => g.gain.setTargetAtTime(Number(ears === Boolean(i)), context.currentTime, .008)) }
    for (const r of document.querySelectorAll('[name=hear]')) r.addEventListener('change', choose)
    choose()
    Object.entries(players).forEach(([c, p], i) => { p.gain = new GainNode(context); p.gain.connect(node, 0, i); context.createMediaElementSource(p.audio).connect(p.gain); playTest(c) })
    $('start').textContent = 'Stop the sound'
  })().catch((e) => { fail(e); waking = null; throw e })
}
function fail(e) { console.error(e); $('fault').textContent = e.message; $('fault').hidden = false }
const code = fetch('mixer.wasm').then((r) => { if (!r.ok) throw Error('A part of the page is missing: mixer.wasm.'); return r.arrayBuffer() })
code.then(probeReady, fail)
$('start').onclick = async () => {
  if (context?.state === 'running') { await context.suspend(); $('start').textContent = 'Start the sound' }
  else { await wake().catch(() => {}); if (context) { await context.resume(); $('start').textContent = 'Stop the sound' } }
}
/** Starts the chosen test sound of a channel, 14 dB below full volume, and stops the one before. */
function playTest(c) {
  const p = players[c], kind = p.tests.value
  if (!p.gain) return
  if (p.test) { const old = p.test; old.gain.gain.setTargetAtTime(0, context.currentTime, .005); old.source.stop(context.currentTime + .05); p.test = null }
  if (!kind) return
  let source
  if (kind === 'noise') {
    const buffer = context.createBuffer(2, 4 * RATE, RATE)
    for (const s of [0, 1]) { const x = buffer.getChannelData(s); for (let i = 0; i < x.length; i++) x[i] = Math.random() * 2 - 1 }
    source = new AudioBufferSourceNode(context, { buffer, loop: true })
  } else source = new OscillatorNode(context, { frequency: Number(kind) })
  const gain = new GainNode(context, { gain: 0 })
  gain.gain.setTargetAtTime(.2, context.currentTime, .01)
  source.connect(gain).connect(p.gain); source.start()
  p.test = { source, gain }
}

let news = null
function hear(numbers) { if (!news) requestAnimationFrame(show); news = numbers }
function show() {
  const [a, b, room, ears, roomDown, earsDown, , , muted, compared, different] = news
  news = null
  lights.A.set(a); lights.B.set(b); roomLight.set(room); earLight.set(ears); held(roomHeld, roomDown); held(earHeld, earsDown)
  const who = ['', 'A', 'B', 'A and B'][muted]
  $('count').textContent = compared ? `${compared.toLocaleString('en')} numbers compared${muted ? `, with ${who} closed` : ''}` : 'Close a slider to start.'
  $('verdict').textContent = different ? `${different.toLocaleString('en')} are different: it leaks!` : compared ? muted ? 'No difference. Nothing leaks.' : 'No difference so far. Both sliders are open now, so there is nothing to compare.' : ''
  $('proof').className = `proof ${different ? 'leak' : compared ? 'same' : ''}`
}
hear([0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0])

// ---- The curve, measured with a mixer of its own

const SVG = $('curve'), LEFT = 52, RIGHT = 628, TOP = 14, BOTTOM = 340, HIGHEST = 18, LOWEST = -42
const xOf = (f) => LEFT + (RIGHT - LEFT) * Math.log10(f / 20) / 3, yOf = (d) => TOP + (BOTTOM - TOP) * (HIGHEST - Math.max(-200, d)) / (HIGHEST - LOWEST)
for (const d of [12, 0, -12, -24, -36]) { SVG.append(shape('line', { class: d ? 'grid' : 'zero', x1: LEFT, x2: RIGHT, y1: yOf(d), y2: yOf(d) })); const t = shape('text', { x: LEFT - 8, y: yOf(d) + 5, 'text-anchor': 'end' }); t.textContent = d > 0 ? `+${d}` : String(d).replace('-', '\u2212'); SVG.append(t) }
for (const [f, word] of [[20, '20'], [100, '100'], [1000, '1,000'], [10000, '10,000 Hz']]) { SVG.append(shape('line', { class: 'grid', x1: xOf(f), x2: xOf(f), y1: TOP, y2: BOTTOM })); const t = shape('text', { x: xOf(f), y: BOTTOM + 24, 'text-anchor': f === 20 ? 'start' : 'middle' }); t.textContent = word; SVG.append(t) }
// A line that goes below the drawing leaves it, in place of creeping along its edge.
const cut = SVG.appendChild(shape('clipPath', { id: 'cut' })); cut.append(shape('rect', { x: LEFT, y: TOP - 4, width: RIGHT - LEFT, height: BOTTOM - TOP + 4 }))
const line = (c) => SVG.appendChild(shape('path', { class: c, 'clip-path': 'url(#cut)' })), lines = { B: line('b'), A: line('a') }
const POINTS = Array.from({ length: 150 }, (_, i) => 20 * 1000 ** (i / 149))
let probe = null, drawing = false
async function probeReady(bytes) {
  const x = (await WebAssembly.instantiate(bytes, {})).instance.exports, at = x.make(RATE)
  probe = { x, at, room: x.block() }
  for (const name of ['sliderA', 'main']) x.turn(NUMBER[name], 1, 0)
  redraw()
}
function redraw() { if (!drawing) { drawing = true; requestAnimationFrame(() => { drawing = false; for (const c of 'AB') draw(c) }) } }
function draw(c) {
  if (!probe) return
  const { x, at, room } = probe, all = new Float32Array(x.memory.buffer, at, 8 * room), LONG = 2 * room
  for (const k of ['gain', 'low', 'mid', 'high', 'filter']) x.turn(NUMBER[`${k}A`], values[k + c], 0)
  for (const k of ['resonance', 'kill']) x.turn(NUMBER[k], values[k], 0)
  // The knobs arrive and the last answer dies away. Then one click of 1/50 of full volume, so the limiter stays out of it.
  all.fill(0, 0, 4 * room); x.render(room)
  const answer = new Float64Array(LONG)
  for (let part = 0; part < 2; part++) {
    all[0] = part ? 0 : .02; x.render(room)
    for (let i = 0; i < room; i++) answer[part * room + i] = all[4 * room + 2 * i] * 100
  }
  const d = POINTS.map((f) => {
    // One frequency of the spectrum (Goertzel).
    const w = 2 * Math.PI * f / RATE, k = 2 * Math.cos(w); let s1 = 0, s2 = 0
    for (let i = 0; i < LONG; i++) { const s = answer[i] + k * s1 - s2; s2 = s1; s1 = s }
    return 10 * Math.log10(Math.max(1e-12, s1 * s1 + s2 * s2 - k * s1 * s2))
  })
  lines[c].setAttribute('d', d.map((v, i) => `${i ? 'L' : 'M'}${xOf(POINTS[i]).toFixed(1)} ${yOf(v).toFixed(1)}`).join(''))
}
$('late').textContent = 'The mixer is 1.5 ms late, always. Your browser and your sound card add more.'
window.mixer = { values, turn, fx, players }
