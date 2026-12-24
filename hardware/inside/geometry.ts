// Places, slopes and distances. Millimetres. x to the right, y up from the table, z towards the DJ.
// Every solid is a convex body: the hull of a list of points, made thicker by a radius `r`. The distance between two of them is exact.

export type V = [number, number, number]
/** A slope around the x axis. A point of a sheet is [x, up out of the sheet, towards the DJ], from the middle of its upper face. */
export type Frame = { tilt: number; y: number; z: number }
/** What the drawing, the check and the second check in Python all read. */
export type Prim =
  | { box: V; at: V; frame?: string } // width, height, depth, and its middle
  | { rod: [number, number]; along: 'x' | 'y' | 'z'; at: V; frame?: string } // radius, length
  | { wire: V[]; r: number } // a round cable through these points, with round ends
  | { hull: V[] } // any convex body, points in the box
export type Solid = { pts: V[]; r: number; lo: V; hi: V }

const RAD = Math.PI / 180
export const sub = (a: V, b: V): V => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
export const add = (a: V, b: V, k = 1): V => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
export const dot = (a: V, b: V) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
export const len = (a: V) => Math.hypot(...a)
export const unit = (a: V): V => { const l = len(a); return [a[0] / l, a[1] / l, a[2] / l] }

/** From a sheet to the box. */
export function inBox(f: Frame | undefined, [x, y, z]: V): V {
  if (!f) return [x, y, z]
  const c = Math.cos(f.tilt * RAD), s = Math.sin(f.tilt * RAD)
  return [x, f.y + y * c - z * s, f.z + y * s + z * c]
}

/** From limits to a box: x0, x1, y0, y1, z0, z1. */
export const span = (x0: number, x1: number, y0: number, y1: number, z0: number, z1: number, frame?: string): Prim =>
  ({ box: [Math.abs(x1 - x0), Math.abs(y1 - y0), Math.abs(z1 - z0)], at: [(x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2], ...(frame ? { frame } : {}) })

const EDGES = 24 // a round rod becomes a prism that lies just outside the circle
export function solids(p: Prim, frames: Record<string, Frame>, SIDES = EDGES): Solid[] {
  const make = (pts: V[], r = 0): Solid => ({ pts, r, lo: [0, 1, 2].map((k) => Math.min(...pts.map((q) => q[k]!)) - r) as V, hi: [0, 1, 2].map((k) => Math.max(...pts.map((q) => q[k]!)) + r) as V })
  if ('hull' in p) return [make(p.hull)]
  if ('wire' in p) return p.wire.slice(1).map((q, i) => make([p.wire[i]!, q], p.r))
  const f = p.frame ? frames[p.frame] : undefined, [ax, ay, az] = p.at
  if (p.frame && !f) throw new Error(`no frame ${p.frame}`)
  if ('box' in p) {
    const [w, h, d] = p.box
    return [make([-1, 1].flatMap((a) => [-1, 1].flatMap((b) => [-1, 1].map((c) => inBox(f, [ax + (a * w) / 2, ay + (b * h) / 2, az + (c * d) / 2])))))]
  }
  const [r, h] = p.rod, R = r / Math.cos(Math.PI / SIDES)
  return [make([-1, 1].flatMap((e) => Array.from({ length: SIDES }, (_, i) => {
    const u = R * Math.cos((2 * Math.PI * (i + 0.5)) / SIDES), v = R * Math.sin((2 * Math.PI * (i + 0.5)) / SIDES), l = (e * h) / 2
    return inBox(f, p.along === 'x' ? [ax + l, ay + u, az + v] : p.along === 'y' ? [ax + u, ay + l, az + v] : [ax + u, ay + v, az + l])
  })))]
}

// ---- the distance between two convex bodies (GJK)

const support = (pts: V[], d: V): V => { let best = pts[0]!, m = -Infinity; for (const p of pts) { const v = dot(p, d); if (v > m) { m = v; best = p } } return best }
/** The point nearest to the origin on the hull of at most four points, and the points it needs. */
function nearest(s: V[]): { v: V; keep: V[] } {
  let best: { v: V; keep: V[]; d: number } | null = null
  for (let mask = 1; mask < 1 << s.length; mask++) {
    const p = s.filter((_, i) => mask & (1 << i)), n = p.length - 1, e = p.slice(1).map((q) => sub(q, p[0]!))
    // Solve (e_i . e_j) t = -(p0 . e_i), by elimination.
    const m = e.map((a) => [...e.map((b) => dot(a, b)), -dot(p[0]!, a)])
    let bad = false
    for (let i = 0; i < n && !bad; i++) {
      const j = m.slice(i).reduce((k, row, x) => (Math.abs(row[i]!) > Math.abs(m[k]![i]!) ? i + x : k), i);
      [m[i], m[j]] = [m[j]!, m[i]!]
      if (Math.abs(m[i]![i]!) < 1e-10) { bad = true; break }
      for (let k = 0; k < n; k++) if (k !== i) { const f = m[k]![i]! / m[i]![i]!; for (let c = i; c <= n; c++) m[k]![c]! -= f * m[i]![c]! }
    }
    if (bad) continue
    const t = m.map((row, i) => row[n]! / row[i]!)
    if (t.some((x) => x < -1e-9) || t.reduce((a, b) => a + b, 0) > 1 + 1e-9) continue
    const v = e.reduce<V>((a, b, i) => add(a, b, t[i]!), p[0]!), d = dot(v, v)
    if (!best || d < best.d - 1e-12) best = { v, keep: p, d }
  }
  return best!
}
/** Distance between two solids. 0 or less: they touch or go through each other (then only the thickness of round cables is known). */
export function distance(a: Solid, b: Solid): number {
  let v = sub(a.pts[0]!, b.pts[0]!), s: V[] = []
  for (let i = 0; i < 80; i++) {
    const vv = dot(v, v)
    if (vv < 1e-12) return -(a.r + b.r)
    const back: V = [-v[0], -v[1], -v[2]], w = sub(support(a.pts, back), support(b.pts, v))
    if (vv - dot(v, w) <= 1e-9 * vv || s.some((p) => len(sub(p, w)) < 1e-9)) break
    const next = nearest([...s, w])
    v = next.v; s = next.keep
    if (s.length === 4) return -(a.r + b.r)
  }
  return len(v) - a.r - b.r
}
/** At least this far apart, seen from the boxes around them. Fast. */
export const apart = (a: Solid, b: Solid) => Math.hypot(...[0, 1, 2].map((k) => Math.max(0, a.lo[k]! - b.hi[k]!, b.lo[k]! - a.hi[k]!)))

// ---- cables

/** A cable through the given corners, bent with radius `bend`. Gives the points on its middle line, its length, and whether every bend fits between its neighbours. */
export function route(corners: V[], bend: number): { points: V[]; length: number; tight: number } {
  const pts: V[] = [corners[0]!]
  let tight = Infinity // the tightest radius that the corners allow
  const cut = corners.map((p, i) => {
    if (!i || i === corners.length - 1) return { t: 0, p }
    const u = unit(sub(corners[i - 1]!, p)), w = unit(sub(corners[i + 1]!, p)), half = Math.acos(Math.max(-1, Math.min(1, dot(u, w)))) / 2
    return { t: Math.PI / 2 - half < 1e-6 ? 0 : bend / Math.tan(half), p, u, w, half }
  })
  for (let i = 1; i < corners.length; i++) {
    const room = len(sub(corners[i]!, corners[i - 1]!)), need = cut[i]!.t + cut[i - 1]!.t
    if (need > 1e-6) tight = Math.min(tight, (bend * room) / need)
  }
  for (let i = 1; i < corners.length - 1; i++) {
    const { t, p, u, w, half } = cut[i]! as { t: number; p: V; u: V; w: V; half: number }
    if (!t) { pts.push(p); continue }
    const mid = add(p, unit(add(u, w)), bend / Math.sin(half)), from = sub(add(p, u, t), mid), to = sub(add(p, w, t), mid), turn = Math.PI - 2 * half, n = Math.max(2, Math.ceil(turn / 0.4))
    for (let k = 0; k <= n; k++) { const q = (k / n) * turn, a = Math.sin(turn - q) / Math.sin(turn), b = Math.sin(q) / Math.sin(turn); pts.push(add(add(mid, from, a), to, b)) }
  }
  pts.push(corners.at(-1)!)
  let length = 0
  for (let i = 1; i < pts.length; i++) length += len(sub(pts[i]!, pts[i - 1]!))
  return { points: pts, length, tight }
}
