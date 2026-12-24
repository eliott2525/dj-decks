// What the display of the machine draws on its canvases: the music that runs past the needle, one big kick, and the whole track.
import { fit, linesIn, view, wave, whole } from '../core/draw.js'

export const W = 1188, H = 204, NEEDLE = W / 2, PER = 74.25 // 16 beats fit on the display, 8 on each side of the needle
// The display is always dark, so its colours are the same in both themes.
const C = { low: '#5f5c56', mid: '#a19c92', high: '#fff6e6', red: '#ff3040', tick: '#4a4844', text: '#d9d3c7', needle: '#fff6e6', tap: '#ff8a1f', ground: '#0b0b0c' }
const font = (n) => `500 ${n}px -apple-system, BlinkMacSystemFont, "SF Pro Text", Inter, system-ui, sans-serif`
const one = [0, 0, 0]

// The waveform is drawn once, in pieces of 8 beats. While it runs, a frame only moves these pictures: that keeps it at 60 frames a second.
const EACH = 8, pieces = new Map()
let owner = ''
function piece(t, i, h) {
  const now = `${t.id} ${view.scale} ${devicePixelRatio}`
  if (owner !== now) { owner = now; pieces.clear() }
  if (!pieces.has(i)) { const p = document.createElement('canvas'); wave(fit(p, EACH * PER, h), t, { from: i * EACH, per: PER, w: EACH * PER, h, colors: C }); pieces.set(i, p) }
  return pieces.get(i)
}
/** The music runs from right to left. `taps` are the beats you tapped. */
export function running(canvas, t, at, { taps = [] } = {}) {
  const c = fit(canvas, W, H), from = at - NEEDLE / PER, top = 20, h = H - 40, mid = top + h / 2
  const sharp = c.getTransform().a
  for (let i = Math.max(0, Math.floor(from / EACH)); i * EACH < Math.min(t.beats, from + W / PER); i++) c.drawImage(piece(t, i, h), Math.round((i * EACH - from) * PER * sharp) / sharp, top, EACH * PER, h)
  for (const l of linesIn(t, t.grid, { from, per: PER, w: W })) {
    if (l.beat < -.6 || l.beat > t.beats) continue
    c.fillStyle = l.count === 1 ? C.red : C.tick
    if (l.count === 1) c.fillRect(l.x - 1, top - 6, 2, h + 12); else { c.fillRect(l.x - .5, top - 6, 1, 8); c.fillRect(l.x - .5, top + h - 2, 1, 8) }
  }
  // A new sound: its name stands above the place where it starts, and moves with the music. Without room on the right it stands on the left.
  c.font = font(12); c.textBaseline = 'alphabetic'; c.fillStyle = C.text
  for (const k of t.changes) { const x = (k.beat - from) * PER; if (x < -190 || x > W) continue; const side = x + 30 + c.measureText(k.what).width > W ? -1 : 1; c.fillRect(x - .5, 7, 1, 11); c.fillRect(x, 7, 17 * side, 1); c.textAlign = side < 0 ? 'right' : 'left'; c.fillText(k.what, x + 22 * side, 12) }
  c.textAlign = 'left'
  c.fillStyle = C.tap
  for (const b of new Set(taps)) { const x = (b - from) * PER; if (x > -9 && x < W + 9) { c.beginPath(); c.moveTo(x - 7, H); c.lineTo(x + 7, H); c.lineTo(x, H - 11); c.fill() } }
  // The needle, with a light for the high sounds (clap) on top and one for the low sounds (kick) below. Both jump with the music.
  t.sample(Math.max(0, at), one)
  c.fillStyle = C.ground; c.fillRect(NEEDLE - 3, top - 4, 6, h + 8)
  c.fillStyle = C.needle; c.fillRect(NEEDLE - 1.5, top - 4, 3, h + 8)
  light(c, NEEDLE, top - 4, one[2]); light(c, NEEDLE, mid + h / 2 + 4, one[0])
}
function light(c, x, y, v) {
  const r = 4 + 11 * Math.min(1, v * 1.15)
  c.beginPath(); c.arc(x, y, r + 2.5, 0, 7); c.fillStyle = C.ground; c.fill()
  c.beginPath(); c.arc(x, y, r, 0, 7); c.fillStyle = C.needle; c.fill()
}
/** One big kick, and the red line beside it. */
export function kick(canvas, t, beat, on) {
  const c = fit(canvas, W, H), per = 940, from = beat - NEEDLE / per
  wave(c, t, { from, per, y: 14, w: W, h: H - 28, colors: C })
  const x = NEEDLE + t.grid.ms * t.bpm / 60000 * per
  c.fillStyle = C.ground; c.fillRect(x - 4, 0, 8, H)
  c.fillStyle = C.red; c.fillRect(x - (on ? 2.5 : 1.5), 0, on ? 5 : 3, H)
  c.fillStyle = C.text; c.font = font(12); c.textBaseline = 'alphabetic'
  if (!on) { const left = x > NEEDLE; c.textAlign = left ? 'right' : 'left'; c.fillText('The kick starts here', NEEDLE + (left ? -10 : 10), 16); c.fillRect(NEEDLE - .5, 2, 1, H - 4); c.textAlign = 'left' }
}
/** The whole track. */
export const overall = (canvas, t, w, h) => whole(fit(canvas, w, h), t, { w, h, colors: C, step: 3, gap: 1 })
