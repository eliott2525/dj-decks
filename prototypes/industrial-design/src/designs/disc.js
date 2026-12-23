// Direction 3, Disc. A heavy turned disc lies on top of a low dark body. It is not sunk in: it shines, the body disappears.
// Every corner of a box is a quarter circle around the round control that sits in it. The screen is a thin blade on a hinge behind the disc.
import { BufferGeometry, CatmullRomCurve3, Float32BufferAttribute, Group, TubeGeometry, Vector3 } from 'three'
import { Face, arc, at, button, circle, drape, flat, merge, mesh, move, onBackWall, onFrontWall, poly, rect, sideways, slab, text, turned } from '../kit/face.js'
import { area } from '../kit/shape.js'

/** Every size in one place, in millimetres. Provisional. */
export const P = {
  depth: 288, corner: 31, between: 3,
  foot: 4, tub: 35, deck: 5, bevel: 0.75, // heights: feet, body, top plate. `bevel` is the bright cut edge
  player: { w: 316, side: 141 }, // `side` = from the middle to the loop keys and to the tempo slider
  mixer: { w: 244, col: [32, 66, 100], fader: 62 }, // columns of knobs, from the middle
  disc: { r: 119, z: 35, h: 13, gap: 2.5, bevel: 1.5, groove: 100, hollow: 13, hollowAt: 82 }, // its front passes the body by 10
  round: { r: 22 }, // Cue, Play, Loop, Browse, Master, Phones: 9 mm from both edges, so in the middle of the corner
  blade: { h: 74, r: 7, thick: 6.5, tilt: 60, w: 246, meterW: 174, up: 16 }, // `up` = from the hinge to the lower edge: high enough for fingers around the knobs in the back corners
  screen: { w: 243.4, d: 71.4, aw: 219.88, ah: 55.72 }, // 8.8 inch bar, 1920 x 480
  hinge: { z: -133, y: 7.6, r: 6, w: 64, side: 13 },
  tempo: { travel: 100 }, volume: { travel: 100, z: 72 },
  amount: { r: 33, h: 11 },
}
const HALF = P.depth / 2, BACK = -(HALF - P.corner), FRONT = HALF - P.corner, TOP = P.foot + P.tub + P.deck
const LOOK = { font: 'b612', size: 2.25, track: 0.06, mark: 'mark' }

// ---- helpers for this direction

/** The bright cut edge around a rounded plate: a flat 45 degree facet, with nothing smoothed away. */
function facet(w, d, r, c, y = 0) {
  const steps = 26, inner = rect(w - 2 * c, d - 2 * c, r - c, { steps }), outer = rect(w, d, r, { steps }), n = inner.length, p = [], nn = [], uv = [], index = []
  const right = area(outer) > 0
  for (let i = 0; i < n; i++) {
    const [ax, az] = inner[i], [bx, bz] = outer[i], [px, pz] = outer[(i + n - 1) % n], [qx, qz] = outer[(i + 1) % n]
    let ox = qz - pz, oz = px - qx; const l = Math.hypot(ox, oz) * (right ? 1 : -1); ox /= l; oz /= l
    p.push(ax + ox * 0.03, y + 0.03, az + oz * 0.03, bx + ox * 0.03, y - c + 0.03, bz + oz * 0.03); uv.push(ax, az, bx, bz)
    for (let k = 0; k < 2; k++) nn.push(ox * Math.SQRT1_2, Math.SQRT1_2, oz * Math.SQRT1_2)
    const a = i * 2, b = ((i + 1) % n) * 2
    right ? index.push(a, b, b + 1, a, b + 1, a + 1) : index.push(a, b + 1, b, a, a + 1, b + 1)
  }
  const g = new BufferGeometry()
  g.setAttribute('position', new Float32BufferAttribute(p, 3)); g.setAttribute('normal', new Float32BufferAttribute(nn, 3)); g.setAttribute('uv', new Float32BufferAttribute(uv, 2)); g.setIndex(index)
  return g
}

/**
 * A solid turned disc: a flat top with fine grooves, one crisp facet, a gripped side, and a step under it for the shadow.
 * The wheels, the effect disc and the round knobs are all made this way. y = 0 is the underside.
 */
function solidDisc({ r, h, bevel, grip, hollow, groove, line, roles = {} }) {
  const R = { top: 'wheelTop', facet: 'wheelFacet', side: 'wheelRim', hollow: 'wheelDish', ...roles }, rt = r - bevel, n = Math.max(96, Math.round(r * 2) * 2), out = []
  const hole = hollow ? [move(circle(hollow.r + 0.6, 80), 0, -hollow.at)] : []
  out.push(mesh(R.top, groove ? merge([flat(circle(groove - 0.35, n), hole, h), flat(circle(rt, n), [circle(groove + 0.35, n)], h)]) : flat(circle(rt, n), hole, h)))
  if (groove) out.push(mesh(R.facet, turned({ profile: [[groove - 0.35, h], [groove, h - 0.4], [groove + 0.35, h]], segments: n })))
  out.push(mesh(R.facet, turned({ profile: [[rt, h], [r, h - bevel]], segments: n })))
  out.push(mesh(R.side, turned({ profile: [[r, h - bevel], [r, 1.1, 0.5], [r - 1.6, 0, 0.4], [r * 0.8, 0]], segments: n, soft: 3, grip: grip && { from: 1.6, to: h - bevel - 0.9, shape: 'flute', ...grip } })))
  if (hollow) {
    out.push(mesh(R.facet, turned({ profile: [[hollow.r, h - 0.45], [hollow.r + 0.6, h]], segments: 80 }), [0, 0, -hollow.at]))
    out.push(mesh(R.hollow, button({ outline: circle(hollow.r + 0.04, 80), h: 4, edge: 0.02, dish: hollow.deep, rings: 14 }), [0, h - 4.45, -hollow.at]))
  }
  if (line) out.push(mesh(roles.line ?? 'ink', merge([at(slab({ outline: rect(line.w, line.l, 0.2), h: 0.5, edge: 0.06, foot: 0, bottom: false }), 0, h + 0.04, -rt + line.l / 2), at(slab({ outline: rect(line.w, 0.4, 0.05), h: h - bevel - 1.6, edge: 0.05, foot: 0, bottom: false }), 0, h - bevel, -r + 0.12)])))
  return out
}

/** A round metal control you turn. */
function turner(f, { id, name, help, x, z, r, h, gap = 1, body = { w: 13, d: 14, h: 12 }, value = 0, endless = false, push = false, ...look }) {
  f.solid('gap', turned({ profile: [[0, gap], [r - 3, gap], [r - 3, 0]], segments: 48 }), x, 0, z)
  f.part(id, { type: 'turn', name, help, value, endless, push, height: h }, x, gap, z, solidDisc({ r, h, bevel: 1, grip: { count: Math.round(r * 3.6), depth: 0.4 }, ...look })).rotation.y = (-value * 150 * Math.PI) / 180
  return f.foot_({ id, kind: 'knob', shape: 'round', r, x, z, high: h + gap, under: body })
}

const deck = (id, w) => new Face({ id, outline: rect(w, P.depth, P.corner, { steps: 26 }), h: P.deck, edge: 1.3, foot: 0.35, role: 'body', floor: 9, look: LOOK }).solid('facet', facet(w, P.depth, P.corner, P.bevel))

/** The outline of the tub: a rounded plate with a long pocket in the back wall and one in the front wall. */
function pocketed(w, d, r, half, back, front) {
  const o = rect(w, d, r, { steps: 26 }), out = []
  o.forEach((p, i) => {
    const q = o[(i + 1) % o.length], s = Math.sign(p[1]), deep = s < 0 ? back : front, z = p[1] - s * deep
    out.push(p)
    if (Math.abs(p[1] - q[1]) < 1e-6 && Math.abs(q[0] - p[0]) > 100) { const a = half * Math.sign(p[0]); out.push([a, p[1]], [a, z], [-a, z], [-a, p[1]]) }
  })
  return out
}

/** The body: a dark tub with a pocket in the back wall for the sockets, and one in the front wall for what you plug in. */
function box(face, w, { rear, front, blade }) {
  const g = new Group(), outline = pocketed(w - 0.8, P.depth - 0.8, P.corner - 0.4, w / 2 - P.corner - 1, 12, 11)
  g.add(mesh('tub', at(slab({ outline, h: P.tub, edge: 0.3, foot: 1.6 }), 0, P.foot + P.tub, 0)))
  g.add(mesh('foot', merge([-1, 1].flatMap((i) => [-1, 1].map((k) => at(button({ outline: circle(14, 40), h: P.foot + 0.6, edge: 0.8 }), i * (w / 2 - P.corner), 0, k * FRONT))))))
  const top = face.build(); top.position.y = TOP; g.add(top)
  if (blade) { blade.position.y += TOP; g.add(blade) }
  g.add(onBackWall(rear.build(), HALF - 1.6, P.foot + P.tub / 2))
  g.add(onFrontWall(front.build(), HALF - 0.45, P.foot + P.tub / 2))
  return g
}
const rearPlate = (id, w) => new Face({ id, outline: rect(w - 2 * P.corner - 3, P.tub - 1.6, 1.2), h: 1.4, edge: 0.25, foot: 0, role: 'trim', floor: 0, look: { ...LOOK, mark: 'markWall', size: 1.8 } })
const frontPlate = (id, w) => new Face({ id, outline: rect(w - 2 * P.corner - 2.6, P.tub - 0.6, 0.4), h: 1.4, edge: 0.25, foot: 0, role: 'tub', floor: 0, look: { ...LOOK, mark: 'markWall', size: 1.8 } })

/** The blade: glass in a thin metal frame, a flat housing for its board behind it, and one hinge. The cable runs in the arm and through the hollow hinge. */
function blade(f, face, w) {
  const H = P.hinge, B = P.blade, all = new Group(), arm = new Group(), front = 9, back = front - B.thick, mid = -(B.up + B.h / 2)
  all.name = `${f.id}-hinge`; all.position.set(0, H.y, H.z); arm.rotation.x = (B.tilt * Math.PI) / 180; all.add(arm)
  const g = face.build(); g.position.set(0, front, mid); arm.add(g)
  const boardW = Math.min(150, w - 44)
  arm.add(mesh('blade', merge([
    at(slab({ outline: rect(w - 0.5, B.h - 0.5, B.r - 0.2, { steps: 14 }), h: 1.6, edge: 0.1, foot: 0.9 }), 0, back + 1.6, mid),
    at(slab({ outline: rect(boardW, 48, 9), h: 9, edge: 0.1, foot: 3 }), 0, back + 0.1, mid),
  ])))
  // The arm: two flat bars from the hinge into the housing. The cable runs between them, into the hollow hinge.
  const long = 37
  arm.add(mesh('hingeMetal', merge([-1, 1].map((s) => at(slab({ outline: rect(15, long, 1.5), h: 5, edge: 0.6, foot: 0.6 }), s * 15.5, 2.4, -long / 2 - 1)))))
  arm.add(mesh('cable', new TubeGeometry(new CatmullRomCurve3([[0, -2.2, -36], [0, -1.2, -28], [0, -0.4, -17], [0, -0.2, -4]].map((p) => new Vector3(...p))), 28, 2.6, 16)))
  arm.add(mesh('screw', merge([-1, 1].map((s) => at(turned({ profile: [[0, 0.5], [2.1, 0.5, 0.35], [2.1, -0.6]], segments: 28 }).rotateX(Math.PI), s * 15.5, -2.6, -11.5)))))
  arm.add(mesh('dark', merge([-1, 1].map((s) => at(flat(circle(1.05, 6)).rotateX(Math.PI), s * 15.5, -3.13, -11.5)))))
  const lying = (role, geometry, x) => { const m = mesh(role, geometry, [x, 0, 0]); m.rotation.z = -Math.PI / 2; return m }
  arm.add(lying('hingeMetal', turned({ profile: [[0, H.w / 2], [H.r, H.w / 2, 0.7], [H.r, -H.w / 2, 0.7], [0, -H.w / 2]], segments: 64 }).rotateY(Math.PI / 2), 0))
  // Two fixed blocks on the top plate hold the hinge from the sides.
  const r = H.r + 0.7, around = Array.from({ length: 25 }, (_, i) => { const a = -0.35 + (i / 24) * (Math.PI + 0.7); return [Math.cos(a) * r, Math.sin(a) * r] }), side = [[-r - 0.6, -H.y], [r + 0.6, -H.y], ...around]
  for (const s of [-1, 1]) {
    const x = s * (H.w / 2 + 0.5 + H.side / 2)
    all.add(mesh('hingeBlock', sideways(slab({ outline: side, h: H.side, edge: 0.7, foot: 0.7 }), H.side).translate(x, 0, 0)))
    const end = lying('hingeMetal', turned({ profile: [[0, 0.2], [4.6, 0.2, 0.25], [4.6, -1]], segments: 40 }), x + s * (H.side / 2)); end.rotation.z = -s * (Math.PI / 2); all.add(end)
  }
  f.foot_({ id: 'hinge', kind: 'hinge', shape: 'rect', w: H.w + 2 * H.side + 1, d: 2 * r + 1.2, x: 0, z: H.z, high: 12, under: { w: 40, d: 14, h: 12 } })
  return all
}
const bladeFace = (id, w) => new Face({ id, outline: rect(w, P.blade.h, P.blade.r, { steps: 14 }), h: P.blade.thick - 1.6, edge: 0.5, foot: 0, role: 'blade', floor: 0, look: { ...LOOK, mark: 'markGlass' } })

/** A round key in a corner, with a ring of light around it. */
const corner = (f, o) => f.key({ outline: circle(P.round.r, 96), h: 3.2, travel: 2, edge: 0.7, dish: 1, role: 'roundKey', mark: 'ink', size: 3.6, ...o })
const small = (f, id, name, help, x, z, label, o = {}) => f.key({ id, name, help, x, z, outline: rect(27, 13, 3.2), h: 1.7, label, labelAt: [0, 2], size: 2.2, latch: true, lamp: { role: 'lampWhite', kind: 'bar', w: 5, d: 0.9, z: -3.2 }, ...o })
const CAP = { style: 'saddle', role: 'cap', lineRole: 'ink', edge: 1.3, line: 0.9 }

function player() {
  const w = P.player.w, f = deck('player', w), S = P.player.side, X = w / 2 - P.corner, D = P.disc

  // The disc. It lies on a short dark hub, 2.5 mm above the body. The groove shows where the top ends: inside it you scratch, outside it you nudge.
  f.solid('gap', turned({ profile: [[0, D.gap + 0.5], [56, D.gap + 0.5], [56, 0]], segments: 96 }), 0, 0, D.z)
  f.wheel({
    x: 0, z: D.z, r: D.r, well: false, high: D.h + D.gap, y: D.gap, motor: true, body: { w: 80, d: 80, h: 25 },
    help: 'It turns with the music. Lay a hand on top to scratch. Push the side to nudge the track.',
    meshes: solidDisc({ r: D.r, h: D.h, bevel: D.bevel, groove: D.groove, hollow: { r: D.hollow, at: D.hollowAt, deep: 3 }, grip: { count: 200, depth: 0.7 } }),
  })
  f.fit.at(-1).edge = -10.5 // the disc may pass the front edge, nothing else may

  // The four corners.
  corner(f, { id: 'cue', name: 'Cue', help: 'Jump back to the start point and wait. Hold it to listen from there.', x: -X, z: FRONT, label: 'Cue', on: true, lamp: { role: 'lampCue', kind: 'halo', width: 1.3 } })
  corner(f, { id: 'play', name: 'Play', help: 'Start and pause.', x: X, z: FRONT, icon: { name: 'playPause', size: 5.4 }, latch: true, on: true, lamp: { role: 'lampPlay', kind: 'halo', width: 1.3 } })
  corner(f, { id: 'loop-auto', name: 'Auto loop', help: 'One press loops four beats.', x: -X, z: BACK, label: 'Loop 4', size: 3, on: true, lamp: { role: 'lampLoop', kind: 'halo', width: 1.3 } })
  turner(f, { id: 'browse', name: 'Browse', help: 'Turn to move through your tracks. Push to load one.', x: X, z: BACK, r: P.round.r, h: 14, endless: true, push: true, hollow: { r: 7, at: 11, deep: 1.7 } })

  // Left of the disc: loops and jumps, as long as the slider on the other side.
  const outline = rect(22, 16, 3.2), cover = { outline, h: 1.7, edge: 0.5, dish: 0.35 }
  const side = (id, name, help, z, o = {}) => f.key({ id, name, help, x: -S, z, outline, h: 1.7, size: 2.5, ...o })
  const lit = (word) => ({ labelAt: [-3.6, 0], on: true, lamp: { role: 'lampLoop', kind: 'word' }, more: [mesh('lampLoop', drape(at(text(word, { font: 'b612', size: 2.5 }), 5.6, 0, 0), cover))] })
  side('loop-in', 'Loop in', 'Start of the loop. While a loop plays: half as long.', -48, { label: 'In', ...lit('½') })
  side('loop-out', 'Loop out', 'End of the loop. While a loop plays: twice as long.', -24, { label: 'Out', ...lit('2×') })
  side('loop-exit', 'Exit', 'Leave the loop.', 0, { label: 'Exit' })
  side('jump-back', 'Jump back', 'Skip a few beats back, in time.', 28, { icon: { name: 'left', size: 3.2 } })
  side('jump-forward', 'Jump forward', 'Skip a few beats forward, in time.', 52, { icon: { name: 'right', size: 3.2 } })
  f.text('Loop', -S, -61).text('Jump', -S, 65)

  // Right of the disc: the speed.
  f.slider({ id: 'tempo', name: 'Tempo', help: 'The speed of the track. 0 is its own speed.', x: S, z: 0, travel: P.tempo.travel, value: 0.56, detent: true, cap: { ...CAP, w: 20, l: 15, h: 9.5, dip: 2.4 } })
  f.scale({ x: S, z: 0, travel: P.tempo.travel, count: 21, length: 1.4, gap: 11.4, long: [0, 10, 20] })
  f.text('−', S, -60, 2.2).text('+', S, 60, 2.2).text('Tempo', S, 66)

  // Behind the disc: small and quiet.
  small(f, 'slip', 'Slip', 'The track goes on silently while you loop or scratch.', -68, BACK, 'Slip')
  small(f, 'quantize', 'Quantize', 'Loops start and end on the beat.', -34, BACK, 'Quantize', { on: true })
  small(f, 'beat-one', 'Beat 1', 'Say where the first beat of the bar is, when the player got it wrong.', 0, BACK, 'Beat 1', { lamp: undefined, latch: false, labelAt: [0, 0] })
  small(f, 'key-lock', 'Key lock', 'The notes stay in tune when the speed changes.', 34, BACK, 'Key lock', { on: true })
  small(f, 'wave', 'Back to the waveform', 'Leave the search in one move.', 68, BACK, undefined, { lamp: undefined, latch: false, icon: { name: 'wave', size: 4.6 } })

  const s = bladeFace('player-blade', P.blade.w)
  s.screen({ x: 0, z: 0, w: P.screen.w, d: P.screen.d, r: P.blade.r - 1.3, aw: P.screen.aw, ah: P.screen.ah, help: 'The waveform, the beats and the search. Tilt it by hand. Its size is still open.', body: { w: 0, d: 0, h: 0 } })
  s.fit.at(-1).edge = 0.2 // The glass is glued into its frame and fills it on purpose: only 1.3 mm of metal shows around it.

  const front = frontPlate('player-front', w)
  front.usbA({ id: 'usb-a', x: -112, z: 0 }).usbC({ id: 'usb-c', x: -88, z: 0 }).text('Music', -71, 0)
  const rear = rearPlate('player-rear', w)
  rear.power({ x: -108, z: 0, r: 8.5 })
  rear.jack({ x: -80, z: -2, r: 3, nut: 6, high: 2 }).text('Power', -80, 11)
  rear.ethernet({ x: 34, z: -2 }).text('Link', 34, 11)
  rear.rca({ x: 78, z: -2 }).rca({ x: 96, z: -2, ringRole: 'rcaRed' }).text('Sound out', 87, 11)
  return { group: box(f, w, { rear, front, blade: blade(f, s, P.blade.w) }), face: f, more: [s, front] }
}

function mixer() {
  const w = P.mixer.w, f = deck('mixer', w), X = w / 2 - P.corner, [c1, c2, c3] = P.mixer.col, V = P.mixer.fader, Z = P.volume.z
  const plain = { h: 12, edge: 0.7, dish: 0.4, taper: 0.35, grip: { count: 40, depth: 0.38, shape: 'flute' }, pointer: 'line', line: 1 }
  const ROW = { eq: -55, filter: -16 }
  const knob = (id, name, help, x, z, word, value, o = {}) => { const r = o.r ?? 8.5; f.knob({ id, name, help, x, z, r, value, style: plain }); f.ticksAround(x, z, r + 2.6, { count: o.ticks ?? 11, length: 1.1, long: o.ticks ? [] : [0, 5, 10] }); if (word) f.text(word, x, z + r + 7.2) }

  // Two calm rows of knobs. The two Low knobs are next to each other, so one hand can swap the bass.
  for (const [name, s, volume] of [['A', -1, 0.86], ['B', 1, 0.12]]) {
    const id = name.toLowerCase()
    knob(`high-${id}`, `High ${name}`, 'Treble.', s * c3, ROW.eq, 'High', 0)
    knob(`mid-${id}`, `Mid ${name}`, 'Voices and melodies.', s * c2, ROW.eq, 'Mid', s * 0.15)
    knob(`low-${id}`, `Low ${name}`, 'Bass. Swap it between two tracks.', s * c1, ROW.eq, 'Low', s < 0 ? 0 : -0.95)
    knob(`trim-${id}`, `Trim ${name}`, 'Evens out quiet and loud tracks.', s * c3, ROW.filter, 'Trim', s * -0.1, { r: 7.5 })
    turner(f, { id: `filter-${id}`, name: `Filter ${name}`, help: 'Left takes away the treble, right takes away the bass. In the middle it does nothing.', x: s * c2, z: ROW.filter, r: 10.5, h: 13, gap: 0.8, bevel: 0.8, value: s < 0 ? 0 : -0.35, line: { w: 1.1, l: 5.5 }, body: { w: 10, d: 12, h: 10 } })
    f.ticksAround(s * c2, ROW.filter, 13.2, { count: 3, length: 1.5 }).text('Filter', s * c2, ROW.filter + 18)

    f.slider({ id: `volume-${id}`, name: `Volume ${name}`, help: `How loud player ${name} is in the room.`, x: s * V, z: Z, travel: P.volume.travel, value: volume, cap: { ...CAP, w: 24, l: 18, h: 11, dip: 3 } })
    f.scale({ x: s * V, z: Z, travel: P.volume.travel, count: 11, length: 1.8, gap: 14, sides: [s], long: [0, 10] })
    f.text(name, s * V, 137, 3.6)
    small(f, `effect-${id}`, `Effect ${name}`, `Sends player ${name} into the effect.`, s * c3, Z - 25, 'Effect', { on: s > 0, outline: rect(27, 15, 3.2) })
    small(f, `cue-${id}`, `Headphones ${name}`, `Hear player ${name} in your headphones before the room does.`, s * c3, Z + 25, 'Cue', { on: s > 0, outline: rect(27, 15, 3.2), lamp: { role: 'lampCue', kind: 'bar', w: 5, d: 0.9, z: -3.2 } })
  }

  // The effect, in the middle: its time, its kind, and the small disc for how much.
  knob('time', 'Beats', 'How far apart the echoes are, in beats.', 0, ROW.filter, 'Beats', -0.3, { ticks: 7 })
  small(f, 'echo', 'Echo', 'The effect repeats the sound.', -17, 16, 'Echo', { on: true })
  small(f, 'reverb', 'Reverb', 'The effect puts the sound in a big room.', 17, 16, 'Reverb')
  turner(f, { id: 'amount', name: 'Amount', help: 'How much of the effect you hear.', x: 0, z: Z, r: P.amount.r, h: P.amount.h, gap: 1.8, bevel: 1.2, value: 0.15, hollow: { r: 7.5, at: 20, deep: 1.9 }, grip: { count: 90, depth: 0.6 } })
  f.ticksAround(0, Z, 35.6, { count: 21, length: 1.4, long: [0, 10, 20] }).text('Amount', 0, Z + 41)

  // At the back, in the corners: how loud it is in your ears, and in the room.
  turner(f, { id: 'phones-level', name: 'Headphones level', help: 'How loud your headphones are.', x: -X, z: BACK, r: P.round.r, h: 14, value: 0, line: { w: 1.4, l: 9 } })
  turner(f, { id: 'master', name: 'Master', help: 'The volume in the room.', x: X, z: BACK, r: P.round.r, h: 14, value: 0.2, line: { w: 1.4, l: 9 } })
  f.ticksAround(-X, BACK, 24.4, { count: 11, length: 1.3 }).ticksAround(X, BACK, 24.4, { count: 11, length: 1.3 })
  f.text('Phones', -X, BACK + 28).text('Master', X, BACK + 28)
  knob('phones-mix', 'Cue and Master', 'Blend the next track with what the room hears.', -c1, BACK, null, -0.5, { ticks: 3 })
  f.text('Cue', -c1 - 8.4, BACK + 14.4, 1.8).text('Master', -c1 + 8.4, BACK + 14.4, 1.8)
  small(f, 'cue-master', 'Headphones: master', 'Hear what the room hears.', c1, BACK, 'Hear room', { lamp: { role: 'lampCue', kind: 'bar', w: 5, d: 0.9, z: -3.2 } })
  f.icon('phones', 0, 137, 4.2) // The socket is right below, in the front wall.

  // Level lights on their own blade, in line with the two screens.
  const B = P.blade, b = bladeFace('mixer-blade', B.meterW), gw = B.meterW - 2.6, gd = P.screen.d, n = 36, step = 3.6, x0 = -gw / 2 + 32
  b.cut(rect(gw + 0.5, gd + 0.5, B.r - 1), 0, 0, 0.3).solid('glass', slab({ outline: rect(gw, gd, B.r - 1.3), h: 2, edge: 0.35, foot: 0.1 }), 0, -0.05, 0)
  b.foot_({ id: 'meters', kind: 'meter', shape: 'rect', w: n * step, d: 44, x: x0 + ((n - 1) * step) / 2, z: 0, high: 0 })
  for (const [word, z, level] of [['A', -18, 0.74], ['Room', 0, 0.8], ['B', 18, 0.5]]) {
    b.text(word, -gw / 2 + 9.5, z, 2.8, { align: 'left', role: 'markGlass' })
    for (let i = 0; i < n; i++) b.solid(i < n * level ? (i >= n - 2 ? 'ledClip' : i >= n - 9 ? 'ledWarn' : 'ledGood') : 'ledOff', flat(rect(2.2, 4.6, 0.4)), x0 + i * step, 0, z)
  }

  const front = frontPlate('mixer-front', w)
  front.jack({ id: 'phones', x: 0, z: 0, r: 3.4, nut: 6.4, name: 'Headphones', help: 'The headphones plug in here.' })
  const rear = rearPlate('mixer-rear', w)
  rear.power({ x: -78, z: 0, r: 8.5 }).jack({ x: -58, z: -2, r: 3, nut: 6, high: 2 }).text('Power', -58, 11)
  for (const [i, t] of ['B', 'A'].entries()) { const x = -32 + i * 34; rear.rca({ x: x - 7.5, z: -2 }).rca({ x: x + 7.5, z: -2, ringRole: 'rcaRed' }).text(`Player ${t}`, x, 11) }
  rear.xlr({ x: 44, z: 0 }).xlr({ x: 73.5, z: 0 }).text('Room', 23.4, -1.6)
  return { group: box(f, w, { rear, front, blade: blade(f, b, B.meterW) }), face: f, more: [b, front] }
}

export default {
  id: 'disc', name: 'Disc', number: 3, params: P,
  build() {
    const a = player(), m = mixer(), x = P.player.w / 2 + P.mixer.w / 2 + P.between
    return {
      boxes: [{ id: 'A', group: a.group, x: -x }, { id: 'M', group: m.group, x: 0 }, { id: 'B', copyOf: 'A', x }],
      faces: [a.face, m.face, ...a.more, ...m.more],
      room: (face) => (face === 'player' || face === 'mixer' ? P.tub - 2 : face.endsWith('front') ? 60 : undefined), // 2 mm for the floor of the tub
      inside: { player: [{ id: 'Raspberry Pi 5', x: -76, z: 24, w: 56, d: 85, top: 11, h: 20 }] }, // under the disc, left of the motor
      size: { w: P.player.w * 2 + P.mixer.w + P.between * 2, d: P.depth, h: 134 },
    }
  },
  roles: {
    body: { color: '#353639', metal: 0.85, rough: 0.52, grain: 'blast' },
    tub: { color: '#242425', metal: 0, rough: 0.6, grain: 'soft' },
    trim: { color: '#0e0f10', rough: 0.6 },
    facet: { color: '#c9cbce', metal: 1, rough: 0.26 },
    wheelTop: { color: '#c5c6c9', rough: 0.29, aniso: 0.75 },
    wheelFacet: { color: '#e6e7e9', metal: 1, rough: 0.13 },
    wheelRim: { color: '#bfc1c4', metal: 1, rough: 0.3 },
    wheelDish: { color: '#cfd0d2', metal: 1, rough: 0.24, grain: 'lathe', aniso: 0.5 },
    roundKey: { color: '#b8babd', metal: 1, rough: 0.42, grain: 'blast' },
    ink: { color: '#17181a', metal: 0, rough: 0.6 },
    cap: { color: '#c0c2c5', metal: 1, rough: 0.34, grain: 'blast' },
    key: { color: '#4b4b4d', metal: 0.6, rough: 0.5, grain: 'blast' },
    knob: { color: '#1a1b1d', metal: 0, rough: 0.5, grain: 'soft' },
    blade: { color: '#a9abae', metal: 1, rough: 0.42, grain: 'blast' },
    hingeMetal: { color: '#c3c5c8', metal: 1, rough: 0.26, grain: 'lathe', aniso: 0.4 },
    hingeBlock: { like: 'body' },
    tongue: { color: '#26272a' },
    cable: { color: '#0c0c0d', metal: 0, rough: 0.7, grain: 'rubber' },
    mark: { color: '#c4c5c2' }, markKey: { color: '#dcdcd8' }, markWall: { color: '#b9bab7', metal: 0, rough: 0.7 }, markGlass: { color: '#c9cac6', metal: 0, rough: 0.6 },
  },
  finishes: [
    { id: 'raw', name: 'Raw on black', swatch: '#353639', roles: {} },
    { id: 'pale', name: 'Dark on pale', swatch: '#d3d3cf', roles: {
      body: { color: '#d0d0cc', metal: 0.1, rough: 0.55 }, tub: { color: '#c3c3bf' }, hingeBlock: { like: 'body' }, facet: { color: '#f0f0ee', rough: 0.3 },
      wheelTop: { color: '#4a4b4f' }, wheelFacet: { color: '#9b9da2' }, wheelRim: { color: '#3b3c40' }, wheelDish: { color: '#4d4e53' },
      roundKey: { color: '#3b3c40' }, ink: { color: '#efefeb' }, cap: { color: '#3b3c40' }, key: { color: '#626367' }, knob: { color: '#2a2b2e' },
      blade: { color: '#c9cac8' }, mark: { color: '#3a3b3e' }, markKey: { color: '#f4f4f0' }, markWall: { color: '#3a3b3e' }, trim: { color: '#b9b9b5' },
    } },
    { id: 'brass', name: 'Brass on green', swatch: '#d0b07b', roles: {
      body: { color: '#2c4038', metal: 0.7, rough: 0.5 }, tub: { color: '#1d2925' }, trim: { color: '#101614' }, hingeBlock: { like: 'body' }, facet: { color: '#dcc195' },
      wheelTop: { color: '#d9ba86' }, wheelFacet: { color: '#eed7ab' }, wheelRim: { color: '#c8a873' }, wheelDish: { color: '#d5b580' }, roundKey: { color: '#d0b07b' }, cap: { color: '#d0b07b' }, hingeMetal: { color: '#ceae7a' },
      key: { color: '#41574e' }, knob: { color: '#222b28' }, blade: { color: '#b89a6a' }, ink: { color: '#1a1712' }, mark: { color: '#cfc7b0' }, markKey: { color: '#e2dac4' },
    } },
  ],
  views: {
    setup: { at: [0, 48, -12], turn: -24, tilt: 33, width: 925 },
    top: { at: [0, 40, -10], turn: 0, tilt: 89, width: 940 },
    player: { at: [-283, 50, -4], turn: -24, tilt: 36, width: 430 },
    wheel: { at: [-300, 52, 50], turn: -34, tilt: 24, width: 270 },
    controls: { at: [-376, 48, 26], turn: 16, tilt: 46, width: 290 },
    mixer: { at: [0, 54, -6], turn: 20, tilt: 42, width: 380 },
    back: { at: [0, 50, -100], turn: 158, tilt: 20, width: 900 },
  },
  screen: { back: '#050607', text: '#f4f3ee', soft: '#8d949a', wave: '#d3d6d8', played: '#5b6167', bar: '#41c4e0', loop: '#ff9c1a', font: 'B612' },
}
