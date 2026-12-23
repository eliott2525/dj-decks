// Uses the built page like a person would, on a laptop size and a phone size, and measures how fast it draws.
//   attguard run browser -- bun scripts/try.js <folder for the pictures>
import { mkdirSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { chromium } from 'playwright-core'
const out = resolve(process.argv[2] ?? 'dist'), page_ = `file://${new URL('../dist/index.html', import.meta.url).pathname}`
mkdirSync(out, { recursive: true })
const browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--allow-file-access-from-files', '--ignore-gpu-blocklist', '--use-gl=angle', '--use-angle=gl-egl'] })
let bad = 0
const SIZES = [['laptop', { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }], ['phone', { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true }]]

async function open([name, o]) {
  const page = await (await browser.newContext(o)).newPage(), errors = [], lines = []
  page.on('pageerror', (e) => errors.push(e.message)); page.on('console', (m) => ['error', 'warning'].includes(m.type()) && errors.push(m.text().slice(0, 200)))
  await page.goto(page_)
  await page.waitForSelector('.viewer.ready', { timeout: 20000 })
  const check = (ok, what) => { lines.push(`${ok ? '  ok   ' : '  WRONG'} ${what}`); if (!ok) bad++ }
  lines.push(`${name}: ready after ${await page.evaluate(() => Math.round(performance.now()))} ms`)
  return { name, o, page, errors, lines, check, ids: await page.$$eval('[data-design]', (l) => l.map((b) => b.dataset.design)) }
}
/** Alone on the graphics chip, so the numbers mean something. */
async function measure({ page, ids, lines }) {
  for (const id of ids) {
    await page.click(`[data-design=${id}]`)
    const speed = await page.evaluate(() => {
      const s = window.stage, gl = s.renderer.getContext(), p = new Uint8Array(4), one = (shadow) => { const t = performance.now(); s.renderer.shadowMap.needsUpdate = shadow; s.renderer.render(s.scene, s.camera); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, p); return performance.now() - t }
      for (let i = 0; i < 5; i++) one(true)
      const mid = (l) => l.sort((a, b) => a - b)[l.length >> 1]
      return { still: mid(Array.from({ length: 15 }, () => one(false))), moving: mid(Array.from({ length: 15 }, () => one(true))), calls: s.renderer.info.render.calls, triangles: s.renderer.info.render.triangles }
    })
    lines.push(`  ${id}: ${speed.still.toFixed(1)} ms a picture, ${speed.moving.toFixed(1)} ms when a control moves, ${speed.calls} draw calls, ${speed.triangles} triangles`)
  }
  await page.click(`[data-design=${ids[0]}]`)
}
/** Touches the real controls on the canvas. */
async function use({ name, o, page, errors, lines, check, ids }) {
  await page.waitForTimeout(500)
  await page.screenshot({ path: join(out, `page-${name}.png`) })
  // Compared with the real screen: a phone browser makes innerWidth bigger when the page is too wide.
  const wide = await page.evaluate(() => document.documentElement.scrollWidth); check(wide <= o.viewport.width, `no sideways scroll: ${wide} px on a screen of ${o.viewport.width} px`)
  const where = (key) => page.evaluate((k) => { const s = window.stage, o = s.controls.get(k), v = o.getWorldPosition(s.camera.position.clone()).project(s.camera), r = s.canvas.getBoundingClientRect(); return [r.left + ((v.x + 1) / 2) * r.width, r.top + ((1 - v.y) / 2) * r.height] }, key)
  for (const id of ids) {
    await page.click(`[data-design=${id}]`); await page.click('[data-view=player]'); await page.waitForTimeout(1100)
    const [px, py] = await where('A/play'), press = () => (name === 'phone' ? page.touchscreen.tap(px, py) : page.mouse.click(px, py))
    const seen = await page.evaluate(([x, y]) => window.stage.pick({ clientX: x, clientY: y })?.part.userData.key, [px, py])
    if (seen === 'A/play' && px > 0 && py > 0 && py < o.viewport.height) {
      const beat = await page.evaluate(() => window.stage.state('A').beat)
      await press(); await page.waitForTimeout(400)
      check(await page.evaluate((b) => window.stage.state('A').playing && window.stage.state('A').beat !== b, beat), `${id}: pressing Play starts the track`)
      const help = (await page.textContent('.hint')).trim(); check(help.length > 10, `${id}: the help says “${help}”`)
      await press()
    } else lines.push(`  (${id}: Play is outside the picture at this size)`)
    if (name === 'laptop') {
      const [wx, wy] = await where('A/wheel')
      await page.mouse.move(wx + 60, wy); await page.mouse.down(); await page.mouse.move(wx + 40, wy + 40, { steps: 6 }); await page.mouse.move(wx, wy + 55, { steps: 6 }); await page.mouse.up()
      check(await page.evaluate(() => Math.abs(window.stage.controls.get('A/wheel').userData.control.turned) > 0.3), `${id}: the wheel follows the hand`)
      const before = await page.evaluate(() => scrollY); await page.mouse.wheel(0, 300); await page.waitForTimeout(250)
      check(await page.evaluate((b) => scrollY > b, before), `${id}: scrolling over the model scrolls the page`)
      await page.evaluate(() => scrollTo({ top: 0, behavior: 'instant' }))
    }
    for (const f of await page.$$eval('[data-finish]', (l) => l.map((b) => b.dataset.finish))) await page.click(`[data-finish=${f}]`)
  }
  await page.click('[data-tool=size]'); await page.waitForTimeout(1300); await page.screenshot({ path: join(out, `page-${name}-size.png`) }); await page.click('[data-tool=size]')
  await page.click('[data-tool=club]'); await page.click('[data-view=setup]'); await page.waitForTimeout(1200); await page.screenshot({ path: join(out, `page-${name}-club.png`) })
  await page.evaluate(async () => { for (const i of document.images) i.loading = 'eager'; await Promise.all([...document.images].map((i) => i.decode().catch(() => {}))) })
  check(await page.evaluate(() => [...document.images].every((i) => i.naturalWidth > 0)), `${await page.evaluate(() => document.images.length)} still pictures load`)
  await page.screenshot({ path: join(out, `page-${name}-full.png`), fullPage: true, scale: 'css' })
  check(!errors.length, `no errors ${errors.join(' | ')}`)
}
try {
  const pages = []
  for (const size of SIZES) { const p = await open(size); await measure(p); pages.push(p) } // one after the other
  await Promise.all(pages.map(use)) // side by side
  for (const p of pages) console.log(p.lines.join('\n'))
} finally { await browser.close() }
console.log(bad ? `${bad} problems` : 'All good')
process.exitCode = bad ? 1 : 0
