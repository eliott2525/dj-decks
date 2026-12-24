// The pictures of the answers. Each function draws into a canvas context, in ordinary pixels.
import { colorsOf, linesIn, wave, whole } from '../core/draw.js'
import { nearestOne } from '../core/grid.js'
import { clearest, overview } from '../core/music.js'
import { keysFit } from '../core/library.js'

export let ink = {}
export function readInk() {
  ink = colorsOf({ panel: '--panel', loop: '--loop', beat: '--beat', one: '--one', low: '--p-low', mid: '--p-mid', high: '--p-high', dlow: '--d-low', dmid: '--d-mid', dhigh: '--d-high', blow: '--b-low', bmid: '--b-mid', bhigh: '--b-high', glow: '--g-low', gmid: '--g-mid', ghigh: '--g-high' })
}
const bright = () => ({ low: ink.low, mid: ink.mid, high: ink.high }), before = () => ({ low: ink.blow, mid: ink.bmid, high: ink.bhigh })

/**
 * A place in a track with the red line at `line` pixels. The lighter ground after the line is the loop.
 * The sound before the line is nearly as bright: so in a wrong picture you see the new sound begin beside the line.
 * The page draws the line itself, because it moves. `red: true` draws it here.
 */
export function piece(c, t, grid, { beat, w, h, per, line, y = 0, step = 1, red = false, all = false }) {
  const from = beat - line / per
  c.fillStyle = ink.panel; c.fillRect(0, y, w, h)
  if (!all) { c.fillStyle = ink.loop; c.fillRect(line, y, w - line, h) }
  for (const l of linesIn(t, grid, { from, per, w })) {
    if (Math.abs(l.x - line) < 1) continue
    c.globalAlpha = l.count === 1 ? .7 : 1; c.fillStyle = l.count === 1 ? ink.one : ink.beat; c.fillRect(Math.round(l.x), y, 1, h)
  }
  c.globalAlpha = 1
  const part = (x, wide, colors) => { c.save(); c.beginPath(); c.rect(x, y, wide, h); c.clip(); wave(c, t, { from, per, w, h: h * .84, y: y + h * .08, colors, step, gap: step > 1 ? 1 : 0 }); c.restore() }
  if (all) part(0, w, bright()); else { part(0, line, before()); part(line, w - line, bright()) }
  if (red) { c.fillStyle = ink.one; c.fillRect(line - 1, y, 2, h) }
}
/** The whole track, small, on the metal. */
export const small = (c, t, w, h) => whole(c, t, { w, h, colors: { low: ink.glow, mid: ink.gmid, high: ink.ghigh }, step: 2, gap: .6 })

/**
 * For a list: the clearest change of the track always stands at `x`, and the red line where the app has its first beat.
 * So the lines of right tracks stand under each other, and a wrong one stands out.
 */
export function near(c, t, w, h, x = Math.round(w * .4)) {
  const per = 15, at = clearest(t), one = nearestOne(t.grid, at) + t.grid.ms * t.bpm / 60000
  wave(c, t, { from: at - x / per, per, w, h, colors: { low: ink.glow, mid: ink.gmid, high: ink.ghigh }, step: 2, gap: .6 })
  c.fillStyle = ink.one; c.fillRect(Math.round(x + (one - at) * per) - 1, 0, 2, h)
}

/** The 24 keys as two rings. White: this key. Grey: the keys that go with it. */
export function wheel(c, key, w, h, words) {
  c.fillStyle = ink.panel; c.fillRect(0, 0, w, h)
  const x = w / 2, y = h / 2, big = Math.min(w, h) * .41, thick = big * .2, gap = .022
  for (let i = 0; i < 24; i++) {
    const k = `${i % 12 + 1}${i < 12 ? 'A' : 'B'}`, r = i < 12 ? big - thick - 5 : big, a = ((i % 12) + 1) / 12 * Math.PI * 2 - Math.PI / 2 - Math.PI / 12
    c.beginPath(); c.arc(x, y, r, a + gap, a + Math.PI / 6 - gap); c.arc(x, y, r - thick, a + Math.PI / 6 - gap, a + gap, true); c.closePath()
    c.fillStyle = k === key ? ink.high : keysFit(k, key) ? ink.dhigh : ink.loop; c.fill()
  }
  c.fillStyle = ink.high; c.textAlign = 'center'; c.textBaseline = 'middle'; c.font = '600 52px -apple-system, "SF Pro Display", Inter, system-ui, sans-serif'; c.fillText(key, x, y - 8)
  c.fillStyle = ink.mid; c.font = '15px -apple-system, "SF Pro Text", Inter, system-ui, sans-serif'; c.fillText(words, x, y + 32)
}

/**
 * Many tracks as a wall of small waveforms. Lit: it is ready, or it goes on the stick. Not lit: a thin line.
 * Only draws what changed since the last time.
 */
export function wall(tracks, w, h) {
  const n = Math.max(1, tracks.length), free = Math.sqrt(w * h / n / 1.75), rows = Math.max(1, Math.min(n, Math.round(h / Math.min(free, 56)))), cols = Math.ceil(n / rows), cw = Math.min(w / cols, h / rows * 4), ch = h / rows, was = new Uint8Array(n)
  return {
    at: (x, y) => { const i = Math.floor(y / ch) * cols + Math.floor(x / cw); return x < cw * cols ? tracks[i] : undefined },
    draw(c, lit, all = false) {
      if (all) { was.fill(0); c.fillStyle = ink.panel; c.fillRect(0, 0, w, h) }
      const many = Math.max(3, Math.min(48, Math.floor((cw - 3) / 2)))
      for (let i = 0; i < tracks.length; i++) {
        const on = lit(tracks[i], i) ? 2 : 1
        if (was[i] === on) continue
        was[i] = on
        const x = (i % cols) * cw, y = Math.floor(i / cols) * ch
        c.fillStyle = ink.panel; c.fillRect(x, y, cw, ch)
        if (on === 1) { c.fillStyle = ink.dlow; c.fillRect(x + 1.5, y + ch / 2 - .5, cw - 4, 1); continue }
        if (cw > 40) { whole(c, tracks[i], { x: x + 2, y: y + 2, w: cw - 5, h: ch - 4, colors: bright(), step: 1.5, gap: .5 }); continue }
        const o = overview(tracks[i], many), each = (cw - 3) / many
        for (let k = 0; k < many; k++) { const v = Math.max(1, Math.max(o[k * 3], o[k * 3 + 1] * .7) * (ch - 2.5)); c.fillStyle = o[k * 3] > .25 ? ink.mid : ink.low; c.fillRect(x + 1.5 + k * each, y + (ch - v) / 2, Math.max(1, each - .7), v) }
      }
    },
  }
}
