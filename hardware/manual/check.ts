// Looks for mistakes in the manual: bun hardware/manual/check.ts. --only and --tapes are for its own test, see the end.
//   parts     every part is taken once, in the count of the lists, and is on the shopping list
//   drawings  every part of a step is in its drawing, drawn from the same model, with the right count
//   wires     every wire of the breadboard and of the plugs, followed from the pin table of the program to the part
//   cables    every cable is in the plan of the inside, with the same length and the same ends
//   steps     every step says which way round, what should happen and how to go back
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { PARTS } from '../inside/parts.ts'
import { STEPS, type Step } from './steps.ts'
import { STOPS } from './stops.ts'
import { BOARD, LINKS, NAMES, PLUGS, legHole, nets, type Bit } from './wiring.ts'
import { PINS } from './pins.ts'
import { ALL, MODEL, WHEEL } from './parts.ts'
import { BASKETS, TOOLS, sum } from './shop.ts'
import { flatDrawings } from './flat.ts'

const here = import.meta.dir
type World = { steps: Step[]; board: Bit[]; plugs: typeof PLUGS; links: typeof LINKS; baskets: typeof BASKETS; drawings: Record<string, string> }
const count = (l: [string, number][]) => { const m = new Map<string, number>(); for (const [id, n] of l) m.set(id, (m.get(id) ?? 0) + n); return m }
const before = (a: string, b: string) => { const [p, q] = a.split('.').map(Number), [r, s] = b.split('.').map(Number); return p - r || q - s }

export function faults(w: World): string[] {
  const bad: string[] = [], need = (ok: unknown, what: string) => { if (!ok) bad.push(what) }

  // ---- parts
  const taken = count(w.steps.flatMap((s) => s.take ?? [])), bought = count(w.baskets.flatMap((b) => b.lines.flatMap((l) => l.for)))
  for (const [id, p] of ALL) {
    need((taken.get(id) ?? 0) === p.count, `parts: ${id} ${p.name}: the lists say ${p.count}, the steps take ${taken.get(id) ?? 0}`)
    need((bought.get(id) ?? 0) === p.count, `parts: ${id} ${p.name}: the lists say ${p.count}, the shopping list has ${bought.get(id) ?? 0}`)
  }
  for (const id of [...taken.keys(), ...bought.keys()]) need(ALL.has(id), `parts: ${id} is on no list`)
  w.steps.forEach((s, i) => { for (const id of s.again ?? []) if (id !== '18') need(w.steps.slice(0, i + 1).some((x) => x.take?.some(([t]) => t === id)) || id === '1' || s.id === '4.1', `parts: step ${s.id} uses ${id} before a step took it`) })
  for (const b of w.baskets) for (const l of b.lines) for (const [id] of l.for) { const s = w.steps.find((x) => x.take?.some(([t]) => t === id)); need(!s || before(b.before, s.id) <= 0, `parts: basket ${b.no} brings ${id} after step ${s?.id}`) }
  for (const l of w.baskets.flatMap((b) => b.lines)) for (const [id] of l.for) if (/^[WABSTM]\d/.test(id) && l.price) { // prices of the wheel stand in its own list
    const row = WHEEL.split('\n').find((r) => r.split('|')[1]?.split(/,\s*/).map((x) => x.trim().split(' ')[0]).includes(id))
    if (row && /\d+[.,]\d\d? €|about \d+ €/.test(row)) { const m = row.match(/(?:(\d+) x )?(?:about )?(\d+(?:\.\d+)?) €/)!; need(Math.abs((+(m[1] ?? 1)) * +m[2] - l.price) < 0.005, `parts: price of ${id} is ${l.price}, the wheel's list says ${m[0]}`) }
  }

  // ---- drawings
  for (const s of w.steps) for (const [id, d] of [[s.id, s.draw], [`${s.id}b`, s.also]] as const) if (d === 'flat') need(w.drawings[id], `drawings: ${id} is missing`); else if (d) {
    const t = w.drawings[id]; if (!t) { bad.push(`drawings: ${id} is missing`); continue }
    need(t.includes(`data-model="${MODEL.model}"`), `drawings: ${id} was made from another model than out/parts.json. Run draw.py`)
    const flat = d.now.filter((k) => /^[A-Z]*\d+$/.test(k) || /^F\d+\.\d+$/.test(k)).map((k) => k.split('.')[0])
    for (const k of new Set(flat)) need((d.quiet ?? []).includes(k) || t.includes(`data-id="${k}"`), `drawings: ${id} says that it shows ${k}, but there is no label`)
  }
  for (const s of w.steps) {
    const t = `${w.drawings[s.id] ?? ''}${w.drawings[`${s.id}b`] ?? ''}`; if (!s.draw) continue
    for (const [id, n] of s.take ?? []) {
      const labels = [...t.matchAll(new RegExp(`data-id="${id}" data-count="(\\d+)"`, 'g'))].map((m) => +m[1])
      if (s.unseen?.includes(id)) { need(!labels.some((x) => x > 0), `drawings: step ${s.id} says ${id} can't be seen, but it is drawn`); continue }
      need(labels.length, `drawings: step ${s.id} takes ${id}, but no drawing of the step has it`)
      if (labels.length) need(Math.max(...labels) === n || MODEL.parts[id]?.module === 'cable', `drawings: step ${s.id} takes ${n} x ${id}, its drawing says ${Math.max(...labels)}`)
    }
  }

  // ---- wires on the breadboard: from each pin that the program uses to the part it must reach
  const net = nets(w.board), out = new Map(w.board.filter((b) => b.kind === 'out').map((b) => [b.to!, net(b.a)])), rail = { plus: net('T+1'), minus: net('T-1') }
  const parts = w.board.filter((b) => b.kind === 'part').map((b) => ({ what: b.what!, a: net(b.a), b: net(b.b!) }))
  const leg = (n: number) => net(legHole(n)), joins = (a: string, b: string, what: string) => parts.filter((p) => p.what === what && ((p.a === a && p.b === b) || (p.a === b && p.b === a))).length
  const uses = (n: string) => parts.filter((p) => p.a === n || p.b === n)
  need(leg(36) === rail.plus, 'wires: the + rail is not at pin 36 (3.3 V)'); need(leg(38) === rail.minus, 'wires: the - rail is not at ground'); need(rail.plus !== rail.minus, 'wires: + and - touch each other')
  need(net('B+1') === rail.plus && net('B-1') === rail.minus, 'wires: the lower rails are not joined with the upper ones')
  const legs = new Map<string, number[]>(); for (let n = 1; n <= 40; n++) legs.set(leg(n), [...(legs.get(leg(n)) ?? []), n])
  for (const [, l] of legs) need(l.length === 1, `wires: pins ${l.join(' and ')} of the Pico are joined`)
  for (const n of [30, 37, 39, 40]) need(!w.board.some((b) => [b.a, b.b].some((h) => h && !/^[TB]/.test(h) && net(h) === leg(n))), `wires: something is joined to pin ${n}, which stays empty`)
  for (const p of PINS.filter((x) => x.part || x.to)) {
    const to = NAMES[p.to]; if (!to) { if (!/^Test/.test(p.to) && p.to) bad.push(`wires: nobody uses ${p.to} (pin ${p.leg})`); continue }
    const end = out.get(to), at = leg(p.leg); if (!end) { bad.push(`wires: no wire is called ${to}`); continue }
    const through = p.part.match(/330 Ω in series/) || /light/.test(p.to)
    need(through ? joins(at, end, '330 Ω') === 1 : at === end, `wires: ${to} does not reach pin ${p.leg}${through ? ' through 330 Ω' : ''}`)
    const pull = p.part.match(/([\d.]+ kΩ) to 3\.3 V/)?.[1]
    if (pull) need(joins(at, rail.plus, pull) === 1, `wires: ${to} needs ${pull} between pin ${p.leg} and 3.3 V`)
    else if (/4\.7 kΩ and 100 nF to ground/.test(p.part)) need(joins(at, rail.minus, '4.7 kΩ') === 1, `wires: ${to} needs 4.7 kΩ to ground`)
    else need(!uses(at).some((x) => x.what.includes('kΩ')), `wires: ${to} has a resistor that the pin table does not know`)
    if (/100 nF/.test(p.part)) { const to2 = /pin 33/.test(p.part) ? leg(33) : rail.minus; need(joins(at, to2, '100 nF') === 1, `wires: ${to} needs 100 nF to its ground`) }
  }
  for (const [name, n] of [["Slider 1 and 1'", 33], ["Slider 3 and 3'", 35]] as const) need(out.get(name) === leg(n), `wires: ${name} does not reach pin ${n}`)
  for (const name of ['Ground of the keys', 'Browse C and push', 'Both lights -', 'Touch GND', 'Sensor GND']) need(out.get(name) === rail.minus, `wires: ${name} is not at ground`)
  need(out.get('Sensor 3.3') === rail.plus, 'wires: the sensor does not get 3.3 V')
  const values = new Map([['4.7 kΩ', 'E2'], ['2.2 kΩ', 'E3'], ['330 Ω', 'E4'], ['100 nF', 'E7']]), byStep = new Map<string, Map<string, number>>()
  for (const b of w.board) if (b.kind === 'part') { const m = byStep.get(b.step) ?? new Map(); const id = values.get(b.what!)!; m.set(id, (m.get(id) ?? 0) + 1); byStep.set(b.step, m) }
  for (const s of w.steps) for (const id of values.values()) { const a = byStep.get(s.id)?.get(id) ?? 0, t = s.take?.find(([x]) => x === id)?.[1] ?? 0; need(a === t, `wires: step ${s.id} takes ${t} x ${id}, its drawing has ${a}`) }
  const holes = w.board.flatMap((b) => [b.a, b.b]).filter((h): h is string => !!h && !/^[TB]/.test(h)); for (const h of new Set(holes)) need(holes.filter((x) => x === h).length === 1, `wires: two things in hole ${h}`)
  for (let n = 1; n <= 40; n++) need(!holes.includes(legHole(n)), `wires: hole ${legHole(n)} already holds pin ${n}`)

  // ---- the plugs in the box
  const seen = new Set<number>()
  for (const p of w.plugs) for (const [i, c] of p.contacts.entries()) {
    const n = +c.leg.split(' ')[0]; if (c.leg === 'GND') { need(/Ground/.test(c.is), `plugs: ${p.id} contact ${i + 1} is at ground but is called ${c.is}`); continue }
    if (n === 36) { need(c.is === '3.3 V', `plugs: ${p.id} contact ${i + 1} gets 3.3 V but is called ${c.is}`); continue }
    if (n === 33 || n === 35) continue
    const pin = PINS.find((x) => x.leg === n); need(!seen.has(n), `plugs: pin ${n} is on two contacts`); seen.add(n)
    if (!pin?.to) { bad.push(`plugs: ${p.id} contact ${i + 1} uses pin ${n}, which the program leaves free`); continue }
    const alike: Record<string, RegExp> = { 'Track 1': /Tempo track 1/, 'Track 2': /Tempo track 2/, Select: /select/, Clock: /clock/, 'Data out': /data out/, 'Data in': /data in/, Hand: /Hand on/, Power: /Power of the touch/, '4 beat': /^4 beat/, '8 beat': /^8 beat/, 'Loop out': /^Loop out/, 'Play light +': /Play light/, 'Cue light +': /Cue light/ }
    need((alike[c.is] ?? new RegExp(`^${c.is}$`)).test(pin.to), `plugs: ${p.id} contact ${i + 1} is called ${c.is}, but pin ${n} is ${pin.to}`)
    need(/330 Ω/.test(c.leg) === (/330 Ω in series/.test(pin.part) || /light/.test(pin.to)), `plugs: ${p.id} contact ${i + 1}: 330 Ω is wrong or missing`)
  }
  for (const p of PINS) if (NAMES[p.to]) need(seen.has(p.leg), `plugs: ${p.to} (pin ${p.leg}) is on no plug`)

  // ---- cables
  const plan = JSON.parse(readFileSync(join(here, '../inside/out/placement.json'), 'utf8')).boxes['9-inch-test-card-inside'].cables as { no: number; id: string; from: string; to: string; cableIs: number }[]
  const END: Record<string, RegExp> = { computer: /computer/, 'sound card': /sound card/, 'button board': /control board/, screen: /screen/, 'sound sockets': /sound socket/, 'cable of the hub': /hub/, supply: /supply/ }
  for (const l of w.links) {
    need(PARTS.some((p) => `${p.no}` === l.no), `cables: no part ${l.no}`)
    for (const s of [l.desk, l.box]) if (s) need(w.steps.some((x) => x.id === s), `cables: ${l.name} names step ${s}, which does not exist`)
    if (!l.cad) continue
    const c = plan.find((x) => x.id === l.cad); if (!c) { bad.push(`cables: the plan of the inside has no cable "${l.cad}"`); continue }
    need(`${c.no}` === l.no && `${c.cableIs}` === l.long, `cables: ${l.name} is number ${l.no} and ${l.long} long here, number ${c.no} and ${c.cableIs} in the plan`)
    for (const [mine, theirs] of [[l.from, c.from], [l.to, c.to]]) { const known = Object.entries(END).find(([k]) => mine.toLowerCase().startsWith(k)); need(known?.[1].test(theirs) || known?.[1].test(c.from) || known?.[1].test(c.to), `cables: ${l.name} ends at ${mine}, the plan says ${theirs}`) }
  }
  for (const c of plan) if (c.no !== 13 && c.no !== 23) need(w.links.some((l) => l.cad === c.id || (/^sound/.test(c.id) && /^sound/.test(l.cad))), `cables: nobody lays "${c.id}"`)

  // ---- steps
  const ids = w.steps.map((s) => s.id); need(new Set(ids).size === ids.length, 'steps: a number is used twice')
  ids.forEach((id, i) => { if (i) need(before(ids[i - 1], id) < 0, `steps: ${id} comes after ${ids[i - 1]}`) })
  const NO_WAY = ['1.10', '1.11', '2.9', '3.11', '4.1', '5.5', '6.3'], NO_DRAWING = ['1.11', '2.9', '2.10', '3.11', '5.5'] // nothing new is joined there, or it repeats earlier steps; tests without a new part
  for (const s of w.steps) {
    need(s.do.length && s.good.length && s.back.length, `steps: ${s.id} has no work, no result or no way back`)
    need(s.round?.length || NO_WAY.includes(s.id), `steps: ${s.id} does not say which way round`)
    need(w.drawings[s.id] || NO_DRAWING.includes(s.id), `steps: ${s.id} has no drawing`)
    for (const n of s.stop ?? []) need(STOPS.some((x) => x.no === n), `steps: ${s.id} names stop ${n}, which does not exist`)
    for (const tool of s.tools ?? []) { const t = TOOLS.filter((x) => x.is.test(tool)); need(t.length, `steps: ${s.id} needs "${tool}", which is on no list of tools`); need(!t.length || t.some((x) => before(x.from, s.id) <= 0), `steps: ${s.id} needs "${tool}" before the list of tools brings it`) }
    const text = [...(s.round ?? []), ...s.do, ...s.good, ...s.back].join(' ')
    for (const [, id] of text.matchAll(/\b([WABSTMCKFE]\d{1,2})\b/g)) if (!['C1', 'C2'].includes(id) || s.id !== '3.2') need(ALL.has(id), `steps: ${s.id} names ${id}, which is no part`)
    for (const [, id] of text.matchAll(/step (\d\.\d+)/g)) need(ids.includes(id), `steps: ${s.id} names step ${id}, which does not exist`)
    for (const [, n] of text.matchAll(/stops? (\d+)/g)) need(s.stop?.includes(+n) || s.id === '4.10', `steps: ${s.id} speaks of stop ${n} but does not show it`)
  }
  for (const s of STOPS) { need(w.steps.some((x) => x.stop?.includes(s.no)), `steps: nobody shows stop ${s.no}`); need(s.unknown && s.answer && s.free, `steps: stop ${s.no} is not complete`) }
  return bad
}

/** Every drawing by its name: the flat ones as they are made now, the 3D ones from their files. */
export function world(): World {
  const dir = join(here, 'out/drawings'), drawings: Record<string, string> = existsSync(dir) ? Object.fromEntries(readdirSync(dir).filter((f) => f.endsWith('.svg')).map((f) => [f.slice(0, -4), readFileSync(join(dir, f), 'utf8')])) : {}
  return { steps: STEPS, board: BOARD, plugs: PLUGS, links: LINKS, baskets: BASKETS, drawings: { ...drawings, ...flatDrawings() } }
}

/** Mistakes put in on purpose. The check has to find each one, or it is worth nothing. */
export const TRAPS: [string, RegExp, (w: World) => void][] = [
  ['one screw too few in a step', /steps take 15/, (w) => { w.steps.find((s) => s.id === '4.3')!.take!.find(([i]) => i === 'F1')![1] = 3 }],
  ['a part forgotten on the shopping list', /shopping list has 0/, (w) => { const b = w.baskets.find((x) => x.before === '3.3')!; b.lines = b.lines.slice(1) }],
  ['a basket that comes too late', /brings T4 after step/, (w) => { w.baskets.find((x) => x.before === '3.1')!.before = '3.5' }],
  ['Play on the wrong pin', /Play does not reach pin 4/, (w) => { w.board.find((b) => b.to === 'Play')!.a = 'b3' }],
  ['a resistor to the wrong rail', /Cue needs 4\.7 kΩ/, (w) => { w.board.find((b) => b.kind === 'part' && b.a === 'a5')!.b = 'B-5' }],
  ['the red wire at 5 V', /pin 40, which stays empty|\+ rail is not at pin 36/, (w) => { w.board.find((b) => b.step === '2.1' && b.b === 'T+5')!.a = 'j1' }],
  ['MISO and MOSI swapped', /Sensor MISO does not reach/, (w) => { const [a, b] = ['Sensor MISO', 'Sensor MOSI'].map((t) => w.board.find((x) => x.to === t)!); [a.a, b.a] = [b.a, a.a] }],
  ['the slider at the + rail', /Slider 3 and 3' does not reach pin 35/, (w) => { w.board.find((b) => b.a === 'j6')!.b = 'T+20' }],
  ['two contacts of a plug swapped', /P4 contact 5/, (w) => { const c = w.plugs.find((p) => p.id === 'P4')!.contacts; [c[4].leg, c[5].leg] = [c[5].leg, c[4].leg] }],
  ['a light without its resistor', /330 Ω is wrong or missing/, (w) => { w.plugs.find((p) => p.id === 'P2')!.contacts[0].leg = '19' }],
  ['a cable that the box does not know', /no cable "sound 9"/, (w) => { w.links.find((l) => l.no === '6')!.cad = 'sound 9' }],
  ['a drawing of an older model', /another model/, (w) => { w.drawings['4.3'] = w.drawings['4.3'].replace(/data-model="\w+"/, 'data-model="old"') }],
  ['a part that the drawing hides', /takes F17/, (w) => { w.drawings['4.5b'] = w.drawings['4.5b'].replace('data-id="F17"', 'data-id="X"') }],
  ['a step without a way back', /4\.6 has no work/, (w) => { w.steps.find((s) => s.id === '4.6')!.back = [] }],
  ['a tool that is on no list', /needs "a hammer"/, (w) => { w.steps.find((s) => s.id === '3.8')!.tools!.push('a hammer') }],
  ['a tool that comes too late', /needs "calliper" before/, (w) => { w.steps.find((s) => s.id === '3.3')!.tools = ['calliper'] }],
  ['a cable that no step makes', /23 .*steps take 6/, (w) => { w.steps.find((s) => s.id === '3.6')!.take = w.steps.find((s) => s.id === '3.6')!.take!.filter(([i]) => i !== '23') }],
  ['a stop that nobody shows', /nobody shows stop 6/, (w) => { w.steps.find((s) => s.id === '3.6')!.stop = [] }],
]

if (import.meta.main) {
  const bad = faults(world()); for (const b of bad) console.log(b)
  let missed = 0
  for (const [what, find, spoil] of TRAPS) { const w = structuredClone(world()); spoil(w); if (!faults(w).some((f) => find.test(f))) { missed++; console.log(`the check does not see: ${what}`) } }
  const w = world(), cost = w.baskets.reduce((t, b) => t + sum(b.lines), 0)
  console.log(`${w.steps.length} steps, ${ALL.size - 1} part numbers, ${w.board.length} pieces on the breadboard, ${w.plugs.reduce((t, p) => t + p.contacts.length, 0)} contacts, ${w.links.length} cables, €${cost.toFixed(2)} of known prices. ${bad.length} faults. ${TRAPS.length - missed} of ${TRAPS.length} planted mistakes found.`)
  process.exit(bad.length || missed ? 1 : 0)
}
