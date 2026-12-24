// Writes one direction in one finish as plain files for Blender: shapes, materials, lamps, screen pictures and cameras.
//   bun scripts/scene.js <design> <finish> <folder> <view,view,...> [width]x[height]
import { mkdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { createCanvas, GlobalFonts } from '@napi-rs/canvas'
import { Box3, Vector3 } from 'three'
import { FONTS } from '../src/kit/fonts.js'
import { around, FIT, towards } from '../src/kit/frame.js'
import { palette, STUDIO } from '../src/kit/finishes.js'
import { drawRound, drawStandIn, starting } from '../src/kit/standin.js'
import * as strip from '../src/kit/strip.js'
import { load } from './bundle.js'

const [id, finish, folder, views = 'setup', size = '2000x1125'] = process.argv.slice(2), out = resolve(folder), [width, height] = size.split('x').map(Number)
mkdirSync(out, { recursive: true })
for (const f of Object.values(FONTS)) GlobalFonts.registerFromPath(new URL(`../node_modules/@fontsource/${f.file}.woff2`, import.meta.url).pathname, f.css)
const [design] = await load([id]), table = palette(design, finish), { boxes } = design.build(), made = new Map()
const chunks = [], shapes = [], known = new Map(), parts = [], pictures = []
let offset = 0
const put = (array) => { const b = Buffer.from(array.buffer, array.byteOffset, array.byteLength), at = offset; chunks.push(b); offset += b.length; return at }
const shape = (g) => {
  if (!known.has(g.uuid)) {
    known.set(g.uuid, shapes.length)
    shapes.push({ points: g.attributes.position.count, corners: g.index.count, position: put(new Float32Array(g.attributes.position.array)), normal: put(new Float32Array(g.attributes.normal.array)), index: put(new Uint32Array(g.index.array)) })
  }
  return known.get(g.uuid)
}
const bounds = new Map()
for (const b of boxes) {
  const group = b.group ?? made.get(b.copyOf); made.set(b.id, group)
  group.position.x = b.x; group.updateMatrixWorld(true); bounds.set(b.id, new Box3().setFromObject(group))
  // A design with a working screen shows the same start as the viewer: the tempo of its slider, and the lamps that belong to it.
  const player = design.screen.strip && group.getObjectByName('screen') ? strip.starting(b.id) : null
  if (player) {
    const c = group.getObjectByName('tempo')?.userData.control, on = strip.lamps(player)
    if (c) strip.slide(player, c.value, c.along)
    group.traverse((o) => { const k = o.userData.control; if (k && k.id in on) k.on = on[k.id] })
  }
  const lit = [] // Which key owns which lamp.
  group.traverse((o) => { const c = o.userData.control; if (c?.lamp) lit.push({ role: c.lamp, on: c.on, own: o.children.some((x) => x.userData.role === c.lamp) }) })
  group.traverse((o) => {
    if (!o.isMesh) return
    const role = o.userData.role, spec = table[role], c = o.parent?.userData.control
    if (!spec) throw new Error(`No material for ${role}`)
    const part = { role, shape: shape(o.geometry), matrix: o.matrixWorld.toArray() }
    if (spec.glow) part.on = c ? c.on !== false : (lit.find((l) => l.role === role && !l.own)?.on ?? true)
    if (spec.picture) {
      const k = 1920 / Math.max(c.aw, c.ah), canvas = createCanvas(Math.round(c.aw * k), Math.round(c.ah * k)), ctx = canvas.getContext('2d'), file = `screen-${pictures.length}.png`
      if (player) strip.draw(ctx, canvas.width, canvas.height, design.screen, player)
      else c.round ? drawRound(ctx, canvas.width, design.screen, starting(b.id)) : drawStandIn(ctx, canvas.width, canvas.height, design.screen, starting(b.id))
      writeFileSync(join(out, file), canvas.toBuffer('image/png')); pictures.push(file)
      Object.assign(part, { picture: file, across: [c.aw, c.ah] })
    }
    parts.push(part)
  })
}
const cameras = {}
for (const name of views.split(',')) {
  const { at = [0, 0, 0], turn = 0, tilt = 40, width: wide = 1000, fov = 24 } = design.views[name], aspect = width / height
  let target = new Vector3(...at), distance = wide / 2 / (Math.tan((fov * Math.PI) / 360) * aspect)
  if (FIT[name]) { const box = new Box3(); for (const [k, b] of bounds) if (FIT[name] === 'all' || FIT[name] === k) box.union(b); [target, distance] = around(box, { turn, tilt, fov, aspect, top: 0.05, bottom: 0.06, side: 0.04 }) }
  cameras[name] = { target: target.toArray(), from: target.clone().addScaledVector(towards(turn, tilt), distance).toArray(), fov, turn, close: !FIT[name] }
}
writeFileSync(join(out, 'scene.bin'), Buffer.concat(chunks))
writeFileSync(join(out, 'scene.json'), JSON.stringify({ design: id, finish, width, height, shapes, parts, materials: table, studio: STUDIO, cameras }))
console.log(`${id} ${finish}: ${parts.length} parts, ${shapes.length} shapes, ${(offset / 1e6).toFixed(1)} MB, views ${Object.keys(cameras).join(', ')}`)
