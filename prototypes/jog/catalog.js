// One entry per shopping line. Body counts and print volumes come from model.py.
// Quantities for adhesive and wire are allowances. Filament comes from slice.py.
export function shopping(parts) {
  const count = (key) => parts.filter((p) => p.ref === key).reduce((n, p) => n + p.qty, 0)
  const grams = Number(parts.reduce((v, p) => v + (p.grams || 0), 0).toFixed(2))
  const goods = [
    [
      '01',
      'Alu 5052 · Uxcell P-2114956',
      count('01'),
      2,
      21.48,
      'https://www.harfington.com/de-de/products/p-2114956',
      'Prix allemand. Vérifier la planéité et le tarif livré en France.',
    ],
    [
      'PETG',
      'PETG noir · Arianeplast 423',
      grams,
      1000,
      19.99,
      'https://www.arianeplast.com/fr/3d-filament-petg/423-petg-noir-3d-filament-arianeplast-fabrique-en-france.html',
      'Simulation PrusaSlicer, 30 % de remplissage à 1,27 g/cm³. Prix de décembre 2026 à revoir.',
      'g',
      250,
    ],
    [
      '04',
      'ISB 3205-ZZ · 25 × 52 × 20,6',
      count('04'),
      1,
      10.85,
      'https://adajusa.fr/en/double-row-angular-contact-ball-roller/9821-bearing-3205-zz-25x52x20-6mm-isb-8435532898214.html',
      'Confirmer le jeu normal, la forme des bagues et la résistance au démarrage.',
    ],
    [
      '08',
      'Kit AS5048A-TS_EK_AB · 4759580',
      count('08'),
      1,
      17.82,
      'https://fr.farnell.com/ams-osram-group/as5048a-ts-ek-ab/carte-adaptateur-capteur-position/dp/4759580',
      'Sur commande. 14,85 € HT + 20 % supposés. Confirmer l’aimant inclus et la révision.',
    ],
    [
      '07',
      'Vis laiton M3 × 12 · DIN 84',
      count('07'),
      10,
      10.23,
      'https://www.vis-express.be/vis-metaux-tete-cylindrique-tc-fendue-laiton-din-84/34907-vis-metaux-laiton-tete-cylindrique-tc-fendue-m3x12-microvis-3663072238527.html',
      'Lot belge. Le prix pour 100 est plus bas par vis mais plus élevé par lot.',
      'u',
      2,
    ],
    [
      '11',
      'Ruban cuivre 25 mm · COP25',
      count('11') * 75,
      1000,
      3,
      'https://www.guitarnblues.com/7616-cuivre-blindage-guitare-auto-adhesif-25mm.html',
      'Vérifier la continuité des quatre bandes.',
      'mm',
      100,
    ],
    [
      '12',
      'SparkFun AT42QT1011 · SEN-14520',
      count('12'),
      1,
      6.2,
      'https://www.gotronic.fr/art-module-touche-tactile-sen-14520-27979.htm',
      'Touche externe à essayer. Ce module ne donne que oui ou non.',
    ],
    [
      '13',
      'Feutre adhésif Ø10 × 2',
      count('13'),
      108,
      7.33,
      'https://www.amazon.fr/dp/B07PKFS9Z5',
      'Ancien relevé de décembre 2026. Lot et épaisseur à confirmer.',
      'u',
      5,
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
      0.17,
      'https://www.marleva.net/7539-vis-a-tete-hexagonale-th-entierement-filetee-din-933-m-6-x-20-inox-a2.html',
      'Pas de 1 mm. Provision avec TVA.',
    ],
    [
      'AD',
      'Double face 3M GPT-020 · 12 mm',
      1000,
      50000,
      10.69,
      'https://solbi-mural.com/fr/rubans-adhesifs-double-face/78-3m-ruban-double-face-polyester-gpt-020-transparent-4054596009530.html',
      '0,2 mm pour les deux cartes et le disque. Tester l’adhérence.',
      'mm',
      500,
    ],
    [
      'EP',
      'Araldite Standard · 2 × 15 ml',
      0.1,
      30,
      16.07,
      'https://www.amazon.fr/dp/B00AU0MW1K',
      'Aimant. Prix de décembre 2026 à revoir. Provision incluant les pertes.',
      'ml',
      2,
    ],
    [
      'FL',
      'Fil souple 0,14 mm²',
      3.2,
      10,
      2.01,
      'https://www.reichelt.com/fr/fr/shop/produit/toron_en_cuivre_isole_10_m_1_x_0_14_mm_blanc-10299',
      'Longueur provisoire. Prix de décembre 2026. Repérer les extrémités.',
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
  }))
  for (const p of parts) {
    p.shop = p.file ? 'PETG' : p.id === '06' ? '08' : p.ref
    if (!goods.some((g) => g.id === p.shop)) throw Error('Missing reference ' + p.id)
  }
  const total = (f) => goods.reduce((s, g) => s + g.price * f(g), 0)
  const packs = (wheels, extra) => total((g) => Math.ceil((g.n * wheels + g.extra * extra) / g.pack))
  // Provisional tools/test allowance, subject to borrowing and actual quotes.
  const tools = [
    ['Taraud M3 et porte-taraud', 15],
    ['Tournevis plat et deux clés de 10', 12],
    ['Petites fournitures et gabarit d’essai', 8],
    ['Chute de panneau et fixation du socle', 9],
  ]
  const once = tools.reduce((a, t) => a + t[1], 0)
  return {
    goods,
    tools,
    once,
    single: total((g) => g.n / g.pack),
    one: packs(1, 0),
    first: packs(1, 1) + once,
    two: packs(2, 1) + once,
  }
}

export const notes = {
  '01': 'Le dessus se colle sur la roue. Le métal reste isolé. On espère détecter la main à travers le plastique et l’air.',
  '02': 'Le bord strié, le plateau et l’axe central forment un seul bloc. La grande face plane se pose sur le lit de l’imprimante.',
  '03': 'Le socle porte le roulement, le cuivre et le frein. Il se fixe sur la table avant de poser la roue.',
  '04': 'La bague intérieure tourne avec l’axe. Deux rangées de billes dans le même roulement guident le mouvement.',
  '04b':
    'La bague extérieure reste dans le socle. Le gris représente aussi les billes et les flasques internes, sans les détailler.',
  '05': 'Cette rondelle imprimée retient la bague intérieure par le bas. Le bout de l’axe passe au centre.',
  '06': 'Prévu dans le kit 08. Il se loge au bout de l’axe 02, au-dessus de la puce. La position de ses pôles indique l’angle.',
  '07': 'Trois vis en laiton serrent le flasque sur l’axe. Les trois trous du plastique sont à tarauder, pour former le filet.',
  '08': 'La puce lit le champ de l’aimant sans le toucher. Aligner la puce sur l’axe, le circuit imprimé est décalé.',
  '09': 'Cette pièce ferme le logement du roulement. Le fond porte la carte et la fente laisse sortir les fils.',
  10: 'Ces trois vis se retirent par le dessous pour accéder au capteur et au flasque. Même référence que 07.',
  11: 'Quatre bandes reliées forment un seul capteur sous la roue. Elles restent immobiles et ne frottent pas.',
  12: 'Cette carte devrait détecter une main sur le dessus via le cuivre. Le risque est de confondre survol et toucher.',
  13: 'Le feutre effleure le dessous du plateau. En appuyant davantage, on freine la roue. Il doit rester remplaçable.',
  14: 'Le petit cylindre coulisse dans le socle. La vis le pousse vers le haut, sans toucher directement la roue.',
  15: 'Le logement hexagonal empêche cet écrou de tourner quand on ajuste le frein.',
  16: 'Ce deuxième écrou bloque le réglage sous le socle. Même référence que 15.',
  17: 'Par le dessous, régler le frottement à l’arrêt. Un huitième de tour déplace le poussoir de 0,125 mm.',
}
