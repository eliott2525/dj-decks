// Size of the models, and a search for broken numbers.   bun scripts/stats.js [design]
import { load } from './bundle.js'
for (const d of await load(process.argv.slice(2))) {
  const t = performance.now(), { boxes, faces } = d.build()
  let tris = 0, meshes = 0, bad = 0
  for (const b of boxes) b.group?.traverse((o) => { if (!o.isMesh) return; meshes++; tris += o.geometry.index.count / 3; for (const v of o.geometry.attributes.position.array) if (!Number.isFinite(v)) bad++; for (const v of o.geometry.attributes.normal.array) if (!Number.isFinite(v)) bad++ })
  console.log(d.id, 'triangles', tris, 'meshes', meshes, 'controls', faces.reduce((n, f) => n + f.fit.length, 0), 'bad numbers', bad, `${Math.round(performance.now() - t)} ms`)
}
