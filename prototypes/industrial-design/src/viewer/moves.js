// Two calm movements of a whole model: its sheets come off, and one size grows into another.
// Nothing here knows a design. It works with the names that src/designs/body.js gives to its parts.
import { Box3, Group, Matrix4, Vector3 } from 'three'

const clamp = (t) => Math.max(0, Math.min(1, t)), mix = (a, b, k) => a + (b - a) * k
const soft = (t) => t * t * (3 - 2 * t)
/** Free space on the table between a box and the sheet in front of it. */
const APART = 26
/** How far the screen sheet turns, in degrees from flat. A little past upright, so it shows its back to you. */
const UP = -106

/** The box around the meshes of a part, seen from that part. */
export function within(part) {
  part.updateWorldMatrix(true, true)
  const all = new Box3(), back = new Matrix4().copy(part.matrixWorld).invert(), one = new Box3(), m = new Matrix4()
  part.traverse((o) => { if (!o.isMesh || o.userData.proxy) return; o.geometry.boundingBox ?? o.geometry.computeBoundingBox(); all.union(one.copy(o.geometry.boundingBox).applyMatrix4(m.multiplyMatrices(back, o.matrixWorld))) })
  return all
}

// ---- the sheets

/** The sheets of a box, with where they lie and where they go. The rest of the box comes together in one group. */
export function arrange(box) {
  const rest = new Group(), lids = []; rest.name = 'rest'
  for (const part of [...box.children]) if (!part.name.startsWith('lid-')) rest.add(part)
  const body = within(rest), strip = rest.getObjectByName('bar')?.children.filter((o) => o.userData.role === 'gap') ?? [] // the black strip in the joint
  for (const lid of box.children) {
    const face = lid.children.find((o) => o.userData.plan), size = within(lid), depth = face.userData.plan[3] - 4, at = lid.position, turn = lid.rotation.x
    const field = lid.name === 'lid-field', half = depth / 2
    lids.push({ lid, face, field, size, strip, hidden: [...lid.children.filter((o) => o.name === 'under'), ...rest.children.filter((o) => o.name === 'inside')], home: { y: at.y, z: at.z, turn }, half,
      away: field ? { y: 0.4 - size.min.y, z: Math.max(body.max.z, at.z + half) + APART + half } : null,
      edge: field ? null : { y: at.y + Math.sin(turn) * half, z: at.z - Math.cos(turn) * half } }) // the back edge, where the screen sheet turns
  }
  box.add(rest)
  return lids
}
/** `t` from 0, closed, to 1, open. */
export function place({ lid, field, home, away, edge, half }, t) {
  if (field) {
    const k = soft(clamp(t / 0.85))
    lid.position.set(0, mix(home.y, away.y, k) + 34 * Math.sin(Math.PI * k), mix(home.z, away.z, k)); lid.rotation.x = home.turn * (1 - k)
  } else {
    const turn = mix(home.turn, (UP * Math.PI) / 180, soft(clamp((t - 0.12) / 0.88)))
    lid.position.set(0, edge.y - Math.sin(turn) * half, edge.z + Math.cos(turn) * half); lid.rotation.x = turn
  }
}

// ---- growing
// A joint is something that has the same name in every size: { key, list of objects, size in mm or null, slide: does its place change too }.

export function joints({ root, bounds }) {
  const out = []
  for (const box of root.children) {
    const id = box.name, s = bounds.get(id).getSize(new Vector3())
    out.push({ key: id, list: [box], slide: true })
    for (const part of box.children) {
      const face = part.children.find((o) => o.userData.plan)
      if (!face) { out.push({ key: `${id}/${part.name}`, list: [part], size: s }); continue }
      const [, , w, d] = face.userData.plan, key = `${id}/${part.name}`, metal = new Vector3(w, 1, d)
      out.push({ key, list: [part], slide: true }, { key: `${key}/metal`, list: [...face.children.filter((o) => !o.userData.control), ...part.children.filter((o) => o !== face)], size: metal })
      for (const o of face.children) if (o.userData.control) { const c = o.userData.control; out.push({ key: `${id}/${c.id}`, list: [o], slide: true, size: c.type === 'spin' ? new Vector3(c.r, 1, c.r) : null }) }
    }
  }
  return out
}
/** Where everything is now, also in the middle of a change. */
export function capture(list, change) {
  const undo = change && bend(list, change), out = new Map()
  for (const { key, list: [o], size } of list) out.set(key, { at: o.position.clone(), turn: o.rotation.x, size: size && size.clone().multiply(o.scale) })
  undo?.()
  return out
}
/** Moves the parts of the new size back towards the old one, for one picture. Returns the way back. */
export function bend(list, { from, k }) {
  const undo = []
  for (const { key, list: objects, size, slide } of list) {
    const old = from.get(key)
    if (!old) continue
    for (const o of objects) {
      const at = o.position.clone(), scale = o.scale.clone(), turn = o.rotation.x
      undo.push(() => { o.position.copy(at); o.scale.copy(scale); if (slide) o.rotation.x = turn })
      if (slide) { o.position.lerpVectors(old.at, at, k); if (!size) o.rotation.x = mix(old.turn, turn, k) }
      if (size && old.size) o.scale.multiply(old.size.clone().divide(size).divide(scale).lerp(new Vector3(1, 1, 1), k))
    }
  }
  return () => undo.forEach((f) => f())
}
