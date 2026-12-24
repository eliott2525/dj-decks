// Your own file: read in the browser, never sent anywhere. A small beat finder for music with a steady tempo.
// It is much simpler than the real one of the app (Beat This!), so expect more mistakes. That is useful here: you can try the repair.
import { mod } from './grid.js'

export const RATE = 400 // columns for one second
/** Sound (one channel, -1 to 1) to three rows of peaks: low, middle and high. */
export function bands(sound, rate) {
  const n = Math.floor(sound.length / rate * RATE), out = [new Float32Array(n), new Float32Array(n), new Float32Array(n)]
  const a = 1 - Math.exp(-2 * Math.PI * 140 / rate), b = 1 - Math.exp(-2 * Math.PI * 2500 / rate)
  let l1 = 0, l2 = 0, h1 = 0
  for (let i = 0; i < sound.length; i++) {
    const x = sound[i], c = Math.min(n - 1, Math.floor(i * RATE / rate))
    l1 += a * (x - l1); l2 += a * (l1 - l2); h1 += b * (x - h1)
    const low = Math.abs(l2), mid = Math.abs(h1 - l2), high = Math.abs(x - h1)
    if (low > out[0][c]) out[0][c] = low; if (mid > out[1][c]) out[1][c] = mid; if (high > out[2][c]) out[2][c] = high
  }
  for (const row of out) { const top = [...row.filter((_, i) => i % 8 === 0)].sort((p, q) => q - p)[Math.floor(n / 8 * .01)] || 1; for (let i = 0; i < n; i++) row[i] = Math.min(1, row[i] / top) }
  return out
}
/** One tempo for the whole track: { bpm, first }. `first` is the time of the first kick in seconds. */
export function steady([low, mid]) {
  const n = low.length, hit = new Float32Array(n)
  for (let i = 4; i < n; i++) hit[i] = Math.max(0, low[i] - low[i - 4]) + .3 * Math.max(0, mid[i] - mid[i - 4])
  const fold = (period, from, to) => { // how much falls on one place when the track is cut in pieces of one beat
    const size = Math.max(8, Math.round(period / 2)), bins = new Float32Array(size)
    for (let i = from; i < to; i++) if (hit[i] > .02) bins[Math.floor((i % period) / period * size) % size] += hit[i]
    let best = 0, at = 0
    for (let k = 0; k < size; k++) { const v = bins[k] + .6 * (bins[(k + 1) % size] + bins[(k + size - 1) % size]); if (v > best) { best = v; at = k } }
    return { best, at: at / size * period }
  }
  const middle = Math.floor(n / 2), part = (seconds) => { const half = Math.min(middle, Math.floor(seconds * RATE / 2)); return [middle - half, middle + half] }
  let best = { score: 0, period: RATE / 2 }
  const look = (low, high, step, seconds) => {
    const [from, to] = part(seconds), found = { score: 0, period: best.period }
    for (let p = low; p <= high; p += step) {
      const f = fold(p, from, to), bpm = 60 * RATE / p, score = f.best * (seconds < 60 ? Math.exp(-(((bpm - 127) / 55) ** 2)) : 1)
      if (score > found.score) Object.assign(found, { score, period: p })
    }
    best = found
  }
  look(60 * RATE / 185, 60 * RATE / 85, .15, 24)
  for (const [seconds, step, wide] of [[60, .03, .4], [180, .008, .08], [n / RATE, .003, .024]]) look(best.period - wide, best.period + wide, step, seconds)
  const at = fold(best.period, 0, n).at
  return { bpm: 60 * RATE / best.period, first: at / RATE }
}
/** The beats where the sound changes most: [{ beat, what, big }]. */
export function changesIn(rows, { bpm, first }, beats) {
  const each = rows.map((row) => Float32Array.from({ length: beats }, (_, b) => { let top = 0, sum = 0, a = Math.floor((first + b * 60 / bpm) * RATE), z = Math.min(row.length, Math.floor((first + (b + 1) * 60 / bpm) * RATE)); for (let i = a; i < z; i++) { sum += row[i]; top = Math.max(top, row[i]) } return (sum / Math.max(1, z - a) + top * .5) }))
  const mean = (row, a, z) => { let s = 0; for (let i = a; i < z; i++) s += row[i]; return s / (z - a) }, all = []
  for (let b = 8; b < beats - 8; b++) { const d = each.map((row) => mean(row, b, b + 8) - mean(row, b - 8, b)); all.push({ beat: b, d, size: d.reduce((s, v) => s + Math.abs(v), 0) }) }
  all.sort((p, q) => q.size - p.size)
  const out = []
  for (const c of all) { if (out.length >= 10 || c.size < all[0].size * .25) break; if (out.every((o) => Math.abs(o.beat - c.beat) >= 12)) out.push(c) }
  const names = [['Low sounds come in', 'Low sounds go out'], ['Middle sounds come in', 'Middle sounds go out'], ['High sounds come in', 'High sounds go out']]
  return out.map((c, i) => { const k = c.d.map(Math.abs).indexOf(Math.max(...c.d.map(Math.abs))); return { beat: c.beat, what: names[k][c.d[k] > 0 ? 0 : 1], big: i < 4 } }).sort((p, q) => p.beat - q.beat)
}

/** A file from the computer to a track that behaves like all others, and that you can hear. */
export async function readFile(file, tell = () => {}) {
  tell('Reading the file')
  const ctx = readFile.ctx ??= new AudioContext(), buffer = await ctx.decodeAudioData(await file.arrayBuffer())
  if (buffer.duration < 40) throw new Error('This file is too short. Take a track of at least 40 seconds.')
  const mono = new Float32Array(buffer.length)
  for (let c = 0; c < buffer.numberOfChannels; c++) { const d = buffer.getChannelData(c); for (let i = 0; i < d.length; i++) mono[i] += d[i] / buffer.numberOfChannels }
  tell('Looking for the beats'); await new Promise((r) => setTimeout(r, 30))
  const rows = bands(mono, buffer.sampleRate), { bpm, first } = steady(rows), beats = Math.floor((buffer.duration - first) * bpm / 60)
  const changes = changesIn(rows, { bpm, first }, beats), v = [0, 0, 0, 0]
  for (const c of changes) v[mod(c.beat, 4)] += c.big ? 2 : 1
  const one = v.indexOf(Math.max(...v)), name = file.name.replace(/\.[^.]+$/, ''), cut = name.match(/^(.*?) - (.*)$/)
  const grid = { ms: 0, tempo: 1, parts: [{ from: 0, one }] }
  return {
    id: 90000, seed: 1, title: cut ? cut[2] : name, name: cut ? cut[2] : name, mix: '', artist: cut ? cut[1] : 'Your own file', genre: '', bpm: Math.round(bpm * 100) / 100, days: 0, form: file.name.split('.').pop().toUpperCase(), folder: 'Your own file',
    beats, seconds: buffer.duration, mb: file.size / 1e6, changes, why: 'one', state: 'ready', checked: false,
    parts: [0, ...changes.filter((c) => c.big).map((c) => c.beat)].map((from, i, all) => ({ kind: 'part', from, beats: (all[i + 1] ?? beats) - from })),
    // The key isn't searched in your own file: the page has no key finder.
    key: { true: null, heard: '8A', sure: false, yours: null }, truth: null, found: grid, grid: { ms: 0, tempo: 1, parts: [{ from: 0, one }] },
    sample(b, out) { const i = Math.round((first + b * 60 / bpm) * RATE); for (let k = 0; k < 3; k++) out[k] = i < 0 ? 0 : Math.max(rows[k][i] ?? 0, rows[k][i + 1] ?? 0) * [.95, 1, 1][k]; return out },
    mine: { play: (beat, loop) => sound(ctx, buffer, first + beat * 60 / bpm, loop && [first + loop[0] * 60 / bpm, first + loop[1] * 60 / bpm]) },
  }
}
/** Plays from `at` seconds. With a loop, the rounds overlap by 8 ms, so that the join doesn't click. */
function sound(ctx, buffer, at, loop) {
  ctx.resume()
  const begin = ctx.currentTime + .03, all = [], soft = .008
  const piece = (when, from, length) => {
    const s = ctx.createBufferSource(), g = ctx.createGain(); s.buffer = buffer; s.connect(g).connect(ctx.destination)
    g.gain.setValueAtTime(0, when); g.gain.linearRampToValueAtTime(1, when + soft); g.gain.setValueAtTime(1, when + length); g.gain.linearRampToValueAtTime(0, when + length + soft)
    s.start(when, Math.max(0, from), length + soft * 2); all.push(s); s.onended = () => all.splice(all.indexOf(s), 1)
  }
  let timer = 0
  if (!loop) piece(begin, at, buffer.duration - at)
  else {
    let when = begin; const long = loop[1] - loop[0]
    piece(when, at, loop[1] - at); when += loop[1] - at
    const more = () => { while (when < ctx.currentTime + .6) { piece(when, loop[0], long); when += long } }
    more(); timer = setInterval(more, 150)
  }
  return { gone: () => Math.max(0, ctx.currentTime - begin), stop() { clearInterval(timer); for (const s of all) { s.onended = null; try { s.stop() } catch { /* not begun */ } } } }
}
