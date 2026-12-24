// The beat lines of one track. Only calculations: nothing here draws or stores.
//
// A place in a track is a number of beats from the start: 0 is the first kick, 16.5 is halfway between two kicks.
// A grid says where the lines are:
//   parts   [{ from, one }]  from beat `from` on, beat `one` is a first beat, and each fourth one before and after it.
//                            Nearly every track has one part. A break with two extra beats gives a second part.
//   ms      how much too late (+) or too early (-) the lines are against the kick
//   tempo   1, or 2 when there are twice as many lines, or .5 when there are half as many

export const mod = (n, m) => ((n % m) + m) % m
export const copy = (g) => ({ ms: g.ms, tempo: g.tempo, parts: g.parts.map((p) => ({ ...p })) })
export const partAt = (g, beat) => { let hit = g.parts[0]; for (const p of g.parts) if (p.from <= beat + 1e-6) hit = p; return hit }
/** How many beats of the music lie between two red lines. */
export const barLength = (g) => 4 / g.tempo

/** The first beat (red line) that is closest to this place. */
export function nearestOne(g, beat) {
  const p = partAt(g, beat), bar = barLength(g)
  return p.one + Math.round((beat - p.one) / bar) * bar
}
/** 1, 2, 3 or 4: what the grid calls the beat at this place. */
export function countAt(g, beat) {
  const p = partAt(g, beat)
  return Math.floor(mod((beat - p.one) * g.tempo + 1e-6, 4)) + 1
}
/** All lines between two places: [{ beat, count }]. `count` 1 is a red line. `beat` already contains the shift in ms. */
export function lines(g, from, to, bpm) {
  const out = [], step = 1 / g.tempo, late = g.ms * bpm / 60000
  g.parts.forEach((p, i) => {
    const a = Math.max(from - late, i ? p.from : -Infinity), b = Math.min(to - late, g.parts[i + 1]?.from ?? Infinity)
    for (let k = Math.ceil((a - p.one) / step - 1e-6); p.one + k * step < b - 1e-6; k++) out.push({ beat: p.one + k * step + late, count: mod(k, 4) + 1 })
  })
  return out
}

/** Moves every first beat by whole beats. +1 puts the red line one beat later. */
export function shift(g, beats) {
  const n = copy(g)
  for (const p of n.parts) p.one += beats
  return n
}
/** Makes this beat a first beat, in the whole track. The other parts move with it. */
export const setOne = (g, beat) => shift(g, Math.round(beat) - nearestOne(g, Math.round(beat)))
/** Makes this beat a first beat from here on. What comes before stays. */
export function setOneFrom(g, beat) {
  const n = copy(g), b = Math.round(beat)
  n.parts = n.parts.filter((p) => p.from < b)
  if (!n.parts.length) n.parts = [{ from: 0, one: b }]
  else n.parts.push({ from: b, one: b })
  return n
}
export const nudge = (g, ms) => ({ ...copy(g), ms: Math.round((g.ms + ms) * 10) / 10 })
export const setTempo = (g, tempo) => ({ ...copy(g), tempo })

/** Do two grids put their red lines in the same places? Up to 5 ms apart counts as the same. */
export function same(a, b, beats, bpm) {
  if (Math.abs(a.ms - b.ms) > 5 || a.tempo !== b.tempo) return false
  const cuts = [...new Set([0, ...a.parts.map((p) => p.from), ...b.parts.map((p) => p.from)])].filter((c) => c < beats - 8).sort((x, y) => x - y)
  // Two parts may start a few beats apart and still give the same red lines, so look a little after each cut.
  return cuts.every((c, i) => { const end = cuts[i + 1] ?? beats; if (end - c < 8) return true; const at = c + (end - c) / 2; return mod(partAt(a, at).one - partAt(b, at).one, barLength(a)) === 0 })
}
