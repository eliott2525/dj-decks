// The big wheel. Its dimple passes the red mark at the top on each first beat, so it shows the bar too.
import { el } from '../core/stage.js'
import { pointer } from '../core/draw.js'
import { partAt } from '../core/grid.js'

const calm = matchMedia('(prefers-reduced-motion: reduce)') // then the wheel only moves with your hand
const FULL = 2 * Math.PI, wrap = (a) => a - FULL * Math.round(a / FULL), svg = 'http://www.w3.org/2000/svg'
const shape = (tag, at) => { const e = document.createElementNS(svg, tag); for (const k in at) e.setAttribute(k, at[k]); return e }
/** The angle of the wheel at a place in the music: one turn is one bar. */
export const angleAt = (g, beat) => (beat - partAt(g, beat).one) * g.tempo / 4 * FULL

/**
 * grab() when a hand takes it, turn(angle) for each movement, release() when the hand lets go. Then it runs on a little.
 * follow() gives the angle of the music, or null when the wheel is free.
 */
export function wheel({ grab, turn, release, follow, press }) {
  const face = shape('g', {}), ring = shape('g', { class: 'ring' }), top = shape('svg', { viewBox: '-156 -156 312 312', width: 312, height: 312, 'aria-hidden': 'true' })
  for (let i = 0; i < 72; i++) { const a = i * FULL / 72; ring.append(shape('circle', { cx: Math.sin(a) * 150, cy: -Math.cos(a) * 150, r: i ? 1.75 : 3, class: i ? 'dot' : 'mark' })) }
  face.append(shape('circle', { r: 143, class: 'disc' }))
  let d = ''
  for (let i = 0; i < 120; i++) { const a = i * FULL / 120; d += `M${(Math.sin(a) * 134).toFixed(2)} ${(-Math.cos(a) * 134).toFixed(2)}L${(Math.sin(a) * 141).toFixed(2)} ${(-Math.cos(a) * 141).toFixed(2)}` }
  face.append(shape('path', { d, class: 'grip' }), shape('circle', { r: 130, class: 'line' }), shape('circle', { cy: -91, r: 27, class: 'dimple' }), shape('path', { d: 'M-20 -109.2A27 27 0 0 1 20 -109.2', class: 'edge' }))
  top.append(ring, face)
  const word = el('span'), hub = el('button', { type: 'button', className: 'hub', onclick: press }, word)
  const box = el('div', { className: 'wheel', data: { drop: 'machine' } }, top, hub)
  let shown = 0, last = 0, off = 0, held = null, speed = 0, drawn = null

  const angle = (e) => { const p = pointer(e, box); return Math.atan2(p.x - 156, 156 - p.y) }
  box.addEventListener('pointerdown', (e) => {
    const p = pointer(e, box), r = Math.hypot(p.x - 156, p.y - 156)
    if (e.button || r > 146 || r < 46) return
    box.setPointerCapture(e.pointerId); speed = 0; held = { a: angle(e), t: performance.now() }; box.classList.add('held'); grab()
  })
  box.addEventListener('pointermove', (e) => {
    if (!held) return
    const a = angle(e), now = performance.now(), by = wrap(a - held.a), dt = Math.max(1, now - held.t)
    speed = speed * .6 + by / dt * .4; held = { a, t: now }; if (by) go(by)
  })
  const end = () => { if (!held) return; if (performance.now() - held.t > 60) speed = 0; held = null; box.classList.remove('held'); if (release() || calm.matches || Math.abs(speed) < .0006) speed = 0 }
  box.addEventListener('pointerup', end); box.addEventListener('pointercancel', end)
  box.addEventListener('wheel', (e) => { e.preventDefault(); speed = 0; go(Math.max(-.5, Math.min(.5, (e.deltaY || e.deltaX) * .0035)), true) }, { passive: false })
  function go(by, scrolled) { if (calm.matches || follow() === null) shown += by; else last += by; turn(by, scrolled) }

  return {
    box, label(text, title) { word.textContent = text; hub.title = title },
    /** done: 0 to 1 while the analysis runs, or null */
    lamps(done) { [...ring.children].forEach((c, i) => c.classList.toggle('on', done !== null && i / 72 < done)) ; box.classList.toggle('counts', done !== null) },
    stop() { speed = 0 },
    /** The hand is gone, and nothing that it did counts. */
    cancel() { speed = 0; held = null; box.classList.remove('held') },
    frame(dt) {
      if (speed && !held) { go(speed * dt); speed *= Math.exp(-dt / 320); if (Math.abs(speed) < .0002) speed = 0 }
      const a = calm.matches ? null : follow()
      if (a !== null) {
        // The lines moved, or the music jumped: the wheel turns to its new place and doesn't snap.
        if (Math.abs(wrap(a - last)) > .6 || drawn === null) off = drawn === null ? 0 : wrap(shown - a)
        if (!held) off *= Math.exp(-dt / 60)
        last = a; shown = a + off
      } else last = shown
      const turnTo = (wrap(shown) * 180 / Math.PI).toFixed(2)
      if (turnTo !== drawn) { drawn = turnTo; face.setAttribute('transform', `rotate(${turnTo})`) }
    },
  }
}
