// Markings as flat shapes: letters, lines, small symbols. Sizes are the height of a capital letter, in millimetres.
import { ShapePath, ShapeGeometry } from 'three'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import glyphs from './glyphs.json' with { type: 'json' }
import { circle, move, poly, rect, spin } from './shape.js'
import { flat } from './solid.js'

const cache = new Map()
function letter(font, ch) {
  const key = font + ch
  if (cache.has(key)) return cache.get(key)
  const [advance, commands] = glyphs[font].glyphs[ch] ?? glyphs[font].glyphs['?']
  let geometry = null
  if (commands.length) {
    const path = new ShapePath()
    for (const [type, ...n] of commands) {
      if (type === 'M') path.moveTo(...n)
      else if (type === 'L') path.lineTo(...n)
      else if (type === 'Q') path.quadraticCurveTo(...n)
      else if (type === 'C') path.bezierCurveTo(...n)
    }
    geometry = new ShapeGeometry(path.toShapes(true), 5)
    if (geometry.attributes.position.array[0] === undefined) geometry = null
    else geometry.rotateX(-Math.PI / 2)
  }
  cache.set(key, { advance, geometry })
  return cache.get(key)
}

export function text(string, { size = 2.2, font = 'hanken', align = 'center', track = 0, angle = 0 } = {}) {
  const k = size / glyphs[font].cap, parts = []
  let x = 0
  for (const ch of string) {
    const { advance, geometry } = letter(font, ch)
    if (geometry) parts.push(geometry.clone().scale(k, 1, k).translate(x, 0, 0))
    x += advance * k + track
  }
  const width = x - track
  const g = mergeGeometries(parts).translate(align === 'center' ? -width / 2 : align === 'right' ? -width : 0, 0, size / 2)
  g.userData.width = width
  return angle ? g.rotateY(angle) : g
}

export const line = (x1, z1, x2, z2, width = 0.25) => {
  const l = Math.hypot(x2 - x1, z2 - z1)
  return flat(move(spin(rect(l, width), Math.atan2(z2 - z1, x2 - x1)), (x1 + x2) / 2, (z1 + z2) / 2))
}

export const arc = (radius, from, to, width = 0.25, n = 48) => {
  const at = (r, a) => [Math.cos(a) * r, Math.sin(a) * r], out = []
  for (let i = 0; i <= n; i++) out.push(at(radius + width / 2, from + ((to - from) * i) / n))
  for (let i = n; i >= 0; i--) out.push(at(radius - width / 2, from + ((to - from) * i) / n))
  return flat(out)
}

/** Small symbols, `s` millimetres high. */
export const symbol = {
  play: (s) => flat(poly([[-s * 0.36, -s / 2], [s * 0.5, 0], [-s * 0.36, s / 2]], s * 0.06)),
  pause: (s) => mergeGeometries([flat(move(rect(s * 0.24, s, s * 0.04), -s * 0.24, 0)), flat(move(rect(s * 0.24, s, s * 0.04), s * 0.24, 0))]),
  playPause: (s) => mergeGeometries([symbol.play(s).translate(-s * 0.55, 0, 0), symbol.pause(s).translate(s * 0.6, 0, 0)]),
  dot: (s) => flat(circle(s / 2, 32)),
  ring: (s, w = s * 0.14) => flat(circle(s / 2, 40), [circle(s / 2 - w, 40)]),
  left: (s) => flat(poly([[s * 0.36, -s / 2], [s * 0.36, s / 2], [-s * 0.5, 0]], s * 0.06)),
  right: (s) => symbol.play(s),
  up: (s) => flat(poly([[-s / 2, s * 0.36], [0, -s * 0.5], [s / 2, s * 0.36]], s * 0.06)),
  back: (s) => mergeGeometries([line(-s * 0.4, 0, s * 0.5, 0, s * 0.13), line(-s * 0.45, 0, -s * 0.05, -s * 0.4, s * 0.13), line(-s * 0.45, 0, -s * 0.05, s * 0.4, s * 0.13)]),
  loop: (s, w = s * 0.13) => mergeGeometries([flat(rect(s * 1.5, s, s / 2), [rect(s * 1.5 - 2 * w, s - 2 * w, s / 2 - w)])]),
  in: (s, w = s * 0.14) => mergeGeometries([line(-s * 0.3, -s / 2, -s * 0.3, s / 2, w), line(-s * 0.3, -s / 2 + w / 2, s * 0.25, -s / 2 + w / 2, w), line(-s * 0.3, s / 2 - w / 2, s * 0.25, s / 2 - w / 2, w)]),
  out: (s, w) => symbol.in(s, w).rotateY(Math.PI),
  wave: (s) => mergeGeometries([0.35, 0.8, 1, 0.55, 0.9, 0.4].map((h, i) => flat(move(rect(s * 0.11, s * h, s * 0.05), (i - 2.5) * s * 0.24, 0)))),
  key: (s) => mergeGeometries([symbol.ring(s * 0.55, s * 0.13).translate(-s * 0.35, 0, 0), line(-s * 0.1, 0, s * 0.6, 0, s * 0.13), line(s * 0.52, 0, s * 0.52, s * 0.28, s * 0.13), line(s * 0.27, 0, s * 0.27, s * 0.2, s * 0.13)]),
  phones: (s) => mergeGeometries([arc(s * 0.42, -Math.PI, 0, s * 0.12), flat(move(rect(s * 0.22, s * 0.45, s * 0.08), -s * 0.42, s * 0.2)), flat(move(rect(s * 0.22, s * 0.45, s * 0.08), s * 0.42, s * 0.2))]),
}
