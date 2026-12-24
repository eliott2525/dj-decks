// Checks that the electronics fit inside the boxes of the second round.
//   bun scripts/inside.js [design ...]                    without a name: all three wheels
//   bun scripts/inside.js body190 --move power 0 0 20     moves one part on purpose (x, y, z in mm), to see the check fail. A name of more words goes between quotes
// It also checks that every screw ends in metal, that the sockets in the walls don't touch, and that every size is a real number.
// Every part is a block or a cylinder in its real place, also when it leans. The places come from src/designs/body-parts.js, the sizes from SIZES.md.
// How it measures: two bodies are apart when a direction exists in which their shadows do not touch. The widest gap between the
// shadows is never more than the real distance, so the number in the table is safe.
import { load } from './bundle.js'
import { SIZES } from '../src/sizes.js'

const APART = 2, CLOSE = 1.5 // mm between two parts, and between a part and a corner block: a block is screwed in its place
const BODY = 0, TIGHT = 1 // mm between a part and the black body: it may not touch, and under 1 mm it says "tight"
const TOUCH = 0.05
const LOOSE = 0.5 // mm between a screw and something it doesn't hold, and between two screws
const SOCKETS = 1, RIM = 1 // mm between two sockets, and from a socket to the edge of its wall
const args = process.argv.slice(2), m = args.indexOf('--move'), moved = m < 0 ? null : { id: args[m + 1], by: args.slice(m + 2, m + 5).map(Number) }
if (m >= 0) args.splice(m, 5)
if (moved && !moved.by.every(Number.isFinite)) throw new Error('--move needs a part and three numbers')

// ---- small vectors
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2], sub = (a, b) => a.map((v, i) => v - b[i])
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
const unit = (a) => { const l = Math.hypot(...a); return l < 1e-9 ? null : a.map((v) => v / l) }

/** A solid in the box: its corners, the directions of its faces and of its edges. A cylinder is a prism with 24 sides, drawn around the circle. */
function body(s, sheets) {
  if (s.side) return bar(s.side, s.x[1], s.x[0])
  let points, faces, edges
  if (s.box) {
    const [w, h, d] = s.box.map((v) => v / 2)
    points = [-w, w].flatMap((x) => [-h, h].flatMap((y) => [-d, d].map((z) => [x, y, z]))); faces = edges = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
  } else if (s.prism) {
    const c = s.prism, h = s.h / 2, ways = c.map((p, i) => { const q = c[(i + 1) % c.length]; return unit([q[0] - p[0], 0, q[1] - p[1]]) }).filter(Boolean)
    points = c.flatMap(([x, z]) => [[x, -h, z], [x, h, z]]); edges = [[0, 1, 0], ...ways]; faces = [[0, 1, 0], ...ways.map(([x, , z]) => [z, 0, -x])]
  } else {
    const n = 24, r = s.round / Math.cos(Math.PI / n), h = s.h / 2, lie = ([x, y, z]) => (s.along === 'z' ? [x, z, y] : s.along === 'x' ? [y, x, z] : [x, y, z])
    const dir = (i) => [Math.cos((i * 2 * Math.PI) / n), 0, Math.sin((i * 2 * Math.PI) / n)]
    points = Array.from({ length: n }, (_, i) => dir(i)).flatMap(([x, , z]) => [lie([x * r, -h, z * r]), lie([x * r, h, z * r])])
    faces = [lie([0, 1, 0]), ...Array.from({ length: n / 2 }, (_, i) => lie(dir(i + 0.5)))]; edges = [lie([0, 1, 0]), ...Array.from({ length: n / 2 }, (_, i) => lie(dir(i)))]
  }
  const turn = s.turn ?? 0, spin = ([x, y, z]) => [x * Math.cos(turn) + z * Math.sin(turn), y, z * Math.cos(turn) - x * Math.sin(turn)]
  const S = s.frame ?? sheets[s.sheet], a = S ? (S.tilt * Math.PI) / 180 : 0, lean = ([x, y, z]) => [x, y * Math.cos(a) - z * Math.sin(a), y * Math.sin(a) + z * Math.cos(a)]
  const place = (p) => { const [x, y, z] = lean(spin(p).map((v, i) => v + s.at[i])); return S ? [x, y + S.y, z + S.z] : [x, y, z] }, way = (v) => lean(spin(v))
  return { points: points.map(place), faces: faces.map(way), edges: edges.map(way) }
}
/** A long bar with a given side view, as [z, y], from `x0` to `x1`. */
const bar = (side, x1, x0 = -x1) => ({ points: side.flatMap(([z, y]) => [[x0, y, z], [x1, y, z]]), faces: [[1, 0, 0], ...side.map(([z, y], i) => { const [b, a] = side[(i + 1) % side.length]; return unit([0, z - b, a - y]) })], edges: [[1, 0, 0], ...side.map(([z, y], i) => { const [b, a] = side[(i + 1) % side.length]; return unit([0, a - y, b - z]) })] })

/** Is this point of the box inside a piece of metal? */
function within(p, s, sheets) {
  if (s.side) { // a plate or a bar with this side view
    const [x, y, z] = p; let inside = false
    s.side.forEach(([az, ay], i) => { const [bz, by] = s.side[(i + 1) % s.side.length]; if (ay > y !== by > y && z < ((bz - az) * (y - ay)) / (by - ay) + az) inside = !inside })
    return inside && x >= s.x[0] - 1e-6 && x <= s.x[1] + 1e-6
  }
  const q = sub(s.sheet ? seen(sheets[s.sheet], p) : p, s.at)
  return s.box ? q.every((v, i) => Math.abs(v) <= s.box[i] / 2 + 1e-6) : Math.hypot(q[0], q[2]) <= s.round + 1e-6 && Math.abs(q[1]) <= s.h / 2 + 1e-6
}
/** From the box to a sheet, and from a sheet to the box. */
const turnBy = (S) => { const a = (S.tilt * Math.PI) / 180; return [Math.cos(a), Math.sin(a)] }
const seen = (S, [x, y, z]) => { const [c, s] = turnBy(S), a = y - S.y, b = z - S.z; return [x, a * c + b * s, b * c - a * s] }
const real = (S, [x, y, z]) => { const [c, s] = turnBy(S); return [x, S.y + y * c - z * s, S.z + y * s + z * c] }
/** The names of the pieces that hold the end of a screw, or null when a part of its thread is in the air or too near to the outside. */
function holds(s, metal, faces, sheets) {
  const k = s.dir.findIndex((v) => v), [u, v] = [0, 1, 2].filter((i) => i !== k), names = new Set(), S = sheets[s.sheet]
  for (const r of [0, s.r + SIZES.inside.screw.wall - 0.01]) for (let i = 0; i < (r ? 24 : 1); i++) for (const deep of [0.02, 0.35, 0.7, 1].map((q) => s.long - s.hold * q + (q === 1 ? 0.1 : 0))) {
    const p = [...s.at]; p[k] += s.dir[k] * deep; p[u] += Math.cos((i * Math.PI) / 12) * r; p[v] += Math.sin((i * Math.PI) / 12) * r
    const at = S ? real(S, p) : p, hit = metal.filter((m) => within(at, m, sheets)).map((m) => m.id)
    if (!hit.length && S && p[1] <= 0 && p[1] >= -S.thick) { const f = faces.find((f) => f.id.endsWith(s.sheet)); if (f && inLoop([p[0], p[2]], f.outline) && !f.cuts.some((c) => inLoop([p[0], p[2]], c.outline))) hit.push(`the ${s.sheet} sheet`) }
    if (!hit.length) return null
    hit.forEach((n) => names.add(n))
  }
  return [...names]
}
const inLoop = ([x, z], loop) => { let inside = false; loop.forEach(([ax, az], i) => { const [bx, bz] = loop[(i + 1) % loop.length]; if (az > z !== bz > z && x < ((bx - ax) * (z - az)) / (bz - az) + ax) inside = !inside }); return inside }

/** At least this many mm lie between two bodies. Below 0: they are inside each other. */
function gap(a, b) {
  let best = -Infinity
  const middle = (o) => o.points.reduce((s, p) => s.map((v, i) => v + p[i] / o.points.length), [0, 0, 0])
  const ways = [...a.faces, ...b.faces, unit(sub(middle(a), middle(b))), ...a.edges.flatMap((e) => b.edges.map((f) => unit(cross(e, f))))]
  for (const p of a.corners ??= a.points.slice(0, 8)) for (const q of (b.corners ??= b.points.slice(0, 8))) ways.push(unit(sub(p, q))) // corner to corner
  for (const w of ways) {
    if (!w) continue
    let a0 = Infinity, a1 = -Infinity, b0 = Infinity, b1 = -Infinity
    for (const p of a.points) { const v = dot(w, p); if (v < a0) a0 = v; if (v > a1) a1 = v }
    for (const p of b.points) { const v = dot(w, p); if (v < b0) b0 = v; if (v > b1) b1 = v }
    const g = Math.max(b0 - a1, a0 - b1); if (g > best) best = g
  }
  if (!Number.isFinite(best)) throw new Error('a distance is not a number')
  return best
}
const between = (A, B) => { let best = Infinity; for (const a of A) for (const b of B) best = Math.min(best, gap(a, b)); return best }

/** How far a body stays from the floor, the walls, the side plates and the two sheets. */
function toBody(o, part, profile, half, sheets) {
  const [[front], [, y1], [zm, ym], [back, y3], [, floor]] = [profile[0], profile[1], profile[2], profile[3], profile[4]], out = []
  const least = (f) => Math.min(...o.points.map(f))
  out.push(['the floor', least(([, y]) => y - floor), part.on === 'floor'], ['the side plate', least(([x]) => half - Math.abs(x))], ['the front wall', least(([, , z]) => front - z), part.on === 'wall-front'], ['the back wall', least(([, , z]) => z - back), part.on === 'wall-back'])
  if (part.on.startsWith('lid') || part.through) return out
  // The roof is the higher one of two slopes. A body may only be above one of them where it is below the other.
  const slope = (z0, a, z, b) => { const k = (b - a) / (z - z0), l = Math.hypot(1, k); return ([, y, q]) => (a + k * (q - z0) - y) / l }
  const roofs = [slope(front, y1, zm, ym), slope(zm, ym, back, y3)]
  out.push(['the sheets', Math.max(least(roofs[0]), least(roofs[1]), Math.min(least((p) => Math.max(roofs[0](p), roofs[1](p))), o.points.length ? between([o], roofBars(profile, half)) : Infinity))])
  return out
}
const roofBars = ([, [front, y1], [zm, ym], [back, y3]], half) => [bar([[front, y1], [zm, ym], [zm, ym + 80], [front, y1 + 80]], half), bar([[zm, ym], [back, y3], [back, y3 + 80], [zm, ym + 80]], half)]

const NAMES = { panel: 'screen panel', computer: 'computer with cooler', sound: 'sound card', power: 'power part', reader: 'board for the keys', bearing: 'wheel bearing', sensor: 'wheel sensor', wheel: 'wheel', cable: 'flat cable' }
/** The computer sits on pillars of the panel, as its maker planned it. These two only may not touch. And two rooms for cables may meet when it is the same cable. */
const SAME = [['panel', 'computer'], ['cable', 'computer'], ['cable', 'sound'], ['sound', 'sound sockets'], ['sound', 'sockets of player 1'], ['sound', 'sockets of player 2']]

const same = (p, q) => (p.bracket && q.id === 'panel') || (q.bracket && p.id === 'panel') || SAME.some(([x, y]) => (x === p.id && y === q.id) || (x === q.id && y === p.id))

/** Every number in a list of solids, screws or sizes that is not a real number, by its place. */
function broken(o, path = '', out = [], known = new Set()) {
  if (typeof o === 'number') { if (!Number.isFinite(o)) out.push(path) } else if (o && typeof o === 'object' && !known.has(o)) { known.add(o); if (o.isObject3D || o.isBufferGeometry) return out; for (const [k, v] of Object.entries(o)) broken(v, path ? `${path}.${k}` : k, out, known) }
  return out
}
const wrong = (name, list) => { console.log(`\n${name}`); for (const b of list) console.log('  WRONG  ', b); failed += list.length }

/** Two sockets, or a socket and a screw, may not touch, and none may stick out of its wall. */
function wallsOf(list, walls) {
  const bad = []
  for (const [side, wall] of Object.entries(walls)) {
    const all = [...list.filter((s) => s.side === side).map((s) => { const k = SIZES.inside.socket[s.type]; return { id: s.id, x: s.x, y: s.y, w: Math.max(k.face[0], k.w ?? k.r * 2), h: Math.max(k.face[1], k.h ?? k.r * 2) } }), ...wall.screws.map((s) => ({ id: s.id, x: s.x, y: s.y, w: s.r * 2, h: s.r * 2, screw: true }))]
    all.forEach((a, i) => {
      const rim = Math.min(wall.w / 2 - Math.abs(a.x) - a.w / 2, a.y - a.h / 2 - wall.low, wall.top - a.y - a.h / 2)
      if (rim < RIM - TOUCH) bad.push(`${a.id} is ${rim.toFixed(1)} mm from the edge of the ${side} wall, at least ${RIM} is needed`)
      for (const b of all.slice(i + 1)) { const g = Math.max(Math.abs(a.x - b.x) - (a.w + b.w) / 2, Math.abs(a.y - b.y) - (a.h + b.h) / 2); if (g < SOCKETS) bad.push(`${a.id} and ${b.id} are ${g.toFixed(1)} mm apart in the ${side} wall, at least ${SOCKETS} is needed`) }
    })
  }
  return bad
}

let failed = 0
for (const design of await load(args.length ? args : ['body124', 'body190', 'body238'])) {
  const early = broken(design.params); if (early.length) { wrong(design.name, [`${early.length} sizes are not a number: ${early.slice(0, 4).join(', ')} ...`]); continue }
  let made
  try { made = design.build() } catch (e) { wrong(design.name, [`the model can't be built: ${e.message}`]); continue }
  const { parts, sheets, profile, hold, sockets, walls, faces } = made, lost = broken({ sizes: design.params, parts, profile, hold, sockets, walls })
  if (lost.length) { wrong(design.name, [`${lost.length} sizes are not a number: ${lost.slice(0, 4).join(', ')} ...`]); continue }
  const names = [...new Set(Object.values(parts).flat().map((p) => p.id))]
  if (moved && !names.includes(moved.id)) { wrong(design.name, [`there is no part "${moved.id}". The parts are: ${names.join(', ')}`]); continue }
  for (const kind of ['player', 'mixer']) {
    const half = (kind === 'player' ? sheets.field.w : design.params.mixer.w) / 2 - design.params.body.back - design.params.body.plate, bad = [], tight = new Map()
    const shift = (id, s) => (moved?.id !== id ? s : s.side ? { side: s.side.map(([z, y]) => [z + moved.by[2], y + moved.by[1]]), x: s.x.map((v) => v + moved.by[0]) } : { ...s, at: s.at.map((v, i) => v + moved.by[i]) })
    const list = parts[kind].map((p) => {
      const go = (s) => shift(p.id, s)
      return { ...p, name: NAMES[p.id] ?? p.id, bodies: p.solids.map((s) => body(go(s), sheets)), spaces: [...(p.rooms ?? []), ...(p.asks ?? [])].map((r) => ({ id: r.id, b: [body(go(r), sheets)] })), free: p.air && [body(go(p.air), sheets)], near: [Infinity, ''] }
    })
    // The bar: each piece is cut in two at the joint, because the measuring needs shapes without a hollow side.
    const { screws, metal } = hold[kind]
    list.push({ id: 'joint', name: 'bar under the joint', fixed: true, on: 'body', bodies: hold[kind].bar.flatMap(({ x: [x0, x1], side: [a, b, m, c, d] }) => [bar([a, b, m, [m[0], a[1]]], x1, x0), bar([d, c, m, [m[0], a[1]]], x1, x0)]), spaces: [], near: [Infinity, ''] })
    for (const s of screws) {
      const at = s.at.map((v, i) => v + (s.dir[i] * s.long) / 2), along = s.dir[0] ? 'x' : s.dir[1] ? 'y' : 'z'
      list.push({ id: s.id, name: s.id, screw: s, on: 'body', bodies: [body({ round: s.r, h: s.long, along, at, sheet: s.sheet }, sheets)], spaces: [], near: [Infinity, ''] })
      const ends = holds(s, metal.map((m) => ({ ...shift(m.id, m), id: m.id })), faces.filter((f) => f.id.startsWith(kind)), sheets)
      if (!ends) bad.push(`${s.id}: its last ${s.hold} mm are not in metal, or less than ${SIZES.inside.screw.wall} mm of metal is around them`)
      if (s.on === 'bracket' && !parts[kind].some((p) => p.bracket && p.solids.some((o) => within(real(sheets[s.sheet], s.at.map((v, i) => v + s.dir[i])), shift(p.id, o), sheets)))) bad.push(`${s.id} doesn't go through its bracket`)
      if (s.on === 'floor' && s.at[1] - s.high < LOOSE) bad.push(`the head of ${s.id} is ${(s.at[1] - s.high).toFixed(1)} mm above the table, at least ${LOOSE} is needed`)
    }
    bad.push(...wallsOf(sockets[kind], walls[kind]))
    /** A screw may touch what it holds. */
    const grips = (s, q) => q.block || q.id === 'joint' || (s.on === 'bracket' && (q.bracket || q.id === 'panel'))

    const near = (p, g, who) => { if (g < p.near[0]) p.near = [g, who] }
    let pairs = 0
    list.forEach((p, i) => {
      for (const q of list.slice(i + 1)) {
        const g = between(p.bodies, q.bodies), sheetOnly = p.f && q.f // two controls in one sheet: scripts/fit.js holds the rule for those
        pairs++
        const wall = p.id === 'joint' || q.id === 'joint', drill = p.screw || q.screw, need = drill ? LOOSE : wall ? BODY : sheetOnly || same(p, q) ? 0 : p.block || q.block ? CLOSE : APART
        if ((p.screw && grips(p.screw, q)) || (q.screw && grips(q.screw, p)) || (p.block && q.id === 'joint')) continue
        if (!same(p, q)) { near(p, g, q.name); near(q, g, p.name) }
        if (wall && !drill && g >= 0 && g < TIGHT) tight.set(p.name + q.name, [g, `${p.name} is ${g.toFixed(1)} mm from the ${q.name}`])
        if (g < need - TOUCH) bad.push(g < 0 ? `${p.name} and ${q.name} are inside each other` : `${p.name} and ${q.name} are ${g.toFixed(1)} mm apart, at least ${need} is needed`)
      }
      if (p.id !== 'joint' && !p.screw) for (const o of p.bodies) for (const [who, g, stands] of toBody(o, p, profile, half, sheets)) {
        if (!stands && !p.block) near(p, g, who)
        if (g < BODY - TOUCH) bad.push(`${p.name} goes ${(-g).toFixed(1)} mm into ${who}`)
        else if (!stands && !p.block && g < TIGHT && !(tight.get(p.name + who)?.[0] <= g)) tight.set(p.name + who, [g, `${p.name} is ${g.toFixed(1)} mm from ${who}`])
      }
      // Room for cables, and free air above the cooler. Nothing else may be in it.
      for (const [id, b] of [...p.spaces.map((r) => [`room for the ${r.id}`, r.b]), ...(p.free ? [['free air above the cooler', p.free]] : [])]) {
        for (const q of list) if (q !== p) {
          const g = between(b, q.bodies); if (g < -TOUCH) bad.push(`${q.name} is ${(-g).toFixed(1)} mm into the ${id}`)
          for (const r of q.spaces) if (list.indexOf(q) > i && !same(p, q) && between(b, r.b) < -TOUCH) bad.push(`the ${id} and the room for the ${r.id} are in the same place`)
        }
        for (const [who, g] of toBody(b[0], { on: p.on.startsWith('lid') ? 'lid' : 'x' }, profile, half, sheets)) if (g < -TOUCH) bad.push(`the ${id} is too short: ${(-g).toFixed(1)} mm are behind ${who}`)
      }
    })
    console.log(`\n${design.name}, ${kind}: ${list.length} parts, ${pairs} pairs measured`)
    const controls = list.filter((p) => p.f), show = list.filter((p) => !p.f && !p.block && !p.screw && p.id !== 'joint' && p.id !== 'wheel')
    const row = (p) => console.log(`  ${p.name.padEnd(24)} ${`${p.near[0].toFixed(1)} mm`.padStart(8)} free   next to ${p.near[1]}`)
    show.forEach(row)
    const blocks = list.filter((p) => p.block), first = (l) => l.reduce((a, b) => (b.near[0] < a.near[0] ? b : a)), b0 = first(list.filter((p) => p.block && Number.isFinite(p.near[0])))
    row({ name: `${blocks.length} corner blocks`, near: b0.near })
    console.log(`  ${screws.length} screws, ${screws.length - bad.filter((b) => /are not in metal/.test(b)).length} of them end in metal`)
    const c = controls.reduce((a, b) => (b.near[0] < a.near[0] ? b : a)); row({ name: `${controls.length} controls`, near: [c.near[0], `${c.near[1]} (${c.id})`] })
    const trays = controls.filter((p) => p.tray)
    for (const [k, [, w]] of tight) if (!trays.some((p) => k.startsWith(p.name))) console.log('  tight  ', w)
    if (kind === 'player' && trays.length) console.log('           The black trays below the keys are cut off 0.5 mm before the walls and the side plates.')
    for (const b of bad) console.log('  WRONG  ', b)
    failed += bad.length
  }
}
console.log(failed ? `\n${failed} problems` : '\nEverything fits')
process.exitCode = failed ? 1 : 0
