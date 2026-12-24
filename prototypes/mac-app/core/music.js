// The invented music, as a picture only: how loud the low, middle and high sounds are at each place. It makes no sound.
import { dice } from './names.js'
import { mod } from './grid.js'

// What plays in each kind of part.
const KINDS = {
  intro: { name: 'Intro', kick: 1, hat: 1 },
  groove: { name: 'Clap comes in', kick: 1, hat: 1, clap: 1 },
  bass: { name: 'Bass comes in', kick: 1, hat: 1, clap: 1, bass: 1 },
  break: { name: 'Break', pad: 1 },
  build: { name: 'Build-up', pad: 1, roll: 1 },
  drop: { name: 'Everything comes in', kick: 1, hat: 1, clap: 1, bass: 1, lead: 1, ride: 1 },
  outro: { name: 'Bass goes out', kick: 1, hat: 1, clap: 1 },
  end: { name: 'Clap goes out', kick: 1, hat: 1 },
}

/** The parts of a track. `lead` beats come before the first bar, and `extra` beats are added at the end of the break. */
export function structure({ seed, lead = 0, extra = 0 }) {
  const r = dice(seed * 7919 + 11), n = (...list) => list[Math.floor(r() * list.length)], out = []
  let at = lead
  const add = (kind, bars, more = 0) => { out.push({ kind, from: at, beats: bars * 4 + more }); at += bars * 4 + more }
  add('intro', n(8, 16, 16)); add('groove', n(8, 16)); add('bass', n(16, 24, 32)); add('break', n(8, 16)); add('build', n(4, 8), extra)
  add('drop', n(32, 32, 48)); add('bass', n(16, 24)); add('outro', n(8, 16)); add('end', n(8, 16))
  return { parts: out, beats: at }
}

function patterns(seed) {
  const r = dice(seed * 104729 + 5), steps = (p) => Array.from({ length: 16 }, (_, i) => (r() < p(i) ? .55 + r() * .45 : 0))
  const bass = steps((i) => (i % 4 === 0 ? .15 : i % 2 === 0 ? .6 : .32)), lead = steps((i) => (i % 3 === 0 ? .55 : .2))
  return { bass, lead, kick: .86 + r() * .14, clap: .7 + r() * .3, hat: .6 + r() * .4, swing: r() * .03, pad: .5 + r() * .5 }
}
const rough = (n) => { n = Math.imul(n ^ (n >>> 15), 0x2c1b3c6d); n ^= n >>> 12; return ((n >>> 0) % 1000) / 1000 }
const fall = (t, speed) => (t < 0 ? 0 : t < .012 ? t / .012 : Math.exp(-(t - .012) * speed))

/** Gives a track its picture: `sample(beat, out)` fills out with [low, mid, high], each 0 to 1. */
export function giveMusic(track) {
  const { parts, beats } = structure(track), p = patterns(track.seed)
  let last = 0
  track.beats = beats
  track.parts = parts
  track.sample = (b, out) => {
    out[0] = out[1] = out[2] = 0
    if (b < 0 || b >= beats) return out
    if (b < parts[0].from) { // the beats before the first bar: only hats and a voice
      const t = b % 1, u = (b * 4) % 1
      out[2] = .45 * fall(t, 9) + .2 * fall(u / 4, 20); out[1] = .3 + .22 * Math.sin(b * 9); return out
    }
    let i = last
    if (!(parts[i].from <= b && b < parts[i].from + parts[i].beats)) { i = parts.findIndex((s) => b < s.from + s.beats); last = i }
    const s = parts[i], k = KINDS[s.kind], into = b - s.from, whole = Math.floor(into), t = into - whole, inBar = whole % 4, step = Math.floor(into * 4), u = into * 4 - step
    const left = s.beats - into, next = parts[i + 1], fill = next && left <= 1 && s.kind !== 'break', wob = .86 + .14 * rough(track.seed * 131 + Math.floor(b * 48))
    let low = 0, mid = 0, high = 0
    if (k.kick && !fill) { low += p.kick * fall(t, 4.6); mid += .42 * fall(t, 15); high += .3 * fall(t, 42) }
    if (k.clap && inBar % 2 === 1) { mid += .62 * p.clap * fall(t, 9); high += .66 * p.clap * fall(t, 8) }
    if (k.hat) high += .5 * p.hat * fall(t - .5 - p.swing, 10)
    if (k.ride) high += .2 * fall(u / 4, 16)
    if (k.bass) { const v = p.bass[step % 16]; low += .62 * v * (1 - u * .5) * (t < .22 && !fill ? .3 : 1); mid += .24 * v }
    if (k.lead) { const v = p.lead[(step + 4) % 16]; mid += .5 * v * (1 - u * .6); high += .16 * v }
    if (k.pad) { const swell = Math.min(1, .45 + into / s.beats); mid += (.3 + .16 * p.pad * Math.sin(b * .7) ** 2) * swell; low += .1 * swell; high += .1 * swell * p.pad }
    if (k.roll) { const fast = left < 8 ? 4 : left < 16 ? 2 : 1, q = (into * fast) % 1; mid += .5 * fall(q / fast, 9) * (1 - left / s.beats * .5); high += .42 * fall(q / fast, 9) * (1 - left / s.beats * .5) }
    if (fill) { mid += .5 * fall(u / 4, 14); high += .4 * fall(u / 4, 14) }
    if (i && (s.kind === 'bass' || s.kind === 'drop' || s.kind === 'groove') && into < 6) high += .5 * Math.exp(-into * .75) // a crash where something new starts
    out[0] = Math.min(1, low * wob); out[1] = Math.min(1, mid * wob); out[2] = Math.min(1, high * wob)
    return out
  }
  /** Where the sound changes, as a program would hear it: [{ beat, what, big }]. A new part nearly always starts on a first beat. */
  track.changes = parts.slice(1).map((s) => ({ beat: s.from, what: KINDS[s.kind].name, big: s.kind === 'drop' || s.kind === 'bass' || s.kind === 'break' }))
  if (parts[0].from) track.changes.unshift({ beat: parts[0].from, what: 'The kick comes in', big: true })
  return track
}

const three = [0, 0, 0]
/** The loudest [low, mid, high] between two places. */
export function loudest(track, from, to, out = [0, 0, 0]) {
  const n = Math.min(24, Math.max(3, Math.ceil((to - from) * 24)))
  out[0] = out[1] = out[2] = 0
  for (let i = 0; i < n; i++) { track.sample(from + (to - from) * i / n, three); for (let c = 0; c < 3; c++) if (three[c] > out[c]) out[c] = three[c] }
  return out
}
/** The whole track in `n` columns: a flat list of low, mid, high. Kept, because it is asked for often. */
export function overview(track, n) {
  track.kept ??= new Map()
  if (!track.kept.has(n)) {
    const all = new Float32Array(n * 3), one = [0, 0, 0], each = track.beats / n
    for (let i = 0; i < n; i++) {
      // The average of the loudest points of a few beats: the shape of the parts stays visible.
      const sum = [0, 0, 0], beats = Math.max(1, Math.min(8, Math.round(each)))
      for (let k = 0; k < beats; k++) { loudest(track, (i + k / beats) * each, (i + (k + 1) / beats) * each, one); for (let c = 0; c < 3; c++) sum[c] += one[c] }
      for (let c = 0; c < 3; c++) all[i * 3 + c] = sum[c] / beats
    }
    track.kept.set(n, all)
  }
  return track.kept.get(n)
}

/** Which beat of the bar the changes fall on, for a grid: [votes for beat 1, 2, 3, 4]. */
export function votes(track, countAt) {
  const v = [0, 0, 0, 0]
  for (const c of track.changes) v[mod(countAt(c.beat) - 1, 4)] += c.big ? 2 : 1
  return v
}

/**
 * Three places to check a first beat, each on a change of the sound: [{ name, beat }].
 * The one after the break is the clearest: quiet before, loud after. When only that one or the end is wrong, the first beat moves inside the track.
 */
export function places(track) {
  const c = track.changes, drop = track.parts.find((p) => p.kind === 'drop'), start = c.find((x) => x.big) ?? c[0], end = c.at(-1)
  const middle = drop ? drop.from : (c.filter((x) => x.big && x !== start && x !== end).sort((a, b) => Math.abs(a.beat - track.beats * .55) - Math.abs(b.beat - track.beats * .55))[0] ?? c[Math.floor(c.length / 2)]).beat
  return [{ name: 'Start', beat: start.beat }, { name: 'After the break', beat: middle }, { name: 'End', beat: end.beat }]
}
/** The place that shows a wrong first beat best. */
export const clearest = (track) => places(track)[1].beat
