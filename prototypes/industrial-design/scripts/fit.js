// Checks that hands fit and that nothing collides. It measures the same numbers the models are built from.
//   bun scripts/fit.js [design ...]      without a name: all designs of the first and the second round
// A slider counts with its whole travel. "Tight" means above the minimum but under what the sources prefer.
import { Box3 } from 'three'
import { load } from './bundle.js'
import { SIZES } from '../src/sizes.js'

const S = SIZES.spacing
/** Smallest and preferred free space between two controls, edge to edge. */
const RULES = {
  'key key': [S.buttonGapMin, S.buttonGapMin], 'knob knob': [S.knobGapMin, S.knobGapMin], 'key knob': [S.buttonToKnobGap - 3, S.buttonToKnobGap],
  'slider slider': [S.sliderCapGapMin, S.sliderCapGapMin], 'key slider': [10, 13], 'knob slider': [10, 13],
  'key wheel': [5, 8], 'knob wheel': [8, 13], 'slider wheel': [10, 13], 'port wheel': [8, 10],
  'key port': [6, 10], 'knob port': [8, 13], 'port slider': [8, 13], 'port port': [4, 6],
  // The head of a screw in a sheet. The glass doesn't move, so it may lie closer.
  'key screw': [3, 5], 'knob screw': [3.5, 5], 'screw slider': [5, 8], 'screw wheel': [3, 5], 'port screw': [3, 5], 'meter screw': [3, 5], 'screen screw': [0.8, 1], 'screw screw': [3, 5],
}
/** For a design with `strict: true`: what the sources prefer, for the controls that are used while mixing. */
const STRICT = { ...RULES, 'key key': [S.buttonGapPreferred, S.buttonGapPreferred], 'knob knob': [S.knobGapPreferred, S.knobGapPreferred], 'key knob': [S.buttonToKnobGap, S.buttonToKnobGap], 'key slider': [S.buttonToKnobGap, S.buttonToKnobGap], 'knob slider': [S.buttonToKnobGap, S.buttonToKnobGap], 'key wheel': [8, 8], 'slider wheel': [13, 13], 'knob port': [13, 13] }
const EDGE = { key: 4, knob: 5, slider: 5, wheel: 0, port: 5, screen: 3, meter: 3, screw: 2.5 }
const half = (f) => (f.shape === 'round' ? [f.r, f.r] : [f.w / 2, f.d / 2])

function gap(a, b) {
  const dx = Math.abs(a.x - b.x), dz = Math.abs(a.z - b.z)
  if (a.shape === 'round' && b.shape === 'round') return Math.hypot(dx, dz) - a.r - b.r
  if (a.shape === 'round') return gap(b, a)
  if (b.shape === 'round') { const x = Math.max(0, dx - a.w / 2), z = Math.max(0, dz - a.d / 2); return x || z ? Math.hypot(x, z) - b.r : -b.r }
  const x = dx - (a.w + b.w) / 2, z = dz - (a.d + b.d) / 2
  return x < 0 && z < 0 ? Math.max(x, z) : Math.hypot(Math.max(0, x), Math.max(0, z))
}
function toEdge(f, outline) {
  const c = (f.corner ?? 0) * 0.293, [w, d] = half(f).map((v) => v - c), round = f.shape === 'round' // c: how far a round corner stays behind a sharp one
  const points = round ? Array.from({ length: 32 }, (_, i) => [f.x + Math.cos(i / 5.093) * f.r, f.z + Math.sin(i / 5.093) * f.r]) : [[-w, -d], [w, -d], [w, d], [-w, d]].map(([a, b]) => [f.x + a, f.z + b])
  let best = Infinity
  for (const [x, z] of points) {
    let inside = false, near = Infinity
    outline.forEach(([ax, az], i) => {
      const [bx, bz] = outline[(i + 1) % outline.length], l = (bx - ax) ** 2 + (bz - az) ** 2, t = l ? Math.max(0, Math.min(1, ((x - ax) * (bx - ax) + (z - az) * (bz - az)) / l)) : 0
      near = Math.min(near, Math.hypot(x - ax - t * (bx - ax), z - az - t * (bz - az)))
      if (az > z !== bz > z && x < ((bx - ax) * (z - az)) / (bz - az) + ax) inside = !inside
    })
    best = Math.min(best, inside ? near : -near)
  }
  return best
}
const mm = (v) => `${v.toFixed(1)} mm`

/** The places of all sizes that are not a real number. */
function broken(o, path, out = [], known = new Set()) {
  if (typeof o === 'number') { if (!Number.isFinite(o)) out.push(path) } else if (o && typeof o === 'object' && !known.has(o)) { known.add(o); if (o.isObject3D || o.isBufferGeometry) return out; for (const [k, v] of Object.entries(o)) broken(v, `${path}.${k}`, out, known) }
  return out
}
/** How far the drawn shape of a round control reaches from its middle. */
function reach(group) {
  let r = 0
  group.traverse((m) => { if (m.isMesh) { const p = m.geometry.attributes.position; for (let i = 0; i < p.count; i++) r = Math.max(r, Math.hypot(p.getX(i) + (m === group ? 0 : m.position.x), p.getZ(i) + (m === group ? 0 : m.position.z))) } })
  return r
}
/** Faults of the whole design: broken numbers, a width that is too small, drawn shapes that are too large, boxes that overlap. */
function whole(design, { faces, boxes }) {
  const bad = [], lost = [...broken(design.params, 'sizes'), ...faces.flatMap((f) => [...broken(f.fit, f.id), ...broken(f.outline, `${f.id}.outline`), ...broken(f.cuts, `${f.id}.cuts`), ...broken(f.labels, `${f.id}.labels`)]), ...broken(boxes.map((b) => b.x), 'boxes')]
  if (lost.length) return [`${lost.length} sizes are not a number: ${lost.slice(0, 4).join(', ')} ...`]
  const { need, widths, wheel } = design.params
  if (need !== undefined && widths[wheel] < need - 0.01) bad.push(`a wheel of ${wheel} mm needs a box of ${need.toFixed(1)} mm wide, it is ${widths[wheel]}`)
  if (/^body/.test(design.id) && !design.strict) bad.push('this design has to follow the strict rules: strict: true is missing')
  for (const face of faces) for (const f of face.fit) if (f.shape === 'round' && !f.hidden) { const part = face.parts.find((p) => p.name === f.id), r = part && reach(part); if (r > f.r + 0.1) bad.push(`${face.id}: ${f.id} is drawn with a radius of ${mm(r)}, but it counts as ${mm(f.r)}`) }
  // The nut that holds a knob sits inside the hollow knob.
  const N = SIZES.inside.nut, nut = N.r + N.wall + N.free
  if (/^body/.test(design.id)) for (const face of faces) for (const f of face.fit) if (f.kind === 'knob' && f.r < nut) bad.push(`${face.id}: ${f.id} has a radius of ${mm(f.r)}, its nut needs ${mm(nut)}`)
  const sides = boxes.map((b) => { const { min, max } = new Box3().setFromObject((b.group ?? boxes.find((o) => o.id === b.copyOf).group)); return { id: b.id, from: b.x + min.x, to: b.x + max.x } }).sort((a, b) => a.from - b.from)
  sides.slice(1).forEach((b, i) => { const g = b.from - sides[i].to; if (g < 0) bad.push(`box ${sides[i].id} and box ${b.id} are ${mm(-g)} inside each other`) })
  return bad
}

let failed = 0
const names = process.argv.slice(2)
for (const design of names.length ? await load(names) : [...await load([]), ...await load(['body124', 'body190', 'body238'])]) {
  const lost = broken(design.params, 'sizes'); let made
  try { if (lost.length) throw new Error(`${lost.length} sizes are not a number: ${lost.slice(0, 4).join(', ')} ...`); made = design.build() } catch (e) { console.log(`\n${design.name}\n  WRONG   the model can't be built: ${e.message}`); failed++; continue }
  const { faces, room, inside = {}, allow = [] } = made, rules = design.strict ? STRICT : RULES, bad = whole(design, made), tight = []
  let pairs = 0, least = {}
  for (const face of faces) {
    const list = [...face.fit.filter((f) => !f.hidden), ...(face.screws ?? [])], say = (a, b) => `${face.id}: ${a.id} and ${b.id}`
    const ok = (a, b) => allow.some(([x, y]) => (x === a.id && y === b.id) || (x === b.id && y === a.id))
    for (let i = 0; i < list.length; i++) for (let j = i + 1; j < list.length; j++) {
      const a = list[i], b = list[j], kind = [a.kind, b.kind].sort().join(' '), g = gap(a, b), [min, good] = rules[kind] ?? [2, 3]
      if (!Number.isFinite(g)) { bad.push(`${say(a, b)}: the distance is not a number`); continue }
      pairs++; if (!(least[kind]?.[0] < g)) least[kind] = [g, say(a, b)]
      if (g < min - 0.01) { if (!ok(a, b)) bad.push(`${say(a, b)} are ${mm(g)} apart, at least ${min} is needed`) } else if (g < good - 0.01) tight.push(`${say(a, b)} are ${mm(g)} apart, ${good} is better`)
      if (a.under && b.under) { // The parts below the metal.
        const over = (p, q) => Math.abs(p.x - q.x) < (p.under.w + q.under.w) / 2 - 0.05 && Math.abs(p.z - q.z) < (p.under.d + q.under.d) / 2 - 0.05
        if (over(a, b)) bad.push(`${say(a, b)} hit each other under the metal`)
      }
    }
    for (const f of list) {
      const e = toEdge(f, face.outline), need = f.edge ?? EDGE[f.kind] ?? 3 // `edge` on a control: a part that may come closer, or hang over, on purpose
      if (e < need - 0.01) bad.push(`${face.id}: ${f.id} is ${mm(e)} from the edge, at least ${need} is needed`)
      if (face.fold) { const [, d] = half(f); if (f.z + d > face.fold.back && f.z - d < face.fold.z) bad.push(`${face.id}: ${f.id} lies on the bend`) }
      const free = room?.(face.id, f.x, f.z)
      if (f.under && free !== undefined && f.under.h > free) bad.push(`${face.id}: ${f.id} is ${f.under.h} mm deep, only ${mm(free)} is free`)
      for (const p of inside[face.id] ?? []) if (f.under && !(p.block && f.kind === 'screen') && // the panel is no plain block: scripts/inside.js measures its real shape
        Math.abs(p.x - f.x) < (p.w + f.under.w) / 2 && Math.abs(p.z - f.z) < (p.d + f.under.d) / 2 && f.under.h > p.top) bad.push(`${face.id}: ${f.id} hits the ${p.id}`)
    }
    for (const p of (inside[face.id] ?? []).filter((q) => !q.block)) { const free = room?.(face.id, p.x, p.z + p.d / 2); if (free !== undefined && p.top + p.h > free) bad.push(`${face.id}: the ${p.id} needs ${mm(p.top + p.h)}, only ${mm(free)} is free`) }
    for (const [i, l] of face.labels.entries()) {
      const t = { ...l, shape: 'rect' }
      for (const f of list) if (gap(t, f) < 0.8) bad.push(`${face.id}: the word ${l.id} is ${mm(gap(t, f))} from ${f.id}`)
      for (const o of face.labels.slice(i + 1)) if (gap(t, { ...o, shape: 'rect' }) < 0.8) bad.push(`${face.id}: the words ${l.id} and ${o.id} are too close`)
    }
  }
  console.log(`\n${design.name}: ${faces.reduce((n, f) => n + f.fit.length, 0)} controls and openings, ${pairs} pairs measured`)
  for (const [k, [g, who]] of Object.entries(least).sort()) if (g < 60) console.log(`  closest ${k.replace(' ', ' to ').padEnd(18)} ${mm(g).padStart(8)}   ${who}`)
  for (const t of tight) console.log('  tight  ', t)
  for (const b of bad) console.log('  WRONG  ', b)
  failed += bad.length
}
console.log(failed ? `\n${failed} problems` : '\nEverything fits')
process.exitCode = failed ? 1 : 0
