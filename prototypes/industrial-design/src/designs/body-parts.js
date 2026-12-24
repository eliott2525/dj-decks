// What is inside the boxes of the second round: where every part stands or hangs, how much room it takes, and a simple drawing of it.
// `parts` gives the places of the electronics, `sockets` the holes in the walls, `frame` the blocks, brackets and screws that hold the box together.
// The check in scripts/inside.js and the drawing both use them, so they can't disagree.
// A place is a list of solids: { box: [w, h, d] }, { round: r, h, along: 'x' | 'y' | 'z' } or { prism: outline, h }, with `at` as the middle.
// Or { side, x }: a piece with this outline from the side, as [z, y], between two places from left to right.
// `sheet: 'field' | 'screen'` means: seen from that sheet (x, y out of the sheet, z towards you). Without it: seen from the box, y = 0 is the table.
// `frame: { tilt, y, z }` does the same for a part with its own slope.
import { Group } from 'three'
import { at, circle, merge, mesh, rect, sideways, slab, turned } from '../kit/face.js'
import { SIZES } from '../sizes.js'

const S = SIZES.inside, RAD = Math.PI / 180
/** The body of each socket behind the wall: how wide, how high, and how deep from the outside of the wall. */
export const SOCKET = S.socket

// ---- from a sheet to the box and back

/** From a point on a sheet (x, y out of the sheet, z towards you) to its place in the box. */
export function inBox({ tilt, y, z }, [px, py, pz]) { const c = Math.cos(tilt * RAD), s = Math.sin(tilt * RAD); return [px, y + py * c - pz * s, z + py * s + pz * c] }
/** The other way: from a place in the box to the drawing of a sheet. */
export function onSheet({ tilt, y, z }, [px, py, pz]) { const c = Math.cos(tilt * RAD), s = Math.sin(tilt * RAD), dy = py - y, dz = pz - z; return [px, dy * c + dz * s, dz * c - dy * s] }
/** Height above the table of the plane `deep` mm under a sheet, straight above or below z. */
export const under = ({ tilt, y, z }, deep, at) => y - deep / Math.cos(tilt * RAD) + (z - at) * Math.tan(tilt * RAD)
/** The place on a sheet, `deep` mm under its top, that lies at this z in the box. */
const along = ({ tilt, z }, deep, at) => (at - z + deep * Math.sin(tilt * RAD)) / Math.cos(tilt * RAD)

/** The black body from the side, as [z, y]. `out` is the outline of the side plates, `inside` the free room. */
export function outline(M, P) {
  const { field, screen } = M.sheets, t = P.sheet.thick, B = P.body, F = M.front - B.back, R = M.back + B.back
  const meet = (deep) => { const f = Math.tan(field.tilt * RAD), s = Math.tan(screen.tilt * RAD), z = (under(screen, deep, 0) - under(field, deep, 0)) / (s - f); return [z, under(field, deep, z)] }
  const shape = (front, back, low) => [[front, low], [front, under(field, t, front)], meet(t), [back, under(screen, t, back)], [back, low]]
  return { out: shape(F, R, B.low), inside: shape(F - B.wall, R + B.wall, B.low + B.wall) }
}
/** The lower and upper edge of a wall. */
export const wallEdges = (M, P, isBack) => { const { inside } = outline(M, P); return [P.body.low, (isBack ? inside[3][1] : inside[1][1]) - 0.1] }

// ---- the places

/** The black ring under the gap around the wheel: how far it reaches in and out from the edge of the wheel, its top, and how thick it is. */
/** The lower side of the wheel, above the metal. It lies on the shaft of the bearing. */
const UNDER = 2.4
const SHADE = [9, 1.9, -6.6, 0.6]
/** The foot of the bearing: how thick it is, and the thinnest place of the wedge below it. */
const FOOT = 3, WEDGE = 0.6

const box = (w, h, d, x, y, z, sheet) => ({ box: [w, h, d], at: [x, y, z], sheet })
const round = (r, h, x, y, z, sheet, along = 'y') => ({ round: r, h, along, at: [x, y, z], sheet })
const halfRoom = (P, kind, M) => (kind === 'player' ? M.w : P.mixer.w) / 2 - P.body.back - P.body.plate // from the middle to a side plate

/**
 * The sockets in the walls of one box: the only list. The drawing and the check both read it.
 * `x`: from the middle of the wall, as you see it from outside. `y`: above the table. `side`: 'back' or 'front'. `word`: what is printed below it.
 */
export function sockets(M, P, kind) {
  const e = halfRoom(P, kind, M), y = 36, power = { name: 'Power', help: 'The power goes in here.' }, back = (id, type, x, more) => ({ id, type, side: 'back', x, y, ...more })
  if (kind === 'player') return [
    back('power switch', 'power', -e + 26), back('power socket', 'jack', -e + 54, { ...power, word: 'Power' }),
    back('link socket', 'ethernet', e - 78, { word: 'Link' }), back('sound sockets', 'rca', e - 35, { word: 'Sound out' }),
  ]
  const [low, high] = wallEdges(M, P, false)
  return [
    back('power switch', 'power', -e + 22), back('power socket', 'jack', -e + 46, { ...power, word: 'Power' }),
    back('sockets of player 2', 'rca', -e + 76, { word: 'Player 2' }), back('sockets of player 1', 'rca', -e + 114, { word: 'Player 1' }),
    back('room socket right', 'xlr', e - 62), back('room socket left', 'xlr', e - 28, { word: 'Room', wordAt: -17 }),
    { id: 'headphones', type: 'jack', side: 'front', x: 0, y: (low + high) / 2, name: 'Headphones', help: 'The headphones plug in here.' },
  ]
}

/**
 * The solids of a computer whose board starts at `y`. `up`: 1 when its parts look up, -1 when it hangs. `x`, `z`: the middle of the board.
 * `turn`: -1 when it is turned half around, so that its row of pins is in front.
 */
function computerAt(x, y, z, up, sheet, turn = 1) {
  const C = S.computer, H = C.header, F = C.fins, t = C.board, high = t + C.sockets, X = (v) => x + turn * (v - C.w / 2), Z = (v) => z + up * turn * (C.d / 2 - v), back = up * turn
  const place = (w, h, d, px, from, pz) => box(w, h, d, px, y + up * (from + h / 2), pz, sheet) // `from`: height above the lower side of the board
  const on = (x0, x1, y0, y1, h, from = t) => place(x1 - x0, h, y1 - y0, X((x0 + x1) / 2), from, Z((y0 + y1) / 2)) // from corner to corner on the board
  return {
    solids: [on(0, C.w, 0, C.d, t, 0), on(66, C.w + C.over, 0, C.d, C.sockets), on(F.x - F.w / 2, F.x + F.w / 2, F.y - F.d / 2, F.y + F.d / 2, C.cooler), on(6, 44, -0.5, 7, 3.2), on(47, 58, 2, 18, 4),
      place(H.w, S.flat.base, H.d, X(H.x), t, Z(H.y)), place(H.w, C.pins, H.d, X(H.x), -C.pins, Z(H.y))],
    bounds: place(C.w + C.over, high, C.d, x + (turn * C.over) / 2, 0, z),
    air: place(F.w, S.air, F.d, X(F.x), high, Z(F.y)),
    pins: { x: X(H.x), y: y + up * (t + S.flat.base), z: Z(H.y), up, sheet }, // where the flat cable plugs in
    plug: { id: 'power plug of the computer', ...place(S.plug.w, S.plug.h, S.plug.long, X(C.usbC), t + 1.6 - S.plug.h / 2, z + back * (C.d / 2 + S.plug.long / 2)) },
    bend: { id: 'bend behind the power plug of the computer', ...place(S.plug.w, S.plug.h, S.usbBend, X(C.usbC), t + 1.6 - S.plug.h / 2, z + back * (C.d / 2 + S.plug.long + S.usbBend / 2)) },
    ribbon: { id: 'screen cable', ...place(S.ribbon.w, S.ribbon.h, S.ribbon.long, X(C.ribbon), t + 1 - S.ribbon.h / 2, z + back * (C.d / 2 + S.ribbon.long / 2)) },
    leads: { id: 'plugs for the music sockets', ...place(S.leads, 14, C.d, x + turn * (C.w / 2 + C.over + S.leads / 2), t + 1, z) },
  }
}

/**
 * The flat cable of 40 wires from the pins of the computer to the socket below the sound card.
 * It leaves the computer towards you, comes down to the floor, turns sideways in a fold, turns back in a second fold, and goes under the sound card.
 * `pins`: from computerAt. `card`: { x, z, low }: the middle of the socket, and its lower side above the table.
 */
function cable(M, pins, card, floor) {
  const C = S.flat, h = C.w / 2, { x, up, sheet } = pins, frame = M.sheets[sheet], seen = (p) => (frame ? inBox(frame, p) : p), plug = C.plug
  const [, y0, z0] = seen([x, pins.y + up * (plug.h + C.t / 2), pins.z + plug.d / 2]), flat = [0.7, 1.7, 2.5].map((v) => floor + v)
  const near = Math.max(card.z + plug.d / 2 + 4, z0 + 1.5 * (y0 - flat[0])), far = near + C.w, s = card.x < x ? 1 : -1 // both folds lie between `near` and `far`. `s`: 1 when the cable goes to the left
  const slope = Math.atan2(y0 - flat[0], near - z0) / RAD, long = Math.hypot(near - z0, y0 - flat[0])
  const bands = [ // seen from above, as [x, z]
    [[x - h, near], [x + h, near], s > 0 ? [x - h, far] : [x + h, far]],
    [[x + s * h, near], [x - s * h, far], [card.x + s * h, far], [card.x - s * h, near]],
    [[card.x - h, card.z], [card.x + h, card.z], [card.x + h, s > 0 ? far : near], [card.x - h, s > 0 ? near : far]],
  ]
  return {
    id: 'cable', on: 'floor', x, z: near, bands, flat, slope: { tilt: slope, y: (y0 + flat[0]) / 2, z: (z0 + near) / 2, long }, pins, card, length: Math.round(long + C.w + Math.abs(x - card.x) + near - card.z), // along the middle wire
    solids: [
      box(plug.w, plug.h, plug.d, x, pins.y + (up * plug.h) / 2, pins.z, sheet), box(plug.w, C.pins, plug.d, card.x, card.low - C.pins / 2, card.z),
      { box: [C.w, C.t, long], at: [x, 0, 0], frame: { tilt: slope, y: (y0 + flat[0]) / 2, z: (z0 + near) / 2 } }, ...bands.map((b, i) => ({ prism: b, h: C.t, at: [0, flat[i], 0] })),
    ],
    rooms: [
      { id: 'bend of the flat cable at the computer', ...box(C.w, C.bend, plug.d + C.turn, x, pins.y + up * (plug.h + C.bend / 2), pins.z + C.turn / 2, sheet) },
      { id: 'bend of the flat cable at the sound card', ...box(C.w, C.bend, plug.d + C.turn, card.x, floor + C.bend / 2, card.z + C.turn / 2) },
    ],
  }
}
/** The four posts below a sound board. The two beside the plug are thinner at the bottom, because the plug is wider than the space between them. */
const stilts = (x, z, dir, floor, y) => { // `dir`: 1 when the row of pins is in front
  const low = floor + S.flat.pins + S.flat.bend, row = z + dir * 24.5, other = z - dir * 24.5
  return [-1, 1].flatMap((s) => [round(2.4, y - floor, x + s * 29, (floor + y) / 2, other), box(4, low - floor, 8, x + s * 30.7, (floor + low) / 2, row), round(2.4, y - low, x + s * 29, (low + y) / 2, row)])
}

/** All parts of one box. `kind` is 'player' or 'mixer'. */
export function parts(M, P, kind) {
  const B = P.body, floor = B.low + B.wall, rear = M.back + B.back + B.wall, front = M.front - B.back - B.wall, e = halfRoom(P, kind, M)
  const list = [], screen = P.screen, stand = (id, w, h, d, x, z, lift, more = {}) => list.push({ id, on: 'floor', solids: [box(w, h, d, x, floor + lift + h / 2, z)], x, z, lift, ...more })
  const F_ = S.flat, below = F_.pins + F_.bend // room under the socket of a sound card, for the plug and the bend of the flat cable
  for (const { id, type, side: wall, x: seen, y } of sockets(M, P, kind)) {
    const s = SOCKET[type], side = wall === 'front' ? 1 : -1, deep = s.deep - B.wall, x = side * seen, z = side * -1 * (deep / 2) + (wall === 'front' ? front : rear)
    const more = (id_, from, long) => ({ id: id_, ...box(s.w ?? s.r * 2, s.h ?? s.r * 2, long, x, y, z + side * -1 * (deep / 2 + from + long / 2)) })
    list.push({ id, on: `wall-${wall}`, fixed: true, solids: [s.r ? round(s.r, deep, x, y, z, undefined, 'z') : box(s.w, s.h, deep, x, y, z)], rooms: s.behind ? [more(`cable behind ${id}`, 0, s.behind)] : [], asks: type === 'ethernet' ? [more('bend of a network cable', 0, S.netBend)] : [] })
  }

  if (kind === 'player') {
    // The panel lies in its hole with the glass level with the metal. The computer is screwed onto the four pillars in its middle.
    const N = S.panel, L = N.plate, V = N.pillars, U = N.computer, G = M.glass, px = G + U.at[0] - S.computer.holes + S.computer.w / 2, hung = computerAt(px, -U.deep, U.at[1], -1, 'screen')
    list.push({ id: 'panel', on: 'lid-screen', solids: [
      box(screen.w, N.glass, screen.d, G, -N.glass / 2, 0, 'screen'), box(L.w, N.back - N.glass, L.d, G + L.at[0], -(N.back + N.glass) / 2, L.at[1], 'screen'),
      ...N.bumps.list.map(([w, d, x]) => box(w, N.bumps.deep - N.back, d, G + x, -(N.bumps.deep + N.back) / 2, N.bumps.z, 'screen')),
      ...pillars(M).map(([x, z]) => round(2.5, V.deep - N.back, x, -(N.back + V.deep) / 2, z, 'screen'))] })
    list.push({ id: 'computer', on: 'lid-screen', x: px, z: U.at[1], solids: hung.solids, bounds: hung.bounds, air: hung.air, rooms: [hung.plug, hung.ribbon, hung.leads], asks: [hung.bend] })

    // The sound card stands on the floor behind the sound sockets, high enough for the plug of the flat cable below it. Its own two sockets look back, with room for the plugs between.
    const C = S.sound, plug = S.phonoPlug, x = Math.max(-e + C.w / 2 + 5, -(e - 35)), z0 = rear + SOCKET.rca.deep - B.wall + plug.long, y = floor + below + C.below, t = 1.6, edge = z0 + C.barrel, mid = edge + C.edge / 2, pins = edge + C.edge - 3.5
    list.push({ id: 'sound', on: 'floor', x, z: z0 + C.d / 2, board: y, floor, solids: [
      box(C.w, t + 2, C.edge, x, y + (t + 2) / 2, mid), box(C.w, t + 6.5, 33, x, y + (t + 6.5) / 2, edge + 16.5), box(28, C.h - C.below, C.barrel + 10.5, x - C.rca, y + (C.h - C.below) / 2, z0 + (C.barrel + 10.5) / 2), box(51, C.below, 5, x, y - C.below / 2, pins), ...stilts(x, mid, 1, floor, y)],
      rooms: [{ id: 'plugs of the sound card', ...box(plug.w, plug.h, plug.long, x - C.rca, y + C.axis, z0 - plug.long / 2) }] })
    list.push(cable(M, hung.pins, { x, z: pins, low: y - C.below }, floor))
    const J = S.power; stand('power', J.w, J.h, J.d, e - 54, rear + SOCKET.jack.deep - B.wall + 14 + J.d / 2, 3)
    const R = S.reader; stand('reader', R.w, R.h, R.d, -e + 3 + R.w / 2, M.sheets.field.z, 2)

    // The bearing stands on the floor, square to the field sheet, so the wheel lies level with the metal. A thin wedge below its foot takes up the slope.
    const A = S.bearing, F = M.sheets.field, H = F.y - floor, top = -1, wedge = WEDGE + A.foot * Math.sin(F.tilt * RAD), low = -(H - wedge)
    list.push({ id: 'bearing', on: 'floor', solids: [round(A.foot, FOOT, M.wheelAt, low + FOOT / 2, 0, 'field'), round(A.r, top - low - FOOT, M.wheelAt, (top + low + FOOT) / 2, 0, 'field'), round(A.foot, WEDGE, M.wheelAt, floor + WEDGE / 2, F.z - H * Math.sin(F.tilt * RAD))], height: H, low, top, wedge, through: true })
    const Q = S.sensor, base = low + FOOT + 2; list.push({ id: 'sensor', on: 'floor', solids: [box(Q.w, Q.w, Q.h, M.wheelAt, base + Q.w / 2, -(A.r + 2.5 + Q.h / 2), 'field')], low: base, through: true })
    // The wheel itself: a top, and a ring that reaches down through the sheet. The bearing and the sensor stand in its hollow.
    const r = M.r, ring = 7 + r * 0.074, n = 24
    list.push({ id: 'wheel', on: 'lid-field', fixed: true, solids: [round(r - ring, P.wheel.high - UNDER, M.wheelAt, (P.wheel.high + UNDER) / 2, 0, 'field'), ...Array.from({ length: n }, (_, i) => ({ ...box(ring - 1.4, P.wheel.high + 5, (2 * Math.PI * (r - 1.4)) / n, 0, 0, 0, 'field'), at: [M.wheelAt + Math.cos((i / n) * 2 * Math.PI) * (r - ring / 2 - 0.7), (P.wheel.high - 5) / 2, Math.sin((i / n) * 2 * Math.PI) * (r - ring / 2 - 0.7)], turn: (-i / n) * 2 * Math.PI })),
      // and the black ring that hangs under the gap around it
      ...Array.from({ length: n }, (_, i) => ({ ...box(SHADE[0] + SHADE[1], SHADE[3] - SHADE[2] - P.sheet.thick, (2 * Math.PI * (r + SHADE[1])) / n, 0, 0, 0, 'field'), at: [M.wheelAt + Math.cos((i / n) * 2 * Math.PI) * (r + (SHADE[1] - SHADE[0]) / 2), (SHADE[2] - SHADE[3] - P.sheet.thick) / 2, Math.sin((i / n) * 2 * Math.PI) * (r + (SHADE[1] - SHADE[0]) / 2)], turn: (-i / n) * 2 * Math.PI }))] })
  } else {
    // From the left: the two sound boards on top of each other with their small sockets towards you, the computer with its row of pins towards you, the power part.
    const C = S.stack, plug = S.miniPlug, x = -e + 5.5 + C.w / 2, z = rear + SOCKET.xlr.deep - B.wall + SOCKET.xlr.behind + 1 + C.d / 2, y = floor + below + C.below, pins = z - 26
    list.push({ id: 'sound', on: 'floor', x, z, board: y, floor, solids: [box(C.w, C.h - C.below, C.d, x, y + (C.h - C.below) / 2, z), box(51, C.below, 5, x, y - C.below / 2, pins), ...stilts(x, z - 1.5, -1, floor, y)],
      rooms: [{ id: 'plugs of the sound boards', ...box(plug.w, plug.h, plug.long, x, y + 1.6 + 2.5, z + C.d / 2 + plug.long / 2) }] })
    const K = S.computer, cx = x + C.w / 2 + 4 + K.over + K.w / 2, cz = rear + SOCKET.rca.deep - B.wall + 12 + K.d / 2, up = computerAt(cx, floor + 1 + K.pins, cz, 1, undefined, -1)
    list.push({ id: 'computer', on: 'floor', x: cx, z: cz, board: floor + 1 + K.pins, solids: up.solids, bounds: up.bounds, air: up.air, rooms: [up.plug], asks: [up.bend] })
    list.push(cable(M, up.pins, { x, z: pins, low: y - C.below }, floor))
    const J = S.power; stand('power', J.d, J.h, J.w, e - 21, rear + SOCKET.power.deep - B.wall + 12 + J.w / 2, 3, { turned: true })
    const R = S.reader; stand('reader', R.w, R.h, R.d, 0, front - SOCKET.jack.deep - 12 - R.d / 2, 3)
  }
  return list
}
/** The four corner pillars of the panel, seen from the screen sheet: [x, z]. */
const pillars = (M) => { const V = S.panel.pillars; return [-1, 1].flatMap((a) => [-1, 1].map((b) => [M.glass + V.at[0] + (a * V.w) / 2, V.at[1] + (b * V.d) / 2])) }

// ---- what holds the box together

/**
 * The blocks in the corners, the bar under the joint, the brackets of the panel, and every screw.
 * A screw: `at` is the place under its head, `dir` the way it goes in, `long` its length, `hold` how much of its end must sit in metal. `on`: the piece that its head presses on.
 * `metal`: everything a screw may end in. `bar`: the pieces of the bar, each with its two ends and its outline from the side.
 */
export function frame(M, P, kind) {
  const W = kind === 'player' ? M.w : P.mixer.w, B = P.body, K = P.hold, Q = S.screw, t = P.sheet.thick, floor = B.low + B.wall, { field, screen } = M.sheets, { out } = outline(M, P), meet = out[2], F = out[0][0], R = out[3][0]
  const e = halfRoom(P, kind, M), a = K.block, blocks = [], screws = [], [frontLow, frontTop] = wallEdges(M, P, false)
  const zFront = F - B.wall - a / 2, zBack = R + B.wall + a / 2, deep = t + K.under // the top of a block lies this deep under the top of the sheet
  const tops = { front: under(field, deep, zFront + a / 2), middle: meet[1] - K.bar.h, back: under(screen, deep, zBack + a / 2) }, zs = { front: zFront, middle: meet[0], back: zBack }
  const screw = (id, on, at_, dir, long, more = {}) => screws.push({ id, on, at: at_, dir, long, r: Q.d / 2, head: Q.head, high: Q.high, hold: Q.hold, ...more })
  for (const s of [-1, 1]) {
    const side = s < 0 ? 'left' : 'right', x = s * (e - a / 2), wall = s * (e + B.plate), over = s * (W / 2 - K.side)
    for (const [where, z] of Object.entries(zs)) {
      const [near, far] = [z + a / 2, z - a / 2], top = where === 'back' ? under(screen, deep, far) : tops[where] // the back block is sawn off along the slope of its sheet
      blocks.push({ id: `block ${where} ${side}`, on: 'floor', block: true, x, z, low: floor, solids: [{ side: [[near, floor], [near, tops[where]], [far, top], [far, floor]], x: [x - a / 2, x + a / 2] }] })
      screw(`floor screw ${where} ${side}`, 'floor', [x, B.low, z], [0, 1, 0], 8)
      screw(`side screw ${where} ${side}`, 'side', [wall, K.low, z], [-s, 0, 0], 8)
    }
    screw(`side screw top ${side}`, 'side', [wall, tops.back - 12, zBack], [-s, 0, 0], 8)
    screw(`side screw bar ${side}`, 'side', [wall, meet[1] - 4, meet[0]], [-s, 0, 0], 8)
    screw(`front screw ${side}`, 'front', [s * (e - 6.5), (frontLow + frontTop) / 2, F], [0, 0, -1], 8)
    screw(`back screw low ${side}`, 'back', [x, K.low + 5, R], [0, 0, 1], 8)
    screw(`back screw high ${side}`, 'back', [x, tops.back - 5, R], [0, 0, 1], 8)
    // The sheets. In front and at the back the screw goes past the tray of a key and ends beside a block, at the joint it ends in the bar.
    screw(`sheet screw front ${side}`, 'field', [over, 0, along(field, 14, zFront)], [0, -1, 0], 16, { sheet: 'field' })
    screw(`sheet screw joint ${side}`, 'field', [over, 0, -M.d / 2 + K.joint], [0, -1, 0], 8, { sheet: 'field' })
    screw(`screen screw joint ${side}`, 'screen', [over, 0, M.lean / 2 - K.joint], [0, -1, 0], 8, { sheet: 'screen' })
    screw(`screen screw back ${side}`, 'screen', [over, 0, along(screen, 14, zBack - 1.7)], [0, -1, 0], 16, { sheet: 'screen' })
  }

  // The panel hangs on small brackets: a strip on its own corner pillars, and a block that keeps the strip away from the sheet.
  // On a side with free metal the bracket goes sideways. A player with the glass at its left edge has no metal there: that bracket goes to the front, into a gap in the bar.
  const brackets = [], N = S.panel, G = S.bracket, small = S.small, notch = []
  if (kind === 'player') for (const [px, pz] of pillars(M)) {
    const s = Math.sign(px - M.glass), edge = M.glass + s * (P.screen.w / 2 + 0.25), room = e - s * edge, front = pz > 0, d = N.pillars.deep, name = `${front ? 'front' : 'back'} ${s < 0 ? 'left' : 'right'}`
    let strip, cube, hold
    if (room > 15) { const x = edge + s * (G.free + G.block / 2), z = front ? pz - 1.7 : pz, end = x + (s * G.block) / 2, from = px - s * 5; strip = [Math.abs(end - from), G.wide, (end + from) / 2, z]; hold = [x, front ? pz - 2.7 : pz]; cube = [G.block, a] }
    else if (front) { const x = px + 0.5, z = P.screen.d / 2 + 0.25 + 0.8, end = z + 8.5, from = pz - 4.5; strip = [a, end - from, x, (end + from) / 2]; hold = [x, z + 4.25]; cube = [a, 8.5]; notch.push([x - a / 2 - 2, x + a / 2 + 2]) }
    else continue // The back corner on the left: the back wall is right behind the glass. The panel is stiff and hangs on the other three.
    brackets.push({ id: `bracket ${name}`, on: 'lid-screen', bracket: true, strip, cube, hold, pillar: [px, pz], x: strip[2], z: strip[3], solids: [box(strip[0], G.strip, strip[1], strip[2], -d - G.strip / 2, strip[3], 'screen'), box(cube[0], d - t, cube[1], hold[0], -(d + t) / 2, hold[1], 'screen')] })
    screw(`panel screw ${name}`, 'bracket', [px, -d - G.strip, pz], [0, 1, 0], 5, { sheet: 'screen', r: small.d / 2, head: small.head, high: small.high, hold: small.hold })
    screw(`bracket screw ${name}`, 'bracket', [hold[0], -d - G.strip, hold[1]], [0, 1, 0], 14, { sheet: 'screen', hold: 2.9 })
  }

  // The bar under the joint. Its top follows the two sheets.
  const b = K.bar, shape = (behind) => [[meet[0] + b.front, meet[1] - b.h], [meet[0] + b.front, under(field, t, meet[0] + b.front) - 0.05], [meet[0], meet[1] - 0.05], [meet[0] - behind, under(screen, t, meet[0] - behind) - 0.05], [meet[0] - behind, meet[1] - b.h]]
  const bar = []; let from = -e
  for (const [x0, x1] of notch) { bar.push({ x: [from, x0], side: shape(b.back) }, { x: [x0, x1], side: shape(1.5) }); from = x1 }
  bar.push({ x: [from, e], side: shape(b.back) })

  const metal = [...bar.map((p) => ({ id: 'bar', ...p })), ...[-1, 1].map((s) => ({ id: 'side plate', x: [s * e, s * (e + B.plate)].sort((p, q) => p - q), side: out })), ...blocks.map((p) => ({ id: p.id, ...p.solids[0] })), ...(kind === 'player' ? pillars(M).map(([x, z]) => ({ id: 'pillar of the panel', ...round(2.5, N.pillars.deep - N.back, x, -(N.pillars.deep + N.back) / 2, z, 'screen') })) : [])]
  const plates = [...Object.keys(zs).map((k) => ({ id: `block ${k}`, n: 2, t: a, outline: rect(a, (k === 'back' ? under(screen, deep, zBack - a / 2) : tops[k]) - floor), holes: [] })), ...brackets.flatMap((p) => [{ id: 'bracket strip', n: 1, t: G.strip, outline: rect(p.strip[0], p.strip[1]), holes: [] }, { id: 'bracket block', n: 1, t: d_(p), outline: rect(...p.cube), holes: [] }])]
  return { blocks, brackets, screws, metal, bar, plates }
}
const d_ = (p) => p.solids[1].box[1]

/** Cuts a flat outline off at four straight lines. */
const clip = (shape, [x0, x1, z0, z1]) => [[0, x0, 1], [0, x1, -1], [1, z0, 1], [1, z1, -1]].reduce((loop, [k, at, side]) => loop.flatMap((p, i) => {
  const q = loop[(i + 1) % loop.length], a = (p[k] - at) * side, b = (q[k] - at) * side, cut = a * b < 0 ? [p.map((v, j) => v + ((q[j] - v) * a) / (a - b))] : []
  return a >= 0 ? [p, ...cut] : cut
}), shape)
/**
 * What hangs under a sheet below its own controls. Below a hole for a key or a socket lies a black tray, so you never look into the box.
 * `tray`: { outer, inner, open }: two outlines on the sheet, and how deep it is under the metal. Near a wall or a side plate the tray is cut off straight.
 */
export function hanging(M, P, kind, face) {
  const sheet = /screen$/.test(face.id) ? 'screen' : 'field', out = [], t = P.sheet.thick, B = P.body, { tilt, z: mid } = M.sheets[sheet], s = Math.sin((tilt * Math.PI) / 180), c = Math.cos((tilt * Math.PI) / 180)
  const half = (kind === 'player' ? M.w : P.mixer.w) / 2 - B.back - B.plate - 0.5, rear = M.back + B.back + B.wall + 0.5, front = M.front - B.back - B.wall - 0.5
  for (const f of face.fit) {
    if (!f.under || f.kind === 'wheel' || f.kind === 'screen') continue
    const u = f.under, solids = [box(u.w, u.h, u.d, f.x, -t - u.h / 2, f.z, sheet)], ring = f.shape === 'round'
    let tray = null
    if (f.kind === 'key' || f.kind === 'port') {
      const [open, wall, more] = f.kind === 'key' ? [3.4, 1.4, ring ? 4.4 : 1.4] : [5.6, 0.8, 0.4], deep = t + open + 1, lines = (by) => [-half + by, half - by, (rear - mid + deep * s) / c + by, (front - mid + t * s) / c - by]
      const shape = (by) => (ring ? circle(f.r + more / 2 + by, 32) : rect(f.w + more + 2 * by, f.d + more + 2 * by)).map(([x, z]) => [x + f.x, z + f.z])
      tray = { outer: clip(shape(wall), lines(0)), inner: clip(shape(0), lines(0.6)), open }
      solids.push({ prism: tray.outer, h: open + 1, at: [0, -t - (open + 1) / 2, 0], sheet })
    }
    // A key sits on a small board. The part that is drawn is only the switch, so the check also asks for room below it.
    out.push({ id: f.id, on: `lid-${sheet}`, kind: f.kind, fixed: true, f, tray, solids, asks: f.kind === 'key' ? [{ id: 'board under a key', ...box(u.w + 4, S.keyBoard, u.d + 4, f.x, -t - u.h - S.keyBoard / 2, f.z, sheet) }] : [] })
  }
  return out
}

// ---- the drawing

/** A block. `top` is its upper side. */
const brick = (w, h, d, x, top, z, r = 0, edge = 0.18) => at(slab({ outline: rect(w, d, r, { steps: 3 }), h, edge, foot: 0, steps: 2 }), x, top, z)
const post = (r, h, x, top, z, n = 12) => at(slab({ outline: circle(r, n), h, edge: 0.15, foot: 0, steps: 2 }), x, top, z)
/** Parts by material: `put('board', geometry)`. In the end every material is one mesh. */
class Kit {
  all = new Map()
  put(role, ...g) { if (!this.all.has(role)) this.all.set(role, []); this.all.get(role).push(...g); return this }
  part(id, name, help) { const g = new Group(); g.name = `part-${id}`; g.add(...[...this.all].map(([role, list]) => mesh(role, merge(list)))); g.userData.control = { id: `part-${id}`, type: 'thing', name, help }; return g }
}
/** Lays a part that was made upright on its side, so that its top looks to the back. */
const back = (g) => g.rotateX(-Math.PI / 2)

/** The computer, parts up, seen from the middle of the lower side of its board. The USB sockets are on the right, the row of pins at the back. */
function computer() {
  const C = S.computer, k = new Kit(), t = C.board, X = (x) => x - C.w / 2, Z = (y) => C.d / 2 - y, on = (w, h, d, x, y, r) => brick(w, h, d, X(x), t + h, Z(y), r)
  k.put('board', brick(C.w, t, C.d, 0, t, 0, 3))
  k.put('ic', on(50.8, 2.5, 5, 32.5, 52.5), on(9, 1.4, 7, 74, 38))
  for (let i = 0; i < 20; i++) for (const j of [-1.27, 1.27]) k.put('pin', on(0.7, 8.4, 0.7, 8.4 + i * 2.54, 52.5 + j))
  k.put('port', on(21.3, 13.5, 16, C.w - 8.1, 10.2), ...[29.1, 47].map((y) => on(17.5, 15.8, 13.2, C.w - 5.9, y)), on(9, 3.2, 7.4, C.usbC, 3.2, 0.8), on(7, 3, 7.4, 25.8, 3.2), on(7, 3, 7.4, 39.2, 3.2))
  // The openings look out of the end: two for each USB block, one for the network.
  for (const [y, h, w, up] of [[10.2, 10, 12, 1.8], ...[29.1, 47].flatMap((q) => [[q, 5.6, 11.6, 1.6], [q, 5.6, 11.6, 9]])]) k.put('ic', brick(0.5, h, w, C.w / 2 + 2.95, t + up + h, Z(y), 0, 0.05))
  k.put('plugWhite', on(2.4, 4, 16, C.ribbon - 3, 10), on(2.4, 4, 16, C.ribbon + 4, 10))
  // The cooler: a plate, a row of fins and a fan.
  const w = 60, d = 42, x = 35, y = 27, h = S.computer.cooler
  k.put('cooler', on(w, 4, d, x, y, 2))
  for (let i = 0; i < 9; i++) k.put('cooler', on(24, h, 1.5, x - 17, y - d / 2 + 1.6 + i * ((d - 3.2) / 8)))
  k.put('cooler', at(slab({ outline: rect(33, d, 3, { steps: 3 }), holes: [circle(14.2, 40)], h: 7, edge: 0.4, foot: 0 }), X(x + 13.5), t + h, Z(y)))
  k.put('ic', post(14.4, 1, X(x + 13.5), t + h - 5, Z(y), 32), post(6, 4.6, X(x + 13.5), t + h - 0.4, Z(y), 24))
  for (let i = 0; i < 11; i++) k.put('ic', brick(0.9, 4, 7.6, 0, 0, -9.6, 0, 0.05).rotateY((i / 11) * 2 * Math.PI).translate(X(x + 13.5), t + h - 0.8, Z(y)))
  return k
}
const COMPUTER = ['The computer', 'The computer. It plays the music and draws the screen.']

/** Four metal posts under a board of w x d. */
const posts = (k, w, d, from, to, x = 0, z = 0) => k.put('post', ...[-1, 1].flatMap((a) => [-1, 1].map((b) => post(2.4, to - from, x + (a * w) / 2, to, z + (b * d) / 2, 6))))

/** The posts below a sound board, as in `stilts`. */
const legs = (k, dir, floor, y, mid) => { const low = floor + S.flat.pins + S.flat.bend; for (const s of [-1, 1]) k.put('post', post(2.4, y - floor, s * 29, y, mid - dir * 24.5, 6), post(2.4, y - low, s * 29, y, mid + dir * 24.5, 6), brick(4, low - floor, 8, s * 30.7, low, mid + dir * 24.5)) }

/** Heads of button head screws, from the list in `frame`. */
export function heads(list, role) {
  const head = [], deep = []
  for (const { at: [x, y, z], dir: [a, b, c], head: r, high: h } of list) {
    const set = (g) => (a ? g.rotateZ((a * Math.PI) / 2) : c ? g.rotateX((-c * Math.PI) / 2) : b > 0 ? g.rotateX(Math.PI) : g).translate(x, y, z)
    head.push(set(turned({ profile: [[r * 0.4, h * 0.35], [r * 0.42, h, 0.08], [r * 0.7, h * 0.92, 0.45], [r, h * 0.28, 0.25], [r, -0.3]], segments: 28, soft: 2 })))
    deep.push(set(slab({ outline: circle(r * 0.46, 6), h: 0.3, edge: 0, foot: 0 }).translate(0, h * 0.4, 0)))
  }
  return [mesh(role, merge(head)), mesh('dark', merge(deep))]
}

/** The flat cable with its two plugs, in the box. */
function ribbon(p, M) {
  const C = S.flat, k = new Kit(), { pins, card, slope } = p, frame = M.sheets[pins.sheet], lean = (g) => { if (!frame) return g; const a = frame.tilt * RAD; return g.rotateX(a).translate(0, frame.y, frame.z) }
  const thin = (o) => slab({ outline: o, h: C.t, edge: 0, foot: 0 })
  const top = pins.up > 0 ? pins.y + C.plug.h : pins.y
  k.put('ic', lean(brick(C.plug.w, C.plug.h, C.plug.d, pins.x, top, pins.z, 0.6)), brick(C.plug.w, C.pins, C.plug.d, card.x, card.low, card.z, 0.6))
  k.put('ribbon', lean(brick(C.w, C.t, C.plug.d / 2 + 0.5, pins.x, pins.up > 0 ? top + C.t : top - C.plug.h, pins.z + C.plug.d / 4)))
  k.put('ribbon', thin(rect(C.w, slope.long + 0.8)).translate(pins.x, C.t / 2, 0).rotateX(slope.tilt * RAD).translate(0, slope.y, slope.z), ...p.bands.map((b, i) => thin(b).translate(0, p.flat[i] + C.t / 2, 0)))
  return k
}

/** The sound card of a player, seen from the middle of its solid. y = 0 is the table. */
function soundCard(p) {
  const C = S.sound, k = new Kit(), y = p.board, t = 1.6, edge = -C.d / 2 + C.barrel, mid = edge + C.edge / 2, top = y + t
  legs(k, 1, p.floor, y, mid)
  k.put('board', brick(C.w, t, C.edge, 0, top, mid, 3)).put('ic', brick(50.8, C.below, 5, 0, y, edge + C.edge - 3.5))
  for (const s of [-1, 1]) {
    const x = -C.rca + s * 8.6
    k.put('ic', brick(10, 13, 10, x, top + 13, edge + 5.2, 0.4)).put('port', back(turned({ profile: [[2, 0], [4.15, 0, 0.3], [4.15, -C.barrel]], segments: 24, soft: 1 })).translate(x, y + C.axis, edge - C.barrel)).put(s < 0 ? 'rcaRed' : 'rcaWhite', back(turned({ profile: [[3, 0.05], [5, 0.05, 0.2], [5, -1.4]], segments: 24, soft: 1 })).translate(x, y + C.axis, edge - 1.2))
  }
  k.put('ic', brick(9, 1.4, 9, 4, top + 1.4, mid + 4), brick(5, 1.2, 4, -14, top + 1.2, mid + 8), brick(4, 1.2, 5, 20, top + 1.2, mid + 10))
  k.put('port', ...[[-20, 2], [-13, 0], [18, -4], [25, -4], [18, -12], [25, -12]].map(([x, z]) => post(2.6, 6, x, top + 6, mid + z, 16)))
  return k
}
/** Two boards on top of each other, with four small round sockets each. */
function soundBoards(p) {
  const C = S.stack, k = new Kit(), t = 1.6, y = p.board, mid = (C.d - 56) / 2
  legs(k, 1, p.floor, y, mid)
  for (const [i, b] of [y, y + t + C.between].entries()) {
    const top = b + t
    k.put('board', brick(C.w, t, 56, 0, top, mid, 3)).put('ic', brick(50.8, i ? 8.5 : C.below, 5, 0, i ? top + 8.5 : b, mid + 24.5))
    for (const x of [-19.7, -6.6, 6.6, 19.7]) k.put('ic', brick(12, 5, 11, x, top + 5, mid - 22.5, 0.4)).put('port', back(post(2.9, 3, 0, 0, 0, 20)).translate(x, top + 2.5, mid - 31))
    k.put('ic', brick(9, 1.4, 9, -8, top + 1.4, mid + 6), brick(9, 1.4, 9, 12, top + 1.4, mid + 6), brick(5, 1.2, 4, 25, top + 1.2, mid + 4))
    k.put('port', ...[-25, -18, 2].map((x) => post(2.6, 5.4, x, top + 5.4, mid - 8, 16)))
  }
  posts(k, 58, 49, y + t, y + t + C.between, 0, mid)
  return k
}
function powerPart(p) {
  const C = S.power, k = new Kit(), y = p.solids[0].at[1] - C.h / 2, t = 1.6, top = y + t
  posts(k, C.w - 5, C.d - 5, y - p.lift, y)
  k.put('board', brick(C.w, t, C.d, 0, top, 0, 1)).put('ic', brick(11, 6, 11, 2, top + 6, 0, 1.2), brick(5, 1.2, 5, -7.5, top + 1.2, 3))
  k.put('plugGreen', brick(7, C.h - t, 15, -C.w / 2 + 4.6, y + C.h, 0), brick(7, C.h - t, 15, C.w / 2 - 4.6, y + C.h, 0))
  for (const s of [-1, 1]) for (const z of [-3.7, 3.7]) k.put('port', post(2, 0.5, s * (C.w / 2 - 4.6), y + C.h + 0.12, z, 14))
  k.put('port', post(3, 6, 11.5, top + 6, -4.6, 18), post(3, 6, 11.5, top + 6, 4.6, 18))
  if (p.turned) for (const list of k.all.values()) for (const g of list) g.rotateY(Math.PI / 2)
  return k
}
function reader(p) {
  const C = S.reader, k = new Kit(), y = p.solids[0].at[1] - C.h / 2, t = 1.6, top = y + t
  posts(k, C.w - 6, C.d - 6, y - p.lift, y)
  k.put('board', brick(C.w, t, C.d, 0, top, 0, 2)).put('boardLight', brick(51, 1, 21, -5, top + 2.6, 1.5, 0.6)).put('ic', brick(51, 1.6, 2.4, -5, top + 1.6, -7), brick(51, 1.6, 2.4, -5, top + 1.6, 10), brick(7, 0.9, 7, -3, top + 3.5, 1.5))
  k.put('port', brick(6, 2.5, 7.6, -28.8, top + 5.1, 1.5, 0.6)).put('plugWhite', ...[-26, -13, 0, 13, 26].map((x) => brick(10, C.h - t, 4.4, x, y + C.h, -C.d / 2 + 2.6)), brick(4.4, C.h - t, 16, C.w / 2 - 3, y + C.h, 3))
  return k
}

/** Everything inside one box, ready to hang in: { inside, field, screen }. */
export function draw(M, P, kind, list, screws) {
  const inside = new Group(), find = (id) => list.find((p) => p.id === id), out = { inside, field: new Group(), screen: new Group() }
  inside.name = 'inside'; out.field.name = out.screen.name = 'under'
  const stand = (kit, p, ...words) => { const g = kit.part(p.id, ...words); g.position.set(p.x, 0, p.z); inside.add(g); return g }

  if (kind === 'player') {
    const G = P.screen, k = new Kit(), x = M.glass, N = S.panel, L = N.plate, V = N.pillars, U = N.computer, n = N.back
    k.put('ic', brick(G.w + 0.5, 1.6, G.d + 0.5, 0, -2.1, 0, 3)).put('panelBack', at(slab({ outline: rect(L.w, L.d, 1.5, { steps: 4 }), h: n - 3.8, edge: 0.2, foot: 0.8 }), L.at[0], -3.8, L.at[1]))
    for (const [w, d, bx] of N.bumps.list) k.put('panelBack', at(slab({ outline: rect(w, d, 4, { steps: 4 }), h: N.bumps.deep - n + 0.4, edge: 0, foot: 1.2 }), bx, -n + 0.4, N.bumps.z))
    k.put('port', brick(16, 0.4, 38, -41, -n + 0.3, N.bumps.z, 1)).put('board', brick(5, 0.8, 38, -36, -n + 0.2, N.bumps.z)).put('plugWhite', brick(3, 1.6, 16, -36, -n - 0.4, N.bumps.z - 6)) // the opening with the plug for the flat cable
    for (const { w, d, at: [ax, az], deep } of [V, U]) for (const a of [-1, 1]) for (const b of [-1, 1]) k.put('post', post(2.4, deep - n, ax + (a * w) / 2, -n, az + (b * d) / 2, 6))
    const g = k.part('panel', 'The back of the screen', 'The back of the screen. The computer is screwed onto it, so the two lift out together.'); g.position.set(x, 0, 0); out.screen.add(g)
    const c = computer()
    c.put('ribbon', brick(16, 0.3, 12, S.computer.ribbon - 42.5, 3.4, 33.5), brick(16, 7.6, 0.3, S.computer.ribbon - 42.5, 3.4, 39.5)) // the flat cable to the screen
    const h = c.part('computer', ...COMPUTER); h.position.set(find('computer').x, -U.deep, U.at[1]); h.rotation.x = Math.PI; out.screen.add(h)
    stand(soundCard(find('sound')), find('sound'), 'The sound card', 'The sound card. It turns the numbers of the track into sound for the mixer.')

    const p = find('bearing'), A = S.bearing, F = M.sheets.field, b = new Kit(), low = p.low + 1.5
    b.put('holder', turned({ profile: [[A.ball, p.top - 0.4], [A.ball, p.top, 0.2], [A.r, p.top, 0.8], [A.r, p.top - 8, 0.4], [A.r - 3, p.top - 9.5, 0.6], [A.r - 3, low]], segments: 48, soft: 2 }))
    b.put('ic', turned({ profile: [[A.shaft + 1.6, p.top - 1.1], [A.ball - 1.6, p.top - 1.1]], segments: 48 })) // the seal between the two rings
    b.put('port', turned({ profile: [[A.ball - 1.8, p.top - 0.6], [A.ball + 0.1, p.top - 0.6]], segments: 48 }), turned({ profile: [[0, p.top + 3.4], [3, p.top + 3.4], [A.shaft, p.top + 3.4, 0.6], [A.shaft, p.top - 0.6], [A.shaft + 1.8, p.top - 0.6]], segments: 48, soft: 2 }))
    const foot = turned({ profile: [[A.r - 4, FOOT], [A.foot, FOOT, 0.7], [A.foot, 0]], segments: 48, soft: 2 }), tops = [0, 1, 2, 3].map((i) => post(2.2, 1.2, 0, FOOT + 1, 0, 18).translate(Math.cos((i + 0.5) * Math.PI / 2) * (A.foot - 5), 0, Math.sin((i + 0.5) * Math.PI / 2) * (A.foot - 5)))
    const tilt = F.tilt * RAD, wedge = turned({ profile: [[A.r - 4, 0], [A.foot, 0], [A.foot, -1]], segments: 48, soft: 1 }), w = wedge.attributes.position // the foot leans with the sheet, the wedge below it stands flat on the floor
    for (let i = 0; i < w.count; i++) if (w.getY(i) < -0.5) w.setY(i, (-p.height + w.getZ(i) * Math.sin(tilt)) / Math.cos(tilt) - p.low)
    b.put('ic', wedge.translate(0, p.low, 0)).put('holder', foot.translate(0, p.low, 0)).put('port', ...tops.map((q) => q.translate(0, p.low, 0)))
    const bear = b.part('bearing', 'The bearing of the wheel', 'The wheel turns on this bearing. It carries the hand and hardly rubs. The black wedge below it makes the wheel level with the metal.'); bear.position.set(M.wheelAt, F.y, F.z); bear.rotation.x = tilt; inside.add(bear)
    const q = find('sensor'), Q = S.sensor, s = new Kit(), z = q.solids[0].at[2]
    s.put('board', brick(Q.w, Q.w, 1.6, 0, q.low + Q.w, z - 1.6, 0.4)).put('ic', brick(5, 4, 1.6, 0, q.low + Q.w - 5, z)).put('plugWhite', brick(9, 4, 3, 0, q.low + 6, z + 0.6)).put('post', brick(5, 7, 5, -7, q.low + 3, z - 5), brick(5, 7, 5, 7, q.low + 3, z - 5))
    const see = s.part('sensor', 'The sensor of the wheel', 'It feels how far and how fast the wheel turns, and tells the computer.'); see.position.set(M.wheelAt, F.y, F.z); see.rotation.x = tilt; inside.add(see)
  } else {
    const boards = soundBoards(find('sound')); for (const l of boards.all.values()) for (const g of l) g.rotateY(Math.PI) // the small sockets look to the front
    stand(boards, find('sound'), 'The sound boards', 'They take in the sound of the two players and send the mix to the room and to your headphones.')
    const p = find('computer'), g = computer(); posts(g, 58, 49, 7 - p.board, 0, -10, 0)
    const h = g.part('computer', 'The computer', 'The computer of the mixer. It mixes the two tracks and makes the effects.'); h.position.set(p.x, p.board, p.z); h.rotation.y = Math.PI; inside.add(h)
  }
  const flat = ribbon(find('cable'), M).part('cable', 'The flat cable', 'Forty thin wires side by side. They carry the music between the computer and the sound card.'); inside.add(flat)
  for (const p of list.filter((q) => q.block)) stand(new Kit().put('plinth', sideways(slab({ outline: p.solids[0].side.map(([z, y]) => [z - p.z, y]), h: P.hold.block, edge: 0.2, foot: 0.2 }), P.hold.block)), p, 'A corner block', 'A piece of solid aluminium. The floor, the walls and the grey sheets are screwed to six of these.')
  for (const p of list.filter((q) => q.bracket)) {
    const d = S.panel.pillars.deep, t = P.sheet.thick, k = new Kit().put('holder', brick(p.strip[0], S.bracket.strip, p.strip[1], 0, -d, 0, 0.6), brick(p.cube[0], d - t, p.cube[1], p.hold[0] - p.x, -t, p.hold[1] - p.z))
    const g = k.part(p.id.replaceAll(' ', '-'), 'A bracket of the screen', 'It holds the screen against the back of the grey sheet, so that you see no screws in front.')
    g.add(...heads(screws.filter((s) => s.on === 'bracket' && s.id.endsWith(p.id.slice(8))).map((s) => ({ ...s, at: [s.at[0] - p.x, s.at[1], s.at[2] - p.z] })), 'screwBody')); g.position.set(p.x, 0, p.z); out.screen.add(g)
  }
  stand(powerPart(find('power')), find('power'), 'The power part', 'It turns the 12 volts from the plug into the 5 volts that the computer needs.')
  stand(reader(find('reader')), find('reader'), 'The board for the keys', 'It reads every key, knob and slider, and tells the computer what you touch.')

  // The backs of the controls: a black tray below each hole, and the switch, pot or slider itself.
  for (const sheet of ['field', 'screen']) {
    const k = new Kit(), t = P.sheet.thick
    for (const { f, tray, kind: type } of list.filter((p) => p.f && p.on === `lid-${sheet}`)) {
      const u = f.under, y = -t - 0.02
      if (type === 'meter') { // The board with the level lights, right behind its glass.
        const l = new Kit().put('ic', brick(f.w + 0.5, 1.8, f.d + 0.5, 0, -2.1, 0, 3)).put('board', brick(u.w, 1.6, u.d, 0, -4.4, 0, 1))
        for (let i = 0; i < 6; i++) l.put('ic', brick(9, 1.6, 6, i % 2 ? 9 : -9, -6, -55 + i * 20)); l.put('plugWhite', brick(16, 5.6, 5, 0, -6, u.d / 2 - 5))
        const g = l.part('lights', 'The board with the level lights', 'It carries the small lamps that show how loud the music is.'); g.position.set(f.x, 0, f.z); out[sheet].add(g); continue
      }
      let from = y
      if (tray) {
        k.put('ic', slab({ outline: tray.outer, holes: [tray.inner], h: tray.open + 0.1, edge: 0, foot: 0, holeEdge: 0 }).translate(0, y, 0), slab({ outline: tray.outer, h: 1, edge: 0, foot: 0.15 }).translate(0, y - tray.open, 0)); from = y - tray.open - 1
      }
      const h = u.h - (y - from)
      if (type === 'slider') k.put('port', brick(u.w, h - 3.5, u.d, f.x, from, f.z)).put('ic', brick(u.w - 1, 1, u.d - 1, f.x, from - h + 3.5, f.z)).put('pin', ...[-1, 1].flatMap((s) => [-1.5, 1.5].map((x) => brick(0.8, 2.5, 1.2, f.x + x, from - h + 2.5, f.z + s * (u.d / 2 - 3)))))
      else if (type === 'port') k.put('port', brick(u.w, h, u.d, f.x, from, f.z, 0.6))
      else k.put(type === 'key' ? 'ic' : 'port', brick(u.w, h - 3, u.d, f.x, from, f.z, 0.6)).put('pin', ...[-3, 0, 3].map((x) => brick(0.8, 3, 0.8, f.x + x, from - h + 3, f.z + u.d / 2 - 1.6)))
    }
    if (kind === 'player' && sheet === 'field') { const r = M.r - 1.5, ring = 7 + M.r * 0.074; k.put('holder', post(r, 2.2, M.wheelAt, UNDER + 2.2, 0, 48), at(slab({ outline: circle(r, 48), holes: [circle(M.r - ring, 48)], h: 7.2, edge: 0, foot: 0.4, holeEdge: 0 }), M.wheelAt, UNDER, 0)) } // the lower side of the wheel
    if (kind === 'player' && sheet === 'field') k.put('ic', at(slab({ outline: circle(M.r + SHADE[1], 72), holes: [circle(M.r - SHADE[0], 72)], h: SHADE[3], edge: 0, foot: 0, holeEdge: 0 }), M.wheelAt, SHADE[2], 0), at(slab({ outline: circle(M.r + SHADE[1], 72), holes: [circle(M.r + SHADE[1] - 0.4, 72)], h: -t - SHADE[2], edge: 0, foot: 0, holeEdge: 0, bottom: false }), M.wheelAt, -t, 0)) // a black ring under the gap around the wheel, with a rim up to the metal
    out[sheet].add(k.part(`backs-${sheet}`, 'The backs of the keys and knobs', 'Here are the switches and the parts that turn. Thin wires go from here to the board for the keys.'))
  }
  return out
}
