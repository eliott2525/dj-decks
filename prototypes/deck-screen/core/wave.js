// Draws the waveform: the moving one (`Tape`), the whole track (`Whole`) and the small one of a list (`mini`).
// Everything is drawn again for each picture, from columns that belong to the track and not to the screen, so nothing flickers.
import { COLUMNS } from './player.js'

const NAMES = ['ground', 'ink', 'quiet', 'faint', 'low', 'mid', 'high', 'first', 'first-ink', 'loop', 'loop-ink', 'cue', 'go', 'head', 'font']
let look
/** The colours of look.css, for a canvas. */
export function colours() {
  if (look) return look
  const css = getComputedStyle(document.documentElement)
  look = Object.fromEntries(NAMES.map((n) => [n.replace(/-(.)/, (_, c) => c.toUpperCase()), css.getPropertyValue(`--${n}`).trim()]))
  return look
}

/** A canvas that knows its real size. `fit` runs by itself when the size changes. */
export class Drawing {
  constructor(canvas) {
    this.canvas = canvas
    this.ctx = canvas.getContext('2d')
    this.sizes = new ResizeObserver(() => this.fit())
    this.sizes.observe(canvas)
    this.fit()
  }
  /** Pixels of the canvas are pixels of the display. `mm` is one millimetre of the panel, in those pixels. */
  fit() {
    const dpr = window.devicePixelRatio || 1, box = this.canvas.getBoundingClientRect()
    const w = Math.max(1, Math.round(box.width * dpr)), h = Math.max(1, Math.round(box.height * dpr))
    if (this.canvas.width !== w || this.canvas.height !== h) { this.canvas.width = w; this.canvas.height = h }
    this.mm = (parseFloat(getComputedStyle(this.canvas).getPropertyValue('--mm')) || 4) * dpr
    this.changed = true
  }
  close() { this.sizes.disconnect() }
}

/** What a loop covers: the one that is on, or the one that Loop out would make now. */
export const loopOf = (v) => v.loop ?? (v.would && { start: v.would.start, length: v.would.end - v.would.start })

/**
 * The moving waveform. `u` runs along the time, `w` across it, both in pixels of the display.
 *   vertical   the future comes from above and falls onto the line of now
 *   head       where that line lies, from 0 (past) to 1 (future)
 *   seconds    how much time fits on the canvas. It is time on the clock: at the same BPM, two players show the same distance
 *              between beats, whatever the tempo of the files. Can be changed at any moment
 *   real       the track in its own order, as on a CDJ: a loop is coloured where it lies, and the picture goes back with the sound.
 *              Otherwise the laps to come stand one after the other
 *   flag       height of the flags with the bar numbers, in mm. 0 leaves them out
 *   overlay    (ctx, map) called at the end. map.u(seconds of track from now), map.size, map.length, map.now, map.mm, map.v,
 *              map.pieces, map.text(words, u, w, { px, colour, align, weight })
 */
export class Tape extends Drawing {
  constructor(canvas, options = {}) { super(canvas); Object.assign(this, { vertical: false, head: .32, seconds: 8, flag: 5.4, real: false, overlay: null }, options) }

  draw(player, v) {
    const { ctx, mm, vertical } = this, W = this.canvas.width, H = this.canvas.height, c = colours()
    const length = vertical ? H : W, size = vertical ? W : H, now = length * this.head
    // Pixels for one second of track. A faster tempo brings the beats closer together.
    const scale = length / this.seconds / (1 + v.tempo), before = now / scale, after = (length - now) / scale
    const along = () => vertical ? ctx.setTransform(0, -1, 1, 0, 0, H) : ctx.setTransform(1, 0, 0, 1, 0, 0)
    const u = (s) => now + s * scale
    const text = (words, at, w, { px = 3.4 * mm, colour = c.ink, align = 'left', weight = 700 } = {}) => {
      ctx.setTransform(1, 0, 0, 1, 0, 0)
      ctx.font = `${weight} ${px}px ${c.font}`; ctx.fillStyle = colour; ctx.textAlign = align; ctx.textBaseline = 'middle'
      if (vertical) ctx.fillText(words, w, H - at); else ctx.fillText(words, at, w)
      along()
    }
    ctx.setTransform(1, 0, 0, 1, 0, 0); ctx.globalAlpha = 1
    ctx.fillStyle = c.ground; ctx.fillRect(0, 0, W, H)
    along()
    // Flags lie above a waveform that goes sideways, and on the left of one that falls.
    const pieces = this.real ? [{ from: -before, to: after, place: v.place - before, lap: false }] : player.tape(v, before, after), top = this.flag * mm * (vertical ? 1.5 : 1)
    const map = this.map = { u, size, length, now, scale, top, middle: top + (size - top) / 2, half: (size - top) / 2 * .94, mm, v, pieces, text, colours: c }

    const loop = loopOf(v), parts = []
    if (loop?.length > 0) for (const p of pieces) {
      const from = Math.max(p.from, p.from + loop.start - p.place), to = Math.min(p.to, p.from + loop.start + loop.length - p.place)
      if (to > from) parts.push({ from, to, starts: Math.abs(p.place + from - p.from - loop.start) < 1e-4, ends: Math.abs(p.place + to - p.from - loop.start - loop.length) < 1e-4 })
    }
    ctx.fillStyle = c.loop; ctx.globalAlpha = (v.loop ? .2 : .1) * (this.real ? 1.7 : 1)
    for (const p of parts) ctx.fillRect(u(p.from), 0, u(p.to) - u(p.from), size)
    ctx.globalAlpha = 1

    const lines = beatLines(player, v, map)
    if (!this.real) for (const l of lines) if (!l.first && lines.near > 1.6 * mm) { ctx.fillStyle = c.quiet; ctx.globalAlpha = .5; ctx.fillRect(l.at - mm * .1, top, mm * .2, size - top) }
    ctx.globalAlpha = 1
    waves(ctx, player, map)
    // What you have heard is a little darker than what comes.
    ctx.fillStyle = c.ground; ctx.globalAlpha = .42; ctx.fillRect(0, 0, now, size); ctx.globalAlpha = 1
    if (this.real) this.#marks(player, v, map, lines); else this.#bars(player, v, map, lines)

    const edge = Math.max(2, .7 * mm), rail = 1.5 * mm, on = Boolean(v.loop)
    ctx.fillStyle = c.loop
    // As on a CDJ: colour over the loop, a triangle at its start, and no lines.
    if (this.real) for (const p of parts) {
      const a = u(p.from), b = u(p.to), r = 2.2 * mm
      ctx.globalAlpha = on ? .3 : .14; ctx.fillRect(a, 0, b - a, size); ctx.globalAlpha = 1
      if (p.starts) for (const [w, tip] of [[0, r * 1.5], [size, size - r * 1.5]]) { ctx.beginPath(); ctx.moveTo(a - r, w); ctx.lineTo(a + r, w); ctx.lineTo(a, tip); ctx.fill() }
    }
    else for (const p of parts) {
      const a = u(p.from), b = u(p.to), tiny = b - a < edge * 3
      ctx.fillRect(a, size - rail, b - a, rail)
      ctx.fillRect(a, top, b - a, on ? rail : rail / 3)
      // The edge stands before the beat, so that it never covers the red line of a first beat.
      if (p.starts) ctx.fillRect(tiny ? a : a - edge - .31 * mm, top, tiny ? 1 : edge, size - top)
      // Between two laps, one edge is enough.
      if (p.ends && !tiny && on && !parts.some((q) => q.starts && Math.abs(q.from - p.to) < 1e-3)) ctx.fillRect(b - edge, top, edge, size - top)
      // The end that Loop out would make: a broken line.
      if (p.ends && !tiny && !on) for (let w = top; w < size; w += 3 * mm) ctx.fillRect(b - edge, w, edge, 1.8 * mm)
    }
    if (!v.loop) for (const at of seenAt(pieces, v.cue, u)) {
      ctx.fillStyle = c.cue
      ctx.beginPath(); ctx.moveTo(at, size - 3.4 * mm); ctx.lineTo(at + 2.2 * mm, size); ctx.lineTo(at - 2.2 * mm, size); ctx.fill()
      ctx.fillRect(at - mm * .15, top, mm * .3, size - top)
    }

    const line = Math.max(2, .55 * mm)
    ctx.fillStyle = c.ground; ctx.fillRect(now - line * 1.4, 0, line * 2.8, size)
    ctx.fillStyle = c.head; ctx.fillRect(now - line / 2, 0, line, size)
    for (const [w, tip] of [[0, 2.6 * mm], [size, size - 2.6 * mm]]) { ctx.beginPath(); ctx.moveTo(now - 2 * mm, w); ctx.lineTo(now + 2 * mm, w); ctx.lineTo(now, tip); ctx.fill() }
    this.overlay?.(ctx, map)
    ctx.setTransform(1, 0, 0, 1, 0, 0)
  }

  /** Short marks at both edges, red for the first beat of a bar. Close up, the red ones go right through. Broken when it isn't certain. */
  #marks(player, v, { size, mm }, lines) {
    const { ctx } = this, c = colours(), firm = v.grid === 'sure' || v.grid === 'set', near = lines.near
    for (const l of lines) {
      if (!l.first && near < 1.5 * mm) continue
      const tall = (l.first ? 3.4 : 2.2) * mm, wide = Math.max(2, (l.first ? .5 : .28) * mm)
      ctx.fillStyle = l.first ? c.first : c.ink
      ctx.globalAlpha = l.first ? 1 : .75
      ctx.fillRect(l.at - wide / 2, 0, wide, tall); ctx.fillRect(l.at - wide / 2, size - tall, wide, tall)
      if (!l.first || near * 4 < 6 * mm) continue
      ctx.globalAlpha = firm ? .55 : 1
      if (firm) ctx.fillRect(l.at - wide / 2, 0, wide, size); else for (let w = tall; w < size; w += 3.4 * mm) ctx.fillRect(l.at - wide / 2, w, wide, 1.6 * mm)
    }
    ctx.globalAlpha = 1
  }

  /** The first beat of each bar: a thick red line from edge to edge, with a flag. Broken and hollow when it isn't certain. */
  #bars(player, v, { size, top, mm, text }, lines) {
    const { ctx, vertical } = this, c = colours(), firm = v.grid === 'sure' || v.grid === 'set', width = Math.max(2, .62 * mm), crowded = lines.near * 4 < 9 * mm
    for (const l of lines) {
      if (!l.first) continue
      ctx.fillStyle = ctx.strokeStyle = c.first
      if (firm) ctx.fillRect(l.at - width / 2, 0, width, size)
      else for (let w = top; w < size; w += 3.4 * mm) ctx.fillRect(l.at - width / 2, w, width, 1.7 * mm)
      if (!top || crowded && l.bar % 4 !== 1) continue
      const words = firm ? String(l.bar) : '1?', wide = Math.max(4.6, 1.8 + words.length * 2.4) * mm, tall = this.flag * mm * .92
      const [along, across] = vertical ? [tall, Math.min(wide, top)] : [wide, tall]
      ctx.beginPath(); ctx.rect(l.at, 0, along, across)
      if (firm) ctx.fill(); else { ctx.lineWidth = Math.max(1.5, mm * .3); ctx.stroke() }
      text(words, l.at + along / 2, across / 2, { px: tall * .8, colour: firm ? c.firstInk : c.first, align: 'center' })
    }
    if (firm || !player.check) return
    // Where the track itself changes. On a right grid, these sit on the red lines.
    const changes = new Set(player.check.places), r = 1.9 * mm
    ctx.fillStyle = c.ink
    for (const { n, at } of lines) if (changes.has(n)) {
      ctx.beginPath(); ctx.moveTo(at, size - 2 * r - mm); ctx.lineTo(at + r, size - r - mm); ctx.lineTo(at, size - mm); ctx.lineTo(at - r, size - r - mm); ctx.fill()
      ctx.fillRect(at - mm * .2, top, mm * .4, size - top)
    }
  }
}

/** Draws the sound itself: low, middle and high notes over each other. `map` is what `Tape` makes. */
export function waves(ctx, player, { pieces, u, scale, middle, half, size }) {
  const c = colours(), { data, ready } = player.bands, step = Math.max(1, Math.ceil(COLUMNS / scale))
  for (const p of pieces) {
    // Steps belong to the track, so a peak keeps its height while it moves.
    const from = Math.floor(p.place * COLUMNS / step) - 1, to = Math.ceil((p.place + p.to - p.from) * COLUMNS / step) + 1
    const at = (i) => u(p.from + (i + .5) * step / COLUMNS - p.place)
    ctx.save(); ctx.beginPath(); ctx.rect(u(p.from), 0, u(p.to) - u(p.from), size); ctx.clip()
    for (const [band, colour, tall] of BANDS) {
      const up = []
      for (let i = from; i <= to; i++) {
        let high = 0
        for (let k = Math.max(0, i * step), end = Math.min(ready, (i + 1) * step); k < end; k++) if (data[k * 3 + band] > high) high = data[k * 3 + band]
        up.push(high / 255 * half * tall + .5)
      }
      ctx.beginPath()
      for (let i = from; i <= to; i++) ctx.lineTo(at(i), middle - up[i - from])
      for (let i = to; i >= from; i--) ctx.lineTo(at(i), middle + up[i - from])
      ctx.fillStyle = c[colour]; ctx.fill()
    }
    ctx.restore()
  }
}

/** Every beat that can be seen, with its place on the canvas. `near`: the distance between two beats. */
export function beatLines(player, v, { pieces, u, scale }) {
  const out = []
  pieces.forEach((p, i) => {
    // Between two pieces the place jumps. The beat at the end of the first one was never heard, the one at the start of the next was.
    const near = .02 / player.beat, from = Math.max(0, Math.ceil(player.beatAt(p.place) - (i ? near : 1e-4))), to = player.beatAt(Math.min(p.place + p.to - p.from, v.length)) - (pieces[i + 1] ? near : 1e-4)
    for (let n = from; n <= to; n++) { const { bar, beat } = player.barOf(n); out.push({ n, bar, first: beat === 1, at: u(p.from + player.placeOf(n) - p.place) }) }
  })
  out.near = player.beat * scale
  return out
}

const BANDS = [[0, 'low', 1], [1, 'mid', .8], [2, 'high', .62]]
/** Where a moment of the track can be seen on the canvas. In a loop that can be more than once. */
const seenAt = (pieces, place, u) => pieces.filter((p) => place >= p.place - 1e-6 && place < p.place + p.to - p.from).map((p) => u(p.from + place - p.place))

/** The whole track, with the place, the loop and the cue point. `changes`: also shows where the track changes. */
export class Whole extends Drawing {
  constructor(canvas, options = {}) { super(canvas); Object.assign(this, { vertical: false, changes: false }, options); this.sheet = document.createElement('canvas') }

  draw(player, v) {
    const { ctx, mm, vertical } = this, W = this.canvas.width, H = this.canvas.height, length = vertical ? H : W, size = vertical ? W : H, c = colours()
    if (this.changed || this.of !== player.serial || this.ready !== player.bands.ready) {
      this.changed = false; this.of = player.serial; this.ready = player.bands.ready
      this.#sheet(player, length, size, c)
    }
    ctx.setTransform(1, 0, 0, 1, 0, 0); ctx.fillStyle = c.ground; ctx.fillRect(0, 0, W, H)
    if (vertical) ctx.setTransform(0, -1, 1, 0, 0, H)
    const u = (place) => place / v.length * length, now = u(v.place), loop = loopOf(v)
    ctx.drawImage(this.sheet, 0, 0)
    ctx.fillStyle = c.ground; ctx.globalAlpha = .66; ctx.fillRect(0, 0, now, size); ctx.globalAlpha = 1
    if (loop) {
      const at = u(loop.start), wide = Math.max(1.4 * mm, u(loop.length))
      ctx.fillStyle = c.loop; ctx.globalAlpha = v.loop ? .55 : .3; ctx.fillRect(at, 0, wide, size)
      ctx.globalAlpha = 1; ctx.fillRect(at, 0, wide, mm); ctx.fillRect(at, size - mm, wide, mm)
    }
    const tip = (at, w, tall, colour) => { ctx.fillStyle = colour; ctx.beginPath(); ctx.moveTo(at - mm, w); ctx.lineTo(at + mm, w); ctx.lineTo(at, w + tall); ctx.fill() }
    if (this.changes) for (const beat of player.check?.places ?? []) tip(u(player.placeOf(beat)), 0, 1.6 * mm, c.ink)
    tip(u(v.cue), size, -2 * mm, c.cue)
    if (v.ghost !== null) { ctx.fillStyle = c.quiet; ctx.fillRect(u(v.ghost) - .2 * mm, 0, .4 * mm, size) }
    ctx.fillStyle = c.head; ctx.fillRect(now - .35 * mm, 0, .7 * mm, size)
    ctx.setTransform(1, 0, 0, 1, 0, 0)
  }

  #sheet(player, length, size, c) {
    this.sheet.width = length; this.sheet.height = size
    const s = this.sheet.getContext('2d'), { data, count, ready } = player.bands, per = count / length
    for (const [band, colour, tall] of BANDS) {
      s.fillStyle = c[colour]; s.beginPath(); s.moveTo(0, size)
      for (let x = 0; x < length; x++) {
        let sum = 0, n = 0
        for (let k = Math.floor(x * per), end = Math.min(ready, Math.ceil((x + 1) * per)); k < end; k += 2) { sum += data[k * 3 + band] ** 2; n++ }
        s.lineTo(x + .5, size - Math.sqrt(n ? sum / n : 0) / 255 * size * tall * 1.25)
      }
      s.lineTo(length, size); s.fill()
    }
  }
}

/** The small waveform of a row in a list. Give it what `shape` of library.js makes. */
export function mini(canvas, shape) {
  const dpr = window.devicePixelRatio || 1, w = canvas.width = Math.round(canvas.clientWidth * dpr), h = canvas.height = Math.round(canvas.clientHeight * dpr)
  if (!w || !h) return
  const ctx = canvas.getContext('2d'), c = colours(), step = w / shape.length
  shape.forEach((s, i) => {
    ctx.fillStyle = c.low; ctx.fillRect(i * step, h - s.low * h, step * .78, s.low * h)
    ctx.fillStyle = c.high; ctx.fillRect(i * step, h - s.high * h, step * .78, s.high * h)
  })
}
