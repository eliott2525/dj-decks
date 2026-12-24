// The shopping list, in the order of the build. Nothing is bought. A price counts only when it was read on the shop's own page.
import { PARTS } from '../inside/parts.ts'

/** price: for everything on the line, with VAT. null = no price that we could read. search = seen in a search result only, so it is not added up. */
export type Line = { for: [string, number][]; what: string; price: number | null; link?: string; note?: string; search?: string }
export type Basket = { no: number; title: string; before: string; when: string; lines: Line[]; post?: string }

const REICHELT = 'https://www.reichelt.com/fr/fr/shop/produit/', AUDIO = 'https://www.audiophonics.fr/fr/', SCREW = `${AUDIO}visserie-vis-tete-`
/** A line whose price and link stand in hardware/inside/parts.ts. */
const inside = (no: number, more: Partial<Line> = {}): Line => { const p = PARTS.find((q) => q.no === no)!, n = Number(p.count); return { for: [[`${no}`, n]], what: p.pick, price: p.price === null ? null : +(p.price * (no === 19 ? n : 1)).toFixed(2), link: p.link, ...more } }

export const BASKETS: Basket[] = [
  { no: 1, title: 'Computer and sound', before: '1.1', when: 'Everything else waits for the tests of this basket.', post: 'Kubii sends for free from €75. Thomann: €5.90 below €69.', lines: [
    inside(1), inside(2), inside(3, { note: 'Any good empty card of 16 GB or more does it too' }), inside(4), inside(5, { note: 'For the tests. The USB cable from its box is used on the table' }),
    inside(31, { what: 'the sssnake SRR2010, two RCA to two RCA, 1 m', price: 3.85 }), inside(29, { what: 'Cable micro-HDMI to HDMI, 1 m. Screen and keyboard are borrowed' }),
  ] },
  { no: 2, title: 'Controls and music sockets', before: '1.6', when: 'After steps 1.1 to 1.5 went well.', post: 'Reichelt: €7.90. LDLC: not checked.', lines: [
    inside(16, { for: [['16', 1], ['30', 1]], what: '2 x Raspberry Pi Pico 2 H. The second one is the spare, and the tester of step 2.9', price: 12.1 }),
    inside(17), inside(19, { what: '9 x Cherry MX2A Red MX2A-L1NA, one of them spare', price: 5.49 }), inside(20, { note: 'It has no thread. The box holds it on a small board (20b, stop 12)' }), inside(21),
    { for: [['E1', 1]], what: 'Breadboard set, 830 holes', price: 7.46, link: `${REICHELT}jeu_de_cartes_de_connexion_enfichables_830_contacts_module_d_a-282601`, note: 'Leave its small power module in the box' },
    { for: [['E2', 11], ['E3', 1], ['E4', 3]], what: 'Resistor set, 610 pieces, 10 of each value', price: 8.72, link: `${REICHELT}assortiment_de_resistances_cablees_e12-119272`, note: '**It has 10 of 4.7 kΩ, and we need 11.** Add a few more of these' },
    { for: [['E5', 1], ['E6', 1]], what: 'LEDs, 2 green and 2 yellow', price: 0.28 },
    { for: [['E7', 3]], what: '5 x capacitor 100 nF', price: 0.2, link: `${REICHELT}condensateur_ceramique_100_nf_-20_80_y5v_50_100_v_rm_5-9265` },
    { for: [['E8', 1]], what: 'Jumper wires, 40, 15 cm, to cut and solder', price: 1.41, link: `${REICHELT}cartes_de_developpement_-_cable_de_liaison_40_poles_m_m_15_cm-282693` },
    { for: [['23', 7]], what: '4 bags of 10 wires with a JST XH contact on one end, 20 cm, for the seven cables', price: 3.6, link: `${AUDIO}cables-xh-254mm/cable-xh-254mm-femelle-vers-fil-nu-sans-boitier-1-pole-20cm-noir-x10-p-12470.html`, note: '29 wires are needed. All of one colour: label each one. P3 and P6 are longer than 20 cm, so they take two wires each' },
    inside(13), inside(14, { search: '1 m from Nedis €6.90, too long for the box. 0.5 m exists (Lindy 36760), without a price' }),
  ] },
  { no: 3, title: 'The screen', before: '1.8', when: 'The size is still open. This manual is drawn for 9 inch.', post: 'Not checked. It is sold from 8 January 2027.', lines: [
    { for: [['9', 1], ['10', 1]], what: 'Waveshare 9-DSI-TOUCH-B, with its flat cable of 200 mm', price: 87.5, link: 'https://opencircuit.shop/product/9inch-dsi-capacitive-touch-display-wide-color', note: '7 inch: €69.90. 10 inch: €94.50. Another size changes the screen sheet, the bars and the spacers' },
    { for: [['11', 1]], what: 'Its own 5 V lead, from the box of the screen', price: 0 },
    { for: [['E11', 1]], what: 'Jumper wires, 10 cm, pin on one end and socket on the other. Two make the 5 V lead longer, two are for measuring', price: null },
  ] },
  { no: 4, title: 'Plugs for the button board', before: '2.10', when: 'Wait: the board that carries them is not drawn (stop 4). Until then the controls stay on the breadboard.', lines: [
    { for: [['E9', 1]], what: 'JST XH: housings and sockets for P1 to P6', price: null, note: 'At Audiophonics a housing is €0.20 to €0.30, a socket €0.10 to €0.16. Housings with 7 contacts (P1, P6) were not found there' },
  ] },
  { no: 5, title: 'The touch test of the wheel', before: '3.1', when: 'Small and early: it says if a hand is felt through the metal, before a wheel is made.', lines: [
    { for: [['T4', 1]], what: 'SparkFun SEN-14520 with the chip AT42QT1011', price: 5.57, link: 'https://www.digikey.fr/en/products/detail/sparkfun-electronics/14520/8276739', note: 'Not the AT42QT1010, which looks the same' },
    { for: [['T2', 1]], what: 'Copper tape, 50 wide, 10 m', price: 26, link: 'https://www.conrad.fr/fr/p/ruban-adhesif-antistatique-esd-tru-components-cu-f5-0r1000-1569012-cuivre-l-x-l-10-m-x-50-mm-10-m-1569012.html', note: 'Any narrow copper tape does it too, in several pieces' },
    { for: [['T1', 1], ['W2', 1]], what: 'Printed in PETG: touch ring, carrier with the edge (the printer must reach 190 mm), and as a sample the corner of the tray K11 under Play, with its cap K2', price: null, note: 'A friend with a printer, or a print service. No offer asked' },
  ] },
  { no: 6, title: 'The rest of the wheel', before: '3.3', when: 'Only after step 3.2 saw a hand.', lines: [
    { for: [['A2', 1], ['A3', 1]], what: '2 x ball bearing 61901-ZZ', price: 4.28, link: 'https://www.123roulement.com/roulement-palier/roulement-bille/simple-rangee/61901-zz' },
    { for: [['A4', 1]], what: 'Circlip DIN 471, 12 x 1', price: 1, link: 'https://www.123roulement.com/accessoire/circlip/exterieur/circlip-ext-12' },
    { for: [['A5', 1]], what: 'Magnet 6 x 2.5, magnetised across, Radial Magnets 9049', price: 0.86, link: 'https://www.digikey.fr/en/products/detail/radial-magnets-inc/9049/6030786' },
    { for: [['B2', 1]], what: 'Wave spring Smalley SSB-0095-S17', price: null, link: 'https://www.afceur.com/smalley-products/smalley-wave-springs/' },
    { for: [['B5', 1]], what: 'Spring plunger Ganter GN 616-M4-KN, plastic nose', price: null, link: 'https://www.ganternorm.com/en/products/product-family/Stainless-Steel/GN-616-Spring-Plungers-Housing-Stainless-Steel-Bolt-Stainless-Steel-Plastic', search: '£6.30 with VAT at a British shop' },
    { for: [['S2', 1]], what: 'Angle sensor AS5048A, board "Magnetic Encoder"', price: null, link: 'https://www.elecrow.com/magnetic-encoder.html', search: '$24, sent from Japan, delivery and import tax unknown', note: '**See stop 6 before any power**' },
    { for: [['E10', 1]], what: '3M 468MP, 5 sheets of 10 x 10 cm', price: 8.16, link: 'https://www.adesivisicurezza.it/en/double-sided-tapes-vhb/915-3m-468mp-double-sided-adhesive-transfer-4-sheets-10x10cm.html' },
    { for: [['W1', 1], ['W4', 1], ['B3', 1], ['A1', 1], ['B1', 1]], what: 'Made of metal: top, clamp disc, base plate (laser), axle and housing (turned)', price: null, note: 'Ask for offers with the files of the wheel. A shop shows "from €33.30" for a cut sheet like W1. A very rough guess in the cost study: €250 to €940 for one wheel' },
    { for: [['W3', 1], ['S1', 1], ['T5', 4]], what: 'Printed in PETG: cap, holder of the sensor, 4 spacers', price: null },
  ] },
  { no: 7, title: 'Screws and small parts', before: '3.6', when: 'One parcel for the wheel and the box. Bags of 10, so there are spares.', post: 'Audiophonics: not checked. The rest from a hardware shop.', lines: [
    { for: [['B4', 4], ['T6', 4], ['F1', 16], ['F2', 6], ['F10', 4], ['F15', 2], ['F18', 2]], what: '4 bags M3 x 8, button head', price: 2.8, link: `${SCREW}bombee/vis-tbhc-tete-bombee-inox-a2-btr-m3x08mm-x10-p-8106.html` },
    { for: [['T3', 4], ['F16', 2]], what: '1 bag M3 x 10, button head', price: 1.2, link: `${SCREW}bombee/vis-tbhc-tete-bombee-acier-109-btr-m3x10mm-noir-x10-p-6210.html` },
    { for: [['F14', 4]], what: '4 x M3 x 12, countersunk', price: null, note: 'Not found yet. The holes of the sound sockets are made for a flat head' },
    { for: [['S4', 4]], what: '1 bag M3 x 16, button head', price: 0.8, link: `${SCREW}bombee/vis-tbhc-tete-bombee-inox-a2-btr-m3x16mm-x10-p-6205.html` },
    { for: [['F3', 4], ['F19', 2]], what: '1 bag M3 x 16, countersunk', price: 1, link: `${SCREW}fraisee/vis-tfhc-tete-fraisee-inox-a2-btr-m3x16mm-x10-p-6201.html` },
    { for: [['F6', 11]], what: '2 bags M3 x 10, countersunk', price: 1, link: `${SCREW}fraisee/vis-tfhc-tete-fraisee-inox-a2-btr-m3x10mm-x10-p-6202.html` },
    { for: [['F5', 4], ['F8', 4]], what: '1 bag M3 x 8, countersunk', price: 1.9, link: `${SCREW}fraisee/vis-tfhc-tete-fraisee-acier-109-nickele-btr-m3x8mm-argent-x10-p-10932.html` },
    { for: [['F7', 2]], what: '1 bag M3 x 6, countersunk', price: 0.5, link: `${SCREW}fraisee/vis-tfhc-tete-fraisee-acier-109-nickele-btr-m3x6mm-argent-x10-p-8104.html`, note: 'See stop 3: the length is only planned' },
    { for: [['S5', 2]], what: '1 bag M3 x 5, countersunk, and 2 thin nuts M3 (1.8 high, DIN 439)', price: 1, link: `${SCREW}fraisee/vis-tete-fraisee-acier-109-btr-m3x5mm-x10-p-11551.html`, note: 'The thin nuts come from a hardware shop, without a price' },
    { for: [['F11', 4], ['F12', 8]], what: '2 bags M2.5 x 6', price: 1.8, link: `${SCREW}cylindrique/vis-tchc-tete-cylindrique-inox-a2-btr-m25x06mm-x10-p-8108.html`, note: 'With a cylinder head: it takes the 2 mm key, and is 1 mm higher than the button head of the model. Under the floor there is room. Behind the screen (F11) nobody has checked it' },
    { for: [['F13', 8]], what: '8 x M2.5 x 4, button head', price: null, note: '**Do not take M2.5 x 5.** It would meet the screw from below (F12) in the middle of the 6 mm spacer' },
    { for: [['F17', 1]], what: '1 bag M4 x 16, button head', price: 0.9, link: `${SCREW}bombee/vis-tbhc-tete-bombee-inox-a2-btr-m4x16mm-x10-p-6208.html`, note: 'And a normal M4 nut, €0.50 for 10' },
    { for: [['M2', 4], ['W5', 1], ['B6', 1]], what: '4 x M4 x 14 countersunk, 1 x M5 x 12 countersunk, 1 thin nut M4 (2.2 high, DIN 439)', price: null },
    { for: [['M1', 4], ['F4', 4], ['F20', 2], ['F9', 4]], what: 'Spacers: 4 of 5 mm for M4, 6 of 7 mm for M3 (6 across), 4 with an M3 thread to be cut to about 12.1 mm', price: null, note: 'Take five of 5 mm: one goes under the clamp 24. Wait with F9 until the posts of the real screen are measured (stop 11)' },
    { for: [], what: '2 bags nuts M3 for F14, F15, F16, F18 and F19 (12 needed), 1 bag nuts M4 for F17', price: 1.7, link: `${AUDIO}visserie-ecrous/ecrou-hu-inox-a2-m3x23mm-x10-p-6659.html` },
    { for: [['22', 8]], what: PARTS[21].pick, price: PARTS[21].price, link: PARTS[21].link },
  ] },
  { no: 8, title: 'The inside of the box', before: '4.1', when: 'These parts come before the metal, because step 4.1 measures them.', lines: [
    { for: [['E12', 1]], what: 'A small plastic clip for the folded flat cable, opens by hand', price: null, note: 'Not chosen yet (stop 16)' },
    inside(6), inside(7, { search: '$3.68 each without tax at TME. Farnell writes "no longer made" beside one version, so look for stock first' }), inside(8),
    inside(24, { search: '€4.27 for 100 at RS' }), inside(25), inside(26),
    { for: [['C12', 4]], what: '4 rubber feet, stuck on, 22 across and 4 high', price: null, search: '3M Bumpon 20 x 8 mm, €1.90 for 4. They are 4 mm higher than planned' },
  ] },
  { no: 9, title: 'To have made for the box', before: '4.2', when: 'Nothing here is ordered before both tables of step 4.1 are filled in.', lines: [
    { for: [['C1', 1], ['C2', 1], ['C3', 1], ['C4', 1], ['C5', 1], ['C6', 1], ['C7', 1], ['C13', 1]], what: 'Aluminium from the laser: floor, walls (3 mm), sides and sheets (4 mm), cover (2 mm). Then threads and soft edges', price: null, note: 'Tell the workshop: in C7 only 1.05 mm stays between the four holes of F8 and the window of the screen, so those holes come first and the window last. No workshop was asked. The cost study has only one number for all three boxes together: €850 to €2,680 without tax' },
    { for: [['C8', 1], ['C9', 2], ['C10', 2], ['C11', 2]], what: 'Bar with two slopes, and six corner blocks 10 x 10 (the two in front 15 x 10) with M3 threads', price: null, note: 'Printed ones are good enough for a first try' },
    { for: [['12', 2]], what: PARTS[11].pick.replace(/, about.*/, ', 238 long, four holes each'), price: null },
    { for: [['15', 1]], what: 'Bracket of the music sockets, printed', price: null, note: 'Not drawn yet (stop 9)' },
    { for: [['K11', 1], ['K12', 1], ['K1', 1], ['K2', 1], ['K3', 1], ['K4', 1], ['K5', 1], ['K6', 1], ['K7', 1], ['K8', 1], ['K9', 1], ['K10', 1]], what: 'Printed: two trays, eight caps, the Browse knob, the tempo cap', price: null, note: 'Print one corner of a tray first (stop 13)' },
    { for: [['20b', 1]], what: 'Small board under Browse, 34 x 18, 1.6 thick', price: null, note: 'Its outline is on the last page of `templates-a4.pdf`. Its copper is not drawn (stop 12)' },
    { for: [['K13', 4]], what: 'Stabilisers as in keyboards, 4', price: null, note: 'A guess (stop 13)' },
  ] },
]

/** is: the words that the steps use for it. check.ts looks for every tool of every step here. */
export type Tool = { what: string; from: string; price: number | null; link?: string; is: RegExp }
export const TOOLS: Tool[] = [
  { what: 'Your own computer with a card reader. A printer, a steel ruler and card', from: '1.1', price: null, is: /your own computer|Raspberry Pi Imager|clock|phone that films|this page and a pen|card box of the first page/ },
  { what: 'Borrow: screen with HDMI, USB keyboard, USB 3 stick, headphones with a 6.3 mm plug or adapter, mixer with a LINE input', from: '1.2', price: null, is: /borrowed|headphones|USB 3 stick|USB cable from the box|thermometer/ },
  { what: 'Multimeter with a beep and a diode test', from: '1.8', price: 8.2, link: `${REICHELT}multimetre_numerique-362173`, is: /multimeter/ },
  { what: 'Soft cloth, alcohol, pen and tape for labels, double-sided tape', from: '1.5', price: null, is: /cloth|pen and tape|double-sided tape/ },
  { what: 'Soldering iron with a stand', from: '2.2', price: 7.55, link: `${REICHELT}fer_a_souder_electrique_230_v_30_w-89497`, is: /soldering iron/ },
  { what: 'Solder without lead, 70 g', from: '2.2', price: 15.12, is: /solder$/ },
  { what: 'Wire cutter and stripper, side cutter, scissors, heat-shrink sleeve of 2 to 3 mm', from: '2.2', price: null, is: /wire cutter|side cutter|scissors|heat-shrink|wires \(E8\)|thin wire/ },
  { what: 'A flat disc of aluminium, about 160 mm, and any sheet of metal, only for the touch test', from: '3.2', price: null, is: /disc of aluminium|sheet of metal/ },
  { what: 'Circlip pliers, safety glasses, two-part glue, toothpick, ring terminal M3 with a short wire', from: '3.4', price: null, is: /circlip pliers|glasses|glue|toothpick|ring terminal/ },
  { what: 'Hex keys 1.5, 2, 2.5 and 3 mm. Flat spanners 5.5 (M3) and 7 (M4), socket 5.5 with a handle. Flat screwdriver', from: '3.6', price: null, is: /hex key|flat spanner|socket 5\.5|flat screwdriver/ },
  { what: 'Calliper with a depth rod', from: '3.8', price: null, is: /calliper/ },
  { what: 'Drill 12.1 mm for plastic, only if the hole of W2 is too narrow', from: '3.10', price: null, is: /drill/ },
  { what: 'A flat table. Saw and file for the spacers F9. Card of 1.2 mm', from: '4.4', price: null, is: /flat table|saw and file|strip of card/ },
  { what: 'Two straight strips of wood, 45 cm long, 4 cm high, about 2 cm thick. They carry each sheet, so that nothing under it touches the table', from: '4.10', price: null, is: /strips of wood/ },
  { what: 'Two piles of books, 12 cm high, or a second person', from: '5.1', price: null, is: /books|second pair of hands/ },
]
export const POST = [{ what: 'Thomann', price: 5.9 }, { what: 'Reichelt', price: 7.9 }]
export const sum = (b: { price: number | null }[]) => +b.reduce((t, l) => t + (l.price ?? 0), 0).toFixed(2)
export const euro = (v: number) => `€${v.toFixed(2)}`

/** What can be tried with the hands before anything is ordered, the cheapest first. */
export const FIRST: { cost: string; what: string; how: string; says: string }[] = [
  { cost: '€0', what: 'A box of paper and card, one evening', how: 'Print pages 2 to 5 and 10 to 15 of `templates-a4.pdf` (in `hardware/player/out`) at 100 %, pages 10 and 11 twice: 12 sheets. Lay a ruler on both lines of 100 mm. Glue them onto card, cut out both sides, both walls and both sheets, and tape them together. The sides give the right height and both slopes. Glue on the wheel, the caps and the screen.',
    says: 'Do both hands reach Cue, Play, the wheel and the tempo? Is 45 mm in front too high? Is 9 inch the right screen? These three answers change the metal, the screen and the prints. Everything else can wait for them.' },
  { cost: 'two small prints and one key', what: 'Do the keys hold?', how: 'Print the corner of the tray K11 under Play, and the round cap K2. Click in one key (19, €0.61) and two stabilisers, put the cap on, and press it at its edge.', says: 'Stop 13. If the cap tilts, both trays and the openings in the sheet change.' },
  { cost: '€31.57 and the button board', what: 'Does the wheel feel a hand?', how: 'Step 3.2: the touch board, copper tape and one printed ring, on the breadboard of part 2.', says: 'If it does not, the wheel needs another plan, and no metal has been paid for.' },
]
