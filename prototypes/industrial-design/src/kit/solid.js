// Solids made from outlines. Every edge gets a small radius: a sharp edge catches no light and looks like a drawing.
import { BufferGeometry, Float32BufferAttribute, ShapeUtils, Vector2 } from 'three'
import { area, circle, rect } from './shape.js'

class Mesher {
  p = []; uv = []; index = []
  point(x, y, z, u = x + y * 0.3, v = z - y) { this.p.push(x, y, z); this.uv.push(u, v); return this.p.length / 3 - 1 }
  tri(a, b, c) { this.index.push(a, b, c) }
  /** Joins two rings of points. The first ring is the one nearer the top. */
  band(top, low, closed = true) {
    const n = top.length
    for (let i = 0; i < (closed ? n : n - 1); i++) { const j = (i + 1) % n; this.tri(top[i], top[j], low[j]); this.tri(top[i], low[j], low[i]) }
  }
  done(change) {
    const g = new BufferGeometry()
    if (change) for (let i = 0; i < this.p.length; i += 3) [this.p[i], this.p[i + 1], this.p[i + 2]] = change(this.p[i], this.p[i + 1], this.p[i + 2])
    g.setAttribute('position', new Float32BufferAttribute(this.p, 3))
    g.setAttribute('uv', new Float32BufferAttribute(this.uv, 2))
    g.setIndex(this.index)
    // Big faces weigh more than small ones, so flat faces stay flat and only the small radii turn.
    g.computeVertexNormals()
    return g
  }
}

const turnedTo = (loop, positive) => (area(loop) > 0 === positive ? loop : [...loop].reverse())

function offset(loop, by) {
  if (Math.abs(by) < 1e-6) return loop
  const n = loop.length
  return loop.map(([x, z], i) => {
    const [ax, az] = loop[(i + n - 1) % n], [bx, bz] = loop[(i + 1) % n]
    let ux = x - ax, uz = z - az, vx = bx - x, vz = bz - z
    const lu = Math.hypot(ux, uz) || 1, lv = Math.hypot(vx, vz) || 1
    ux /= lu; uz /= lu; vx /= lv; vz /= lv
    const nx = uz + vz, nz = -ux - vx, l = Math.hypot(nx, nz) || 1
    const stretch = Math.min(1.6, 1 / Math.max(0.3, (nx * uz - nz * ux) / l))
    return [x + (nx / l) * by * stretch, z + (nz / l) * by * stretch]
  })
}

const quarter = (n) => Array.from({ length: n + 1 }, (_, i) => { const a = (i / n) * (Math.PI / 2); return [1 - Math.sin(a), 1 - Math.cos(a)] })

/**
 * One soft bend across a plate. In front of `z` it stays flat. Behind it, over `length` mm, the plate bends up by `angle` degrees.
 * `place` takes a point of the flat drawing to its place on the bent plate.
 */
export function bend({ z: z0, angle, length }) {
  const end = (angle * Math.PI) / 180, R = length / end
  const place = (x, y, z) => {
    const s = z0 - z
    if (s <= 0) return [x, y, z]
    const a = Math.min(s / R, end), over = Math.max(0, s - length)
    return [x, R * (1 - Math.cos(a)) + over * Math.sin(a) + y * Math.cos(a), z0 - R * Math.sin(a) - over * Math.cos(a) + y * Math.sin(a)]
  }
  return { z: z0, back: z0 - length, end, steps: 10, place, at: (k) => z0 - (length * k) / 10 }
}

/** Adds the points a bend needs to the sides of an outline. */
function crease(loop, fold) {
  const out = []
  loop.forEach((p, i) => {
    const q = loop[(i + 1) % loop.length], cuts = []
    for (let k = 0; k <= fold.steps; k++) { const z = fold.at(k), t = (z - p[1]) / (q[1] - p[1]); if (t > 1e-6 && t < 1 - 1e-6) cuts.push([t, [p[0] + (q[0] - p[0]) * t, z]]) }
    out.push(p, ...cuts.sort((a, b) => a[0] - b[0]).map((c) => c[1]))
  })
  return out
}

function cap(m, outer, holes, y, up, fold) {
  if (fold) return foldedCap(m, outer, holes, y, up, fold)
  const loops = [outer, ...holes], flat = loops.flat()
  const start = m.p.length / 3
  flat.forEach(([x, z]) => m.point(x, y, z))
  const v = (l) => l.map(([x, z]) => new Vector2(x, z))
  for (const [a, b, c] of ShapeUtils.triangulateShape(v(outer), holes.map(v))) {
    const [A, B, C] = [flat[a], flat[b], flat[c]]
    const facesUp = (B[1] - A[1]) * (C[0] - A[0]) - (B[0] - A[0]) * (C[1] - A[1]) > 0
    facesUp === up ? m.tri(start + a, start + b, start + c) : m.tri(start + a, start + c, start + b)
  }
  let at = start
  return loops.map((l) => l.map(() => at++))
}

function foldedCap(m, outer, holes, y, up, fold) {
  const index = (loop) => loop.map(([x, z]) => m.point(x, y, z)), rim = index(outer), cuts = holes.map(index)
  const zone = (keep) => {
    const own = outer.map((p, i) => [p, rim[i]]).filter(([p]) => keep(p[1])), inside = holes.map((h, i) => [h, cuts[i]]).filter(([h]) => keep(h[0][1]))
    const flat = [...own.map((o) => o[0]), ...inside.flatMap((h) => h[0])], ids = [...own.map((o) => o[1]), ...inside.flatMap((h) => h[1])], v = (l) => l.map(([x, z]) => new Vector2(x, z))
    for (const [a, b, c] of ShapeUtils.triangulateShape(v(own.map((o) => o[0])), inside.map((h) => v(h[0])))) {
      const [A, B, C] = [flat[a], flat[b], flat[c]]
      ;(B[1] - A[1]) * (C[0] - A[0]) - (B[0] - A[0]) * (C[1] - A[1]) > 0 === up ? m.tri(ids[a], ids[b], ids[c]) : m.tri(ids[a], ids[c], ids[b])
    }
  }
  zone((z) => z >= fold.z - 1e-4); zone((z) => z <= fold.back + 1e-4)
  const edge = (z, side) => rim[outer.findIndex((p) => Math.abs(p[1] - z) < 1e-4 && Math.sign(p[0]) === side)]
  for (let k = 0; k < fold.steps; k++) {
    const [a, b, c, d] = [edge(fold.at(k), -1), edge(fold.at(k), 1), edge(fold.at(k + 1), 1), edge(fold.at(k + 1), -1)]
    up ? (m.tri(a, b, c), m.tri(a, c, d)) : (m.tri(a, c, b), m.tri(a, d, c))
  }
  return [rim, ...cuts]
}

/**
 * A slab with holes through it. Its top is at y = 0 and it goes down by `h`.
 * `edge` rounds the top outer edge, `foot` the bottom one, and each hole can have its own `edge`.
 */
export function slab({ outline, holes = [], h, edge = 0.4, foot = 0.3, holeEdge = 0.25, steps = 4, bottom = true, fold }) {
  const m = new Mesher()
  const outer = fold ? crease(turnedTo(outline, true), fold) : turnedTo(outline, true)
  const cuts = holes.map((o) => (Array.isArray(o) ? { outline: o } : o)).map((o) => ({ loop: turnedTo(o.outline, false), edge: o.edge ?? holeEdge }))
  const top = cap(m, offset(outer, -edge), cuts.map((c) => offset(c.loop, -c.edge)), 0, true, fold)
  const low = bottom ? cap(m, offset(outer, -foot), cuts.map((c) => c.loop), -h, false, fold) : null
  ;[{ loop: outer, edge }, ...cuts].forEach(({ loop, edge: e }, k) => {
    let last = top[k]
    const fine = e > 0.8 ? steps + 2 : e > 0.3 ? steps : 2
    for (const [i, [o, d]] of quarter(fine).entries()) {
      if (!i) continue
      const ring = offset(loop, -e * o).map(([x, z]) => m.point(x, -e * d, z))
      m.band(last, ring); last = ring
    }
    const f = k === 0 && bottom ? foot : 0
    if (f) for (const [o, d] of quarter(2).reverse()) {
      if (o === 1) break
      const ring = offset(loop, -f * o).map(([x, z]) => m.point(x, -h + f * d, z))
      m.band(last, ring); last = ring
    }
    m.band(last, low ? low[k] : loop.map(([x, z]) => m.point(x, -h, z)))
  })
  return m.done(fold?.place)
}

/**
 * A button cap: a wall, a round edge, and a top that can be hollow (`dish` > 0) or domed (`dish` < 0).
 * The base is at y = 0 and the edge of the top at y = h. `draft` makes the top smaller than the base.
 */
export function button({ outline, h, edge = 0.6, dish = 0, draft = 0, rings = 9, steps = 4 }) {
  const m = new Mesher()
  const loop = finer(turnedTo(outline, true), dish ? 3 : 1e9), rim = offset(loop, -draft - edge), { cx, cz, at } = hollow(rim, h, dish)
  const centre = m.point(cx, at(cx, cz), cz)
  let last = null
  const n = dish ? rings : 1
  for (let k = 1; k <= n; k++) {
    const t = k / n, ring = rim.map(([x, z]) => { const a = cx + (x - cx) * t, b = cz + (z - cz) * t; return m.point(a, at(a, b), b) })
    if (last) m.band(last, ring); else ring.forEach((a, i) => m.tri(centre, ring[(i + 1) % ring.length], a))
    last = ring
  }
  for (const [i, [o, d]] of quarter(steps).entries()) {
    if (!i) continue
    const ring = offset(loop, -draft - edge * o).map(([x, z]) => m.point(x, h - edge * d, z))
    m.band(last, ring); last = ring
  }
  m.band(last, loop.map(([x, z]) => m.point(x, 0, z)))
  return m.done()
}
/** Splits long straight sides, so a hollow top bends smoothly along them. */
function finer(loop, most) {
  return loop.flatMap((a, i) => { const b = loop[(i + 1) % loop.length], n = Math.max(1, Math.ceil(Math.hypot(b[0] - a[0], b[1] - a[1]) / most)); return Array.from({ length: n }, (_, k) => [a[0] + ((b[0] - a[0]) * k) / n, a[1] + ((b[1] - a[1]) * k) / n]) })
}
/** The height of a hollow top at any point. A round top is a bowl, any other shape a shallow tray that is lowest in the middle. */
function hollow(rim, h, dish) {
  const xs = rim.map((p) => p[0]), zs = rim.map((p) => p[1]), x0 = Math.min(...xs), x1 = Math.max(...xs), z0 = Math.min(...zs), z1 = Math.max(...zs)
  const cx = (x0 + x1) / 2, cz = (z0 + z1) / 2, a = (x1 - x0) / 2, b = (z1 - z0) / 2
  const round = Math.abs(a - b) < 0.02 && rim.every(([x, z]) => Math.abs(Math.hypot(x - cx, z - cz) - a) < 0.05)
  const at = (x, z) => { const u = Math.min(1, ((x - cx) / a) ** 2), v = Math.min(1, ((z - cz) / b) ** 2); return h - dish * (round ? Math.max(0, 1 - u - v) : (1 - u) * (1 - v)) }
  return { cx, cz, at }
}

/** Lays flat markings on a hollow button top, so they follow the hollow. Same settings as `button`. */
export function drape(g, { outline, h, edge = 0.6, dish = 0, draft = 0 }, lift = 0.03) {
  const { at } = hollow(offset(turnedTo(outline, true), -draft - edge), h, dish), p = g.attributes.position
  for (let i = 0; i < p.count; i++) p.setY(i, p.getY(i) + at(p.getX(i), p.getZ(i)) + lift)
  return g
}

/** Rounds the corners of a profile given as [[radius, height, corner radius], ...]. */
function soften(profile, n) {
  const out = []
  profile.forEach(([r, y, e = 0, tag], i) => {
    const a = profile[i - 1], b = profile[i + 1]
    if (!e || !a || !b) return out.push([r, y, tag])
    const la = Math.hypot(a[0] - r, a[1] - y), lb = Math.hypot(b[0] - r, b[1] - y), c = Math.min(e, la * 0.49, lb * 0.49)
    const A = [r + ((a[0] - r) / la) * c, y + ((a[1] - y) / la) * c], B = [r + ((b[0] - r) / lb) * c, y + ((b[1] - y) / lb) * c]
    for (let k = 0; k <= n; k++) { const t = k / n, u = 1 - t; out.push([u * u * A[0] + 2 * u * t * r + t * t * B[0], u * u * A[1] + 2 * u * t * y + t * t * B[1], tag]) }
  })
  return out
}

/**
 * A part turned on a lathe: knobs, wheels, rings. The profile goes from the centre of the top, outwards and down.
 * `grip` = { count, depth, from, to, shape } cuts flutes or a knurl into the wall between two heights.
 */
export function turned({ profile, segments = 96, soft = 4, grip }) {
  const m = new Mesher()
  let line = soften(profile, soft)
  if (grip) { // Extra rows where the flutes start and stop, so they end in a clean run-out.
    const more = []
    line.forEach((p, i) => {
      more.push(p)
      const q = line[i + 1]
      if (!q || Math.abs(q[1] - p[1]) < grip.depth * 2) return
      const rows = grip.twist ? Math.ceil(Math.abs(q[1] - p[1]) / 0.8) : 0
      const at = [grip.to, grip.to - grip.depth * 1.2, ...Array.from({ length: rows }, (_, k) => p[1] + ((q[1] - p[1]) * (k + 1)) / (rows + 1)), grip.from + grip.depth * 1.2, grip.from]
      for (const y of at.sort((a, b) => b - a)) if (y < p[1] - 0.02 && y > q[1] + 0.02) more.push([p[0] + ((q[0] - p[0]) * (y - p[1])) / (q[1] - p[1]), y])
    })
    line = more
    segments = grip.count * (grip.fine ?? 4)
  }
  const wave = { flute: (t) => 0.5 - 0.5 * Math.cos(t * Math.PI * 2), rib: (t) => Math.abs(t * 2 - 1) ** 3, coin: (t) => 1 - Math.abs(Math.sin(t * Math.PI)) ** 0.6 }[grip?.shape ?? 'flute']
  let along = 0, last = null
  line.forEach(([r, y], i) => {
    if (i) along += Math.hypot(r - line[i - 1][0], y - line[i - 1][1])
    const fade = grip ? Math.max(0, Math.min(1, (y - grip.from) / (grip.depth * 1.2), (grip.to - y) / (grip.depth * 1.2))) : 0
    const row = []
    for (let k = 0; k <= segments; k++) {
      const a = (k / segments) * Math.PI * 2
      const cut = fade ? grip.depth * fade * wave((((k / segments) * grip.count + (grip.twist ?? 0) * y) % 1 + 1) % 1) : 0
      const R = Math.max(r - cut, 0)
      row.push(m.point(Math.cos(a) * R, y, Math.sin(a) * R, a * 40, along))
    }
    if (last) for (let k = 0; k < segments; k++) {
      if (line[i - 1][0] > 1e-4) m.tri(last[k], last[k + 1], row[k])
      if (r > 1e-4) m.tri(last[k + 1], row[k + 1], row[k])
    }
    last = row
  })
  const g = m.done(), normal = g.attributes.normal, w = segments + 1
  for (let i = 0; i < line.length; i++) { // The first and last point of a row are the same place: share one normal.
    const a = i * w, b = a + segments
    if (line[i][0] < 1e-4) { for (let k = 0; k < w; k++) normal.setXYZ(a + k, 0, i === 0 ? 1 : -1, 0); continue }
    const v = [normal.getX(a) + normal.getX(b), normal.getY(a) + normal.getY(b), normal.getZ(a) + normal.getZ(b)], l = Math.hypot(...v) || 1
    normal.setXYZ(a, v[0] / l, v[1] / l, v[2] / l); normal.setXYZ(b, v[0] / l, v[1] / l, v[2] / l)
  }
  return g
}

/** A flat shape lying on a surface, for markings. */
export function flat(outline, holes = [], y = 0) {
  const m = new Mesher()
  cap(m, turnedTo(outline, true), holes.map((h) => turnedTo(h, false)), y, true)
  return m.done()
}

export const ring = (radius, width, y = 0, n) => flat(circle(radius + width / 2, n), [circle(radius - width / 2, n)], y)
/** A thin rectangular line, for drawings on the table. */
export const ring4 = (w, d, width) => flat(rect(w, d, 0), [rect(w - width * 2, d - width * 2, 0)])
