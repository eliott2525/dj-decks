// One entry per shopping line. Body counts and print volumes come from model.py.
// Quantities for adhesive and wire are allowances. Filament comes from slice.py.
export function shopping(parts) {
  const count = (key) => parts.filter((p) => p.ref === key).reduce((n, p) => n + p.qty, 0)
  const grams = Number(parts.reduce((v, p) => v + (p.grams || 0), 0).toFixed(2))
  const goods = [
    [
      '01',
      'Alu 5052 Ø150 × 3 mm · Uxcell P-2114956',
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
      'Délai fabricant annoncé de 7 semaines, à confirmer. 14,85 € HT + 20 % supposés. Vérifier la révision et la présence de l’aimant 06 avant toute commande.',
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
      'Adafruit MPR121 · ADA1982',
      count('12'),
      1,
      10.2,
      'https://www.gotronic.fr/art-module-tactile-capacitif-12-entrees-ada1982-22162.htm',
      'Pour mesurer le signal sur le banc. Interface I²C. Le logiciel actuel ne sait pas la lire.',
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
      0.6,
      'https://www.vis-express.fr/vis-metaux-inox-a2-tete-hexagonale-th-din-933/19040-vis-metaux-inox-a2-tete-hexagonale-th-m6x20.html',
      'Pas de 1 mm, même fournisseur que les écrous et les vis 07.',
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
      'Fil souple 0,14 mm² · FC14N 49090',
      3.2,
      10,
      2.3,
      'https://www.gotronic.fr/art-bobine-10-m-de-cablage-fc14n-23880.htm',
      'Longueur provisoire. Repérer chaque extrémité. Grouper avec la carte 12.',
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
    date: id === '18' ? 'Provision' : ['PETG', '13', 'EP'].includes(id) ? '12/2026' : '02/01/2027',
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
  const total = (f) => goods.reduce((s, g) => s + f(g), 0)
  const packs = (wheels, reserve) =>
    total((g) => {
      const need = g.n * wheels + (reserve ? g.extra : 0)
      return Math.ceil(need / g.pack) * g.price
    })
  // One delivery per domain. Unknown charges stay blank.
  const estimates = {
    'fr.farnell.com': [
      17.99,
      'Préparation sous 75 € HT, hypothèse haute 14,99 € HT + 20 %. Tarif à confirmer.',
      'https://fr.farnell.com/terms-of-purchase',
    ],
    'guitarnblues.com': [5, 'À partir de 5 € en France métropolitaine.'],
    'gotronic.fr': [4.5, 'Point relais à partir de 4,50 € pour la carte et la bobine de fil.'],
  }
  const shipping = [...new Set(goods.map((g) => g.vendor))].map((vendor) => {
    const [amount, note, link] = estimates[vendor] ?? [null, 'À chiffrer']
    return { vendor, amount, note, link: link || goods.find((g) => g.vendor === vendor).url }
  })
  const known = shipping.reduce((sum, g) => sum + (g.amount ?? 0), 0)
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
