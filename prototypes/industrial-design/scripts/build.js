// Builds the page into dist/: plain files, no server needed.   bun scripts/build.js [plate kit disc]
import { copyFileSync, existsSync, mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { Box3, Vector3 } from 'three'
import * as words from '../src/page/words.js'
import { FONTS } from '../src/kit/fonts.js'
import { facts, html } from '../src/page/template.js'
import { bundle, load } from './bundle.js'

const here = new URL('..', import.meta.url).pathname, out = join(here, 'dist'), only = process.argv.slice(2)
rmSync(out, { recursive: true, force: true })
for (const d of ['fonts', 'stills']) mkdirSync(join(out, d), { recursive: true })

const designs = await load(only)
for (const d of designs) {
  const { boxes, faces } = d.build(), size = {}
  let lo = Infinity, hi = -Infinity
  for (const b of boxes) {
    const box = new Box3().setFromObject(b.group ?? boxes.find((x) => x.id === b.copyOf).group), s = box.getSize(new Vector3())
    size[b.id] = { w: Math.round(s.x), d: Math.round(s.z), h: Math.round(s.y) }
    lo = Math.min(lo, b.x + box.min.x); hi = Math.max(hi, b.x + box.max.x)
  }
  size.all = hi - lo
  d.facts = facts(d, size, faces.flatMap((f) => f.fit).find((f) => f.id === 'wheel').r, boxes[0].group.getObjectByName('screen').userData.control)
}

// Fonts: Hanken Grotesk for the page, and the font of each direction for its screens.
const used = Object.values(FONTS).filter((f) => f.css === 'Hanken Grotesk' || designs.some((d) => d.screen.font === f.css))
for (const f of used) copyFileSync(join(here, 'node_modules/@fontsource', `${f.file}.woff2`), join(out, 'fonts', `${f.file.split('/').pop()}.woff2`))
const fonts = used.map((f) => `@font-face{font-family:"${f.css}";font-weight:${f.weight};font-display:swap;src:url("fonts/${f.file.split('/').pop()}.woff2") format("woff2")}`).join('')

// Still pictures are not in git. They come from the render script and lie in renders/.
const renders = join(here, 'renders'), stills = {}
if (existsSync(renders)) for (const file of readdirSync(renders)) {
  const [, id, view] = file.match(/^(\w+)-(\w+)\.webp$/) ?? []
  if (id && designs.some((d) => d.id === id)) { copyFileSync(join(renders, file), join(out, 'stills', file)); (stills[id] ??= []).push(view) }
}
writeFileSync(join(out, 'index.html'), html({ designs, words, stills, fonts }))
copyFileSync(join(here, 'src/page/page.css'), join(out, 'page.css'))
await bundle(join(here, 'src/page/page.js'), join(out, 'page.js'), { only: designs.map((d) => d.id) })
console.log('Built', designs.map((d) => d.name).join(', '), 'with', Object.values(stills).flat().length, 'stills into dist/')
