// Does it all fit? Measures the free space between every two things in the box, the room for every plug and hand, and the length and bends of every cable.
//   bun hardware/inside/check.ts          (seven seconds) all six boxes, the lowest height that works, and mistakes that the check must find
//   bun hardware/inside/check.ts 9        only one screen, with the tightest places
import { add, apart, distance, len, solids, span, sub, type Solid, type V } from './geometry.ts'
import { BODY, build, FLOOR, lifted, LIFT, type Box, type Choice, type Hole, type ScreenSize, type Sound } from './model.ts'

export const RULE = { parts: 2, rooms: 0.3, cable: 0.5, cables: 0 } // least free space in mm
export const PLUG = 14 // this much of a cable may lie in or against the part that it plugs into, at that end only, and never more than a third of the cable
type Thing = { short?: [Solid[], Solid[], Solid[]]; id: string; group: string; what: 'part' | 'case' | 'room' | 'cable'; list: Solid[]; through: string[]; gap?: number; ends?: string[]; free?: string[] }
export type Pair = { a: string; b: string; mm: number; need: number }

/** `quick`: stop at the first fault, for searches. */
export function check(box: Box, quick = false) {
  const make = (prims: Parameters<typeof solids>[0][]) => prims.flatMap((p) => solids(p, box.B.frames))
  const things: Thing[] = [ // a cable is measured twice: whole, and without its two ends for the parts that it is plugged into
    ...box.shell.map((p): Thing => ({ id: p.id, group: p.group, what: 'case', list: make(p.prims), through: [], ...(p.gap ? { gap: p.gap } : {}) })),
    ...box.parts.map((p): Thing => ({ id: p.id, group: p.group, what: 'part', list: make(p.prims), through: p.through ?? [], ...(p.gap !== undefined ? { gap: p.gap } : {}) })),
    ...box.rooms.map((p): Thing => ({ id: p.id, group: p.group, what: 'room', list: make(p.prims), through: p.through ?? [] })),
    ...box.cables.map((c): Thing => ({ id: c.id, group: `cable ${c.id}`, what: 'cable', list: make([{ wire: c.points, r: c.r }]), short: [[1, 0], [0, 1], [1, 1]].map(([a, b]) => make([{ wire: middle(c.points, a! * plugEnd(c), b! * plugEnd(c)), r: c.r }])) as [Solid[], Solid[], Solid[]], through: [], ends: c.ends, ...(c.free ? { free: c.free } : {}) })),
  ]
  const pairs: Pair[] = []
  const need = (a: Thing, b: Thing): number | null => {
    const w = [a.what, b.what]
    if (a.group === b.group || (a.what === 'case' && b.what === 'case')) return null
    if (a.through.includes(b.id) || b.through.includes(a.id)) return null
    for (const [c, o] of [[a, b], [b, a]] as const) if (c.what === 'cable' && c.free?.includes(o.id)) return null
    if (w[0] === 'cable' && w[1] === 'cable') return RULE.cables
    if (w.includes('cable')) return w.includes('room') ? null : RULE.cable // a cable may cross the room of a plug or a hand: it moves
    if (w.includes('room')) return w[0] === w[1] ? 0 : RULE.rooms
    return Math.min(a.gap ?? RULE.parts, b.gap ?? RULE.parts)
  }
  for (let i = 0; i < things.length; i++) for (let j = i + 1; j < things.length; j++) {
    const a = things[i]!, b = things[j]!, n = need(a, b)
    if (n === null) continue
    let mm = quick ? n + 0.01 : 25
    const part = (x: Thing, y: Thing) => { const e = x.ends ? plugged(x.ends, y) : -1; return e < 0 ? x.list : x.short![e]! }
    for (const p of part(a, b)) for (const q of part(b, a)) if (apart(p, q) < mm) mm = Math.min(mm, distance(p, q))
    if (quick) { if (mm < n - 1e-6) return { wrong: [`${a.id} and ${b.id}`], pairs }; continue }
    if (mm < 25) pairs.push({ a: a.id, b: b.id, mm, need: n })
  }
  pairs.sort((p, q) => p.mm - p.need - (q.mm - q.need))
  const wrong = pairs.filter((p) => p.mm < p.need - 1e-6).map((p) => `${p.a} and ${p.b}: ${p.mm <= 0 ? 'they collide' : `only ${p.mm.toFixed(1)} apart, not ${p.need}`}`)

  // Cables: long enough, and no bend tighter than its rule.
  for (const c of box.cables) {
    if (c.tight < c.bend - 1e-6) wrong.push(`${c.id}: the corners leave room for a bend of ${c.tight.toFixed(1)}, not ${c.bend}`)
    if (c.length + c.extra > c.have) wrong.push(`${c.id}: needs ${Math.ceil(c.length + c.extra)} mm, and the cable has ${c.have}`)
  }
  if (box.flat.length > box.flat.have) wrong.push(`flat cable: needs ${Math.ceil(box.flat.length)} mm, and the cable has ${box.flat.have}`)

  // The box must open with every cable of a sheet still plugged in, or nobody can reach the plugs.
  for (const o of opening(box)) if (!o.enough) wrong.push(`${o.id}: too short to open the ${o.sheet}, it stops at ${o.by} ${o.sheet === 'field sheet' ? 'mm' : 'degrees'}`)

  wrong.push(...comesOff(box), ...hangs(box), ...holesFit(box), ...spare(box))

  // Holes in the floor and the back wall: apart from each other, from the feet, and inside the plate.
  const B = box.B, half = (h: Hole) => ('d' in h.shape ? [h.shape.d / 2, h.shape.d / 2] : [h.shape.w / 2, h.shape.h / 2]) as [number, number]
  const feet = [-1, 1].flatMap((s) => [B.wallFront - 20, B.wallBack + 20].map((z) => [s * (B.w / 2 - 34), z] as const))
  for (const where of ['floor', 'back wall', 'screen sheet', 'field sheet'] as const) {
    const list = box.holes.filter((h) => h.in === where)
    list.forEach((h, i) => {
      const [w, d] = half(h)
      for (const o of list.slice(i + 1)) { const gap = between(h, o); if (gap < 1.6) wrong.push(`holes "${h.id}" and "${o.id}" in the ${where}: ${gap.toFixed(1)} mm of metal between them`) }
      if (Math.abs(h.at[0]) + w > B.inner - 1) wrong.push(`hole "${h.id}" is too near the side`)
      if (where === 'floor') for (const [x, z] of feet) if (Math.hypot(Math.max(0, Math.abs(h.at[0] - x) - w), Math.max(0, Math.abs(h.at[1] - z) - d)) < 11 + ('d' in h.shape ? 2 : 0)) wrong.push(`hole "${h.id}" is under a foot`)
    })
  }
  for (const u of box.underFloor) for (const [x, z] of feet) if (x > u.x[0] - 11 && x < u.x[1] + 11 && z > u.z[0] - 11 && z < u.z[1] + 11) wrong.push('the strap under the floor runs into a foot')
  // USB: every plug has its own socket.
  const sockets = Object.values(box.places.usb).map((p) => p.map((v) => v.toFixed(1)).join()); if (new Set(sockets).size !== sockets.length) wrong.push('two plugs in one USB socket')
  return { wrong, pairs }
}

/** How much of each end of a cable counts as plug. */
export const plugEnd = (c: { length: number }) => Math.min(PLUG, c.length / 3)
/** Which end of a cable goes into this thing: 0 the first, 1 the last, 2 both, -1 none. `ends`: what the first end plugs into, then what the last one does. */
export function plugged(ends: string[], y: { id: string; group: string }): number {
  const first = ends[0] === y.id || ends[0] === y.group, last = ends.slice(1).some((e) => e === y.id || e === y.group)
  return first && last ? 2 : first ? 0 : last ? 1 : -1
}
/** A line without its first `a` and its last `b` mm. */
export function middle(points: V[], a: number, b: number): V[] {
  const drop = (list: V[], cut: number): V[] => { if (!cut) return list; let left = cut; for (let i = 1; i < list.length; i++) { const d = sub(list[i]!, list[i - 1]!), l = len(d); if (l > left) return [add(list[i - 1]!, d, left / l), ...list.slice(i)]; left -= l } return [] }
  const one = drop(points, a); return one.length ? drop([...one].reverse(), b).reverse() : []
}

/** Metal between two holes. A round hole counts as round. */
function between(a: Hole, b: Hole) {
  const size = (h: Hole) => ('d' in h.shape ? { w: 0, h: 0, r: h.shape.d / 2 } : { w: h.shape.w / 2, h: h.shape.h / 2, r: 0 }), p = size(a), q = size(b)
  return Math.hypot(Math.max(0, Math.abs(a.at[0] - b.at[0]) - p.w - q.w), Math.max(0, Math.abs(a.at[1] - b.at[1]) - p.h - q.h)) - p.r - q.r
}

/** Everything must stand on something. Follows what touches what, from the case to every piece of every part. */
export function hangs(box: Box): string[] {
  const LOOSE = ['joint in the cable of the hub'] // held by a cable tie on a base
  const all = [...box.shell.map((p) => ({ ...p, at: p.id })), ...box.parts].flatMap((p) => p.prims.flatMap((q) => solids(q, box.B.frames)).map((s, i) => ({ id: p.id, group: p.group, at: p.at, through: ('through' in p && p.through) || [], s, i, held: p.at === p.id })))
  // One piece holds another when they touch: in one part, in one group, or a part and what carries it. The hub lies on the strap with 0.5 of tape.
  const holds = (a: (typeof all)[number], b: (typeof all)[number]) => (a.id === b.id || a.group === b.group || b.at === a.id || (b.at.includes('sheet') && b.through.includes(a.id))) && apart(a.s, b.s) < 0.6 && distance(a.s, b.s) < (a.id === b.id ? 0.05 : 0.6)
  const next = all.filter((p) => p.held)
  while (next.length) { const a = next.pop()!; for (const b of all) if (!b.held && holds(a, b)) { b.held = true; next.push(b) } }
  return [...new Set(all.filter((p) => !p.held && !LOOSE.includes(p.id) && p.id !== 'flat cable').map((p) => `${p.id}: a piece of it hangs in the air`))]
}

/** Every hole has its part behind it, and every part that passes a plate or is screwed to it has its hole. */
export function holesFit(box: Box): string[] {
  const wrong: string[] = [], B = box.B, slab = { floor: [BODY.foot, FLOOR], 'back wall': [B.wallBack, B.rear], 'screen sheet': [-BODY.sheet, 0], 'field sheet': [-BODY.sheet, 0] } as const
  // On a plate, a place has two numbers, and `deep` goes through the plate.
  const on = (where: Hole['in']) => (v: V): { a: number; b: number; deep: number } => { if (where === 'back wall') return { a: v[0], b: v[1], deep: v[2] }; if (where === 'floor') return { a: v[0], b: v[2], deep: v[1] }
    const f = B.frames[where === 'screen sheet' ? 'screen' : 'field']!, c = Math.cos(f.tilt * (Math.PI / 180)), s = Math.sin(f.tilt * (Math.PI / 180)), y = v[1] - f.y, z = v[2] - f.z; return { a: v[0], b: -y * s + z * c, deep: y * c + z * s } }
  for (const where of ['floor', 'back wall', 'screen sheet', 'field sheet'] as const) {
    const plate = box.shell.find((q) => q.id === where)!.prims.flatMap((q) => solids(q, B.frames)), to = on(where), [d0, d1] = slab[where], holes = box.holes.filter((h) => h.in === where)
    const inside = (h: Hole, a: number, b: number) => ('d' in h.shape ? Math.hypot(a - h.at[0], b - h.at[1]) <= h.shape.d / 2 + 0.02 : Math.abs(a - h.at[0]) <= h.shape.w / 2 + 0.02 && Math.abs(b - h.at[1]) <= h.shape.h / 2 + 0.02)
    const pieces = box.parts.flatMap((p) => p.prims.flatMap((q) => solids(q, B.frames, 48).map((s) => { const l = s.pts.map(to), lim = (k: 'a' | 'b' | 'deep') => [Math.min(...l.map((x) => x[k])), Math.max(...l.map((x) => x[k]))] as const; return { p, meets: plate.some((w) => distance(w, s) <= 0), rod: 'rod' in q ? q.rod[0] : 0, l, a: lim('a'), b: lim('b'), deep: lim('deep') } })))
    // 1. What goes through the plate goes through a hole of its own number. The sizes of the music sockets are guesses, so there only the middle counts. The controls get their openings from the case.
    for (const x of pieces) if (x.meets && x.deep[0] < d1 - 0.1 && x.deep[1] > d0 + 0.1 && x.p.group !== 'controls' && !(where === 'screen sheet' && x.p.id === 'screen' && x.deep[1] < -0.6)) {
      const own = holes.filter((h) => h.no === x.p.no), mid = [(x.a[0] + x.a[1]) / 2, (x.b[0] + x.b[1]) / 2] as const
      if (x.p.id === 'music sockets' ? !own.some((h) => Math.hypot(h.at[0] - mid[0], h.at[1] - mid[1]) < 0.2) : !own.some((h) => (x.rod ? inside(h, mid[0] + x.rod, mid[1]) && inside(h, mid[0] - x.rod, mid[1]) && inside(h, mid[0], mid[1] + x.rod) && inside(h, mid[0], mid[1] - x.rod) : x.l.every((q) => inside(h, q.a, q.b))))) wrong.push(`${x.p.id}: no hole in the ${where} where it goes through`)
    }
    // 2. Behind every hole is a piece of its part, and a round spacer stands with its middle on the hole.
    for (const h of holes) if (h.no && h.no !== 4) {
      const hit = pieces.filter((x) => x.p.no === h.no || (h.no === 22 && x.p.id === 'computer spacers')).filter((x) => x.a[0] <= h.at[0] && x.a[1] >= h.at[0] && x.b[0] <= h.at[1] && x.b[1] >= h.at[1] && x.deep[0] < d1 + 15 && x.deep[1] > d0 - 15)
      if (!hit.length) wrong.push(`hole "${h.id}" in the ${where}: nothing of part ${h.no} is there`)
      else if ('d' in h.shape && h.shape.d < 4 && !hit.some((x) => x.rod || (x.a[0] <= h.at[0] - 2.2 && x.a[1] >= h.at[0] + 2.2 && x.b[0] <= h.at[1] - 2.2 && x.b[1] >= h.at[1] + 2.2))) wrong.push(`hole "${h.id}" in the ${where} is too near the edge of part ${h.no}`)
      else for (const x of hit) if (x.rod && x.rod < 6 && Math.hypot((x.a[0] + x.a[1]) / 2 - h.at[0], (x.b[0] + x.b[1]) / 2 - h.at[1]) > 0.1) wrong.push(`hole "${h.id}" in the ${where} is beside the middle of ${x.p.id}`)
    }
    // 3. Every part that is fixed to this plate has a hole for it, and every spacer its own.
    for (const p of box.parts) if (p.at === where && p.group !== 'controls' && !['hub', 'cooler', 'computer', 'sound card', 'flat cable', 'small sound card', 'tall spacers', 'joint in the cable of the hub', 'screen', 'music sockets'].includes(p.id)) {
      const mine = holes.filter((h) => h.no === p.no), posts = pieces.filter((x) => x.p === p && x.rod && x.rod < 4 && (where.includes('sheet') ? x.deep[1] > d0 - 0.1 && x.deep[1] < d0 + 0.1 : x.deep[0] < d1 + 0.1 && x.deep[0] > d1 - 0.1))
      if (!mine.length) wrong.push(`${p.id}: no hole in the ${where} to fix it`)
      for (const x of posts) if (!mine.some((h) => Math.hypot((x.a[0] + x.a[1]) / 2 - h.at[0], (x.b[0] + x.b[1]) / 2 - h.at[1]) < 0.1)) wrong.push(`${p.id}: a spacer without a hole in the ${where}`)
    }
    // 4. A cable through the back wall passes the middle of its hole, because its plug must pass first.
    if (where === 'back wall') for (const c of box.cables) if (c.points[0]![2] < d0) { const h = holes.find((o) => o.no === c.no); if (!h || Math.hypot(h.at[0] - c.points[0]![0], h.at[1] - c.points[0]![1]) > 0.5) wrong.push(`${c.id}: does not pass the middle of its hole in the back wall`) }
  }
  // 5. Written down apart from the model, so that a forgotten, moved or too small hole is noticed: how many holes each part needs, and what must fit through.
  const MANY: [number, Hole['in'], number][] = [[22, 'floor', 4], [16, 'floor', 4], [24, 'floor', 1], [7, 'back wall', 6], [4, 'back wall', 1], [15, 'back wall', 2], [12, 'screen sheet', 4], [9, 'screen sheet', 1], [13, 'screen sheet', 2], [18, 'field sheet', 5], ...(box.choice.sound === 'card inside' ? [[25, 'floor', 4], [5, 'back wall', 1]] as [number, Hole['in'], number][] : [])]
  for (const [no, where, n] of MANY) { const have = box.holes.filter((h) => h.no === no && h.in === where).length; if (have !== n) wrong.push(`part ${no} needs ${n} holes in the ${where} and has ${have}`) }
  const THROUGH: [string, number, number][] = [['power cable', 12.3, 7.3], ['USB-A for music', 16.3, 9.5], ['USB-C for music', 13, 7]] // the plug of the supply, and the two loose sockets as they look on the photo
  for (const [id, w, d] of THROUGH) { const h = box.holes.find((q) => q.id === id); if (h && !('d' in h.shape) && (h.shape.w < w + 0.4 || h.shape.h < d + 0.4)) wrong.push(`hole "${id}" is too small for ${w} x ${d}`) }
  const wheel = box.holes.find((h) => h.id === 'wheel'); for (const h of box.holes) if (wheel && h.no === 18 && h !== wheel && (Math.abs(Math.abs(h.at[0] - wheel.at[0]) - 76) > 0.1 || Math.abs(Math.abs(h.at[1] - wheel.at[1]) - 76) > 0.1)) wrong.push(`hole "${h.id}" is not where team 01 has its screw`)
  for (const x of box.parts.find((p) => p.id === 'music sockets')!.prims.flatMap((q) => solids(q, B.frames))) { const top = Math.max(...x.pts.map((v) => on('screen sheet')(v).deep)); if (Math.abs(top) > 0.5) wrong.push(`music sockets: they end ${top.toFixed(1)} from the metal, not level with it`) }
  if (box.caps.length !== 10) wrong.push(`${box.caps.length} caps in the list, not 10`)
  return [...new Set(wrong)]
}

/** Cable that is too long needs a place that it can reach, and that is big enough. Only for the box with the test sound card. */
export function spare(box: Box): string[] {
  if (box.choice.sound !== 'card inside') return []
  const wrong: string[] = [], rooms = box.rooms.filter((r) => r.holds)
  for (const c of [...box.cables, { id: 'flat cable', have: box.flat.have, length: box.flat.length, extra: 0, no: 10, points: box.flat.line, r: 1 }]) {
    const left = c.have - c.length - c.extra
    if (left <= 40 || c.no === 4) continue // a short rest hides in the bends. The power cable is long on the outside
    const r = rooms.find((q) => q.holds!.includes(c.id)); if (!r) { wrong.push(`${c.id}: ${Math.round(left)} mm too long, and no place for it`); continue }
    const list = r.prims.flatMap((q) => solids(q, box.B.frames)), away = Math.min(...solids({ wire: c.points, r: 0 }, box.B.frames).flatMap((w) => list.map((q) => distance(w, q))))
    if (2 * Math.max(0, away) > left) wrong.push(`${c.id}: its place for spare cable is ${Math.round(away)} mm away, and only ${Math.round(left)} mm are left to go there and back`)
  }
  { const layers = Math.ceil((box.flat.have - box.flat.length) / 45); if (layers > 6) wrong.push(`flat cable: ${layers} layers of spare cable, and there is room for 6`) }
  for (const r of rooms) { const size = r.prims.reduce((v, q) => v + ('box' in q ? q.box[0] * q.box[1] * q.box[2] : 0), 0), full = box.cables.filter((c) => r.holds!.includes(c.id)).reduce((v, c) => v + Math.max(0, c.have - c.length - c.extra) * (2 * c.r) ** 2, 0)
    const wide = Math.min(...r.prims.map((q) => ('box' in q ? Math.min(q.box[0], q.box[2]) : 0))), roll = Math.max(0, ...box.cables.filter((c) => r.holds!.includes(c.id) && c.have - c.length - c.extra > 40).map((c) => 2 * (c.bend + c.r)))
    if (roll > wide) wrong.push(`${r.id}: a roll is ${roll} wide, and the place only ${wide}`)
    if (full > size / 4) wrong.push(`${r.id}: ${Math.round((100 * full) / size)} % full, more than a quarter`) }
  return wrong
}

/** The heights of the front edge at which everything fits, in steps of 0.5 mm, around the one we propose. */
export function heights(choice: Choice): number[] {
  const at = build(choice).front, fits = (front: number) => !check(build({ ...choice, front }), true).wrong.length
  if (!fits(at)) return []
  let lo = at, hi = at
  while (lo > at - 12 && fits(lo - 0.5)) lo -= 0.5
  while (hi < at + 12 && fits(hi + 0.5)) hi += 0.5
  return [lo, hi]
}

/** How far each sheet comes up with its cables still plugged in: mm for the field sheet, degrees for the screen sheet. */
export function opening(box: Box) {
  const list = box.cables.filter((c) => c.on).map((c) => ({ id: c.id, sheet: c.on!.sheet, there: c.on!.end === 'first' ? c.points[0]! : c.points.at(-1)!, here: c.on!.end === 'first' ? c.points.at(-1)! : c.points[0]!, free: c.have - c.extra }))
  list.push({ id: 'flat cable', sheet: 'screen sheet', there: box.flat.socket, here: box.flat.dsi, free: box.flat.have - 10 })
  return list.map((c) => {
    const step = c.sheet === 'field sheet' ? 5 : 1, most = c.sheet === 'field sheet' ? 300 : 110
    let by = 0
    while (by < most && len(sub(lifted(box.B, c.sheet, c.there, by + step), c.here)) <= c.free) by += step
    return { id: c.id, sheet: c.sheet, by, enough: by >= (c.sheet === 'field sheet' ? LIFT.field : LIFT.screen) }
  })
}

/**
 * Moves the sheets as somebody opens the box, and looks whether anything on them hits what stays behind.
 * The field sheet goes straight up. Then the screen sheet goes 5 mm square off, over the two music sockets, and turns around its back edge.
 */
export function comesOff(box: Box): string[] {
  const list = [...box.shell, ...box.parts].map((p) => ({ id: p.id, at: p.id.endsWith(' sheet') ? p.id : p.at, through: p.through ?? [], list: p.prims.flatMap((q) => solids(q, box.B.frames)) })), wrong: string[] = []
  const a = BODY.screenTilt * (Math.PI / 180), off: V = [0, 5 * Math.cos(a), 5 * Math.sin(a)]
  const go = { 'field sheet': Array.from({ length: LIFT.field / 4 }, (_, i) => (p: V): V => lifted(box.B, 'field sheet', p, 4 * (i + 1))), 'screen sheet': [0, 5, 10, 15, 20, 25, 30, 35, 40, 45, 50].map((by) => (p: V): V => add(lifted(box.B, 'screen sheet', p, by), off)) }
  for (const sheet of ['field sheet', 'screen sheet'] as const) {
    const moves = list.filter((p) => p.at === sheet), stays = list.filter((p) => p.at !== sheet && (sheet === 'field sheet' || p.at !== 'field sheet')), hit = new Set<string>()
    for (const move of go[sheet]) for (const m of moves) for (const one of m.list) {
      const pts = one.pts.map(move), now: Solid = { pts, r: one.r, lo: [0, 1, 2].map((k) => Math.min(...pts.map((q) => q[k]!)) - one.r) as V, hi: [0, 1, 2].map((k) => Math.max(...pts.map((q) => q[k]!)) + one.r) as V }
      for (const o of stays) if (!o.through.includes(m.id) && !m.through.includes(o.id)) for (const other of o.list) if (apart(now, other) < 0.3 && distance(now, other) < 0.3) hit.add(`the ${sheet} does not come off: ${m.id} hits ${o.id}`)
    }
    wrong.push(...hit)
  }
  return wrong
}

/** Mistakes made on purpose. The check must find every one, or it proves nothing. */
export const MISTAKES: { say: string; choice: Partial<Choice>; sound?: Sound; add?: (box: Box) => void; find: RegExp }[] = [
  { say: 'the box as low as in the body study', choice: { front: 33 }, find: /sound card and screen|control board and wheel|screen.* and sound card/ },
  { say: 'the sound card 14 mm to the left', choice: { move: { card: [-14, 0, 0] } }, find: /sound card and computer|microSD/ },
  { say: 'the sound card 6 mm further in', choice: { move: { card: [0, 0, 6] } }, find: /sound card|key Jump/ },
  { say: 'the computer 12 mm to the left', choice: { move: { computer: [-12, 0, 0] } }, find: /left side and USB/ },
  { say: 'the computer against the back wall', choice: { move: { computer: [0, 0, -30] } }, find: /power plug/ },
  { say: 'the computer flat on the floor', choice: { lift: 2 }, find: /computer and floor|floor and computer/ },
  { say: 'the control board under the middle of the wheel', choice: { move: { 'control board': [55, 0, 25] } }, find: /control board.*wheel|wheel.*control board/ },
  { say: 'the music sockets where the body study has them', choice: { move: { 'music sockets': [0, 0, -10] } }, find: /music sockets|socket clamp/ },
  { say: 'the strap 6 mm further back', choice: { move: { strap: [0, 0, -6] } }, find: /strap under the floor/ },
  { say: 'a flat cable of 120: long enough when closed, too short to open the box', choice: { lead: 120 }, find: /flat cable: too short to open/ },
  { say: 'a flat cable of 100', choice: { lead: 100 }, find: /flat cable: needs/ },
  { say: 'the sound sockets 12 mm lower', choice: { move: { outputs: [0, -12, 0] } }, find: /sound 2 and USB/ },
  { say: 'the bracket of the music sockets with an arm of only 2', choice: { lip: 2 }, find: /^socket clamp: a piece of it hangs in the air/ },
  { say: 'a hole for the control board forgotten', choice: {}, add: (box) => box.holes.splice(box.holes.findIndex((h) => h.id === 'control board 3'), 1), find: /^control board: a spacer without a hole/ },
  { say: 'the screws of a sound socket mirrored', choice: {}, add: (box) => { for (const h of box.holes) if (h.id.startsWith('screw of the left')) h.at[1] = 2 * box.places.outY - h.at[1] }, find: /^sound sockets: no hole in the back wall/ },
  { say: 'the hole of the power cable 8 mm to the side', choice: {}, add: (box) => { box.holes.find((h) => h.id === 'power cable')!.at[0] += 8 }, find: /^power cable: does not pass the middle/ },
  { say: 'the window of the sound card 10 mm too high', choice: {}, add: (box) => { box.holes.find((h) => h.id === 'front of the sound card')!.at[1] += 10 }, find: /^sound card: no hole in the back wall/ },
  { say: 'one hole of the bracket of the music sockets forgotten', choice: {}, add: (box) => box.holes.splice(box.holes.findIndex((h) => h.id === 'socket clamp left'), 1), find: /^part 15 needs 2 holes/ },
  { say: 'the hole of an angle behind the sound card 4 mm to the side', choice: {}, add: (box) => { box.holes.find((h) => h.id === 'stop 1')!.at[0] += 4 }, find: /^hole "stop 1".*too near the edge/ },
  { say: 'the opening for USB-A 5 mm too narrow', choice: {}, add: (box) => { (box.holes.find((h) => h.id === 'USB-A for music')!.shape as { w: number }).w -= 5 }, find: /^hole "USB-A for music" is too small/ },
  { say: 'a flat cable of 3 m', choice: { lead: 3000 }, find: /^flat cable: .*layers/ },
  { say: 'a USB cable of 3 m', choice: {}, add: (box) => { box.cables.find((c) => c.id === 'USB of the hub')!.have = 3000 }, find: /^spare 5.*more than a quarter/ },
  { say: 'a sound cable whose spare length cannot reach its place', choice: {}, add: (box) => { box.cables.find((c) => c.id === 'sound 1')!.have = 330 }, find: /^sound 1: its place for spare cable is/ },
  { say: 'a hook over the back bar of the screen: it fits when closed, but the sheet cannot come off', choice: {}, add: (box) => box.parts.push({ id: 'hook', no: 0, at: 'back wall', group: 'hook', prims: [span(box.places.gx - 72, box.places.gx - 60, -13.6, -11, -28, -16, 'screen')] }), find: /^the screen sheet does not come off: screen bars hits hook/ },
]

if (import.meta.main) {
  const only = process.argv[2] as ScreenSize | undefined
  let bad = 0
  for (const screen of (only ? [only] : ['7', '9', '10']) as ScreenSize[]) for (const sound of ['card inside', 'card outside'] as Sound[]) {
    const box = build({ screen, sound }), r = check(box), range = heights({ screen, sound }), s = box.B.size
    console.log(`\n${screen} inch, ${sound}: ${s.w} x ${s.d.toFixed(1)} x ${s.h.toFixed(1)} mm, front edge ${box.front}. ${r.wrong.length ? `${r.wrong.length} WRONG` : 'fits'}. Works with a front edge of ${range.length ? range.join(' to ') : 'nothing'}`)
    for (const w of r.wrong) console.log('  -', w)
    for (const w of box.todo) console.log('  open:', w)
    if (only) for (const p of r.pairs.slice(0, 25)) console.log(`    ${p.mm.toFixed(1).padStart(6)} (needs ${p.need})  ${p.a} - ${p.b}`)
    if (only) for (const c of box.cables) console.log(`    cable ${c.id}: ${Math.round(c.length)} + ${c.extra} of ${c.have}, tightest bend ${c.tight.toFixed(0)}`)
    if (only) console.log(`    flat cable: ${Math.round(box.flat.length)} of ${box.flat.have}`)
    if (only) for (const o of opening(box)) console.log(`    opening the ${o.sheet}: ${o.id} lets it come up ${o.by} ${o.sheet === 'field sheet' ? 'mm' : 'degrees'}`)
    bad += r.wrong.length
  }
  if (!only) for (const m of MISTAKES) {
    const box = build({ screen: '9', sound: m.sound ?? 'card inside', ...m.choice }); m.add?.(box)
    const r = check(box), hit = r.wrong.find((w) => m.find.test(w))
    console.log(`${hit ? 'found ' : 'MISSED'} ${m.say}${hit ? `: ${hit}` : ''}`)
    if (!hit) bad++
  }
  process.exit(bad ? 1 : 0)
}
