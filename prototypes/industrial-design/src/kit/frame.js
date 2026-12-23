// Finds the camera for a view. The viewer and the still renderer share it, so they show the same picture.
import { Vector3 } from 'three'

/** Views that always show a whole box, or all of them, whatever the shape of the window. */
export const FIT = { setup: 'all', top: 'all', back: 'all', player: 'A', mixer: 'M' }
const rad = Math.PI / 180
/** The direction from the target to the camera. `turn` and `tilt` in degrees. */
export const towards = (turn, tilt) => new Vector3(Math.sin(turn * rad) * Math.cos(tilt * rad), Math.sin(tilt * rad), Math.cos(turn * rad) * Math.cos(tilt * rad))

/** The nearest place from which a Box3 is in the picture. `top` and `bottom` are the free margins, as a part of the height. Returns [target, distance]. */
export function around(box, { turn, tilt, fov, aspect, top = 0.02, bottom = 0.03, side = 0.025 }) {
  const half = Math.tan((fov * rad) / 2), back = towards(turn, tilt), right = new Vector3(Math.cos(turn * rad), 0, -Math.sin(turn * rad)), up = new Vector3().crossVectors(back, right)
  const corners = [], target = box.getCenter(new Vector3()), X = 1 - 2 * side, high = 1 - 2 * top, low = -1 + 2 * bottom
  for (const x of [box.min.x, box.max.x]) for (const y of [box.min.y, box.max.y]) for (const z of [box.min.z, box.max.z]) corners.push(new Vector3(x, y, z))
  const spread = (d) => {
    let l = 9, r = -9, t = -9, b = 9
    for (const c of corners) { const v = c.clone().sub(target), z = d - v.dot(back), x = v.dot(right) / (z * half * aspect), y = v.dot(up) / (z * half); l = Math.min(l, x); r = Math.max(r, x); t = Math.max(t, y); b = Math.min(b, y) }
    return { l, r, t, b }
  }
  let far = 9000
  for (let round = 0; round < 4; round++) {
    let near = 100; far = 9000
    for (let i = 0; i < 26; i++) { const mid = (near + far) / 2, s = spread(mid); if (s.l > 0.98 || s.r - s.l > 2 * X || s.t - s.b > high - low || s.t > 3) near = mid; else far = mid }
    const s = spread(far) // Slide the target until the boxes sit in the middle of the free area.
    target.addScaledVector(right, ((s.l + s.r) / 2) * far * half * aspect).addScaledVector(up, ((s.t + s.b) / 2 - (high + low) / 2) * far * half)
  }
  return [target, far]
}
