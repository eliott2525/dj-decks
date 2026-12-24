// The moving waveform, the beats of both players above it, and the whole track. Laid out like a CDJ-3000 (manual, page 21).
// The picture is always one unbroken stretch of the track with the line of now in the middle. A loop is one coloured zone where it
// lies. At its end the picture goes back with the sound, so what comes after the loop stays in view on the right.
import { beatLines, colours, Drawing, loopOf, waves } from '../core/wave.js'
import { COLUMNS } from '../core/player.js'
import { masterOf, unit } from './parts.js'

/**
 * Which part of the track is on a canvas of `width` pixels when `seconds` of music fit on it.
 *   now     the line of now     scale   pixels for one second of track. A faster tempo brings the beats closer together
 *   u(s)    from seconds after now to pixels     x(place)   from a place in the track to pixels
 *   pieces  the one piece to draw, in the shape that core/wave.js wants. It stops where the track stops
 */
export function stretch(v, width, seconds) {
  const now = Math.round(width / 2), scale = width / seconds / (1 + v.tempo), u = (s) => now + s * scale
  const from = Math.max(-now / scale, -v.place), to = Math.min((width - now) / scale, v.length - v.place)
  return { width, now, scale, u, x: (place) => u(place - v.place), pieces: to > from ? [{ from, to, place: v.place + from }] : [] }
}

/** Where the loop lies on the canvas, or null when none of it is in view. `on`: it runs. Otherwise only Loop in was pressed. */
export function zoneOf(v, { width, x }) {
  const loop = loopOf(v)
  if (!loop) return null
  const a = x(loop.start), b = x(loop.start + loop.length)
  if (b < 0 || a > width) return null
  return { from: Math.max(0, a), to: Math.min(width, b), on: Boolean(v.loop), starts: a >= 0, ends: b <= width }
}

function triangle(ctx, ax, ay, bx, by, cx, cy) { ctx.beginPath(); ctx.moveTo(ax, ay); ctx.lineTo(bx, by); ctx.lineTo(cx, cy); ctx.fill() }
/** The short marks at the edge: white for a beat, red for the first beat of a bar. Always the same two, whatever the analysis thinks of itself. */
const RED = { wide: 3, tall: 17 }, WHITE = { wide: 2, tall: 11 }
/** From far away the white marks go, before they become a grey band. */
const seen = (near, u) => Math.max(0, Math.min(1, (near / u - 6) / 6))
const RULER = 34

export class Track extends Drawing {
  constructor(canvas) { super(canvas); this.seconds = 33; this.zone = null; this.now = 0 }

  draw(player, v) {
    const { ctx } = this, k = unit(this.canvas), W = this.canvas.width, all = this.canvas.height, H = all - RULER * k, c = colours(), map = stretch(v, W, this.seconds)
    const zone = this.zone = zoneOf(v, map), now = this.now = map.now, lines = beatLines(player, v, map), top = 23 * k
    map.size = H; map.middle = H / 2; map.half = (H / 2 - top) / this.#peak(player) * 255
    ctx.globalAlpha = 1; ctx.clearRect(0, 0, W, all)
    waves(ctx, player, map)
    if (zone) {
      ctx.fillStyle = c.loop
      ctx.globalCompositeOperation = 'source-atop'; ctx.globalAlpha = zone.on ? .6 : .3; ctx.fillRect(zone.from, 0, zone.to - zone.from, H)
      ctx.globalCompositeOperation = 'destination-over'; ctx.globalAlpha = zone.on ? .24 : .12; ctx.fillRect(zone.from, top, zone.to - zone.from, H - 2 * top)
      ctx.globalCompositeOperation = 'source-over'; ctx.globalAlpha = 1
      if (zone.starts) triangle(ctx, zone.from, top, zone.from + 15 * k, top, zone.from, top + 20 * k)
    }

    const some = seen(lines.near, k)
    for (const l of lines) {
      const m = l.first ? RED : WHITE
      ctx.globalAlpha = l.first ? 1 : some * .8; ctx.fillStyle = l.first ? c.first : c.ink
      if (!l.first && !some) continue
      ctx.fillRect(l.at - m.wide * k / 2, 0, m.wide * k, m.tall * k); ctx.fillRect(l.at - m.wide * k / 2, H - m.tall * k, m.wide * k, m.tall * k)
    }
    ctx.globalAlpha = 1
    const at = (place) => { const x = map.x(place); return x >= -20 * k && x <= W + 20 * k ? x : null }
    const cue = at(v.cue)
    if (cue !== null) { ctx.fillStyle = c.cue; triangle(ctx, cue - 11 * k, H, cue + 11 * k, H, cue, H - 17 * k) }
    // Slip: where the track is really going on.
    const ghost = v.ghost === null ? null : at(v.ghost)
    if (ghost !== null) { ctx.fillStyle = c.quiet; for (let y = top; y < H - top; y += 12 * k) ctx.fillRect(ghost - k, y, 2 * k, 6 * k) }

    ctx.fillStyle = c.ground; ctx.fillRect(now - 4 * k, 0, 8 * k, H)
    ctx.fillStyle = c.head; ctx.fillRect(now - 1.5 * k, 0, 3 * k, H)
    // How many beats it is from now to there.
    ctx.fillStyle = c.quiet; ctx.font = `400 ${19 * k}px ${c.font}`; ctx.textAlign = 'center'; ctx.textBaseline = 'middle'
    let last = now + 26 * k
    for (const beats of [4, 8, 16, 32, 64]) { const x = now + beats * lines.near; if (x - last < 34 * k || x > W - 150 * k) continue; ctx.fillText(String(beats), x, H + 18 * k); last = x }
  }

  /** The loudest moment of the track fills the room. Looks only at what came in since the last picture. */
  #peak(player) {
    const { data, ready } = player.bands
    if (this.of !== data) { this.of = data; this.read = 0; this.peak = 90 }
    for (let i = this.read * 3; i < ready * 3; i += 3) this.peak = Math.max(this.peak, data[i], data[i + 1] * .8, data[i + 2] * .62)
    this.read = ready
    return this.peak
  }
}

/** The beats of both players on two lines, ten beats wide. Red over red: the bars are together. */
export class Meter extends Drawing {
  draw(player, v, t) {
    const { ctx } = this, k = unit(this.canvas), W = this.canvas.width, H = this.canvas.height, c = colours(), css = getComputedStyle(this.canvas), first = masterOf(t), mate = player.partner
    ctx.globalAlpha = 1; ctx.clearRect(0, 0, W, H)
    const row = (p, w, y) => {
      const map = stretch(w, W, 600 / v.bpm)
      for (const l of beatLines(p, w, map)) { ctx.fillStyle = l.first ? c.first : c.ink; const tall = (l.first ? 22 : 13) * k, wide = (l.first ? 3 : 2) * k; ctx.fillRect(l.at - wide / 2, y - tall, wide, tall) }
      ctx.fillStyle = css.getPropertyValue(p === first ? '--master' : '--pick'); ctx.fillRect(0, y, W, 4 * k)
    }
    if (mate) row(mate, mate.view(t), H * .42)
    row(player, v, mate ? H * .88 : H * .65)
    ctx.fillStyle = c.ground; ctx.fillRect(W / 2 - 4 * k, 0, 8 * k, H)
    ctx.fillStyle = c.head; ctx.fillRect(W / 2 - 1.5 * k, 0, 3 * k, H)
  }
}

/** The whole track. `scale`: with the minutes under it. What has been played is dark. */
export class Whole extends Drawing {
  constructor(canvas, scale) { super(canvas); this.scale = scale; this.sheet = document.createElement('canvas') }

  draw(player, v) {
    const { ctx } = this, k = unit(this.canvas), W = this.canvas.width, all = this.canvas.height, c = colours(), top = 16 * k, low = all - (this.scale ? 24 : 7) * k
    if (this.changed || this.of !== player.serial || this.ready !== player.bands.ready) { this.changed = false; this.of = player.serial; this.ready = player.bands.ready; this.#sheet(player, W, Math.max(1, Math.round(low - top)), c) }
    const x = (place) => place / v.length * W, now = x(v.place), loop = loopOf(v)
    ctx.globalAlpha = 1; ctx.clearRect(0, 0, W, all); ctx.drawImage(this.sheet, 0, top)
    if (loop) {
      const at = x(loop.start), wide = Math.max(5 * k, x(loop.length))
      ctx.fillStyle = c.loop; ctx.globalAlpha = v.loop ? .55 : .3; ctx.fillRect(at, top, wide, low - top); ctx.globalAlpha = 1; triangle(ctx, at - 7 * k, 2 * k, at + 7 * k, 2 * k, at, 13 * k)
    }
    ctx.fillStyle = c.ground; ctx.globalAlpha = .6; ctx.fillRect(0, top, now, low - top); ctx.globalAlpha = 1
    ctx.fillStyle = c.faint; ctx.fillRect(0, low + 2 * k, now, 4 * k); ctx.fillStyle = c.ink; ctx.fillRect(now, low + 2 * k, W - now, 4 * k)
    ctx.fillStyle = c.cue; triangle(ctx, x(v.cue) - 8 * k, 2 * k, x(v.cue) + 8 * k, 2 * k, x(v.cue), 14 * k)
    if (this.scale) {
      ctx.font = `400 ${15 * k}px ${c.font}`; ctx.textAlign = 'left'; ctx.textBaseline = 'middle'
      for (let m = 1; m * 60 < v.length; m++) { const at = x(v.length - m * 60); ctx.fillStyle = c.quiet; ctx.fillRect(at, low + 8 * k, 2 * k, 11 * k); ctx.fillText(`-${m}:00`, at + 6 * k, low + 15 * k) }
    }
    if (v.ghost !== null) { ctx.fillStyle = c.quiet; ctx.fillRect(x(v.ghost) - k, top, 2 * k, low - top) }
    ctx.fillStyle = c.head; ctx.fillRect(now - 2 * k, top - 6 * k, 4 * k, low - top + 12 * k)
  }

  #sheet(player, W, H, c) {
    this.sheet.width = W; this.sheet.height = H
    const s = this.sheet.getContext('2d'), { data, count, ready } = player.bands, per = count / W, step = COLUMNS > 200 ? 2 : 1
    // How loud each column is, and the loudest one fills the height.
    const bands = [[0, 'low', 1.25], [1, 'mid', .85], [2, 'high', .6]].map(([band, colour, tall]) => ({ colour, heights: Array.from({ length: W }, (_, x) => {
      let sum = 0, n = 0
      for (let i = Math.floor(x * per), end = Math.min(ready, Math.ceil((x + 1) * per)); i < end; i += step) { sum += data[i * 3 + band] ** 2; n++ }
      return Math.sqrt(n ? sum / n : 0) * tall
    }) }))
    const most = Math.max(60, ...bands.flatMap((b) => b.heights))
    for (const { colour, heights } of bands) { s.fillStyle = c[colour]; heights.forEach((h, x) => s.fillRect(x, H - h / most * H, 1, h / most * H)) }
  }
}
