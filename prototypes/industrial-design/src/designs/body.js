// The second round: one body for two identical players and a mixer, with a wheel of 124, 190 or 238 mm.
// Two flat sheets of grey aluminium lie on a black body made from flat parts. No bend and no milling: everything is cut flat and held by screws.
// The field sheet lies almost flat under your hands. The screen sheet leans back. They meet in one straight open joint, and that line runs on through all three boxes.
import { Group } from 'three'
import { Face, at, button, circle, flat, merge, mesh, move, onBackWall, onFrontWall, poly, rect, sideways, slab, text, turned } from '../kit/face.js'
import { draw, hanging, parts, SOCKET } from './body-parts.js'

/** Every size in one place, in millimetres. Provisional. Everything else follows from these by the rules in `measure`. */
export const P = {
  between: 3, // free space between two boxes
  margin: 12, // free metal around the glass, the keys and the wheel
  sheet: { thick: 4, corner: 14, inner: 0.8, edge: 0.7, joint: 1.2, screw: 7.5 }, // `inner`: corners at the joint. `screw`: from both edges, so it lands in the side plate
  field: { tilt: 3, front: 33 }, // `front`: height of the front edge above the table
  lean: { tilt: 22 },
  body: { back: 5.5, plate: 4, wall: 3, low: 4 }, // `back`: how far the black body is set back. `low`: height of the feet
  screen: { w: 222.51, d: 139.95, r: 3, aw: 197.21, ah: 114.65, deep: 13.1 }, // 9 inch, 1280 x 720. Its back is in sizes.js
  widths: { 124: 324, 190: 324, 238: 366 },
  wheel: { high: 10, gap: 1.3, seam: 1.5 },
  keys: { w: 40, d: 17, r: 4, big: 20, loop: 15, gap: 13, group: 17 }, // `big`, `loop`: radius of Cue and Play, and of the loop knob. `group`: between the loop and Cue
  browse: { r: 23, h: 17, jump: { w: 22, gap: 13 }, usb: 56 }, // `usb`: from the middle of the glass back to the sockets
  tempo: { travel: 100, cap: { w: 26, l: 15, h: 12, dip: 2.2 } },
  gaps: { wheelKey: 8, wheelSlider: 13, knob: 25 }, // the free space we want, see SIZES.md
  mixer: { w: 240, eqAt: 92, faderAt: 46, r: 8.5, filter: 14, master: 18, key: 26, travel: 60, cap: { w: 22, l: 14, h: 12, dip: 2.2 }, glass: 50, kind: { w: 21, d: 9.5, deep: 1.6 } },
}

const RAD = Math.PI / 180
const LOOK = { font: 'hanken', size: 2.4, track: 0.05 }
const KNOB = { h: 14, edge: 0.7, dish: 0.5, taper: 0.4, grip: { count: 40, depth: 0.42, shape: 'flute' }, pointer: 'line', line: 1.1 }

// ---- the rules

/** Works out every place from the list above, for one wheel. */
function measure(wheel) {
  const m = P.margin, K = P.keys, r = wheel / 2, w = P.widths[wheel], G = P.gaps, S = P.screen, capW = P.tempo.cap.w / 2
  const two = wheel < 150 // A small wheel: the loop and Cue and Play stand side by side.
  const wide = wheel > 220 // A big wheel: the sockets for music go left of the glass, above the left column.
  const loops = [K.loop * 2, K.d, K.d], decks = [K.big * 2, K.big * 2]
  const column = [...loops, ...decks].reduce((a, b) => a + b) + K.gap * 3 + K.group
  const d = Math.max(wheel, two ? 0 : column) + 2 * m, lean = S.d + 2 * m

  // From left to right.
  const left = -w / 2 + m, inner = left + K.w
  const glass = (wide ? inner : left) + S.w / 2
  const side = P.browse.jump.w + P.browse.jump.gap / 2
  const axis = wide ? w / 2 - m - side : (glass + S.w / 2 + w / 2) / 2 // Browse, Jump and Tempo share this line, in the middle of the free metal
  const cue = left + K.w / 2, loopAt = two ? inner + K.gap + K.w / 2 : cue, from = loopAt + K.w / 2, to = axis - capW
  const spare = to - from - wheel - G.wheelKey - G.wheelSlider
  const wheelAt = from + G.wheelKey + spare / 2 + r

  // From the back to the front.
  const stack = (sizes, gaps, start) => { const out = []; let z = start; sizes.forEach((s, i) => { out.push(z + s / 2); z += s + (gaps[i] ?? 0) }); return out }
  let rows
  if (two) {
    const long = (list) => list.reduce((a, b) => a + b) + K.gap * (list.length - 1)
    rows = [...stack(loops, [K.gap, K.gap], -long(loops) / 2), ...stack(decks, [K.gap], -long(decks) / 2)]
  } else {
    const free = d - 2 * m - column, more = Math.min(3, free / 6)
    rows = stack([...loops, ...decks], [K.gap + more, K.gap + more, K.group + free - more * 3, K.gap + more], -d / 2 + m)
  }

  // Seen from the side: z and y of the two sheets. y = 0 is the table.
  const a = P.field.tilt * RAD, b = P.lean.tilt * RAD, t = P.sheet.thick, half = P.sheet.joint / 2
  const deep = (d + half) * Math.cos(a) + (lean + half) * Math.cos(b), front = deep / 2, crease = { z: front - (d + half) * Math.cos(a), y: P.field.front + (d + half) * Math.sin(a) }
  const back = crease.z - (lean + half) * Math.cos(b), high = crease.y + (lean + half) * Math.sin(b)
  const field = { tilt: P.field.tilt, w, d, thick: t, y: P.field.front + (d / 2) * Math.sin(a), z: front - (d / 2) * Math.cos(a) }
  const screen = { tilt: P.lean.tilt, w, d: lean, thick: t, y: crease.y + (half + lean / 2) * Math.sin(b), z: crease.z - (half + lean / 2) * Math.cos(b) }
  const ring = 7 + r * 0.074 // the outer ring that you push; the disc inside it is where you scratch
  return { wheel, r, ring, disc: 2 * (r - ring), w, d, lean, two, wide, left, glass, axis, cue, loopAt, wheelAt, rows, front, back, high, crease, sheets: { field, screen }, size: { d: deep, h: high } }
}

/** From a point on a sheet (x, y out of the sheet, z towards you) to its place in the box. */
export function inBox({ tilt, y, z }, [px, py, pz]) { const c = Math.cos(tilt * RAD), s = Math.sin(tilt * RAD); return [px, y + py * c - pz * s, z + py * s + pz * c] }
/** The other way: from a place in the box to the drawing of a sheet. */
export function onSheet({ tilt, y, z }, [px, py, pz]) { const c = Math.cos(tilt * RAD), s = Math.sin(tilt * RAD), dy = py - y, dz = pz - z; return [px, dy * c + dz * s, dz * c - dy * s] }
/** Height above the table of the plane `deep` mm under a sheet, straight above or below z. */
const under = ({ tilt, y, z }, deep, at) => y - deep / Math.cos(tilt * RAD) + (z - at) * Math.tan(tilt * RAD)

/** The black body from the side, as [z, y]. `out` is the outline of the side plates, `inside` the free room. */
function outline(M) {
  const { field, screen } = M.sheets, t = P.sheet.thick, B = P.body, F = M.front - B.back, R = M.back + B.back
  const meet = (deep) => { const f = Math.tan(field.tilt * RAD), s = Math.tan(screen.tilt * RAD), z = (under(screen, deep, 0) - under(field, deep, 0)) / (s - f); return [z, under(field, deep, z)] }
  const shape = (front, back, low) => [[front, low], [front, under(field, t, front)], meet(t), [back, under(screen, t, back)], [back, low]]
  return { out: shape(F, R, B.low), inside: shape(F - B.wall, R + B.wall, B.low + B.wall) }
}

// ---- the box

/** Button head screws. Each place is [x, y, z, side]. `side`: 0 looks up, 1 looks right, -1 looks left. */
function screws(places, r = 2.2, role = 'screw') {
  const head = [], deep = []
  for (const [x, y, z, side = 0] of places) {
    const set = (g) => (side ? g.rotateZ((-side * Math.PI) / 2) : g).translate(x, y, z)
    head.push(set(turned({ profile: [[r * 0.4, 0.4], [r * 0.42, 1.2, 0.08], [r * 0.7, 1.1, 0.35], [r, 0.3, 0.2], [r, -0.3]], segments: 40 })))
    deep.push(set(slab({ outline: circle(r * 0.46, 6), h: 0.3, edge: 0, foot: 0 }).translate(0, 0.45, 0)))
  }
  return [mesh(role, merge(head)), mesh('dark', merge(deep))]
}
const named = (name, ...children) => { const g = new Group(); g.name = name; g.add(...children); return g }

/** An outline with big corners on the outside of the box and almost sharp ones at the joint. */
function tab(w, d, frontIsOut) {
  const big = rect(w, d, P.sheet.corner, { smooth: 2.4 }), small = rect(w, d, P.sheet.inner), [back, front] = frontIsOut ? [small, big] : [big, small]
  return [...back.filter(([x, z]) => z < 0 && x > 0), ...front.filter(([, z]) => z > 0), ...back.filter(([x, z]) => z < 0 && x < 0)]
}
function sheet(id, w, d, frontIsOut) {
  const f = new Face({ id, outline: tab(w, d, frontIsOut), h: P.sheet.thick, edge: P.sheet.edge, foot: 0.4, role: 'body', floor: 0, look: LOOK }), s = P.sheet.screw, x = w / 2 - s, z = d / 2 - s // below every hole hangs a black tray, see body-parts.js: you never look into the box
  for (const m of screws([[-x, 0, -z], [x, 0, -z], [-x, 0, z], [x, 0, z]])) f.solid(m.userData.role, m.geometry)
  return f
}

/** A flat sheet is really flat: its two faces get one normal, so no reflection bends between two holes. Use it before the sheet is turned or moved. */
function level(g, h) {
  const p = g.attributes.position, n = g.attributes.normal
  for (let i = 0; i < p.count; i++) if (Math.abs(p.getY(i)) < 1e-4) n.setXYZ(i, 0, 1, 0); else if (Math.abs(p.getY(i) + h) < 1e-4) n.setXYZ(i, 0, -1, 0)
  return g
}
/** Builds a face and levels its own sheet. */
function built(face) { const g = face.build(); for (const o of g.children) if (o.userData.role === face.role) level(o.geometry, face.h); return g }

/** Two side plates, a floor, two walls and a bar under the joint. The two sheets lie on top. */
function box(M, w, field, lean, front, back) {
  const g = new Group(), B = P.body, { out, inside } = outline(M), x = w / 2 - B.back - B.plate / 2, room = w - 2 * (B.back + B.plate)
  const [F, , meet, R] = [out[0][0], 0, out[2], out[3][0]]

  // Air holes in the side plates, under the high part, on lines that follow the slope of the screen.
  const holes = []
  for (let i = 0; i < 15; i++) for (let j = 0; j < 4; j++) { const z = R + 22 + i * 6.5; if (z < meet[0] - 24) holes.push([z, under(M.sheets.screen, P.sheet.thick, z) - 13 - j * 6.5]) }
  const sidePlate = { outline: poly(out.map(([z, y]) => [z, y, 0.6])), holes: holes.filter(([, y]) => y > 16).map(([z, y]) => move(circle(1.7, 20), z, y)) }, base = rect(room, F - R - 2 * B.wall, 0.5)
  const side = (s) => named(s < 0 ? 'side-left' : 'side-right',
    mesh('plinth', at(sideways(level(slab({ ...sidePlate, h: B.plate, edge: 0.3, foot: 0.3, holeEdge: 0.2 }), B.plate), B.plate), s * x, 0, 0)),
    mesh('dark', at(sideways(slab({ outline: [[R + 8, 14], [meet[0] - 12, 14], [meet[0] - 12, meet[1]], [R + 8, out[3][1] - 8]], h: 0.4, edge: 0, foot: 0 }), 0.4), s * (x - B.plate / 2 - 0.3), 0, 0)),
    ...screws([[F - 9, 12], [meet[0], 12], [R + 9, 12], [R + 9, out[3][1] - 14]].map(([z, y]) => [s * (x + B.plate / 2 - 0.05), y, z, s]), 2.2, 'screwBody'))
  g.add(side(-1), side(1))

  const ground = B.low + B.wall
  g.add(named('floor', mesh('plinth', at(slab({ outline: base, h: B.wall, edge: 0.2 }), 0, ground, (F + R) / 2))))
  g.add(named('feet', mesh('foot', merge([-1, 1].flatMap((a) => [F - 20, R + 20].map((z) => at(button({ outline: circle(10, 40), h: B.low + 0.2, edge: 0.7 }), a * (w / 2 - 34), 0, z)))))))
  // A thin black strip lies in the joint, so the line stays dark right to its ends, where the metal hangs over.
  const lean_ = Math.tan(((P.field.tilt + P.lean.tilt) / 2) * RAD), seam = (deep, half) => [M.crease.z - deep * lean_ + half, M.crease.y - deep], half = P.sheet.joint / 2
  g.add(named('bar', mesh('dark', sideways(slab({ outline: [[meet[0] + 9, meet[1] - 7], [meet[0] + 9, under(M.sheets.field, P.sheet.thick, meet[0] + 9) - 0.05], [meet[0], meet[1] - 0.05], [meet[0] - 9, under(M.sheets.screen, P.sheet.thick, meet[0] - 9) - 0.05], [meet[0] - 9, meet[1] - 7]], h: room, edge: 0, foot: 0 }), room)),
    mesh('gap', sideways(slab({ outline: [seam(1.6, half + 0.2), seam(1.6, -half - 0.2), seam(P.sheet.thick, -half - 0.4), seam(P.sheet.thick, half + 0.4)], h: w - 0.8, edge: 0, foot: 0 }), w - 0.8))))
  g.add(named('wall-front', onFrontWall(built(front), F, front.centre)), named('wall-back', onBackWall(built(back), -R, back.centre)))

  for (const [name, face, s] of [['lid-field', field, M.sheets.field], ['lid-screen', lean, M.sheets.screen]]) {
    const metal = built(face), lid = named(name, metal)
    lid.position.set(0, s.y, s.z); lid.rotation.x = s.tilt * RAD
    g.add(lid)
  }
  // Every flat piece of the black body, for the cost: `n` equal pieces, `t` thick.
  const plates = [{ id: 'side', n: 2, t: B.plate, ...sidePlate }, { id: 'floor', n: 1, t: B.wall, outline: base, holes: [] }, ...[front, back].map((f) => ({ id: f.id.split('-')[1], n: 1, t: B.wall, outline: f.outline, holes: f.cuts.map((c) => c.outline) })), { id: 'bar', n: 1, t: 7, outline: rect(room, 18), holes: [] }]
  return { group: g, profile: inside, plates }
}
/** The front or back wall, with its middle height remembered. */
function wall(id, M, w, isBack) {
  const { inside, out } = outline(M), top = (isBack ? inside[3][1] : inside[1][1]) - 0.1, low = P.body.low, W = w - 2 * (P.body.back + P.body.plate)
  const f = new Face({ id, outline: rect(W, top - low, 0.6), h: P.body.wall, edge: 0.3, foot: 0, role: 'plinth', floor: 0, look: { ...LOOK, mark: 'markLight', size: 2.2 } })
  f.centre = (top + low) / 2; f.width = W; f.up = (y) => f.centre - y // from a height above the table to z on this wall
  if (isBack) for (const m of screws([-1, 1].flatMap((s) => [[s * (W / 2 - 7), 0, f.up(11)], [s * (W / 2 - 7), 0, f.up(top - 8)]]), 2.2, 'screwBody')) f.solid(m.userData.role, m.geometry)
  return f
}

/** The body of a socket behind the wall. You see it when the lids are off, and it closes the hole. */
const HOUSING = { power: [circle(9.6, 48), 3.6], jack: [rect(13, 13, 1), 3.2], ethernet: [rect(17, 15, 0.6), 9.2], xlr: [circle(11.8, 48), 9.2], rca: [circle(5.6, 24), 3] } // outline, and where it closes. How deep it goes: `socket` in sizes.js
function housing(f, kind, x, z) {
  const [shape, from] = HOUSING[kind], t = P.body.wall - 0.05, h = SOCKET[kind].deep - from
  if (from > 5) f.solid('trim', slab({ outline: shape, holes: [kind === 'xlr' ? circle(10.6, 48) : rect(13, 12, 0.4)], h: from - t + 0.2, edge: 0, foot: 0 }), x, -t, z)
  if (kind === 'rca') return f.solid('steel', slab({ outline: circle(7.7, 6), h: 2.4, edge: 0.2, foot: 0 }), x, -t, z).solid('trim', slab({ outline: shape, h: h - 9, edge: 0, foot: 0.4 }), x, -t, z).solid('steel', slab({ outline: circle(1.6, 12), h: 9, edge: 0, foot: 0.3 }), x, -from - h + 9, z)
  f.solid('trim', slab({ outline: shape, h, edge: 0, foot: 0.4 }), x, -from, z)
}

// ---- parts that belong to the family

/** A turned disc in a fluted ring, with a hollow for one finger. The wheel and the Browse knob are the same shape in two sizes. */
function disc({ r, ring, high, seam, dish, dishAt, count, depth = 1.25, low = 0 }) {
  const top = r - ring, inner = top + seam, shoulder = high - ring * 0.18, floor = Math.min(1.3, ring * 0.15)
  const holes = dish ? [{ outline: move(circle(dish, 72), 0, -dishAt), edge: Math.min(0.45, dish * 0.05) }] : []
  return [
    mesh('wheelRim', turned({ profile: [[inner, shoulder], [inner, high, 0.4], [r - ring * 0.16, high - 0.2, ring * 0.12], [r, high - 0.2 - ring * 0.17, 0.6], [r, low + 1.4, 0.5], [r - 1.4, low + 0.4, 0.4], [r - 1.4, low - (low ? 0 : 5)]], soft: 5, grip: { count, depth, from: low + 1.4, to: shoulder, shape: 'flute', fine: 6 } })),
    mesh('gap', at(slab({ outline: circle(inner + 0.4, 160), holes: [circle(top - 0.6, 160)], h: 0.3, edge: 0, foot: 0, bottom: false }), 0, high - floor, 0)),
    mesh('wheelTop', at(slab({ outline: circle(top, 200), holes, h: 3, edge: 0.4, foot: 0, bottom: false }), 0, high, 0)),
    ...(dish ? [mesh('wheelDish', button({ outline: circle(dish - 0.05, 72), h: 4, edge: 0.05, dish: dish * 0.27, rings: 16 }), [0, high - 4.3, -dishAt])] : []),
  ]
}
/** Gives the last knob of a face another shape. */
const reshape = (f, meshes) => { const g = f.parts.at(-1); g.clear(); g.add(...meshes) }

const BELOW = 6.4 // from the edge of a knob to the middle of its word. The word is in front of the knob: behind it, the knob would hide it
const word = (f, string, x, z, o = {}) => f.text(string, x, z, o.size ?? LOOK.size, o)

/** Puts the electronics into a finished box. What stands on the floor goes into the group `inside`, what hangs under a sheet into the group `under` of its lid. */
function filled(M, kind, made, faces) {
  const list = [...parts(M, P, kind), ...faces.flatMap((f) => hanging(M, P, kind, f))], drawn = draw(M, P, kind, list)
  made.group.add(drawn.inside)
  for (const s of ['field', 'screen']) made.group.getObjectByName(`lid-${s}`).add(drawn[s])
  return { ...made, faces, parts: list }
}

// ---- the player

function player(M) {
  const K = P.keys, B = P.browse, f = sheet('player-field', M.w, M.d, true), s = sheet('player-screen', M.w, M.lean, false), r = M.r

  const { ring } = M, top = r - ring
  f.wheel({
    x: M.wheelAt, z: 0, r, gap: P.wheel.gap, high: P.wheel.high, help: 'Lay a hand on top to scratch or to search. Push the ring to nudge the track.',
    body: { w: Math.min(80, r), d: Math.min(80, r), h: 18 },
    meshes: [
      ...disc({ r, ring, high: P.wheel.high, seam: P.wheel.seam, dish: 8.5 + r * 0.037, dishAt: top * 0.71, count: Math.round(r * 1.26) }),
      mesh('markAccent', at(slab({ outline: rect(1.3, ring * 0.5, 0.3), h: 0.5, edge: 0.08, foot: 0, bottom: false }), 0, P.wheel.high - 0.04, -r + ring * 0.5)),
    ],
  })

  // The left column: the loop, Cue and Play.
  const [zKnob, zIn, zOut, zCue, zPlay] = M.rows, L = M.loopAt, wide = rect(K.w, K.d, K.r)
  f.knob({ id: 'loop-size', name: 'Loop', help: 'Push it to start or leave a loop. Turn it for a loop half as long or twice as long.', x: L, z: zKnob, r: K.loop, endless: true, push: true, body: { w: 13.4, d: 13.4, h: 12 }, style: { ...KNOB, h: 13, edge: 1.1, dish: 1.1, grip: { count: 40, depth: 0.7, shape: 'flute' }, pointer: 'dot', dot: 1.5, dotAt: 0.68, roles: { cap: 'capLoop', pointer: 'dimpleLoop' } } })
  word(f, '½', L - K.w / 2 + 1, zKnob, { size: 2.8 }); word(f, '2×', L + K.w / 2 - 1.2, zKnob, { size: 2.5 })
  const loop = { x: L, outline: wide, size: 2.9, on: true, h: 2.4, lamp: { role: 'lampLoop', kind: 'bar', w: 7, d: 1.4, x: K.w / 2 - 7.5 } }
  f.key({ ...loop, id: 'loop-in', name: 'Loop in', help: 'The loop starts here. With Quantize on, it starts exactly on the beat.', z: zIn, label: 'Loop in', labelAt: [-5.4, 0] })
  f.key({ ...loop, id: 'loop-out', name: 'Loop out', help: 'The loop ends here, and it starts to play around. Push the orange knob to leave it.', z: zOut, label: 'Loop out', labelAt: [-4.6, 0] })
  const big = { x: M.cue, outline: circle(K.big, 96), h: 3, travel: 2, edge: 0.9, dish: 0.9, on: true }
  f.key({ ...big, id: 'cue', name: 'Cue', help: 'While the track plays: go back to the start point and wait. While it waits: put the start point here.', z: zCue, label: 'Cue', size: 4, lamp: { role: 'lampCue', kind: 'halo', width: 1.5 } })
  f.key({ ...big, id: 'play', name: 'Play', help: 'Start and pause.', z: zPlay, icon: { name: 'playPause', size: 5.4 }, lamp: { role: 'lampPlay', kind: 'halo', width: 1.5 }, latch: true })

  // The right line: the speed on the field, finding a track on the screen sheet.
  const X = M.axis, T = P.tempo.travel
  f.slider({ id: 'tempo', name: 'Tempo', help: 'The speed of the track. 0 is its own speed.', x: X, z: 0, travel: T, value: 0.5, detent: true, cap: P.tempo.cap })
  f.scale({ x: X, z: 0, travel: T, count: 21, length: 2, gap: 14.6, sides: [1], long: [0, 10, 20] })
  word(f, 'Tempo', X, T / 2 + 14)
  for (const [t, z] of [['−', -T / 2], ['0', 0], ['+', T / 2]]) word(f, t, X + 21, z, { size: 2.6 })

  s.screen({ x: M.glass, z: 0, w: P.screen.w, d: P.screen.d, r: P.screen.r, aw: P.screen.aw, ah: P.screen.ah, body: { w: P.screen.w, d: P.screen.d, h: P.screen.deep }, help: 'The waveform, your tracks and the search. Touch the tabs and the switches.' })
  const j = (B.jump.w + B.jump.gap) / 2, port = M.wide ? M.cue : X, zKeys = P.screen.d / 2 - K.d / 2
  if (M.wide) { s.usbA({ id: 'usb-a', x: port, z: -B.usb, help: 'A stick with your music goes in here.' }).usbC({ id: 'usb-c', x: port, z: -B.usb + 20, help: 'A stick or a disk with your music goes in here.' }); word(s, 'Music', port, -B.usb + 30) }
  else { s.usbA({ id: 'usb-a', x: port - j, z: -B.usb, help: 'A stick with your music goes in here.' }).usbC({ id: 'usb-c', x: port + j, z: -B.usb, help: 'A stick or a disk with your music goes in here.' }); word(s, 'Music', port, -B.usb) }
  s.knob({ id: 'browse', name: 'Browse', help: 'On the waveform: turn it to zoom. In the list: turn it to choose a track, and push it to load.', x: X, z: 0, r: B.r, endless: true, push: true, body: { w: 13.4, d: 13.4, h: 12 }, style: { ...KNOB, h: B.h, pointer: 'none' } })
  reshape(s, disc({ r: B.r, ring: 5.4, high: B.h, seam: 0.9, dish: 6, dishAt: 9.6, count: 48, depth: 0.8, low: 0.01 }))
  word(s, 'Browse', X, B.r + BELOW)
  const jump = { z: zKeys, size: 2.9, outline: rect(B.jump.w, K.d, K.r), h: 2.4 }
  s.key({ ...jump, id: 'jump-back', name: 'Jump back', help: 'Skip back in time, by as many beats as the orange knob says.', x: X - j, icon: { name: 'left', size: 3.2, x: -6.6 }, label: 'Jump', labelAt: [1.8, 0] })
  s.key({ ...jump, id: 'jump-forward', name: 'Jump forward', help: 'Skip forward in time, by as many beats as the orange knob says.', x: X + j, icon: { name: 'right', size: 3.2, x: 6.6 }, label: 'Jump', labelAt: [-1.8, 0] })

  const back = wall('player-back', M, M.w, true), e = back.width / 2, z = back.up(36), t = z - 13
  back.power({ x: -e + 26, z, r: 8.5 }).jack({ x: -e + 54, z, r: 3, nut: 6, high: 2, name: 'Power', help: 'The power goes in here.' }).text('Power', -e + 54, t)
  back.ethernet({ x: e - 78, z }).text('Link', e - 78, t)
  back.rca({ x: e - 44, z }).rca({ x: e - 26, z, ringRole: 'rcaRed' }).text('Sound out', e - 35, t)
  housing(back, 'power', -e + 26, z); housing(back, 'jack', -e + 54, z); housing(back, 'ethernet', e - 78, z)
  for (const x of [e - 44, e - 26]) housing(back, 'rca', x, z)
  return filled(M, 'player', box(M, M.w, f, s, wall('player-front', M, M.w), back), [f, s])
}

// ---- the mixer

/** Places for the two channels. The same rhythm runs from the front edge over the joint to the back. */
function channel(M) {
  const { r, filter, master } = P.mixer, g = P.gaps.knob, m = P.margin, end = M.d / 2 - m, joint = M.lean / 2, half = P.screen.d / 2
  const high = -end + P.keys.loop // on one line with the loop knob of a big player
  if (M.two) { // The field is short. The filter moves behind the joint.
    const step = -high, f = half + 0.6 - BELOW - filter, e = f - filter - g - r
    return { high, mid: high + step, low: high + 2 * step, filter: f, effect: e, master: e - r - g - master, row: high, level: high + step, base: end }
  }
  const last = end - P.keys.big, gap = (last - high - r * 5 - filter) / 3, step = gap + 2 * r // the filter lies on one line with Play
  return { high, mid: high + step, low: high + 2 * step, filter: last, effect: joint - (step - (M.d / 2 + high)), master: -half + master + 4, row: high + step, level: high, base: last + filter + BELOW + LOOK.size / 2 }
}

function mixer(M) {
  const X = P.mixer, w = X.w, f = sheet('mixer-field', w, M.d, true), s = sheet('mixer-screen', w, M.lean, false), C = channel(M)
  const below = (face, x, z, r, string) => word(face, string, x, z + r + BELOW)
  const zFader = C.base - 5.2 - 4.4 - (X.travel + X.cap.l) / 2

  for (const [name, id, side, volume] of [['1', 'a', -1, 0.86], ['2', 'b', 1, 0.12]]) { // the number is the one on the screen of that player
    const x = side * X.eqAt, y = side * X.faderAt
    const knob = (face, k, string, help, z, r, value) => {
      face.knob({ id: `${k}-${id}`, name: `${string} ${name}`, help, x, z, r, value, style: r > 10 ? { ...KNOB, h: 16, grip: { ...KNOB.grip, count: 60 } } : KNOB })
      face.ticksAround(x, z, r + 2.7, { count: 3, length: 1.6 }); below(face, x, z, r, string)
    }
    knob(s, 'effect', 'Effect', `How much echo or reverb player ${name} gets.`, C.effect, X.r, side < 0 ? -1 : -0.4)
    knob(f, 'high', 'High', 'The treble, like hi-hats.', C.high, X.r, 0)
    knob(f, 'mid', 'Mid', 'Voices and melodies.', C.mid, X.r, side * 0.15)
    knob(f, 'low', 'Low', 'The bass. Swap it between two tracks.', C.low, X.r, side < 0 ? 0 : -0.95)
    knob(M.two ? s : f, 'filter', 'Filter', 'Left takes away the treble, right takes away the bass. In the middle it does nothing.', C.filter, X.filter, side < 0 ? 0 : -0.35)
    f.key({ id: `cue-${id}`, name: `Headphones ${name}`, help: `Hear player ${name} in your headphones before the room does.`, x: y, z: C.row, outline: rect(X.key, P.keys.d, P.keys.r), h: 2.4, icon: { name: 'phones', size: 5, z: 1.8 }, latch: true, on: side > 0, lamp: { role: 'lampCue', kind: 'bar', w: 6, d: 1.1, z: -4.4 } })
    f.slider({ id: `volume-${id}`, name: `Volume ${name}`, help: `How loud player ${name} is in the room.`, x: y, z: zFader, travel: X.travel, value: volume, cap: X.cap })
    f.scale({ x: y, z: zFader, travel: X.travel, count: 11, length: 2, gap: 13, sides: [-side], long: [0, 10] })
    word(f, name, y, C.base - 2.6, { size: 5.2, font: 'hankenBold' })
  }

  // The middle: your headphones. The socket is right below, in the front wall.
  f.knob({ id: 'phones-mix', name: 'Headphones mix', help: 'Left you hear only the next track, right you hear what the room hears.', x: 0, z: C.row, r: X.r, value: -0.5, style: KNOB }).ticksAround(0, C.row, X.r + 2.7, { count: 3, length: 1.6 })
  word(f, 'Next', -10, C.row + X.r + BELOW); word(f, 'Room', 10, C.row + X.r + BELOW)
  f.knob({ id: 'phones-level', name: 'Headphones level', help: 'How loud your headphones are.', x: 0, z: C.level, r: X.r, value: 0, style: KNOB }).ticksAround(0, C.level, X.r + 2.7, { count: 3, length: 1.6 })
  f.icon('phones', -5.6, C.level + X.r + BELOW - 0.8, 3.4); word(f, 'Level', 2.2, C.level + X.r + BELOW)
  f.icon('phones', 0, C.base - 2.4, 5.2)

  // The level lights lie under one piece of glass, as high as the two screens and in line with them.
  const G = P.screen.d, n = 27, step = 4.2, first = G / 2 - 18
  s.cut(rect(X.glass + 0.5, G + 0.5, 3.25), 0, 0, 0.3); s.solid('glass', slab({ outline: rect(X.glass, G, 3), h: 2, edge: 0.35, foot: 0.1 }), 0, -0.05, 0)
  for (const [x, level] of [[-15, 0.74], [-3.6, 0.82], [3.6, 0.78], [15, 0.48]]) for (let i = 0; i < n; i++) s.solid(i < Math.round(n * level) ? (i >= n - 2 ? 'ledClip' : 'ledGood') : i >= n - 2 ? 'ledRed' : 'ledOff', flat(rect(5.6, 1.7, 0.4)), x, 0, first - i * step)
  for (const [t, x] of [['1', -15], ['Room', 0], ['2', 15]]) s.solid('markLight', text(t, { font: LOOK.font, track: LOOK.track, size: 2.4 }), x, 0.02, G / 2 - 10)
  s.foot_({ id: 'meters', kind: 'meter', shape: 'rect', corner: 3, w: X.glass, d: G, x: 0, z: 0, high: 0, under: { w: X.glass, d: G - 14, h: 8 } })

  s.knob({ id: 'master', name: 'Master', help: 'The volume in the room.', x: X.eqAt, z: C.master, r: X.master, value: 0.2, style: { ...KNOB, h: 16 } })
  reshape(s, [...disc({ r: X.master, ring: 4.6, high: 16, seam: 0.8, count: 40, depth: 0.75, low: 0.01 }), mesh('pointerDark', at(slab({ outline: rect(1.2, 8.4, 0.3), h: 0.5, edge: 0.08, foot: 0, bottom: false }), 0, 16.08, -8.4))])
  s.ticksAround(X.eqAt, C.master, X.master + 2.7, { count: 11, length: 1.4, long: [0, 10] }); word(s, 'Master', X.eqAt, C.master + X.master + BELOW)
  const K = X.kind, z = C.master // a small slide switch: a metal button in a dark groove
  s.cut(rect(K.w, K.d, K.d / 2), -X.eqAt, z, 0.4).solid('gap', flat(rect(K.w + 0.4, K.d + 0.4, K.d / 2)), -X.eqAt, -K.deep, z)
  s.part('effect-kind', { type: 'slide', name: 'Echo or Reverb', help: 'Left the effect is an echo, right it is a reverb.', value: 0, travel: K.w - K.d, along: 'x', height: 2.4 }, -X.eqAt - (K.w - K.d) / 2, -K.deep, z, [mesh('key', button({ outline: circle(K.d / 2 - 0.5, 64), h: K.deep + 2.4, edge: 0.6, dish: 0.7 }))])
  s.foot_({ id: 'effect-kind', kind: 'slider', shape: 'rect', w: K.w, d: K.d, x: -X.eqAt, z, along: 'x', high: 2.4, under: { w: K.w, d: 8, h: 9 } })
  word(s, 'Effect', -X.eqAt, z - K.d / 2 - 4); word(s, 'Echo', -X.eqAt - 8, z + K.d / 2 + 5); word(s, 'Reverb', -X.eqAt + 8, z + K.d / 2 + 5)

  const front = wall('mixer-front', M, w)
  front.jack({ id: 'phones', x: 0, z: 0, r: 3.4, nut: 6.4, name: 'Headphones', help: 'The headphones plug in here.' })
  const back = wall('mixer-back', M, w, true), e = back.width / 2, y = back.up(36), t = y - 13
  back.power({ x: -e + 22, z: y, r: 8.5 }).jack({ x: -e + 46, z: y, r: 3, nut: 6, high: 2, name: 'Power', help: 'The power goes in here.' }).text('Power', -e + 46, t)
  for (const [i, k] of ['2', '1'].entries()) { const x = -e + 76 + i * 38; back.rca({ x: x - 8, z: y }).rca({ x: x + 8, z: y, ringRole: 'rcaRed' }).text(`Player ${k}`, x, t); housing(back, 'rca', x - 8, y); housing(back, 'rca', x + 8, y) }
  back.xlr({ x: e - 62, z: y }).xlr({ x: e - 28, z: y }).text('Room', e - 45, y - 20)
  housing(front, 'jack', 0, 0); housing(back, 'power', -e + 22, y); housing(back, 'jack', -e + 46, y); housing(back, 'xlr', e - 62, y); housing(back, 'xlr', e - 28, y)
  return filled(M, 'mixer', box(M, w, f, s, front, back), [f, s])
}

/** Where a computer is, seen from the screen sheet: for scripts/fit.js. In the player it hangs there, in the mixer it stands on the floor below. */
function computerIn(M, list) {
  const { solids: [{ box: [w, h, d], at: [x, y, z], sheet }] } = list.find((p) => p.id === 'computer'), S = M.sheets.screen
  if (sheet) return { id: 'Raspberry Pi 5', x, z, w, d, top: -y - h / 2, h }
  const [a, b, low] = [[z + d / 2, y + h / 2], [z - d / 2, y + h / 2], [z + d / 2, y - h / 2]].map(([z, y]) => onSheet(S, [0, y, z]))
  return { id: 'Raspberry Pi 5', x, z: (a[2] + b[2]) / 2, w, d: a[2] - b[2], top: -a[1], h: a[1] - low[1] }
}

// ---- the design

export function make(wheel) {
  const M = measure(wheel), step = M.w / 2 + P.mixer.w / 2 + P.between, S = M.sheets
  const spot = (sheet_, x, z) => { const [a, b, c] = inBox(sheet_, [x, 4, z]); return [a - step, b, c] } // a point on player A, in the whole setup
  return {
    id: `body${wheel}`, name: `Second round, wheel of ${wheel} mm`, number: 4, wheel, strict: true, params: { ...P, ...M },
    build() {
      const a = player(M), m = mixer(M)
      return {
        boxes: [{ id: 'A', group: a.group, x: -step }, { id: 'M', group: m.group, x: 0 }, { id: 'B', copyOf: 'A', x: step }],
        faces: [...a.faces, ...m.faces],
        // Free depth under the metal, measured square to each sheet, down to the floor of the box.
        room: (id, x, z) => { const s = /screen$/.test(id) ? S.screen : S.field; return (inBox(s, [0, 0, z])[1] - P.body.low - P.body.wall) / Math.cos(s.tilt * RAD) - s.thick },
        inside: { 'player-screen': [computerIn(M, a.parts)], 'mixer-screen': [computerIn(M, m.parts)] },
        // What is inside: scripts/inside.js checks these places. `inBox(sheets.screen, [x, y, z])` gives the place in the box. `profile` is the free room from the side, as [z, y].
        parts: { player: a.parts, mixer: m.parts }, plates: { player: a.plates, mixer: m.plates }, sheets: S, profile: a.profile,
        size: { w: M.w * 2 + P.mixer.w + P.between * 2, d: M.size.d, h: M.size.h },
      }
    },
    roles: {
      key: { color: '#d8dadc', metal: 0.88, rough: 0.46, grain: 'blast' },
      plinth: { color: '#17181a', rough: 0.58 },
      screw: { color: '#a4a6a9', metal: 1, rough: 0.34 }, screwBody: { color: '#6d7074', metal: 1, rough: 0.34 },
      // One meaning for each colour. Amber: loops. Green: it plays. White: Cue, and a function that is on. Red: too loud.
      capLoop: { color: '#f2a01e', metal: 0, rough: 0.46, grain: 'soft' }, dimpleLoop: { color: '#7a4906', metal: 0, rough: 0.6 },
      lampLoop: { color: '#7a4306', glow: ['#ffa21a', 0.5] }, lampCue: { color: '#8a8a86', glow: ['#fff6e8', 1] },
      tongue: { color: '#2a2b2e' },
      ledRed: { color: '#3a1512', metal: 0, rough: 0.35 },
      pointerDark: { color: '#1f2022', metal: 0, rough: 0.6 },
      // Inside the box. Boards are dark green, everything on them is black, white or metal.
      board: { color: '#12402c', rough: 0.5 }, boardLight: { color: '#1d5a3c', rough: 0.5 }, ic: { color: '#141517', rough: 0.55 }, pin: { color: '#d3b467', metal: 1, rough: 0.35 },
      port: { color: '#a3a7ab', metal: 1, rough: 0.32 }, cooler: { color: '#a9adb1', metal: 1, rough: 0.36 }, post: { color: '#c2a866', metal: 1, rough: 0.4 }, holder: { color: '#bfc2c5', metal: 1, rough: 0.34, grain: 'lathe', aniso: 0.5 },
      panelBack: { color: '#1b1c1f', metal: 0.6, rough: 0.5 }, plugWhite: { color: '#e6e4dc', rough: 0.5 }, plugGreen: { color: '#2f7d4e', rough: 0.5 }, ribbon: { color: '#d9d6c8', rough: 0.55 },
    },
    finishes: [
      { id: 'grey', name: 'Matte grey', swatch: '#b4b6b8', roles: {} },
      { id: 'graphite', name: 'Graphite', swatch: '#3a3c40', roles: {
        body: { color: '#4c4d50', rough: 0.54 }, key: { color: '#5a5b5f', rough: 0.5 },
        wheelRim: { color: '#57585c' }, wheelTop: { color: '#6a6c70' }, wheelDish: { color: '#5d5e62' },
        knob: { color: '#0f1011' }, cap: { color: '#0f1011' }, pointerDark: { color: '#f4f4f0' }, screw: { color: '#77797d' }, screwBody: { color: '#4a4c50' },
        mark: { color: '#dcdcd8' }, markSoft: { color: '#9a9da1' }, markKey: { color: '#eeeeea' }, plinth: { color: '#0d0d0e' },
      } },
    ],
    views: {
      setup: { at: [0, 20, 10], turn: -24, tilt: 34, width: 1010 },
      top: { at: [0, 20, 0], turn: 0, tilt: 89, width: 960 },
      player: { at: [-step, 30, 6], turn: -26, tilt: 40, width: 430 },
      wheel: { at: spot(S.field, M.wheelAt - M.r * 0.15, 0), turn: -38, tilt: 28, width: wheel * 1.25 },
      controls: { at: spot(S.field, M.two ? (M.cue + M.loopAt) / 2 + 8 : M.cue + 44, M.two ? 4 : (M.rows[0] + M.rows[4]) / 2 + 8), turn: -16, tilt: 50, width: M.two ? 205 : M.d * 1.42 },
      screen: { at: spot(S.screen, (M.glass + M.axis) / 2 - 30, 0), turn: 14, tilt: 52, width: 415 },
      mixer: { at: [0, 30, 0], turn: -20, tilt: 46, width: 340 },
      back: { at: [0, 30, -100], turn: 158, tilt: 20, width: 960 },
    },
    screen: { back: '#0a0b0c', text: '#f2f2ee', soft: '#8b8f94', wave: '#c9ccd0', played: '#5d6166', bar: '#ff5a36', loop: '#ff9c1a', font: 'B612', strip: true },
  }
}
