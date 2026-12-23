// Preview pictures from the real viewer. Run it once in the shared browser slot and ask for everything you need in that run:
//   attguard run browser -- bun scripts/shoot.js <out folder> <picture> <picture> ... [--size=1400x900]
// A picture is design/view[/finish[/mood]], for example: plate/setup  plate/wheel/graphite/club
// A free camera is design/@turn,tilt,width[,x,y,z] in degrees and mm, for example: plate/@20,35,400,0,30,60
import { mkdirSync, writeFileSync, existsSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { chromium } from 'playwright-core'
import { bundle } from './bundle.js'

const args = process.argv.slice(2), size = args.find((a) => a.startsWith('--size='))?.slice(7) ?? '1400x900', [out, ...wanted] = args.filter((a) => !a.startsWith('--')), [width, height] = size.split('x')
const here = new URL('..', import.meta.url).pathname, work = resolve(out)
mkdirSync(work, { recursive: true })
const only = [...new Set(wanted.map((w) => w.split('/')[0]))], page_ = `shot-${only.join('-')}`
await bundle(join(here, 'src/viewer/shot.js'), join(work, `${page_}.js`), { minify: false, only })
const faces = (await import('../src/kit/fonts.js')).FONTS
const css = Object.values(faces).map((f) => `@font-face{font-family:"${f.css}";font-weight:${f.weight};src:url("file://${here}node_modules/@fontsource/${f.file}.woff2")}`).join('')
const warm = Object.values(faces).map((f) => `<i style="font:${f.weight} 10px '${f.css}'">a</i>`).join('')
writeFileSync(join(work, `${page_}.html`), `<!doctype html><meta charset=utf-8><style>${css}body{margin:0;background:#dcddde}div{width:100vw;height:100vh}canvas{width:100%;height:100%;display:block}i{position:absolute;opacity:0}</style>${warm}<div><canvas></canvas></div><script type=module src=${page_}.js></script>`)
const GPU = { egl: ['--use-gl=angle', '--use-angle=gl-egl'], gl: ['--use-gl=angle', '--use-angle=gl'], vulkan: ['--use-angle=vulkan', '--enable-features=Vulkan'], cpu: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'] }[process.env.GPU ?? 'egl']
const t = performance.now()
const browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--allow-file-access-from-files', '--ignore-gpu-blocklist', ...GPU] })
try {
  const page = await browser.newPage({ viewport: { width: +width, height: +height }, deviceScaleFactor: 1 })
  page.on('console', (m) => ['error', 'warning'].includes(m.type()) && console.log(m.type(), m.text().slice(0, 600)))
  page.on('crash', () => console.log('page crashed'))
  page.on('pageerror', (e) => console.log('page error', e.message))
  await page.goto(`file://${work}/${page_}.html`)
  await page.waitForFunction('window.ready', null, { timeout: 30000 })
  console.log('GPU', await page.evaluate(() => { const g = document.createElement('canvas').getContext('webgl2'); const e = g.getExtension('WEBGL_debug_renderer_info'); return g.getParameter(e ? e.UNMASKED_RENDERER_WEBGL : g.RENDERER) }))
  for (const [i, w] of wanted.entries()) {
    const [design, view, finish, mood = 'day'] = w.split('/'), [turn, tilt, wide, x = 0, y = 30, z = 0] = view.startsWith('@') ? view.slice(1).split(',').map(Number) : []
    const info = await page.evaluate((o) => window.shot(o), { design, finish: finish || undefined, view: turn === undefined ? view : { at: [x, y, z], turn, tilt, width: wide }, mood })
    const file = join(work, `${turn === undefined ? w.replaceAll('/', '-') : `${design}-free${i}`}.png`)
    await page.screenshot({ path: file })
    console.log(file, JSON.stringify(info), `${Math.round(performance.now() - t)} ms`)
  }
} finally { await browser.close() }
