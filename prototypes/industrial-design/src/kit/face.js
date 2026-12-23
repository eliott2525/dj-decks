// A Face is a plate with controls in it. It cuts the holes, places the parts, draws the markings
// and remembers every footprint, so the fit check can measure the real gaps.
// Coordinates on a face: x to the right, z towards you, y up out of the face. y = 0 is the surface. All in mm.
import { Group, Matrix4, Mesh, MeshStandardMaterial, PlaneGeometry, Vector3 } from 'three'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import { circle, move, poly, rect } from './shape.js'
import { bend, button, drape, flat, ring, slab, turned } from './solid.js'
import { arc, line, symbol, text } from './text.js'

const plain = new MeshStandardMaterial()
/** `place` moves the mesh itself. Use it for a turned part that isn't in the middle, so its grooves circle its own axis. */
export function mesh(role, geometry, place) { const m = new Mesh(geometry, plain); m.name = role; m.userData.role = role; if (place) m.position.set(...place); return m }
export const merge = (list) => (list.length === 1 ? list[0] : mergeGeometries(list.map((g) => (g.userData = {}, g))))
const at = (g, x = 0, y = 0, z = 0) => g.translate(x, y, z)

/** Stands a slab on its side: its outline is then seen from the right (z, y), and its thickness runs along x, centred. */
export function sideways(g, width) {
  const p = g.attributes.position, n = g.attributes.normal
  for (let i = 0; i < p.count; i++) { p.setXYZ(i, p.getY(i) + width / 2, p.getZ(i), p.getX(i)); n.setXYZ(i, n.getY(i), n.getZ(i), n.getX(i)) }
  return g
}
const lay = (group, x, y, z, place) => { group.quaternion.setFromRotationMatrix(new Matrix4().makeBasis(new Vector3(...x), new Vector3(...y), new Vector3(...z))); group.position.set(...place); return group }
/** Puts a built face on the back wall, so that it reads correctly when you stand behind the box. */
export const onBackWall = (group, distance, height, x = 0) => lay(group, [-1, 0, 0], [0, 0, -1], [0, -1, 0], [x, height, -distance])
/** Puts a built face on the front wall. */
export const onFrontWall = (group, distance, height, x = 0) => lay(group, [1, 0, 0], [0, 0, 1], [0, -1, 0], [x, height, distance])

/** Turn range of a knob: 150 degrees to each side, like most mixers. */
export const TURN = (150 / 180) * Math.PI

export class Face {
  cuts = []; solids = new Map(); parts = []; fit = []; labels = []; look = {}

  /** `look` sets the default marking style of the face: { font, size, mark }. */
  constructor({ id, outline, h, edge = 0.5, foot = 0.3, role = 'body', floor = 9, look = {}, fold = null }) {
    Object.assign(this, { id, outline, h, edge, foot, role, floor, fold })
    this.look = { font: 'hanken', size: 2.1, mark: 'mark', track: 0.08, ...look }
  }

  // ---- raw material
  solid(role, geometry, x = 0, y = 0, z = 0) { if (!this.solids.has(role)) this.solids.set(role, []); this.solids.get(role).push(at(geometry, x, y, z)); return this }
  cut(outline, x = 0, z = 0, edge) { this.cuts.push({ outline: move(outline, x, z), edge }); return this }
  foot_(entry) { this.fit.push({ face: this.id, ...entry }); return this }

  /** A part that moves. `control` says how: { type: 'turn' | 'push' | 'slide' | 'spin', ... }. */
  part(id, control, x, y, z, meshes) {
    const g = new Group()
    g.name = id; g.position.set(x, y, z); g.add(...meshes)
    g.userData.control = { id, x, y, z, ...control }
    this.parts.push(g)
    return g
  }

  // ---- markings
  text(string, x, z, size = this.look.size, o = {}) {
    const g = text(string, { font: this.look.font, track: this.look.track, ...o, size })
    g.computeBoundingBox(); const b = g.boundingBox; if (b.max.x > b.min.x) this.labels.push({ id: `“${string}”`, x: x + (b.min.x + b.max.x) / 2, z: z + (b.min.z + b.max.z) / 2, w: b.max.x - b.min.x, d: b.max.z - b.min.z })
    return this.solid(o.role ?? this.look.mark, g, x, o.y ?? 0.02, z)
  }
  line(x1, z1, x2, z2, width = 0.25, role = this.look.mark) { return this.solid(role, line(x1, z1, x2, z2, width), 0, 0.02, 0) }
  icon(name, x, z, size, { role = this.look.mark, angle = 0, y = 0.02 } = {}) { return this.solid(role, symbol[name](size).rotateY(angle), x, y, z) }
  ticksAround(x, z, r, { count = 11, from = -TURN, to = TURN, length = 1.6, width = 0.22, long = [], role = this.look.mark } = {}) {
    for (let i = 0; i < count; i++) {
      const a = from + ((to - from) * i) / (count - 1) - Math.PI / 2, l = long.includes(i) ? length * 1.6 : length
      this.line(x + Math.cos(a) * r, z + Math.sin(a) * r, x + Math.cos(a) * (r + l), z + Math.sin(a) * (r + l), width, role)
    }
    return this
  }

  // ---- controls
  /**
   * A knob. `value` runs from -1 to 1 (0 points up).
   * style: { h, edge, dish, taper, grip, pointer: 'line' | 'dot' | 'edge', skirt: { r, h }, roles: { cap, pointer, skirt, top } }
   */
  knob({ id, name, help, x, z, r, value = 0, style = {}, endless = false, push = false, body = { w: 10, d: 12, h: 10 } }) {
    const s = { h: 13, edge: 0.8, dish: 0.35, taper: 0.25, pointer: 'line', gap: 0.7, roles: {}, ...style }
    const cap = s.roles.cap ?? 'knob', point = s.roles.pointer ?? 'pointer', meshes = []
    const rt = r - s.taper, dish = Array.from({ length: 6 }, (_, i) => [(rt * i) / 6, s.h - s.dish * (1 - (i / 6) ** 2)])
    const low = s.skirt ? s.skirt.h : 0
    const profile = [...dish, [rt, s.h, s.edge], [r, low, s.skirt ? 0 : 0.3], [r - 0.6, low]]
    if (s.top) { // A cap in another material, let into the top.
      const ri = rt * s.top.r
      meshes.push(mesh(s.roles.top ?? 'knobTop', turned({ profile: [...Array.from({ length: 6 }, (_, i) => [(ri * i) / 6, s.h + (s.top.up ?? 0) - s.dish * (1 - (i / 6) ** 2)]), [ri, s.h + (s.top.up ?? 0), 0.25], [ri, s.h - 1.2]], segments: 72 })))
      profile.splice(0, 6, [ri + 0.12, s.h - 1.2], [ri + 0.12, s.h, 0.15])
    }
    meshes.push(mesh(cap, turned({ profile, segments: 84, grip: s.grip && { from: low + 0.7, to: s.h - s.edge - 0.3, ...s.grip } })))
    if (s.skirt) meshes.push(mesh(s.roles.skirt ?? cap, turned({ profile: [[r - 0.5, low], [s.skirt.r - s.skirt.h * 0.35, low, 0.4], [s.skirt.r, 0, 0.2], [s.skirt.r - 1, 0]], segments: 84 })))
    const out = Math.max(r, s.skirt?.r ?? 0)
    if (s.pointer === 'line') meshes.push(mesh(point, merge([
      at(slab({ outline: rect(s.line ?? 1, rt * 0.62, 0.2), h: 0.8, edge: 0.1, foot: 0, bottom: false }), 0, s.h + 0.05, -rt * 0.66),
      at(slab({ outline: rect(s.line ?? 1, 0.5, 0.1), h: s.h - low - 0.9, edge: 0.05, foot: 0, bottom: false }), 0, s.h - s.edge * 0.55, -r + 0.18),
    ])))
    if (s.pointer === 'dot') meshes.push(mesh(point, turned({ profile: [[0, 0.06], [s.dot ?? 1, 0.06, 0.1], [s.dot ?? 1, -0.6]], segments: 28 }).translate(0, s.h - s.dish * 0.35, -rt * (s.dotAt ?? 0.68))))
    if (s.pointer === 'edge') meshes.push(mesh(point, at(slab({ outline: rect(s.line ?? 1.1, 1.3, 0.2), h: s.h - low - 0.5, edge: 0.15, foot: 0 }), 0, s.h + 0.05, -r + 0.5)))
    if (s.skirt && s.skirtLine !== false) meshes.push(mesh(point, at(line(0, -s.skirt.r + 0.5, 0, -r - 0.1, 0.9), 0, s.skirt.h * 0.55 + 0.35, 0)))
    this.solid('gap', turned({ profile: [[0, s.gap], [out - 1.4, s.gap], [out - 1.4, 0]], segments: 40 }), x, 0, z)
    const g = this.part(id, { type: 'turn', name, help, value, endless, push, height: s.h }, x, s.gap, z, meshes)
    g.rotation.y = -value * TURN
    return this.foot_({ id, kind: 'knob', shape: 'round', r: out, grab: r, x, z, high: s.h + s.gap, under: body })
  }

  /**
   * A key in its own hole. `outline` is the cap seen from above.
   * lamp: { role, kind: 'halo' | 'bar' | 'dot' } is the light that belongs to it.
   */
  key({ id, name, help, x, z, outline, h = 2, travel = 1.5, gap = 0.4, edge = 0.5, dish = 0.35, draft = 0, role = 'key', label, icon, mark = 'markKey', size = this.look.size, font = this.look.font, labelAt = [0, 0], angle = 0, lamp, latch = false, on = false, cutEdge = 0.35, body = { w: 14, d: 14, h: 8 }, more = [] }) {
    const xs = outline.map((p) => p[0]), zs = outline.map((p) => p[1]), w = Math.max(...xs) - Math.min(...xs), d = Math.max(...zs) - Math.min(...zs)
    const grow = (k) => outline.map(([a, b]) => [a * (1 + (2 * k) / w), b * (1 + (2 * k) / d)])
    this.cut(grow(gap + (lamp?.kind === 'halo' ? lamp.width ?? 1.4 : 0)), x, z, cutEdge)
    const deep = 5.5, meshes = [mesh(role, at(button({ outline, h: h + deep, edge, dish, draft }), 0, -deep, 0))]
    const cover = { outline, h, edge, dish, draft }, marks = []
    if (label) marks.push(at(text(label, { font, size, track: this.look.track, angle }), labelAt[0], 0, labelAt[1]))
    if (icon) marks.push(at(symbol[icon.name](icon.size).rotateY(icon.angle ?? 0), icon.x ?? 0, 0, icon.z ?? 0))
    if (marks.length) meshes.push(mesh(mark, drape(merge(marks), cover)))
    if (lamp?.kind === 'halo') this.solid(lamp.role, flat(move(grow(gap + (lamp.width ?? 1.4) - 0.1), 0, 0), [grow(gap * 0.6)]), x, -0.9, z)
    if (lamp?.kind === 'bar') meshes.push(mesh(lamp.role, at(slab({ outline: rect(lamp.w ?? 5, lamp.d ?? 1.1, 0.5), h: 0.8, edge: 0.12, foot: 0, bottom: false }), lamp.x ?? 0, h - dish * (1 - ((2 * (lamp.x ?? 0)) / (w - 2 * (draft + edge))) ** 2) * (1 - ((2 * (lamp.z ?? 0)) / (d - 2 * (draft + edge))) ** 2) + 0.12, lamp.z ?? 0)))
    if (lamp?.kind === 'dot') meshes.push(mesh(lamp.role, at(turned({ profile: [[0, 0.1], [lamp.r ?? 0.9, 0.05, 0.1], [lamp.r ?? 0.9, -0.6]], segments: 28 }), lamp.x ?? 0, h - dish * 0.9, lamp.z ?? 0)))
    meshes.push(...more)
    this.part(id, { type: 'push', name, help, travel, latch, on, lamp: lamp?.role, height: h }, x, 0, z, meshes)
    const round = Math.abs(w - d) < 0.01 && outline.length > 20 && Math.abs(Math.hypot(...outline[3]) - w / 2) < 0.05
    return this.foot_({ id, kind: 'key', ...(round ? { shape: 'round', r: w / 2 } : { shape: 'rect', w, d }), x, z, high: h, under: body })
  }

  /**
   * A slider. `value` 0 to 1. For `along: 'z'` 1 is away from you, for `along: 'x'` 1 is right.
   * cap: { w (across), l (along), h, style: 'saddle' | 'fin' | 'puck', role, line }
   */
  slider({ id, name, help, x, z, travel, along = 'z', value = 0.5, slotWidth = 3, cap = {}, detent = false, body = { w: 9.3, l: travel + (travel > 80 ? 28 : 15), h: 10.5 } }) {
    const c = { w: 20, l: 12, h: 11, gap: 1, style: 'saddle', role: 'cap', lineRole: 'pointer', edge: 0.7, ...cap }
    const turn = along === 'x' ? Math.PI / 2 : 0
    const lay = (g) => (turn ? g.rotateY(-turn) : g)
    const slotOutline = turn ? rect(travel + 5, slotWidth, slotWidth / 2) : rect(slotWidth, travel + 5, slotWidth / 2)
    this.cut(slotOutline, x, z, 0.35)
    this.solid('gap', slab({ outline: turn ? rect(travel + 7, slotWidth + 2, 1) : rect(slotWidth + 2, travel + 7, 1), h: 0.5, edge: 0.05, foot: 0 }), x, -2.6, z)
    const meshes = []
    const upright = (outline, width, edge, y = 0) => { // An outline seen from the side, pulled out across the slider.
      const g = slab({ outline, h: width, edge, foot: edge, steps: 4 }), p = g.attributes.position, n = g.attributes.normal
      for (let i = 0; i < p.count; i++) { p.setXYZ(i, p.getY(i) + width / 2, p.getZ(i) + y, p.getX(i)); n.setXYZ(i, n.getY(i), n.getZ(i), n.getX(i)) }
      return lay(g)
    }
    if (c.style === 'saddle') { // High at both ends, hollow in the middle, so a fingertip rests in it.
      const top = [], dip = c.dip ?? 1.8, n = 14
      for (let i = 0; i <= n; i++) { const t = (i / n) * 2 - 1; top.push([(t * (c.l - 3)) / 2, c.h - dip * Math.cos((t * Math.PI) / 2) ** 1.5]) }
      meshes.push(mesh(c.role, upright(poly([[-c.l / 2, 0, 0.3], [-(c.l - 2) / 2, c.h, 1], ...top.slice(1, -1), [(c.l - 2) / 2, c.h, 1], [c.l / 2, 0, 0.3]].map((p) => p.slice()), 0), c.w, c.edge)))
      meshes.push(mesh(c.lineRole, lay(at(slab({ outline: rect(c.w - 0.6, c.line ?? 1, 0.1), h: 0.8, edge: 0.08, foot: 0, bottom: false }), 0, c.h - dip + 0.06, 0))))
      const side = slab({ outline: rect(c.line ?? 1, 0.4, 0.05), h: c.h - dip - 0.4, edge: 0.05, foot: 0, bottom: false }).rotateY(Math.PI / 2)
      meshes.push(mesh(c.lineRole, lay(merge([at(side.clone(), c.w / 2 - 0.14, c.h - dip, 0), at(side, -c.w / 2 + 0.14, c.h - dip, 0)]))))
    }
    if (c.style === 'fin') { // A flat plate with a thin upright fin to pinch.
      const f = c.fin ?? 3.2, b = c.base ?? 3
      meshes.push(mesh(c.role, upright(poly([[-c.l / 2, 0, 0.2], [-c.l / 2, b, 0.8], [-f / 2 - 1.4, b, 1.6], [-f / 2, c.h, 0.9], [f / 2, c.h, 0.9], [f / 2 + 1.4, b, 1.6], [c.l / 2, b, 0.8], [c.l / 2, 0, 0.2]], 0, 6), c.w, c.edge)))
      meshes.push(mesh(c.lineRole, lay(at(slab({ outline: rect(c.w - 1.4, c.line ?? 0.9, 0.2), h: 0.8, edge: 0.08, foot: 0, bottom: false }), 0, c.h + 0.05, 0))))
    }
    if (c.style === 'puck') { // A round cap with a hollow for one finger.
      meshes.push(mesh(c.role, button({ outline: circle(c.w / 2, 72), h: c.h, edge: c.edge, dish: c.dip ?? 1.2, draft: 0.3 })))
      meshes.push(mesh(c.lineRole, lay(at(slab({ outline: rect(c.w * 0.62, c.line ?? 0.9, 0.3), h: 0.9, edge: 0.05, foot: 0, bottom: false }), 0, c.h - (c.dip ?? 1.2) * 0.86, 0))))
    }
    meshes.push(mesh('gap', lay(at(slab({ outline: rect(1.2, 6, 0.4), h: 5, edge: 0.05, foot: 0 }), 0, 1, 0))))
    const p = (value - 0.5) * travel
    this.part(id, { type: 'slide', name, help, value, travel, along, detent, height: c.h }, x + (turn ? p : 0), c.gap, z - (turn ? 0 : p), meshes)
    const [w, d] = turn ? [c.l + travel, c.w] : [c.w, c.l + travel]
    return this.foot_({ id, kind: 'slider', shape: 'rect', w, d, x, z, along, high: c.h + c.gap, under: turn ? { w: body.l, d: body.w, h: body.h } : { w: body.w, d: body.l, h: body.h } })
  }
  /** Scale beside a slider. */
  scale({ x, z, travel, along = 'z', count = 11, length = 2.4, width = 0.22, long = [], gap = 0, sides = [1], role }) {
    for (let i = 0; i < count; i++) for (const s of sides) {
      const p = (i / (count - 1) - 0.5) * travel, l = long.includes(i) ? length * 1.7 : length
      along === 'z' ? this.line(x + s * gap, z + p, x + s * (gap + l), z + p, width, role) : this.line(x + p, z + s * gap, x + p, z + s * (gap + l), width, role)
    }
    return this
  }

  /** The wheel turns in a round well. You pass its meshes, built around its own axis, with y = 0 at the surface of the face. */
  wheel({ id = 'wheel', name = 'Wheel', help, x, z, r, gap = 1.2, well = true, wellEdge = 0.6, high = 6, meshes, body, press = 0.4, motor = false, y = 0 }) {
    if (well) this.cut(circle(r + gap, 160), x, z, wellEdge)
    this.part(id, { type: 'spin', name, help, r, press, motor, height: high }, x, y, z, meshes)
    return this.foot_({ id, kind: 'wheel', shape: 'round', r, x, z, high, under: body ?? { w: 80, d: 80, h: 18 } })
  }

  /** Flush glass with the picture under it. `aw` x `ah` is the part that lights up. */
  screen({ id = 'screen', x, z, w, d, r = 3, aw, ah, ax = 0, az = 0, up = 0, gap = 0.25, thick = 7, name = 'Screen', help, live = false, body }) {
    this.cut(rect(w + gap * 2, d + gap * 2, r + gap), x, z, 0.3)
    this.solid('glass', slab({ outline: rect(w, d, r), h: 2, edge: 0.35, foot: 0.1 }), x, up - 0.05, z)
    const plane = new PlaneGeometry(aw, ah).rotateX(-Math.PI / 2)
    const m = mesh('screen', plane)
    const g = this.part(id, { type: 'screen', name, help, live, aw, ah }, x + ax, up - 0.03, z + az, [m])
    return this.foot_({ id, kind: 'screen', shape: 'rect', corner: r, w, d, x, z, high: 0, under: body ?? { w, d, h: thick } })
  }

  /** A row of small lights under a strip of dark glass. `level` 0 to 1 says how many are lit. */
  meter({ id, x, z, n = 12, step = 5, w = 5, h = 2.2, level = 0.6, columns = 1, pitch = 8, warn = 2, clip = 1, r = 0.5, glass = true, pad = 2 }) {
    const total = n * step
    const W = w + (columns - 1) * pitch + pad * 2, D = total + pad * 2 - (step - h)
    if (glass) { this.cut(rect(W + 0.4, D + 0.4, 1.7), x, z, 0.3); this.solid('glass', slab({ outline: rect(W, D, 1.5), h: 2, edge: 0.3, foot: 0.1 }), x, -0.05, z) }
    for (let c = 0; c < columns; c++) for (let i = 0; i < n; i++) {
      const on = i < Math.round(n * (Array.isArray(level) ? level[c] : level)), kind = i >= n - clip ? 'Clip' : i >= n - clip - warn ? 'Warn' : 'Good'
      this.solid(on ? `led${kind}` : 'ledOff', flat(rect(w, h, r)), x + (c - (columns - 1) / 2) * pitch, 0, z + total / 2 - (i + 0.5) * step)
    }
    return this.foot_({ id, kind: 'meter', shape: 'rect', w: W, d: D, x, z, high: 0, under: { w: W, d: D, h: 5 } })
  }

  lamp(role, x, z, r = 1.1) { this.cut(circle(r + 0.15, 24), x, z, 0.1); return this.solid(role, turned({ profile: [[0, 0.25], [r * 0.7, 0.2], [r, 0, 0.1], [r, -1]], segments: 28 }), x, 0, z) }

  // ---- openings
  opening(role, outline, x, z, { deep = 6, edge = 0.25, lining } = {}) {
    this.cut(outline, x, z, edge)
    this.solid(role, flat(outline), x, -deep, z)
    if (lining) this.solid(lining, slab({ outline: outline.map(([a, b]) => [a * 1.02, b * 1.05]), holes: [outline.map(([a, b]) => [a * 0.93, b * 0.84])], h: deep, edge: 0.1, holeEdge: 0.15, foot: 0 }), x, -0.5, z)
    return this
  }
  usbA({ id, x, z, angle = 0, name = 'USB-A for music', help }) {
    const o = rect(13.4, 5.9, 0.5), turn = (g) => g.rotateY(-angle), T = (p) => (angle ? p.map(([a, b]) => [-b, a]) : p)
    this.opening('dark', T(o), x, z, { deep: 9, lining: 'steel' })
    this.solid('tongue', turn(slab({ outline: rect(11.2, 1.9, 0.2), h: 8, edge: 0.2, foot: 0 }).translate(0, -1.2, 0.9)), x, 0, z)
    return this.foot_({ id, kind: 'port', shape: 'rect', w: angle ? 5.9 : 13.4, d: angle ? 13.4 : 5.9, x, z, high: 0, name, help, under: { w: angle ? 8 : 15, d: angle ? 15 : 8, h: 20 } })
  }
  usbC({ id, x, z, angle = 0, name = 'USB-C for music', help }) {
    const o = rect(9.1, 3.4, 1.65), T = (p) => (angle ? p.map(([a, b]) => [-b, a]) : p)
    this.opening('dark', T(o), x, z, { deep: 7, lining: 'steel' })
    this.solid('tongue', slab({ outline: T(rect(6.4, 0.8, 0.2)), h: 6, edge: 0.15, foot: 0 }), x, -1.2, z)
    return this.foot_({ id, kind: 'port', shape: 'rect', w: angle ? 3.4 : 9.1, d: angle ? 9.1 : 3.4, x, z, high: 0, name, help, under: { w: 12, d: 12, h: 12 } })
  }
  jack({ id, x, z, r = 3.2, nut = 5.6, role = 'steel', name, help, high = 1.4 }) {
    this.cut(circle(r + 0.6, 40), x, z, 0.2)
    this.solid(role, turned({ profile: [[r, -3], [r, high, 0.4], [nut, high, 0.4], [nut, 0]], segments: 48, soft: 3 }), x, 0, z)
    this.solid('dark', flat(circle(r + 0.5, 40)), x, -2.8, z)
    return this.foot_({ id, kind: 'port', shape: 'round', r: nut, x, z, high, name, help, under: { w: 16, d: 16, h: 26 } })
  }
  rca({ x, z, ringRole = 'rcaWhite' }) {
    this.solid(ringRole, turned({ profile: [[3.3, 0.1], [3.3, 0.9, 0.2], [5.6, 0.9, 0.3], [5.6, 0]], segments: 40 }), x, 0, z)
    this.solid('steel', turned({ profile: [[1.6, 0.4], [1.6, 7.6, 0.2], [4.1, 8.2, 0.4], [4.1, 0]], segments: 40 }), x, 0, z)
    return this.solid('dark', flat(circle(1.72, 24)), x, 7.2, z)
  }
  /** A round studio socket (XLR). `pins` for an output, holes for an input. */
  xlr({ x, z, pins = true }) {
    this.cut(circle(11.2, 64), x, z, 0.2)
    this.solid('trim', slab({ outline: rect(26, 31, 3), holes: [circle(9.6, 64), move(circle(1.6, 20), 9.5, -12), move(circle(1.6, 20), -9.5, 12)], h: 1.6, edge: 0.4, foot: 0 }), x, 1.6, z)
    this.solid('dark', flat(circle(9.8, 48)), x, pins ? -9 : -0.2, z)
    if (pins) this.solid('steel', turned({ profile: [[8.6, -6], [8.6, 0.2, 0.2], [9.4, 0.2, 0.2], [9.4, -1]], segments: 64 }), x, 0, z) // the metal shell
    for (const a of [-2.4, -0.75, 1.57]) { const px = Math.cos(a) * 4.7, pz = Math.sin(a) * 4.7; pins ? this.solid('steel', turned({ profile: [[0, 0], [1.2, -0.2, 0.5], [1.2, -5]], segments: 20 }), x + px, -4, z + pz) : this.solid('gap', flat(circle(1.4, 20)), x + px, -0.15, z + pz) }
    for (const [a, b] of [[9.5, -12], [-9.5, 12]]) this.screw(x + a, z + b, 1.5, 1.7)
    return this
  }
  ethernet({ x, z }) { return this.opening('dark', poly([[-6, -5.6], [6, -5.6], [6, 3], [3, 3], [3, 5.6], [-3, 5.6], [-3, 3], [-6, 3]], 0.3, 3), x, z, { deep: 9 }).solid('steel', flat(rect(15.4, 13, 0.6), [rect(12.4, 11.6, 0.4)]), x, 0.03, z) }
  power({ x, z, r = 9 }) {
    this.cut(circle(r + 0.3, 64), x, z, 0.3)
    this.solid('trim', button({ outline: circle(r, 64), h: 4.6, edge: 0.5, dish: 0.5 }), x, -3.4, z)
    return this.solid('markLight', merge([arc(2.6, -1.1, 4.24, 0.55), line(0, -3.6, 0, -0.9, 0.55)]), x, 0.78, z)
  }
  screw(x, z, r = 2, y = 0, role = 'screw') {
    const hex = circle(r * 0.52, 6)
    this.solid(role, slab({ outline: circle(r, 32), holes: [hex], h: 1, edge: 0.25, foot: 0, holeEdge: 0.08 }), x, y + 0.15, z)
    return this.solid('dark', flat(circle(r * 0.6, 12)), x, y - 0.7, z)
  }

  /** Puts everything together. Still parts with the same material become one mesh. */
  build() {
    const g = new Group(), { fold } = this
    g.name = this.id
    const all = new Map([...this.solids].map(([role, list]) => [role, fold ? list.map((x) => follow(x, fold)) : list]))
    all.set(this.role, [slab({ outline: this.outline, holes: this.cuts, h: this.h, edge: this.edge, foot: this.foot, holeEdge: 0.3, fold }), ...(all.get(this.role) ?? [])])
    if (this.floor) all.set('dark', [...(all.get('dark') ?? []), slab({ outline: this.outline.map(([x, z]) => [x * 0.95, z * 0.96]), h: 0.4, edge: 0.05, foot: 0, fold: fold && { ...fold, place: (x, y, z) => fold.place(x, y - this.floor, z) } }).translate(0, fold ? 0 : -this.floor, 0)])
    for (const [role, list] of all) g.add(mesh(role, merge(list)))
    if (fold) { // Parts behind the bend sit in a group that is tilted with the plate. Inside it they keep the coordinates of the flat drawing.
      const rear = new Group(), [, y, z] = fold.place(0, 0, fold.back - 10)
      rear.rotation.x = fold.end; rear.name = `${this.id}-rear`
      rear.position.set(0, y - (fold.back - 10) * -Math.sin(fold.end), z - (fold.back - 10) * Math.cos(fold.end))
      for (const p of this.parts) (p.position.z < fold.back ? rear : g).add(p)
      g.add(rear)
    } else if (this.parts.length) g.add(...this.parts)
    const xs = this.outline.map((p) => p[0]), zs = this.outline.map((p) => p[1])
    Object.assign(g.userData, { fit: this.fit, faceRole: this.role, plan: [(Math.max(...xs) + Math.min(...xs)) / 2, (Math.max(...zs) + Math.min(...zs)) / 2, Math.max(...xs) - Math.min(...xs) + 4, Math.max(...zs) - Math.min(...zs) + 4] })
    return g
  }
}

/** Takes a still part from the flat drawing to its place on the bent plate. */
function follow(geometry, fold) {
  const p = geometry.attributes.position, n = geometry.attributes.normal, c = Math.cos(fold.end), s = Math.sin(fold.end)
  for (let i = 0; i < p.count; i++) {
    if (p.getZ(i) < fold.back) { const y = n.getY(i), z = n.getZ(i); n.setXYZ(i, n.getX(i), y * c - z * s, y * s + z * c) }
    p.setXYZ(i, ...fold.place(p.getX(i), p.getY(i), p.getZ(i)))
  }
  return geometry
}

export { arc, at, bend, button, circle, drape, flat, line, move, poly, rect, ring, slab, symbol, text, turned }
