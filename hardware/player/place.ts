// Gives the CAD model the exact places of hardware/inside/model.ts, for any choice. So no number is written down twice.
//   bun hardware/player/place.ts '{"screen":"9","sound":"card inside","front":45}'
import { check } from '../inside/check.ts'
import { BODY, build, FLOOR, LIFT, type Choice } from '../inside/model.ts'

const choice = JSON.parse(process.argv[2] ?? '{}') as Partial<Choice>
const box = build({ screen: '9', sound: 'card inside', ...choice }), B = box.B
console.log(JSON.stringify({
  choice: { ...box.choice, front: box.front }, BODY, FLOOR, LIFT,
  body: { w: B.w, lean: B.lean, d: B.d, size: B.size, frames: B.frames, crease: B.crease, inner: B.inner, wallBack: B.wallBack, wallFront: B.wallFront, rear: B.rear, near: B.near },
  parts: box.parts, rooms: box.rooms, holes: box.holes, caps: box.caps, notWorkedOut: box.todo,
  cables: box.cables.map((c) => ({ id: c.id, no: c.no, from: c.from, to: c.to, ends: c.ends, r: c.r, points: c.points, have: c.have, made: !!c.made })),
  screen: { name: box.S.name, w: box.S.w, d: box.S.d, posts: box.S.posts }, wheelAt: box.places.wx, slider: box.places.slider, column: box.places.col, browse: box.places.axis, glassAt: box.places.gx,
  insideFits: check(box).wrong, // what the check of hardware/inside says about this choice
}))
