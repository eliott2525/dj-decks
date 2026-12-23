// Uses the built page like a person would, on a laptop size and a phone size, and measures how fast it draws.
//   attguard run browser -- bun scripts/try.js <folder for the pictures>
import { mkdirSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { chromium } from 'playwright-core'
const out = resolve(process.argv[2] ?? 'dist'), page_ = `file://${new URL('../dist/index.html', import.meta.url).pathname}`
mkdirSync(out, { recursive: true })
const browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--allow-file-access-from-files', '--ignore-gpu-blocklist', '--use-gl=angle', '--use-angle=gl-egl'] })
let bad = 0
const check = (ok, what) => { console.log(ok ? '  ok   ' : '  WRONG', what); if (!ok) bad++ }
try {
  for (const [name, o] of [['laptop', { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }], ['phone', { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true }]]) {
    const page = await (await browser.newContext(o)).newPage(), errors = []
    page.on('pageerror', (e) => errors.push(e.message)); page.on('console', (m) => ['error', 'warning'].includes(m.type()) && errors.push(m.text().slice(0, 200)))
    await page.goto(page_)
    await page.waitForSelector('.viewer.ready', { timeout: 20000 })
    console.log(name, `ready after ${await page.evaluate(() => Math.round(performance.now()))} ms`)
    await page.waitForTimeout(700)
    await page.screenshot({ path: join(out, `page-${name}.png`) })
    check(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'no sideways scroll')
    for (const id of await page.$$eval('[data-design]', (l) => l.map((b) => b.dataset.design))) {
      await page.click(`[data-design=${id}]`)
      const speed = await page.evaluate(() => {
        const s = window.stage, gl = s.renderer.getContext(), p = new Uint8Array(4), one = (shadow) => { const t = performance.now(); s.renderer.shadowMap.needsUpdate = shadow; s.renderer.render(s.scene, s.camera); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, p); return performance.now() - t }
        for (let i = 0; i < 5; i++) one(true)
        const mid = (l) => l.sort((a, b) => a - b)[l.length >> 1]
        return { still: mid(Array.from({ length: 15 }, () => one(false))), moving: mid(Array.from({ length: 15 }, () => one(true))), calls: s.renderer.info.render.calls, triangles: s.renderer.info.render.triangles }
      })
      console.log(`  ${id}: ${speed.still.toFixed(1)} ms a picture, ${speed.moving.toFixed(1)} ms when a control moves, ${speed.calls} draw calls, ${speed.triangles} triangles`)
      // Touch the real controls on the canvas.
      const where = (key) => page.evaluate((k) => { const s = window.stage, o = s.controls.get(k), v = o.getWorldPosition(s.camera.position.clone()).project(s.camera), r = s.canvas.getBoundingClientRect(); return [r.left + ((v.x + 1) / 2) * r.width, r.top + ((1 - v.y) / 2) * r.height] }, key)
      await page.click('[data-view=player]'); await page.waitForTimeout(1100)
      const [px, py] = await where('A/play')
      const seen = await page.evaluate(([x, y]) => { const s = window.stage, h = s.pick({ clientX: x, clientY: y }); return h?.part.userData.key }, [px, py])
      const target = seen === 'A/play' && px > 0 && py > 0 && py < o.viewport.height ? [px, py] : null
      if (target) {
        const beat = await page.evaluate(() => window.stage.state('A').beat)
        name === 'phone' ? await page.touchscreen.tap(px, py) : await page.mouse.click(px, py)
        await page.waitForTimeout(400)
        check(await page.evaluate((b) => window.stage.state('A').playing && window.stage.state('A').beat !== b, beat), `${id}: pressing Play starts the track`)
        check((await page.textContent('.hint')).length > 10, `${id}: the help says “${(await page.textContent('.hint')).trim()}”`)
        name === 'phone' ? await page.touchscreen.tap(px, py) : await page.mouse.click(px, py)
      } else console.log(`  (${id}: Play is outside the picture at this size)`)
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
    await page.screenshot({ path: join(out, `page-${name}-full.png`), fullPage: true })
    check(!errors.length, `no errors ${errors.join(' | ')}`)
  }
} finally { await browser.close() }
console.log(bad ? `${bad} problems` : 'All good')
process.exitCode = bad ? 1 : 0
