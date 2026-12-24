// What is inside the boxes of the second round: where every part stands or hangs, how much room it takes, and a simple drawing of it.
// `parts` gives the places. The check in scripts/inside.js and the drawing below both use them, so they can't disagree.
// A place is a list of solids: { box: [w, h, d] }, { round: r, h, along: 'y' | 'z' } or { prism: outline, h }, with `at` as the middle.
// `sheet: 'field' | 'screen'` means: seen from that sheet (x, y out of the sheet, z towards you). Without it: seen from the box, y = 0 is the table.
import { Group } from 'three'
import { at, circle, merge, mesh, rect, slab, turned } from '../kit/face.js'
import { SIZES } from '../sizes.js'

const S = SIZES.inside
/** The body of each socket behind the wall: how wide, how high, and how deep from the outside of the wall. */
export const SOCKET = S.socket

// ---- the places

/** The black ring under the gap around the wheel: how far it reaches in and out from the edge of the wheel, its top, and how thick it is. */
/** The lower side of the wheel, above the metal. It lies on the shaft of the bearing. */
const UNDER = 2.4
const SHADE = [9, 1.9, -6.6, 0.6]

const box = (w, h, d, x, y, z, sheet) => ({ box: [w, h, d], at: [x, y, z], sheet })
const round = (r, h, x, y, z, sheet, along = 'y') => ({ round: r, h, along, at: [x, y, z], sheet })

/** The solids of a computer whose board starts at `y`. `up`: 1 when its parts look up, -1 when it hangs. `x`, `z`: the middle of the board. */
function computerAt(x, y, z, up, sheet) {
  const C = S.computer, H = C.header, F = C.fins, X = (v) => x + v - C.w / 2, Z = (v) => z + up * (C.d / 2 - v), high = C.board + C.sockets
  const place = (w, h, d, px, from, pz) => box(w, h, d, px, y + up * (from + h / 2), pz, sheet) // `from`: height above the lower side of the board
  return {
    solids: [place(C.w + C.over, high, C.d, x + C.over / 2, 0, z), place(H.w, C.pins, H.d, X(H.x), -C.pins, Z(H.y))],
    air: place(F.w, S.air, F.d, X(F.x), high, Z(F.y)),
    plug: { id: 'power plug of the computer', ...place(S.plug.w, S.plug.h, S.plug.long, X(C.usbC), C.board + 1.6 - S.plug.h / 2, z + up * (C.d / 2 + S.plug.long / 2)) },
    ribbon: { id: 'screen cable', ...place(S.ribbon.w, S.ribbon.h, S.ribbon.long, X(C.ribbon), C.board + 1 - S.ribbon.h / 2, z + up * (C.d / 2 + S.ribbon.long / 2)) },
    leads: { id: 'plugs for the music sockets', ...place(S.leads, 14, C.d, x + C.w / 2 + C.over + S.leads / 2, C.board + 1, z) },
  }
}

/** All parts of one box. `kind` is 'player' or 'mixer'. */
export function parts(M, P, kind) {
  const B = P.body, W = kind === 'player' ? M.w : P.mixer.w, floor = B.low + B.wall, rear = M.back + B.back + B.wall, front = M.front - B.back - B.wall, e = W / 2 - B.back - B.plate
  const list = [], screen = P.screen, stand = (id, w, h, d, x, z, lift, more = {}) => list.push({ id, on: 'floor', solids: [box(w, h, d, x, floor + lift + h / 2, z)], x, z, lift, ...more })
  const socket = (id, type, xs, y, o = {}) => { // `xs`: places on the wall, seen from behind for the back wall
    const s = SOCKET[type], t = B.wall, side = o.front ? 1 : -1, deep = s.deep - t, x = side * xs, z = side * -1 * (deep / 2) + (o.front ? front : rear)
    list.push({ id, on: o.front ? 'wall-front' : 'wall-back', fixed: true, solids: [s.r ? round(s.r, deep, x, y, z, undefined, 'z') : box(s.w, s.h, deep, x, y, z)], rooms: s.behind ? [{ id: `cable behind ${id}`, ...box(s.w ?? s.r * 2, s.h ?? s.r * 2, s.behind, x, y, z + side * -1 * (deep / 2 + s.behind / 2)) }] : [] })
  }
  const high = 36 // of the sockets above the table, as in the back walls

  if (kind === 'player') {
    // The panel lies in its hole with the glass level with the metal. The computer is screwed onto the four pillars in its middle.
    const N = S.panel, L = N.plate, V = N.pillars, U = N.computer, G = M.glass, px = G + U.at[0] - S.computer.holes + S.computer.w / 2, hung = computerAt(px, -U.deep, U.at[1], -1, 'screen')
    list.push({ id: 'panel', on: 'lid-screen', solids: [
      box(screen.w, N.glass, screen.d, G, -N.glass / 2, 0, 'screen'), box(L.w, N.back - N.glass, L.d, G + L.at[0], -(N.back + N.glass) / 2, L.at[1], 'screen'),
      ...N.bumps.list.map(([w, d, x]) => box(w, N.bumps.deep - N.back, d, G + x, -(N.bumps.deep + N.back) / 2, N.bumps.z, 'screen')),
      ...[-1, 1].flatMap((a) => [-1, 1].map((b) => round(2.5, V.deep - N.back, G + V.at[0] + (a * V.w) / 2, -(N.back + V.deep) / 2, V.at[1] + (b * V.d) / 2, 'screen')))] })
    list.push({ id: 'computer', on: 'lid-screen', x: px, z: U.at[1], solids: hung.solids, air: hung.air, rooms: [hung.plug, hung.ribbon, hung.leads] })
    socket('power switch', 'power', -e + 26, high); socket('power socket', 'jack', -e + 54, high); socket('link socket', 'ethernet', e - 78, high); socket('sound sockets', 'rca', e - 35, high)

    // The sound card stands on the floor behind the sound sockets. Its own two sockets look back, with room for the plugs between.
    const C = S.sound, plug = S.phonoPlug, x = Math.max(-e + C.w / 2 + 2.5, -(e - 35)), z0 = rear + SOCKET.rca.deep - B.wall + plug.long, lift = C.below + 1.4
    stand('sound', C.w, C.h, C.d, x, z0 + C.d / 2, lift - C.below, { board: floor + lift, rooms: [{ id: 'plugs of the sound card', ...box(plug.w, plug.h, plug.long, x - C.rca, floor + lift + C.axis, z0 - plug.long / 2) }] })
    const J = S.power; stand('power', J.w, J.h, J.d, e - 54, rear + SOCKET.jack.deep - B.wall + 14 + J.d / 2, 3)
    const R = S.reader; stand('reader', R.w, R.h, R.d, -e + 3 + R.w / 2, M.sheets.field.z, 3)

    // The bearing stands on the floor, square to the field sheet, so the wheel lies level with the metal.
    const A = S.bearing, F = M.sheets.field, H = F.y - floor, foot = 4, top = -1
    list.push({ id: 'bearing', on: 'floor', solids: [round(A.foot, foot, M.wheelAt, floor + foot / 2, F.z), round(A.r, H - foot + top, M.wheelAt, (top - (H - foot)) / 2, 0, 'field')], height: H, foot, top, through: true })
    const Q = S.sensor, low = -(H - foot - 3); list.push({ id: 'sensor', on: 'floor', solids: [box(Q.w, Q.w, Q.h, M.wheelAt, low + Q.w / 2, -(A.r + 2.5 + Q.h / 2), 'field')], low, through: true })
    // The wheel itself: a top, and a ring that reaches down through the sheet. The bearing and the sensor stand in its hollow.
    const r = M.r, ring = 7 + r * 0.074, n = 24
    list.push({ id: 'wheel', on: 'lid-field', fixed: true, solids: [round(r - ring, P.wheel.high - UNDER, M.wheelAt, (P.wheel.high + UNDER) / 2, 0, 'field'), ...Array.from({ length: n }, (_, i) => ({ ...box(ring - 1.4, P.wheel.high + 5, (2 * Math.PI * (r - 1.4)) / n, 0, 0, 0, 'field'), at: [M.wheelAt + Math.cos((i / n) * 2 * Math.PI) * (r - ring / 2 - 0.7), (P.wheel.high - 5) / 2, Math.sin((i / n) * 2 * Math.PI) * (r - ring / 2 - 0.7)], turn: (-i / n) * 2 * Math.PI })),
      // and the black ring that hangs under the gap around it
      ...Array.from({ length: n }, (_, i) => ({ ...box(SHADE[0] + SHADE[1], SHADE[3] - SHADE[2] - P.sheet.thick, (2 * Math.PI * (r + SHADE[1])) / n, 0, 0, 0, 'field'), at: [M.wheelAt + Math.cos((i / n) * 2 * Math.PI) * (r + (SHADE[1] - SHADE[0]) / 2), (SHADE[2] - SHADE[3] - P.sheet.thick) / 2, Math.sin((i / n) * 2 * Math.PI) * (r + (SHADE[1] - SHADE[0]) / 2)], turn: (-i / n) * 2 * Math.PI }))] })
  } else {
    socket('power switch', 'power', -e + 22, high); socket('power socket', 'jack', -e + 46, high)
    socket('sockets of player 2', 'rca', -e + 76, high); socket('sockets of player 1', 'rca', -e + 114, high)
    socket('room socket right', 'xlr', e - 62, high); socket('room socket left', 'xlr', e - 28, high)
    socket('headphones', 'jack', 0, (B.low + frontTop(M, P)) / 2, { front: true })

    // From the left: the two sound boards on top of each other with their small sockets to the right, the computer, the power part.
    const C = S.stack, plug = S.miniPlug, lift = C.below + 2, x = -e + 2.5 + C.d / 2, z = rear + SOCKET.xlr.deep - B.wall + SOCKET.xlr.behind + 1 + C.w / 2
    stand('sound', C.d, C.h, C.w, x, z, lift - C.below, { board: floor + lift, rooms: [{ id: 'plugs of the sound boards', ...box(plug.long, plug.h, plug.w, x + C.d / 2 + plug.long / 2, floor + lift + 1.6 + 2.5, z) }] })
    const K = S.computer, cx = e - 21 - S.power.d / 2 - 5 - K.over - K.w / 2, cz = rear + SOCKET.rca.deep - B.wall + 12 + K.d / 2, y = floor + 1 + K.pins, up = computerAt(cx, y, cz, 1)
    list.push({ id: 'computer', on: 'floor', x: cx, z: cz, board: y, solids: up.solids, air: up.air, rooms: [up.plug] })
    const J = S.power; stand('power', J.d, J.h, J.w, e - 21, rear + SOCKET.power.deep - B.wall + 12 + J.w / 2, 3, { turned: true })
    const R = S.reader; stand('reader', R.w, R.h, R.d, 0, front - SOCKET.jack.deep - 12 - R.d / 2, 3)
  }
  return list
}
/** The upper edge of the front wall, straight under the field sheet. */
const frontTop = (M, P) => { const { tilt, y, z } = M.sheets.field, a = (tilt * Math.PI) / 180, F = M.front - P.body.back - P.body.wall; return y - P.sheet.thick / Math.cos(a) + (z - F) * Math.tan(a) - 0.1 }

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
    out.push({ id: f.id, on: `lid-${sheet}`, kind: f.kind, fixed: true, f, tray, solids })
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

/** The sound card of a player, seen from the middle of its solid. y = 0 is the table. */
function soundCard(p) {
  const C = S.sound, k = new Kit(), y = p.board, t = 1.6, edge = -C.d / 2 + C.barrel, mid = edge + C.edge / 2, top = y + t
  posts(k, 58, 49, y - C.below - (p.lift - 0), y, 0, mid)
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
  posts(k, 58, 49, y - C.below - p.lift, y, 0, mid)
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
export function draw(M, P, kind, list) {
  const inside = new Group(), find = (id) => list.find((p) => p.id === id), out = { inside, field: new Group(), screen: new Group() }
  inside.name = 'inside'; out.field.name = out.screen.name = 'under'
  const stand = (kit, p, ...words) => { const g = kit.part(p.id, ...words), [x, , z] = p.solids[0].at; g.position.set(x, 0, z); inside.add(g); return g }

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

    const p = find('bearing'), A = S.bearing, F = M.sheets.field, b = new Kit(), low = -(p.height - 1.5)
    b.put('holder', turned({ profile: [[A.ball, p.top - 0.4], [A.ball, p.top, 0.2], [A.r, p.top, 0.8], [A.r, p.top - 8, 0.4], [A.r - 3, p.top - 9.5, 0.6], [A.r - 3, low]], segments: 48, soft: 2 }))
    b.put('ic', turned({ profile: [[A.shaft + 1.6, p.top - 1.1], [A.ball - 1.6, p.top - 1.1]], segments: 48 })) // the seal between the two rings
    b.put('port', turned({ profile: [[A.ball - 1.8, p.top - 0.6], [A.ball + 0.1, p.top - 0.6]], segments: 48 }), turned({ profile: [[0, p.top + 3.4], [3, p.top + 3.4], [A.shaft, p.top + 3.4, 0.6], [A.shaft, p.top - 0.6], [A.shaft + 1.8, p.top - 0.6]], segments: 48, soft: 2 }))
    const foot = turned({ profile: [[A.r - 4, p.foot], [A.foot, p.foot, 0.7], [A.foot, 0]], segments: 48, soft: 2 }), heads = [0, 1, 2, 3].map((i) => post(2.2, 1.2, 0, p.foot + 1, 0, 18).translate(Math.cos((i + 0.5) * Math.PI / 2) * (A.foot - 5), 0, Math.sin((i + 0.5) * Math.PI / 2) * (A.foot - 5)))
    const tilt = (F.tilt * Math.PI) / 180, onFloor = (q) => q.translate(0, -p.height, 0).rotateX(-tilt) // the foot lies flat on the floor, the rest leans with the sheet
    b.put('holder', onFloor(foot)).put('port', ...heads.map(onFloor))
    const bear = b.part('bearing', 'The bearing of the wheel', 'The wheel turns on this bearing. It carries the hand and hardly rubs.'); bear.position.set(M.wheelAt, F.y, F.z); bear.rotation.x = tilt; inside.add(bear)
    const q = find('sensor'), Q = S.sensor, s = new Kit(), z = q.solids[0].at[2]
    s.put('board', brick(Q.w, Q.w, 1.6, 0, q.low + Q.w, z - 1.6, 0.4)).put('ic', brick(5, 4, 1.6, 0, q.low + Q.w - 5, z)).put('plugWhite', brick(9, 4, 3, 0, q.low + 6, z + 0.6)).put('post', brick(5, 7, 5, -7, q.low + 3, z - 5), brick(5, 7, 5, 7, q.low + 3, z - 5))
    const see = s.part('sensor', 'The sensor of the wheel', 'It feels how far and how fast the wheel turns, and tells the computer.'); see.position.set(M.wheelAt, F.y, F.z); see.rotation.x = tilt; inside.add(see)
  } else {
    const boards = soundBoards(find('sound')); for (const l of boards.all.values()) for (const g of l) g.rotateY(-Math.PI / 2)
    stand(boards, find('sound'), 'The sound boards', 'They take in the sound of the two players and send the mix to the room and to your headphones.')
    const p = find('computer'), g = computer(); posts(g, 58, 49, 7 - p.board, 0, -10, 0)
    const h = g.part('computer', 'The computer', 'The computer of the mixer. It mixes the two tracks and makes the effects.'); h.position.set(p.x, p.board, p.z); inside.add(h)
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
