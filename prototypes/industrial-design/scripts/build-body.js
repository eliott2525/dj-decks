// Builds the page of the second round into dist-body/: plain files, no server needed.   bun scripts/build-body.js
//   --cost=<file>   another cost table than src/body-page/cost.json, to try the page
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { above, club, scale, side } from '../src/body-page/drawing.js'
import { html } from '../src/body-page/template.js'
import { WHEELS, FIRST } from '../src/body-page/wheels.js'
import { FONTS } from '../src/kit/fonts.js'
import { HAND } from '../src/kit/beside.js'
import { PRESSABLE } from '../src/kit/strip.js'
import { SIZES } from '../src/sizes.js'
import { bundle, load } from './bundle.js'

const here = new URL('..', import.meta.url).pathname, out = join(here, 'dist-body')
rmSync(out, { recursive: true, force: true })
for (const d of ['fonts', 'stills']) mkdirSync(join(out, d), { recursive: true })

// ---- the numbers, all read from the models
const half = (f) => (f.shape === 'round' ? [0, 0, f.r] : [f.w / 2, f.d / 2, 0])
/** Free space between two controls, from edge to edge. */
const gap = (a, b) => { const [aw, ad, ar] = half(a), [bw, bd, br] = half(b); return Math.hypot(Math.max(0, Math.abs(a.x - b.x) - aw - bw), Math.max(0, Math.abs(a.z - b.z) - ad - bd)) - ar - br }
const CONTROL = ['key', 'knob', 'slider', 'wheel'], MOST = ['loop-in', 'loop-out', 'cue', 'play']
function read(design) {
  const { faces } = design.build(), all = faces.map((f) => f.fit.filter((c) => CONTROL.includes(c.kind) && !c.hidden)), count = (id) => faces.reduce((sum, f, i) => sum + (f.id.startsWith(id) ? all[i].length : 0), 0)
  const least = (ok) => { let g = Infinity; for (const list of all) list.forEach((a, i) => list.slice(i + 1).forEach((b) => { if (ok(a) && ok(b)) g = Math.min(g, gap(a, b)) })); return +g.toFixed(g < 10 ? 1 : 0) }
  const glass = faces.flatMap((f) => f.parts).find((x) => x.name === 'screen').userData.control
  return { player: count('player'), mixer: count('mixer'), keys: least((c) => c.kind === 'key'), knobs: least((c) => c.kind === 'knob'), most: least((c) => MOST.includes(c.id)), inch: Math.round(Math.hypot(glass.aw, glass.ah) / 25.4) }
}
const metal = (design) => { const f = design.build().faces.filter((x) => x.id.startsWith('player')); return Math.max(...f.map((x) => x.h)) }
const [plate] = await load(['plate']), designs = Object.fromEntries((await load(WHEELS.map((w) => `body${w}`))).map((d) => [d.wheel, d])), box = SIZES.wheel.cdj3000Box
const n = { hand: HAND.length, club: { w: box.width, d: box.depth, wheel: SIZES.wheel.cdj3000 } }
for (const w of WHEELS) n[w] = { w: Math.round(designs[w].params.w), d: Math.round(designs[w].params.size.d), need: Math.ceil(designs[w].params.need), disc: Math.round(designs[w].params.disc) }
n.was = { ...read(plate), thick: metal(plate), size: `${plate.params.player.w} × ${plate.params.depth}` }
n.glass = PRESSABLE
n.now = { ...read(designs[FIRST]), thick: metal(designs[FIRST]), size: `${n[FIRST].w} × ${n[FIRST].d}` }
const drawings = { ...Object.fromEntries(WHEELS.map((w) => [w, above(designs[w])])), club: club(box, SIZES.wheel.cdj3000), scale: scale(), side: side(designs[FIRST]) }

// ---- the files
const used = [FONTS.hanken, FONTS.hankenBold, FONTS.b612, FONTS.b612Bold], file = (f) => `${f.file.split('/').pop()}.woff2`
for (const f of used) copyFileSync(join(here, 'node_modules/@fontsource', `${f.file}.woff2`), join(out, 'fonts', file(f)))
const fonts = used.map((f) => `@font-face{font-family:"${f.css}";font-weight:${f.weight};font-display:swap;src:url("fonts/${file(f)}") format("woff2")}`).join('')
const price = process.argv.find((a) => a.startsWith('--cost='))?.slice(7) ?? join(here, 'src/body-page/cost.json'), cost = existsSync(price) ? JSON.parse(readFileSync(price, 'utf8')) : null
// Still pictures are not in git. They come from the render script and lie in renders/.
const stills = ['setup', 'player', 'controls', 'screen', 'mixer'].filter((v) => existsSync(join(here, 'renders', `body${FIRST}-${v}.webp`)))
for (const v of stills) copyFileSync(join(here, 'renders', `body${FIRST}-${v}.webp`), join(out, 'stills', `body${FIRST}-${v}.webp`))
writeFileSync(join(out, 'index.html'), html({ wheels: WHEELS, first: FIRST, n, drawings, cost, stills, fonts, finishes: designs[FIRST].finishes }))
copyFileSync(join(here, 'src/body-page/page.css'), join(out, 'page.css'))
await bundle(join(here, 'src/body-page/page.js'), join(out, 'page.js'))
console.log('Built dist-body/ with', stills.length, 'stills and', cost ? `the costs from ${price.replace(here, '')}` : 'no costs')
console.log(JSON.stringify(n))
