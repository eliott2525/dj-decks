// Two things everybody knows, to show how large the boxes are: a bank card and a hand.
// Both lie on the table: y = 0 is the table, the middle is at 0, and the fingers point away from you (minus z). All in mm.
import { Group } from 'three'
import { mesh } from './face.js'
import { move, rect } from './shape.js'
import { slab } from './solid.js'

/** A card as in ISO/IEC 7810, size ID-1: a bank card, without anything printed on it. */
export const CARD = { w: 85.6, d: 53.98, h: 0.76, r: 3.18 }
/** A hand of a middle size: in SIZES.md, hands go from 159 to 210 long and from 69 to 96 wide without the thumb. */
export const HAND = { length: 185, width: 84, board: 3 }

const lying = (role, options, y) => mesh(role, slab(options).translate(0, y, 0))

export function card() {
  const g = new Group(); g.name = 'card'
  g.add(lying('card', { outline: rect(CARD.w, CARD.d, CARD.r), h: CARD.h, edge: 0.15, foot: 0.1 }, CARD.h))
  // The chip: a small plate with the cuts between its contacts. It lies where the standard puts it, left of the middle.
  const X = -CARD.w / 2 + 16.4, Z = -3.4, cut = (w, d, x, z) => move(rect(w, d, 0.1), x + X, z + Z)
  g.add(lying('chip', { outline: move(rect(12.4, 11, 2), X, Z), holes: [cut(3.6, 0.35, -4, -1.9), cut(3.6, 0.35, -4, 1.9), cut(3.6, 0.35, 4, -1.9), cut(3.6, 0.35, 4, 1.9), cut(0.35, 8, -1.9, 0), cut(0.35, 8, 1.9, 0)], h: 0.2, edge: 0.05, foot: 0, holeEdge: 0.03 }, CARD.h + 0.06))
  return g
}

/** One finger, seen from above: up along one side, around the tip and down the other side. `angle` in degrees, to the right. `half` is half its width. */
function finger(x, z, angle, length, half, from = 0.1) {
  const a = (angle * Math.PI) / 180, put = (side, along) => [x + Math.cos(a) * side + Math.sin(a) * along, z + Math.sin(a) * side - Math.cos(a) * along]
  const tip = half * 0.8, body = [[from, 0.1], [0.44, 0.3], [0.6, -0.35], [0.73, -0.45], [0.84, -1]].map(([t, wider]) => [half + wider, length * t]) // A little wider at the joints.
  const end = [62, 38, 14].map((d) => (d * Math.PI) / 180).map((d) => [Math.sin(d) * tip * 1.06, length - tip + Math.cos(d) * tip])
  const side = [...body, ...end]
  return [...side.map(([s, l]) => put(-s, l)), put(0, length), ...side.reverse().map(([s, l]) => put(s, l))]
}

/** A smooth closed line through points. */
function smooth(points, steps = 6) {
  const n = points.length, out = []
  for (let i = 0; i < n; i++) {
    const [a, b, c, d] = [-1, 0, 1, 2].map((k) => points[(i + k + n) % n]), gap = (p, q) => Math.max(1e-3, Math.hypot(p[0] - q[0], p[1] - q[1]) ** 0.5), t1 = gap(a, b), t2 = t1 + gap(b, c), t3 = t2 + gap(c, d)
    for (let k = 0; k < steps; k++) {
      const t = t1 + ((t2 - t1) * k) / steps, mix = (p, q, u, v) => [0, 1].map((j) => (p[j] * (v - t) + q[j] * (t - u)) / (v - u))
      const A = mix(a, b, 0, t1), B = mix(b, c, t1, t2), D = mix(c, d, t2, t3)
      out.push(mix(mix(A, B, 0, t2), mix(B, D, t1, t3), t1, t2))
    }
  }
  return out
}

/** The outline of a right hand that lies flat with its back up, so the thumb is on the left. */
export function handOutline(length = HAND.length) {
  const line = smooth([
    [-28.6, 91.4], [-29.4, 86], [-31, 74], [-35.6, 62], [-44, 50.6], [-53.4, 41.4], // from the wrist along the ball of the thumb
    ...finger(-44, 40, -33, 59, 10.3, 0.32),
    [-41.9, 16.8], [-40.3, 11.6], [-39.6, 4], // the skin between thumb and index finger
    ...finger(-29.4, -9, -8.5, 71, 9.2, 0.16), [-19.6, -14.6], [-17.6, -14.8],
    ...finger(-7.8, -13, -1.5, 79.6, 9.4, 0.13), [1.6, -16.2], [3.8, -16],
    ...finger(12.8, -12, 6, 74, 8.9, 0.14), [22, -9.6], [24.2, -8.2],
    ...finger(31.4, -1, 15.5, 57.5, 7.8, 0.2),
    [42.6, 6], [44, 22], [42.6, 42], [38.4, 62], [34, 79], [32.6, 87], [31.4, 91.4], [27, 92.5], [1, 92.5], [-24.6, 92.5],
  ])
  const k = length / HAND.length
  return line.map(([x, z]) => [x * k, z * k])
}
export function hand({ length = HAND.length } = {}) {
  const g = new Group(); g.name = 'hand'
  g.add(lying('hand', { outline: handOutline(length), h: HAND.board, edge: 1.1, foot: 0.4 }, HAND.board))
  return g
}
