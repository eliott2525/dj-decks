// First sketch, to be replaced.
import { beatLines, colours, Drawing, loopOf, waves } from '../core/wave.js'
export class Track extends Drawing {
  constructor(canvas) { super(canvas); this.seconds = 12 }
  draw(player, v) {
    const { ctx, mm } = this, W = this.canvas.width, H = this.canvas.height, c = colours(), now = this.now = W / 2, scale = W / this.seconds / (1 + v.tempo)
    const u = (s) => now + s * scale, map = { pieces: [{ from: -now / scale, to: now / scale, place: v.place - now / scale }], u, scale, middle: H / 2, half: H / 2 - 5 * mm, size: H }
    ctx.fillStyle = c.ground; ctx.fillRect(0, 0, W, H)
    const loop = loopOf(v); this.zone = loop && { from: u(loop.start - v.place), to: u(loop.start + loop.length - v.place), on: Boolean(v.loop) }
    if (loop) { ctx.fillStyle = c.loop; ctx.globalAlpha = .3; ctx.fillRect(this.zone.from, 0, this.zone.to - this.zone.from, H); ctx.globalAlpha = 1 }
    waves(ctx, player, map)
    for (const l of beatLines(player, v, map)) { ctx.fillStyle = l.first ? c.first : c.ink; ctx.fillRect(l.at - 1, 0, 2, 3 * mm); ctx.fillRect(l.at - 1, H - 3 * mm, 2, 3 * mm) }
    ctx.fillStyle = c.head; ctx.fillRect(now - 1.5, 0, 3, H)
  }
}
export class Meter extends Drawing {
  draw(player, v, seconds) {
    const { ctx, mm } = this, W = this.canvas.width, H = this.canvas.height, c = colours(), now = W / 2, scale = W / seconds / (1 + v.tempo), u = (s) => now + s * scale
    ctx.fillStyle = c.ground; ctx.fillRect(0, 0, W, H)
    for (const l of beatLines(player, v, { pieces: [{ from: -now / scale, to: now / scale, place: v.place - now / scale }], u, scale })) { ctx.fillStyle = l.first ? c.first : c.ink; ctx.fillRect(l.at - 1, l.first ? 0 : H / 2, 2, H) }
  }
}
