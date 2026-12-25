// The moving waveform of the third round, and the beats of the other player on top of it.
// The picture is always one unbroken stretch of the track, in its own order, with the line of now in the middle. A loop is one coloured
// zone where it lies. At its end the picture goes back with the sound: the line is on the first beat again, and what comes after the
// loop stays in view on the right.
import { beatLines, colours, Drawing, loopOf, waves } from '../core/wave.js'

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

/**
 * Where the loop lies on the canvas, or null when none of it is in view. Never more than one.
 *   on      the loop is on     open   only Loop in was pressed: the end isn't fixed yet     free   and it isn't on a beat either, but always at the line
 *   starts, ends   that end of the loop is really in view, and isn't only the edge of the canvas
 */
export function zoneOf(v, { width, x }) {
  const loop = loopOf(v)
  if (!loop) return null
  const a = x(loop.start), b = x(loop.start + loop.length)
  if (b < 0 || a > width) return null
  return { from: Math.max(0, a), to: Math.min(width, b), on: Boolean(v.loop), open: !v.loop, free: !v.loop && v.would.beats === null, starts: a >= 0, ends: b <= width }
}

/** The sizes of a beat mark in pixels. Both rows use the same, so that two marks in time make one straight stroke. */
const marks = (mm) => ({ white: Math.max(2, Math.round(.3 * mm)), red: Math.max(3, Math.round(.7 * mm)), hollow: Math.max(6, Math.round(1.3 * mm)), wall: Math.max(1.5, .34 * mm) })
/** Marks aren't rounded to whole pixels. Rounding could put two beats that are in time one pixel apart. */
function mark(ctx, l, y, tall, m, firm, c, alpha) {
  if (!l.first) { ctx.globalAlpha = alpha; ctx.fillStyle = c.ink; ctx.fillRect(l.at - m.white / 2, y, m.white, tall); ctx.globalAlpha = 1; return }
  ctx.fillStyle = c.first
  if (firm) { ctx.fillRect(l.at - m.red / 2, y, m.red, tall); return }
  // Not certain: only the outline.
  const a = l.at - m.hollow / 2, b = l.at + m.hollow / 2
  ctx.fillRect(a, y, m.wall, tall); ctx.fillRect(b - m.wall, y, m.wall, tall); ctx.fillRect(a, y, m.hollow, m.wall); ctx.fillRect(a, y + tall - m.wall, m.hollow, m.wall)
}
const sure = (v) => v.grid === 'sure' || v.grid === 'set'
/** From far away the white marks fade out, before they become a grey band that hides the red ones. */
const fade = (near, mm) => Math.max(0, Math.min(1, (near / mm - .9) / .7))

/** The line of now: half its width, and the dark border on each side. */
const lineOf = (mm) => ({ half: Math.max(1, Math.round(.3 * mm)), dark: Math.max(1, Math.round(.4 * mm)) })
function line(ctx, now, height, mm, c) {
  const { half, dark } = lineOf(mm)
  ctx.fillStyle = c.ground; ctx.fillRect(now - half - dark, 0, 2 * (half + dark), height)
  ctx.fillStyle = c.head; ctx.fillRect(now - half, 0, 2 * half, height)
}
function triangle(ctx, ax, ay, bx, by, cx, cy) { ctx.beginPath(); ctx.moveTo(ax, ay); ctx.lineTo(bx, by); ctx.lineTo(cx, cy); ctx.fill() }

export class Track extends Drawing {
  constructor(canvas) { super(canvas); this.seconds = 12; this.zone = null; this.now = 0 }

  draw(player, v) {
    const { ctx, mm } = this, W = this.canvas.width, H = this.canvas.height, c = colours(), map = stretch(v, W, this.seconds)
    const zone = this.zone = zoneOf(v, map), now = this.now = map.now, lines = beatLines(player, v, map), m = marks(mm), firm = sure(v)
    // The rows of marks: 5 mm on the big waveform, 2.2 on the low one above a list.
    const red = Math.max(2.2 * mm, Math.min(5 * mm, H * .085)), white = red * .55, top = red + Math.min(1.2 * mm, H * .03), bottom = H - top
    map.size = H; map.middle = H / 2; map.half = (bottom - top) / 2 * this.#gain(player)

    // From front to back: the sound, then what lies behind it. So the past can get darker without a dark loop.
    ctx.globalAlpha = 1; ctx.clearRect(0, 0, W, H)
    waves(ctx, player, map)
    ctx.globalCompositeOperation = 'source-atop'
    // In a loop the sound itself turns amber. Grey waves on an amber ground look brown.
    if (zone) { ctx.fillStyle = c.loop; ctx.globalAlpha = zone.on ? .55 : .25; ctx.fillRect(zone.from, 0, zone.to - zone.from, H) }
    ctx.fillStyle = c.ground; ctx.globalAlpha = .32; ctx.fillRect(0, 0, now, H)
    ctx.globalCompositeOperation = 'destination-over'
    if (zone) { ctx.fillStyle = c.loop; ctx.globalAlpha = zone.on ? .2 : .1; ctx.fillRect(zone.from, 0, zone.to - zone.from, H) }
    ctx.globalAlpha = 1; ctx.fillStyle = c.ground; ctx.fillRect(0, 0, W, H)
    ctx.globalCompositeOperation = 'source-over'

    if (zone) this.#edges(zone, now, top, bottom, H, c)
    const seen = (place) => { const x = map.x(place); return x >= -2 * mm && x <= W + 2 * mm ? x : null }
    const ghost = v.ghost === null ? null : seen(v.ghost)
    if (ghost !== null) {
      ctx.fillStyle = c.quiet
      for (let y = top; y < bottom; y += 2 * mm) ctx.fillRect(ghost - .15 * mm, y, .3 * mm, mm)
      triangle(ctx, ghost - 1.3 * mm, top, ghost + 1.3 * mm, top, ghost, top + 1.8 * mm)
    }
    // The cue point hides in a loop, which often starts on it.
    const cue = seen(v.cue), r = Math.min(1.9 * mm, H * .08)
    if (cue !== null && !(zone && cue > zone.from - mm && cue < zone.to + mm)) { ctx.fillStyle = c.cue; triangle(ctx, cue - r, bottom, cue + r, bottom, cue, bottom - r * 1.5) }

    const alpha = fade(lines.near, mm), through = lines.near * 4 > 9 * mm
    for (const l of lines) {
      if (!l.first && !alpha) continue
      const tall = l.first ? red : white
      if (l.first && through) {
        ctx.fillStyle = c.first; ctx.globalAlpha = .5
        const thin = Math.max(1, .22 * mm)
        if (firm) ctx.fillRect(l.at - thin / 2, red, thin, H - 2 * red); else for (let y = top; y < bottom; y += 3.2 * mm) ctx.fillRect(l.at - thin / 2, y, thin, 1.4 * mm)
        ctx.globalAlpha = 1
      }
      mark(ctx, l, 0, tall, m, firm, c, alpha); mark(ctx, l, H - tall, tall, m, firm, c, alpha)
    }
    line(ctx, now, H, mm, c)
  }

  /** The edges stand outside the loop, so that they take nothing away from it. */
  #edges({ from, to, on, free, starts, ends }, now, top, bottom, H, c) {
    const { ctx, mm } = this, wide = Math.max(2, .8 * mm), r = Math.min(3 * mm, (bottom - top) * .16, (to - from) / 2), clear = lineOf(mm).half + lineOf(mm).dark
    // A loop that is shorter than the line of now is wide would hide behind it. Its edges stand right beside the line.
    if (to - from < 3 * mm && from < now + clear && to > now - clear) { from = Math.min(from, now - clear); to = Math.max(to, now + clear) }
    // Without quantize the open end is always at the line. It stands beside it, or nobody would see it. With quantize it is on a beat,
    // and there it stays while the line goes over it.
    if (free) to = Math.max(to, now + clear)
    ctx.fillStyle = c.loop
    if (starts) {
      ctx.fillRect(from - wide, 0, wide, H)
      triangle(ctx, from, top, from + r, top, from, top + r); triangle(ctx, from, bottom, from + r, bottom, from, bottom - r)
    }
    if (ends && on) ctx.fillRect(to, 0, wide, H)
    // The end that Loop out would make: a broken line.
    if (ends && !on) for (let y = 0; y < H; y += 3 * mm) ctx.fillRect(to, y, wide, 1.6 * mm)
  }

  /** Makes the loudest moment of the track as tall as the room for it. Looks only at what came in since the last picture. */
  #gain(player) {
    const { data, ready } = player.bands
    if (this.of !== data) { this.of = data; this.read = 0; this.peak = 90 }
    // The middle and high notes are drawn at .8 and .62 of the height of the low ones.
    for (let i = this.read * 3; i < ready * 3; i += 3) this.peak = Math.max(this.peak, data[i], data[i + 1] * .8, data[i + 2] * .62)
    this.read = ready
    return 255 / this.peak
  }
}

/** The beats of the other player, at the same scale. Its marks stand on the lower edge, ours hang right under it: in time, two make one straight stroke. */
export class Meter extends Drawing {
  draw(player, v, seconds) {
    const { ctx, mm } = this, W = this.canvas.width, H = this.canvas.height, c = colours(), map = stretch(v, W, seconds), m = marks(mm), firm = sure(v)
    const lines = beatLines(player, v, map), red = Math.min(5 * mm, H * .78), white = red * .55, alpha = fade(lines.near, mm)
    ctx.globalAlpha = 1; ctx.fillStyle = c.ground; ctx.fillRect(0, 0, W, H)
    for (const l of lines) if (l.first || alpha) { const tall = l.first ? red : white; mark(ctx, l, H - tall, tall, m, firm, c, alpha) }
    line(ctx, map.now, H, mm, c)
  }
}
