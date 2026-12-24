// How much room a step has on its page. write.ts lays the page out with it, and draw.py makes the numbers in a picture large enough to read on paper.
import { STEPS, type Step } from './steps.ts'
import { STOPS } from './stops.ts'
export const firstStep = (no: number) => { const s = STEPS.find((x) => x.stop?.includes(no)); if (!s) throw new Error(`No step names stop ${no}`); return s.id }
export const opens = (s: Step) => STEPS.find((x) => x.id.split('.')[0] === s.id.split('.')[0]) === s
const letters = (s: Step) => [...(s.round ?? []), ...s.do, ...s.good, ...s.back].join('').length
/** The first step that names a stop shows all of it. More than one of these, many stops, or a long text leave less room for the picture. */
export const tight = (s: Step) => { const stops = (s.stop ?? []).map((n) => STOPS.find((x) => x.no === n)!), full = stops.filter((x) => firstStep(x.no) === s.id); return full.length > 1 || stops.length > 2 || (opens(s) && stops.length > 0) || (full.length > 0 && letters(s) > 1050) }
/** How high and how wide a picture may be on A4, in mm. Two pictures stand side by side. */
export const TALL = { one: 112, two: 70, tight: 62, tightTwo: 62 }, WIDE = { one: 182, two: 90 }
export const tall = (s: Step) => s.also ? (tight(s) ? TALL.tightTwo : TALL.two) : tight(s) ? TALL.tight : TALL.one
export const wide = (s: Step) => s.also ? WIDE.two : WIDE.one
