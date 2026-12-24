// Reads the KiCad files as they are on disk: lists, positions, copper and nets. Knows nothing about this board.
export type X = string | X[]
export type P = [number, number]
/** A round-cornered shape: the points of a convex shape, made thicker by r. One point is a disc, two are a track. */
export type Shape = { pts: P[]; r: number }
export type Pad = { ref: string; no: string; at: P; type: string; shape: Shape; size: P; angle: number; hole?: Shape; layers: string[]; net: string; kind: string }
export type Mark = { layer: string; kind: 'line' | 'circle' | 'text'; pts: P[]; r: number; width: number; text: string; size: number; angle: number; left: boolean; mirror: boolean; owner: string }
export type Footprint = { ref: string; value: string; lib: string; layer: string; at: P; angle: number; path: string; pads: Pad[]; marks: Mark[] }
export type Track = { a: P; b: P; width: number; layer: string; net: string }
export type Via = { at: P; size: number; drill: number; net: string }

export function parse(text: string): X[] {
  const top: X[] = [], stack: X[][] = [top]
  for (const [t, quoted] of text.matchAll(/"((?:[^"\\]|\\.)*)"|[()]|[^\s()"]+/g)) {
    if (t === '(') { const l: X[] = []; stack.at(-1)!.push(l); stack.push(l) }
    else if (t === ')') { stack.pop(); if (!stack.length) throw new Error('one ) too many') }
    else stack.at(-1)!.push(quoted === undefined ? t : quoted.replace(/\\n/g, '\n').replace(/\\(.)/g, '$1'))
  }
  if (stack.length !== 1) throw new Error(`${stack.length - 1} ) missing`)
  return top[0] as X[]
}
export const all = (x: X[], name: string) => x.filter((v): v is X[] => Array.isArray(v) && v[0] === name)
export const one = (x: X[], name: string) => all(x, name)[0]
export const str = (x: X[], name: string, i = 1) => String(one(x, name)?.[i] ?? '')
export const num = (x: X[], name: string, i = 1) => Number(one(x, name)?.[i] ?? 0)
const pt = (x: X[] | undefined): P => [Number(x?.[1] ?? 0), Number(x?.[2] ?? 0)]
const property = (x: X[], name: string) => String(all(x, 'property').find((p) => p[1] === name)?.[2] ?? '')

/** KiCad turns against the clock, with y pointing down. */
export function turn([x, y]: P, deg: number): P {
  const a = (deg * Math.PI) / 180, c = Math.cos(a), s = Math.sin(a)
  return [+(x * c + y * s).toFixed(6), +(-x * s + y * c).toFixed(6)]
}
const add = (a: P, b: P): P => [a[0] + b[0], a[1] + b[1]]

function shapeOf(kind: string, [w, h]: P, at: P, angle: number): Shape {
  if (kind === 'circle') return { pts: [at], r: w / 2 }
  if (kind === 'oval') { const r = Math.min(w, h) / 2, d: P = w > h ? [w / 2 - r, 0] : [0, h / 2 - r]; return { pts: [add(at, turn([-d[0], -d[1]], angle)), add(at, turn(d, angle))], r } }
  return { pts: ([[-w / 2, -h / 2], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2]] as P[]).map((p) => add(at, turn(p, angle))), r: 0 }
}
function arc(a: P, m: P, b: P): P[] {
  const d = 2 * (a[0] * (m[1] - b[1]) + m[0] * (b[1] - a[1]) + b[0] * (a[1] - m[1])), sq = (p: P) => p[0] ** 2 + p[1] ** 2
  const c: P = [(sq(a) * (m[1] - b[1]) + sq(m) * (b[1] - a[1]) + sq(b) * (a[1] - m[1])) / d, (sq(a) * (b[0] - m[0]) + sq(m) * (a[0] - b[0]) + sq(b) * (m[0] - a[0])) / d]
  const r = Math.hypot(a[0] - c[0], a[1] - c[1]), at = (p: P) => Math.atan2(p[1] - c[1], p[0] - c[0]), T = 2 * Math.PI, A = at(a), way = (p: P) => (at(p) - A + 2 * T) % T
  const end = way(m) < way(b) ? way(b) : way(b) - T
  return [a, ...Array.from({ length: 7 }, (_, i): P => { const t = A + (end * (i + 1)) / 8; return [c[0] + r * Math.cos(t), c[1] + r * Math.sin(t)] }), b]
}
function marks(x: X[], prefix: string, at: P, angle: number, owner: string): Mark[] {
  const go = (p: P) => add(at, turn(p, angle)), out: Mark[] = []
  const base = (v: X[]) => ({ layer: str(v, 'layer'), width: num(one(v, 'stroke') ?? [], 'width'), text: '', size: 0, angle: 0, left: false, mirror: false, owner, r: 0 })
  for (const v of all(x, `${prefix}_line`)) out.push({ ...base(v), kind: 'line', pts: [go(pt(one(v, 'start'))), go(pt(one(v, 'end')))] })
  for (const v of all(x, `${prefix}_arc`)) out.push({ ...base(v), kind: 'line', pts: arc(pt(one(v, 'start')), pt(one(v, 'mid')), pt(one(v, 'end'))).map(go) })
  for (const v of all(x, `${prefix}_poly`)) { const pts = all(one(v, 'pts')!, 'xy').map((p) => go(pt(p))); out.push({ ...base(v), kind: 'line', pts: [...pts, pts[0]!] }) }
  for (const v of all(x, `${prefix}_circle`)) { const c = pt(one(v, 'center')), e = pt(one(v, 'end')); out.push({ ...base(v), kind: 'circle', pts: [go(c)], r: Math.hypot(e[0] - c[0], e[1] - c[1]) }) }
  for (const v of all(x, `${prefix}_text`)) {
    const e = one(v, 'effects')!, j = one(e, 'justify') ?? []
    out.push({ ...base(v), kind: 'text', pts: [go(pt(one(v, 'at')))], text: String(v[1]), size: num(one(e, 'font')!, 'size'), angle: num(v, 'at', 3), left: j.includes('left'), mirror: j.includes('mirror') })
  }
  return out
}
export function readPads(x: X[], ref: string, at: P, angle: number): Pad[] {
  return all(x, 'pad').map((p) => {
    const a = one(p, 'at')!, own = Number(a[3] ?? 0), here = add(at, turn(pt(a), angle)), size = pt(one(p, 'size')), d = one(p, 'drill')
    const kind = String(p[3])
    return { ref, no: String(p[1]), type: String(p[2]), at: here, size, angle: own, kind, shape: shapeOf(kind, size, here, own), hole: d ? { pts: [here], r: Number(d[1]) / 2 } : undefined, layers: (one(p, 'layers') ?? []).slice(1).map(String), net: str(p, 'net', 2) }
  })
}
export type Board = { x: X[]; nets: string[]; parts: Footprint[]; tracks: Track[]; vias: Via[]; marks: Mark[]; thick: number }
export function readBoard(text: string): Board {
  const x = parse(text), nets = all(x, 'net').map((v) => String(v[2])), name = (v: X[]) => nets[Number(str(v, 'net'))] ?? ''
  const parts = all(x, 'footprint').map((f): Footprint => {
    const a = one(f, 'at')!, at = pt(a), angle = Number(a[3] ?? 0), ref = property(f, 'Reference')
    return { ref, value: property(f, 'Value'), lib: String(f[1]), layer: str(f, 'layer'), at, angle, path: str(f, 'path'), pads: readPads(f, ref, at, angle), marks: marks(f, 'fp', at, angle, ref) }
  })
  return {
    x, nets, parts, thick: num(one(x, 'general')!, 'thickness'), marks: marks(x, 'gr', [0, 0], 0, ''),
    tracks: all(x, 'segment').map((s) => ({ a: pt(one(s, 'start')), b: pt(one(s, 'end')), width: num(s, 'width'), layer: str(s, 'layer'), net: name(s) })),
    vias: all(x, 'via').map((v) => ({ at: pt(one(v, 'at')), size: num(v, 'size'), drill: num(v, 'drill'), net: name(v) })),
  }
}

// ---- the circuit: follow the wires from pin to pin
export type Circuit = { nets: Map<string, string[]>; symbols: { ref: string; lib: string; id: string; footprint: string; value: string }[]; loose: string[] }
export function readCircuit(text: string): Circuit {
  const x = parse(text), lib = new Map(all(one(x, 'lib_symbols')!, 'symbol').map((s) => [String(s[1]), s]))
  const symbols: Circuit['symbols'] = [], pins: { name: string; at: P }[] = []
  for (const s of all(x, 'symbol')) {
    const ref = property(s, 'Reference'), a = one(s, 'at')!, at = pt(a), angle = Number(a[3] ?? 0), of = lib.get(str(s, 'lib_id')), flip = str(s, 'mirror')
    if (!of) throw new Error(`${ref} uses a symbol that is not in the file`)
    symbols.push({ ref, lib: str(s, 'lib_id'), id: str(s, 'uuid'), footprint: property(s, 'Footprint'), value: property(s, 'Value') })
    for (const unit of all(of, 'symbol')) for (const p of all(unit, 'pin')) {
      let [px, py] = pt(one(p, 'at')); py = -py // symbols are drawn with y up, the sheet with y down
      if (flip === 'y') px = -px; if (flip === 'x') py = -py
      pins.push({ name: `${ref}.${str(p, 'number')}`, at: add(at, turn([px, py], angle)) })
    }
  }
  const wires = all(x, 'wire').map((w) => all(one(w, 'pts')!, 'xy').map(pt) as [P, P]), dots = all(x, 'junction').map((j) => pt(one(j, 'at')))
  const labels = all(x, 'label').map((l) => ({ name: '/' + String(l[1]), at: pt(one(l, 'at')) }))
  const group = joiner(wires.length), same = (a: P, b: P) => Math.hypot(a[0] - b[0], a[1] - b[1]) < 1e-3, on = (p: P, w: [P, P]) => far(p, w[0], w[1]) < 1e-3
  wires.forEach((w, i) => wires.forEach((v, j) => { if (j > i && w.some((p) => v.some((r) => same(p, r)))) group.join(i, j) }))
  for (const d of dots) { const hit = wires.flatMap((w, i) => (on(d, w) ? [i] : [])); hit.slice(1).forEach((i) => group.join(hit[0]!, i)) }
  const nets = new Map<string, string[]>(), loose: string[] = [], nameOf = new Map<number, string>()
  for (const l of labels) { const i = wires.findIndex((w) => on(l.at, w)); if (i < 0) loose.push(`label ${l.name}`); else { const g = group.of(i); if (nameOf.has(g) && nameOf.get(g) !== l.name) loose.push(`${nameOf.get(g)} and ${l.name} are one wire`); nameOf.set(g, l.name) } }
  for (const p of pins) {
    const i = wires.findIndex((w) => w.some((e) => same(e, p.at)))
    if (i < 0) { loose.push(p.name); continue }
    const name = nameOf.get(group.of(i)) ?? 'no name'; nets.set(name, [...(nets.get(name) ?? []), p.name].sort())
  }
  wires.forEach((w, i) => w.forEach((e) => { if (!pins.some((p) => same(p.at, e)) && !wires.some((v, j) => j !== i && v.some((r) => same(r, e))) && !dots.some((d) => same(d, e))) loose.push(`end of a wire at ${e}`) }))
  return { nets, symbols, loose }
}

// ---- groups and distances
export function joiner(n: number) {
  const up = Array.from({ length: n }, (_, i) => i), of = (i: number): number => (up[i] === i ? i : (up[i] = of(up[i]!)))
  return { of, join: (a: number, b: number) => { up[of(a)] = of(b) } }
}
export function far(p: P, a: P, b: P) {
  const dx = b[0] - a[0], dy = b[1] - a[1], l = dx * dx + dy * dy, t = l ? Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l)) : 0
  return Math.hypot(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy)
}
const sides = (s: Shape): [P, P][] => (s.pts.length === 1 ? [[s.pts[0]!, s.pts[0]!]] : s.pts.length === 2 ? [[s.pts[0]!, s.pts[1]!]] : s.pts.map((p, i) => [p, s.pts[(i + 1) % s.pts.length]!]))
const cross = (a: P, b: P, c: P) => (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
export function inside(p: P, pts: P[]) {
  let hit = false
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) { const a = pts[i]!, b = pts[j]!; if (a[1] > p[1] !== b[1] > p[1] && p[0] < ((b[0] - a[0]) * (p[1] - a[1])) / (b[1] - a[1]) + a[0]) hit = !hit }
  return hit
}
/** Free room between two shapes. Zero or less: they touch. */
export function gap(a: Shape, b: Shape) {
  let d = Infinity
  if ((a.pts.length > 2 && inside(b.pts[0]!, a.pts)) || (b.pts.length > 2 && inside(a.pts[0]!, b.pts))) d = 0
  for (const [p, q] of sides(a)) for (const [r, s] of sides(b)) {
    if (cross(p, q, r) * cross(p, q, s) < 0 && cross(r, s, p) * cross(r, s, q) < 0) d = 0
    d = Math.min(d, far(p, r, s), far(q, r, s), far(r, p, q), far(s, p, q))
  }
  return d - a.r - b.r
}
/** The edge of the board as one closed line. */
export function outline(b: Board): P[] {
  const left = b.marks.filter((m) => m.layer === 'Edge.Cuts').map((m) => m.pts), line = [...(left.shift() ?? [])]
  const near = (a: P, c: P) => Math.hypot(a[0] - c[0], a[1] - c[1]) < 1e-3
  while (left.length) {
    const end = line.at(-1)!, i = left.findIndex((p) => near(p[0]!, end) || near(p.at(-1)!, end))
    if (i < 0) throw new Error(`the edge of the board has a gap at ${end}`)
    const [p] = left.splice(i, 1); line.push(...(near(p![0]!, end) ? p! : [...p!].reverse()).slice(1))
  }
  if (!line.length || !near(line[0]!, line.at(-1)!)) throw new Error('the edge of the board is not closed')
  return line.slice(0, -1)
}
