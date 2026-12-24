// The flat drawings of the manual: things on the table seen from above, the breadboard, and the wiring diagram.
import { BOARD, COLOURS, legHole, PLUGS, type Bit } from './wiring.ts'
import { PINS } from './pins.ts'

const INK = '#1d1d1f', SOFT = '#6e6e73', CORAL = '#f0654b', PALE = '#e7e8ea', LINE = '#a9abb0'
export const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/"/g, '&quot;')
const n = (v: number) => +v.toFixed(1)
type P = [number, number]
const svg = (step: string, x: number, y: number, w: number, h: number, body: string, extra = '') =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${n(x)} ${n(y)} ${n(w)} ${n(h)}" data-step="${step}" font-family="Helvetica, Arial, sans-serif"><style>text{fill:${INK}}.s{fill:${SOFT}}.w{fill:#fff}.b{font-weight:600}${extra}</style>${body}</svg>\n`
const text = (x: number, y: number, s: string, size = 4.2, cls = '', anchor = 'middle') => `<text x="${n(x)}" y="${n(y)}" font-size="${size}" text-anchor="${anchor}"${cls ? ` class="${cls}"` : ''}>${esc(s)}</text>`
const box = (x: number, y: number, w: number, h: number, r = 2, fill = PALE, stroke = LINE, sw = 0.5) => `<rect x="${n(x)}" y="${n(y)}" width="${n(w)}" height="${n(h)}" rx="${r}" fill="${fill}" stroke="${stroke}" stroke-width="${sw}"/>`
const tag = (x: number, y: number, s: string, now = true, big = 1) => { const w = 4.5 + s.length * 2.9; return `<g data-id="${esc(s)}"${big > 1 ? ` transform="translate(${n(x - x * big)} ${n(y - y * big)}) scale(${big})"` : ''}><rect x="${n(x - w / 2)}" y="${n(y - 4)}" width="${n(w)}" height="8" rx="4" fill="${now ? INK : '#fff'}" stroke="${now ? INK : SOFT}" stroke-width=".5"/><text x="${n(x)}" y="${n(y + 1.7)}" font-size="4.8" text-anchor="middle" class="b${now ? ' w' : ''}">${esc(s)}</text></g>` }
/** A cable through a few points with round corners. */
const cable = (pts: P[], now: boolean, colour = CORAL, wide = 2.2, r = 9) => {
  let d = `M${pts[0].map(n).join(' ')}`
  for (let i = 1; i < pts.length - 1; i++) {
    const [a, b, c] = [pts[i - 1], pts[i], pts[i + 1]], cut = (p: P): P => { const l = Math.hypot(p[0] - b[0], p[1] - b[1]), k = Math.min(r, l / 2) / (l || 1); return [b[0] + (p[0] - b[0]) * k, b[1] + (p[1] - b[1]) * k] }
    d += `L${cut(a).map(n).join(' ')}Q${b.map(n).join(' ')} ${cut(c).map(n).join(' ')}`
  }
  d += `L${pts.at(-1)!.map(n).join(' ')}`
  return `<path d="${d}" fill="none" stroke="#fff" stroke-width="${wide + 1.6}"/><path d="${d}" fill="none" stroke="${now ? colour : '#b9bbc0'}" stroke-width="${wide}" stroke-linecap="round"/>`
}
const plug = (x: number, y: number, w: number, h: number, now: boolean, colour = CORAL) => box(x - w / 2, y - h / 2, w, h, 1, now ? colour : '#b9bbc0', '#fff', 0.4)

// ---- the table. Lengths in mm. The computer lies as it will in the box: USB sockets to your left, the 40 pins towards you.
const PI = { x: 200, y: 96 } // its corner at the upper left
const pi = (px: number, py: number): P => [PI.x + 85 - px, PI.y + py] // from the maker's drawing, where the pins are at the top, turned by half a turn
const AT = {
  power: pi(11.2, 0), hdmi: pi(25.8, 0), hdmi2: pi(39.2, 0), disp1: pi(48.7, 9), disp0: pi(55, 9), net: pi(88, 10.2), usb3: pi(88, 29.1), usb2: pi(88, 47), card: pi(-2, 28), fan: pi(66.7, 52), pin2: pi(8.4, 53.8), pin6: pi(13.5, 53.8), button: pi(0, 18.4),
}
const UM = { x: 30, y: 60 } // sound card: 128 x 110, sockets away from you, knobs and headphones towards you
const um = (fromLeft: number): P => [UM.x + fromLeft, UM.y]
const UMAT = { v48: um(21), usb: um(54), white: um(87), red: um(102), phones: [UM.x + 112, UM.y + 110] as P }

const computer = (now: boolean, o: { cooler?: boolean; coolerNew?: boolean } = {}) => {
  let s = box(PI.x, PI.y, 85, 56, 3, now ? '#fde0d9' : PALE, now ? CORAL : LINE, 0.8)
  for (const [px, py] of [[3.5, 3.5], [61.5, 3.5], [3.5, 52.5], [61.5, 52.5]]) { const [x, y] = pi(px, py); s += `<circle cx="${n(x)}" cy="${n(y)}" r="1.5" fill="#fff" stroke="${SOFT}" stroke-width=".4"/>` }
  for (let i = 0; i < 20; i++) for (const row of [0, 1]) { const [x, y] = pi(8.4 + i * 2.54, row ? 53.8 : 51.2); s += `<rect x="${n(x - 0.6)}" y="${n(y - 0.6)}" width="1.2" height="1.2" fill="${SOFT}"/>` }
  const block = (c: P, w: number, h: number, t: string, size = 3.2, dx = 0) => box(c[0] - w / 2 + dx, c[1] - h / 2, w, h, 0.8, '#fff', SOFT, 0.5) + text(c[0] + dx, c[1] + 1.1, t, size, 's')
  s += block([AT.usb2[0] + 7.5, AT.usb2[1]], 17, 14, 'USB 2') + block([AT.usb3[0] + 7.5, AT.usb3[1]], 17, 14, 'USB 3') + block([AT.net[0] + 9, AT.net[1]], 21, 15, 'network')
  s += block([AT.power[0], AT.power[1] + 2.5], 9, 7, 'C', 3) + block([AT.hdmi[0], AT.hdmi[1] + 2.5], 9, 7, 'HDMI0', 2.6) + block([AT.hdmi2[0], AT.hdmi2[1] + 2.5], 9, 7, 'HDMI1', 2.6)
  for (const [c, t] of [[AT.disp1, '1'], [AT.disp0, '0']] as [P, string][]) s += box(c[0] - 1.5, c[1] - 7.5, 3, 15, 0.4, '#fff', SOFT, 0.5) + text(c[0], c[1] + 11, t, 3, 's')
  s += box(AT.button[0] - 3, AT.button[1] - 2, 4, 4, 0.5, '#fff', SOFT, 0.4)
  if (o.cooler) s += box(PI.x + 23.5, PI.y + 18, 58, 28, 2, o.coolerNew ? CORAL : '#d3d5d9', o.coolerNew ? '#b8432c' : LINE, 0.6) + `<circle cx="${PI.x + 38}" cy="${PI.y + 32}" r="11" fill="none" stroke="${o.coolerNew ? '#fff' : SOFT}" stroke-width=".8"/><circle cx="${PI.x + 38}" cy="${PI.y + 32}" r="3.5" fill="${o.coolerNew ? '#fff' : SOFT}"/>`
  return s
}
const soundcard = (now: boolean) => box(UM.x, UM.y, 128, 110, 7, now ? '#fde0d9' : PALE, now ? CORAL : LINE, 0.8)
  + [[UMAT.v48, 12, '+48 V'], [UMAT.usb, 14, 'USB'], [UMAT.white, 9, 'L'], [UMAT.red, 9, 'R']].map(([c, w, t]) => box((c as P)[0] - (w as number) / 2, UM.y - 1, w as number, 9, 0.8, '#fff', SOFT, 0.5) + text((c as P)[0], UM.y + 5, t as string, 3.2, 's')).join('')
  + [28, 64, 100].map((x, i) => `<circle cx="${UM.x + x}" cy="${UM.y + 38}" r="9.5" fill="#fff" stroke="${SOFT}" stroke-width=".6"/><path d="M${UM.x + x} ${UM.y + 38}l${i === 2 ? '-5.5 6' : '-5.5 6'}" stroke="${INK}" stroke-width="1"/>` + text(UM.x + x, UM.y + 54, ['GAIN 1', 'GAIN 2', 'OUTPUT'][i], 3.4, 's')).join('')
  + box(UM.x + 80, UM.y + 100, 13, 9, 1, '#fff', SOFT, 0.5) + text(UM.x + 86.5, UM.y + 96.5, 'DIRECT MONITOR', 3, 's') + `<circle cx="${UMAT.phones[0]}" cy="${UMAT.phones[1] - 5}" r="4.5" fill="#fff" stroke="${SOFT}" stroke-width=".6"/>` + text(UMAT.phones[0], UM.y + 96.5, 'phones', 3, 's')
const supply = (now: boolean) => box(300, 14, 34, 30, 3, now ? '#fde0d9' : PALE, now ? CORAL : LINE, 0.8) + text(317, 31, '27 W', 5, 's')
const monitor = (now: boolean) => box(196, -8, 78, 48, 3, now ? '#fde0d9' : PALE, now ? CORAL : LINE, 0.8) + box(200, -4, 70, 40, 1, '#fff', LINE, 0.4) + text(235, 18, 'borrowed screen', 5, 's')
const hub = (now: boolean) => { const x = 118, y = 12; return box(x, y, 31, 24, 2, now ? '#fde0d9' : PALE, now ? CORAL : LINE, 0.8) + cable([[x + 6, y], [x + 2, y - 14]], now, CORAL, 1.6) + cable([[x + 24, y], [x + 28, y - 14]], now, CORAL, 1.6) + box(x - 5, y - 28, 14, 14, 1, '#fff', SOFT, 0.5) + text(x + 2, y - 19.5, 'A', 5, 'b') + box(x + 22, y - 26, 12, 12, 3, '#fff', SOFT, 0.5) + text(x + 28, y - 18, 'C', 5, 'b') }
const mixer = (now: boolean) => box(20, 4, 74, 30, 3, now ? '#fde0d9' : PALE, now ? CORAL : LINE, 0.8) + text(57, 13, 'mixer, back', 4.4, 's') + [[38, 'L'], [50, 'R']].map(([x, t]) => `<circle cx="${x}" cy="26" r="4" fill="#fff" stroke="${SOFT}" stroke-width=".6"/>` + text(+x, 27.4, t as string, 4, 's')).join('') + text(66, 27.4, 'LINE', 4.4, 'b')
const pico = (now: boolean) => { const x = 198, y = 176; return box(x, y, 51, 21, 1.5, now ? '#fde0d9' : PALE, now ? CORAL : LINE, 0.8) + box(x - 1.5, y + 6.5, 6, 8, 0.6, '#fff', SOFT, 0.5) + `<circle cx="${x + 13}" cy="${y + 7.5}" r="2.2" fill="#fff" stroke="${INK}" stroke-width=".6"/>` + text(x + 32, y + 9, 'Pico 2 H', 4.2, 's') }
const screen9 = (now: boolean) => box(330, 66, 140, 222.5 * 0.62, 4, now ? '#fde0d9' : PALE, now ? CORAL : LINE, 0.8) + box(344, 92, 112, 86, 2, '#fff', LINE, 0.4) + text(400, 128, 'back of the screen', 5.4, 's') + text(400, 137, '(drawn shorter)', 4.4, 's') + box(334, 100, 5, 22, 0.6, '#fff', SOFT, 0.6) + box(334, 148, 5, 8, 0.6, '#fff', SOFT, 0.6)

type Desk = { id: string; view: [number, number, number, number]; body: string }
const call = (x: number, y: number, tx: number, ty: number, lines: string[], anchor = 'start') => `<path d="M${n(tx)} ${n(ty)}L${n(x)} ${n(y)}" stroke="${INK}" stroke-width=".5" fill="none"/><circle cx="${n(x)}" cy="${n(y)}" r="1.1" fill="${INK}"/>` + lines.map((l, i) => text(tx + (anchor === 'start' ? 1.5 : -1.5), ty + 1.5 + i * 5.4, l, 4.6, i ? 's' : 'b', anchor)).join('')
const wires = {
  power: (now: boolean) => cable([[317, 44], [317, 66], [AT.power[0], 66], [AT.power[0], AT.power[1] - 2]], now) + plug(AT.power[0], AT.power[1] - 6, 9, 14, now),
  hdmi: (now: boolean) => cable([[235, 40], [235, 60], [AT.hdmi[0], 74], [AT.hdmi[0], AT.hdmi[1] - 2]], now) + plug(AT.hdmi[0], AT.hdmi[1] - 6, 8, 12, now),
  um: (now: boolean) => cable([[AT.usb2[0] - 3, AT.usb2[1] + 3.6], [172, AT.usb2[1] + 3.6], [172, 46], [UMAT.usb[0], 46], [UMAT.usb[0], UM.y]], now) + plug(AT.usb2[0] - 7, AT.usb2[1] + 3.6, 15, 6, now) + plug(UMAT.usb[0], UM.y - 6, 10, 13, now),
  pico: (now: boolean) => cable([[AT.usb2[0] - 3, AT.usb2[1] - 3.6], [180, AT.usb2[1] - 3.6], [180, 186.5], [197, 186.5]], now) + plug(AT.usb2[0] - 7, AT.usb2[1] - 3.6, 15, 6, now) + plug(191, 186.5, 13, 7, now),
  hub: (now: boolean) => cable([[AT.usb3[0] - 3, AT.usb3[1] + 3.6], [165, AT.usb3[1] + 3.6], [165, 24], [149, 24]], now) + plug(AT.usb3[0] - 7, AT.usb3[1] + 3.6, 15, 6, now),
  mixer: (now: boolean) => cable([[UMAT.white[0], UM.y], [UMAT.white[0], 40], [38, 40], [38, 30]], now, '#8a8c91', 2.4) + cable([[UMAT.red[0], UM.y], [UMAT.red[0], 47], [50, 47], [50, 30]], now, '#d6372b', 2.4) + plug(UMAT.white[0], UM.y - 5, 7, 11, now, '#8a8c91') + plug(UMAT.red[0], UM.y - 5, 7, 11, now, '#d6372b'),
  flat: (now: boolean) => `<path d="M${n(AT.disp1[0] - 1)} ${n(AT.disp1[1])}V80Q${n(AT.disp1[0] - 1)} 74 ${n(AT.disp1[0] + 6)} 74H306Q312 74 312 82V104Q312 111 319 111H336" fill="none" stroke="${now ? CORAL : '#b9bbc0'}" stroke-width="5" opacity=".9"/>`,
  five: (now: boolean) => cable([[AT.pin2[0], AT.pin2[1]], [AT.pin2[0], 164], [318, 164], [318, 154], [334, 154]], now, '#d6372b', 1.6, 6) + cable([[AT.pin6[0], AT.pin6[1]], [AT.pin6[0], 168], [322, 168], [322, 150.5], [334, 150.5]], now, '#3a3a3c', 1.6, 6),
}
const DESK: Desk[] = [
  { id: '1.1', view: [120, 78, 220, 92], body: computer(false) + box(AT.card[0] + 5, AT.card[1] - 5.5, 15, 11, 1, CORAL, '#b8432c', 0.6) + text(AT.card[0] + 12.5, AT.card[1] + 1.4, '32 GB', 3.6, 'w') + `<path d="M${AT.card[0] + 4} ${AT.card[1]}h-6" stroke="${INK}" stroke-width="1.2" marker-end="url(#t)"/><defs><marker id="t" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="5" markerHeight="5" orient="auto"><path d="M0 0L10 5L0 10z" fill="${INK}"/></marker></defs>`
    + tag(AT.card[0] + 29, AT.card[1], '3') + tag(242, 120, '1', false) + text(AT.card[0] + 8, AT.card[1] + 14, 'printed side down', 4.6, 's', 'start') + text(AT.card[0] + 8, AT.card[1] + 20, 'slot under the board', 4.6, 's', 'start') + call(AT.usb2[0] + 1, AT.usb2[1] + 5.4, 172, 152, ['USB sockets', 'to your left'], 'end') + call(pi(40, 52.5)[0], pi(40, 53)[1], pi(40, 52.5)[0] + 9, 162, ['the 40 pins towards you']) },
  { id: '1.2', view: [160, -14, 200, 176], body: monitor(true) + supply(true) + computer(false) + wires.hdmi(true) + wires.power(true) + tag(242, 120, '1', false) + tag(341, 28, '4') + tag(281, 6, '29') + call(AT.button[0] - 1, AT.button[1] - 5.5, 296, 104, ['light', 'green: running']) + text(297.5, 116.5, 'red: off', 4.6, 's', 'start') + text(AT.usb3[0] - 4, AT.usb3[1] + 1, 'keyboard here', 4.4, 's', 'end') },
  { id: '1.3', view: [132, 82, 212, 92], body: computer(false, { cooler: true, coolerNew: true }) + cable([[PI.x + 30, PI.y + 44], [PI.x + 22, PI.y + 47], [AT.fan[0], AT.fan[1]]], true, INK, 1.4, 4) + plug(AT.fan[0], AT.fan[1], 5, 4, true) + tag(266, 114, '2') + call(AT.fan[0], AT.fan[1], 196, 162, ['fan socket, 4 contacts'], 'end') + [pi(5.5, 41.5), pi(63, 14.5)].map(([x, y]) => `<circle cx="${n(x)}" cy="${n(y)}" r="2.6" fill="#fff" stroke="${INK}" stroke-width=".8"/>`).join('') + call(pi(5.5, 41.5)[0], pi(5.5, 41.5)[1], 294, 128, ['two white pins:', 'press both together']) },
  { id: '1.4', view: [14, 28, 330, 162], body: computer(false, { cooler: true }) + soundcard(true) + wires.um(true) + tag(94, 126, '5') + tag(262, 128, '1', false) + call(UMAT.v48[0], UM.y + 3, 24, 40, ['+48 V: OFF'], 'start') + call(UMAT.phones[0], UMAT.phones[1] - 5, 164, 178, ['headphones, plug of 6.3 mm']) + call(UM.x + 86.5, UM.y + 104, 104, 184, ['out, light off'], 'end') + call(AT.usb2[0] - 7, AT.usb2[1] + 4, 186, 164, ['USB 2, lower one']) },
  { id: '1.5', view: [14, -2, 200, 176], body: mixer(true) + soundcard(false) + wires.mixer(true) + tag(108, 33, '31') + tag(94, 126, '5', false) + call(UMAT.white[0], UM.y - 5, 160, 20, ['white: left, 1 (L)']) + call(UMAT.red[0], UM.y - 5, 160, 34, ['red: right, 2 (R)']) },
  { id: '1.6', view: [128, 84, 212, 122], body: computer(false, { cooler: true }) + pico(true) + wires.pico(true) + tag(262, 128, '1', false) + tag(262, 186, '16') + tag(170, 172, '17') + call(211, 183.5, 222, 170, ['BOOTSEL button']) + call(AT.usb2[0] - 8, AT.usb2[1] - 4, 172, 130, ['USB 2, upper one'], 'end') },
  { id: '1.7', view: [96, -22, 210, 184], body: computer(false, { cooler: true }) + hub(true) + wires.hub(true) + tag(262, 128, '1', false) + tag(133.5, 24, '13') + tag(165, 70, '14') + call(AT.usb3[0] - 8, AT.usb3[1] + 4, 160, 148, ['USB 3, lower one,', 'blue inside'], 'end') + text(133, 52, 'two more sockets stay empty', 4.4, 's') },
  { id: '1.8', view: [146, 60, 332, 150], body: screen9(true) + cable([[334, 154], [318, 154], [318, 176], [226, 176]], true, '#d6372b', 1.6, 6) + cable([[334, 150.5], [312, 150.5], [312, 168], [226, 168]], true, '#3a3a3c', 1.6, 6) + box(270, 164, 20, 16, 1.5, '#f3e3b5', '#b99b3e', 0.5) + tag(280, 158, 'E11') + tag(304, 144, '11') + tag(400, 80, '9') + text(222, 169.6, 'black: beeps with the metal', 4.6, 'b', 'end') + text(222, 177.6, 'red: silent', 4.6, 'b', 'end') + call(280, 180, 268, 194, ['two wires more, both joints taped'], 'end') + call(334, 152, 326, 122, ['which contact is 5 V:', 'not known (stop 1)'], 'end') },
  { id: '1.9', view: [150, 56, 328, 160], body: screen9(false) + computer(false, { cooler: true }) + wires.flat(true) + wires.five(true) + tag(262, 128, '1', false) + tag(400, 80, '9', false) + tag(296, 74, '10') + tag(296, 172, '11', false) + call(AT.pin2[0], AT.pin2[1], 268, 182, ['red on pin 2, black on pin 6', 'pin 2 is the last pin on the right,', 'in the row nearest to you'], 'end') + call(334, 111, 322, 128, ['?'], 'end') },
  { id: '1.10', view: [8, -22, 470, 232], body: [supply(false), wires.power(false), wires.flat(false), wires.five(false), screen9(false), mixer(false), computer(false, { cooler: true }), soundcard(false), wires.um(false), wires.mixer(false), hub(false), wires.hub(false), pico(false), wires.pico(false)].join('') + ([['1', 262, 128], ['4', 341, 28], ['5', 94, 126], ['9', 400, 80], ['13', 133.5, 24], ['16', 262, 186]] as [string, number, number][]).map(([t, x, y]) => tag(x, y, t, false, 1.9)).join('') },
]

// ---- the breadboard
const HOLE = 2.54, col = (c: number) => 12 + c * HOLE
const ROW: Record<string, number> = { 'T+': 8, 'T-': 10.54, j: 18, i: 20.54, h: 23.08, g: 25.62, f: 28.16, e: 35.78, d: 38.32, c: 40.86, b: 43.4, a: 45.94, 'B-': 53.4, 'B+': 55.94 }
export const hole = (h: string): P => /^[TB]/.test(h) ? [col(+h.slice(2)), ROW[h.slice(0, 2)]] : [col(+h.slice(1)), ROW[h[0]]]
function breadboard(step: string, order: string[]) {
  const upTo = BOARD.filter((b) => order.indexOf(b.step) <= order.indexOf(step))
  let s = box(8, 3, 168, 58, 2, '#fbfbfb', LINE, 0.6) + `<path d="M12 31.97H172" stroke="${PALE}" stroke-width="3"/>`
  for (const [r, c] of [['T+', COLOURS.RED], ['B+', COLOURS.RED], ['T-', COLOURS.BLUE], ['B-', COLOURS.BLUE]]) s += `<path d="M12 ${ROW[r] + (r[1] === '+' ? (r[0] === 'T' ? -1.9 : 1.9) : r[0] === 'T' ? 1.9 : -1.9)}H172" stroke="${c}" stroke-width=".5"/>` + text(10.2, ROW[r] + 1, r[1] === '+' ? '+' : '−', 3.4, 'b')
  let dots = ''
  for (let c = 1; c <= 63; c++) for (const y of Object.values(ROW)) dots += `M${n(col(c) - 0.4)} ${n(y)}h.8`
  s += `<path d="${dots}" stroke="#8f9196" stroke-width=".8"/>`
  for (const r of 'abcdefghij') s += text(10.2, ROW[r] + 0.9, r, 2.5, 's')
  for (let c = 5; c <= 60; c += 5) s += text(col(c), 33, `${c}`, 2.5, 's')
  // the Pico
  const x0 = col(1) - 1.4, now0 = step === '2.1'
  s += box(x0, ROW.h - 1.7, 51, 21.2, 1.2, now0 ? '#f9b3a4' : '#dfe3e0', now0 ? CORAL : SOFT, 0.5) + box(x0 - 1.8, 28.5, 6, 7.6, 0.6, '#fff', SOFT, 0.4) + text(x0 + 27, 33, 'Pico 2 H (16)', 3.4, 'b')
  for (let leg = 1; leg <= 40; leg++) { const [x, y] = hole(legHole(leg)); const used = upTo.some((b) => [b.a, b.b].some((h) => h && !/^[TB]/.test(h) && h.slice(1) === legHole(leg).slice(1) && ('abcde'.includes(h[0]) === leg <= 20))); s += `<circle cx="${n(x)}" cy="${n(y)}" r="${used ? 1 : 0.7}" fill="${used ? INK : '#9a9ca1'}"/>`; if (used) s += text(x, leg <= 20 ? y - 1.6 : y + 3, `${leg}`, 1.95, 'b') }
  const isNew = (b: Bit) => b.step === step, dim = (b: Bit) => isNew(b) ? '' : ' opacity=".28"'
  for (const b of upTo.filter((b) => b.kind !== 'out').sort((a, b) => +isNew(a) - +isNew(b))) {
    const [a, c] = [hole(b.a), hole(b.b!)]
    if (b.kind === 'wire') { const bow = Math.min(9, 3 + Math.hypot(c[0] - a[0], c[1] - a[1]) * 0.12), up = a[1] < 32 && c[1] < 32 ? -1 : 0; s += `<g${dim(b)}><path d="M${n(a[0])} ${n(a[1])}C${n(a[0] + (up ? 0 : bow))} ${n(a[1] + up * bow)} ${n(c[0] + (up ? 0 : bow))} ${n(c[1] + up * bow)} ${n(c[0])} ${n(c[1])}" fill="none" stroke="${b.colour}" stroke-width="1.1"/><circle cx="${n(a[0])}" cy="${n(a[1])}" r=".9" fill="${b.colour}"/><circle cx="${n(c[0])}" cy="${n(c[1])}" r=".9" fill="${b.colour}"/></g>`; continue }
    const mx = (a[0] + c[0]) / 2, my = (a[1] + c[1]) / 2, ang = Math.atan2(c[1] - a[1], c[0] - a[0]) * 180 / Math.PI, cap = b.what!.includes('F')
    s += `<g${dim(b)}><path d="M${n(a[0])} ${n(a[1])}L${n(c[0])} ${n(c[1])}" stroke="${SOFT}" stroke-width=".6"/><g transform="translate(${n(mx)} ${n(my)}) rotate(${n(ang)})">${cap ? `<ellipse rx="1.9" ry="1.5" fill="#e8a33d" stroke="${INK}" stroke-width=".3"/>` : box(-2.9, -0.95, 5.8, 1.9, 0.9, b.what === '4.7 kΩ' ? '#e9d7b4' : b.what === '330 Ω' ? '#f2c14e' : '#9ec7e8', INK, 0.3)}</g></g>`
  }
  // wires that leave the board: labels in a row above or below it
  const outs = upTo.filter((b) => b.kind === 'out' && isNew(b)).map((b) => ({ b, at: hole(b.a) }))
  for (const low of [false, true]) {
    const list = outs.filter((o) => (o.at[1] > 32) === low).sort((p, q) => p.at[0] - q.at[0]); if (!list.length) continue
    const wide = list.map((o) => o.b.to!.length * 2.25 + 6), xs = list.map((o) => o.at[0])
    for (let k = 0; k < 300; k++) { for (let i = 0; i < xs.length - 1; i++) { const gap = (wide[i] + wide[i + 1]) / 2 - (xs[i + 1] - xs[i]); if (gap > 0) { xs[i] -= gap / 2; xs[i + 1] += gap / 2 } } const l = 9 + wide[0] / 2 - xs[0], r = xs.at(-1)! + wide.at(-1)! / 2 - 175; if (l > 0) xs.forEach((_, i) => { xs[i] += l }); else if (r > 0) xs.forEach((_, i) => { xs[i] -= r }) }
    list.forEach((o, i) => { const y = low ? 76 : -12, [x, hy] = o.at; s += `<g data-out="${esc(o.b.to!)}"><path d="M${n(x)} ${n(hy)}C${n(x)} ${n(low ? 64 : 0)} ${n(xs[i])} ${n(low ? 62 : 2)} ${n(xs[i])} ${n(low ? y - 4 : y + 3)}" fill="none" stroke="${o.b.colour}" stroke-width="1.1"/><circle cx="${n(x)}" cy="${n(hy)}" r="1" fill="${o.b.colour}"/>${text(xs[i], low ? y : y, o.b.to!, 4, 'b')}</g>` })
  }
  const lowOut = outs.some((o) => o.at[1] > 32), highOut = outs.some((o) => o.at[1] < 32), y0 = highOut ? -18 : 0, parts = [...new Set(upTo.filter((b) => b.kind === 'part' && isNew(b)).map((b) => b.what!))]
  const y1 = lowOut ? 81 : 64
  let legend = ''; parts.forEach((p, i) => { const x = 14 + i * 40, c = upTo.filter((b) => isNew(b) && b.what === p).length; legend += (p.includes('F') ? `<ellipse cx="${x}" cy="${y1 + 3}" rx="2.4" ry="1.9" fill="#e8a33d" stroke="${INK}" stroke-width=".3"/>` : box(x - 3.4, y1 + 1.8, 6.8, 2.4, 1.1, p === '4.7 kΩ' ? '#e9d7b4' : p === '330 Ω' ? '#f2c14e' : '#9ec7e8', INK, 0.3)) + text(x + 5, y1 + 4.4, `${p} × ${c}`, 4, 'b', 'start') })
  return svg(step, 4, y0, 176, y1 - y0 + (parts.length ? 8 : 0), s + legend)
}
export const BOARD_STEPS = ['2.1', '2.3', '2.4', '2.5', '2.6', '2.7', '2.8', '3.2', '3.7']

// ---- what to solder to: the contacts of the parts, seen from the side that the text names
function contacts() {
  const pad = (x: number, y: number, t: string, colour: string, dy = -5) => `<circle cx="${x}" cy="${y}" r="2.4" fill="${colour}" stroke="${INK}" stroke-width=".4"/>` + text(x, y + dy, t, 4.4, 'b')
  let s = ''
  // the key from below, the knob from below, the slider from below
  s += box(8, 16, 31, 31, 3) + `<circle cx="23.5" cy="31.5" r="4.4" fill="#fff" stroke="${SOFT}" stroke-width=".6"/>` + pad(16, 22, '', COLOURS.BLUE) + pad(29, 19.5, '', COLOURS.DARK) + text(23.5, 55, 'Key 19, from below', 4.6, 'b') + text(23.5, 61, 'two contacts, no direction', 4.2, 's')
  s += box(62, 16, 28, 28, 2) + `<circle cx="76" cy="30" r="6.5" fill="#fff" stroke="${SOFT}" stroke-width=".6"/>` + pad(82, 46, 'A', COLOURS.BLUE, 7) + pad(76, 46, 'C', COLOURS.DARK, 7) + pad(70, 46, 'B', COLOURS.BLUE, 7) + pad(71, 13, '', COLOURS.BLUE) + pad(81, 13, '', COLOURS.DARK) + text(76, 8, 'push', 4.4, 'b') + text(76, 60, 'Knob 20, from below', 4.6, 'b') + text(76, 66, 'seen from the shaft: A C B', 4.2, 's')
  s += box(110, 24, 116, 16, 2) + `<path d="M124 32H212" stroke="#fff" stroke-width="3"/>` + ([['2', 27, COLOURS.GREEN], ['1', 30.6, COLOURS.DARK], ["1'", 34.2, COLOURS.DARK], ["2'", 37.8, COLOURS.GREEN]] as [string, number, string][]).map(([t, y, c]) => `<circle cx="112" cy="${y}" r="1.5" fill="${c}"/>` + text(108.4, y + 1.4, t, 3.8, 'b', 'end')).join('')
    + ([['3', 29], ["3'", 35.6]] as [string, number][]).map(([t, y]) => `<circle cx="224" cy="${y}" r="1.5" fill="${COLOURS.RED}"/>` + text(228, y + 1.4, t, 3.8, 'b', 'start')).join('') + text(168, 55, 'Slider 21: contacts at both ends', 4.6, 'b') + text(168, 61, "join 1 with 1', and 3 with 3'. The drawing is of a sister part: measure first", 4.2, 's')
  return svg('2.2', -12, 0, 250, 72, s)
}

// ---- how the contacts of the sensor chip are counted. The names come from its datasheet
function chip() {
  const NAME: Record<number, string> = { 1: 'the dot', 5: '5: beeps with GND', 11: '11: beeps with 3.3', 12: '12: beeps with 3.3' }
  let s = box(60, 10, 40, 52, 1.5, '#4a4b50', INK, 0.6) + `<circle cx="66" cy="16" r="2" fill="#fff"/>` + text(80, 38, 'S2', 6, 'w b')
  for (let i = 1; i <= 14; i++) {
    const left = i <= 7, y = 16 + (left ? i - 1 : 14 - i) * 6.6, x = left ? 52 : 100, say = NAME[i], now = [5, 11, 12].includes(i)
    s += `<rect x="${x}" y="${n(y - 1.5)}" width="8" height="3" fill="${now ? CORAL : '#c9cbd0'}" stroke="${INK}" stroke-width=".3"/>` + text(left ? 49 : 111, y + 1.5, say && i !== 1 ? say : `${i}`, now ? 4.8 : 4.4, now ? 'b' : 's', left ? 'end' : 'start')
  }
  return svg('3.6', 0, -18, 160, 118, s + text(80, -8, 'The chip from above', 6, 'b') + text(80, 75, 'Turn the board until the dot is at the top left.', 5, 's') + text(80, 82, 'Count down the left side, then up the right side.', 5, 's'))
}

// ---- the wiring diagram, A4 lying down
export function wiringBoard() {
  const W = 297, H = 200, x0 = 126, y0 = 26, gap = 7.6; let s = text(148.5, 10, 'Button board: which wire goes where', 7, 'b') + text(148.5, 16.5, 'Seen from above. Never built. 3.3 V only. Unplug the USB cable before you move a wire.', 4, 's')
  s += box(x0, y0 - 6, 45, 20 * gap + 6, 3, '#eef1ef', SOFT, 0.6) + box(x0 + 17, y0 - 7, 11, 7, 1, '#fff', SOFT, 0.5) + text(x0 + 22.5, y0 - 2.4, 'USB', 3, 's') + `<g transform="rotate(-90 ${x0 + 22.5} ${y0 + 76})">${text(x0 + 22.5, y0 + 77.6, 'Pico 2 H (16)', 4.6, 'b')}</g>`
  const ground = [3, 8, 13, 18, 23, 28, 33, 38], no = [30, 37, 39, 40]
  const plugOf = (leg: number) => PLUGS.flatMap((p) => p.contacts.map((c, i) => ({ p, c, i: i + 1 }))).filter(({ c }) => +c.leg.split(' ')[0] === leg)
  for (let leg = 1; leg <= 40; leg++) {
    const left = leg <= 20, y = y0 + (left ? leg - 1 : 40 - leg) * gap + 1, x = left ? x0 : x0 + 45, d = left ? -1 : 1, pin = PINS.find((p) => p.leg === leg), anchor = left ? 'end' : 'start'
    const is = pin ? `GP${pin.gp}` : leg === 33 ? 'AGND' : leg === 35 ? 'VREF' : leg === 36 ? '3V3' : ground.includes(leg) ? 'GND' : no.includes(leg) ? 'no' : ''
    s += `<circle cx="${x}" cy="${n(y)}" r="1.5" fill="${ground.includes(leg) ? INK : leg === 36 || leg === 35 ? COLOURS.RED : pin?.to ? COLOURS.BLUE : '#c4c6ca'}"/>` + text(x - d * 3, y + 1.3, `${leg}`, 3.6, 'b', left ? 'start' : 'end') + text(x - d * 9, y + 1.3, is, 3, 's', left ? 'start' : 'end')
    const to = pin?.to ? [pin.to, pin.part] : leg === 33 ? ['Tempo, bottom', "slider 1 and 1', and both 100 nF"] : leg === 35 ? ['Tempo, top', "slider 3 and 3'. Nothing else"] : leg === 36 ? ['3.3 V', 'all resistors to 3.3 V, sensor board'] : leg === 38 ? ['Ground', 'all keys, lights, sensor, touch board'] : no.includes(leg) ? ['connect nothing', ''] : null
    if (!to) continue
    const dead = no.includes(leg), pl = leg === 36 ? PLUGS.filter((p) => p.id === 'P4').map((p) => ({ p, c: p.contacts[0], i: 1 })) : plugOf(leg)
    s += `<path d="M${x + d * 1.5} ${n(y)}h${d * 13}" stroke="${dead ? '#c4c6ca' : ground.includes(leg) ? INK : leg === 35 || leg === 36 ? COLOURS.RED : COLOURS.BLUE}" stroke-width=".9"${dead ? ' stroke-dasharray="1.5 1.5"' : ''}/>`
    s += text(x + d * 16, y + (to[1] ? 0 : 1.4), to[0], 4, dead ? 's' : 'b', anchor); if (to[1]) s += text(x + d * 16, y + 3.6, to[1], 3, 's', anchor)
    if (pl[0]) s += `<rect x="${left ? 8 : W - 40}" y="${n(y - 2.6)}" width="32" height="5.2" rx="2.6" fill="${INK}"/>` + text(left ? 24 : W - 24, y + 1.2, `${pl[0].p.id} contact ${pl[0].i}`, 3.4, 'w b')
  }
  s += PLUGS.map((p, i) => text(12 + (i % 3) * 94, 186 + Math.floor(i / 3) * 6, `${p.id} ${p.name}: ${p.contacts.length} contacts, ${p.step === '5.1' ? 'screen sheet' : 'field sheet'}`, 3.8, 's', 'start')).join('')
  return svg('wiring-board', 0, 0, W, H, s)
}
export function wiringBox() {
  const W = 297; let s = text(148.5, 10, 'The whole player: which cable goes where', 7, 'b') + text(148.5, 16.5, 'Seen from above, as in the box: you stand at the bottom. Never built.', 4, 's')
  const dev = (x: number, y: number, w: number, h: number, id: string, name: string, sub = '') => box(x, y, w, h, 3, PALE, SOFT, 0.6) + tag(x + w / 2, y + 7, id) + text(x + w / 2, y + 16.5, name, 4.4, 'b') + (sub ? text(x + w / 2, y + 22, sub, 3.4, 's') : '')
  const port = (x: number, y: number, t: string, anchor = 'middle', dx = 0, dy = 0) => box(x - 2.5, y - 2, 5, 4, 0.6, '#fff', INK, 0.4) + text(x + dx, y + dy, t, 3.1, 's', anchor)
  const no = (x: number, y: number, id: string) => `<circle cx="${x}" cy="${y}" r="4" fill="#fff" stroke="${CORAL}" stroke-width=".9"/>` + text(x, y + 1.6, id, 4.4, 'b')
  // back wall
  s += `<path d="M10 34H287" stroke="${INK}" stroke-width="1.4"/>` + text(287, 31, 'back wall: outside is above this line', 3.6, 's', 'end')
  s += dev(98, 64, 60, 60, '1', 'Computer', 'cooler 2, card 3') + dev(196, 64, 76, 46, '5', 'Test sound card', 'its front shows in the back wall') + dev(98, 146, 60, 34, '16', 'Button board', 'Pico 2 H on a carrier') + dev(210, 146, 62, 34, '9', 'Screen', 'under the screen sheet')
  s += box(16, 36, 44, 16, 2, PALE, SOFT, 0.6) + tag(38, 43, '7') + text(28, 49.5, 'left', 3.4, 's') + text(48, 49.5, 'right', 3.4, 's') + box(170, 36, 26, 14, 2, PALE, SOFT, 0.6) + tag(183, 43, '13') + text(199, 42, 'music sockets', 3.8, 'b', 'start') + text(199, 47, 'USB-A and USB-C', 3.4, 's', 'start')
  s += cable([[98, 116], [82, 116], [82, 139], [244, 139], [244, 110]], true) + cable([[98, 110], [74, 110], [74, 163], [98, 163]], true)
  s += cable([[218, 110], [218, 134], [28, 134], [28, 52]], true, '#8a8c91') + cable([[208, 110], [208, 129], [48, 129], [48, 52]], true, '#d6372b')
  s += cable([[120, 64], [120, 57], [178, 57], [178, 156], [210, 156]], true, '#f3a493', 4) + cable([[152, 124], [152, 143], [190, 143], [190, 170], [210, 170]], true, '#d6372b', 1.6)
  s += cable([[98, 96], [66, 96], [66, 43], [170, 43]], true) + cable([[148, 24], [148, 64]], true)
  s += no(82, 123, '8') + no(74, 150, '17') + no(66, 70, '14') + no(28, 90, '6') + no(48, 90, '6') + no(148, 27, '4') + no(178, 90, '10') + no(164, 143, '11')
  s += port(98, 116, 'USB 2 lower', 'start', 4, 1) + port(98, 110, 'USB 2 upper', 'start', 4, 1) + port(98, 96, 'USB 3 lower', 'start', 4, 1) + port(120, 64, '') + port(148, 64, '') + port(152, 124, 'pins 2 and 6', 'end', -4, -1.5) + port(98, 163, '') + port(244, 110, 'USB', 'middle', 0, -3.4) + port(218, 110, 'L', 'middle', 0, -3.4) + port(208, 110, 'R', 'middle', 0, -3.4) + port(210, 156, '') + port(210, 170, '') + port(170, 43, '')
  // the plugs of the controls
  const plugs: [string, number][] = [['P1', 20], ['P2', 58], ['P5', 92], ['P3', 134], ['P4', 176], ['P6', 226]]
  for (const [id, x] of plugs) { const p = PLUGS.find((q) => q.id === id)!, px = 104 + plugs.findIndex((q) => q[0] === id) * 9.6, w = p.name.length * 2.2 + 12; s += cable([[px, 180], [px, 185], [x + w / 2, 188], [x + w / 2, 195]], true, COLOURS.BLUE, 1.2, 3) + `<rect x="${x}" y="194" width="${w}" height="6.4" rx="3.2" fill="${INK}"/>` + text(x + w / 2, 198.6, `${id} ${p.name}`, 3.8, 'w b') }
  return svg('wiring-box', 0, 0, W, 204, s)
}

export function flatDrawings(): Record<string, string> {
  const out: Record<string, string> = {}
  for (const d of DESK) out[d.id] = svg(d.id, d.view[0], d.view[1], d.view[2], d.view[3], d.body)
  for (const s of BOARD_STEPS) out[s] = breadboard(s, BOARD_STEPS)
  out['2.2'] = contacts(); out['3.6b'] = chip(); out['wiring-board'] = wiringBoard(); out['wiring-box'] = wiringBox()
  return out
}
if (import.meta.main) for (const [k, v] of Object.entries(flatDrawings())) await Bun.write(`${import.meta.dir}/out/drawings/${k}.svg`, v)
