// The drawings, made from the same model as the check. 1 unit in a drawing = 1 mm.
import { solids, type Prim, type V } from './geometry.ts'
import type { Box, Hole } from './model.ts'

type P = [number, number]
type Look = 'top' | 'side' // top: x to the right, back wall at the top. side: seen from the right, back to the left, y up
const FILL: Record<string, string> = { computer: '#dbe7f6', 'sound card': '#f8e2cc', 'control board': '#dcefd8', hub: '#f0dcee', 'music sockets': '#f0dcee', 'joint in the cable of the hub': '#f0dcee', 'sound sockets': '#f8e2cc', screen: '#e9e9ec', wheel: '#efefef', controls: '#f4f4f4', 'power cable': '#f7efc2' }
const LINE: Record<number, string> = { 4: '#b38600', 6: '#c4651a', 8: '#c4651a', 13: '#a0439b', 14: '#a0439b', 17: '#2f8a35', 23: '#2f8a35', 11: '#3a6fb0' }
const f = (n: number) => (Math.round(n * 10) / 10 + 0).toString(), esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;')

function hull(pts: P[]): P[] {
  const s = [...pts].sort((a, b) => a[0] - b[0] || a[1] - b[1]), turn = (o: P, a: P, b: P) => (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
  const half = (list: P[]) => { const h: P[] = []; for (const p of list) { while (h.length > 1 && turn(h.at(-2)!, h.at(-1)!, p) <= 0) h.pop(); h.push(p) } return h.slice(0, -1) }
  return [...half(s), ...half([...s].reverse())]
}
const flat = (look: Look) => (v: V): P => (look === 'top' ? [v[0], v[2]] : [v[2], -v[1]])
const outline = (box: Box, prim: Prim, look: Look) => solids(prim, box.B.frames, 96).map((s) => hull(s.pts.map(flat(look))))
const poly = (p: P[], style: string) => `<path d="M${p.map((q) => `${f(q[0])} ${f(q[1])}`).join('L')}Z" ${style}/>`
const text = (x: number, y: number, s: string, more = '') => `<text x="${f(x)}" y="${f(y)}" ${more}>${esc(s)}</text>`
const bubble = (x: number, y: number, n: number | string) => `<g><circle cx="${f(x)}" cy="${f(y)}" r="6.2" fill="#fff" stroke="#1b1b1f" stroke-width=".7"/>${text(x, y + 2.4, String(n), 'text-anchor="middle" font-weight="700" font-size="6.8"')}</g>`
/** A size with two small ends. `off`: how far beside the thing. */
function size(a: P, b: P, off: number, label?: string) {
  const L = Math.hypot(b[0] - a[0], b[1] - a[1]), u: P = [(b[0] - a[0]) / L, (b[1] - a[1]) / L], n: P = [-u[1], u[0]], p: P = [a[0] + n[0] * off, a[1] + n[1] * off], q: P = [b[0] + n[0] * off, b[1] + n[1] * off], s = Math.sign(off) || 1
  const m: P = [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2], up = Math.abs(u[1]) > 0.7, t = label ?? f(L)
  const end = (c: P) => `M${f(c[0] - n[0] * 2 * s)} ${f(c[1] - n[1] * 2 * s)}L${f(c[0] + n[0] * 2 * s)} ${f(c[1] + n[1] * 2 * s)}`, lead = (c: P, d: P) => `M${f(c[0] + n[0] * 2 * s)} ${f(c[1] + n[1] * 2 * s)}L${f(d[0])} ${f(d[1])}`
  return `<path d="${lead(a, p)}${lead(b, q)}" stroke="#9a9aa2" stroke-width=".3"/><path d="M${f(p[0])} ${f(p[1])}L${f(q[0])} ${f(q[1])}${end(p)}${end(q)}" stroke="#1b1b1f" stroke-width=".45"/>` + (up ? text(0, 0, t, `transform="translate(${f(m[0] - 2)} ${f(m[1])}) rotate(-90)" text-anchor="middle"`) : text(m[0], m[1] - 2, t, 'text-anchor="middle"'))
}
function page(x: number, y: number, w: number, h: number, title: string, about: string, body: string) {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${f(x)} ${f(y)} ${f(w)} ${f(h)}" width="${Math.round(w * 2.4)}" role="img" aria-label="${esc(about)}" font-family="B612, 'Helvetica Neue', Arial, sans-serif" font-size="6.2" fill="none" stroke-linejoin="round" stroke-linecap="round">
<title>${esc(title)}</title><desc>${esc(about)}</desc><rect x="${f(x)}" y="${f(y)}" width="${f(w)}" height="${f(h)}" fill="#fff"/><style>text{fill:#1b1b1f;stroke:none}</style>
${text(x + 8, y + 13, title.split('. ')[0]!, 'font-size="9" font-weight="700"')}
${text(x + 8, y + 22, title.split('. ')[1] ?? '', 'fill="#55555c"')}
${body}
</svg>
`
}
const wide = (box: Box) => `${box.choice.screen} inch screen, test sound card in the box`

/** Looking down into the box, both sheets away. Dashed: what hangs from the sheets. */
export function top(box: Box) {
  const B = box.B, out: string[] = [], [W, D] = [B.w / 2, B.size.d / 2], seen = (g: string) => FILL[g] ?? '#eee'
  for (const s of box.shell) if (!/sheet|floor|bar/.test(s.id)) for (const p of s.prims) for (const h of outline(box, p, 'top')) out.push(poly(h, 'fill="#c9c9cf" stroke="#6d6d75" stroke-width=".4"'))
  const low = box.parts.filter((p) => p.at === 'floor' || p.at === 'back wall').filter((p) => p.id !== 'flat cable')
  for (const r of box.rooms) if (/plug|Plug/.test(r.id)) for (const p of r.prims) for (const h of outline(box, p, 'top')) out.push(poly(h, 'fill="#fafafa" stroke="#9a9aa2" stroke-width=".4" stroke-dasharray="1.4 1.4"'))
  const spare = box.rooms.filter((r) => r.holds && !r.id.includes('flat cable')).map((r) => ({ id: r.id, h: outline(box, r.prims[0]!, 'top')[0]! }))
  for (const r of spare) out.push(poly(r.h, 'fill="#fbf3d9" stroke="#b38600" stroke-width=".4" stroke-dasharray="1.4 1.4"'))
  for (const p of low) for (const q of p.prims) for (const h of outline(box, q, 'top')) out.push(poly(h, `fill="${seen(p.group)}" stroke="#1b1b1f" stroke-width=".5"`))
  for (const c of box.cables) out.push(`<path d="M${c.points.map((v) => `${f(v[0])} ${f(v[2])}`).join('L')}" stroke="#fff" stroke-width="${f(c.r * 2 + 1.2)}"/><path d="M${c.points.map((v) => `${f(v[0])} ${f(v[2])}`).join('L')}" stroke="${LINE[c.no] ?? '#555'}" stroke-width="${f(c.r * 2)}" opacity=".85"/>`)
  { const way = [box.flat.dsi, box.flat.socket].map((v) => `${f(v[0])} ${f(v[2])}`).join('L'); out.push(`<path d="M${way}" stroke="#fff" stroke-width="17" opacity=".6" stroke-linecap="butt"/><path d="M${way}" stroke="#3a6fb0" stroke-width="16" opacity=".45" stroke-linecap="butt"/>`) }
  for (const p of box.parts) if (p.at.includes('sheet') && !['screen bars', 'socket clamp'].includes(p.id)) for (const q of p.id === 'screen' ? p.prims.slice(0, 1) : p.id === 'wheel' ? p.prims.slice(0, 3) : p.prims.slice(0, 1)) for (const h of outline(box, q, 'top')) out.push(poly(h, `stroke="${p.group === 'music sockets' ? '#a0439b' : '#55555c'}" stroke-width=".6" stroke-dasharray="4 2.4"`))
  const P = box.places, at: [number, number, number | string][] = [[P.edge - 43, P.back + 30, 1], [P.edge - 22, P.back + 34, 2], [P.edge + 8, P.back + 28, 3], [P.powerX, B.wallBack - 12, 4], [P.card.right - 36, P.card.face + 88, 5], [-50, -6, 6], [P.outs[0]!, B.wallBack - 13, 7], [P.outs[1]!, B.wallBack - 13, 7], [60, -13, 8], [-20, B.near - 116 + 0, 18], [P.hub[0], P.hub[2] + 19, 13], [P.axis - 5, B.rear + 6, 15], [P.port.a, P.port.z + B.frames.screen!.z + 6, 13], [P.port.c, P.port.z + B.frames.screen!.z + 7, 13], [-46, B.rear + 11, 14], [P.micro[0] + 40, 25, 16], [P.micro[0] - 40, -8, 17], [-108, B.near - 78, 23], [P.edge - 28, P.back + 14, 11], [(box.flat.dsi[0] + box.flat.socket[0]) / 2, P.back - 8, 10], [P.axis, -118, 20], [P.slider, B.frames.field!.z, 21], [P.card.right - 100, P.card.face + 28, 25]]
  for (const [x, z, n] of at) out.push(bubble(x, z, n))
  for (const { id, h } of spare) if (/^spare [123]/.test(id)) { const x = h.reduce((a, q) => a + q[0], 0) / h.length, z = Math.max(...h.map((q) => q[1])); out.push(text(x, z - 6, 'spare', 'text-anchor="middle" fill="#7a5c00" font-size="5.4"')) }
  out.push(size([-W, D], [W, D], 14), size([-W, -D], [-W, D], 14), size([W, B.crease.z], [W, -D], 12, `${f(B.crease.z + D)}: the slope of the screen`), size([W, D], [W, B.crease.z], 12, `${f(D - B.crease.z)}: the field`))
  return page(-W - 34, -D - 56, B.w + 68, B.size.d + 94, `From above, both sheets away. ${wide(box)}`, 'Top view of the open box. The computer is at the back left of the middle, the test sound card at the back right, the control board under the back part of the wheel. Dashed lines show what hangs from the sheets.',
    out.join('\n') + text(0, -D - 24, 'back: power, sound to the mixer, front of the test sound card', 'text-anchor="middle" fill="#55555c"') + text(0, D + 32, 'front, towards the DJ. Numbers: see the parts list. Dashed: on the sheets, or free room', 'text-anchor="middle"'))
}

/** Seen from the right side, only what stands between two values of x. */
export function side(box: Box, x0: number, x1: number, title: string, marks: [string, number | string, P?][]) {
  const B = box.B, D = B.size.d / 2, out: string[] = [], within = (prim: Prim) => solids(prim, box.B.frames).some((s) => s.hi[0] > x0 && s.lo[0] < x1)
  const cut = (prim: Prim) => solids(prim, B.frames).filter((s) => s.hi[0] > x0 && s.lo[0] < x1).map((s) => hull(s.pts.map(flat('side'))))
  for (const s of box.shell) if (!/side|block/.test(s.id)) for (const p of s.prims) for (const h of cut(p)) out.push(poly(h, 'fill="#c9c9cf" stroke="#6d6d75" stroke-width=".4"'))
  for (const r of box.rooms) if (/lug/.test(r.id)) for (const p of r.prims) for (const h of cut(p)) out.push(poly(h, 'fill="#fafafa" stroke="#9a9aa2" stroke-width=".4" stroke-dasharray="1.4 1.4"'))
  const spot = new Map<string, P>()
  for (const p of box.parts) { const list = p.prims.filter(within).flatMap(cut); if (!list.length) continue
    const q = list.flat(), big = list.reduce((a, b) => { const w = (h: P[]) => (Math.max(...h.map((c) => c[0])) - Math.min(...h.map((c) => c[0]))) * (Math.max(...h.map((c) => c[1])) - Math.min(...h.map((c) => c[1]))); return w(b) > w(a) ? b : a }); void q
    spot.set(p.id, [big.reduce((s, c) => s + c[0], 0) / big.length, big.reduce((s, c) => s + c[1], 0) / big.length])
    for (const h of list) out.push(poly(h, `fill="${FILL[p.group] ?? '#eee'}" stroke="#1b1b1f" stroke-width=".5" fill-opacity=".92"`)) }
  for (const c of box.cables) if (c.points.some((v) => v[0] > x0 && v[0] < x1)) out.push(`<path d="M${c.points.map((v) => `${f(v[2])} ${f(-v[1])}`).join('L')}" stroke="${LINE[c.no] ?? '#555'}" stroke-width="${f(c.r * 2)}" opacity=".45"/>`)
  out.push(`<path d="M${f(-D - 20)} 0H${f(D + 20)}" stroke="#1b1b1f" stroke-width=".6"/>`)
  for (const [id, n, by] of marks) { const s = spot.get(id); if (s) out.push(bubble(s[0] + (by?.[0] ?? 0), s[1] + (by?.[1] ?? 0), n)) }
  out.push(size([-D, 0], [D, 0], 12), size([-D, -B.size.h], [-D, 0], 14), size([D, 0], [D, -B.front], 12))
  return { out, frame: (extra: string, about: string) => page(-D - 34, -B.size.h - 48, B.size.d + 68, B.size.h + 80, title, about, out.join('\n') + extra + text(-D + 2, 25, 'back', 'fill="#55555c"') + text(D - 2, 25, 'front, towards the DJ', 'text-anchor="end"')) }
}

/** Holes with a letter, and a table with their places from two edges that you can measure from. */
function plan(holes: Hole[], to: (h: Hole) => P, from: (h: Hole) => [number, number], cols: [string, string], x: number, y: number) {
  const out: string[] = [], rows: string[] = []
  holes.forEach((h, i) => {
    const [cx, cy] = to(h), name = i < 26 ? String.fromCharCode(65 + i) : `A${String.fromCharCode(65 + i - 26)}`, s = h.shape, r = 'd' in s ? s.d / 2 : 0
    out.push('d' in s ? `<circle cx="${f(cx)}" cy="${f(cy)}" r="${f(r)}" stroke="#1b1b1f" stroke-width=".6"/>` : `<rect x="${f(cx - s.w / 2)}" y="${f(cy - s.h / 2)}" width="${f(s.w)}" height="${f(s.h)}" rx="${s.r ?? 0}" stroke="#1b1b1f" stroke-width=".6"/>`)
    const big = 'd' in s ? r > 8 : Math.min(s.w, s.h) > 14
    out.push(big ? `<path d="M${f(cx - 3)} ${f(cy)}h6M${f(cx)} ${f(cy - 3)}v6" stroke="#1b1b1f" stroke-width=".4"/>` + text(cx + 2.5, cy - 2.5, name, 'font-weight="700"') : text(cx + ('d' in s ? r : s.w / 2) + 1.6, cy - 1.2, name, 'font-weight="700"'))
    const [a, b] = from(h), ly = y + 9 * (i + 1.4)
    rows.push(text(x, ly, name, 'font-weight="700"') + text(x + 34, ly, a.toFixed(1), 'text-anchor="end"') + text(x + 60, ly, b.toFixed(1), 'text-anchor="end"') + text(x + 68, ly, 'd' in s ? `${s.d} across` : `${f(s.w)} x ${f(s.h)}`) + text(x + 112, ly, h.no ? `(${h.no}) ${h.id}` : h.id))
  })
  return out.join('\n') + text(x + 34, y + 3, cols[0], 'text-anchor="end" fill="#55555c"') + text(x + 60, y + 3, cols[1], 'text-anchor="end"') + text(x + 68, y + 3, 'size') + text(x + 112, y + 3, '(part) use') + rows.join('\n')
}

export function floor(box: Box) {
  const B = box.B, e = B.inner, holes = box.holes.filter((h) => h.in === 'floor'), feet = [-1, 1].flatMap((s) => [B.wallFront - 20, B.wallBack + 20].map((z): P => [s * (B.w / 2 - 34), z]))
  const body = `<rect x="${f(-e)}" y="${f(B.rear)}" width="${f(2 * e)}" height="${f(B.near - B.rear)}" fill="#f7f7f8" stroke="#1b1b1f" stroke-width=".7"/>` + feet.map(([x, z]) => `<circle cx="${f(x)}" cy="${f(z)}" r="11" stroke="#9a9aa2" stroke-width=".5" stroke-dasharray="2 2"/>`).join('') +
    plan(holes, (h) => [h.at[0], h.at[1]], (h) => [h.at[0] + e, h.at[1] - B.rear], ['left', 'back'], e + 20, B.rear) + size([-e, B.near], [e, B.near], 12) + size([-e, B.rear], [-e, B.near], 12)
  return page(-e - 30, B.rear - 44, 2 * e + 260, B.near - B.rear + 74, `Holes in the floor, from above. ${wide(box)}`, 'The floor plate with every hole and a table of their places, counted from the inside of the left side and of the back wall.', body + text(-e, B.rear - 6, 'back wall. "left" counts from the inside of the left side, "back" from the inside of the back wall. Dashed: feet') )
}
export function backWall(box: Box) {
  const B = box.B, e = B.inner, holes = box.holes.filter((h) => h.in === 'back wall'), topY = Math.max(...box.shell.find((s) => s.id === 'back wall')!.prims.flatMap((p) => solids(p, B.frames)).map((s) => s.hi[1]))
  const body = `<rect x="${f(-e)}" y="${f(-topY)}" width="${f(2 * e)}" height="${f(topY - 4)}" fill="#f7f7f8" stroke="#1b1b1f" stroke-width=".7"/><path d="M${f(-e - 8)} 0H${f(e + 8)}" stroke="#1b1b1f" stroke-width=".5"/>` +
    plan(holes, (h) => [-h.at[0], -h.at[1]], (h) => [e - h.at[0], h.at[1]], ['left', 'table'], -e, 24) + size([-e, -topY], [e, -topY], -10)
  return page(-e - 20, -topY - 50, 2 * e + 40, topY + 84 + 9 * (holes.length + 1.5), `Holes in the back wall, seen from behind. ${wide(box)}`, 'The back wall with every hole and a table of their places, counted from the left edge as seen from behind and from the table.', body)
}
export function screenSheet(box: Box) {
  const B = box.B, w = B.w / 2, d = B.lean / 2, holes = box.holes.filter((h) => h.in === 'screen sheet'), controls = box.parts.filter((p) => p.at === 'screen sheet' && p.group === 'controls')
  const own = controls.map((p) => { const q = p.prims[0]!; if ('rod' in q) return `<circle cx="${f(q.at[0])}" cy="${f(q.at[2])}" r="${f(q.rod[0])}" stroke="#9a9aa2" stroke-width=".5" stroke-dasharray="2 2"/>` + text(q.at[0], q.at[2] + 2, p.id.replace(' knob', ''), 'text-anchor="middle"'); if ('box' in q) return `<rect x="${f(q.at[0] - q.box[0] / 2)}" y="${f(q.at[2] - q.box[2] / 2)}" width="${f(q.box[0])}" height="${f(q.box[2])}" stroke="#9a9aa2" stroke-width=".5" stroke-dasharray="2 2"/>` + text(q.at[0], q.at[2] + 2, p.id.replace('key Jump ', ''), 'text-anchor="middle" font-size="5"'); return '' }).join('')
  const body = `<rect x="${f(-w)}" y="${f(-d)}" width="${f(2 * w)}" height="${f(2 * d)}" fill="#f7f7f8" stroke="#1b1b1f" stroke-width=".7"/>` + own +
    plan(holes, (h) => [h.at[0], h.at[1]], (h) => [h.at[0] + w, h.at[1] + d], ['left', 'back'], -w, d + 26) + size([-w, -d], [w, -d], -10) + size([-w, -d], [-w, d], 12)
  return page(-w - 30, -d - 50, 2 * w + 50, 2 * d + 88 + 9 * (holes.length + 1.5), `Holes in the screen sheet, upper face. ${wide(box)}`, 'The sheet of the screen with every hole that the parts need and a table of their places, counted from its left and back edges.', body + text(w, d + 10, 'dashed: Browse and Jump', 'text-anchor="end"'))
}

export function drawings(box: Box): Record<string, string> {
  const n = box.choice.screen, B = box.B, right = side(box, 60, 148, `Cut on the right, through the test sound card. ${wide(box)}`, [['sound card', 5, [44, 6]], ['screen', 9, [47, 9]], ['Browse knob', 20], ['screen bars', 12, [10, 5]], ['socket clamp', 15, [-3, 0]], ['hub', 13], ['tempo slider', 21, [14, -2]], ['wheel', 18]]), left = side(box, -95, -20, `Cut on the left, through the computer and the control board. ${wide(box)}`, [['computer', 1, [10, 2]], ['control board', 16], ['wheel', 18, [30, 2]], ['screen', 9, [0, -3]], ['screen bars', 12, [16, 0]], ['joint in the cable of the hub', 14], ['flat cable', 10, [-2, 0]]])
  const P = box.places, floorY = 7, z = P.card.face + 78
  return {
    [`top-${n}-inch.svg`]: top(box),
    [`cut-right-${n}-inch.svg`]: right.frame(size([z, -floorY], [z, -(P.card.bottom + P.card.top)], 0.01, f(P.card.top)) + text(B.crease.z + 6, -B.crease.y - 14, `front edge ${f(box.front)} high`), 'Side view of the right part. The sound card under the back of the screen sets the height of the box.'),
    [`cut-left-${n}-inch.svg`]: left.frame('', 'Side view of the left part. The computer stands behind, the control board under the back part of the wheel.'),
    [`floor-${n}-inch.svg`]: floor(box), [`back-wall-${n}-inch.svg`]: backWall(box), [`screen-sheet-${n}-inch.svg`]: screenSheet(box),
  }
}
