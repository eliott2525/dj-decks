// A rough cost of the metal case: the first Plate against this design with a 190 mm wheel. How it works is in COST.md.
//   bun scripts/cost.js            measures the models, prints the sums and writes src/body-page/cost.json
//   bun scripts/cost.js --check    compares the file with a fresh calculation and adds up its rows
import { readFileSync, writeFileSync } from 'node:fs'
import { load } from './bundle.js'

const [plate, body] = await load(['plate', 'body190']), A = plate.build(), B = body.build()

// ---- measured on the models, in mm. The set is two players and one mixer.
const loopLength = (p) => p.reduce((s, [x, z], i) => { const [a, b] = p[(i + 1) % p.length]; return s + Math.hypot(a - x, b - z) }, 0)
const size = (p) => { const x = p.map((q) => q[0]), z = p.map((q) => q[1]); return (Math.max(...x) - Math.min(...x)) * (Math.max(...z) - Math.min(...z)) / 1e6 } // m2 of the rectangle it is cut from
const area = (p) => Math.abs(p.reduce((s, [x, z], i) => { const [a, b] = p[(i + 1) % p.length]; return s + x * b - a * z }, 0)) / 2e6
const piece = (outline, holes, n, t) => ({ n, t, blank: size(outline) * n, metal: (area(outline) - holes.reduce((s, h) => s + area(h), 0)) * n, cut: ((loopLength(outline) + holes.reduce((s, h) => s + loopLength(h), 0)) / 1000) * n, holes: holes.length * n })
const SCREW = Array.from({ length: 24 }, (_, i) => [Math.cos(i / 3.82) * 1.7, Math.sin(i / 3.82) * 1.7]) // a hole for a screw: the models only draw its head
const many = (id) => (/^player/.test(id) ? 2 : 1)
const sum = (list) => list.reduce((s, p) => { for (const k of ['n', 'blank', 'metal', 'cut', 'holes']) s[k] = (s[k] ?? 0) + p[k]; s.kg = (s.kg ?? 0) + p.blank * p.t * 2.66; return s }, {})
const top = (faces, screws, t) => faces.map((f) => piece(f.outline, [...f.cuts.map((c) => c.outline), ...Array(screws).fill(SCREW)], many(f.id), t))

const topB = top(B.faces, 4, 4), topA = top(A.faces, 4, 7).map((p) => ({ ...p, t: 8 })) // 7 mm is no stock size: it is milled from 8 mm
const bodyB = Object.entries(B.plates).flatMap(([k, list]) => list.map((p) => piece(p.outline, p.holes, p.n * many(k), p.t)))
// The black body of the first Plate is only a solid block in the model. I take the same five kinds of pieces around it: two sides, a floor, two walls.
const bodyA = A.boxes.filter((b) => b.group).flatMap(({ id, group }) => {
  const o = group.children.find((c) => c.userData.role === 'plinth'), g = o.geometry.clone().toNonIndexed(), p = g.attributes.position; g.computeBoundingBox()
  const { min, max } = g.boundingBox, w = max.x - min.x, h = max.y - min.y, d = max.z - min.z, n = id === 'A' ? 2 : 1
  let side = 0, around = 0 // the side is every triangle that looks to the left, the rest of the skin is the outline times the width
  for (let i = 0; i < p.count; i += 3) { const [a, b, c] = [0, 1, 2].map((k) => [p.getX(i + k), p.getY(i + k), p.getZ(i + k)]), u = b.map((v, k) => v - a[k]), v = c.map((q, k) => q - a[k]), N = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]], s = Math.hypot(...N) / 2; if (!s) continue; if (Math.abs(N[0] / s / 2) > 0.7) side += s / 2; else around += s }
  const box = (a, b, t, k = 1) => piece([[0, 0], [a, 0], [a, b], [0, b]], [], n * k, t), front = 24 // mm: the low front wall
  return [{ n: 2 * n, t: 4, blank: (2 * n * d * h) / 1e6, metal: (2 * n * side) / 1e6, cut: (2 * n * around) / w / 1000, holes: 2 * n * 39 }, box(w - 8, d - 6, 3), box(w - 8, h - 4, 3), box(w - 8, front, 3)]
})
const M = { first: { top: sum(topA), body: sum(bodyA) }, second: { top: sum(topB), body: sum(bodyB) } }

// ---- published prices, without sales tax. [low, high]
const USD = 1 / 1.0678, CHF = 1 / 0.9249, TAX = 1.19 // ECB, 23 December 2026. German sales tax, for prices that include it
const KILO = 6.2 // euro for a kilo of AlMg3
const SHEET = { thin: 189.59, thick: 198.61 / TAX } // euro for a square metre, sawn to size: 4 mm, 8 mm
const LASER = [1.4 * USD, 5 * USD] // euro for a metre: 3 mm low, 6 mm high
const EACH = [10, 20] // euro for each piece: loading, sorting, packing. Estimate from two examples of one shop
const HOUR = [70, 120], BLAST = [78, 220], MILLED = [150, 500] // an hour of a workshop, an hour of blasting, a simple milled piece
const BEND = { setup: [30, 110], program: [0, 95], each: [0.5, 5] }
const NATURAL = [24.63, 60 / TAX], BLACK = [56.72, 95 / TAX], ORDER = [80.78, 150] // euro for a square metre, and for the smallest order
const SCREWS = [12.97, 25.2 * CHF] // a box of 100

const add = (...r) => r.reduce(([a, b], [c, d]) => [a + c, b + d], [0, 0]), times = ([a, b], n, m = n) => [a * n, b * m]
const metal = (m, square) => [m.kg * KILO, m.blank * square], laser = (m) => add(times(LASER, m.cut), times(EACH, m.n))
const dip = (m, price, more = [1, 1]) => { const skin = 2 * m.metal; return [Math.max(ORDER[0], skin * price[0] * more[0]), Math.max(ORDER[1], skin * price[1] * more[1])] }

const S = {
  lto: ['Price per kilo and smallest order, laserteile-online.eu', 'https://laserteile-online.eu/en/laser-cutting-cost'], shopper: ['4 mm sheet cut to size, metallshopper.de', 'https://metallshopper.de/Aluminiumblech-4mm'],
  zem: ['Laser price per metre, zemlaser.com', 'https://zemlaser.com/laser-cutting-cost-per-meter/'], simone: ['Example prices, Simone Blechtechnik', 'https://konfigurator.simone.ch/wissen/laserzuschnitt-preis'],
  mill: ['Milling prices, Germany 2026, clean-invoice.com', 'https://www.clean-invoice.com/feinwerkmechanik/kosten-und-kalkulation-feinwerkmechanik'], kersch: ['Stock list without 7 mm, Kerschgens', 'https://kerschgens.de/app/uploads/2024/01/Kerschgens_Liste_2022_DE_03_Bleche.pdf'],
  fut: ['Bending prices, futronika.de', 'https://www.futronika.de/news/abkanten-blech/'], bend: ['Setup and programming, blechbearbeitung-online.de', 'https://blechbearbeitung-online.de/fertigungsbeispiele/abkanten/'],
  prad: ['Blasting by the hour, prad-metall.com', 'http://prad-metall.com/Preise.html'], strahl: ['Blasting by the hour, strahlzentrum.de', 'https://www.strahlzentrum.de/preis-wert'],
  agru: ['Price list for anodising 2024, AGRU', 'https://agru.net/fileadmin/user_upload/OBERFLAECHENTECHNIK/service/downloads/datenblaetter/Preisliste.pdf'], galv: ['Anodising prices, clean-invoice.com', 'https://www.clean-invoice.com/galvanik/kosten-und-kalkulation-galvanik'],
  rs: ['100 screws M4 x 10, RS', 'https://de.rs-online.com/web/p/maschinenschrauben/0190490'], sfs: ['100 screws M4 x 10, SFS', 'https://www.sfs.ch/CH/en/dl/p/130922'],
}
const r1 = (v) => v.toFixed(1), r2 = (v) => v.toFixed(2), { first: F, second: N } = M
const rows = [
  { part: 'Grey metal', first: metal(F.top, SHEET.thick), second: metal(N.top, SHEET.thin), how: `First: ${r2(F.top.blank)} m² of 8 mm plate. Second: ${r2(N.top.blank)} m² of 4 mm sheet.`, sources: [S.lto, S.shopper, S.kersch] },
  { part: 'Holes and edges of the grey metal', first: times(MILLED, F.top.n), second: laser(N.top), how: `First: a milling machine cuts ${F.top.n} thick plates. Second: a laser cuts ${N.top.n} thin sheets, ${r1(N.top.cut)} m in total.`, sources: [S.mill, S.zem, S.simone] },
  { part: 'Bending', first: add(BEND.setup, times(BEND.program, 2), times(BEND.each, F.top.n)), second: [0, 0], how: 'First: one bend in each of the three plates. Second: nothing is bent.', sources: [S.fut, S.bend] },
  { part: 'Black body', first: add(metal(F.body, SHEET.thin), laser(F.body)), second: add(metal(N.body, SHEET.thin), laser(N.body)), how: `Flat pieces from the laser: ${F.body.n} for the first, ${N.body.n} for the second.`, sources: [S.lto, S.shopper, S.zem, S.simone] },
  { part: 'Threads and handwork', first: times(HOUR, 1, 2), second: times(HOUR, 1.5, 3), how: 'My estimate of the time: 1 to 2 hours for the first, 1.5 to 3 for the second, because its sheets still need soft edges.', sources: [S.mill] },
  { part: 'Blasting', first: times(BLAST, 0.5, 1.5), second: times(BLAST, 0.5, 1.5), how: 'My estimate of the time: half an hour to one and a half hours for the grey metal.', sources: [S.prad, S.strahl] },
  { part: 'Anodising', first: add(dip(F.top, NATURAL, [1.5, 1.5]), dip(F.body, BLACK)), second: add(dip(N.top, NATURAL), dip(N.body, BLACK)), how: 'Two colours, so two orders. The smallest order often costs more than the metal in it. Bent and milled plates cost up to half more.', sources: [S.agru, S.galv] },
  { part: 'Screws', first: SCREWS, second: SCREWS, how: 'One box of 100 small steel screws.', sources: [S.rs, S.sfs] },
]
const round = ([a, b]) => [Math.round(a), Math.round(b)]
for (const r of rows) { r.first = round(r.first); r.second = round(r.second) }
const ten = ([a, b]) => [Math.floor(a / 10) * 10, Math.ceil(b / 10) * 10]
const total = { first: ten(add(...rows.map((r) => r.first))), second: ten(add(...rows.map((r) => r.second))) }
const file = {
  read: '2026-12-24', currency: 'EUR', for: 'all three boxes, one of each part', rows, total,
  not: 'Not counted: sales tax (19 to 20 %), postage, the wheel, the knobs and keys, the screens, all electronics, the feet, the printed words, and pieces that go wrong.',
}

// ---- later: one new layout of one player, so one new piece of grey metal
const one = (list, i) => sum([{ ...list[i], ...Object.fromEntries(['blank', 'metal', 'cut', 'holes', 'n'].map((k) => [k, list[i][k] / list[i].n])) }]), a1 = one(topA, 0), b1 = one(topB, 0), blast = times(BLAST, 0.25, 0.5)
const later = {
  first: ten(add(metal(a1, SHEET.thick), MILLED, BEND.setup, BEND.program, BEND.each, blast, dip(a1, NATURAL, [1.5, 1.5]))),
  second: ten(add(metal(b1, SHEET.thin), laser(b1), times(HOUR, 0.25, 0.5), blast, dip(b1, NATURAL))),
}

const at = new URL('../src/body-page/cost.json', import.meta.url), text = `${JSON.stringify(file, null, 2)}\n`
if (process.argv.includes('--check')) {
  const old = JSON.parse(readFileSync(at, 'utf8')); let bad = readFileSync(at, 'utf8') === text ? 0 : (console.log('WRONG  the file is not what the models and prices give now'), 1)
  for (const k of ['first', 'second']) for (const i of [0, 1]) { let s = 0; for (const r of old.rows) s += r[k][i]; const t = i ? Math.ceil(s / 10) * 10 : Math.floor(s / 10) * 10; if (t !== old.total[k][i]) { bad++; console.log(`WRONG  ${k} ${i ? 'high' : 'low'}: the rows give ${s}, the total says ${old.total[k][i]}`) } }
  for (const r of old.rows) if (r.first[0] > r.first[1] || r.second[0] > r.second[1]) { bad++; console.log(`WRONG  ${r.part}: low is above high`) }
  console.log(bad ? `${bad} problems` : 'The sums are right'); process.exitCode = bad ? 1 : 0
} else {
  for (const [k, v] of Object.entries(M)) for (const [part, m] of Object.entries(v)) console.log(k.padEnd(7), part.padEnd(5), `${m.n} pieces, ${m.blank.toFixed(3)} m² to buy, ${m.metal.toFixed(3)} m² left, ${m.kg.toFixed(2)} kg to buy, ${m.cut.toFixed(2)} m to cut, ${m.holes} holes`)
  for (const r of rows) console.log(r.part.padEnd(36), r.first.join(' to ').padEnd(14), r.second.join(' to '))
  console.log('total'.padEnd(36), total.first.join(' to ').padEnd(14), total.second.join(' to ')); console.log('later, one new layout'.padEnd(36), later.first.join(' to ').padEnd(14), later.second.join(' to '))
  writeFileSync(at, text)
}
