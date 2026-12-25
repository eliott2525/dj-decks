// Checks the KiCad files without KiCad: the wiring, the copper, the distances and the edge.
//   bun hardware/button-board/check.ts
// It does not replace KiCad's own two checks (ERC and DRC). What those found stands in README.md.
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { all, gap, joiner, one, outline, parse, readBoard, readCircuit, readPads, str, type P, type Pad, type Shape, type X } from './kicad.ts'
import { FILES, WIRES } from './wiring.ts'

export type Input = { board: string; circuit: string; symbols: string; footprints: Record<string, string>; pins?: string }
export const LIMIT = { copper: 0.3, hole: 0.3, edge: 0.5, holes: 0.5, holeEdge: 0.8, screw: 0.5 } // copper, hole, edge and holes also stand in button-board.kicad_pro

export function check(f: Input) {
  const wrong: string[] = [], need = (ok: unknown, what: string) => { if (!ok) wrong.push(what) }
  const b = readBoard(f.board), c = readCircuit(f.circuit), pads = b.parts.flatMap((p) => p.pads), size: Record<string, number> = {}
  const least = (key: string, v: number, limit: number, what: () => string) => { size[key] = Math.min(size[key] ?? Infinity, +v.toFixed(3)); need(v >= limit - 1e-6, `${what()}: ${v.toFixed(2)}, at least ${limit}`) }

  // 1. the files fit together
  for (const [name, text] of Object.entries({ board: f.board, circuit: f.circuit })) {
    const ids = [...text.matchAll(/\(uuid "([^"]+)"\)/g)].map((m) => m[1]!)
    need(new Set(ids).size === ids.length, `${name}: the same uuid twice`); need(ids.every((i) => /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(i)), `${name}: a uuid with a wrong shape`)
  }
  const layers = new Set(all(one(b.x, 'layers')!.slice(1).map((l) => ['l', ...(l as X[])]) as X[], 'l').map((l) => String(l[2])))
  for (const l of [...pads.flatMap((p) => p.layers), ...b.tracks.map((t) => t.layer), ...b.marks.map((m) => m.layer), ...b.parts.flatMap((p) => p.marks.map((m) => m.layer))]) need(l.startsWith('*.') || layers.has(l), `unknown layer ${l}`)
  const inFile = JSON.stringify(all(one(parse(f.circuit), 'lib_symbols')!, 'symbol').map((s) => [String(s[1]).split(':')[1], ...s.slice(2)])), inLib = JSON.stringify(all(parse(f.symbols), 'symbol').map((s) => [...s]).map((s) => s.slice(1)))
  need(inFile === inLib, 'the symbols in the circuit differ from the symbol library')
  need(c.symbols.map((s) => s.ref).sort().join() === b.parts.map((p) => p.ref).sort().join(), 'the circuit and the board have different parts')
  for (const p of b.parts) {
    const s = c.symbols.find((v) => v.ref === p.ref); if (!s) continue
    need(p.path === `/${s.id}`, `${p.ref}: the board points to another symbol`); need(p.lib === s.footprint, `${p.ref}: other footprint in the circuit`); need(p.value === s.value, `${p.ref}: other value in the circuit`)
    const lib = f.footprints[p.lib.split(':')[1]!]
    if (!lib) { need(false, `${p.ref}: no footprint ${p.lib} in the library`); continue }
    const back = p.layer === 'B.Cu', key = (v: Pad, flip: boolean) => [v.no, v.type, v.kind, v.at[0].toFixed(3), ((flip ? -1 : 1) * v.at[1]).toFixed(3), v.size, v.hole?.r ?? 0, v.layers.map((l) => (flip ? l.replace(/^[FB]\./, (m) => (m === 'F.' ? 'B.' : 'F.')) : l))].join(' ')
    const own = all(b.x, 'footprint').find((v) => all(v, 'property').some((r) => r[1] === 'Reference' && r[2] === p.ref))!
    need(readPads(parse(lib), p.ref, [0, 0], 0).map((v) => key(v, back)).join('\n').replace(/-0\.000/g, '0.000') === readPads(own, p.ref, [0, 0], 0).map((v) => key(v, false)).join('\n').replace(/-0\.000/g, '0.000'), `${p.ref}: its pads differ from the library`)
  }

  const named = new Map(all(b.x, 'net').map((v) => [String(v[1]), String(v[2])]))
  for (const m of f.board.matchAll(/\(net (\d+) "([^"]*)"\)/g)) if (named.get(m[1]!) !== m[2]) { need(false, `net ${m[1]} is called ${m[2]} on a pad and ${named.get(m[1]!)} in the list`); break }
  // 2. the wiring: table = circuit = board
  need(!c.loose.length, `loose in the circuit: ${c.loose.join(', ')}`)
  for (const w of WIRES) {
    const want = [`J1.${w.contact}`, ...w.on].sort().join(), have = (c.nets.get(w.net) ?? []).join(), copper = pads.filter((p) => p.net === w.net).map((p) => `${p.ref}.${p.no}`).sort().join()
    need(have === want, `circuit, ${w.net}: ${have || 'nothing'}, should be ${want}`); need(copper === want, `board, ${w.net}: ${copper || 'nothing'}, should be ${want}`)
    if (f.pins && w.gp !== null) need(new RegExp(`pin\\(${w.gp}, \\d+, Use::${w.use.replace(/[()]/g, '\\$&')}`).test(f.pins), `${w.name}: the pin list of the Pico has something else on GP${w.gp}`)
  }
  need(c.nets.size === WIRES.length, `the circuit has ${c.nets.size} nets, not ${WIRES.length}`)
  need(pads.every((p) => !p.no || p.net), 'a pad has no net')
  for (const p of b.parts.filter((v) => v.lib.endsWith('Light_1206'))) need(p.pads.find((v) => v.no === '1')?.net === '/GND', `${p.ref} is the wrong way round`)
  need(new Set(b.parts.filter((v) => v.lib.endsWith('Light_1206')).map((v) => v.angle)).size === 1, 'the two lights do not point the same way')
  for (const p of b.parts.filter((v) => v.lib.endsWith('Key_MX_socket_LED'))) need(p.angle % 180 === 0, `${p.ref} is turned a quarter: then the clips of the switch meet the holes of the stabilisers K13, and nothing holds it`)

  // 3. the copper: each net in one piece, and no two nets too close
  type Cu = { shape: Shape; layers: string[]; net: string; what: string; pad: string }
  const both = ['F.Cu', 'B.Cu'], on = (p: Pad) => both.filter((l) => p.layers.includes(l) || p.layers.includes('*.Cu'))
  const cu: Cu[] = [...pads.filter((p) => p.type !== 'np_thru_hole').map((p) => ({ shape: p.shape, layers: on(p), net: p.net, what: `${p.ref}.${p.no}`, pad: `${p.ref}.${p.no}` })),
    ...b.tracks.map((t) => ({ shape: { pts: [t.a, t.b], r: t.width / 2 }, layers: [t.layer], net: t.net, what: `track ${t.net} at ${t.a}`, pad: '' })), ...b.vias.map((v) => ({ shape: { pts: [v.at], r: v.size / 2 }, layers: both, net: v.net, what: `via at ${v.at}`, pad: '' }))]
  const g = joiner(cu.length), one_ = cu.map((k): Shape => ({ pts: k.shape.pts, r: k.pad ? k.shape.r : 0 })) // joined only if the middle of a track or via reaches it, as KiCad wants
  cu.forEach((p, i) => cu.forEach((q, j) => {
    if (j <= i || !p.layers.some((l) => q.layers.includes(l))) return
    const d = gap(p.shape, q.shape)
    if (p.net === q.net) { const ends = (k: number) => (cu[k]!.pad ? [] : cu[k]!.shape.pts); if ([...ends(i).map((e) => gap({ pts: [e], r: 0 }, one_[j]!)), ...ends(j).map((e) => gap({ pts: [e], r: 0 }, one_[i]!))].some((v) => v < 0.001)) g.join(i, j) }
    else least('between two nets', d, LIMIT.copper, () => `${p.what} and ${q.what}`)
  }))
  for (const w of WIRES) { const parts = new Set(cu.flatMap((k, i) => (k.net === w.net ? [g.of(i)] : []))); need(parts.size === 1, `the copper of ${w.net} is in ${parts.size} pieces`) }
  need(b.tracks.every((t) => t.width >= 0.4), 'a track is thinner than 0.4')

  // 4. holes and edge
  let edge: Shape[] = []
  try { const o = outline(b); edge = o.map((p, i) => ({ pts: [p, o[(i + 1) % o.length]!], r: 0 })) } catch (e) { need(false, (e as Error).message) }
  const holes = [...pads.filter((p) => p.hole).map((p) => ({ s: p.hole!, what: `${p.ref} hole at ${p.at}`, net: p.type === 'np_thru_hole' ? '' : p.net, screw: p.ref[0] === 'H' })), ...b.vias.map((v) => ({ s: { pts: [v.at], r: v.drill / 2 }, what: `via at ${v.at}`, net: v.net, screw: false }))]
  for (const k of cu) for (const e of edge) least('copper to edge', gap(k.shape, e), LIMIT.edge, () => `${k.what} and the edge`)
  holes.forEach((h, i) => {
    for (const k of cu) if (k.net !== h.net) least(h.screw ? 'copper to the nut of a screw' : 'copper to a hole', gap(k.shape, h.screw ? { pts: h.s.pts, r: 3.5 } : h.s), h.screw ? LIMIT.screw : LIMIT.hole, () => `${k.what} and ${h.what}`)
    holes.slice(i + 1).forEach((k) => least('hole to hole', gap(h.s, k.s), LIMIT.holes, () => `${h.what} and ${k.what}`))
    for (const e of edge) least('hole to edge', gap(h.s, e), h.net ? 0.5 : LIMIT.holeEdge, () => `${h.what} and the edge`)
  })

  // 5. room of the parts, side by side on one face, and text that lies on bare metal
  const rooms = b.parts.flatMap((p) => p.marks.filter((m) => m.layer.endsWith('.CrtYd')).map((m) => ({ ref: p.ref, layer: m.layer, m })))
  rooms.forEach((p, i) => rooms.slice(i + 1).forEach((q) => {
    if (p.layer !== q.layer || p.ref === q.ref) return
    const lines = (m: typeof p.m): Shape[] => (m.kind === 'circle' ? [{ pts: m.pts, r: m.r }] : m.pts.slice(1).map((v, k) => ({ pts: [m.pts[k]!, v], r: 0 })))
    const within = (a: typeof p.m, q2: typeof p.m) => { const [x, y] = a.pts[0]!; if (q2.kind === 'circle') return Math.hypot(x - q2.pts[0]![0], y - q2.pts[0]![1]) < q2.r; let hit = false; for (let k = 0, j = q2.pts.length - 1; k < q2.pts.length; j = k++) { const [xk, yk] = q2.pts[k]!, [xj, yj] = q2.pts[j]!; if (yk > y !== yj > y && x < ((xj - xk) * (y - yk)) / (yj - yk) + xk) hit = !hit } return hit }
    need(!within(p.m, q.m) && !within(q.m, p.m), `${p.ref} and ${q.ref} lie on top of each other on ${p.layer}`)
    least('room between parts', Math.min(...lines(p.m).flatMap((s) => lines(q.m).map((t) => gap(s, t)))), 0, () => `${p.ref} and ${q.ref} on ${p.layer}`)
  }))
  for (const [ref, m] of b.parts.flatMap((p) => p.marks.map((m) => [p.ref, m] as const)).filter(([, m]) => m.kind !== 'text' && m.layer.endsWith('.SilkS'))) {
    const around = m.kind === 'circle' ? Array.from({ length: 49 }, (_, k): P => [m.pts[0]![0] + m.r * Math.cos((k * Math.PI) / 24), m.pts[0]![1] + m.r * Math.sin((k * Math.PI) / 24)]) : m.pts
    for (const p of pads.filter((v) => v.hole || v.layers.includes(`${m.layer[0]}.Mask`))) least('print to bare metal or a hole', Math.min(...around.slice(1).map((v, k) => gap({ pts: [around[k]!, v], r: m.width / 2 }, p.hole && !p.no ? { pts: [p.at], r: p.hole.r } : p.shape))), 0.05, () => `the print of ${ref} and ${p.ref}.${p.no || 'hole'}`)
    for (const e of edge) least('print to edge', Math.min(...around.slice(1).map((v, k) => gap({ pts: [around[k]!, v], r: m.width / 2 }, e))), 0.2, () => `the print of ${ref} and the edge`)
  }
  for (const m of b.marks.filter((v) => v.kind === 'text' && v.layer.endsWith('.SilkS'))) {
    const rows = m.text.split('\n'), w = Math.max(...rows.map((r) => r.length)) * m.size * 0.95, h = rows.length * m.size * 1.6, x0 = m.left ? (m.mirror ? m.pts[0]![0] - w : m.pts[0]![0]) : m.pts[0]![0] - w / 2, y0 = m.pts[0]![1] - h / 2
    const s: Shape = { pts: [[x0, y0], [x0 + w, y0], [x0 + w, y0 + h], [x0, y0 + h]], r: 0 }, side = m.layer[0]!
    for (const p of pads.filter((v) => v.hole || v.layers.includes(`${side}.Mask`))) least('text to bare metal or a hole', gap(s, p.shape), 0.1, () => `the text "${rows[0]}" and ${p.ref}.${p.no || 'hole'}`)
    for (const e of edge) least('text to edge', gap(s, e), 0.2, () => `the text "${rows[0]}" and the edge`)
  }
  return { wrong, size, parts: b.parts.length, nets: c.nets.size, tracks: b.tracks.length, pinsCompared: !!f.pins }
}

export const here = import.meta.dir
export function load(): Input {
  const read = (n: string) => readFileSync(join(here, n), 'utf8'), root = join(here, '../..'), PINS = 'board/watch/src/pins.rs'
  const old = existsSync(join(root, PINS)) ? readFileSync(join(root, PINS), 'utf8') : Bun.spawnSync(['git', 'show', `ac811ae0:${PINS}`], { cwd: root, stderr: 'ignore' }).stdout.toString()
  return { board: read(FILES.board), circuit: read(FILES.circuit), symbols: read(FILES.symbols), footprints: Object.fromEntries(readdirSync(join(here, FILES.footprints)).map((n) => [n.replace('.kicad_mod', ''), read(`${FILES.footprints}/${n}`)])), pins: old || undefined }
}
if (import.meta.main) {
  const r = check(load())
  for (const [k, v] of Object.entries(r.size)) console.log(`  ${v.toFixed(2).padStart(6)} mm  ${k}`)
  console.log(r.pinsCompared ? '  The pins agree with the pin list of the Pico (pins.rs).' : '  NOT compared with the pin list of the Pico: pins.rs is not in this checkout.')
  if (r.wrong.length) { console.error(r.wrong.map((w) => `✗ ${w}`).join('\n')); process.exit(1) }
  console.log(`✓ ${r.parts} parts, ${r.nets} nets, ${r.tracks} pieces of track. This does not replace KiCad's own checks (ERC, DRC).`)
}
