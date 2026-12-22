// The deck that you hear: starts the sound, sends the presses, and tells the drawings where the deck is.
import { RATE } from './music.js'

const listeners = { press: [], status: [], ready: [], track: [], songs: [] }
/** Tells `f` about each new thing. A track that is there already comes at once. */
export const on = (what, f) => { listeners[what].push(f); if (what === 'track' && track) f(track) }
const tell = (what, ...args) => listeners[what].forEach((f) => f(...args))

export const deck = { status: { state: 'paused', position: 0, cue: 0, tempo: 0, speed: 0, hand: false, keyLock: true, loop: null, mark: null }, ready: false, broken: false }
export let track, songs = [], chosen = -1
let context, node, starting, bytes, module, offset = 0, held = 0, late = [], seen = 0, touch = 0, turn = 0, goOn = false

const base = new URL('.', import.meta.url)
// Real songs belong to others, so they aren't in this repo. When the site finds this folder next to it, it plays those.
const shelf = new URL('../../private/dj-songs/', base)
const calculated = () => new Promise((done, fail) => {
  const worker = new Worker(new URL('music.js', base), { type: 'module' })
  worker.onmessage = ({ data }) => { done(data); worker.terminate() }
  worker.onerror = fail
  worker.postMessage(32)
})
const get = async (name) => { const r = await fetch(new URL(name, shelf)); if (!r.ok) throw Error(`no ${name}`); return r }
async function read(song) {
  const file = await (await get(song.file)).arrayBuffer()
  const b = await new OfflineAudioContext(2, 1, RATE).decodeAudioData(file), left = b.getChannelData(0), right = b.getChannelData(b.numberOfChannels - 1)
  const samples = new Float32Array(b.length * 2)
  for (let i = 0; i < b.length; i++) { samples[2 * i] = left[i]; samples[2 * i + 1] = right[i] }
  return { samples, fileRate: RATE, bpm: song.bpm, first: song.first, beat: 60 / song.bpm * RATE, loop: { start: song.loop, beats: 4 } }
}
async function first() {
  try {
    songs = await (await get('songs.json')).json()
    const i = Math.max(0, songs.findIndex((s) => s.start))
    const t = await read(songs[i])
    chosen = i
    return t
  } catch { songs = []; return calculated() }
}
const code = fetch(new URL('deck.wasm', base)).then((r) => { if (!r.ok) throw Error('no engine'); return r.arrayBuffer() })
export const loaded = Promise.all([first(), code]).then(async ([t, c]) => {
  track = t; bytes = c
  module = await WebAssembly.compile(c.slice(0))
  deck.module = module
  tell('ready'); tell('track', track); tell('songs')
  return deck
})

loaded.catch(() => { deck.broken = true; tell('status', deck.status) })

async function start() {
  await loaded
  await context.audioWorklet.addModule(new URL('deck.js', base))
  plug()
  deck.ready = true
}

/** A new engine with the track that is chosen now. */
function plug(tempo = 0, keyLock = true) {
  node?.port.postMessage({ stop: true }); node?.disconnect()
  late = []
  const mine = node = new AudioWorkletNode(context, 'deck', { numberOfInputs: 0, outputChannelCount: [2], processorOptions: { bytes, track: { samples: track.samples, fileRate: track.fileRate, bpm: track.bpm, first: track.first } } })
  node.port.onmessage = ({ data }) => {
    if (mine !== node) return
    const now = performance.now() / 1000
    // Of the last messages, the one that waited least tells best how the two clocks belong together.
    late.push(data.frame / context.sampleRate - now)
    if (late.length > 12) late.shift()
    offset = Math.max(...late)
    deck.status = data; seen = now
    tell('status', data)
  }
  node.connect(context.destination)
  send('quantize', 1); send('keyLock', keyLock ? 1 : 0); send('tempo', tempo)
}

/** Puts another song on the deck. If the deck was playing, the new song plays too. */
export async function choose(i) {
  const mine = ++turn, before = chosen
  chosen = i; tell('songs')
  try {
    const next = await read(songs[i])
    if (mine !== turn) return
    const { state, tempo, keyLock } = deck.status
    // The old song falls to silence first, so the change doesn't click.
    if (deck.ready && state === 'playing') { goOn = true; send('play'); await new Promise((f) => setTimeout(f, 60)); if (mine !== turn) return }
    track = next
    deck.status = { ...deck.status, state: 'paused', position: 0, cue: 0, speed: 0, hand: false, loop: null, mark: null }
    if (deck.ready) { plug(tempo, keyLock); if (goOn) send('play'); goOn = false }
    tell('track', track); tell('status', deck.status)
  } catch (e) { console.error(e); if (mine === turn) { chosen = before; tell('songs', 'This song didn’t load. Try it again.') } }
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

// A browser hands over a movement up to 17 ms after it happened, together with the next picture. So each report counts 26 ms
// after its own time, and that stays the same for the whole touch: then the speed under the hand is the speed of the hand.
export function hand(gone, isOn, stamp = performance.now()) {
  if (!deck.ready) return
  const at = (stamp / 1000 + held + 0.026) * context.sampleRate
  node.port.postMessage({ hand: { touch, at, gone, on: isOn } })
}
export function touchDown() { touch++; held = offset; tell('press', 'hand'); wake() }

/** The place now, between two reports of the engine. */
export function position() {
  const s = deck.status
  if (!deck.ready || s.state === 'paused' && !s.hand) return s.position
  let p = s.position + s.speed * RATE * Math.min(0.1, performance.now() / 1000 - seen)
  if (s.loop && !s.hand && p >= s.loop.start + s.loop.length && s.position < s.loop.start + s.loop.length) p -= s.loop.length
  return p
}
export const moving = () => deck.ready && (deck.status.state !== 'paused' || deck.status.hand || Math.abs(deck.status.speed) > 0.001)
