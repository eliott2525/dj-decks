import { createHash } from 'node:crypto'
import { shopping, notes } from './catalog.js'
import { orders } from './orders.js'

const parts = await Bun.file('dist/parts.json').json()
const sliced = await Bun.file('dist/slice.json').json()
const hash = (bytes) => createHash('sha256').update(bytes).digest('hex')
const files = [
  'parts.json',
  'sample.json',
  'J1.glb',
  ...parts.filter((p) => p.file).map((p) => p.file),
  'TEST-fit.stl',
]
const digests = {}
for (const name of files) {
  const digest = hash(await Bun.file('dist/' + name).bytes())
  if (name.endsWith('.stl') && sliced[name]?.sha256 !== digest) throw Error('Re-slice ' + name)
  digests[name] = digest
}
const revision = hash(JSON.stringify(digests)).slice(0, 12)
const sample = { ...(await Bun.file('dist/sample.json').json()), ...sliced['TEST-fit.stl'] }
for (const part of parts.filter((p) => p.file)) {
  const s = sliced[part.file]
  if (!s?.grams || !s?.layers) throw Error('Missing slice for ' + part.file)
  Object.assign(part, s)
}
const budget = shopping(parts)
const file = async (path) => Bun.file(path).text()
const result = await Bun.build({
  entrypoints: ['./viewer.js'],
  target: 'browser',
  minify: true,
  format: 'iife',
})
if (!result.success) throw new AggregateError(result.logs)
const code = await result.outputs[0].text()

const list = orders(budget)
const css = await file('orders.css')
await Bun.write(
  'dist/J1-achats.html',
  `<!doctype html>
<html lang="fr"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>J1 · Liste d’achats</title>
<style>body{max-width:760px;margin:0 auto;padding:16px;font:15px/1.5 system-ui,sans-serif;color:#202a35}h1{font-size:24px;margin:0}a{color:#1762aa}${css}</style>
<h1>J1 · Liste d’achats</h1><small>Proposition du 02/01/2027 · modèle ${revision}</small>
<main id="reads">${list}</main></html>`,
)
const html = (await file('index.html'))
  .replace('/*ORDERS_CSS*/', () => css)
  .replace('<!--ORDERS-->', () => list)
  .replace('__DATA__', () => JSON.stringify({ parts, budget, notes, sample, revision, digests }))
  .replace('__SCRIPT__', () => code.replaceAll('</script', '<\\/script'))
await Bun.write('dist/J1.html', html)
const csv = (rows) =>
  '\uFEFF' +
  rows
    .map((row, i) =>
      row
        .concat(Array(rows[0].length - row.length).fill(''), i === 0 ? 'Modèle' : revision)
        .map((c) => '"' + String(c).replaceAll('"', '""') + '"')
        .join(';'),
    )
    .join('\r\n') +
  '\r\n'
await Bun.write(
  'dist/J1-pieces.csv',
  csv([
    [
      'Repère',
      'Pièce',
      'Quantité',
      'Mouvement',
      'Référence budget',
      'Fichier',
      'Couches',
      'PETG estimé (g)',
      'Rôle',
      'Cotes',
    ],
    ...parts.map((p) => [
      p.id,
      p.name,
      p.qty || 'inclus dans 04',
      p.rot ? 'tourne' : 'fixe',
      p.shop,
      p.file || '',
      p.layers || '',
      p.grams || '',
      notes[p.id],
      p.dim || '',
    ]),
  ]),
)
await Bun.write(
  'dist/J1-budget.csv',
  csv([
    [
      'Repère',
      'Référence',
      'Unité',
      'Par roue',
      'Essais + réserve',
      'Taille lot',
      'Prix lot EUR',
      'Source',
      'Limites',
      'Relevé',
      'Magasin',
      'Lots pour 1 roue',
      'Lots pour 2 roues',
      '1 roue EUR',
      '2 roues EUR',
    ],
    ...budget.goods
      .toSorted((a, b) => a.vendor.localeCompare(b.vendor))
      .map((g) => [
        g.id,
        g.name,
        g.unit,
        g.n,
        g.extra,
        g.pack,
        g.price.toFixed(2),
        g.url,
        g.note,
        g.date,
        g.vendor,
        ...g.lots,
        ...g.lots.map((n) => (n * g.price).toFixed(2)),
      ]),
    ...budget.tools.map(([name, price]) => [
      'Outil',
      name,
      'u',
      0,
      1,
      1,
      price.toFixed(2),
      '',
      'Provision',
      '',
      '',
      1,
      1,
      price.toFixed(2),
      price.toFixed(2),
    ]),
    ...budget.shipping.map((s) => [
      'Port',
      s.vendor,
      'EUR',
      '',
      '',
      '',
      '',
      s.link,
      s.note,
      '02/01/2027',
      s.vendor,
      '',
      '',
      ...s.fees.map((amount) => amount?.toFixed(2) ?? ''),
    ]),
    ...budget.equipment.map((name) => [
      'À vérifier',
      name,
      '',
      '',
      '',
      '',
      '',
      '',
      'Présent, à emprunter ou à chiffrer',
    ]),
    ...['single', 'one', 'first', 'two', 'pair'].map((k, i) => [
      'Total indicatif',
      [
        'Monté pour une roue',
        'Lots pour une roue',
        'Premier achat pour une roue avec matériel chiffré',
        'Deux roues avec matériel chiffré',
        'Lots pour deux roues',
      ][i],
      'EUR',
      '',
      '',
      '',
      budget[k].toFixed(2),
      '',
      'Hors livraison, atelier, mesures, soudure, électronique commune et minimums fournisseur.',
    ]),
    ...['first', 'two'].map((key, i) => [
      'Avec port partiel',
      i ? 'Deux roues' : 'Une roue',
      'EUR',
      '',
      '',
      '',
      (budget[key] + budget.known[i]).toFixed(2),
      '',
      'Frais inconnus et outils non chiffrés exclus.',
    ]),
  ]),
)
console.log('Budget EUR', budget.single, budget.one, budget.first, budget.two)
