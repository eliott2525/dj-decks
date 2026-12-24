// What a control does at each place, in words and numbers. The formulas are the rules 2, 11, 12, 22, 31, 41 and 61 to 66 of
// mixer/SPEC.md. The sound itself never uses this file.
const clamp = (x, a, b) => Math.min(b, Math.max(a, x))
export const middle = (v) => Math.sign(v) * clamp((Math.abs(v) - .02) / .97, 0, 1)
export const slide = (v) => clamp((v - .01) / .98, 0, 1)
/** The volume of a knob with a middle, in dB. `most` is the right end. */
export function knobDb(v, most, least = 0) {
  const p = middle(v)
  if (p >= 0) return p * most
  const x = 1 + p, slope = most / 4 * Math.LN10 / 20, r = x * (1 + (1 - slope) * (1 - x))
  return 80 * Math.log10(least + (1 - least) * r)
}
const minus = (s) => s.replace('-', '\u2212')
export const db = (x) => x === -Infinity || x < -99 ? 'off' : Math.abs(x) < .05 ? '0 dB' : minus(`${x > 0 ? '+' : ''}${x.toFixed(1)} dB`)
export const hz = (x) => `${(x >= 1000 ? Math.round(x / 100) * 100 : x >= 100 ? Math.round(x / 10) * 10 : Math.round(x)).toLocaleString('en')} Hz`
export function filterWords(v) {
  const p = middle(v), way = clamp((Math.abs(p) - .08) / .92, 0, 1)
  if (!p) return 'off'
  return p < 0 ? `less over ${hz(20000 * (80 / 20000) ** way)}` : `less under ${hz(20 * 500 ** way)}`
}
export const sliderDb = (v) => 40 * Math.log10(slide(v))
export const seconds = (v) => .4 * 20 ** slide(v)
export const amountWords = (v) => {
  const p = slide(v)
  if (!p) return 'none'
  return p <= .5 ? db(40 * Math.log10(2 * p)) : p < 1 ? `track ${db(40 * Math.log10(2 - 2 * p))}` : 'effect only'
}
