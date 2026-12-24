// The numbered parts list of one player. The numbers are the ones in placement.json and in the drawings.
// Prices with VAT, read on 24 December 2026 on the page behind the link. Nothing is bought. Every pick is a proposal.
// How sure a size is: drawing (the maker's drawing or 3D file), shop (a shop page or the maker's product page), photo (measured on a photo), guess.
type How = 'drawing' | 'shop' | 'photo' | 'guess'
export type Item = {
  no: number; name: string; count: number | string; place: 'in the box' | 'through the wall' | 'outside' | 'later'
  pick: string; link?: string; price: number | null; note?: string
  sizes: [string, How][]; other: string[]; unknown: string[]
}
const KUBII = 'https://www.kubii.com/fr/', LDLC = 'https://www.ldlc.com/fiche/', AUDIO = 'https://www.audiophonics.fr/fr/', REICHELT = 'https://www.reichelt.com/fr/fr/shop/produit/'

export const PARTS: Item[] = [
  { no: 1, name: 'Computer', count: 1, place: 'in the box', pick: 'Raspberry Pi 5, 4 GB', link: `${KUBII}cartes-nano-ordinateurs/4106-raspberry-pi-5-3272496315938.html`, price: 139.8,
    sizes: [['85 x 56, four holes of 2.7 at 58 x 49. The USB and network sockets stick out 3 and stand 16 to 17.4 high', 'drawing']], other: ['8 GB version, same sizes'], unknown: [] },
  { no: 2, name: 'Cooler', count: 1, place: 'in the box', pick: 'Raspberry Pi Active Cooler', link: `${KUBII}ventilateurs-dissipateurs-thermiques/4109-ventilateur-dissipateur-officiel-pour-raspberry-pi-5.html`, price: 6,
    sizes: [['63.5 x 42.5, about 10.3 above the board. The model counts 13.7, with its pins', 'drawing']], other: [], unknown: ['how warm the closed box gets. Measure it with the real parts'] },
  { no: 3, name: 'System card', count: 1, place: 'in the box', pick: 'Raspberry Pi microSD 32 GB A2', link: `${KUBII}support-de-stockage/4392-2101-carte-sd-officielle-raspberry-pi-3272496319158.html`, price: 34.8,
    sizes: [['sticks out 2.5 of the computer', 'drawing']], other: [`SanDisk Ultra 32 GB, €21.95 (${LDLC}PB00513649.html)`], unknown: [] },
  { no: 4, name: 'Power supply, 27 W', count: 1, place: 'through the wall', pick: 'Raspberry Pi 27 W USB-C, European plug. The supply stays outside, its cable of 1200 goes into the box', link: `${KUBII}alimentations/4107-1818-alimentation-raspberry-pi-27w-usb-c-3272496315761.html`, price: 12.9,
    sizes: [['plug 12.3 x 7.3 at most, 24 long with its sleeve', 'drawing'], ['cable about 4 thick', 'photo']], other: [`Kubii's other 27 W supply, €14.55, only if it says 5.1 V and 5 A`], unknown: ['the exact thickness of the cable, so the clamp (24) comes after it'] },
  { no: 5, name: 'Test sound card', count: 1, place: 'in the box', pick: 'Behringer U-Phoria UM2, for the tests only', link: 'https://www.thomann.fr/behringer_u_phoria_um2.htm', price: 29, note: 'Its front shows in a window of the back wall',
    sizes: [['128 wide', 'shop'], ['110 deep, 47.5 high, 55 with its knobs', 'photo'], ['places of its sockets, 1 to 2 more or less', 'photo']], other: ['Behringer UMC202HD, €59: larger, it does not fit in this place', 'outside the box on a USB cable, then the box can be 11 lower'], unknown: ['its real height and depth: measure it before the case is cut. 1 more in height means 1 more for the front edge'] },
  { no: 6, name: 'Sound cable inside', count: 1, place: 'in the box', pick: 'Profigold PROA4200, two RCA to two RCA, 0.5 m', link: `${AUDIO}cables-rca-rca/profigold-proa4200-cable-de-modulation-rca-stereo-ofc-05m-p-9779.html`, price: 15.9,
    sizes: [['plug 50 long, cable 6 thick', 'shop'], ['plug 12 thick', 'guess']], other: ['Cordial EU 0,5 CC, €6.30 at Thomann, sizes unknown', `Real Cable 2RCA-1, 0.5 m, €14.95 (${LDLC}PB00137361.html), sizes unknown`], unknown: ['whether the 50 counts the pin', 'how tight the cable may bend: 15 to its middle line is a guess'] },
  { no: 7, name: 'Sound sockets for the mixer', count: 2, place: 'through the wall', pick: 'Cliff CP30230 (red) and CP30231 (white), a socket on both sides', link: 'https://www.tme.eu/gb/details/cp30230/av-adapters/cliff/', price: null, note: 'About 3.7 dollars each at TME, read in a search result only',
    sizes: [['plate 26 x 31, hole 24, two screws at 19 x 24, 28 deep behind the plate, wall up to 3', 'drawing']], other: ['Switchcraft EHRCA2BX: same plate and hole, 29.2 deep', 'Monacor T-730G, €4.50 each at Audiophonics: another hole, size unknown'], unknown: ['a price in euros'] },
  { no: 8, name: 'USB cable of the sound card', count: 1, place: 'in the box', pick: 'Audiophonics 7122, USB-A to USB-B, 0.45 m', link: `${AUDIO}cables-usb-hubs/cable-usb-a-male-usb-b-male-20-connecteurs-plaques-or-045m-noir-p-7122.html`, price: 2.19,
    sizes: [['0.45 m in the text, 0.40 in the table of the same page', 'shop'], ['plugs about 38 long with their sleeve, 4 more or less', 'photo']], other: ['the cable that comes with the UM2, if it is not much longer'], unknown: ['its real length. The box needs 321', 'how tight it bends: the way allows 13'] },
  { no: 9, name: 'Screen', count: 1, place: 'in the box', pick: 'OPEN: 7, 9 or 10 inch. The box is worked out for all three', price: null, note: 'Not in the total',
    sizes: [['7 inch: 189.3 x 120.2, posts end 15 under the glass', 'drawing'], ['9 inch: 222.5 x 140, posts end 16.1 under the glass', 'drawing'], ['10 inch: 248.1 x 166.9, posts end 15.6 under the glass', 'drawing']],
    other: [`Raspberry Pi Touch Display 2, 7 inch, €69.90 (${KUBII}ecrans-supports/4466-raspberry-pi-touch-display-2-5056561803937.html)`, 'Waveshare 9-DSI-TOUCH-B, €87.50, from 8 January 2027 (https://opencircuit.shop/product/9inch-dsi-capacitive-touch-display-wide-color)', `Raspberry Pi Touch Display 2, 10 inch, €94.50 (${KUBII}ecrans-supports/5133-raspberry-pi-touch-display-2-101-portrait-5056561805061.html)`], unknown: ['from which side the flat cable goes into the 7 and 10 inch. The way is counted for the long side'] },
  { no: 10, name: 'Flat cable of the screen', count: 1, place: 'in the box', pick: 'the one that comes with the screen', price: 0,
    sizes: [['9 inch: 200 long, 22 to 22 contacts. The box needs 113', 'shop']], other: ['7 inch: 22 to 15 contacts, 300 long, €2.25 (https://elektronicavoorjou.nl/en/product/rpi-display-cable-standard-mini-300mm/)'], unknown: ['the length that comes with the 7 and 10 inch. To open the box it must be at least 145 (7 inch), 140 (9 inch) or 160 (10 inch)', 'a 22 to 22 cable longer than 200: none found'] },
  { no: 11, name: '5 V lead of the screen', count: 1, place: 'in the box', pick: 'the lead that comes with the screen, made longer with loose wires (plug on one end, socket on the other): 100 more for the 9 inch, 200 more for the 7 and 10 inch', price: null, note: 'A few cents out of a set of jumper wires',
    sizes: [['9 inch: its own lead is about 110 long', 'shop']], other: [], unknown: ['the length of the leads of the 7 and 10 inch'] },
  { no: 12, name: 'Bars behind the screen', count: 2, place: 'in the box', pick: 'flat steel 15 x 3, about 205, 238 or 264 long (7, 9, 10 inch), four holes each, with M3 spacers on the sheet', price: null, note: 'From the case. Team 04 chooses how the spacers hold on the sheet',
    sizes: [['spacers of 11 (7 inch), 12.1 (9 inch) or 11.6 (10 inch). Calculated from the drawings', 'drawing']], other: ['aluminium 15 x 5: 2 more in height'], unknown: ['the real depth of the posts: measure the screen, then cut the spacers'] },
  { no: 13, name: 'Music sockets USB-A and USB-C', count: 1, place: 'through the wall', pick: 'Delock 64375, small hub with loose sockets on short leads', link: `${LDLC}PB00764821.html`, price: 39.95, note: 'It gives 0.9 A to all its sockets together. Two of its four sockets stay unused, tied up in the box',
    sizes: [['about 250 long in all', 'shop'], ['socket A 16.3 x 9.5 x 34, socket C 13 x 7 x 30, leads 60, box 33 x 31 x 10. All 10 more or less in length, 1 to 2 in the rest', 'photo']], other: [`Delock 64284, €34.75 (${LDLC}PB00677589.html): all sockets on one face, but 92 x 46 x 23, too wide beside a 9 inch screen`, `Delock 64384, €39.95 (${LDLC}PB00764819.html): 102 x 30 x 12, needs a USB-C socket at the computer`], unknown: ['every size: no drawing exists. Buy and measure it before the holes are cut', 'whether a stick keeps playing when a second one goes in'] },
  { no: 14, name: 'Longer USB 3 cable for the hub', count: 1, place: 'in the box', pick: 'USB 3, A plug to A socket, 0.5 m', price: null, note: 'Not found with a price. 1 m from Nedis is €6.90, 0.15 m from StarTech €9.95, both at LDLC',
    sizes: [['cable about 5 thick, joint of two plugs about 75 long', 'guess']], other: ['1 m does not fit: there is no room for the rest of it'], unknown: ['the exact part', 'how tight it bends: the way allows 14 to its middle line. If it is stiffer, take one with an angled plug'] },
  { no: 15, name: 'Clamp for the two music sockets', count: 1, place: 'in the box', pick: 'a bracket on the back wall, two M3 screws, with two printed halves of 46 x 26 x 12 that hold the sockets', price: null, note: 'Drawn after the sockets are measured. The screen sheet only has the two openings, so it can come up while the sockets stay. It must hold a stick that is pushed and pulled',
    sizes: [['room in the model: 46 x 26 x 12', 'guess']], other: ['milled from aluminium'], unknown: ['how strong it must be'] },
  { no: 16, name: 'Control board', count: 1, place: 'in the box', pick: 'Raspberry Pi Pico 2 H on a small carrier board (team 03)', link: `${REICHELT}raspberry_pi_pico_2_h_rp235x_cortex-m33_microusb-398577`, price: 6.05,
    sizes: [['Pico: 51 x 21', 'drawing'], ['room for everything: 80 x 50 x 25 with its spacers', 'guess']], other: ['Pico 2 H at Kubii, €6.96, in the same parcel as the computer'], unknown: ['the carrier: its size, its holes, its plugs'] },
  { no: 17, name: 'USB cable of the control board', count: 1, place: 'in the box', pick: 'StarTech UUSBHAUB50CM, USB-A to Micro-USB with data, 0.5 m', link: `${LDLC}PB00265194.html`, price: 10.9,
    sizes: [['500 long', 'shop'], ['plug 25 long', 'guess']], other: [`Reichelt, 1 m, €2.43 (${REICHELT}cable_de_donnees_usb-a_-_micro_usb_1_m-78836): 0.8 m must be rolled up`], unknown: ['its plugs. The box needs 167'] },
  { no: 18, name: 'Wheel', count: 1, place: 'in the box', pick: 'the module of team 01, with its own parts list', price: null, note: 'Not in the total',
    sizes: [['190 across, 29.9 under the top of the sheet, from the 3D model of team 01', 'drawing']], other: [], unknown: ['its last size'] },
  { no: 19, name: 'Keys', count: 8, place: 'in the box', pick: 'Cherry MX2A Red MX2A-L1NA under each: Play, Cue, Loop in, Loop out, 4 beat, 8 beat, Jump back, Jump ahead', link: `${REICHELT}module_de_bouton_rouge_rvb_cherry_mx-401645`, price: 0.61, note: 'Without caps. Chapter 6 chose this switch for Play and Cue. For the other six it is an assumption',
    sizes: [['switch 14 x 14, 8.3 under the sheet, with its pins 12', 'drawing'], ['17 deep with wires', 'guess']], other: [], unknown: ['the caps and the lights'] },
  { no: 20, name: 'Browse knob', count: 1, place: 'in the box', pick: 'ALPS STEC12E08, turn and push, with its cap', link: `${REICHELT}encodeur_rotatif_a_impulsions_alps_stec12e_24_24_vert_mt-73923`, price: 2.87,
    sizes: [['13.4 square, 16 under the sheet with wires', 'guess']], other: [], unknown: ['a cap of 46 as in the body study'] },
  { no: 21, name: 'Tempo slider', count: 1, place: 'in the box', pick: 'ALPS RSA0N12, 100 of travel', link: `${REICHELT}potentiometre_a_glissiere_alps_de_grande_qualite_lineaire_ster-73873`, price: 5.03,
    sizes: [['128 x 16, 12 under the sheet, pins to 22.5', 'drawing']], other: [], unknown: ['its cap'] },
  { no: 22, name: 'Spacers M2.5', count: 8, place: 'in the box', pick: 'Audiophonics 19705, brass, 6 long, bag of 10. Four under the computer, four under the control board', link: `${AUDIO}visserie-entretoises/entretoises-laiton-femelle-femelle-m2-5-x6mm-p-19705.html`, price: 0.8, note: 'Price of the bag',
    sizes: [['6 long', 'shop'], ['5.5 thick', 'guess']], other: [], unknown: [] },
  { no: 23, name: 'Cables of the controls', count: 7, place: 'in the box', pick: 'loose wires with JST XH plugs at the control board. We make them, cut to the lengths in placement.json', price: null,
    sizes: [['170 to 340 long, 3 to 7 wires', 'guess']], other: [], unknown: ['the plugs: team 03 has not drawn the board'] },
  { no: 24, name: 'Clamp of the power cable', count: 1, place: 'in the box', pick: 'clip of nylon for a cable of 4 to 5, on a spacer of 5, screw M4 x 16 from below and a nut on top', link: 'https://ie.rs-online.com/web/p/p-clips/2209399', price: null, note: 'So a pull on the cable does not reach the computer. 4.27 euros for 100',
    sizes: [['inside 5, 9.6 wide, hole 4.8', 'shop']], other: [], unknown: ['the thickness of the power cable'] },
  { no: 25, name: 'Strap and two small angles', count: 1, place: 'in the box', pick: 'hook and loop strap 16 wide, about 400 long, and two angles 15 x 15 x 2 with one M3 screw each', price: null, note: 'They hold the sound card (5). A piece of the same tape holds the hub (13) on top of the strap',
    sizes: [['strap 2.5 thick', 'guess']], other: [], unknown: [] },
  { no: 26, name: 'Cable ties and bases', count: 6, place: 'in the box', pick: 'ties of 2.5 with bases to stick on the floor', price: null, sizes: [], other: [], unknown: [] },
  { no: 27, name: 'Small sound card', count: 1, place: 'later', pick: 'Raspberry Pi DAC+ on a 16 high header, instead of the test card (5)', link: `${KUBII}hat-dac-modules/3181-1411-carte-dac-audio-iqaudio-3272496311565.html`, price: 23.4, note: 'With it the front edge can be 34. It covers the pins that give 5 V to the screen, and its RCA plugs must be angled',
    sizes: [['65 x 57, RCA sockets stick out 8.5', 'drawing']], other: [], unknown: ['a price in euros for the header with spacers: about 12 dollars in the M.2 HAT+'] },
  { no: 28, name: 'Screws', count: '1 set', place: 'in the box', pick: 'M2.5 x 6 from below into the spacers (8), M2.5 x 4 on top of the computer (4) and of the control board (4), M3 x 12 with nuts for the sound sockets (4), M3 x 8 with nuts for the two angles (2), M3 x 10 with nuts for the bracket of the music sockets (2), M3 x 8 through the bars into their spacers (4) and, if the case has no press-in studs, through the sheet into the same spacers (4), M2.5 or M3 into the posts of the screen as its maker says (4), M4 x 16 with a nut for the power clamp (1). The screws of the case and of the wheel are not in it', price: null, sizes: [], other: [], unknown: [] },
  { no: 29, name: 'Screen and keyboard for setting up', count: 1, place: 'outside', pick: 'borrowed, with a micro-HDMI to HDMI cable', link: `${KUBII}cables-adaptateurs-video/2687-1759-cable-micro-hdmi-vers-hdmi-officiel-raspberry-pi-3272496315570.html`, price: 5.94, note: 'Used with the box open. Later through the covered hole in the back wall', sizes: [], other: [], unknown: [] },
  { no: 30, name: 'Tester for the buttons', count: 1, place: 'outside', pick: 'a second Raspberry Pi Pico 2 H, from chapter 6. It is also the spare', link: `${REICHELT}raspberry_pi_pico_2_h_rp235x_cortex-m33_microusb-398577`, price: 6.05, sizes: [], other: [], unknown: [] },
  { no: 31, name: 'Cables to the mixer and for measuring', count: 1, place: 'outside', pick: 'the sssnake SRR2010 to the mixer (€3.85) and Cordial EU 1 PC for measuring (€6.60)', link: 'https://www.thomann.fr/the_sssnake_cck1.htm', price: 10.45, sizes: [], other: [], unknown: [] },
]

/** What the parts with a known price cost, for one player. Screen, wheel, case, and everything without a price are not in it. */
export const cost = (place: Item['place'][]) => PARTS.filter((p) => place.includes(p.place) && p.price).reduce((sum, p) => sum + p.price! * (p.no === 19 ? 8 : 1), 0)

export function table(): string {
  const euro = (p: Item) => (p.price === null ? 'not known' : p.price === 0 ? 'comes with 9' : `€${p.price.toFixed(2)}${p.no === 19 ? ' each' : ''}`), out: string[] = []
  const groups: [string, Item['place'][]][] = [['In the box', ['in the box']], ['Partly in the box: these go through a wall or the top', ['through the wall']], ['Outside the first box', ['outside']], ['Later, instead of number 5', ['later']]]
  out.push('# Parts list of one player', '', 'Written by `write.ts` from `parts.ts`. Do not edit this file.', '', '**Nothing is bought. Every pick is a proposal, and the size of the screen is open.** All sizes in mm. Prices with VAT, without shipping, read on 24 December 2026. The numbers are the same in `out/placement.json` and in the drawings.', '',
    `Parts with a known price: **€${cost(['in the box', 'through the wall']).toFixed(2)}** in or through the box, €${cost(['outside']).toFixed(2)} outside. Not counted: the screen (€69.90 to €94.50), the wheel, the case, and every line that says "not known".`, '')
  for (const [title, places] of groups) {
    out.push(`## ${title}`, '', '| No. | Part | Count | Proposal | Price |', '|---|---|---|---|---|')
    for (const p of PARTS.filter((q) => places.includes(q.place))) out.push(`| ${p.no} | ${p.name} | ${p.count} | ${p.link ? `[${p.pick}](${p.link})` : p.pick}${p.note ? `. ${p.note}` : ''} | ${euro(p)} |`)
    out.push('')
  }
  out.push('## Sizes, and how sure they are', '', '**drawing**: the maker\'s drawing or 3D file. **shop**: a shop page or the maker\'s product page. **photo**: measured on a photo. **guess**: check with the real part.', '', '| No. | Part | Size | From |', '|---|---|---|---|')
  for (const p of PARTS) for (const [size, how] of p.sizes) out.push(`| ${p.no} | ${p.name} | ${size} | ${how === 'guess' ? '**guess**' : how} |`)
  out.push('', '## Still unknown', '')
  for (const p of PARTS) for (const u of p.unknown) out.push(`- **${p.no} ${p.name}:** ${u}.`)
  out.push('', '## Other choices', '')
  for (const p of PARTS) for (const o of p.other) out.push(`- **${p.no} ${p.name}:** ${o.replace(/\((https?:[^)]+)\)/, (_, l) => `([link](${l}))`)}.`)
  return out.join('\n') + '\n'
}
