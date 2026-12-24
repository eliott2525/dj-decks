// Where everything in the first box stands. One function builds the whole box from a few choices, so a size can change in one place.
// Millimetres. x to the right, y up from the table, z towards the DJ, 0 in the middle of the box.
// The outside follows the body study in prototypes/industrial-design (wheel of 190 mm). The numbers in brackets are part numbers of parts.json.
import { inBox, len, route, span, sub, type Frame, type Prim, type V } from './geometry.ts'

export type ScreenSize = '7' | '9' | '10'
/** Where the test sound card stands: in the box, or outside while the small sound card sits on the computer. */
export type Sound = 'card inside' | 'card outside'
/** `front`: height of the front edge. `lead`: length of the flat cable of the screen. `move`: shifts a part, only for tests that must fail. */
export type Choice = { screen: ScreenSize; sound: Sound; front?: number; move?: Record<string, V>; lead?: number; lift?: number; lip?: number }

/** One thing in the box. `at`: what carries it. `through`: the pieces of the case it goes through on purpose. */
export type Part = { id: string; no: number; at: 'floor' | 'back wall' | 'field sheet' | 'screen sheet' | 'case'; group: string; prims: Prim[]; through?: string[]; gap?: number }
/** Air that must stay free: for a plug, for pulling it out, for a cable, a hand or a tool. */
/** `holds`: the cables whose spare length lies here. */
export type Room = { id: string; group: string; prims: Prim[]; why: string; through?: string[]; holds?: string[] }
/** A key, a knob or the slider: the middle of its cap and the size of the cap. The opening around it belongs to the case. */
export type Cap = { id: string; no: number; in: Hole['in']; at: [number, number]; w: number; d: number; round: boolean }
/** `on`: the sheet that carries its first or last point, so we know how far the sheet can be lifted with the cable still plugged in. `made`: we cut it ourselves. */
export type Cable = { id: string; no: number; from: string; to: string; ends: string[]; r: number; bend: number; corners: V[]; have: number; extra: number; points: V[]; length: number; tight: number; free?: string[]; on?: { sheet: 'field sheet' | 'screen sheet'; end: 'first' | 'last' }; made?: boolean }
/** A hole for another team: seen from above for the floor, from outside for the back wall, on its upper face for a sheet. */
export type Hole = { id: string; no: number; in: 'floor' | 'back wall' | 'screen sheet' | 'field sheet'; at: [number, number]; shape: { d: number } | { w: number; h: number; r?: number }; for: string }

const RAD = Math.PI / 180
export const BODY = { field: { tilt: 3, d: 224 }, screenTilt: 22, sheet: 4, half: 0.6, back: 5.5, plate: 4, wall: 3, foot: 4, block: 10, under: 7, bar: { back: 10.1, front: 9.2, h: 7 } }
export const FLOOR = BODY.foot + BODY.wall // the upper side of the floor

/**
 * The three screens that are still open. Seen from the front, lying down. `at` counts from the middle of the glass: to the right, then towards the DJ. Depths from the upper face of the glass.
 * 7 and 10 inch: read in the 3D files of Raspberry Pi. 9 inch: read in the drawing of Waveshare.
 */
export const SCREENS = {
  '7': { name: 'Raspberry Pi Touch Display 2, 7 inch', w: 189.32, d: 120.24, glass: 0.7, back: [{ w: 164.8, d: 97.9, at: [2.93, 0], deep: 5.1 }], posts: { at: [-8.8, 0], deep: 14.96 }, plug: { at: [-16.5, 0], deep: 7.5, from: 'unknown' }, power: { at: [-2.7, 20.9], lead: 0, from: 'unknown' }, lead: 300, leadKind: '22 to 15 contacts' },
  '9': { name: 'Waveshare 9-DSI-TOUCH-B, 9 inch', w: 222.51, d: 139.95, glass: 0.7, back: [{ w: 213.38, d: 131.88, at: [1.32, 4.04], deep: 8.9 }, { w: 66.46, d: 40.46, at: [6.2, 2.2], deep: 13.2 }, { w: 40.49, d: 80.46, at: [82.2, 2.2], deep: 13.2 }], posts: { at: [-8.82, 2.2], deep: 16.1 }, plug: { at: [-34.1, -3.4], deep: 9, from: 'left' }, power: { at: [-34.4, 13], lead: 110, from: 'left' }, lead: 200, leadKind: '22 to 22 contacts' },
  '10': { name: 'Raspberry Pi Touch Display 2, 10 inch', w: 248.1, d: 166.88, glass: 1.15, back: [{ w: 231.2, d: 143.4, at: [3.4, 0], deep: 5.2 }, ...([[82.2, 61], [82.2, -61], [-77.8, 61], [-77.8, -61]] as const).map((at) => ({ w: 14, d: 5.6, at, deep: 10.1 }))], posts: { at: [6.9, 0], deep: 15.6 }, plug: { at: [-0.3, 0], deep: 8, from: 'unknown' }, power: { at: [13, 20.9], lead: 0, from: 'unknown' }, lead: 200, leadKind: '22 to 22 contacts' },
} as const
const POSTS = [58, 49] // the four threaded posts, the same on all three screens

/** The outside for one screen: how wide, how deep the screen sheet is, and the slopes. */
export function body(screen: ScreenSize, front: number) {
  const S = SCREENS[screen], w = screen === '10' ? 350 : 324, d = BODY.field.d, h = BODY.half, lean = Math.max(163.95, S.d + 24) // the 7 inch glass lies in the same box as the 9 inch one
  const a = BODY.field.tilt * RAD, b = BODY.screenTilt * RAD, deep = (d + h) * Math.cos(a) + (lean + h) * Math.cos(b), zf = deep / 2, crease = { z: zf - (d + h) * Math.cos(a), y: front + (d + h) * Math.sin(a) }
  const field: Frame = { tilt: BODY.field.tilt, y: front + (d / 2) * Math.sin(a), z: zf - (d / 2) * Math.cos(a) }, sheet: Frame = { tilt: BODY.screenTilt, y: crease.y + (h + lean / 2) * Math.sin(b), z: crease.z - (h + lean / 2) * Math.cos(b) }
  const zb = crease.z - (lean + h) * Math.cos(b)
  return { w, lean, d, front, size: { w, d: deep, h: crease.y + (lean + h) * Math.sin(b) }, frames: { field, screen: sheet } as Record<string, Frame>, crease, inner: w / 2 - BODY.back - BODY.plate, wallBack: zb + BODY.back, wallFront: zf - BODY.back, rear: zb + BODY.back + BODY.wall, near: zf - BODY.back - BODY.wall }
}
/** Height of the plane `deep` under a sheet, straight above z. */
export const under = (f: Frame, deep: number, z: number) => f.y - deep / Math.cos(f.tilt * RAD) + (f.z - z) * Math.tan(f.tilt * RAD)

export function build(choice: Choice) {
  const inside = choice.sound === 'card inside', front = choice.front ?? FRONT[choice.sound], B = body(choice.screen, front), S = SCREENS[choice.screen], { frames, inner: e, rear, wallBack } = B
  const parts: Part[] = [], rooms: Room[] = [], cables: Cable[] = [], holes: Hole[] = [], caps: Cap[] = [], todo: string[] = [], below: { x: [number, number]; z: [number, number] }[] = []
  const shift = (id: string): V => choice.move?.[id] ?? [0, 0, 0]
  const part = (id: string, no: number, at: Part['at'], prims: Prim[], more: Partial<Part> = {}) => parts.push({ id, no, at, group: id, prims, ...more })
  const room = (id: string, group: string, why: string, prims: Prim[], through?: string[], holds?: string[]) => rooms.push({ id, group, prims, why, ...(through ? { through } : {}), ...(holds ? { holds } : {}) })
  const hole = (id: string, no: number, where: Hole['in'], x: number, y: number, shape: Hole['shape'], use: string) => holes.push({ id, no, in: where, at: [x, y], shape, for: use })
  /** `have`: the length that we buy. `extra`: what goes into the plugs or stays as slack for opening the box. */
  const cable = (id: string, no: number, from: string, to: string, ends: string[], r: number, bend: number, corners: V[], have: number, extra = 0, more: Partial<Cable> = {}) => cables.push({ id, no, from, to, ends, r, bend, corners, have, extra, ...route(corners, bend), ...more })

  // ---- the case, as far as the parts need it. Team 04 draws the real one.
  const t = BODY.sheet, top = under(frames.screen!, t, rear), meet = B.crease.y - t, [zF, zR] = [B.near, rear]
  const shell: Part[] = [], wall = (id: string, prims: Prim[], gap?: number) => shell.push({ id, no: 0, at: 'case', group: id, prims, ...(gap ? { gap } : {}) })
  wall('floor', [span(-e, e, BODY.foot, FLOOR, zR, zF)])
  wall('back wall', [span(-e, e, BODY.foot, top, wallBack, rear)])
  wall('front wall', [span(-e, e, BODY.foot, under(frames.field!, t, zF), zF, zF + BODY.wall)])
  const slope = (x: number, z0: number, z1: number, f: Frame): Prim => ({ hull: [x, x + BODY.plate].flatMap((xx) => [z0, z1].flatMap((z): V[] => [[xx, BODY.foot, z], [xx, under(f, t, z), z]])) }) // the sides end under the two sheets
  for (const [name, x] of [['left', -e - BODY.plate], ['right', e]] as const) wall(`${name} side`, [slope(x, zR, B.crease.z, frames.screen!), slope(x, B.crease.z, zF, frames.field!)])
  wall('field sheet', [span(-B.w / 2, B.w / 2, -t, 0, -B.d / 2, B.d / 2, 'field')])
  wall('screen sheet', [span(-B.w / 2, B.w / 2, -t, 0, -B.lean / 2, B.lean / 2, 'screen')])
  const k = BODY.block, tops = (z: number, f: Frame) => Math.min(under(f, t + BODY.under, z), under(f, t + BODY.under, z + k))
  for (const s of [-1, 1]) for (const [name, z, y] of [['front', zF - k, tops(zF - k, frames.field!)], ['middle', B.crease.z - k / 2, meet - BODY.bar.h], ['back', zR, tops(zR, frames.screen!)]] as const)
    wall(`${name} corner block ${s < 0 ? 'left' : 'right'}`, [span(s < 0 ? -e : e - k, s < 0 ? -e + k : e, FLOOR, y, z, z + k)], 1.5)
  { const b = BODY.bar, z = B.crease.z, side = (list: [number, number][]): Prim => ({ hull: [-e, e].flatMap((x) => list.map(([zz, y]): V => [x, y, zz])) })
    wall('bar under the joint', [side([[z + b.front, meet - b.h], [z + b.front, under(frames.field!, t, z + b.front)], [z, meet], [z, meet - b.h]]), side([[z, meet - b.h], [z, meet], [z - b.back, under(frames.screen!, t, z - b.back)], [z - b.back, meet - b.h]])]) }

  // ---- [9] [12] the screen, on two bars behind its four posts
  const glassLeft = -e + 10, gx = glassLeft + S.w / 2, gz = shift('screen')[2], lay = 'screen'
  part('screen', 9, 'screen sheet', [span(gx - S.w / 2, gx + S.w / 2, -S.glass, 0, gz - S.d / 2, gz + S.d / 2, lay),
    ...S.back.map((b) => span(gx + b.at[0] - b.w / 2, gx + b.at[0] + b.w / 2, -b.deep, -S.glass, gz + b.at[1] - b.d / 2, gz + b.at[1] + b.d / 2, lay)),
    ...[-1, 1].flatMap((a) => [-1, 1].map((c): Prim => ({ rod: [2.5, S.posts.deep - S.glass], along: 'y', at: [gx + S.posts.at[0] + (a * POSTS[0]!) / 2, -(S.posts.deep + S.glass) / 2, gz + S.posts.at[1] + (c * POSTS[1]!) / 2], frame: lay })))], { through: ['screen sheet'] })
  const barAt = [gx - S.w / 2 - 4.5, gx + S.w / 2 + 4.5], BAR = { wide: 15, thick: 3, head: 1.7 }
  part('screen bars', 12, 'screen sheet', [-1, 1].flatMap((c) => { const z = gz + S.posts.at[1] + (c * POSTS[1]!) / 2, d = S.posts.deep
    return [span(barAt[0]! - 3.4, barAt[1]! + 3.4, -d - BAR.thick, -d, z - BAR.wide / 2, z + BAR.wide / 2, lay), ...barAt.map((x): Prim => ({ rod: [3.2, d - t], along: 'y', at: [x, -(d + t) / 2, z], frame: lay })),
      ...[...barAt, gx + S.posts.at[0] - POSTS[0]! / 2, gx + S.posts.at[0] + POSTS[0]! / 2].map((x): Prim => ({ rod: [2.9, BAR.head], along: 'y', at: [x, -d - BAR.thick - BAR.head / 2, z], frame: lay }))] }), { through: ['screen sheet', 'screen'] })
  for (const c of [-1, 1]) for (const x of barAt) hole(`bar ${c < 0 ? 'back' : 'front'} ${x === barAt[0] ? 'left' : 'right'}`, 12, 'screen sheet', x, gz + S.posts.at[1] + (c * POSTS[1]!) / 2, { d: 3.2 }, `M3, spacer of ${(S.posts.deep - t).toFixed(1)} between the sheet and the bar`)
  hole('glass', 9, 'screen sheet', gx, gz, { w: S.w + 0.5, h: S.d + 0.5, r: 3.25 }, S.name)

  // ---- [1] [2] [3] [22] the computer: power edge to the back, USB sockets to the left
  const [px, py, pz] = shift('computer'), lift = choice.lift ?? 6, edge = (inside ? 0 : 60) + px, back = rear + (choice.screen === '10' ? 66 : 54) + pz, low = FLOOR + lift + py, up = low + 1.4
  const on = (u0: number, u1: number, v0: number, v1: number, h: number, from = up) => span(edge - u1, edge - u0, from, from + h, back + v0, back + v1) // u: from the end with the microSD card. v: from the edge with the power
  part('computer', 1, 'floor', [on(0, 85, 0, 56, 1.4, low), on(66.7, 88, 2.2, 18.2, 13.5), on(70.5, 88, 22.5, 35.7, 16), on(70.5, 88, 40.4, 53.6, 16), on(6.7, 15.7, -1, 6.5, 3.2), on(22.3, 29.3, -1, 6.5, 3.2), on(35.7, 42.7, -1, 6.5, 3.2), on(46.5, 57.5, 1, 17, 6), on(7, 58, 50, 55, 8.5), on(-2.5, 14, 22, 34, 1.6, low - 1.6), on(7, 58, 50, 55, 2, low - 2)])
  const notch = ([[0.6, 6.6], [36.9, 6.6], [45.7, 18.1], [0.6, 18.1]] as const).flatMap(([u, v]) => [0, 13.7].map((h): V => [edge - u, up + h, back + v])) // the corner that leaves the sockets of the flat cable free
  part('cooler', 2, 'floor', [on(0.6, 64.3, 18.1, 49.2, 13.7), { hull: notch }], { group: 'computer' })
  const posts: [number, number][] = [[3.5, 3.5], [61.5, 3.5], [3.5, 52.5], [61.5, 52.5]]
  part('computer spacers', 22, 'floor', posts.map(([u, v]): Prim => ({ rod: [2.8, lift + py], along: 'y', at: [edge - u, FLOOR + (lift + py) / 2, back + v] })), { group: 'computer', through: ['floor'] })
  posts.forEach(([u, v], i) => hole(`computer ${i + 1}`, 22, 'floor', edge - u, back + v, { d: 2.7 }, `M2.5 x 6 from below into a spacer of ${lift}`))
  room('air above the cooler', 'computer', 'the fan sucks air from above', [on(0.6, 64.3, 18.1, 49.2, 8, up + 13.7)])
  room('pulling out the microSD card', 'computer', 'only with the sheets off, with tweezers', [on(-12, -2.5, 22, 34, 3, low - 2)])
  room('screwdriver for the computer', 'computer', 'straight from above, with the sheets off', posts.map(([u, v]): Prim => ({ rod: [3, 40], along: 'y', at: [edge - u, up + 22, back + v] })), ['screen sheet', 'screen', 'screen bars', 'flat cable'])
  const usb = (row: 'near' | 'far', high: boolean): V => [edge - 88, up + (high ? 12.4 : 4.6), back + (row === 'near' ? 29.1 : 47)] // the middle of one USB socket. near: the pair in the middle of the edge
  const plugs = (id: string, at: V) => room(id, 'computer', 'plug 40 long, and 12 more to pull it out', [span(at[0] - 52, at[0], at[1] - 3.7, at[1] + 3.7, at[2] - 8, at[2] + 8)])

  // ---- [4] [24] the power cable: straight in from the back, held by a clamp
  const powerX = edge - 11.2, powerY = up + 1.6
  room('power plug', 'computer', 'plug and sleeve 24 long, and 7 to pull it out', [span(powerX - 6, powerX + 6, powerY - 3.5, powerY + 3.5, back - 32, back - 1)])
  hole('power cable', 4, 'back wall', powerX, powerY, { w: 14, h: 9, r: 2 }, 'the plug of 12.3 x 7.3 goes through. Round its edges')
  part('power clamp', 24, 'floor', [span(powerX - 4, powerX + 4, powerY - 4, powerY + 4, rear + 6, rear + 16), span(powerX + 4, powerX + 13, FLOOR, powerY - 1, rear + 6, rear + 16), { rod: [4.1, 6], along: 'y', at: [powerX + 9, 17, rear + 11] }], { group: 'power cable', through: ['floor'] })
  hole('power clamp', 24, 'floor', powerX + 9, rear + 11, { d: 4.5 }, `M4 x 16 from below, through a spacer of ${(powerY - 4 - FLOOR).toFixed(1)}, with a nut on top, so the cable runs straight`)
  cable('power cable', 4, 'wall supply', 'computer, power socket', ['computer'], 2, 16, [[powerX, powerY, wallBack - 30], [powerX, powerY, back - 24]], 1200, 0, { free: ['back wall', 'power clamp'] })

  // ---- [5] [25] the test sound card: its front looks out of the back wall
  const [cx, cy, cz] = shift('card'), right = e - 12 + cx, bottom = FLOOR + cy, face = wallBack + cz, X = (a: number) => right - a, CARD = { w: 128, d: 110, foot: 2.4, top: 47.5, knob: 55 } // a: from its left edge, seen from its front
  const wheelRear: V[] = []
  if (inside) {
    part('sound card', 5, 'floor', [span(X(128), X(0), bottom + CARD.foot, bottom + CARD.top, face, face + CARD.d), span(X(120), X(8), bottom, bottom + CARD.foot, face + 8, face + 102), span(X(122), X(4), bottom + 10, bottom + 38, face - 2.8, face),
      ...[34.6, 64, 93.4].map((a): Prim => ({ rod: [9.5, CARD.knob - CARD.top], along: 'y', at: [X(a), bottom + (CARD.knob + CARD.top) / 2, face + 58.5] })), ...[87.5, 102.4].map((a): Prim => ({ rod: [4.7, 4.6], along: 'z', at: [X(a), bottom + 16.9, face + CARD.d + 2.3] }))], { through: ['back wall', 'floor'] })
    hole('front of the sound card', 5, 'back wall', X(64), bottom + (CARD.foot + CARD.top) / 2, { w: 129.5, h: CARD.top - CARD.foot + 1.5, r: 3 }, 'its inputs, its switch for direct listening and its headphone socket stay in reach')
    const s0 = face + 32 + shift('strap')[2], s1 = s0 + 16 // in front of the back feet, behind the knobs of the card
    below.push({ x: [X(130), X(-2)], z: [s0, s1] })
    part('strap', 25, 'floor', [span(X(131.5), X(-3.5), bottom + CARD.top, bottom + CARD.top + 2.5, s0, s1), span(X(131.5), X(128.5), FLOOR, bottom + CARD.top, s0, s1), span(X(-0.5), X(-3.5), FLOOR, bottom + CARD.top, s0, s1)], { group: 'sound card', through: ['floor'] })
    for (const a of [130, -2]) hole(`strap ${a > 0 ? 'left' : 'right'}`, 25, 'floor', X(a), (s0 + s1) / 2, { w: 4, h: 18, r: 2 }, 'a hook and loop strap of 16 goes under the floor and over the card')
    const stop = [28, 114].map((a) => X(a)) // two small angles behind its rear, beside its sockets
    part('stops', 25, 'floor', stop.flatMap((x) => [span(x - 5, x + 5, FLOOR, FLOOR + 14, face + CARD.d + 0.3, face + CARD.d + 2.3), span(x - 5, x + 5, FLOOR, FLOOR + 2, face + CARD.d + 0.3, face + CARD.d + 14)]), { group: 'sound card', through: ['floor'] })
    stop.forEach((x, i) => hole(`stop ${i + 1}`, 25, 'floor', x, face + CARD.d + 9, { d: 3.4 }, 'M3 from below into the angle'))
    const rca = [X(102.4), X(87.5)], b: V = [X(53.8), bottom + 15.4, face + CARD.d], y = bottom + 16.9, end = face + CARD.d + 50
    room('RCA plugs of the sound card', 'sound card', 'plugs 50 long, and 10 to pull them out', rca.map((x): Prim => ({ rod: [6, 60], along: 'z', at: [x, y, face + CARD.d + 30] })))
    room('USB-B plug of the sound card', 'sound card', 'plug 40 long, and 12 to pull it out', [span(b[0] - 6, b[0] + 6, b[1] - 5.5, b[1] + 5.5, b[2], b[2] + 52)])
    wheelRear.push([rca[0]!, y, end], [rca[1]!, y, end], [b[0], b[1], b[2] + 40])
  }

  // ---- [27] the small sound card on the computer, when the test card stands outside
  if (!inside) {
    const y = up + 16
    part('small sound card', 27, 'floor', [on(0, 65, 0, 57, 1.6, y), on(13, 39.5, 0, 13, 12.5, y + 1.6), on(15.5, 23.5, -8.5, 0, 8.5, y + 3), on(28.7, 36.7, -8.5, 0, 8.5, y + 3), on(48.5, 57.5, -2.7, 11, 6, y + 1.6), on(7, 58, 50, 56, 16, up), on(3, 60, 13, 57, 3, y + 1.6)], { group: 'computer' })
    part('tall spacers', 27, 'floor', posts.map(([u, v]): Prim => ({ rod: [2.8, 16], along: 'y', at: [edge - u, up + 8, back + v] })), { group: 'computer' })
    const at = [edge - 19.5, edge - 32.7]
    room('RCA plugs of the small sound card', 'computer', 'plugs 50 long, 9 of them over the socket', at.map((x): Prim => ({ rod: [6, 41], along: 'z', at: [x, y + 7.3, back - 8.5 - 20.5] })))
    wheelRear.push([at[0]!, y + 7.3, back - 49.5], [at[1]!, y + 7.3, back - 49.5])
  }

  // ---- [7] the two RCA sockets for the mixer
  const outs = [-128.5, -98.5], outY = 40 + shift('outputs')[1]
  const CLIFF = [[-9.5, 12], [9.5, -12]] as const // the maker's drawing, seen from outside: one screw at the top left, one at the bottom right. From outside, left is our right
  part('sound sockets', 7, 'back wall', outs.flatMap((x): Prim[] => [span(x - 13, x + 13, outY - 15.5, outY + 15.5, wallBack - 5, wallBack), { rod: [11.9, 28], along: 'z', at: [x, outY, wallBack + 14] }, ...CLIFF.map(([left, up]): Prim => ({ rod: [1.5, 10], along: 'z', at: [x - left, outY + up, wallBack + 1] }))]), { through: ['back wall'] })
  room('RCA plugs of the sound sockets', 'sound sockets', 'plugs 50 long, 9 of them over the socket', outs.map((x): Prim => ({ rod: [6, 41], along: 'z', at: [x, outY, wallBack + 28 + 20.5] })))
  outs.forEach((x, i) => { hole(`sound socket ${i ? 'right' : 'left'}`, 7, 'back wall', x, outY, { d: 24.1 }, 'round socket, 24 wide'); for (const s of [-1, 1]) hole(`screw of the ${i ? 'right' : 'left'} sound socket ${s < 0 ? 'a' : 'b'}`, 7, 'back wall', x + s * 9.5, outY + s * 12, { d: 3.2 }, 'M3 and a nut. Seen from outside: top left and bottom right') })
  if (inside) hole('kept for later: network, or a test screen', 0, 'back wall', edge - 46, 40, { d: 24.1 }, 'cover plate for now. Same hole as the sound sockets')

  // ---- [16] [22] the control board, below the wheel or beside it. The room is the one team 03 asked for: 80 x 50, and 20 high above the spacers
  const [bx, by, bz] = shift('control board'), M = inside ? { x: -95, z: 0, turn: -1 } : { x: 90, z: rear + 44, turn: -1 }, mx = M.x + bx, my = FLOOR + by, mz = M.z + bz, boardW = inside ? 80 : 50, boardD = inside ? 50 : 80
  part('control board', 16, 'floor', [span(mx, mx + boardW, my + 6, my + 26, mz, mz + boardD), ...[4, boardW - 4].flatMap((x) => [4, boardD - 4].map((z): Prim => ({ rod: [2.8, 6], along: 'y', at: [mx + x, my + 3, mz + z] })))], { through: ['floor'] });
  [4, boardW - 4].forEach((x, i) => [4, boardD - 4].forEach((z, j) => hole(`control board ${i * 2 + j + 1}`, 16, 'floor', mx + x, mz + z, { d: 2.7 }, 'M2.5 x 6 from below into a spacer of 6. Places are a guess until the board is drawn')))
  const micro: V = inside ? [mx, my + 17, mz + 25] : [mx + 25, my + 17, mz + boardD]
  room('Micro-USB plug', 'control board', 'plug 25 long and its bend, as team 03 asked', inside ? [span(micro[0] - 40, micro[0], micro[1] - 4, micro[1] + 4, micro[2] - 6, micro[2] + 6)] : [span(micro[0] - 6, micro[0] + 6, micro[1] - 4, micro[1] + 4, micro[2], micro[2] + 40)])

  // ---- [18] the wheel, from the numbers of team 01, after its review
  const wx = -5.37, F = 'field'
  part('wheel', 18, 'field sheet', [{ rod: [95, 19], along: 'y', at: [wx, 0.5, 0], frame: F }, span(wx - 86, wx + 86, -14.7, -4, -86, 86, F), span(wx - 18.5, wx + 18.5, -29.9, -13, -18.5, 18.5, F), span(wx - 75, wx - 49, -22, -13, -17, 17, F), span(wx - 27.1, wx - 18.9, -16.3, -13, -4, 4, F), ...[-76, 76].flatMap((x) => [-76, 76].map((z): Prim => ({ rod: [3.5, 1.7], along: 'y', at: [wx + x, -15.55, z], frame: F })))], { gap: 1.5, through: ['field sheet'] })
  for (const x of [-76, 76]) for (const z of [-76, 76]) hole(`wheel ${z < 0 ? 'back' : 'front'} ${x < 0 ? 'left' : 'right'}`, 18, 'field sheet', wx + x, z, { d: 4.4 }, 'M4, countersunk to 8.4 from above. The wheel module hangs from the sheet')
  hole('wheel', 18, 'field sheet', wx, 0, { d: 192.6 }, 'the wheel, 190 across')
  room('cable of the wheel sensor', 'wheel', '20 straight before its bend', [span(wx - 7, wx + 7, -29.9, -14.7, -38, -18, F)])

  // ---- [19] [20] [21] the controls, at the places of the body study. The two loop sizes stand where the loop knob was
  const col = -B.w / 2 + 32, axis = B.w / 2 - (choice.screen === '10' ? 42 : 41), slider = B.w / 2 - 44.75
  const cap = (id: string, no: number, f: string, x: number, z: number, w: number, d: number, round = false) => caps.push({ id, no, in: f === F ? 'field sheet' : 'screen sheet', at: [x, z], w, d, round })
  const key = (id: string, x: number, z: number, w: number, d: number, f: string, round = false) => {
    cap(id, 19, f, x, z, w, d, round)
    part(id, 19, f === F ? 'field sheet' : 'screen sheet', [round ? { rod: [w / 2 + 1.9, 8.4], along: 'y', at: [x, -4.2, z], frame: f } : span(x - w / 2 - 2.1, x + w / 2 + 2.1, -8.4, 0, z - d / 2 - 2.1, z + d / 2 + 2.1, f), span(x - 7, x + 7, -12, 0, z - 7, z + 7, f), span(x - 8, x + 8, -17, -12, z - 7, z + 7, f)], { group: 'controls', gap: 0.3, through: [f === F ? 'field sheet' : 'screen sheet'] })
  }
  key('key 4 beat', col - 11.5, -85, 17, 17, F); key('key 8 beat', col + 11.5, -85, 17, 17, F); key('key Loop in', col, -48.5, 40, 17, F); key('key Loop out', col, -18.5, 40, 17, F); key('key Cue', col, 27, 40, 40, F, true); key('key Play', col, 80, 40, 40, F, true)
  key('key Jump back', axis - 17.5, 61.47, 22, 17, lay); key('key Jump ahead', axis + 17.5, 61.47, 22, 17, lay)
  part('Browse knob', 20, 'screen sheet', [{ rod: [23, 17], along: 'y', at: [axis, 9, 0], frame: lay }, span(axis - 6.7, axis + 6.7, -16, 0.5, -6.7, 6.7, lay)], { group: 'controls', through: ['screen sheet'] })
  part('tempo slider', 21, 'field sheet', [span(slider - 13, slider + 13, 1, 13, -57.5, 57.5, F), span(slider - 2.5, slider + 2.5, -t, 1, -52, 52, F), span(slider - 8, slider + 8, -12, -t, -64, 64, F), span(slider - 5, slider + 5, -22.5, -12, -62, 62, F)], { group: 'controls', through: ['field sheet'] })

  cap('Browse knob', 20, lay, axis, 0, 46, 46, true); cap('tempo slider: cap and way together', 21, F, slider, 0, 26, 115)

  // ---- [13] [15] the two music sockets, loose sockets of one small hub, level with the metal
  const PORT = { z: -46 + shift('music sockets')[2], a: axis - 17.5, c: axis + 9, long: 34 } // both short leads reach the hub, and the USB-C socket stays clear of the corner block
  part('music sockets', 13, 'back wall', [span(PORT.a - 9, PORT.a + 9, -PORT.long, 0, PORT.z - 5.5, PORT.z + 5.5, lay), span(PORT.c - 7.5, PORT.c + 7.5, -PORT.long + 4, 0, PORT.z - 4.5, PORT.z + 4.5, lay)], { through: ['screen sheet'] })
  // They stand on a bracket on the back wall and only pass the sheet, so the sheet lifts off and the sockets stay.
  const reach = choice.lip ? rear + choice.lip : Math.max(rear + 12, inBox(frames.screen, [0, -11, PORT.z - 13])[2] + 1), high0 = under(frames.screen!, t + 5, reach) // the arm goes on until it holds the clamp, and stays under the slope
  part('socket clamp', 15, 'back wall', [span(axis - 28, axis + 18, -17, -5.6, PORT.z - 13, PORT.z + 13, lay), span(axis - 26, axis + 16, high0 - 27, high0, rear, rear + 4), span(axis - 26, axis + 16, high0 - 9, high0, rear, reach)], { group: 'music sockets', through: ['back wall'], gap: 1.5 })
  hole('USB-A for music', 13, 'screen sheet', PORT.a, PORT.z, { w: 16.8, h: 10, r: 2 }, 'the plastic of the socket ends level with the metal. Measure the real part first')
  hole('USB-C for music', 13, 'screen sheet', PORT.c, PORT.z, { w: 13.8, h: 7.8, r: 3 }, 'as USB-A')
  for (const s of [-1, 1]) hole(`socket clamp ${s < 0 ? 'left' : 'right'}`, 15, 'back wall', axis - 5 + s * 15, high0 - 18, { d: 3.6 }, 'M3 into the bracket of the music sockets. A little wide, so the sockets can be set to the holes in the sheet')
  // The hub itself: flat on the sound card, or on the back wall. The leads of the sockets leave its right end, its own plug leaves the left end.
  const LEAD = 50 // the leads look 60 long on the photo of the shop, 10 more or less. We only count on 50
  const hub: V = inside ? [PORT.a - 35, bottom + CARD.top + 3 + shift('hub')[1], face + 5] : [PORT.a - 34, 23, rear + 0.5], [hubH, hubD] = inside ? [14, 38] : [38, 14]
  part('hub', 13, inside ? 'floor' : 'back wall', [span(hub[0] - 22.5, hub[0] + 22.5, hub[1], hub[1] + hubH, hub[2], hub[2] + hubD)], inside ? { group: 'sound card' } : { through: ['back wall'] })
  const joint: V = inside ? [hub[0] - 22.5 - 39 - 75, 61, rear + 11] : [hub[0] - 22.5 - 25 - 75, 56, rear + 11] // the plug of the hub in the socket of the longer cable, along the back wall
  part('joint in the cable of the hub', 14, 'back wall', [span(joint[0], joint[0] + 75, joint[1] - 5.5, joint[1] + 5.5, joint[2] - 9, joint[2] + 9)], { gap: 1.5 })

  // ---- cables. Corners are on the middle line. Everything on the floor runs behind the wheel, or under the rear edge of its plate
  const lane = -6, from = (at: V, x: number): V => [at[0] - x, at[1], at[2]]
  const u3 = usb('near', false), u2a = usb('far', false), u2b = usb('far', true), J = 'joint in the cable of the hub'
  plugs('USB plug of the hub', u3); if (inside) plugs('USB plug of the sound card', u2a); plugs('USB plug of the control board', u2b)
  if (inside) {
    const [p1, p2, p3] = wheelRear as [V, V, V], o = (i: number): V => [outs[i]!, outY, wallBack + 28 + 41]
    cable('sound 1', 6, 'sound card, RCA', 'sound socket right', ['sound card', 'sound sockets'], 3, 15, [p1, [p1[0], 26, lane], [p1[0] - 40, 20.5, lane], [outs[1]!, 20.5, lane], [outs[1]!, 24, -40], [outs[1]!, outY, -72], o(1)], 500, 25)
    cable('sound 2', 6, 'sound card, RCA', 'sound socket left', ['sound card', 'sound sockets'], 3, 15, [p2, [p2[0], 22, lane], [p2[0] - 40, 11.5, lane], [outs[0]!, 11.5, lane], [outs[0]!, 20, -40], [outs[0]!, outY, -72], o(0)], 500, 25)
    cable('USB of the sound card', 8, 'sound card, USB-B', 'computer, USB 2, lower', ['sound card', 'computer'], 2, 12, [p3, [p3[0], p3[1], -15], [p3[0] - 30, 9.5, -15], [-120, 9.5, -15], [-140, 12, -38], [from(u2a, 53)[0], u2a[1], -62], from(u2a, 53), from(u2a, 40)], 450, 20)
    cable('USB of the control board', 17, 'control board', 'computer, USB 2, upper', ['control board', 'computer'], 2, 12, [micro, from(micro, 40), [micro[0] - 40, micro[1] + 3, -22], [from(u2b, 53)[0], u2b[1], -48], from(u2b, 53), from(u2b, 40)], 500, 20)
  } else {
    todo.push('the two sound cables: between the small sound card and the back wall there is no room for straight RCA plugs and their bend, so they need angled plugs', 'the 5 V of the screen: the small sound card covers the pins of the computer')
    cable('USB of the control board', 17, 'control board', 'computer, USB 2, upper', ['control board', 'computer'], 2, 12, [micro, [micro[0], micro[1], micro[2] + 44], [micro[0] - 40, 21, micro[2] + 48], [from(u2b, 53)[0], 21, micro[2] + 48], [from(u2b, 53)[0], u2b[1], back + 74], from(u2b, 53), from(u2b, 40)], 500, 20)
  }
  cable('USB of the hub', 14, 'computer, USB 3, lower', J, ['computer', J], 2.5, 12, [from(u3, 40), from(u3, 54), [from(u3, 54)[0], 13, joint[2] + 13], [joint[0] - 15, 13, joint[2]], [joint[0] - 15, joint[1], joint[2]], joint], 500, 20)
  cable('lead of the hub', 13, J, 'hub', [J, 'sound card', 'hub'], 2.25, 8, [[joint[0] + 75, joint[1], joint[2]], [hub[0] - 22.5, inside ? hub[1] + 7 : joint[1] - 3, joint[2] + (inside ? 6 : -3)]], LEAD)
  { // the two short leads from the loose sockets to the hub. They may touch each other
    const down = (x: number, deep: number): V => inBox(frames.screen, [x, -deep, PORT.z])
    for (const [name, x, start, k] of [['A', PORT.a, PORT.long, 0], ['C', PORT.c, PORT.long - 4, 1]] as const)
      cable(`lead of the USB-${name} socket`, 13, `USB-${name} for music`, 'hub', ['music sockets', 'sound card', 'hub'], 2.25, k ? 9 : 6, [down(x, start), down(x, start + (k ? 10 : 7)), [hub[0] + 22.5, hub[1] + (inside ? 4.5 : 22 + k * 10), hub[2] + (inside ? 6 + k * 8 : 7)]], LEAD, 0, { free: ['lead of the USB-A socket', 'lead of the USB-C socket'] })
  }

  // ---- [23] the cables of the controls. We make them, so their length follows from the way they go. Places of the plugs on the board are a proposal for team 03
  {
    const f = (x: number, deep: number, z: number): V => inBox(frames.field, [x, -deep, z]), b = (x: number, y: number, z: number): V => [mx + x, my + y, mz + z], own = ['controls', 'control board'], R = mx + boardW
    const mine = (id: string, what: string, r: number, corners: V[], sheet: 'field sheet' | 'screen sheet' = 'field sheet', ends = own) => cable(id, 23, what, 'control board', ends, r, 6, corners, 0, 30, { on: { sheet, end: 'first' }, made: true, free: MINE })
    const MINE = ['keys, front', 'keys, back', 'lights', 'tempo', 'wheel angle', 'wheel touch', 'Browse and Jump']
    const keysA: V[] = [f(col + 8, 20, 80), f(col + 8, 21, 27)], keysB: V[] = [f(col + 8, 20, -85), f(col + 8, 20, -48)], tempo = f(slider - 4, 23.5, -40), angle = f(wx, 22, -38), touch = f(wx - 60, 19, -17), browse = inBox(frames.screen, [axis, -17, 8])
    if (inside) {
      mine('keys, front', 'Play, Cue', 2.5, [...keysA, b(8, 13, 64), b(8, 13, 50)]); mine('lights', 'Play, Cue', 1.5, [f(col + 13, 20, 80), f(col + 13, 21, 30), b(18, 13, 66), b(18, 13, 50)])
      mine('keys, back', 'Loop in, Loop out, 4 beat, 8 beat', 2.5, [...keysB, f(col + 8, 20, -20), b(3, 15, 58), b(12, 15, 50)])
      mine('tempo', 'tempo slider', 2, [tempo, [tempo[0] - 14, 13, mz + 42], b(boardW, 9, 42)]); mine('wheel angle', 'wheel, sensor board', 2.5, [angle, [angle[0], my + 14, mz + 10], b(boardW, 11, 10)], 'field sheet', ['wheel', 'control board'])
      mine('wheel touch', 'wheel, touch board', 1.5, [touch, b(38, 14, 50)], 'field sheet', ['wheel', 'control board'])
      mine('Browse and Jump', 'Browse knob, Jump back, Jump ahead', 2.5, [browse, [axis, front + 17, -86], [axis, front + 13, -62], [axis, 13, -52], [axis, 13, -30], [axis - 20, 13, mz + 26], b(boardW, 9, 26)], 'screen sheet')
    } else {
      const far = (y: number, z: number): V[] => [[R - boardW - 12, y, z], b(0, y - my, z - mz - 0)], front1 = mz + boardD
      mine('keys, front', 'Play, Cue', 2.5, [...keysA, [col + 20, 12, 20], [col + 34, 11, 2], [mx - 12, 11, 2], [mx - 10, 14, front1 - 18], b(0, 9, boardD - 18)]); mine('keys, back', 'Loop in, Loop out, 4 beat, 8 beat', 2.5, [...keysB, [col + 24, 12, 8], [mx - 14, 11, 8], [mx - 11, 15, front1 - 24], b(0, 10, boardD - 24)])
      mine('lights', 'Play, Cue', 1.5, [f(col + 13, 20, 80), f(col + 13, 21, 30), [col + 26, 12, 14], [mx - 16, 11, 14], [mx - 13, 15, front1 - 30], b(0, 10, boardD - 30)])
      mine('tempo', 'tempo slider', 2, [tempo, [tempo[0] - 6, 14, 6], b(40, 10, boardD + 14), b(40, 10, boardD)]); mine('wheel angle', 'wheel, sensor board', 2.5, [angle, [angle[0] + 10, 11, 16], [mx - 16, 11, 16], ...far(14, front1 - 40)], 'field sheet', ['wheel', 'control board'])
      mine('wheel touch', 'wheel, touch board', 1.5, [touch, [touch[0] + 16, 11, 22], [mx - 16, 11, 20], ...far(14, front1 - 48)], 'field sheet', ['wheel', 'control board'])
      mine('Browse and Jump', 'Browse knob, Jump back, Jump ahead', 2.5, [browse, [axis + 6, 40, front1 - 30], b(30, 25, boardD - 30)], 'screen sheet')
    }
  }
  if (inside) {
    const field = B.frames.field!.z // the middle of the wheel
    room('spare 1, under the wheel, right', 'spare', 'on the floor. The sound cables are rolled up, the cables of the slider and the wheel lie loose: they must come up with the sheet', [span(16, 82, 8, 26, mz + 52.6, field + 76)], [], ['sound 1', 'sound 2', 'tempo', 'wheel angle'])
    room('spare 2, under the keys', 'spare', 'lies loose on the floor. Never tie the cables of the controls: they must come up with the sheet', [span(-B.inner + 2, -B.inner + 52, 8, 26, field - 14, field + 86)], [], ['USB of the control board', 'keys, front', 'keys, back', 'lights'])
    room('spare 3, under the wheel, left', 'spare', 'lies loose on the floor. Never tie it: it must come up with the sheet', [span(-86, -28, 8, 22, field + 24, field + 76)], [], ['wheel touch'])
    room('spare 4, in front of the computer', 'spare', 'rolled up on the floor', [span(edge - 80, edge - 10, 8, 24, back + 60, -19)], [], ['USB of the sound card', '5 V for the screen'])
    room('spare 5, behind the computer', 'spare', 'rolled up below the joint of the hub cable, against the back wall', [span(edge - 84, edge - 24, 20, 50, rear + 3, back - 9)], [], ['USB of the hub'])
    room('the two sockets of the hub that stay empty', 'spare', 'folded back over the hub and taped', [span(hub[0] - 22, hub[0] + 22, hub[1] + hubH + 0.5, hub[1] + hubH + 14, hub[2] + 0.5, hub[2] + 27)])
  }
  const flat = SCREENS[choice.screen].plug, socket = inBox(frames.screen, [gx + flat.at[0], -flat.deep, gz + flat.at[1]]), dsi: V = [edge - 55, up + 4, back + 9]
  const turnLeft = true // read for the 9 inch. For the others we don't know the side, so we count the long way round
  part('flat cable', 10, 'floor', [], { group: 'computer', gap: 0.5, through: ['screen'] }) // it ends in both
  const high = socket[1] - 12, band = (a: V, b: V): Prim => { const n = Math.abs(a[0] - b[0]) > Math.abs(a[1] - b[1]) ? [0, 0.4, 0] : [0.4, 0, 0]; return { hull: [a, b].flatMap((p) => [-1, 1].flatMap((s) => [-1, 1].map((c): V => [p[0] + s * n[0]!, p[1] + s * n[1]!, p[2] + c * 8]))) } }
  const way: V[] = [dsi, [dsi[0], high, dsi[2]], [socket[0] - (turnLeft ? 16 : -16), high, socket[2]], [socket[0] - (turnLeft ? 16 : -16), socket[1] - 2, socket[2]], [socket[0], socket[1] - 2, socket[2]]]
  parts.at(-1)!.prims = way.slice(1).map((p, i) => band(way[i]!, p))
  if (inside) { const x = Math.min(dsi[0], way[2]![0]) + 3; room('spare 6, the flat cable', 'spare', 'folded in layers of 45, held by a clip that opens by hand. Never sharp. Open the clip before you turn the screen sheet up', [span(x - 50, x, high - 11, high + 1, dsi[2] - 18, dsi[2])], ['flat cable'], ['flat cable']) }
  const flatLength = way.slice(1).reduce((l, p, i) => l + Math.hypot(p[0] - way[i]![0], p[1] - way[i]![1], p[2] - way[i]![2]), 0) + 10 // 5 in each plug
  // It leaves the pins, runs below the front bar, comes up between the two bars, and for the 7 and 10 inch goes on to its socket between the front bar and the back of the screen.
  const pins: V = [edge - 11, up + 8.5, back + 53.8], px5 = gx + S.power.at[0], mid = gz + (Math.abs(S.power.at[1] - S.posts.at[1]) < 12 ? S.power.at[1] : S.posts.at[1]), run = inBox(frames.screen, [0, -S.posts.deep - BAR.thick - BAR.head, gz + S.posts.at[1] + POSTS[1]! / 2 + BAR.wide / 2])[1] - 4
  const deep5 = S.back[0]!.deep + 2.4, down5 = (frames.screen!.y - mid * Math.sin(BODY.screenTilt * RAD) - run) / Math.cos(BODY.screenTilt * RAD)
  const px4 = px5 - (S.power.from === 'left' ? 16 : 0) // the socket of the 9 inch opens to the left, as on the maker's photo. For the other two we don't know
  const lead: V[] = [[pins[0], pins[1] + 14, pins[2]], [pins[0], run, pins[2]], inBox(frames.screen, [px4, -down5, mid]), inBox(frames.screen, [px4, -deep5, mid]), ...(mid === gz + S.power.at[1] && px4 === px5 ? [] : [inBox(frames.screen, [px5, -deep5, gz + S.power.at[1]])])]
  if (inside) cable('5 V for the screen', 11, 'computer, pins 2 and 6', 'screen', ['computer', 'screen'], 1.5, 5, lead, S.power.lead + (S.power.lead ? 100 : 200), 34, { on: { sheet: 'screen sheet', end: 'last' } })
  // Our own cables: cut them so long that their sheet can come up before anything is unplugged.
  for (const c of cables) if (c.made) { const e = c.on!, a = c.points[0]!, z = c.points.at(-1)!, up = lifted(B, e.sheet, a, e.sheet === 'field sheet' ? LIFT.field : LIFT.screen); c.have = Math.ceil(Math.max(c.length + c.extra, len(sub(up, z)) + c.extra) / 10) * 10 }
  return { choice, front, B, S, parts, shell, rooms, cables, holes, caps, todo, underFloor: below, flat: { line: way, length: flatLength, have: choice.lead ?? S.lead, dsi, socket }, places: { usb: { hub: u3, card: u2a, board: u2b }, outs, outY, powerX, powerY, axis, gx, edge, back, up, hub, port: PORT, micro, card: { right, face, bottom, ...CARD }, slider, col, wx, wheelRear } }
}
export type Box = ReturnType<typeof build>
/** How the box opens: the field sheet comes up straight by so many mm, then the screen sheet turns by so many degrees around its back edge. */
export const LIFT = { field: 120, screen: 50 }
/** Where a point of a sheet goes when the sheet is lifted: by mm for the field sheet, by degrees for the screen sheet. */
export function lifted(B: Box['B'] | ReturnType<typeof body>, sheet: 'field sheet' | 'screen sheet', p: V, by: number): V {
  if (sheet === 'field sheet') return [p[0], p[1] + by, p[2]]
  const h = inBox(B.frames.screen, [0, -BODY.sheet, -B.lean / 2]), a = by * RAD, y = p[1] - h[1], z = p[2] - h[2]
  return [p[0], h[1] + y * Math.cos(a) + z * Math.sin(a), h[2] + z * Math.cos(a) - y * Math.sin(a)]
}
/** Height of the front edge that we propose. The check looks for the lowest one that still works. */
export const FRONT: Record<Sound, number> = { 'card inside': 45, 'card outside': 34 }
