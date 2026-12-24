// Checks that the electronics fit inside the boxes of the second round.
//   bun scripts/inside.js [design ...]                    without a name: all three wheels
//   bun scripts/inside.js body190 --move power 0 0 20     moves one part on purpose (x, y, z in mm), to see the check fail
// Every part is a block or a cylinder in its real place, also when it leans. The places come from src/designs/body-parts.js, the sizes from SIZES.md.
// How it measures: two bodies are apart when a direction exists in which their shadows do not touch. The widest gap between the
// shadows is never more than the real distance, so the number in the table is safe.
import { load } from './bundle.js'

const APART = 2 // mm between two parts
const BODY = 0, TIGHT = 1 // mm between a part and the black body: it may not touch, and under 1 mm it says "tight"
const TOUCH = 0.05
const args = process.argv.slice(2), m = args.indexOf('--move'), moved = m < 0 ? null : { id: args[m + 1], by: args.slice(m + 2, m + 5).map(Number) }
if (m >= 0) args.splice(m, 5)
if (moved && !moved.by.every(Number.isFinite)) throw new Error('--move needs a part and three numbers')

// ---- small vectors
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2], sub = (a, b) => a.map((v, i) => v - b[i])
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
const unit = (a) => { const l = Math.hypot(...a); return l < 1e-9 ? null : a.map((v) => v / l) }

/** A solid in the box: its corners, the directions of its faces and of its edges. A cylinder is a prism with 24 sides, drawn around the circle. */
function body(s, sheets) {
  let points, faces, edges
  if (s.box) {
    const [w, h, d] = s.box.map((v) => v / 2)
    points = [-w, w].flatMap((x) => [-h, h].flatMap((y) => [-d, d].map((z) => [x, y, z]))); faces = edges = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
  } else if (s.prism) {
    const c = s.prism, h = s.h / 2, ways = c.map((p, i) => { const q = c[(i + 1) % c.length]; return unit([q[0] - p[0], 0, q[1] - p[1]]) }).filter(Boolean)
    points = c.flatMap(([x, z]) => [[x, -h, z], [x, h, z]]); edges = [[0, 1, 0], ...ways]; faces = [[0, 1, 0], ...ways.map(([x, , z]) => [z, 0, -x])]
  } else {
    const n = 24, r = s.round / Math.cos(Math.PI / n), h = s.h / 2, lie = ([x, y, z]) => (s.along === 'z' ? [x, z, y] : [x, y, z])
    const dir = (i) => [Math.cos((i * 2 * Math.PI) / n), 0, Math.sin((i * 2 * Math.PI) / n)]
    points = Array.from({ length: n }, (_, i) => dir(i)).flatMap(([x, , z]) => [lie([x * r, -h, z * r]), lie([x * r, h, z * r])])
    faces = [lie([0, 1, 0]), ...Array.from({ length: n / 2 }, (_, i) => lie(dir(i + 0.5)))]; edges = [lie([0, 1, 0]), ...Array.from({ length: n / 2 }, (_, i) => lie(dir(i)))]
  }
  const turn = s.turn ?? 0, spin = ([x, y, z]) => [x * Math.cos(turn) + z * Math.sin(turn), y, z * Math.cos(turn) - x * Math.sin(turn)]
  const S = sheets[s.sheet], a = S ? (S.tilt * Math.PI) / 180 : 0, lean = ([x, y, z]) => [x, y * Math.cos(a) - z * Math.sin(a), y * Math.sin(a) + z * Math.cos(a)]
  const place = (p) => { const [x, y, z] = lean(spin(p).map((v, i) => v + s.at[i])); return S ? [x, y + S.y, z + S.z] : [x, y, z] }, way = (v) => lean(spin(v))
  return { points: points.map(place), faces: faces.map(way), edges: edges.map(way) }
}
/** A long bar through the box with a given side view, as [z, y]. */
const bar = (side, half) => ({ points: side.flatMap(([z, y]) => [[-half, y, z], [half, y, z]]), faces: [[1, 0, 0], ...side.map(([z, y], i) => { const [b, a] = side[(i + 1) % side.length]; return unit([0, z - b, a - y]) })], edges: [[1, 0, 0], ...side.map(([z, y], i) => { const [b, a] = side[(i + 1) % side.length]; return unit([0, a - y, b - z]) })] })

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

const NAMES = { panel: 'screen panel', computer: 'computer with cooler', sound: 'sound card', power: 'power part', reader: 'board for the keys', bearing: 'wheel bearing', sensor: 'wheel sensor', wheel: 'wheel' }
/** The computer sits on pillars of the panel, as its maker planned it. These two only may not touch. And two rooms for cables may meet when it is the same cable. */
const SAME = [['panel', 'computer'], ['sound', 'sound sockets'], ['sound', 'sockets of player 1'], ['sound', 'sockets of player 2']]

const same = (p, q) => SAME.some(([x, y]) => (x === p.id && y === q.id) || (x === q.id && y === p.id))

let failed = 0
for (const design of await load(args.length ? args : ['body124', 'body190', 'body238'])) {
  const { parts, sheets, profile } = design.build()
  for (const kind of ['player', 'mixer']) {
    const half = (kind === 'player' ? sheets.field.w : design.params.mixer.w) / 2 - design.params.body.back - design.params.body.plate, bad = [], tight = new Map()
    const list = parts[kind].map((p) => {
      const go = (s) => (moved?.id === p.id ? { ...s, at: s.at.map((v, i) => v + moved.by[i]) } : s)
      return { ...p, name: NAMES[p.id] ?? p.id, bodies: p.solids.map((s) => body(go(s), sheets)), spaces: (p.rooms ?? []).map((r) => ({ id: r.id, b: [body(go(r), sheets)] })), free: p.air && [body(go(p.air), sheets)], near: [Infinity, ''] }
    })
    if (moved && !list.some((p) => p.id === moved.id) && kind === 'player') console.log(`(${kind}: no part ${moved.id})`)
    const [zm, ym] = profile[2], f = Math.tan((sheets.field.tilt * Math.PI) / 180) * 9, s = Math.tan((sheets.screen.tilt * Math.PI) / 180) * 9
    list.push({ id: 'joint', name: 'bar under the joint', fixed: true, on: 'body', bodies: [bar([[zm + 9, ym - 7], [zm + 9, ym - f], [zm, ym], [zm, ym - 7]], half), bar([[zm - 9, ym - 7], [zm - 9, ym + s], [zm, ym], [zm, ym - 7]], half)], spaces: [], near: [Infinity, ''] })

    const near = (p, g, who) => { if (g < p.near[0]) p.near = [g, who] }
    let pairs = 0
    list.forEach((p, i) => {
      for (const q of list.slice(i + 1)) {
        const g = between(p.bodies, q.bodies), sheetOnly = p.f && q.f // two controls in one sheet: scripts/fit.js holds the rule for those
        pairs++; near(p, g, q.name); near(q, g, p.name)
        const wall = p.id === 'joint' || q.id === 'joint', need = wall ? BODY : sheetOnly || same(p, q) ? 0 : APART
        if (wall && g >= 0 && g < TIGHT) tight.set(p.name + q.name, [g, `${p.name} is ${g.toFixed(1)} mm from the ${q.name}`])
        if (g < need - TOUCH) bad.push(g < 0 ? `${p.name} and ${q.name} are inside each other` : `${p.name} and ${q.name} are ${g.toFixed(1)} mm apart, at least ${need} is needed`)
      }
      if (p.id !== 'joint') for (const o of p.bodies) for (const [who, g, stands] of toBody(o, p, profile, half, sheets)) {
        if (!stands) near(p, g, who)
        if (g < BODY - TOUCH) bad.push(`${p.name} goes ${(-g).toFixed(1)} mm into ${who}`)
        else if (!stands && g < TIGHT && !(tight.get(p.name + who)?.[0] <= g)) tight.set(p.name + who, [g, `${p.name} is ${g.toFixed(1)} mm from ${who}`])
      }
      // Room for cables, and free air above the cooler. Nothing else may be in it.
      for (const [id, b] of [...p.spaces.map((r) => [`room for the ${r.id}`, r.b]), ...(p.free ? [['free air above the cooler', p.free]] : [])]) {
        for (const q of list) if (q !== p) {
          const g = between(b, q.bodies); if (g < -TOUCH) bad.push(`${q.name} is in the ${id}`)
          for (const r of q.spaces) if (list.indexOf(q) > i && !same(p, q) && between(b, r.b) < -TOUCH) bad.push(`the ${id} and the room for the ${r.id} are in the same place`)
        }
        for (const [who, g] of toBody(b[0], { on: p.on.startsWith('lid') ? 'lid' : 'x' }, profile, half, sheets)) if (g < -TOUCH) bad.push(`the ${id} is too short: ${(-g).toFixed(1)} mm are behind ${who}`)
      }
    })
    console.log(`\n${design.name}, ${kind}: ${list.length} parts, ${pairs} pairs measured`)
    const controls = list.filter((p) => p.f), show = list.filter((p) => !p.f && p.id !== 'joint' && p.id !== 'wheel')
    const row = (p) => console.log(`  ${p.name.padEnd(24)} ${`${p.near[0].toFixed(1)} mm`.padStart(8)} free   next to ${p.near[1]}`)
    show.forEach(row)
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
