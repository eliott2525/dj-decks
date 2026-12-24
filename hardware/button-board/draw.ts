// Draws the board from the KiCad file: the A4 page at full size, both faces, and the cut from the side.
//   bun hardware/button-board/draw.ts
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { outline, readBoard, type Mark, type P, type Shape } from './kicad.ts'
import { here, load } from './check.ts'
import { HEIGHT as H, WIRES } from './wiring.ts'

type Op = { k: 'line'; pts: P[]; w?: number; c?: string; fill?: string; dash?: number; open?: boolean } | { k: 'disc'; at: P; r: number; w?: number; c?: string; fill?: string } | { k: 'text'; at: P; s: string; size: number; c?: string; bold?: boolean; anchor?: 'middle' | 'end'; turn?: number }
const INK = '#1c1c1e', SOFT = '#8a8a8e', COPPER = '#c9824a', PALE = '#ecdcca', GREEN = '#dfeee4', STEEL = '#c9ccd1', LIGHT = '#ffe27a', RED = '#b3261e'

// ---- one list of shapes, two ways to write it
const f = (v: number) => String(+v.toFixed(3) + 0), esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;')
export function svg(ops: Op[], w: number, h: number, title: string) {
  const body = ops.map((o) => {
    if (o.k === 'text') return `<text x="${f(o.at[0])}" y="${f(o.at[1])}" font-size="${f(o.size)}"${o.bold ? ' font-weight="700"' : ''}${o.anchor ? ` text-anchor="${o.anchor}"` : ''}${o.turn ? ` transform="rotate(${o.turn} ${f(o.at[0])} ${f(o.at[1])})"` : ''} fill="${o.c ?? INK}">${esc(o.s)}</text>`
    const look = `fill="${o.fill ?? 'none'}" stroke="${o.w === 0 ? 'none' : (o.c ?? INK)}" stroke-width="${o.w ?? 0.2}"`
    if (o.k === 'disc') return `<circle cx="${f(o.at[0])}" cy="${f(o.at[1])}" r="${f(o.r)}" ${look}/>`
    return `<path d="M${o.pts.map((p) => p.map(f).join(' ')).join('L')}${o.open ? '' : 'Z'}" ${look}${o.dash ? ` stroke-dasharray="${o.dash}"` : ''} stroke-linecap="round" stroke-linejoin="round"/>`
  })
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" font-family="Helvetica, Arial, sans-serif" role="img"><title>${esc(title)}</title><rect width="${w}" height="${h}" fill="#fff"/>\n${body.join('\n')}\n</svg>\n`
}
const WIDTH = [278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, ...Array(10).fill(556), 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584] as number[]
const wide = (s: string, size: number, bold = false) => ([...s].reduce((a, c) => a + (WIDTH[c.charCodeAt(0) - 32] ?? 556), 0) / 1000) * size * (bold ? 1.06 : 1)
/** A PDF of one page, w x h in mm. Everything is drawn in mm; one line at the start turns mm into points. */
export function pdf(ops: Op[], w: number, h: number, title: string) {
  const K = 72 / 25.4, rgb = (c: string) => [1, 3, 5].map((i) => f(parseInt(c.slice(i, i + 2), 16) / 255)).join(' '), y = (v: number) => h - v, xy = (p: P) => `${f(p[0])} ${f(y(p[1]))}`
  const out = [`${+K.toFixed(6)} 0 0 ${+K.toFixed(6)} 0 0 cm 1 J 1 j`]
  for (const o of ops) {
    if (o.k === 'text') {
      const dx = o.anchor ? wide(o.s, o.size, o.bold) * (o.anchor === 'end' ? 1 : 0.5) : 0, a = (-(o.turn ?? 0) * Math.PI) / 180, c = Math.cos(a), s = Math.sin(a)
      out.push(`BT ${rgb(o.c ?? INK)} rg /${o.bold ? 'B' : 'R'} ${f(o.size)} Tf ${f(c)} ${f(s)} ${f(-s)} ${f(c)} ${f(o.at[0] - dx * c)} ${f(y(o.at[1]) - dx * s)} Tm (${o.s.replace(/[\\()]/g, '\\$&')}) Tj ET`); continue
    }
    const stroke = o.w !== 0, paint = o.fill ? (stroke ? 'B' : 'f') : 'S'
    let path = ''
    if (o.k === 'disc') { const r = o.r, q = r * 0.5522847, [cx, c0] = o.at, cy = y(c0); path = `${f(cx + r)} ${f(cy)} m ${[[r, q, q, r, 0, r], [-q, r, -r, q, -r, 0], [-r, -q, -q, -r, 0, -r], [q, -r, r, -q, r, 0]].map((v) => v.map((n, i) => f(n + (i % 2 ? cy : cx))).join(' ') + ' c').join(' ')} h` }
    else path = o.pts.map((p, i) => `${xy(p)} ${i ? 'l' : 'm'}`).join(' ') + (o.open ? '' : ' h')
    out.push(`${o.fill ? rgb(o.fill) + ' rg ' : ''}${stroke ? `${rgb(o.c ?? INK)} RG ${o.w ?? 0.2} w [${o.k === 'line' && o.dash ? o.dash : ''}] 0 d ` : ''}${path} ${paint}`)
  }
  const text = out.join('\n'), parts = ['<< /Type /Catalog /Pages 2 0 R >>', '<< /Type /Pages /Kids [3 0 R] /Count 1 >>', `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${f(w * K)} ${f(h * K)}] /Resources << /Font << /R 5 0 R /B 6 0 R >> >> /Contents 4 0 R >>`, `<< /Length ${text.length} >>\nstream\n${text}\nendstream`, ...['Helvetica', 'Helvetica-Bold'].map((n) => `<< /Type /Font /Subtype /Type1 /BaseFont /${n} /Encoding /WinAnsiEncoding >>`), `<< /Title (${title}) >>`]
  let file = '%PDF-1.4\n'; const at = parts.map((p, i) => { const a = file.length; file += `${i + 1} 0 obj\n${p}\nendobj\n`; return a }), x = file.length
  if (/[^\x00-\x7f]/.test(file)) throw new Error('only plain letters on the page')
  return `${file}xref\n0 ${parts.length + 1}\n0000000000 65535 f \n${at.map((a) => `${String(a).padStart(10, '0')} 00000 n \n`).join('')}trailer << /Size ${parts.length + 1} /Root 1 0 R /Info 7 0 R >>\nstartxref\n${x}\n%%EOF\n`
}

// ---- the board, seen from above ('F') or from below ('B')
const b = readBoard(load().board), edge = outline(b)
export function face(side: 'F' | 'B', at: P, s = 1, more = { copper: true, words: true }): Op[] {
  const go = ([x, y]: P): P => [at[0] + (side === 'F' ? 1 : -1) * (x - 100) * s, at[1] + (y - 100) * s], out: Op[] = [], thin = 0.12 * Math.sqrt(s)
  const blob = (q: Shape, fill: string): Op => (q.pts.length === 1 ? { k: 'disc', at: go(q.pts[0]!), r: q.r * s, w: 0, fill } : q.pts.length === 2 ? { k: 'line', pts: q.pts.map(go), w: q.r * 2 * s, c: fill, open: true } : { k: 'line', pts: q.pts.map(go), w: 0, fill })
  const mark = (m: Mark, c: string, w = thin): Op[] => (m.kind === 'circle' ? [{ k: 'disc', at: go(m.pts[0]!), r: m.r * s, w, c }] : m.kind === 'line' ? [{ k: 'line', pts: m.pts.map(go), w, c, open: true }]
    : m.text.split('\n').map((r, i, all): Op => { const p = go(m.pts[0]!); return { k: 'text', at: [p[0], p[1] + (i - (all.length - 1) / 2) * m.size * 1.6 * s + m.size * 0.36 * s], s: r, size: m.size * 1.25 * s, anchor: m.left ? undefined : 'middle' } }))
  out.push({ k: 'line', pts: edge.map(go), w: 0.18 * Math.sqrt(s), fill: GREEN })
  if (more.copper) for (const t of b.tracks.filter((v) => v.layer === `${side}.Cu`)) out.push(blob({ pts: [t.a, t.b], r: t.width / 2 }, PALE))
  for (const v of b.vias) out.push(blob({ pts: [v.at], r: v.size / 2 }, PALE), { k: 'disc', at: go(v.at), r: (v.drill / 2) * s, w: 0, fill: '#ffffff' })
  for (const p of b.parts) for (const m of p.marks.filter((v) => v.layer === `${side}.Fab`)) out.push(...mark(m, SOFT))
  for (const p of b.parts.flatMap((v) => v.pads)) {
    if (p.type !== 'np_thru_hole' && (p.layers.includes(`${side}.Cu`) || p.layers.includes('*.Cu'))) out.push(blob(p.shape, COPPER))
    if (p.hole) { const c = go(p.at), k = p.hole.r * s + 0.8; out.push({ k: 'disc', at: c, r: p.hole.r * s, w: 0.14 * Math.sqrt(s), fill: '#ffffff' }); if (p.hole.r > 1) out.push({ k: 'line', pts: [[c[0] - k, c[1]], [c[0] + k, c[1]]], w: 0.08, open: true }, { k: 'line', pts: [[c[0], c[1] - k], [c[0], c[1] + k]], w: 0.08, open: true }) }
  }
  for (const m of [...b.parts.flatMap((p) => p.marks), ...(more.words ? b.marks : [])].filter((v) => v.layer === `${side}.SilkS`)) out.push(...mark(m, INK, m.kind === 'text' ? thin : m.width * s))
  return out
}
const say = (x: number, y: number, s: string, size = 3, more: Partial<Extract<Op, { k: 'text' }>> = {}): Op => ({ k: 'text', at: [x, y], s, size, ...more })
const ruler = (a: P, n: number, up: boolean): Op[] => { const to = (d: number, side = 0): P => (up ? [a[0] + side, a[1] + d] : [a[0] + d, a[1] + side]); return [{ k: 'line', pts: [to(0), to(n)], w: 0.25, open: true }, ...Array.from({ length: n / 10 + 1 }, (_, i): Op => ({ k: 'line', pts: [to(i * 10, -(i % 5 ? 1.5 : 3)), to(i * 10)], w: 0.2, open: true })), up ? say(a[0] + 4, a[1] + n / 2, `${n} mm`, 3.2, { anchor: 'middle', turn: 90 }) : say(a[0] + n / 2, a[1] + 4.6, `${n} mm`, 3.2, { anchor: 'middle' })] }

export function page(): Op[] {
  const ops: Op[] = [say(14, 17, 'Play and Cue board 0.1, full size', 5.6, { bold: true }), say(14, 23.5, 'Print at 100 %. Measure both lines first: each must be 100 mm long.', 3.4), say(14, 28.5, 'Made to try the fit with paper. No board may be ordered from it: KiCad has not checked the files yet.', 3.4, { c: RED })]
  ops.push(...ruler([14, 38], 100, false), ...ruler([196, 40], 100, true))
  const A: P = [44, 98], B: P = [114, 98], C: P = [48, 212]
  ops.push(say(A[0], 55, '1. Upper side', 3.8, { bold: true, anchor: 'middle' }), say(A[0], 59, 'the switches come from this side', 2.8, { anchor: 'middle', c: SOFT }), ...face('F', A))
  ops.push(say(B[0], 55, '2. Lower side', 3.8, { bold: true, anchor: 'middle' }), say(B[0], 59, 'seen from below: sockets and plug J1', 2.8, { anchor: 'middle', c: SOFT }), ...face('B', B))
  // 3: the place in the player, seen from above through the sheet
  const go = ([x, y]: P): P => [C[0] + x - 100, C[1] + y - 100]
  ops.push(say(14, 150, '3. Its place in the player, seen from above through the metal', 3.8, { bold: true }), { k: 'line', pts: edge.map(go), w: 0, fill: GREEN })
  for (const m of b.marks.filter((v) => v.layer === 'Dwgs.User')) if (m.kind === 'circle') ops.push({ k: 'disc', at: go(m.pts[0]!), r: m.r, w: m.r > 10 ? 0.3 : 0.18, c: m.r > 10 ? INK : SOFT }); else if (m.kind === 'line') ops.push({ k: 'line', pts: m.pts.map(go), w: m.pts.length === 2 ? 0.5 : 0.18, c: m.pts.length === 2 ? INK : SOFT, open: true })
  ops.push({ k: 'line', pts: edge.map(go), w: 0.25, dash: 1.2 })
  for (const p of b.parts) {
    const c = go(p.at)
    if (p.lib.endsWith('Key_MX_socket_LED')) ops.push({ k: 'line', pts: ([[-7, -7], [7, -7], [7, 7], [-7, 7]] as P[]).map(([x, y]) => [c[0] + x, c[1] + y]), w: 0.2 }, { k: 'line', pts: [[c[0] - 2, c[1]], [c[0] + 2, c[1]]], w: 0.2, open: true }, { k: 'line', pts: [[c[0], c[1] - 2], [c[0], c[1] + 2]], w: 0.2, open: true })
    if (p.lib.endsWith('Screw_M3')) ops.push({ k: 'disc', at: c, r: 1.7, w: 0.3, c: RED, fill: '#ffffff' }, { k: 'line', pts: [[c[0] - 5.5, c[1]], [c[0] + 5.5, c[1]]], w: 0.12, c: RED, open: true }, { k: 'line', pts: [[c[0], c[1] - 5.5], [c[0], c[1] + 5.5]], w: 0.12, c: RED, open: true })
  }
  const cue = go([100, 73.5]), play = go([100, 126.5]), wall = b.marks.find((v) => v.layer === 'Dwgs.User' && v.kind === 'line' && v.pts.length === 2)!.pts
  ops.push(say(cue[0], cue[1] - 10.5, 'K1 Cue', 3.6, { bold: true, anchor: 'middle' }), say(play[0], play[1] + 13.5, 'K2 Play', 3.6, { bold: true, anchor: 'middle' }), ...[cue, play].flatMap((q) => [-11.94, 11.94].map((d) => say(q[0] + d, q[1] + 0.8, 'K13', 2.4, { c: SOFT, anchor: 'middle' }))))
  ops.push(say(go(wall[0]!)[0] - 1.6, C[1], 'side plate C4, inner face', 2.8, { anchor: 'middle', turn: -90 }), say(C[0], go([100, 151])[1], 'the DJ stands here', 3, { anchor: 'middle', c: SOFT }))
  // words beside it
  const x = 88, line = (y: number, rows: string[], head: string) => [say(x, y, head, 3.6, { bold: true }), ...rows.map((r, i) => say(x, y + 5 + 4.4 * i, r, 3.1))]
  ops.push(...line(158, ['Red: the two holes for the screws. They are two of the screws', `that hold the tray today (F6). They become M3 x ${H.screw}, with a`, 'spacer of 1.5 above the board and a lock nut below it.'], 'Where it screws in'))
  ops.push(...line(182, ['Stick 1 and 2 on both sides of card 1.6 thick, cut the outline,', 'cut the holes. Hold it under the tray: two switches must go', 'through the holes. On the left it passes just under K13.'], 'A test with paper'))
  ops.push(...line(206, WIRES.map((w) => `${w.contact}   ${w.name}: to ${w.plug}, contact ${w.plugContact}`), 'Plug J1, contact by contact'), say(x, 234.5, 'P1 and P2 are plugs of the board that carries the Pico.', 3.1), say(x, 238.9, 'Nobody has drawn that board yet.', 3.1, { c: RED }))
  const holes = new Map<string, number>(); for (const h of [...b.parts.flatMap((p) => p.pads.filter((v) => v.hole).map((v) => v.hole!.r * 2)), ...b.vias.map((v) => v.drill)]) holes.set(h.toFixed(2), (holes.get(h.toFixed(2)) ?? 0) + 1)
  ops.push(...line(250, [[...holes].sort((p, q) => +q[0] - +p[0]).map(([d, n]) => `${n} x ${+d}`).join(',  '), `Board ${b.thick} thick, ${size(0)} x ${size(1)}, two layers of copper.`], 'Holes, mm'))
  ops.push(say(14, 285, 'Made by hardware/button-board/draw.ts from button-board.kicad_pcb. All sizes in mm.', 2.6, { c: SOFT }))
  return ops
}
const size = (i: 0 | 1) => +(Math.max(...edge.map((p) => p[i])) - Math.min(...edge.map((p) => p[i]))).toFixed(2)

function faces(): Op[] {
  const s = 3, A: P = [90, 135], B: P = [260, 135], ops: Op[] = [say(90, 14, 'Upper side', 7, { bold: true, anchor: 'middle' }), say(260, 14, 'Lower side, seen from below', 7, { bold: true, anchor: 'middle' }), ...face('F', A, s), ...face('B', B, s)]
  const tag = (from: P, to: P, rows: string[], anchor?: 'end') => ops.push({ k: 'line', pts: [from, to], w: 0.35, c: RED, open: true }, { k: 'disc', at: from, r: 0.9, w: 0, fill: RED }, ...rows.map((r, i) => say(to[0] + (anchor ? -1.5 : 1.5), to[1] + 1.6 + i * 5.4, r, 4.6, { c: RED, anchor })))
  const F = (x: number, y: number): P => [A[0] + (x - 100) * s, A[1] + (y - 100) * s], K = (x: number, y: number): P => [B[0] - (x - 100) * s, B[1] + (y - 100) * s]
  tag(F(100, 78.58), [125, 45], ['Light', 'for Cue']); tag(F(100, 73.5), [48, 45], ['Post of', 'the switch'], 'end'); tag(F(96.19, 123.96), [48, 212], ['Leg of', 'the switch'], 'end'); tag(F(100, 131.58), [125, 212], ['Light', 'for Play'])
  tag(K(96, 122.6), [298, 212], ['Socket: the', 'switch plugs in']); tag(K(100, 98), [298, 84], ['Plug J1 for', 'the cable']); tag(K(106.09, 117), [226, 197], ['Ground'], 'end'); tag(K(117.5, 100), [193, 135], ['Screw'], 'end')
  return ops
}

/** Cut from left to right through the Play key, seen from the DJ, and the screw behind it. Heights from the model of the player. */
function cut(): Op[] {
  const model = readFileSync(join(here, '../player/model.py'), 'utf8'), n = (r: RegExp) => { const m = model.match(r); if (!m) throw new Error(`model.py has no ${r}`); return Number(m[1]) }
  const plate = n(/plate: float = (-?[\d.]+)/), tray = n(/ tray: float = ([\d.]+)/), boss = n(/boss: tuple = \([\d.]+, (-?[\d.]+)\)/), stab = [n(/'at': ([\d.]+), 'w'/), n(/'at': [\d.]+, 'w': ([\d.]+)/), n(/'up': 5.5, 'down': ([\d.]+)/)] as const, wall = 100 - b.marks.find((v) => v.layer === 'Dwgs.User' && v.kind === 'line' && v.pts.length === 2)!.pts[0]![0]
  const s = 5, X = (x: number) => 150 + x * s, Y = (z: number) => 46 - z * s, low = H.top - b.thick
  const bar = (x0: number, x1: number, z0: number, z1: number, fill: string, more: Partial<Extract<Op, { k: 'line' }>> = {}): Op => ({ k: 'line', pts: [[X(x0), Y(z0)], [X(x1), Y(z0)], [X(x1), Y(z1)], [X(x0), Y(z1)]], fill, w: 0.3, ...more })
  const half = (i: 0 | 1) => size(i) / 2, W = stab[1] / 2, strip = edge.filter((p) => p[1] > 112.9 && p[1] < 135.1).map((p) => p[0] - 100), L = Math.min(...strip), R = Math.max(...strip), ops: Op[] = [say(10, 13, 'The Play key, cut from left to right. Sizes in mm', 6, { bold: true })]
  ops.push(bar(-wall - 4, -wall, -21, 0, STEEL), bar(-wall - 4, -20.5, -4, 0, STEEL), bar(20.5, 29, -4, 0, STEEL))
  ops.push(bar(-20, 20, 4, 5.5, '#bfe3c6'), bar(-20, -18.8, -1.7, 4, '#bfe3c6'), bar(18.8, 20, -1.7, 4, '#bfe3c6'))
  ops.push(bar(-21.9, 21.9, plate - tray, plate, '#d8d8de'))
  for (const a of [-1, 1]) ops.push(bar(a * stab[0] - W, a * stab[0] + W, plate - stab[2], plate + 4, '#f2f2f4'), say(X(a * stab[0]), Y(-1.5), 'K13', 4.2, { anchor: 'middle', c: SOFT }))
  ops.push(bar(-7, 7, H.top, plate + 6.6, '#f6d5d2'), bar(-2, 2, plate + 6.6, 3.2, '#f6d5d2'), say(X(-1), Y(-6.5), 'switch', 4.6, { anchor: 'middle' }))
  ops.push(bar(-2.1, 2.1, H.top, H.top + 1.6, '#ffffff', { dash: 0.8 }), bar(-1.6, 1.6, H.top, H.top + H.light, LIGHT))
  // the tab with the two screws lies behind this cut
  for (const a of [-1, 1]) ops.push(bar(a * 17.5 - 4, a * 17.5 + 4, boss, plate - tray, '#e6e6ea'), bar(a * 17.5 - 3.5, a * 17.5 + 3.5, H.top, H.top + H.spacer, STEEL), bar(a * 17.5 - 1.5, a * 17.5 + 1.5, -H.screw, plate - tray, '#aeb2b9'))
  ops.push(bar(-half(0), half(0), low, H.top, '#cfe3d5'), bar(L, R, low, H.top, '#8fbf9f'), say(X(0), Y(low + 0.45), 'board', 4.2, { anchor: 'middle' }))
  for (const a of [-1, 1]) ops.push(bar(a * 17.5 - 3, a * 17.5 + 3, low - H.nut, low, STEEL))
  ops.push(bar(-6.085, 4.815, low - H.socket, low, '#4a4a4e'), bar(-7.45, 7.45, low - H.plug, low - H.socket - 0.4, '#f2f2f4', { dash: 1.2 }), say(X(0), Y(low - 4.5), 'plug J1, behind', 4.2, { anchor: 'middle', c: SOFT }))
  for (const x of [-3.81, 2.54]) ops.push(bar(x - 0.75, x + 0.75, H.top - 3.3, H.top, '#e8b34b'))
  const tag = (x: number, z: number, to: P, rows: string[], anchor?: 'end') => ops.push({ k: 'line', pts: [[X(x), Y(z)], to], w: 0.35, c: RED, open: true }, { k: 'disc', at: [X(x), Y(z)], r: 0.9, w: 0, fill: RED }, ...rows.map((r, i) => say(to[0] + (anchor ? -1.5 : 1.5), to[1] + 1.6 + i * 5.2, r, 4.6, { c: RED, anchor })))
  tag(1, H.top + 0.6, [265, 82], ['light']); tag(18.6, H.top + 0.75, [265, 98], ['spacer 1.5']); tag(17.5, low - 2, [265, 114], ['lock nut M3']); tag(-5.4, low - 1.2, [96, 142], ['socket'], 'end')
  const airs = [[R, stab[0] - W, (stab[0] - W - R).toFixed(2)], [-wall, -half(0), (wall - half(0)).toFixed(1)]] as [number, number, string][]
  ops.push(...airs.flatMap(([p, q, t], i): Op[] => [{ k: 'line', pts: [[X(p), Y(-22 - i * 0)], [X(p), Y(low)]], w: 0.2, c: SOFT, open: true, dash: 1 }, { k: 'line', pts: [[X(q), Y(-22)], [X(q), Y(low)]], w: 0.2, c: SOFT, open: true, dash: 1 }, say((X(p) + X(q)) / 2, Y(-23.4), t, 4.8, { anchor: 'middle', bold: true })]))
  ops.push(say(10, 171, 'Left: the side plate of the box. Pale: the middle part of the board with the two screws, which lies behind the cut.', 4.4, { c: SOFT }))
  return ops
}

if (import.meta.main) {
  const dir = join(here, 'out'); mkdirSync(dir, { recursive: true })
  writeFileSync(join(dir, 'print-a4.pdf'), pdf(page(), 210, 297, 'Play and Cue board 0.1, full size'))
  writeFileSync(join(dir, 'print-a4.svg'), svg(page(), 210, 297, 'Play and Cue board, A4 page'))
  writeFileSync(join(dir, 'faces.svg'), svg(faces(), 350, 256, 'Both sides of the Play and Cue board'))
  writeFileSync(join(dir, 'side.svg'), svg(cut(), 300, 176, 'The board under the Play key, seen from the side'))
  console.log(`✓ A4 page and two pictures. Board ${size(0)} x ${size(1)} x ${b.thick}`)
}
