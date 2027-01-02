// One entry per shopping line. Body counts and print volumes come from model.py.
// Quantities for adhesive and wire are allowances. Filament comes from slice.py.
export function shopping(parts) {
  const count = (key) => parts.filter((p) => p.ref === key).reduce((n, p) => n + p.qty, 0)
  const grams = Number(parts.reduce((v, p) => v + (p.grams || 0), 0).toFixed(2))
  const digiKeyNetCents = { '08': 1700, 12: 681, FL: 84 }
  const gross = (id) => Math.round(digiKeyNetCents[id] * 1.2) / 100
  const goods = [
    [
      '01',
      'QUARKZMAN · aluminium 5052 Ø150 × 3 mm',
      count('01'),
      1,
      11.99,
      'https://www.amazon.fr/dp/B0HQQ8XV4H',
      'Un disque par roue. Confirmer le diamètre en mm et contrôler la planéité.',
    ],
    [
      'PETG',
      'NextShapes · PETG noir 1,75 mm',
      grams,
      1000,
      12.47,
      'https://www.amazon.fr/dp/B0FNWGMNZQ',
      'Simulation à 30 % de remplissage et 1,27 g/cm³. Refaire le test d’ajustement avec ce filament.',
      'g',
      250,
    ],
    [
      '04',
      'KBFDEE · 3205 ZZ 25 × 52 × 20,6 mm',
      count('04'),
      1,
      18.15,
      'https://www.amazon.fr/dp/B0HR9V46PV',
      'Deux rangées à contact oblique. Écarter la version annoncée à 20 mm. Vérifier le jeu, les appuis et la résistance au démarrage.',
    ],
    [
      '08',
      'Carte de rotation AS5048A ADAPTERBOARD',
      count('08'),
      1,
      gross('08'),
      'https://www.digikey.fr/fr/products/detail/ams-osram-usa-inc/AS5048A-ADAPTERBOARD/3188612',
      'Confirmer la carte 22 × 28 mm et la présence de l’aimant 06 de Ø6 × 2,5 mm aimanté en travers. Sinon le budget est incomplet.',
    ],
    [
      '07',
      'Vis laiton M3 × 12 · DIN 84',
      count('07'),
      10,
      10.14,
      'https://www.vis-express.fr/vis-metaux-laiton-tete-cylindrique-tc-fendue-din-84/22539-2371734-vis-metaux-laiton-tete-cylindrique-tc-fendue-m3x12.html',
      'Laiton non magnétique. Réservées au flasque 05.',
      'u',
      2,
    ],
    [
      '10',
      'Vis laiton M3 × 25 · DIN 84',
      count('10'),
      10,
      10.14,
      'https://www.vis-express.fr/vis-metaux-laiton-tete-cylindrique-tc-fendue-din-84/22545-2371412-vis-metaux-laiton-tete-cylindrique-tc-fendue-m3x25.html',
      'Vis traversantes pour le support 09.',
      'u',
      2,
    ],
    [
      '19',
      'Écrous laiton M3 · DIN 934',
      count('19'),
      10,
      4.44,
      'https://www.vis-express.fr/ecrou-laiton-hexagonal-hu-din-934-din-934/33001-ecrou-laiton-hexagonal-hu-m3.html',
      '5,5 mm sur plats. Vérifier la hauteur de 2,4 mm.',
      'u',
      2,
    ],
    [
      '18',
      'Ressort CA0540-040-0105 · Ø5,4 × 10,5',
      count('18'),
      1,
      5,
      'https://www.ressorts-standard.com/Ressorts/comp040.htm',
      'Provision de 5 € à faire confirmer. Tarif A de 2006 périmé. Fil 0,40 mm, raideur 0,60 N/mm, longueur minimale en charge 3,2 mm.',
    ],
    [
      '11',
      'Eco-Fused · ruban de cuivre 25 mm',
      count('11') * 75,
      20000,
      10.99,
      'https://www.amazon.fr/dp/B07CSJMN11',
      'Adhésif conducteur. Mesurer l’épaisseur, prévue à 0,08 mm, et vérifier la continuité aux quatre coins.',
      'mm',
      100,
    ],
    [
      '12',
      'Adafruit 1982 · carte tactile MPR121',
      count('12'),
      1,
      gross('12'),
      'https://www.digikey.fr/fr/products/detail/adafruit-industries-llc/1982/4990787',
      'Mesure sur le banc en I²C. Le logiciel actuel ne sait pas la lire.',
    ],
    [
      '13',
      'Loxzevox · feutre adhésif 20 × 2 mm',
      count('13') * 12,
      5000,
      6.99,
      'https://www.amazon.fr/dp/B0GZ15BMNR',
      'Découper un rond de Ø10 mm par tronçon de 12 mm. Vérifier les 2 mm avec la colle et essayer le frein.',
      'mm',
      60,
    ],
    [
      '15',
      'Écrous M6 · DIN 934 A2',
      count('15'),
      10,
      0.18,
      'https://www.vis-express.fr/ecrou-hexagonale-inox-a2-wax-lubrifie-din-934-din-934-vs0100/36817-2525385-ecrou-hexagonal-hu-m6-inox-a2-wax-lubrifie.html',
      'Deux écrous de 10 mm sur plats.',
    ],
    [
      '17',
      'Vis M6 × 20 · DIN 933 A2',
      count('17'),
      1,
      0.6,
      'https://www.vis-express.fr/vis-metaux-inox-a2-tete-hexagonale-th-din-933/19040-vis-metaux-inox-a2-tete-hexagonale-th-m6x20.html',
      'Pas de 1 mm, même fournisseur que les écrous et les vis 07.',
    ],
    [
      'AD',
      'KQDRAVINE · double face isolant 10 × 0,2 mm',
      1200,
      25000,
      8.35,
      'https://www.amazon.fr/dp/B0FJDGDZ98',
      'Épaisseur annoncée. Tester l’isolation, la tenue au glissement et le décollement sur aluminium et PETG avant montage.',
      'mm',
      600,
    ],
    [
      'EP',
      'Loctite · Power Epoxy Rapide 5 min',
      0.1,
      25,
      7.01,
      'https://www.amazon.fr/dp/B01LYEU43E',
      'Essai de collage de l’aimant sur PETG indispensable. Prévoir les pertes et attendre le durcissement complet.',
      'ml',
      2,
    ],
    [
      'FL',
      'Adafruit 1878 · fil souple 26 AWG',
      3.2,
      2,
      gross('FL'),
      'https://www.digikey.fr/en/products/detail/adafruit-industries-llc/1878/10670001',
      'Vérifier le passage des fils et les longueurs de chaque liaison avant de couper. Repérer les extrémités.',
      'm',
      1,
    ],
  ].map(([id, name, n, pack, price, url, note, unit = 'u', extra = 0]) => ({
    id,
    name,
    n,
    pack,
    price,
    url,
    note,
    unit,
    extra,

    vendor: new URL(url).hostname.replace(/^www\./, ''),
    date: id === '18' ? 'Provision' : '02/01/2027',
  }))
  const dimensions = {
    '06': 'Aimantation diamétrale, Ø6 × 2,5 mm',
    '08': 'Carte 22 × 28 mm',
    11: 'Quatre bandes de 25 × 75 mm',
    12: 'Enveloppe 33 × 20 × 12 mm',
    15: '10 mm sur plats',
    16: '10 mm sur plats',
  }
  for (const p of parts) {
    p.dim = dimensions[p.id]
    p.shop = p.file ? 'PETG' : p.id === '06' ? '08' : p.ref
    if (!goods.some((g) => g.id === p.shop)) throw Error('Missing reference ' + p.id)
  }
  // The spare stock is shared by the two wheels. Count whole packs before pricing.
  const quantity = (g, wheels, reserve) => Math.ceil((g.n * wheels + (reserve ? g.extra : 0)) / g.pack)
  for (const g of goods) g.lots = [quantity(g, 1, true), quantity(g, 2, true)]
  const total = (f) => goods.reduce((s, g) => s + f(g), 0)
  const packs = (wheels, reserve) => total((g) => quantity(g, wheels, reserve) * g.price)
  const shipping = [...new Set(goods.map((g) => g.vendor))].map((vendor) => {
    const lines = goods.filter((g) => g.vendor === vendor)
    const subtotal = [0, 1].map((i) => lines.reduce((s, g) => s + g.lots[i] * g.price, 0))
    let fees = [null, null]
    let link = lines[0].url
    let note = 'Livraison et minimum de commande à confirmer.'
    if (vendor === 'amazon.fr') {
      note = 'La gratuité affichée dépend de la première commande. Plusieurs vendeurs ou colis possibles.'
    } else if (vendor === 'digikey.fr') {
      link = 'https://www.digikey.fr/fr/resources/currencyprompt'
      const net = [0, 1].map((i) => lines.reduce((s, g) => s + g.lots[i] * digiKeyNetCents[g.id], 0))
      fees = net.map((cents) => (cents >= 5000 ? 0 : 21.6))
      const prices = net.map((cents) => (cents / 100).toFixed(2).replace('.', ','))
      note = `Pour une roue, ${prices[0]} € HT. Pour deux, ${prices[1]} € HT. Port offert à partir de 50 € selon le barème. Hypothèses à vérifier au panier, seuil hors taxes, port de 18 € HT sous ce seuil et TVA de 20 %.`
    } else if (vendor === 'vis-express.fr') {
      link = 'https://www.vis-express.fr/content/1-livraison-retours-et-remboursements'
      note = 'Sous le seuil de 59 € TTC en relais en France métropolitaine.'
    }
    return { vendor, subtotal, fees, note, link }
  })
  const known = [0, 1].map((i) => shipping.reduce((sum, s) => sum + (s.fees[i] ?? 0), 0))
  const equipment = [
    'Imprimante PETG et lit utile de 210 × 210 mm',
    'Pied à coulisse, comparateur sur support et cales',
    'Multimètre, contrôleur I²C et enregistreur des deux capteurs',
    'Fer à souder, étain, repères de fils et retenue du câble',
    'Quatre serre-joints et établi ouvert au milieu',
    'Carte du lecteur, alimentation protégée et instruments de contrôle',
  ]

  // Provisional tools/test allowance, subject to borrowing and actual quotes.
  const tools = [
    ['Tarauds M3 dont finition et porte-taraud', 15],
    ['Tournevis plat et deux clés de 10', 12],
    ['Petites fournitures et gabarit d’essai', 8],
    ['Deux tasseaux et quatre colliers pour le banc', 9],
  ]
  const once = tools.reduce((a, t) => a + t[1], 0)
  return {
    goods,
    tools,
    shipping,
    known,
    equipment,
    pair: packs(2, 0),
    once,
    single: total((g) => (g.n * g.price) / g.pack),
    one: packs(1, 0),
    first: packs(1, 1) + once,
    two: packs(2, 1) + once,
  }
}

export const notes = {
  '01': 'Le dessus se colle sur la roue. Le métal reste isolé. On espère détecter la main à travers le plastique et l’air.',
  '02': 'Le bord strié, le plateau et l’axe central forment un seul bloc. La grande face plane se pose sur le lit de l’imprimante.',
  '03': 'Le socle porte le roulement, le cuivre et le frein. Les pieds se fixent au banc après la pose du support 09.',
  '04a':
    'La bague intérieure tourne avec l’axe. Deux rangées de billes dans le même roulement guident le mouvement.',
  '04b':
    'La bague extérieure reste dans le socle. Le dessin simplifie les billes et les protections du roulement.',
  '05': 'Cette rondelle imprimée retient la bague intérieure par le bas. Le bout de l’axe passe au centre.',
  '06': 'Prévu dans le kit 08. Il se loge au bout de l’axe 02, au-dessus de la puce. La position de ses pôles indique l’angle.',
  '07': 'Les trois vis courtes serrent le flasque sur l’axe. Les trois trous du plastique sont à tarauder, pour former le filet.',
  '08': 'La puce lit le champ de l’aimant sans le toucher. Aligner la puce sur l’axe, le circuit imprimé est décalé.',
  '09': 'La collerette centre le support sous le roulement. Les quatre pions positionnent la carte. Deux fenêtres permettent de contrôler l’écart entre l’aimant et la puce.',
  10: 'Ces trois vis se retirent par le dessous pour accéder au capteur et au flasque. Elles se vissent dans les trois écrous 19.',
  11: 'Quatre bandes reliées forment un seul capteur sous la roue. Elles restent immobiles et ne frottent pas.',
  12: 'La carte mesure le signal du cuivre. Le test doit distinguer un doigt posé, une paume en survol et une poussée du bord. Le lecteur actuel ne sait pas lire cette carte.',
  13: 'Le feutre effleure le dessous du plateau. En appuyant davantage, on freine la roue. Il doit rester remplaçable.',
  14: 'Le petit cylindre coulisse dans le socle. Le ressort pousse le feutre vers le plateau.',
  18: 'Le ressort sous le poussoir absorbe une partie des petites irrégularités du plateau. Les spires sont schématiques.',
  19: 'Ces trois écrous se glissent dans le dessus du socle avant de mettre la roue. Ils reçoivent les vis 10.',
  15: 'Le logement hexagonal empêche cet écrou de tourner quand on ajuste le frein.',
  16: 'Ce deuxième écrou bloque le réglage sous le socle. Même référence que 15.',
  17: 'Réglage d’atelier, par dessous, roue arrêtée, avec deux clés de 10. Un tour déplace la vis de 1 mm.',
}
