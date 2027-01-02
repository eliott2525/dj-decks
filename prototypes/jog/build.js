import { shopping, notes } from './catalog.js'

const parts = await Bun.file('dist/parts.json').json()
const sliced = await Bun.file('dist/slice.json').json()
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

const html = (await file('index.html'))
  .replace('__DATA__', () => JSON.stringify({ parts, budget, notes, sample }))
  .replace('__SCRIPT__', () => code.replaceAll('</script', '<\\/script'))
await Bun.write('dist/J1.html', html)
const csv = (rows) =>
  '\uFEFF' +
  rows
    .map((row) =>
      row
        .concat(Array(rows[0].length - row.length).fill(''))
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
      'Autre lot',
      'Prix autre lot EUR',
    ],
    ...budget.goods.map((g) => [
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
      g.bulk?.[0] ?? '',
      g.bulk?.[1] ?? '',
    ]),
    ...budget.tools.map(([name, price]) => ['Outil', name, 'u', 0, 1, 1, price.toFixed(2), '', 'Provision']),
    ...budget.shipping.map((s) => [
      'Port',
      s.vendor,
      'EUR',
      '',
      '',
      '',
      s.amount?.toFixed(2) ?? '',
      s.link,
      s.note,
      '02/01/2027',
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
      (budget[key] + budget.known).toFixed(2),
      '',
      'Frais inconnus et outils non chiffrés exclus.',
    ]),
  ]),
)
console.log('Budget EUR', budget.single, budget.one, budget.first, budget.two)
