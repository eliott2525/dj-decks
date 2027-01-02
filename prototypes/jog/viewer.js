import { createViewer } from './raster.js'
const { parts, budget, notes, sample } = JSON.parse(document.getElementById('data').textContent)
const $ = (id) => document.getElementById(id)
const money = (n) => n.toLocaleString('fr-FR', { style: 'currency', currency: 'EUR' })
const dot = (col) => '<span class="dot" style="background:#' + col + '"></span>'
const canvas = $('scene')
const french = (n) => n.toLocaleString('fr-FR', { minimumFractionDigits: 2 })
const color = (id) => '#' + parts.find((p) => p.id === id).color
$('foot').setAttribute('d', sample.foot)
$('foot').setAttribute('fill', color('03'))
$('spacing').textContent = 'Entre les axes des tasseaux · ' + french(sample.rail_spacing) + ' mm'
$('gauge').innerHTML = `
  <path d="${sample.boss}" fill="${color('02')}" transform="translate(24 23)" fill-rule="evenodd"/>
  <path d="${sample.seat}" fill="${color('03')}" transform="translate(87 23)" fill-rule="evenodd"/>
  <g fill="currentColor" text-anchor="middle" font-size="3.5">
    <text x="24" y="30">02 · Ø ${french(sample.post_d)} mm</text>
    <text x="87" y="30">03 · Ø ${french(sample.housing_d)} mm</text>
  </g>`
$('gaugeText').textContent =
  'Environ ' +
  french(sample.grams) +
  ' g pour les deux. Une fois les formes refroidies, sépare-les. Essaye le même roulement sur chacune, à la main. Garde ces formes à part. Aucune ne se monte sur la roue.'
const total = parts.reduce((s, p) => s + p.qty, 0)
const prints = parts.filter((p) => p.file)
$('counts').textContent = total + ' pièces dont ' + prints.length + ' imprimées'
let selected,
  solo = false,
  turning = false,
  movement = false,
  view,
  viewer
const stopped = '427598',
  moving = 'd07524'
const modes = document.querySelectorAll('[data-view]')
const goods = budget.goods
const row = (g) =>
  '<tr><td class="mono">' +
  g.id +
  '</td><td><a target="_blank" rel="noopener" href="' +
  g.url +
  '">' +
  g.name +
  '</a><br><small>' +
  g.date +
  ' · ' +
  g.note +
  '</small></td><td class="num">' +
  g.n +
  ' ' +
  g.unit +
  '<br>' +
  money((g.n * g.price) / g.pack) +
  '</td><td class="num">' +
  g.pack +
  ' ' +
  g.unit +
  '<br>' +
  money(g.price) +
  (g.bulk ? '<br>' + g.bulk[0] + ' u<br>' + money(g.bulk[1]) : '') +
  '</td></tr>'
const missing = budget.shipping.filter((s) => s.amount == null).length
$('reads').innerHTML =
  `<p><b>Premier achat estimé pour une roue · ${money(budget.first + budget.known)}</b>
    avec les frais déjà chiffrés. Il manque encore ${missing} tarifs de livraison, les éventuels minimums de commande et les outils à vérifier.</p>
    <p>Les lots coûtent ${money(budget.one)} pour une roue. La cible de 100 € est dépassée. Pour deux roues, les lots partagés reviennent à ${money(budget.pair / 2)} par roue avant les essais, les outils et le port.</p>
    <p>Avec les essais, les réserves et ${money(budget.once)} de petit matériel, compter ${money(budget.first)} pour une roue ou ${money(budget.two)} pour deux hors port. Avec les mêmes frais partiels, deux roues reviennent à ${money(budget.two + budget.known)}.</p>
    <p>Les quantités utilisées sur une roue valent ${money(budget.single)} en répartissant les lots. On ne peut pas les commander à ce prix.</p>
    <details><summary>Port et préparation · ${money(budget.known)} chiffrés</summary>
    <p>Hypothèse en France métropolitaine, un envoi par site. Vérifier les montants au panier.</p>
    ${budget.shipping.map((s) => `<p><a target="_blank" rel="noopener" href="${s.link}">${s.vendor}</a> · ${s.amount === null ? '' : money(s.amount) + ' · '}${s.note}</p>`).join('')}</details>
    <details><summary>Matériel à vérifier avant toute commande</summary>
    <p>Coche uniquement ce que tu as déjà ou peux emprunter. Le reste est à chiffrer. Les coches ne sont pas sauvegardées.</p>
    ${budget.equipment.map((t) => `<p><label><input type="checkbox"> ${t}</label></p>`).join('')}</details>` +
  '<div class="scroller"><table><thead><tr><th>Rep.</th><th>Source</th><th class="num">Monté</th><th class="num">Lot</th></tr></thead><tbody>' +
  goods.map(row).join('') +
  '</tbody></table></div>' +
  '<p>Essais et réserves comptés une fois, arrondis aux lots entiers. ' +
  goods
    .filter((g) => g.extra)
    .map((g) => g.id + ' +' + g.extra + ' ' + g.unit)
    .join(' · ') +
  '.</p><p>Provisions uniques à confirmer. ' +
  budget.tools.map(([t, v]) => t + ' ' + money(v)).join(' · ') +
  '.</p>'
for (const p of parts) {
  const b = document.createElement('button')
  b.className = 'part'
  b.innerHTML =
    dot(p.color) +
    '<span class="id">' +
    p.id +
    '</span>' +
    p.name +
    (p.qty > 1 ? '<i>×' + p.qty + '</i>' : '')
  b.onclick = () => choose(p)
  p.button = b
  $('pieces').appendChild(b)
}

function choose(p) {
  if (selected === p) {
    selected = null
    solo = false
  } else selected = p
  refresh(solo)
}
function describe() {
  const p = selected
  for (const q of parts) q.button.setAttribute('aria-pressed', String(q === p))
  $('isolate').hidden = !p || !viewer
  $('isolate').textContent = solo ? 'Replacer' : 'Isoler'
  if (p) {
    $('partName').textContent = p.id + ' · ' + p.name
    $('partInfo').textContent = notes[p.id]
    const g = goods.find((g) => g.id === p.shop)
    const outside =
      (view === 'cut' && !p.path) || (view === 'axis' && (!p.path || p.box[0] > 49 || p.box[3] < -49))
    $('more').innerHTML =
      (outside ? 'Hors de cette coupe · ' : '') +
      (p.rot ? 'Tourne' : 'Fixe') +
      ' · ' +
      (p.file
        ? p.file + ' · ' + p.size.join(' × ') + ' mm · ≈ ' + p.grams.toLocaleString('fr-FR') + ' g'
        : '<a target="_blank" rel="noopener" href="' + g.url + '">' + g.name + '</a>') +
      (p.ref === '04' ? ' · Une seule pièce achetée' : '')
  } else {
    $('partName').textContent = view === 'axis' ? 'L’axe fait partie de la roue' : 'Du doigt au capteur'
    $('partInfo').textContent =
      view === 'axis'
        ? 'Le plastique entre dans la bague intérieure. La bague extérieure reste dans le socle. En bas, l’aimant tourne au-dessus de la puce fixe.'
        : 'Le bord strié fait tourner l’axe et son aimant. La puce lit le mouvement. Sous le disque, quatre bandes de cuivre doivent détecter la main.'
    $('more').textContent = 'Sélectionne un numéro pour voir son rôle et sa référence.'
  }
  $('legend').innerHTML = movement
    ? dot(moving) + 'En rotation ' + dot(stopped) + 'Fixe'
    : [
        ['35465d', 'Roue'],
        ['547fa1', 'Support'],
        ['a6b0bd', 'Métal'],
        ['cf7940', 'Cuivre'],
        ['26ac99', 'Capteurs'],
        ['dd5163', 'Aimant'],
      ]
        .map(([c, t]) => '<span>' + dot(c) + t + '</span>')
        .join('')
}
function section() {
  const s = $('slice'),
    centre = view === 'axis'
  const box = centre ? '-49 -22 98 76' : '-101 -34 202 100'
  s.setAttribute('viewBox', box)
  const labels = centre
    ? [
        ['02', -7, -3, -42, -13, 'Axe imprimé'],
        ['04', 14, 14, 3, -13, 'Roulement'],
        ['03', 28, 8, 32, -11, 'Socle'],
        ['05', -12, 27, -46, 42, 'Flasque'],
        ['06', 0, 28, -42, 49, 'Aimant'],
        ['08', 1, 31, 16, 50, 'Puce fixe'],
        ['09', 25, 33, 22, 43, 'Support'],
      ]
    : [
        ['01', -55, -7, -88, -17, 'Alu'],
        ['02', -16, -4, -34, -17, 'Plateau + axe'],
        ['11', 47, -0.08, 35, -17, 'Cuivre'],
        ['03', -50, 3, -95, 30, 'Socle'],
        ['04', 20, 15, 36, 37, 'Roulement'],
        ['06', 0, 28, -57, 50, 'Aimant'],
        ['08', 0, 31, -12, 60, 'Capteur'],
        ['17', 79, 26, 63, 45, 'Frein'],
      ]
  s.innerHTML =
    parts
      .filter((p) => p.path)
      .map(
        (p) =>
          '<path data-id="' +
          p.id +
          '" class="pick" d="' +
          p.path +
          '" fill-rule="evenodd" fill="#' +
          (movement ? (p.rot ? moving : stopped) : p.color) +
          '" opacity="' +
          (selected && selected !== p ? 0.32 : 1) +
          '" stroke="' +
          (p === selected ? '#005ba9' : '#213247') +
          '" stroke-width="' +
          (p === selected ? 0.45 : 0.11) +
          '"/>',
      )
      .join('') +
    labels
      .map(([id, x, y, u, v, name]) => {
        const size = centre ? 2.85 : 4.7
        const end = u + (centre ? 4 : 6)
        const col = selected?.id === id ? '#0061b0' : '#22374a'
        return (
          '<g data-id="' +
          id +
          '" class="pick"><path class="leaders" d="M' +
          x +
          ',' +
          y +
          ' L' +
          end +
          ',' +
          (v + (y > v ? 2 : -size)) +
          '"/><circle cx="' +
          x +
          '" cy="' +
          y +
          '" r="' +
          size * 0.28 +
          '" fill="' +
          col +
          '"/><text x="' +
          u +
          '" y="' +
          v +
          '" class="section-label" style="font-size:' +
          size +
          'px;fill:' +
          col +
          '">' +
          id +
          '  ' +
          name +
          '</text></g>'
        )
      })
      .join('')
  s.querySelectorAll('[data-id]').forEach(
    (node) => (node.onclick = () => choose(parts.find((p) => p.id === node.dataset.id))),
  )
  $('stamp').textContent = ''
}
function refresh(reset = false) {
  const cut = view === 'axis' || view === 'cut'
  canvas.hidden = $('hint').hidden = $('tools').hidden = $('rotate').hidden = $('flip').hidden = cut
  $('slice').toggleAttribute('hidden', !cut)
  $('slider').hidden = cut || solo
  $('amount').textContent = $('explode').value + ' %'
  $('motion').setAttribute('aria-pressed', String(movement))
  modes.forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.view === view && !solo)))
  describe()
  if (cut) section()
  else {
    $('stamp').textContent = solo
      ? selected.name
      : 'J1   /   ' + ($('explode').value === '0' ? 'Montée' : 'Éclatée')
    viewer.update(reset)
  }
}
function change(v) {
  selected = null
  solo = false
  movement = false
  if (turning) $('rotate').click()
  view = v
  $('explode').value = v === 'open' ? 100 : 0
  refresh(true)
}
modes.forEach((b) => (b.onclick = () => change(b.dataset.view)))
$('explode').oninput = () => {
  view = +$('explode').value ? 'open' : 'whole'
  refresh(true)
}
$('isolate').onclick = () => {
  solo = !solo
  if (solo) view = +$('explode').value ? 'open' : 'whole'
  refresh(true)
}
$('rotate').onclick = () => {
  turning = !turning
  $('rotate').textContent = turning ? 'Ⅱ Pause' : '↻ Tourner'
  $('rotate').setAttribute('aria-pressed', String(turning))
  $('hint').textContent = turning
    ? 'Point orange · repère virtuel'
    : 'Glisse pour orienter · Clique sur une pièce'
  if (turning) viewer.play()
  else viewer.update()
}
$('flip').onclick = () => viewer.flip()
$('reset').onclick = () => viewer.fit(true)
$('motion').onclick = () => {
  movement = !movement
  refresh()
}
$('minus').onclick = () => viewer.zoom(0.78)
$('plus').onclick = () => viewer.zoom(1.3)
viewer = createViewer(
  canvas,
  parts,
  () => ({ solo, selected, movement, turning, amount: +$('explode').value / 100 }),
  (p) => {
    if (p) choose(p)
    else {
      selected = null
      solo = false
      refresh(true)
    }
  },
)
change('open')
