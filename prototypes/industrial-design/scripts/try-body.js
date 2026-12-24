// Uses the built page of the second round like a person would, first on a laptop and then on a phone, and measures how fast it answers.
//   attguard run build+browser -- bun scripts/try-body.js <folder for the pictures> [--only=laptop|phone] [--sizes]
// --sizes also takes one picture at 1024 x 768 and one at 1920 x 1080.
import { mkdirSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { chromium } from 'playwright-core'
const args = process.argv.slice(2), out = resolve(args.find((a) => !a.startsWith('--')) ?? 'dist-body'), only = args.find((a) => a.startsWith('--only='))?.slice(7)
const address = `file://${new URL('../dist-body/index.html', import.meta.url).pathname}`
mkdirSync(out, { recursive: true })
const browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--allow-file-access-from-files', '--ignore-gpu-blocklist', '--use-gl=angle', '--use-angle=gl-egl'] })
let bad = 0
const PHONE = { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true }
const SIZES = [['laptop', { viewport: { width: 1440, height: 900 } }], ['phone', PHONE], ...(args.includes('--sizes') ? [['small', { viewport: { width: 1024, height: 768 } }], ['large', { viewport: { width: 1920, height: 1080 } }]] : [])].filter(([n]) => !only || n === only)

/** Runs in the page: the time until the picture is really there. */
const speed = () => {
  const s = window.stage, gl = s.renderer.getContext(), p = new Uint8Array(4), mid = (l) => l.sort((a, b) => a - b)[l.length >> 1]
  const one = (shadow) => { const t = performance.now(); s.renderer.shadowMap.needsUpdate = shadow; s.renderer.render(s.scene, s.camera); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, p); return performance.now() - t }
  for (let i = 0; i < 4; i++) one(true)
  return { still: mid(Array.from({ length: 11 }, () => one(false))), moving: mid(Array.from({ length: 11 }, () => one(true))), triangles: s.renderer.info.render.triangles }
}

/** The buttons may not lie on the boxes, with any wheel. */
async function room(ask, check, tap, wait) {
  for (const w of [238, 190]) {
    await tap(`[data-wheel="${w}"]`); await tap('[data-view=setup]'); await wait(1100)
    const free = await ask(() => { const s = window.stage, r = s.canvas.getBoundingClientRect(); let low = 0; for (const b of s.bounds.values()) for (const x of [b.min.x, b.max.x]) for (const y of [b.min.y, b.max.y]) for (const z of [b.min.z, b.max.z]) { const p = b.min.clone().set(x, y, z).project(s.camera); low = Math.max(low, r.top + ((1 - p.y) / 2) * r.height) } return document.querySelector('.deck').getBoundingClientRect().top - low })
    check(free > 0, `the boxes with the ${w} mm wheel stay ${free.toFixed(0)} px above the buttons`)
  }
}

async function use([name, o]) {
  const context = await browser.newContext(o), page = await context.newPage(), errors = [], phone = name === 'phone'
  const check = (ok, what) => { console.log(`${ok ? '  ok   ' : '  WRONG'} ${what}`); if (!ok) bad++ }
  const shot = (what, options = {}) => page.screenshot({ path: join(out, `${name}-${what}.png`), scale: 'css', ...options }), wait = (ms) => page.waitForTimeout(ms)
  const ask = (f, a) => page.evaluate(f, a), tap = (s) => (phone ? page.tap(s) : page.click(s))
  page.on('pageerror', (e) => errors.push(e.message)); page.on('console', (m) => ['error', 'warning'].includes(m.type()) && errors.push(m.text().slice(0, 300)))
  await page.goto(address); await page.waitForSelector('.viewer.ready', { timeout: 20000 })
  console.log(`${name}: ready after ${await ask(() => Math.round(performance.now()))} ms`)
  await wait(400); await shot('first')
  if (name === 'small' || name === 'large') { await shot('full', { fullPage: true }); const w = await ask(() => document.documentElement.scrollWidth); check(w <= o.viewport.width, `no sideways scroll: ${w} px`); await room(ask, check, tap, wait); if (name === 'large') { await page.setViewportSize({ width: 1024, height: 768 }); await wait(400); console.log('        the window gets smaller: 1024 x 768'); await room(ask, check, tap, wait) }; return context.close() }

  await page.waitForFunction(() => window.stage.models.size >= 2, null, { timeout: 15000 }).catch(() => {})
  check(await ask(() => window.stage.models.size >= 2), 'the other two models are ready before anybody asks')
  const wide = await ask(() => document.documentElement.scrollWidth); check(wide <= o.viewport.width, `no sideways scroll: ${wide} px on a screen of ${o.viewport.width} px`)
  if (phone) check(await ask(() => [...document.querySelectorAll('.viewer button')].filter((b) => b.offsetParent).every((b) => { const r = b.getBoundingClientRect(); return r.width >= 43.9 && r.height >= 43.9 })), 'every button is at least 44 px')
  const v = await ask(speed); console.log(`        ${v.still.toFixed(1)} ms a picture, ${v.moving.toFixed(1)} ms when something moves, ${v.triangles} triangles`)

  const where = (key) => ask((k) => { const s = window.stage, o = s.controls.get(k), p = o.getWorldPosition(s.camera.position.clone()).project(s.camera), r = s.canvas.getBoundingClientRect(); return [r.left + ((p.x + 1) / 2) * r.width, r.top + ((1 - p.y) / 2) * r.height] }, key)
  const hit = async (key) => { const [x, y] = await where(key); phone ? await page.touchscreen.tap(x, y) : await page.mouse.click(x, y); await wait(120) }
  const track = (k = 'A') => ask((b) => { const s = window.stage.state(b); return { beat: s.beat, playing: s.playing, loop: s.loop && s.loop[1] - s.loop[0], on: s.on, row: s.row } }, k)

  // The wheel
  for (const w of [124, 238, 190]) {
    const t = await ask((x) => { const s = window.stage, gl = s.renderer.getContext(), a = performance.now(); document.querySelector(`[data-wheel="${x}"]`).click(); s.renderer.render(s.scene, s.camera); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4)); return performance.now() - a }, w)
    if (w === 124) for (let i = 1; i < 4; i++) { await wait(60); if (!phone) await shot(`grow-${i}`) }
    await wait(700)
    check(t < 150 && await ask((x) => window.stage.design.wheel === x && !window.stage.turning, w), `the wheel of ${w} mm is there after ${t.toFixed(0)} ms, and says “${await page.textContent('.size b')}”`)
    await shot(`wheel-${w}`)
  }
  await ask(async () => { const press = (w) => document.querySelector(`[data-wheel="${w}"]`).click(); press(238); await new Promise((r) => setTimeout(r, 90)); press(124); await new Promise((r) => setTimeout(r, 60)); press(190) }); await wait(700)
  check(await ask(() => window.stage.design.wheel === 190 && window.stage.root.children.every((b) => b.scale.x === 1)), 'three quick presses end on the last one')

  if (!phone) await room(ask, check, tap, wait)
  const kept = await ask(async () => { const s = window.stage, m = s.renderer.info.memory, press = (w) => document.querySelector(`[data-wheel="${w}"]`).click(), rest = () => new Promise((r) => setTimeout(r, 25)); document.querySelector('[data-tool=beside]').click(); for (const w of [124, 238, 190]) { press(w); await rest() } const a = [m.geometries, m.textures]; for (let i = 0; i < 17; i++) for (const w of [124, 238, 190]) { press(w); await rest() } const b = [m.geometries, m.textures]; document.querySelector('[data-tool=beside]').click(); return { a, b } })
  check(kept.b[0] <= kept.a[0] + 4 && kept.b[1] <= kept.a[1] + 4, `51 changes of the wheel leave nothing behind: ${kept.a} shapes and pictures, then ${kept.b}`); await tap('[data-view=setup]'); await wait(700)

  // The controls
  await tap('[data-view=player]'); await wait(1000)
  await hit('A/play'); const a = await track(); await wait(350); const b = await track(); check(b.playing && b.beat !== a.beat, 'Play starts the track')
  await tap('[data-wheel="238"]'); await wait(600); check((await track()).playing, 'the track goes on when the wheel changes'); await tap('[data-wheel="190"]'); await wait(600)
  await hit('A/play')
  const [kx, ky] = await where('A/loop-size'), before = (await track()).loop
  const pull = async (dy) => { // A drag, with a real finger on the phone.
    if (!phone) { await page.mouse.move(kx, ky); await page.mouse.down(); await page.mouse.move(kx, ky + dy, { steps: 5 }); await page.mouse.up() } else { const c = await context.newCDPSession(page); await c.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x: kx, y: ky }] }); for (let i = 1; i <= 5; i++) await c.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x: kx, y: ky + (dy * i) / 5 }] }); await c.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] }) }
    await wait(150); return (await track()).loop
  }
  const twice = await pull(-20), back = await pull(20), half = await pull(20); check(twice > before && back < twice && half < back, `the loop knob doubles and halves: ${before}, ${twice}, ${back}, ${half}`)
  await hit('A/loop-size'); check(!(await track()).loop, 'pushing the loop knob leaves the loop'); await hit('A/loop-size'); check(!!(await track()).loop, 'pushing it again starts one')
  const glass = async (mx, my) => { const [x, y] = await ask(([mx, my]) => { const s = window.stage, g = s.controls.get('A/screen'), c = g.userData.control, v = g.position.clone().set(mx - c.aw / 2, 0, my - c.ah / 2).applyMatrix4(g.matrixWorld).project(s.camera), r = s.canvas.getBoundingClientRect(); return [r.left + ((v.x + 1) / 2) * r.width, r.top + ((1 - v.y) / 2) * r.height] }, [mx, my]); phone ? await page.touchscreen.tap(x, y) : await page.mouse.click(x, y); await wait(150); return (await track()).on }
  const tabs = [await glass(110, 6), await glass(170, 6), await glass(50, 6)]; check(tabs.join() === 'browse,search,wave', `the tabs on the glass work: ${tabs}`)
  if (!phone) {
    const [wx, wy] = await where('A/wheel'); await page.mouse.move(wx + 60, wy); await page.mouse.down(); await page.mouse.move(wx + 40, wy + 40, { steps: 6 }); await page.mouse.move(wx, wy + 55, { steps: 6 }); await page.mouse.up()
    check(await ask(() => Math.abs(window.stage.controls.get('A/wheel').userData.control.turned) > 0.3), 'the wheel follows the hand')
    await page.mouse.wheel(0, 300); await wait(300); check(await ask(() => scrollY > 100), 'scrolling over the model scrolls the page'); await ask(() => scrollTo(0, 0))
  } else { // One finger beside the boxes scrolls the page, one finger on them turns the model.
    const c = await context.newCDPSession(page), swipe = async (x, y, dy) => { await c.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] }); for (let i = 1; i <= 8; i++) { await c.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x, y: y + (dy * i) / 8 }] }); await wait(16) } await c.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] }); await wait(300) }
    const seen = () => ask(() => [scrollY, window.stage.camera.position.toArray().map(Math.round).join()]), r = await ask(() => { const r = window.stage.canvas.getBoundingClientRect(); return [r.left, r.top, r.width, r.height] })
    let free = null, full = null
    for (let i = 1; i < 12 && !(free && full); i++) for (const x of [0.06, 0.5, 0.94]) { const p = [r[0] + r[2] * x, r[1] + (r[3] * i) / 12]; (await ask(([x, y]) => window.stage.onModel({ clientX: x, clientY: y }), p)) ? (full ??= p) : (free ??= p) }
    const s0 = await seen(); if (free) { await swipe(free[0], free[1] + 40, -160); const s1 = await seen(); check(s1[0] > s0[0] + 60, `a finger beside the boxes scrolls the page: ${Math.round(s1[0])} px`); await ask(() => scrollTo(0, 0)) } else console.log('        (no free place beside the boxes)')
    const m = await where('A/screen'), s2 = await seen(); await swipe(m[0], m[1], 70); const s3 = await seen(); check(s3[0] === 0 && s3[1] !== s2[1], 'a finger on the boxes turns them'); await tap('[data-view=player]'); await wait(1000)
  }
  await tap('[data-view=mixer]'); await wait(1000)
  await hit('M/effect-kind'); await wait(500); const kind = () => ask(() => window.stage.controls.get('M/effect-kind').userData.control.value)
  const k1 = await kind(); await hit('M/effect-kind'); await wait(500); check(k1 === 1 && (await kind()) === 0, 'the switch jumps from Echo to Reverb and back')
  await shot('mixer')

  // The other tools
  await tap('[data-view=setup]'); await tap('[data-tool=beside]'); await wait(1100); await shot('beside')
  await tap('[data-tool=hand]'); await tap('[data-view=player]'); await wait(1100); await shot('hand'); await tap('[data-tool=hand]'); await tap('[data-tool=beside]')
  for (const w of phone ? ['screen'] : ['top', 'wheel', 'screen', 'back']) { await tap(`[data-view=${w}]`); await wait(1000); await shot(w) }
  await tap('[data-view=player]'); await wait(900)
  await tap('[data-tool=open]'); await wait(300); if (!phone) await shot('opening'); const mid = await ask(() => window.stage.openness); await tap('[data-tool=open]'); await wait(80); const turned = await ask(() => window.stage.openness)
  check(mid > 0.1 && mid < 1 && turned < mid + 0.1, `the box can turn around while it opens: ${mid.toFixed(2)}, then ${turned.toFixed(2)}`)
  await wait(1000); check(await ask(() => window.stage.openness === 0), 'the box is closed again')
  await tap('[data-tool=open]'); await wait(1300); check(await ask(() => window.stage.openness === 1), 'the box is open'); await shot('open')
  const things = await ask(() => [...window.stage.controls.values()].map((o) => o.userData).filter((u) => u.control.type === 'thing' && u.control.box === 'A').map((u) => u.key)); console.log(`        parts inside player 1: ${things.join(', ') || 'none yet'}`)
  const spot = (key) => ask((k) => { // A place on the picture where nothing else lies in front of this part.
    const s = window.stage, o = s.controls.get(k), p = s.proxies.find((x) => x.parent === o), r = s.canvas.getBoundingClientRect(), V = s.camera.position.constructor; p.geometry.computeBoundingBox()
    const { min, max } = p.geometry.boundingBox
    for (const v of [0.5, 0.2, 0.8, 0.05, 0.95]) for (const u of [0.5, 0.2, 0.8, 0.05, 0.95]) for (const w of [1, 0.5, 0]) {
      const q = p.localToWorld(new V(min.x + (max.x - min.x) * u, min.y + (max.y - min.y) * w, min.z + (max.z - min.z) * v)).project(s.camera), at = { clientX: r.left + ((q.x + 1) / 2) * r.width, clientY: r.top + ((1 - q.y) / 2) * r.height }
      if (document.elementFromPoint(at.clientX, at.clientY) === s.canvas && s.pick(at)?.part === o) return [at.clientX, at.clientY]
    }
    return null
  }, key)
  const silent = []; for (const t of things) { const at = await spot(t); if (!at) { silent.push(`${t} is hidden`); continue } const [x, y] = at; phone ? await page.touchscreen.tap(x, y) : await page.mouse.move(x, y); await wait(30); if ((await page.textContent('.hint')).includes(await ask((k) => window.stage.controls.get(k).userData.control.name, t))) continue; silent.push(t) }
  if (things.length) { check(!silent.length, `every part says its name ${silent.join(', ')}`); await shot('part') }
  await tap('[data-wheel="238"]'); await wait(700); await shot('open-238'); await tap('[data-wheel="190"]'); await wait(600)
  if (!phone) { await tap('[data-view=setup]'); await wait(1000); await shot('open-setup'); await tap('[data-view=mixer]'); await wait(1000); await shot('open-mixer') }
  await tap('[data-tool=open]'); await wait(1000)
  await tap('[data-finish=graphite]'); await tap('[data-view=setup]'); await wait(1100); await shot('graphite')
  await tap('[data-tool=club]'); await wait(500); await shot('dark'); await tap('[data-wheel="238"]'); await wait(700)
  check(await ask(() => window.stage.finishId === 'graphite' && window.stage.mood === 'club'), 'the colour and the dark room stay when the wheel changes')
  await tap('[data-finish=grey]'); await tap('[data-view=player]'); await wait(1000); await shot('dark-player'); await tap('[data-tool=club]'); await tap('[data-wheel="190"]'); await tap('[data-view=setup]'); await wait(1000)
  await ask(async () => { for (const i of document.images) i.loading = 'eager'; await Promise.all([...document.images].map((i) => i.decode().catch(() => {}))) })
  check(await ask(() => [...document.images].every((i) => i.naturalWidth > 0)), `${await ask(() => document.images.length)} still pictures load`)
  await shot('full', { fullPage: true })
  check(!errors.length, `no errors ${errors.join(' | ')}`)
  await context.close()
}
try { for (const size of SIZES) await use(size) } finally { await browser.close() }
console.log(bad ? `${bad} problems` : 'All good')
process.exitCode = bad ? 1 : 0
