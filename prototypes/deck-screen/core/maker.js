// Calculates the music of one invented track, away from the page and from the sound. It hands the sound to the engine piece by
// piece, as a decoder would, and the waveform to the page.
import { dice } from './library.js'
import { structure } from './structure.js'

export const RATE = 44100
/** Frames in one column of the waveform. */
export const HOP = 110
const PIECE = 32768, tau = 2 * Math.PI

function sounds(t) {
  const r = dice(t.id * 7919 + 3), noise = () => r() * 2 - 1, bar = 240 / t.bpm
  const one = (seconds, f) => Float32Array.from({ length: Math.round(seconds * RATE) }, (_, i) => f(i / RATE))
  const both = (seconds, f) => { const n = Math.round(seconds * RATE), out = new Float32Array(n * 2); for (let i = 0; i < n; i++) f(i / RATE, i, out); return out }
  const hz = (note) => 440 * 2 ** ((note - 69) / 12), hard = t.genre === 'Techno'
  const kick = one(.36, (x) => (Math.sin(tau * (46 * x + (hard ? 6.4 : 5.2) * (1 - Math.exp(-x * 34)))) * Math.exp(-x * (hard ? 7 : 9)) + noise() * .12 * Math.exp(-x * 420)) * Math.min(1, (.36 - x) * 30))
  const high = (fall) => { let h = 0; return (x) => { const n = noise(), v = n - h; h = n; return v * Math.exp(-x * fall) * .6 } }
  const tone = (note, seconds, fall, parts, slow = 1) => {
    const f = hz(note), n = Math.round(seconds * RATE), out = new Float32Array(n)
    for (let p = 1; p <= parts; p++) {
      const step = tau * f * p / RATE, level = 1 / p ** 1.5, drop = Math.exp(-fall * (1 + (p - 1) * .5) / RATE), k = 2 * Math.cos(step)
      let y1 = Math.sin(-step), y2 = Math.sin(-2 * step), e = level
      for (let i = 0; i < n; i++) { const y = k * y1 - y2; y2 = y1; y1 = y; out[i] += y * e; e *= drop }
    }
    for (let i = 0; i < n; i++) out[i] *= Math.min(1, i / RATE * 400 * slow, (n - i) / RATE * 50)
    return out
  }
  const third = t.minor ? 3 : 4, seventh = t.minor ? 10 : 11, root = 48 + t.root
  const steps = t.minor ? [[0, -4, -7, -5], [0, 0, 3, -2], [0, -2, -4, -2]][Math.floor(r() * 3)] : [[0, -3, 5, 7], [0, 0, 5, -5]][Math.floor(r() * 2)]
  const chord = (at, seconds, fall, parts, slow) => {
    const notes = [0, third, 7, seventh].map((n, i) => ({ v: tone(root + 12 + at + n, seconds, fall, parts, slow), pan: [-.5, .3, -.2, .5][i] }))
    return both(seconds, (_, i, out) => { for (const { v, pan } of notes) { out[2 * i] += v[i] * Math.min(1, 1 - pan); out[2 * i + 1] += v[i] * Math.min(1, 1 + pan) } })
  }
  const rhythm = (n) => { const on = []; for (let i = 0; i < 16; i++) if (i % 4 && r() < n) on.push(i); return on.length ? on : [2, 10] }
  return {
    kick, hat: one(.07, high(75)), open: one(.22, high(15)), crash: one(1.8, high(2.2)),
    clap: one(.22, (x) => noise() * (Math.exp(-x * 24) * .7 + (x < .03 ? Math.exp(-((x * 1000) % 10) * .5) * .5 : 0))),
    bass: steps.map((s) => [tone(root - 12 + s, .24, 5, 6), tone(root + s, .2, 7, 5)]),
    stab: steps.map((s) => chord(s, .5, 5.5, 6)), pad: steps.map((s) => chord(s, bar, .25, 3, .02)),
    lead: [0, 7, seventh, third, 12].map((n) => tone(root + 24 + n, .6, 4, 3)),
    bassAt: rhythm(hard ? .75 : .4), stabAt: rhythm(.22), leadAt: rhythm(.25),
  }
}

/** Splits the sound into low, middle and high notes, and keeps the loudest moment of each column. */
class Bands {
  constructor() { this.s = new Float64Array(8); this.n = 0; this.peak = [0, 0, 0]; this.out = [] }
  add(pcm, frames) {
    const a = 1 - Math.exp(-tau * 150 / RATE), b = 1 - Math.exp(-tau * 2600 / RATE), s = this.s, columns = []
    let [p0, p1, p2] = this.peak, n = this.n, l1 = s[0], l2 = s[1], h1 = s[2], h2 = s[3]
    for (let i = 0; i < frames; i++) {
      const x = (pcm[2 * i] + pcm[2 * i + 1]) * .5
      l1 += a * (x - l1); l2 += a * (l1 - l2); h1 += b * (x - h1); h2 += b * (h1 - h2)
      const low = l2 < 0 ? -l2 : l2, mid = Math.abs(h2 - l2), high = Math.abs(x - h2)
      if (low > p0) p0 = low
      if (mid > p1) p1 = mid
      if (high > p2) p2 = high
      if (++n === HOP) { columns.push(Math.min(255, p0 * 300), Math.min(255, p1 * 340), Math.min(255, p2 * 420)); p0 = p1 = p2 = n = 0 }
    }
    s[0] = l1; s[1] = l2; s[2] = h1; s[3] = h2; this.peak = [p0, p1, p2]; this.n = n
    return Uint8Array.from(columns)
  }
}

/** Makes one track. `port` gets the sound, `tell` the waveform. */
export async function run({ track: t, port, serial, gentle }, tell) {
  const s = sounds(t), beat = 60 / t.bpm * RATE, first = t.first * RATE, total = Math.round(t.seconds * RATE), room = Math.ceil(beat * 4) + RATE * 3
  const mix = new Float32Array(room * 2), bands = new Bands()
  let from = 0, piece = new Float32Array(PIECE * 2), filled = 0, column = 0, sent = 0
  const give = async (frames) => {
    port.postMessage({ serial, pcm: piece.buffer, frames }, [piece.buffer])
    piece = new Float32Array(PIECE * 2); filled = 0
    // The first seconds go out at once. After that, leave the sound of a playing deck some room.
    if (++sent > 12 && (gentle || sent % 4 === 0)) await new Promise((f) => setTimeout(f, gentle ? 6 : 1))
  }
  const flush = async (upTo) => {
    const n = upTo - from
    for (let i = 0; i < n * 2; i++) { const x = mix[i] * 1.1; mix[i] = x > 1.5 ? 1 : x < -1.5 ? -1 : x * (1 - x * x * 4 / 27) }
    const columns = bands.add(mix, n), many = columns.length / 3
    tell({ serial, column, columns }, [columns.buffer]); column += many
    for (let done = 0; done < n;) {
      const k = Math.min(n - done, PIECE - filled)
      piece.set(mix.subarray(done * 2, (done + k) * 2), filled * 2); filled += k; done += k
      if (filled === PIECE) await give(PIECE)
    }
    mix.copyWithin(0, n * 2); mix.fill(0, (room - n) * 2); from = upTo
  }
  const mono = (v, at, level, pan = 0) => {
    const l = level * Math.min(1, 1 - pan), r = level * Math.min(1, 1 + pan), end = Math.min(v.length, room - at)
    for (let i = 0, j = at * 2; i < end; i++, j += 2) { mix[j] += v[i] * l; mix[j + 1] += v[i] * r }
  }
  const stereo = (v, at, level) => { for (let i = 0, j = at * 2; i < v.length && j < mix.length; i++, j++) mix[j] += v[i] * level }
  let bar = 0
  const parts = structure(t)
  for (const [p, part] of parts.entries()) for (let k = 0; k < part.bars; k++, bar++) {
    const at = (sixteenth) => Math.round(first + (bar * 16 + sixteenth) * beat / 4) - from, chord = bar % 4, last = k === part.bars - 1 && Boolean(parts[p + 1]?.kick) // a short stop before the next part begins
    if (k === 0 && bar) mono(s.crash, at(0), .16)
    for (let i = 0; i < 16; i++) {
      if (part.kick && i % 4 === 0 && !(last && i === 12)) mono(s.kick, at(i), .62)
      if (last && part.clap && i > 12) mono(s.clap, at(i), .06 + .02 * (i - 12), .05)
      if (part.hat) { if (i % 4 === 2) mono(s.open, at(i), .15, .2); else if (i % 2) mono(s.hat, at(i), .08, -.25) }
      if (part.clap && i % 8 === 4) mono(s.clap, at(i), .14, .05)
    }
    if (part.bass) s.bassAt.forEach((i, n) => mono(s.bass[chord][n % 3 === 1 ? 1 : 0], at(i), .25))
    if (part.stab) s.stabAt.forEach((i) => stereo(s.stab[chord], at(i), .075))
    if (part.pad) stereo(s.pad[chord], at(0), .07)
    if (part.lead) s.leadAt.forEach((i, n) => mono(s.lead[(n + bar) % 5], at(i), .08, n % 2 ? .4 : -.4))
    // Everything before the next bar is finished: nothing later begins there.
    await flush(Math.min(total, Math.round(first + (bar + 1) * 4 * beat)))
  }
  await flush(total)
  if (filled) await give(filled)
  port.postMessage({ serial, finish: true })
  tell({ serial, done: true })
}
if (typeof WorkerGlobalScope !== 'undefined' && globalThis instanceof WorkerGlobalScope) onmessage = ({ data }) => { run(data, (m, give = []) => postMessage(m, give)) }
