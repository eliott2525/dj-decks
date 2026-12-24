// Every part of the player by its number: name and count. Nothing is written down twice:
//   1 to 31             hardware/inside/parts.ts (the plan of the inside)
//   W A B S T M         prototypes/wheel/PARTS.md (the wheel)
//   C K F               the CAD model, through out/parts.json, which draw.py writes
//   E                   here: what only the breadboard and the soldering need
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { PARTS } from '../inside/parts.ts'
import { source } from './pins.ts'

export type Part = { id: string; name: string; count: number }
const file = join(import.meta.dir, 'out/parts.json')
if (!existsSync(file)) throw new Error('out/parts.json is missing. Run draw.py first.')
export const MODEL = JSON.parse(readFileSync(file, 'utf8')) as { model: string; revision: string; parts: Record<string, { name: string; count: number; module: string; source: string; note: string }> }
export const WHEEL = source('prototypes/wheel/PARTS.md', 'a245d106')

const E: Part[] = [
  { id: 'E1', name: 'Breadboard, 830 holes', count: 1 }, { id: 'E2', name: 'Resistor 4.7 kΩ', count: 11 }, { id: 'E3', name: 'Resistor 2.2 kΩ', count: 1 }, { id: 'E4', name: 'Resistor 330 Ω', count: 3 },
  { id: 'E5', name: 'Green light, 5 mm', count: 1 }, { id: 'E6', name: 'Yellow light, 5 mm', count: 1 }, { id: 'E7', name: 'Capacitor 100 nF', count: 3 }, { id: 'E8', name: 'Jumper wires, 40', count: 1 },
  { id: 'E9', name: 'JST XH plugs and contacts, set', count: 1 }, { id: 'E10', name: 'Glue sheets 3M 468MP, set', count: 1 },
  { id: 'E11', name: 'Jumper wires, pin to socket, set', count: 1 }, { id: 'E12', name: 'Clip for the folded flat cable', count: 1 },
]
/** How many of a wheel part: its row in PARTS.md says it for one number or for a few ("B4, T6 | 4, 4"). */
function wheelCount(id: string): number {
  for (const row of WHEEL.split('\n')) {
    const [, ids = '', many = ''] = row.split('|').map((c) => c.trim()), list = ids.split(/,\s*/), at = list.indexOf(id)
    if (at >= 0 && /^\d+(, \d+)*$/.test(many)) { const n = many.split(/,\s*/).map(Number); return n[at] ?? n[0] / (n.length === 1 ? list.length : 1) }
  }
  return id === 'T5' ? 4 : 1 // made parts: one each. The table says "4 spacers" for T5 in words
}
const tidy = (s: string) => s.replace(/^((Upper|Lower) bearing \d+), .*/, '$1').replace(/^(Corner block, \w+) (left|right)$/, '$1').replace(/^Stabiliser under .*/, 'Stabiliser for a wide cap').replace(/ with a nut/, ' + nut').replace(/^Screws /, 'Screw ').replace(/^Spacers /, 'Spacer ')
export const ALL: Map<string, Part> = new Map()
for (const p of PARTS) if (![18, 27, 28].includes(p.no)) ALL.set(`${p.no}`, { id: `${p.no}`, name: p.name, count: Number(p.count) })
for (const [id, p] of Object.entries(MODEL.parts)) {
  if (/^([CKF]\d+|20b)$/.test(id)) ALL.set(id, { id, name: tidy(p.name), count: p.count })
  if (/^[WABSTM]\d+$/.test(id) && id !== 'S3') ALL.set(id, { id, name: tidy(p.name), count: id === 'A2' || id === 'A3' ? 1 : wheelCount(id) }) // S3 is the chip on the board S2
}
for (const p of E) ALL.set(p.id, p)
ALL.set('18', { id: '18', name: 'The whole wheel, from part 3', count: 0 }) // a name for the finished module, not a thing to take
export const nameOf = (id: string) => { const p = ALL.get(id); if (!p) throw new Error(`No part ${id}`); return p.name }
