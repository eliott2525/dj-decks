// A rough cost of the metal case: the first Plate against the second round with a 190 mm wheel. How it works is in COST.md.
//   bun scripts/cost.js            measures the models, prints the sums, writes src/body-page/cost.json and the tables in COST.md
//   bun scripts/cost.js --check    compares both files with a fresh calculation. In COST.md it reads the tables, the amounts in the text and the prices
import { readFileSync, writeFileSync } from 'node:fs'
import { load } from './bundle.js'

const [plate, body] = await load(['plate', 'body190']), A = plate.build(), B = body.build()

// ---- measured on the models, in mm. The set is two players and one mixer.
const loopLength = (p) => p.reduce((s, [x, z], i) => { const [a, b] = p[(i + 1) % p.length]; return s + Math.hypot(a - x, b - z) }, 0)
const size = (p) => { const x = p.map((q) => q[0]), z = p.map((q) => q[1]); return (Math.max(...x) - Math.min(...x)) * (Math.max(...z) - Math.min(...z)) / 1e6 } // m2 of the rectangle it is cut from
const area = (p) => Math.abs(p.reduce((s, [x, z], i) => { const [a, b] = p[(i + 1) % p.length]; return s + x * b - a * z }, 0)) / 2e6
const KEYS = ['n', 'blank', 'metal', 'cut', 'rim', 'thick']
const piece = (outline, holes, n, t) => { const rim = loopLength(outline) / 1000, cut = rim + holes.reduce((s, h) => s + loopLength(h), 0) / 1000; return { n, t, blank: size(outline) * n, metal: (area(outline) - holes.reduce((s, h) => s + area(h), 0)) * n, rim: rim * n, cut: cut * n, thick: t > 5 ? cut * n : 0 } } // `rim`: the outline alone. `thick`: metres cut in metal thicker than 5 mm
const round_ = (r) => Array.from({ length: 24 }, (_, i) => [Math.cos((i / 12) * Math.PI) * r, Math.sin((i / 12) * Math.PI) * r])
const many = (id) => (/^player/.test(id) || id === 'A' ? 2 : 1)
const sum = (list) => list.reduce((s, p) => { for (const k of KEYS) s[k] = (s[k] ?? 0) + p[k]; s.kg = (s.kg ?? 0) + p.blank * p.t * 2.66; return s }, {})
/** How many loose pieces a mesh has: triangles that share a corner belong together. */
function loose(o) {
  const g = o.geometry, p = g.attributes.position, at = new Map(), up = [], root = (i) => { while (up[i] !== i) i = up[i] = up[up[i]]; return i }
  const id = Array.from({ length: p.count }, (_, i) => { const k = [p.getX(i), p.getY(i), p.getZ(i)].map((v) => Math.round(v * 500)).join(); if (!at.has(k)) { at.set(k, up.length); up.push(up.length) } return at.get(k) })
  const n = g.index?.count ?? p.count, v = (i) => id[g.index ? g.index.getX(i) : i]
  for (let i = 0; i < n; i += 3) { up[root(v(i))] = root(v(i + 1)); up[root(v(i + 1))] = root(v(i + 2)) }
  return new Set(up.map((_, i) => root(i))).size
}
/** Counts the parts of the second round whose name or role fits, for the whole set. `inside`: only below a group with this name. */
const count = (role, inside = /./) => B.boxes.filter((b) => b.group).reduce((s, b) => { let n = 0; const walk = (o, ok) => { ok ||= inside.test(o.name ?? ''); if (ok && o.isMesh && role.test(o.userData.role ?? '')) n += loose(o); for (const c of o.children) walk(c, ok) }; walk(b.group, false); return s + n * many(b.id) }, 0)

const HOLE = round_(1.7) // the hole for a screw: the models only draw its head
const top = (faces, t) => faces.map((f) => ({ ...piece(f.outline, [...f.cuts.map((c) => c.outline), ...Array(4).fill(HOLE)], many(f.id), t), id: f.id })) // four screws hold each sheet, in both designs
const topB = top(B.faces, 4), topA = top(A.faces, 8) // the first design is drawn 7 mm thick. That is no stock size, so I take 8 mm
const flat = Object.entries(B.plates).flatMap(([k, list]) => list.map((p) => ({ ...p, n: p.n * many(k), box: k }))), BLOCK = /block|bracket/i, laid = flat.filter((p) => !BLOCK.test(p.id)) // blocks and brackets are sawn and get threads: they have their own row
const bodyB = laid.map((p) => piece(p.outline, p.holes, p.n, p.t))
// The black body of the first Plate is only a solid block in the model. I take the same five kinds of pieces around it: two sides, a floor, two walls. Its sockets are the same, so its walls get the holes of the second round.
const AIR = 39 // small holes in each side of the first Plate, radius 1.6
const bodyA = A.boxes.filter((b) => b.group).flatMap(({ id, group }) => {
  const o = group.children.find((c) => c.userData.role === 'plinth'), g = o.geometry.clone().toNonIndexed(), p = g.attributes.position; g.computeBoundingBox()
  const { min, max } = g.boundingBox, w = max.x - min.x, h = max.y - min.y, d = max.z - min.z, n = many(id), holes = (wall) => flat.find((q) => q.id === wall && q.box === (id === 'A' ? 'player' : 'mixer'))?.holes ?? []
  let side = 0, around = 0 // the side is every triangle that looks to the left, the rest of the skin is the outline times the width
  for (let i = 0; i < p.count; i += 3) { const [a, b, c] = [0, 1, 2].map((k) => [p.getX(i + k), p.getY(i + k), p.getZ(i + k)]), u = b.map((v, k) => v - a[k]), v = c.map((q, k) => q - a[k]), N = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]], s = Math.hypot(...N) / 2; if (!s) continue; if (Math.abs(N[0] / s / 2) > 0.7) side += s / 2; else around += s }
  const box = (a, b, t, cuts = []) => piece([[0, 0], [a, 0], [a, b], [0, b]], cuts, n, t), front = 24, rim = around / w / 1000 // mm: the low front wall
  return [{ n: 2 * n, t: 4, thick: 0, blank: (2 * n * d * h) / 1e6, metal: 2 * n * (side / 1e6 - AIR * area(round_(1.6))), rim: 2 * n * rim, cut: 2 * n * (rim + (AIR * loopLength(round_(1.6))) / 1000) }, box(w - 8, d - 6, 3), box(w - 8, h - 4, 3, holes('back')), box(w - 8, front, 3, holes('front'))]
})
const M = { first: { top: sum(topA), body: sum(bodyA) }, second: { top: sum(topB), body: sum(bodyB) } }

// Screws and threads. The first design has no drawn screws: I give its body the screws of the second round, and four for each plate.
const lids = count(/^screw$/, /^lid-/), bodyScrews = count(/^screwBody$/), four = 4 * M.first.top.n
// Blocks and brackets, by name: from the list of pieces, or else from the drawing. If the model has none, I assume one block for each screw of a grey sheet.
const listed = flat.filter((p) => BLOCK.test(p.id)).reduce((s, p) => s + p.n, 0), drawn = listed || count(/^(?!screw|dark)/, BLOCK), blocksB = drawn || lids
const SCREW = { first: four + bodyScrews, second: lids + bodyScrews }, BLOCKS = { first: Math.round((blocksB * SCREW.first) / SCREW.second), second: blocksB } // the first design gets as many blocks for each screw
// Openings of the first Plate that lie too close to its bend. A rule for bending: at least 2.5 x the thickness between a hole and the bend.
const fold = plate.params.bend, near = A.faces.map((f) => { const gaps = f.cuts.map(({ outline }) => { const z = outline.map((q) => q[1]); return Math.max(Math.min(...z) - fold.z, fold.z - fold.length - Math.max(...z)) }); return { id: f.id, gap: Math.min(...gaps) } }), late = near.filter((x) => x.gap < 2.5 * 8).reduce((s, x) => s + many(x.id), 0)
const RADIUS = fold.length / ((fold.angle * Math.PI) / 180) // of the bend, in mm

// ---- published prices, without sales tax. [low, high]
const USD = 1 / 1.0678, CHF = 1 / 0.9249, GBP = 1 / 0.8367, TAX = 1.19 // ECB, 23 December 2026. German sales tax, for prices that include it
const KILO = 6.2, ORDER_LASER = 30 // euro for a kilo of AlMg3, and the smallest order of that shop
const SHEET = { thin: 189.59, thick: 198.61 / TAX } // euro for a square metre, sawn to size: 4 mm, 8 mm
const LASER = { thin: [1.4 * USD, 5 * USD * 2], thick: [3 * USD, 10 * USD * 2] } // euro for a metre. Thin: the price for 3 mm to the price for 6 mm. Thick: 6 mm to 10 mm. The high end is doubled for a European shop: my estimate
const EACH = [10, 20] // euro for each piece: loading, sorting, packing. Estimate from two examples of one shop
const HOUR = [70, 120], TURN = [60, 120], SETUP = [30, 90], BLAST = [78, 220] // an hour of milling or handwork, an hour of turning, preparing a machine, an hour of blasting
const BEND = { setup: [30, 110], program: [0, 95], each: [0.5, 5] }
const NATURAL = [24.63, 60 / TAX], BLACK = [56.72, 95 / TAX], ORDER = [80.78, 150], BENT = [1.2, 1.5] // euro for a square metre, and for the smallest order. Bent plates cost more
const BOX = [12.97, 25.2 * CHF] // 100 screws
const FRONT = [216 / TAX, 348 / TAX] // one finished front plate of similar size, from one shop

const add = (...r) => r.reduce(([a, b], [c, d]) => [a + c, b + d], [0, 0]), times = ([a, b], n, m = n) => [a * n, b * m]
const metal = (m, square) => [m.kg * KILO, m.blank * square], laser = (m) => add(times(LASER.thin, m.cut - m.thick), times(LASER.thick, m.thick), times(EACH, m.n))
const dip = (m, price, more = [1, 1]) => { const skin = 2 * m.metal; return [Math.max(ORDER[0], skin * price[0] * more[0]), Math.max(ORDER[1], skin * price[1] * more[1])] }
const minutes = (a, b) => [(HOUR[0] * a) / 60, (HOUR[1] * b) / 60]
const soft = (m) => minutes(10 * m.rim, 20 * m.rim) // my estimate: 10 to 20 minutes for each metre of grey outline
const threads = (k) => minutes(1.5 * SCREW[k] + 1 * BLOCKS[k], 3 * SCREW[k] + 3 * BLOCKS[k]) // my estimate: 1.5 to 3 minutes for each screw with its thread, 1 to 3 minutes to saw a block. The metal in a block costs a few cents
const after = (n) => (n ? [0, SETUP[1] + HOUR[1] * n] : [0, 0]) // low: the shop bends the plate with all its holes. High: it cuts the big holes later, one hour for each plate
const bent = (n) => add(BEND.setup, times(BEND.program, n > 1 ? 2 : 1), times(BEND.each, n))

const S = {
  lto: ['Price per kilo and smallest order, laserteile-online.eu', 'https://laserteile-online.eu/en/laser-cutting-cost'], shopper: ['4 mm sheet cut to size, metallshopper.de', 'https://metallshopper.de/Aluminiumblech-4mm'],
  zem: ['Laser price per metre, zemlaser.com', 'https://zemlaser.com/laser-cutting-cost-per-meter/'], simone: ['Example prices, Simone Blechtechnik', 'https://konfigurator.simone.ch/wissen/laserzuschnitt-preis'],
  mill: ['Workshop prices, Germany 2026, clean-invoice.com', 'https://www.clean-invoice.com/feinwerkmechanik/kosten-und-kalkulation-feinwerkmechanik'], kersch: ['Stock list without 7 mm, Kerschgens', 'https://kerschgens.de/app/uploads/2024/01/Kerschgens_Liste_2022_DE_03_Bleche.pdf'],
  fut: ['Bending prices, futronika.de', 'https://www.futronika.de/news/abkanten-blech/'], bend: ['Setup and programming, blechbearbeitung-online.de', 'https://blechbearbeitung-online.de/fertigungsbeispiele/abkanten/'], rule: ['Rule for holes near a bend, 3ds.com', 'https://www.3ds.com/de/make/solutions/blog/bending-sheet-metals-basics'],
  prad: ['Blasting by the hour, prad-metall.com', 'http://prad-metall.com/Preise.html'], strahl: ['Blasting by the hour, strahlzentrum.de', 'https://www.strahlzentrum.de/preis-wert'],
  agru: ['Price list for anodising 2024, AGRU', 'https://agru.net/fileadmin/user_upload/OBERFLAECHENTECHNIK/service/downloads/datenblaetter/Preisliste.pdf'], galv: ['Anodising prices, clean-invoice.com', 'https://www.clean-invoice.com/galvanik/kosten-und-kalkulation-galvanik'],
  rs: ['100 screws M4 x 10, RS', 'https://de.rs-online.com/web/p/maschinenschrauben/0190490'], sfs: ['100 screws M4 x 10, SFS', 'https://www.sfs.ch/CH/en/dl/p/130922'],
}
const r1 = (v) => v.toFixed(1), r2 = (v) => v.toFixed(2), { first: F, second: N } = M, boxes = (n) => Math.ceil(n / 100)
const rows = [
  { part: 'Grey metal', first: metal(F.top, SHEET.thick), second: metal(N.top, SHEET.thin), how: `First: ${r2(F.top.blank)} m² of 8 mm plate. Second: ${r2(N.top.blank)} m² of 4 mm sheet.`, sources: [S.lto, S.shopper, S.kersch] },
  { part: 'Laser for the grey metal', first: laser(F.top), second: laser(N.top), how: `First: ${F.top.n} thick plates, ${r1(F.top.cut)} m to cut. Second: ${N.top.n} thin sheets, ${r1(N.top.cut)} m to cut.`, sources: [S.zem, S.simone] },
  { part: 'Bending', first: bent(F.top.n), second: [0, 0], how: 'First: one bend in each of the three plates. Second: nothing is bent.', sources: [S.fut, S.bend] },
  { part: 'Milling after the bend', first: after(late), second: [0, 0], how: 'First: large holes lie close to the bend and can lose their shape. Low: the shop bends the finished plate. High: it cuts these holes after the bend. Second: nothing is milled.', sources: [S.rule, S.mill] },
  { part: 'Soft edges on the grey metal', first: soft(F.top), second: soft(N.top), how: `My estimate of the time: 10 to 20 minutes for each metre. First ${r1(F.top.rim)} m, second ${r1(N.top.rim)} m.`, sources: [S.mill] },
  { part: 'Black body', first: add(metal(F.body, SHEET.thin), laser(F.body)), second: add(metal(N.body, SHEET.thin), laser(N.body)), how: `Flat pieces from the laser: ${F.body.n} for the first, ${N.body.n} for the second.`, sources: [S.lto, S.shopper, S.zem, S.simone] },
  { part: 'Blocks and threads', first: threads('first'), second: threads('second'), how: `My estimate of the time: 1.5 to 3 minutes for each screw with its thread, 1 to 3 minutes to saw each block or bracket. First ${SCREW.first} screws and ${BLOCKS.first} blocks, second ${SCREW.second} and ${BLOCKS.second}.`, sources: [S.mill] },
  { part: 'Blasting', first: times(BLAST, 0.5, 1.5), second: times(BLAST, 0.5, 1.5), how: 'My estimate of the time: half an hour to one and a half hours for the grey metal.', sources: [S.prad, S.strahl] },
  { part: 'Anodising', first: add(dip(F.top, NATURAL, BENT), dip(F.body, BLACK)), second: add(dip(N.top, NATURAL), dip(N.body, BLACK)), how: 'Two colours, so two orders. The smallest order of the shop costs more than the metal in it.', sources: [S.agru, S.galv] },
  { part: 'Screws', first: times(BOX, boxes(SCREW.first)), second: times(BOX, boxes(SCREW.second)), how: 'Boxes of 100 small steel screws.', sources: [S.rs, S.sfs] },
]
const round = ([a, b]) => [Math.round(a), Math.round(b)]
for (const r of rows) { r.first = round(r.first); r.second = round(r.second) }
const ten = ([a, b]) => [Math.floor(a / 10) * 10, Math.ceil(b / 10) * 10], both = (f) => ({ first: ten(f('first')), second: ten(f('second')) })
const total = both((k) => add(...rows.map((r) => r[k])))

// The other way to buy: one shop makes the grey sheets, finished. The black body stays as above.
const kept = ['Black body', 'Blocks and threads', 'Screws'], finished = times(FRONT, N.top.n), oneShop = { first: null, second: ten(add(finished, dip(N.body, BLACK), ...rows.filter((r) => kept.includes(r.part)).map((r) => r.second))) }

// Later: one new layout of one player, so one new piece of grey metal
const one = (list) => { const p = list[0]; return sum([{ ...p, ...Object.fromEntries(KEYS.map((k) => [k, p[k] / p.n])) }]) }, a1 = one(topA), b1 = one(topB), blast = times(BLAST, 0.25, 0.5)
const order = (m, square) => { const [a, b] = add(metal(m, square), laser(m)); return [Math.max(a, ORDER_LASER), b] }
const later = {
  first: ten(add(order(a1, SHEET.thick), bent(1), after(late ? 1 : 0), soft(a1), blast, dip(a1, NATURAL, BENT))),
  second: ten(add(order(b1, SHEET.thin), soft(b1), blast, dip(b1, NATURAL))),
}
// The turned parts of the wheel, for two players. Hours are my estimate. Not in the total.
const turnedParts = { discs: ten(add(times(TURN, 4, 8), times(SETUP, 2), [20, 60])), holders: ten(add(times(TURN, 2, 4), times(SETUP, 2), [5, 20])) }, wheels = add(turnedParts.discs, turnedParts.holders)

const file = {
  read: '2026-12-24', currency: 'EUR', for: 'all three boxes, one of each part', rows, total, oneShop, later, wheels,
  not: 'Not counted: the turned wheels, sales tax (19 to 20 %), postage, the knobs and keys, the screens, all electronics, the feet, the printed words, and pieces that go wrong.',
}

// ---- the numbers in COST.md
const paper = new URL('../COST.md', import.meta.url), at = new URL('../src/body-page/cost.json', import.meta.url), json = `${JSON.stringify(file, null, 2)}\n`
const euro = ([a, b]) => (a === b ? `${a} €` : `${a} to ${b} €`), line = (...c) => `| ${c.join(' | ')} |`
const measured = (name, m) => line(name, m.n, `${m.blank.toFixed(3)} m²`, `${r1(m.kg)} kg`, `${r1(m.cut)} m`)
const TABLES = {
  answer: ['| | First design (Plate) | Second round, wheel of 190 mm |', '|---|---|---|', line('Way 1: the cheapest shop for each step', euro(total.first), euro(total.second)), line('Way 2: one shop makes the grey sheets, finished', 'no price found', euro(oneShop.second)), line('Later: a new layout for one player (way 1)', euro(later.first), euro(later.second))],
  measured: ['| Measured | Pieces | Area to buy | Weight to buy | Length to cut |', '|---|---|---|---|---|', measured('First, grey plates (8 mm)', F.top), measured('First, black body', F.body), measured('Second, grey sheets (4 mm)', N.top), measured('Second, black body', N.body)],
  rows: ['| Part | First | Second | How |', '|---|---|---|---|', ...rows.map((r) => line(r.part, euro(r.first), euro(r.second), r.how)), line('**Together, rounded**', `**${euro(total.first)}**`, `**${euro(total.second)}**`, '')],
}
const block = (name) => new RegExp(`(<!-- ${name}: written by scripts/cost.js -->\\n)[\\s\\S]*?(<!-- end -->)`)
// Every range in euros, and every other measured number, that the text outside the tables may use.
const AMOUNTS = [total.first, total.second, oneShop.second, later.first, later.second, ten(finished), wheels, turnedParts.discs, turnedParts.holders, ...rows.flatMap((r) => [r.first, r.second]), round(add(rows[2].first, rows[3].first)), ten(FRONT), [30, 80], EACH, HOUR, TURN, SETUP, BLAST, [150, 500], [50, 95], [50, 110], [36, 60], [48, 95], [50, 150], [216, 348]].map(euro)
const FACTS = [`${SCREW.first} and ${SCREW.second} screws`, `radius of ${Math.round(RADIUS)} mm`, `${Math.round(Math.min(...near.map((x) => x.gap)))} mm from the bend`, ...['6.20 €', '189.59 €', '198.61 €', '24.63 €', '56.72 €', '80.78 €', '12.97 €', '25.20 francs', '1.0678 US dollars', '0.9249 Swiss francs', '1.40 to 2.40 $', '3 to 5 $', '6 to 10 $', '78 €', '220 €']]

function check() {
  const bad = [], old = JSON.parse(readFileSync(at, 'utf8')), text = readFileSync(paper, 'utf8')
  if (readFileSync(at, 'utf8') !== json) bad.push('cost.json is not what the models and prices give now')
  for (const k of ['first', 'second']) for (const i of [0, 1]) { const s = old.rows.reduce((v, r) => v + r[k][i], 0), t = i ? Math.ceil(s / 10) * 10 : Math.floor(s / 10) * 10; if (t !== old.total[k][i]) bad.push(`cost.json, ${k} ${i ? 'high' : 'low'}: the rows give ${s}, the total says ${old.total[k][i]}`) }
  for (const r of old.rows) if (r.first[0] > r.first[1] || r.second[0] > r.second[1]) bad.push(`cost.json, ${r.part}: low is above high`)
  for (const [name, lines] of Object.entries(TABLES)) {
    const have = text.match(block(name))?.[0].split('\n').slice(1, -1)
    if (!have) { bad.push(`COST.md: the table "${name}" is missing`); continue }
    for (let i = 0; i < Math.max(have.length, lines.length); i++) if (have[i] !== lines[i]) bad.push(`COST.md, table "${name}": has  ${have[i]}\n        should be  ${lines[i]}`)
  }
  const prose = Object.keys(TABLES).reduce((t, name) => t.replace(block(name), ''), text)
  for (const [m] of prose.matchAll(/\d[\d.]* to \d[\d.]* €/g)) if (![...AMOUNTS, '0.50 to 5 €'].includes(m)) bad.push(`COST.md, text: "${m}" is no amount of the calculation`)
  for (const f of FACTS) if (!prose.includes(f)) bad.push(`COST.md, text: "${f}" is missing or changed`)
  for (const b of bad) console.log(`WRONG  ${b}`)
  console.log(bad.length ? `${bad.length} problems` : 'The sums are right, and COST.md has the same numbers'); process.exitCode = bad.length ? 1 : 0
}
if (process.argv.includes('--check')) check()
else {
  for (const [k, v] of Object.entries(M)) for (const [part, m] of Object.entries(v)) console.log(k.padEnd(7), part.padEnd(5), `${m.n} pieces, ${m.blank.toFixed(3)} m² to buy, ${m.metal.toFixed(3)} m² left, ${m.kg.toFixed(2)} kg to buy, ${m.cut.toFixed(2)} m to cut, ${m.rim.toFixed(2)} m of outline`)
  console.log('screws', SCREW, 'blocks', BLOCKS, drawn ? 'from the model' : 'ASSUMED: the model has none', 'lids', lids, 'body', bodyScrews, '| bend: radius', RADIUS.toFixed(0), near.map((x) => `${x.id} ${x.gap.toFixed(1)} mm`).join(', '))
  for (const r of rows) console.log(r.part.padEnd(36), r.first.join(' to ').padEnd(14), r.second.join(' to '))
  for (const [k, v] of Object.entries({ total, 'later, one new layout': later, 'one shop': oneShop })) console.log(k.padEnd(36), (v.first?.join(' to ') ?? 'none').padEnd(14), v.second.join(' to '))
  console.log('turned wheels, not in the total', turnedParts, wheels)
  writeFileSync(at, json)
  const text = readFileSync(paper, 'utf8'); writeFileSync(paper, Object.entries(TABLES).reduce((t, [name, lines]) => t.replace(block(name), (_, a, b) => `${a}${lines.join('\n')}\n${b}`), text))
}
