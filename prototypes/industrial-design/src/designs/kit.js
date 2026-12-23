// Direction 2, Kit. One box, built three times from flat parts, on a square grid of 24 mm.
// Two side plates give the shape. Everything between them is a flat sheet with straight cuts, held by screws you can see.
// The grid runs on through all three boxes. A new layout is a new flat top sheet.
import { Group, PlaneGeometry } from 'three'
import { Face, at, button, circle, line, merge, mesh, move, onBackWall, onFrontWall, poly, rect, sideways, slab, turned } from '../kit/face.js'

/** Every size in one place, in millimetres. Provisional. */
export const P = {
  cell: 24, cols: 10, rows: 7, // the grid of the flat field
  gap: 7, // free metal between two key caps
  box: { w: 261, d: 264, between: 3, under: 9 }, // 261 + 3 = 11 cells, so the grid runs on in the next box. The front leans back by `under`, so the box looks low
  side: { thick: 4, proud: 1.5, slit: 0.3 }, // the two side plates stand a little higher than the sheets
  sheet: { w: 252.4, d: 180, h: 2, corner: 1.5 },
  field: 39, // height of the flat field above the table
  bar: { tilt: 30, d: 80, glass: 3 }, // the leaning strip of glass at the back
  floor: 4.5, // top of the bottom sheet, feet included
  wheel: { r: 62, disc: 53, high: 12, lift: 1.4, cup: 11, cupAt: 31, holes: 40, holesAt: 48 },
  screen: { aw: 191.08, ah: 60.4, ow: 207.78, oh: 69.8, deep: 18, x: 21 }, // 7.9 inch, 1280 x 400, wide side across
  tempo: { travel: 60 },
  fader: { travel: 45 },
  key: { h: 4, travel: 3, r: 2.6 }, // low profile keyboard switches on a board under the sheet
  knob: { loop: 16, browse: 14.5, small: 11, trim: 9 },
  pi: { w: 85, d: 56, h: 20, x: 22, back: 4, stand: 4 }, // Raspberry Pi 5 with its cooler, on the floor under the bar
}
const G = P.cell, X = (c) => (c - P.cols / 2) * G, Z = (r) => (r - P.rows / 2) * G
const RAD = Math.PI / 180, SIN = Math.sin(P.bar.tilt * RAD), COS = Math.cos(P.bar.tilt * RAD)

// Seen from the side: z and y of the places where the sheets meet. y = 0 is the table.
const FRONT = P.box.d / 2, FIELD_Z = FRONT - 1 - P.sheet.d / 2, CREASE = FRONT - P.sheet.d - 2, TOP = P.field + P.bar.d * SIN, RIDGE = CREASE - P.bar.d * COS

const LOOK = { font: 'barlow', size: 2.7, track: 0.1 }
const KNOB = { h: 13, edge: 1, dish: 0.5, taper: 0.5, gap: 0.8, grip: { count: 30, depth: 0.75, shape: 'flute' }, pointer: 'line', line: 1.3 }
const DIMPLE = { pointer: 'dot', dot: 2.3, dotAt: 0.6 } // a knob without an end has a dot, so you can see it turn, like the hollow in the wheel

// ---- the box

const SCREW = 2.3
/** Button head screws. Each place is [x, y, z, side]. `side`: 0 looks up, 1 looks right, -1 looks left. */
function screws(places, r = SCREW) {
  const head = [], deep = []
  for (const [x, y, z, side = 0] of places) {
    const set = (g) => (side ? g.rotateZ((-side * Math.PI) / 2) : g).translate(x, y, z)
    head.push(set(turned({ profile: [[r * 0.5, 0.5], [r * 0.5, 1.25, 0.1], [r * 0.72, 1.2, 0.3], [r, 0.35, 0.2], [r, -0.3]], segments: 36 })))
    deep.push(set(slab({ outline: circle(r * 0.56, 6), h: 0.3, edge: 0, foot: 0 }).translate(0, 0.55, 0)))
  }
  return [mesh('screw', merge(head)), mesh('dark', merge(deep))]
}

/** The outline of the box seen from the side, `out` mm outside the surface of the sheets. */
function profile(out, { front = FRONT, back = -FRONT, low = 3.2, r = [4, 14, 12, 5] } = {}) {
  const shift = out * Math.tan((P.bar.tilt * RAD) / 2)
  return poly([[front - P.box.under, low, 2], [front, P.field + out, r[0]], [CREASE + shift, P.field + out, r[1]], [RIDGE + shift, TOP + out, r[2]], [back, TOP + out, r[3]], [back, low, 2]], 0, 7)
}

function box(field, bar, front, back) {
  const g = new Group(), { w } = P.box, t = P.side.thick, sideX = w / 2 - t / 2
  const cheek = () => sideways(slab({ outline: profile(P.side.proud), h: t, edge: 0.9, foot: 0.9 }), t)
  g.add(mesh('cheek', merge([at(cheek(), -sideX, 0, 0), at(cheek(), sideX, 0, 0)])))
  g.add(mesh('dark', sideways(slab({ outline: profile(-11, { front: FRONT - 7, back: 14 - FRONT, low: P.floor, r: [0, 0, 0, 0] }), h: P.sheet.w, edge: 0, foot: 0 }), P.sheet.w)))
  const lip = RIDGE + FRONT - 1.4
  g.add(mesh('body', merge([
    at(slab({ outline: rect(P.sheet.w, lip, 0.8), h: 2, edge: 0.4 }), 0, TOP, RIDGE - lip / 2 - 0.6),
    at(slab({ outline: rect(P.sheet.w, P.box.d - 14, 1), h: 1.5, edge: 0.2 }), 0, P.floor, -5.5),
  ])))
  g.add(mesh('foot', merge([-1, 1].flatMap((a) => [-1, 1].map((b) => at(button({ outline: circle(9, 36), h: 3.2, edge: 0.6 }), a * (w / 2 - 24), 0, b * (FRONT - 26)))))))
  g.add(...screws([-1, 1].flatMap((s) => [[FRONT - 20, 21], [CREASE + 14, 21], [-FRONT + 14, 21], [-FRONT + 14, TOP - 14]].map(([z, y]) => [s * (w / 2 - 0.3), y, z, s]))))

  const top = field.build(); top.position.set(0, P.field, FIELD_Z); g.add(top)
  const lean = bar.build(); lean.rotation.x = P.bar.tilt * RAD
  lean.position.set(0, P.field + (P.bar.d / 2) * SIN, CREASE - (P.bar.d / 2) * COS); g.add(lean)
  const high = (P.field + P.floor - 4) / 2 + 0.6, fall = Math.atan(P.box.under / (P.field - 3.2)), face = new Group()
  face.add(onFrontWall(front.build(), 0, 0)); face.rotation.x = fall; face.position.set(0, high, FRONT - 1 - Math.tan(fall) * (P.field - high))
  g.add(face, onBackWall(back.build(), FRONT - 1, (TOP + 4) / 2 - 0.6))
  return g
}

const sheet = (id) => {
  const f = new Face({ id, outline: rect(P.sheet.w, P.sheet.d, P.sheet.corner), h: P.sheet.h, edge: 0.35, foot: 0.2, role: 'body', floor: 10, look: LOOK })
  corners(f, P.sheet.w / 2 - 5, P.sheet.d / 2 - 5)
  return f
}
const strip = (id) => {
  const f = new Face({ id, outline: rect(P.sheet.w, P.bar.d - 1, 1.2), h: P.bar.glass, edge: 0.4, foot: 0.2, role: 'glass', floor: 0, look: { ...LOOK, mark: 'markLight' } })
  corners(f, P.sheet.w / 2 - 5, P.bar.d / 2 - 5.5)
  return f
}
const wall = (id, d) => new Face({ id, outline: rect(P.sheet.w, d, 1), h: 1.5, edge: 0.3, foot: 0, role: 'body', floor: 0, look: LOOK })
function corners(f, x, z) { for (const m of screws([[-x, 0, -z], [x, 0, -z], [-x, 0, z], [x, 0, z]])) f.solid(m.userData.role, m.geometry) }

const frontWall = (id) => wall(id, P.field - P.floor - 3)
const backWall = (id) => { const f = wall(id, TOP - 6); corners(f, P.sheet.w / 2 - 5, TOP / 2 - 8); return f }

/** A small cross on every inner corner of the grid that isn't covered. `blocks` are the places in use: [column, row, columns, rows]. */
function crosses(f, blocks, s = 1) {
  const list = []
  for (let c = 1; c < P.cols; c++) for (let r = 1; r < P.rows; r++) {
    if (blocks.some(([bc, br, bw, bh]) => c > bc && c < bc + bw && r > br && r < br + bh)) continue
    const x = s * X(c), z = Z(r), l = 1.2
    list.push(line(x - l, z, x + l, z, 0.22), line(x, z - l, x, z + l, 0.22))
  }
  f.solid('markGrid', merge(list), 0, 0.02, 0)
}

/** Puts controls on whole cells and remembers which cells are taken. `s` = -1 mirrors the columns. */
function grid(f, s = 1) {
  const blocks = [], spot = (c, r, w, h) => { blocks.push([c, r, w, h]); return { x: s * X(c + w / 2), z: Z(r + h / 2) } }
  const cap = (w, h) => rect(w * G - P.gap, h * G - P.gap, P.key.r)
  return {
    blocks, spot,
    key(id, name, help, [c, r, w = 1, h = 1], o = {}) {
      const big = w > 1 && h > 1, dish = big ? 1.9 : 1.15, edge = 0.9, draft = 0.45, top = P.key.h, half = G / 2 - P.gap / 2 - edge - draft, z = -4.6
      const lamp = o.lamp && big ? { role: o.lamp, kind: 'halo', width: 1 } : undefined
      const bar = o.lamp && !big ? [mesh(o.lamp, at(slab({ outline: rect(4, 1, 0.5), h: 0.7, edge: 0.12, foot: 0, bottom: false }), 0, top - dish * (1 - (z / half) ** 2) + 0.12, z))] : []
      return f.key({ id, name, help, ...spot(c, r, w, h), outline: cap(w, h), h: top, travel: P.key.travel, gap: 0.35, edge, draft, dish, cutEdge: 0.25, body: { w: 14, d: 14, h: 12 }, labelAt: [0, bar.length ? 2 : 0], more: bar, ...o, lamp })
    },
    knob(id, name, help, [c, r, w = 2, h = 2], radius, o = {}) {
      const p = spot(c, r, w, h)
      f.knob({ id, name, help, ...p, r: radius, ...o, style: { ...KNOB, ...o.style } })
      return p
    },
    done() { crosses(f, blocks, s) },
  }
}

// ---- the player. `s` = 1: the wheel is on the left. `s` = -1: the wheel is on the right.

function wheel() {
  const W = P.wheel, top = W.high, tyre = top - 0.9
  const holes = Array.from({ length: W.holes }, (_, i) => { const a = (i / W.holes) * Math.PI * 2; return { outline: move(circle(1.15, 12), Math.cos(a) * W.holesAt, Math.sin(a) * W.holesAt), edge: 0.15 } })
  return [
    mesh('tyre', turned({ profile: [[W.disc - 2, tyre - 2], [W.disc + 0.5, tyre - 0.6, 0.3], [W.disc + 1.4, tyre, 0.5], [W.r - 1.2, tyre, 1.8], [W.r, tyre - 3, 1], [W.r, 1.6, 1.2], [W.r - 3, 0, 0.5], [W.r - 20, 0]], soft: 4, grip: { count: 72, depth: 1.7, from: 1, to: tyre - 1.4, shape: 'flute' } })),
    mesh('gap', at(slab({ outline: circle(W.disc - 1, 72), holes: [move(circle(W.cup + 0.6, 48), 0, -W.cupAt)], h: 1, edge: 0, foot: 0, bottom: false }), 0, top - 2.6, 0)),
    mesh('wheelTop', at(slab({ outline: circle(W.disc, 180), holes: [{ outline: move(circle(W.cup, 64), 0, -W.cupAt), edge: 0.5 }, ...holes], h: 2, edge: 0.4, foot: 0, bottom: false }), 0, top, 0)),
    mesh('wheelDish', button({ outline: circle(W.cup - 0.1, 64), h: 4, edge: 0.05, dish: 3.6, rings: 14 }), [0, top - 5.1, -W.cupAt]),
    mesh('wheelHub', at(turned({ profile: [[0, 0.7], [7.4, 0.7, 0.35], [7.4, -0.2]], segments: 64 }), 0, top, 0)), ...screws([[0, top + 0.6, 0]], 3.4),
  ]
}

function player(s) {
  const f = sheet(`player-${s > 0 ? 'a' : 'b'}`), g = grid(f, s), order = (a, b) => (s > 0 ? [a, b] : [b, a]) // back stays on the left, forward on the right

  f.wheel({ ...g.spot(0, 1, 6, 6), r: P.wheel.r, well: false, high: P.wheel.high + P.wheel.lift, y: P.wheel.lift, press: 0.4, body: { w: 60, d: 60, h: 18 }, meshes: wheel(), help: 'Lay a hand on top to scratch. Push the ring to nudge the track.' })

  // Behind the wheel: the speed. The middle of the slider is the middle of the wheel.
  const t = g.spot(0, 0, 6, 1), T = P.tempo.travel
  f.slider({ id: 'tempo', name: 'Tempo', help: 'The speed of the track. 0 is its own speed.', ...t, travel: T, along: 'x', value: 0.56, detent: true, cap: { w: 14, l: 13, h: 12, dip: 1.5 } })
  f.scale({ x: t.x, z: t.z, travel: T, along: 'x', count: 11, length: 1.4, gap: 8.6, sides: [-1], long: [0, 5, 10] })
  f.text('−', t.x - T / 2 - 12, t.z, 2.6).text('+', t.x + T / 2 + 12, t.z, 2.6).text('Tempo', t.x - 66, t.z, 2.5, { align: 'left' })

  // One row of keys that stay on or off.
  g.key('key-lock', 'Key lock', 'The notes stay in tune when the speed changes.', [6, 0], { label: 'Key lock', lamp: 'lampWhite', latch: true, on: true })
  g.key('beat-one', 'Beat 1', 'Say where the first beat of the bar is, when the player got it wrong.', [7, 0], { label: 'Beat 1' })
  g.key('quantize', 'Quantize', 'Loops start and end on the beat.', [8, 0], { label: 'Quantize', size: 2.4, lamp: 'lampWhite', latch: true, on: true })
  g.key('slip', 'Slip', 'The track goes on silently while you loop or scratch.', [9, 0], { label: 'Slip', lamp: 'lampWhite', latch: true })

  // Finding a track, and jumping in it.
  const b = g.knob('browse', 'Browse', 'Turn to move through your tracks. Push to load one.', [6, 1], P.knob.browse, { endless: true, push: true, style: { h: 14, dish: 1.2, edge: 1.2, ...DIMPLE, roles: { pointer: 'dimple' } }, body: { w: 13.4, d: 13.4, h: 12 } })
  f.text('Browse', b.x, b.z + 19.6)
  g.key('wave', 'Back to the waveform', 'Leave the search in one move.', [8, 1, 2, 1], { icon: { name: 'wave', size: 5 } })
  const [jb, jf] = order(8, 9)
  g.key('jump-back', 'Jump back', 'Skip a few beats back, in time.', [jb, 2], { icon: { name: 'left', size: 4 } })
  g.key('jump-forward', 'Jump forward', 'Skip a few beats forward, in time.', [jf, 2], { icon: { name: 'right', size: 4 } })

  // The loop: one knob and three keys.
  const l = g.knob('loop-size', 'Loop', 'Push: loop four beats. Turn: half as long or twice as long.', [6, 3], P.knob.loop, { endless: true, push: true, style: { h: 12, edge: 1.4, dish: 1.3, ...DIMPLE, grip: { count: 24, depth: 1.2, shape: 'flute' }, roles: { cap: 'capLoop', pointer: 'dimpleLoop' } }, body: { w: 13.4, d: 13.4, h: 12 } })
  f.text('½', l.x - 19, l.z + 19.4, 2.7).text('Loop', l.x, l.z + 19.6).text('2×', l.x + 19, l.z + 19.4, 2.7)
  const [li, lo] = order(8, 9), looping = { lamp: 'lampLoop', on: s > 0 }
  g.key('loop-in', 'Loop in', 'Start of the loop.', [li, 3], { label: 'In', size: 3, ...looping })
  g.key('loop-out', 'Loop out', 'End of the loop.', [lo, 3], { label: 'Out', size: 3, ...looping })
  g.key('loop-exit', 'Exit', 'Leave the loop.', [8, 4, 2, 1], { label: 'Exit', size: 3 })

  g.key('play', 'Play', 'Start and pause.', [6, 5, 2, 2], { icon: { name: 'playPause', size: 6.4 }, role: 'capPlay', mark: 'markPlay', lamp: 'lampPlay', latch: true })
  g.key('cue', 'Cue', 'Jump back to the start point and wait. Hold it to listen from there.', [8, 5, 2, 2], { label: 'Cue', size: 5, role: 'capCue', mark: 'markCue', lamp: 'lampCue', on: true })
  g.done()

  const bar = strip(`${f.id}-bar`), S = P.screen
  bar.part('screen', { type: 'screen', name: 'Screen', help: 'The waveform, the beats and the search. Its size is still open.', live: false, aw: S.aw, ah: S.ah }, s * S.x, 0.03, 0, [mesh('screen', new PlaneGeometry(S.aw, S.ah).rotateX(-Math.PI / 2))])
  bar.foot_({ id: 'screen', kind: 'screen', shape: 'rect', w: S.aw, d: S.ah, x: s * S.x, z: 0, high: 0, under: { w: S.ow, d: S.oh, h: S.deep } })
  bar.usbA({ id: 'usb-a', x: s * X(0.5), z: -11 }).usbC({ id: 'usb-c', x: s * X(0.5), z: 6 }).text('Music', s * X(0.5), 17)

  const back = backWall('player-back')
  vents(back, -s * P.pi.x)
  back.power({ x: s * 106, z: 12, r: 8.5 }).jack({ x: s * 78, z: 12, r: 3, nut: 6, high: 2 }).text('Power', s * 78, 25.5) // low, so the switch stays clear of the USB sockets above it
  back.ethernet({ x: s * -80, z: 12 }).text('Link', s * -80, 25.5)
  back.rca({ x: s * -106, z: -6 }).rca({ x: s * -106, z: 12, ringRole: 'rcaRed' }).text('Sound out', s * -106, 25.5)
  return { group: box(f, bar, frontWall('player-front'), back), faces: [f, bar] }
}

/** Air holes in front of the computer, a quarter of a cell apart. */
function vents(f, x, cols = 13, rows = 4) {
  for (let i = 0; i < cols; i++) for (let j = 0; j < rows; j++) f.cut(circle(1.5, 14), x + (i - (cols - 1) / 2) * 6, -24 + j * 6, 0.1)
}

// ---- the mixer

function mixer() {
  const f = sheet('mixer'), g = grid(f), F = P.fader.travel
  const small = { w: 11, l: 12, h: 10, style: 'fin', fin: 3.4, base: 3 }
  for (const [name, c, volume] of [['A', 0, 0.88], ['B', 7, 0.1]]) {
    const id = name.toLowerCase(), inner = name === 'A' ? c + 2 : c, outer = name === 'A' ? c : c + 1
    // Three short sliders draw the tone: bass on the left, treble on the right, like on a piano.
    const tone = [['low', 'Low', 'Bass. Swap it between two tracks.', name === 'A' ? 0.5 : 0.04], ['mid', 'Mid', 'Voices and melodies.', name === 'A' ? 0.42 : 0.5], ['high', 'High', 'Treble.', 0.5]]
    tone.forEach(([k, word, help, value], i) => {
      const p = g.spot(c + i, 0, 1, 3)
      f.slider({ id: `${k}-${id}`, name: `${word} ${name}`, help, ...p, travel: F, value, detent: true, cap: small })
      f.line(p.x - 9, p.z, p.x - 6.6, p.z).line(p.x + 6.6, p.z, p.x + 9, p.z).text(word, p.x, p.z + 32.4)
    })
    const q = g.spot(c, 3, 3, 1)
    f.slider({ id: `filter-${id}`, name: `Filter ${name}`, help: 'Left takes away the treble, right takes away the bass. In the middle it does nothing.', ...q, travel: F, along: 'x', value: name === 'A' ? 0.5 : 0.36, detent: true, cap: small })
    f.line(q.x, q.z + 6.4, q.x, q.z + 8).text('Filter', q.x, q.z + 11.4)
    const v = g.spot(outer, 4, 2, 3)
    f.slider({ id: `volume-${id}`, name: `Volume ${name}`, help: `How loud player ${name} is in the room.`, ...v, travel: F, value: volume, cap: { w: 23, l: 13, h: 10.5, dip: 2, role: 'capRoom', lineRole: 'markRoom', line: 1.6 } })
    f.scale({ ...v, travel: F, count: 6, length: 2, gap: 14.4, sides: [-1, 1], long: [0, 5] })
    g.key(`cue-${id}`, `Headphones ${name}`, `Hear player ${name} in your headphones before the room does.`, [inner, 4], { label: 'Cue', size: 2.8, lamp: 'lampCue', latch: true, on: name === 'B', role: 'capCue', mark: 'markCue' })
    g.key(`effect-${id}`, `Effect ${name}`, `Sends player ${name} into the effect.`, [inner, 5], { label: 'Effect', lamp: 'lampLoop', latch: true, on: name === 'B' })
    const n = g.spot(inner, 6, 1, 1)
    f.text(name, n.x, n.z, 9, { font: 'barlowBold' })
  }

  const dial = (p, word, r = P.knob.small, count = 11) => f.ticksAround(p.x, p.z, r + 2.2, { count, length: 1.3, long: [0, (count - 1) / 2, count - 1] }).text(word, p.x, p.z + 19.6)
  const tip = (pointer) => ({ style: { roles: { pointer } } })
  dial(g.knob('time', 'Beats', 'How far apart the echoes are, in beats.', [3, 0], P.knob.small, { value: -0.3, ...tip('pointerLoop') }), 'Beats', undefined, 7)
  dial(g.knob('amount', 'Amount', 'How much of the effect you hear.', [5, 0], P.knob.small, { value: 0.15, ...tip('pointerLoop') }), 'Amount')
  g.key('echo', 'Echo', 'The effect repeats the sound.', [3, 2, 2, 1], { label: 'Echo', lamp: 'lampLoop', latch: true, on: true })
  g.key('reverb', 'Reverb', 'The effect puts the sound in a big room.', [5, 2, 2, 1], { label: 'Reverb', lamp: 'lampLoop', latch: true })
  dial(g.knob('master', 'Master', 'The volume in the room.', [3, 3], 14, { value: 0.2, style: { h: 16, roles: { cap: 'knob', pointer: 'pointerRoom' } } }), 'Master', 14)
  const h = g.spot(5, 3, 2, 1)
  f.icon('phones', h.x, h.z + 1, 8)
  g.key('cue-master', 'Headphones: master', 'Hear what the room hears.', [5, 4, 2, 1], { label: 'Master', lamp: 'lampCue', latch: true, role: 'capCue', mark: 'markCue' })
  const m = g.knob('phones-mix', 'Cue and Master', 'Blend the next track with what the room hears.', [3, 5], P.knob.small, { value: -0.5, ...tip('pointerCue') })
  f.ticksAround(m.x, m.z, P.knob.small + 2.2, { count: 3, length: 1.8 }).text('Cue', m.x - 12, m.z + 19.6).text('Master', m.x + 12, m.z + 19.6)
  dial(g.knob('phones-level', 'Headphones level', 'How loud your headphones are.', [5, 5], P.knob.small, { value: 0, ...tip('pointerCue') }), 'Level')
  g.done()

  // The level lights lie in the same strip as the two screens. Each trim knob sits above its own channel.
  const bar = strip('mixer-bar')
  const rows = [['A', 0.75], ['Room', 0.8], ['B', 0.46]], n = 40, step = 3.6
  rows.forEach(([word, level], j) => {
    const z = (j - 1) * 17
    for (let i = 0; i < n; i++) bar.solid(i < Math.round(n * level) ? (i >= n - 2 ? 'ledClip' : i >= n - 6 ? 'ledWarn' : 'ledGood') : 'ledOff', slab({ outline: rect(2.1, 5.4, 0.3), h: 0.1, edge: 0, foot: 0, bottom: false }), (i - (n - 1) / 2) * step, 0.05, z)
    bar.text(word, -77, z, 2.7, { align: 'right' })
    bar.foot_({ id: `meter-${word.toLowerCase()}`, kind: 'meter', shape: 'rect', w: n * step, d: 5.4, x: 0, z, high: 0, under: { w: n * step, d: 10, h: 5 } })
  })
  for (const [name, x] of [['A', X(0.5)], ['B', X(9.5)]]) {
    bar.knob({ id: `trim-${name.toLowerCase()}`, name: `Trim ${name}`, help: 'Evens out quiet and loud tracks.', x, z: -2, r: P.knob.trim, value: name === 'A' ? 0.1 : -0.1, style: { ...KNOB, h: 11, grip: { count: 30, depth: 0.4 }, roles: { cap: 'knobBar' } } })
    bar.ticksAround(x, -2, P.knob.trim + 2, { count: 11, length: 1.2, long: [0, 5, 10] }).text(`Trim ${name}`, x, 17)
  }

  const front = frontWall('mixer-front')
  front.jack({ id: 'phones', x: 0, z: 0, r: 3.4, nut: 6.6, name: 'Headphones', help: 'The headphones plug in here.' }).icon('phones', 14, 0, 4.4) // between two knobs, so its long body runs free under the sheet
  const back = backWall('mixer-back')
  back.power({ x: -106, z: 12, r: 8.5 }).jack({ x: -78, z: 12, r: 3, nut: 6, high: 2 }).text('Power', -78, 25.5)
  for (const [i, t] of ['B', 'A'].entries()) { const x = -36 + i * 42; back.rca({ x: x - 9, z: 12 }).rca({ x: x + 9, z: 12, ringRole: 'rcaRed' }).text(`Player ${t}`, x, 25.5) }
  back.xlr({ x: 62, z: 5 }).xlr({ x: 98, z: 5 }).text('Room', 80, 25.5)
  return { group: box(f, bar, front, back), faces: [f, bar] }
}

/** The computer lies flat on the floor. This tells where it is, seen from the leaning strip above it. */
function computer(s) {
  const { w, d, h, back, stand } = P.pi, y = P.floor + stand + h, rear = -FRONT + 1.5 + back, near = rear + d
  const slope = (z, up) => { const dz = CREASE - z, dy = up - P.field; return { z: P.bar.d / 2 - (dz * COS + dy * SIN), deep: dz * SIN - dy * COS } }
  const a = slope(near, y), b = slope(rear, y), low = slope(near, y - h)
  return { id: 'Raspberry Pi 5', x: s * P.pi.x, z: (a.z + b.z) / 2, w, d: a.z - b.z, top: a.deep, h: low.deep - a.deep }
}

export default {
  id: 'kit', name: 'Kit', number: 2, params: P,
  build() {
    const a = player(1), m = mixer(), b = player(-1), step = P.box.w + P.box.between
    return {
      boxes: [{ id: 'A', group: a.group, x: -step }, { id: 'M', group: m.group, x: 0 }, { id: 'B', group: b.group, x: step }],
      faces: [...a.faces, ...m.faces, ...b.faces],
      // Free depth, measured straight down from each surface to the bottom sheet.
      room: (face, x, z) => (/bar$/.test(face) ? (P.field - P.floor + (P.bar.d / 2 - z) * SIN) / COS - P.bar.glass : P.field - P.floor - P.sheet.h),
      inside: { 'player-a-bar': [computer(1)], 'player-b-bar': [computer(-1)], 'mixer-bar': [computer(0)] },
      size: { w: step * 3 - P.box.between, d: P.box.d, h: TOP + P.side.proud },
    }
  },
  roles: {
    body: { color: '#dbd9d3', metal: 0, rough: 0.62, grain: 'blast' },
    cheek: { like: 'body' },
    key: { color: '#b3b1ab', metal: 0, rough: 0.5, grain: 'soft' },
    knob: { color: '#3b3a38', metal: 0, rough: 0.55, grain: 'soft' }, cap: { like: 'knob' }, knobBar: { color: '#dbd9d3', metal: 0, rough: 0.5, grain: 'soft' },
    tyre: { color: '#2c2b2a', metal: 0, rough: 0.78, grain: 'rubber' }, wheelDish: { color: '#bdbdbb', metal: 1, rough: 0.34, grain: 'blast' }, wheelHub: { color: '#d5d5d3', metal: 1, rough: 0.35, grain: 'lathe' },
    wheelTop: { color: '#cfcfcd', metal: 1, rough: 0.32, grain: 'lathe', aniso: 0.6 },
    // Three accents, one meaning each. Red: it goes to the room. Blue: you prepare, with Cue or in your headphones. Yellow: loops and effects.
    capPlay: { color: '#d64d2c', metal: 0, rough: 0.5, grain: 'soft' }, capRoom: { like: 'knob' }, markRoom: { color: '#f0603c', metal: 0, rough: 0.5 }, pointerRoom: { color: '#f0603c', metal: 0, rough: 0.5 },
    capCue: { color: '#34363c', metal: 0, rough: 0.5, grain: 'soft' }, pointerCue: { color: '#7ea2f5', metal: 0, rough: 0.5 },
    dimple: { color: '#8d8b86', metal: 0, rough: 0.6 }, dimpleLoop: { color: '#4a3508', metal: 0, rough: 0.6 },
    capLoop: { color: '#cf9a2c', metal: 0, rough: 0.5, grain: 'soft' }, pointerLoop: { color: '#f3bb2c', metal: 0, rough: 0.5 },
    markPlay: { color: '#fbf5ea', metal: 0, rough: 0.6 }, markCue: { color: '#a9c1ff', metal: 0, rough: 0.6 }, markGrid: { color: '#aeaca5', metal: 0, rough: 0.7 },
    lampPlay: { color: '#7a2a18', metal: 0, rough: 0.4, glow: ['#ff5a32', 1] }, lampCue: { color: '#26345a', metal: 0, rough: 0.4, glow: ['#6d9bff', 1] }, lampLoop: { color: '#6e5210', metal: 0, rough: 0.4, glow: ['#ffbe1f', 1] },
    ledWarn: { color: '#6a2a18', metal: 0, rough: 0.4, glow: ['#ff6a3d', 1] },
  },
  finishes: [
    { id: 'chalk', name: 'Chalk', swatch: '#dbd9d3', roles: {} },
    { id: 'bare', name: 'Bare aluminium', swatch: '#b9bbbd', roles: {
      body: { color: '#b9bbbd', metal: 1, rough: 0.42, grain: 'brush', aniso: 0.35 }, cheek: { like: 'body' }, key: { color: '#e4e3df' }, knobBar: { color: '#e4e3df' }, markGrid: { color: '#6f7276' },
    } },
    { id: 'green', name: 'Bottle green', swatch: '#24453b', roles: {
      body: { color: '#24453b' }, cheek: { like: 'body' }, key: { color: '#d9d5c7' }, knobBar: { like: 'key' },
      knob: { color: '#1a1c1b' }, cap: { like: 'knob' }, tyre: { color: '#161817' }, capCue: { color: '#1f2224' },
      mark: { color: '#e6e1d2' }, markGrid: { color: '#6f8d82' }, screw: { color: '#b9bbbd' },
    } },
  ],
  views: {
    setup: { at: [0, 24, 4], turn: -24, tilt: 34, width: 880 },
    top: { at: [0, 20, 0], turn: 0, tilt: 89, width: 860 },
    player: { at: [-264, 30, 4], turn: -24, tilt: 42, width: 370 },
    wheel: { at: [-300, 40, 52], turn: -36, tilt: 26, width: 210 },
    controls: { at: [-190, 40, 66], turn: 22, tilt: 40, width: 150 },
    mixer: { at: [0, 30, 4], turn: 22, tilt: 44, width: 370 },
    back: { at: [0, 30, -60], turn: 158, tilt: 24, width: 900 },
  },
  screen: { back: '#08090a', text: '#f4f0e6', soft: '#8f8b82', wave: '#d6d1c5', played: '#5b5953', bar: '#ff5a32', loop: '#ffbe1f', font: 'Barlow Semi Condensed' },
}
