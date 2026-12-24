// Puts one mistake after the other into the KiCad files (only in memory) and looks whether check.ts finds it.
//   bun hardware/button-board/test.ts
import { check, load, type Input } from './check.ts'

const good = load(), swap = (s: string, a: string | RegExp, b: string) => { const out = s.replace(a, b); if (out === s) throw new Error(`nothing to change: ${a}`); return out }
const block = (s: string, start: RegExp) => { const i = s.search(start); if (i < 0) throw new Error(`not found: ${start}`); let d = 0, j = i; do { if (s[j] === '(') d++; if (s[j] === ')') d--; j++ } while (d); return s.slice(i, j) }
const board = (change: (s: string) => string): Input => ({ ...good, board: change(good.board) }), circuit = (change: (s: string) => string): Input => ({ ...good, circuit: change(good.circuit) })
const inPart = (s: string, ref: string, change: (p: string) => string) => { const i = s.indexOf(`(property "Reference" "${ref}"`), from = s.lastIndexOf('(footprint "', i), part = block(s.slice(from), /\(footprint "/); return s.slice(0, from) + swap(part, part, change(part)) + s.slice(from + part.length) }

const mistakes: [string, Input, RegExp][] = [
  ['two wires of the plug swapped on the board', board((s) => inPart(s, 'J1', (p) => p.replace('(net 1 "/PLAY_KEY")', '(net 9 "x")').replace('(net 2 "/CUE_KEY")', '(net 1 "/PLAY_KEY")').replace('(net 9 "x")', '(net 2 "/CUE_KEY")'))), /should be/],
  ['a piece of track missing', board((s) => swap(s, block(s, /\(segment\s+\(start 102\.5 84\.48\)/), '')), /in 2 pieces/],
  ['a via missing', board((s) => swap(s, block(s, /\(via\s+\(at/), '')), /in 2 pieces/],
  ['a track on the wrong layer', board((s) => swap(s, /(\(start 100 106\)\s+\(end 100 112\)\s+\(width 0\.5\)\s+\(layer ")F/, '$1B')), /pieces|at least/],
  ['a track too near another net', board((s) => swap(s, /\(end 97\.5 94\)/, '(end 99.4 94)')), /pieces|at least/],
  ['the light for Play turned round', board((s) => inPart(s, 'D2', (p) => p.replace('(net 5 "/GND")', '(net 9 "x")').replace('(net 3 "/PLAY_LIGHT")', '(net 5 "/GND")').replace('(net 9 "x")', '(net 3 "/PLAY_LIGHT")'))), /should be|wrong way/],
  ['a screw hole too near the edge', board((s) => inPart(s, 'H1', (p) => p.replace('(at 82.5 100)', '(at 80.9 100)'))), /edge/],
  ['a switch turned a quarter', board((s) => inPart(s, 'SW1', (p) => p.replace('(at 100 73.5)', '(at 100 73.5 90)'))), /clips/],
  ['print over the edge of the board', board((s) => swap(s, /\(center 0 0\)(\s+)\(end 3\.5 0\)([\s\S]*?)\(layer "B\.Fab"\)/, '(center 0 0)$1(end 3.5 0)$2(layer "B.SilkS")')), /print/],
  ['a net with the number of another one', board((s) => inPart(s, 'D1', (p) => p.replace('(net 5 "/GND")', '(net 3 "/GND")'))), /is called/],
  ['print over a hole', board((s) => inPart(s, 'SW2', (p) => p.replace('(start -2.3 -0.67)', '(start 1 -0.67)'))), /the print of SW2/],
  ['copper under a nut', board((s) => inPart(s, 'H2', (p) => p.replace('(at 117.5 100)', '(at 109 100)'))), /H2/],
  ['a gap in the edge of the board', board((s) => swap(s, block(s, /\(gr_line\s+\(start 107\.9 65\)/), '')), /edge of the board/],
  ['a hole of the library changed on the board', board((s) => inPart(s, 'SW1', (p) => p.replace('(drill 4)', '(drill 3.6)'))), /differ from the library/],
  ['the same uuid twice', board((s) => { const ids = [...s.matchAll(/\(uuid "([^"]+)"\)/g)].map((m) => m[1]!); return s.replace(ids[5]!, ids[6]!) }), /twice/],
  ['a wire missing in the circuit', circuit((s) => swap(s, block(s, /\(wire\s+\(pts\s+\(xy 68\.58 101\.6\)/), '')), /PLAY_LIGHT|loose/],
  ['a dot missing in the circuit', circuit((s) => { const d = block(s, /\(junction\s+\(at 165\.1 101\.6\)/); return swap(s, d, '').replace('(xy 143.51 101.6) (xy 165.1 101.6)', '(xy 143.51 101.6) (xy 165.1 101.7)') }), /GND|loose/],
  ['two names swapped in the circuit', circuit((s) => s.replace('(label "PLAY_KEY"', '(label "X"').replace('(label "CUE_KEY"', '(label "PLAY_KEY"').replace('(label "X"', '(label "CUE_KEY"')), /should be/],
  ['a light turned round in the circuit', circuit((s) => { const i = s.indexOf('(property "Reference" "D1"\n\t\t\t(at 139.7'), from = s.lastIndexOf('(mirror y)', i); return s.slice(0, from) + s.slice(from + 10) }), /should be|loose/],
  ['another symbol than in the library', { ...good, symbols: swap(good.symbols, '(length 3.81)', '(length 2.54)') }, /symbol library/],
  ['the Pico uses another pin for Play', { ...good, pins: good.pins && swap(good.pins, 'pin(2, 4, Use::Key(Button::Play)', 'pin(2, 4, Use::Key(Button::LoopIn)') }, /pin list/],
]
let bad = 0
const first = check(good); if (first.wrong.length) { console.error('✗ the files themselves are wrong:', first.wrong); process.exit(1) }
for (const [name, input, want] of mistakes) {
  if (name.startsWith('the Pico') && !input.pins) { console.log(`- not tried: ${name}`); continue }
  let wrong: string[]; try { wrong = check(input).wrong } catch (e) { wrong = [`stopped: ${(e as Error).message}`] }
  const hit = wrong.find((w) => want.test(w)); if (!hit) bad++
  console.log(hit ? `✓ found: ${name}  ->  ${hit.slice(0, 110)}` : `✗ MISSED: ${name}  (${wrong.join('; ').slice(0, 200) || 'no fault'})`)
}
process.exit(bad ? 1 : 0)
