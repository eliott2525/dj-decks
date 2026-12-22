// The deck that you hear: starts the sound, sends the presses, and tells the drawings where the deck is.
import { RATE } from './music.js'

const listeners = { press: [], status: [], ready: [] }
export const on = (what, f) => listeners[what].push(f)
const tell = (what, ...args) => listeners[what].forEach((f) => f(...args))

export const deck = { status: { state: 'paused', position: 0, cue: 0, tempo: 0, speed: 0, hand: false, keyLock: true, loop: null, mark: null }, ready: false, broken: false }
let context, node, starting, bytes, track, module, offset = 0, late = [], seen = 0, touch = 0

const base = new URL('.', import.meta.url)
export const music = new Promise((done, fail) => {
  const worker = new Worker(new URL('music.js', base), { type: 'module' })
  worker.onmessage = ({ data }) => { done(data); worker.terminate() }
  worker.onerror = fail
  worker.postMessage(32)
})
const code = fetch(new URL('deck.wasm', base)).then((r) => { if (!r.ok) throw Error('no engine'); return r.arrayBuffer() })
export const loaded = Promise.all([music, code]).then(async ([m, c]) => {
  track = m; bytes = c
  module = await WebAssembly.compile(c.slice(0))
  deck.module = module
  tell('ready')
  return deck
})

loaded.catch(() => { deck.broken = true; tell('status', deck.status) })

async function start() {
  await loaded
  await context.audioWorklet.addModule(new URL('deck.js', base))
  node = new AudioWorkletNode(context, 'deck', { numberOfInputs: 0, outputChannelCount: [2], processorOptions: { bytes, track } })
  node.port.onmessage = ({ data }) => {
    const now = performance.now() / 1000
    // Of the last messages, the one that waited least tells best how the two clocks belong together.
    late.push(data.frame / context.sampleRate - now)
    if (late.length > 12) late.shift()
    offset = Math.max(...late)
    deck.status = data; seen = now
    tell('status', data)
  }
  node.connect(context.destination)
  deck.ready = true
  send('quantize', 1); send('keyLock', 1)
}

/** The browser's way to the speakers, for sounds that the page makes without the engine. */
export function plain() {
  if (deck.ready || !deck.broken) return wake().then(() => context)
  if (navigator.audioSession) navigator.audioSession.type = 'playback'
  context ??= new AudioContext()
  return context.resume().then(() => context)
}

/** Wakes the sound. Browsers allow it only right after a press. */
export function wake() {
  if (!context) {
    if (navigator.audioSession) navigator.audioSession.type = 'playback'
    context = new AudioContext({ latencyHint: 'interactive' })
    starting = start().catch((e) => { deck.broken = true; console.error(e); tell('status', deck.status) })
  }
  if (context.state !== 'running') context.resume()
  return starting
}

function send(press, value) { node?.port.postMessage({ press, value, behind: context.outputLatency || context.baseLatency || 0 }) }
export async function press(name, value) {
  tell('press', name, value)
  if (!deck.ready) await wake(); else wake()
  send(name, value)
}

export function hand(gone, isOn, stamp = performance.now()) {
  if (!deck.ready) return
  const at = (stamp / 1000 + offset + 0.012) * context.sampleRate
  node.port.postMessage({ hand: { touch, at, gone, on: isOn } })
}
export function touchDown() { touch++; tell('press', 'hand'); wake() }

/** The place now, between two reports of the engine. */
export function position() {
  const s = deck.status
  if (!deck.ready || s.state === 'paused' && !s.hand) return s.position
  let p = s.position + s.speed * RATE * Math.min(0.1, performance.now() / 1000 - seen)
  if (s.loop && !s.hand && p >= s.loop.start + s.loop.length && s.position < s.loop.start + s.loop.length) p -= s.loop.length
  return p
}
export const moving = () => deck.ready && (deck.status.state !== 'paused' || deck.status.hand || Math.abs(deck.status.speed) > 0.001)
