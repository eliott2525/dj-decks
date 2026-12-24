// Draws the players from above and from the side, as SVG in real millimetres. Every line comes from the model.
import { P } from '../designs/body.js'
import { CARD, HAND, handOutline } from '../kit/beside.js'
const RAD = Math.PI / 180, n = (v) => +v.toFixed(2)
const path = (points) => `M${points.map(([x, y]) => `${n(x)} ${n(y)}`).join('L')}Z`
const svg = (w, h, x, y, body, label) => `<svg viewBox="${n(x)} ${n(y)} ${n(w)} ${n(h)}" style="--w:${n(w)}" role="img" aria-label="${label}">${body}</svg>`
/** A word in the middle of a drawing. It is HTML, so it keeps its size when the drawing gets smaller. */
const tag = (x, y, words, cls = '') => `<span class="tag ${cls}" style="left:${n(x * 100)}%;top:${n(y * 100)}%">${words}</span>`

/** One player from above. */
export function above(design) {
  const { faces, sheets, size } = design.build(), { w, deep = size.d } = design.params, out = []
  let wheel
  for (const face of faces.filter((f) => f.id.startsWith('player'))) {
    const s = /screen$/.test(face.id) ? sheets.screen : sheets.field, c = Math.cos(s.tilt * RAD), Z = (z) => s.z + z * c
    out.push(`<path class="metal" d="${path(face.outline.map(([x, z]) => [x, Z(z)]))}"/>`)
    for (const f of face.fit) {
      if (f.shape === 'round') {
        const round = (r, cls) => `<ellipse class="${cls}" cx="${n(f.x)}" cy="${n(Z(f.z))}" rx="${n(r)}" ry="${n(r * c)}"/>`
        if (f.kind === 'wheel') { wheel = [f.x, Z(f.z)]; out.push(round(f.r, 'wheel'), round(design.params.disc / 2, 'top')) } else out.push(round(f.r, f.id === 'loop-size' ? 'loop' : f.kind))
        continue
      }
      const box = (bw, bd, cls, r = 0, x = f.x, z = f.z) => `<rect class="${cls}" x="${n(x - bw / 2)}" y="${n(Z(z) - (bd * c) / 2)}" width="${n(bw)}" height="${n(bd * c)}" rx="${r}"/>`
      if (f.kind === 'slider') { const { travel, cap } = design.params.tempo; out.push(box(3, travel + 5, 'way', 1.5), box(cap.w, cap.l, 'cap', 1.5)) }
      else if (f.kind === 'screen') { const { aw, ah } = design.params.screen; out.push(box(f.w, f.d, 'glass', 3), box(aw, ah, 'lit')) }
      else out.push(box(f.w, f.d, f.kind, f.kind === 'key' ? 4 : 1))
    }
  }
  return svg(w, deep, -w / 2, -deep / 2, out.join(''), `One player with a wheel of ${design.wheel} mm, from above`) + tag((wheel[0] + w / 2) / w, (wheel[1] + deep / 2) / deep, `${design.wheel} mm`)
}
/** Only an outline: a player from a club. */
export function club({ width: w, depth: d }, wheel) {
  const y = d - wheel / 2 - 52
  return svg(w, d, 0, 0, `<rect class="dash" x="0.8" y="0.8" width="${w - 1.6}" height="${d - 1.6}" rx="8"/><circle class="dash" cx="${w / 2}" cy="${y}" r="${wheel / 2}"/>`, 'The outline of a big club player') + tag(0.5, y / d, `${wheel} mm`)
}
/** The hand, with the card above its fingers. */
export function scale() {
  const hand = handOutline(), xs = hand.map((p) => p[0]), x = Math.min(...xs), w = Math.max(...xs) - x, top = -HAND.length / 2 - 24 - CARD.d
  return svg(w + 2, HAND.length / 2 - top + 2, x - 1, top - 1, `<path class="hand" d="${path(hand)}"/><rect class="card" x="${n(x + (w - CARD.w) / 2)}" y="${top}" width="${CARD.w}" height="${CARD.d}" rx="${CARD.r}"/>`, 'A hand and a bank card')
}

/** The box from the side, cut open: the front is on the left. */
export function side(design) {
  const { profile, sheets, size, inside } = design.build(), pi = inside['player-screen'][0], p = design.params, half = size.d / 2, X = (z) => half - z, high = size.h + 20, Y = (y) => high - y
  /** A block on or under a sheet: from `a` to `b` along it, between two heights square to it. */
  const block = (s, a, b, low, up, cls, r) => {
    const c = Math.cos(s.tilt * RAD), k = Math.sin(s.tilt * RAD), at = (z, y) => [X(s.z + y * k + z * c), Y(s.y + y * c - z * k)]
    return `<path class="${cls}" d="${path([at(a, up), at(b, up), at(b, low), at(a, low)])}"${r ? ` stroke-linejoin="round"` : ''}/>`
  }
  const { field, screen } = sheets, S = p.screen, half_ = (v) => [-v / 2, v / 2], tilt = (s) => `${s.tilt}°`
  const spot = (s, z, y) => { const c = Math.cos(s.tilt * RAD), k = Math.sin(s.tilt * RAD); return [X(s.z + y * k + z * c) / size.d, Y(s.y + y * c - z * k) / high] }
  const body = [
    `<path class="hull" d="${path(profile.map(([z, y]) => [X(z), Y(y)]))}"/>`,
    block(screen, pi.z - pi.d / 2, pi.z + pi.d / 2, -pi.top - pi.h, -pi.top, 'pi'), block(screen, ...half_(S.d), -S.deep, 0, 'glass'),
    block(screen, -screen.d / 2, -S.d / 2, -4, 0, 'metal'), block(screen, S.d / 2, screen.d / 2, -4, 0, 'metal'),
    block(field, -p.r, p.r, -4, P.wheel.high, 'wheel'), block(field, -field.d / 2, -p.r - 1, -4, 0, 'metal'), block(field, p.r + 1, field.d / 2, -4, 0, 'metal'),
    `<path class="table" d="M0 ${high - 0.5}H${n(size.d)}"/>`,
  ]
  return svg(size.d, high, 0, 0, body.join(''), 'One player from the side, cut open') + tag(...spot(field, 0, 24), `Front sheet, ${tilt(field)}`) + tag(...spot(screen, 4, 32), `Back sheet, ${tilt(screen)}`, 'lean') + tag(...spot(screen, 14, -pi.top - pi.h - 13), 'Computer')
}
