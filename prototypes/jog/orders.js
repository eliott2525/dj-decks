// Both the offline shopping list and the model show the same checkout quantities.
export function orders(budget) {
  const { goods, shipping, known, once, first, two } = budget
  const euros = (n) => n.toLocaleString('fr-FR', { style: 'currency', currency: 'EUR' })
  const link = (url, name) => `<a target="_blank" rel="noopener" href="${url}">${name}</a>`
  function pack(g) {
    if (g.unit === 'u') return g.pack === 1 ? 'À l’unité' : 'Lot de ' + g.pack
    if (g.unit === 'mm') return g.pack / 1000 + ' m'
    if (g.unit === 'g' && g.pack === 1000) return '1 kg'
    return g.pack + ' ' + g.unit
  }
  const vendors = shipping.map((s) => {
    const rows = goods
      .filter((g) => g.vendor === s.vendor)
      .map(
        (g) => `
      <tr data-id="${g.id}"><td>${g.id} · ${link(g.url, g.name)}
      <br><small>${pack(g)} · ${euros(g.price)} · ${g.date}</small>
      <details><summary>À vérifier</summary>${g.note}</details></td>
      ${g.lots.map((n) => `<td class="num">× ${n}<br>${euros(g.price * n)}</td>`).join('')}</tr>`,
      )
      .join('')
    return `<thead><tr><th scope="col">${s.vendor}</th><th class="num">1 roue</th><th class="num">2 roues</th></tr></thead>
      <tbody>${rows}</tbody>
      <tfoot><tr><th>Hors port</th>${s.subtotal.map((n) => `<th class="num">${euros(n)}</th>`).join('')}</tr></tfoot>`
  })
  const amounts = (values) =>
    values.map((n) => `<td class="num">${n == null ? 'À vérifier' : euros(n)}</td>`).join('')
  const screwPacks = goods
    .filter((g) => g.vendor === 'vis-express.fr' && g.pack === 10)
    .map((g) => g.id)
    .sort()
  const fees = shipping.map((s) => `<p>${link(s.link, s.vendor)} · ${s.note}</p>`).join('')
  const partial = [first, two].map((n, i) => n + known[i])
  const missing = shipping.filter((s) => s.fees.includes(null)).map((s) => s.vendor)
  return `<p><b>${euros(partial[0])} pour une roue · ${euros(partial[1])} pour deux</b> avec une partie du port.
    Il manque les livraisons de ${missing.join(', ')}, les éventuels minimums de commande et le matériel à vérifier.
    Le ressort est estimé. Confirmer l’aimant dans le kit 08.</p>
    <table class="totals"><thead><tr><th>Estimation</th><th class="num">1 roue</th><th class="num">2 roues</th></tr></thead>
    <tbody><tr><td>Pièces et réserve</td>${amounts([first - once, two - once])}</tr>
    <tr><td>Outils et banc</td>${amounts([once, once])}</tr>
    <tr><td>Port estimé · DigiKey</td>${amounts(known)}</tr>
    </tbody><tfoot><tr><th>Total partiel</th>${amounts(partial)}</tr></tfoot></table>
    <p>Les quantités montées valent ${euros(budget.single)} par roue. Les magasins vendent des lots entiers.
    Sans essais, outils ni port, les lots coûtent ${euros(budget.one)} pour une roue et ${euros(budget.pair / 2)} par roue si on en fait deux. Objectif de 100 € par roue dépassé.</p>
    <details id="freight"><summary>Frais de livraison en France métropolitaine</summary>${fees}</details>
    <details id="equipment"><summary>Matériel à vérifier ou à emprunter</summary>
    <p>Inclus une seule fois · ${budget.tools.map(([name, v]) => name + ' ' + euros(v)).join(' · ')}.</p>
    <p>En plus, coche ce que tu as déjà ou peux emprunter. Chiffre le reste. Les coches ne sont pas sauvegardées.</p>
    ${budget.equipment.map((t) => `<p><label><input type="checkbox"> ${t}</label></p>`).join('')}</details>
    ${alternatives(budget, link, euros)}
    <h3>Les ${shipping.length} magasins</h3>
    <p>Clique sur le nom d’un article pour ouvrir sa fiche. Choisis une seule colonne. « × 3 » signifie trois lots à acheter. Les quantités incluent les essais et la réserve. Chez Vis-Express, sélectionner « 10 pièces » pour ${screwPacks.join(', ')}, même si la page s’ouvre sur une pièce.</p>
    ${vendors.map((table) => `<table class="purchases">${table}</table>`).join('')}
    <p>Réserve partagée · ${goods
      .filter((g) => g.extra)
      .map((g) => g.id + ' +' + g.extra + ' ' + g.unit)
      .join(' · ')}.</p>`
}

function alternatives({ goods, shipping }, link, euros) {
  const cost = (id) => goods.find((g) => g.id === id).price
  const bolt = goods.find((g) => g.id === '07')
  const screws = shipping.find((s) => s.vendor === 'vis-express.fr').subtotal
  const ali = (id, name) => link('https://fr.aliexpress.com/item/' + id + '.html', name)
  const isbPrice = 10.85
  const isb = link(
    'https://adajusa.fr/en/double-row-angular-contact-ball-roller/9821-bearing-3205-zz-25x52x20-6mm-isb-8435532898214.html',
    'ISB chez Adajusa',
  )
  const temu = link(
    'https://www.temu.com/--544162-5205-zz-5205-zz-deep--ball-bearing-3205-zz-3056205-axial-double-row--contact-ball-bearings-25-x-52-x-20-6-mm-bearings-g-610374896200745.html',
    'Temu',
  )
  return `<details id="alternatives"><summary>AliExpress, Temu et autres pistes pour payer moins</summary>
    <p>Ces pistes sont exclues des totaux. Comparer les mêmes dimensions et la même quantité, taxes et livraison comprises. Pour la visserie et le cuivre ensemble, viser moins de ${euros(screws[0] + cost('11'))} livrés pour une roue à port Amazon inchangé.</p>
    <p><b>Visserie.</b> Pour remplacer tout Vis-Express, viser moins de ${euros(screws[0])} livrés pour une roue ou ${euros(screws[1])} pour deux.
    Sur AliExpress, regarder les ${ali('1005013646922260', 'vis laiton DIN 84')} M3 × 12 et M3 × 25 et les ${ali('1005013863666461', 'écrous laiton M3 DIN 934')}. Il faut ${bolt.n + bolt.extra} de chaque pour une roue, ${2 * bolt.n + bolt.extra} pour deux, réserve comprise. Le prix des vis affiché à 2,79 € ne précise ni la longueur ni la quantité. Ajouter une ${ali('1005006090579821', 'vis M6 × 20 DIN 933')} et deux ${ali('1005006982532067', 'écrous M6 DIN 934')} en inox A2 par roue.</p>
    <p><b>Cuivre.</b> La ${ali('1005003345581033', 'bande conductrice')} peut remplacer le rouleau à ${euros(cost('11'))} si la largeur est de 25 mm et si la colle est conductrice. Le prix affiché de 5,59 € ne précise pas la largeur. Vérifier aussi l’épaisseur.</p>
    <p><b>Roulement.</b> ${isb} à ${euros(isbPrice)} hors port. Par rapport à Amazon, un envoi de moins de ${euros(cost('04') - isbPrice)} pour un roulement ou ${euros(2 * (cost('04') - isbPrice))} pour deux vaut le détour à port Amazon inchangé.
    Sur ${ali('1005012473523843', 'AliExpress')}, les 9,69 € affichés couvrent plusieurs modèles. Vérifier le prix du 3205 ZZ, 25 × 52 × 20,6 mm. Sur ${temu}, la taille est annoncée, le prix livré en France reste inconnu.</p></details>`
}
