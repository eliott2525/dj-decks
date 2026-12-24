// The board as numbers for the 3D check: outline, holes and places, read from the KiCad file.
// Middle of the board (100, 100 in KiCad) = 0,0. x to the right, y away from the DJ, as in hardware/player.
//   bun hardware/button-board/shape.ts
import { outline, readBoard, type P } from './kicad.ts'
import { load } from './check.ts'
import { HEIGHT } from './wiring.ts'

export function shape(text = load().board) {
  const b = readBoard(text), to = ([x, y]: P): P => [+(x - 100).toFixed(4), +(100 - y).toFixed(4)]
  const area = (ref: string, layer: string) => { const m = b.parts.find((p) => p.ref === ref)!.marks.filter((v) => v.layer === layer && v.kind === 'line' && v.pts.length === 5)[0]!, q = m.pts.map(to); return [Math.min(...q.map((p) => p[0])), Math.max(...q.map((p) => p[0])), Math.min(...q.map((p) => p[1])), Math.max(...q.map((p) => p[1]))] }
  const at = (ref: string) => to(b.parts.find((p) => p.ref === ref)!.at), parts = (end: string) => b.parts.filter((p) => p.lib.endsWith(end)).map((p) => p.ref)
  return {
    height: HEIGHT, thick: b.thick, outline: outline(b).map(to),
    holes: [...b.parts.flatMap((p) => p.pads.filter((v) => v.hole).map((v) => ({ of: p.ref, at: to(v.at), r: v.hole!.r }))), ...b.vias.map((v) => ({ of: 'via', at: to(v.at), r: v.drill / 2 }))],
    keys: Object.fromEntries(parts('Key_MX_socket_LED').map((r) => [r, { at: at(r), turned: b.parts.find((p) => p.ref === r)!.angle, legs: b.parts.find((p) => p.ref === r)!.pads.filter((v) => v.hole?.r === 1.5).map((v) => to(v.at)), socket: area(r, 'B.Fab'), pads: b.parts.find((p) => p.ref === r)!.pads.filter((v) => v.no).map((v) => { const q = v.shape.pts.map(to); return [Math.min(...q.map((p) => p[0])), Math.max(...q.map((p) => p[0])), Math.min(...q.map((p) => p[1])), Math.max(...q.map((p) => p[1]))] }) }])),
    lights: Object.fromEntries(parts('Light_1206').map((r) => [r, area(r, 'F.Fab')])),
    plug: { body: area('J1', 'B.Fab'), pins: b.parts.find((p) => p.ref === 'J1')!.pads.map((v) => to(v.at)) },
    screws: parts('Screw_M3').map(at),
    around: b.marks.filter((m) => m.layer === 'Dwgs.User' && m.kind !== 'text').map((m) => ({ pts: m.pts.map(to), r: m.r })), // what the drawing says about the player. fit.py compares it with the model
  }
}
if (import.meta.main) console.log(JSON.stringify(shape()))
