// Invented names, the same ones each time. Every name is put together by chance: a real one would be a coincidence.

/** Numbers that look random and are the same on every computer. */
export const dice = (seed) => () => {
  seed = (seed + 0x6d2b79f5) | 0
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}
export const pick = (r, list) => list[Math.floor(r() * list.length)]

const FIRST = 'Velda Osmin Ruta Ilko Marnie Tovi Baske Nelis Orla Dries Halvar Kesia Jorun Pim Sorrel Anouk Tibor Wren Ezra Lotte Milo Saskia Runa Caspian Imke Odette Yann Petra Ludo Noor Bram Fenna Ivo Zelda Maren Otis Linnea Joost Thea Rufus'.split(' ')
const LAST = 'Korr Tarrow Vanhelm Okkerse Dunlow Marsk Ferrin Quill Abendrot Sollis Hexley Brandt Nakkov Oriel Pastorek Lumley Voss Kettering Ashgrove Zandt Morrow Elstrom Varga Whitlock Rook Tallis Pellegrin Dovrak Styles Harrowgate Nimmo Castellan Ostrow Birk'.split(' ')
const THINGS = 'Harbour Copper Velvet Concrete Paper Signal Lantern Mirror Granite Ferry Orchard Static Marble Tunnel Neon Cinder Amber Salt Voltage Parade Glass Cedar Meridian Gravel Pylon Ribbon Cobalt Thunder Garden Silver'.split(' ')
const GROUPS = 'Club Department Assembly Motors Society Transit Division Works Union Theory Service Ensemble Office Traffic Institute Committee'.split(' ')
const DOES = 'Hold Move Leave Carry Follow Lose Bend Turn Chase Keep Trace Break Lift Drift Burn Wake'.split(' ')
const HOW = 'Slow Late Low Heavy Quiet Loose Blind Warm Distant Endless Hollow Bright Second Last Broken Northern Electric Inner Crooked Golden'.split(' ')
const WHAT = 'Room Signal Hour Machine Corridor Weather Shadow Circuit Window Engine Body Motion Stairs River Floor Pressure Memory Light Station Pattern Rhythm Summer Border Fever Ground Tide Season Number Letter Current'.split(' ')

export const artist = (r) => r() < .62 ? `${pick(r, FIRST)} ${pick(r, LAST)}` : r() < .6 ? `${pick(r, THINGS)} ${pick(r, GROUPS)}` : `${pick(r, FIRST)} & ${pick(r, FIRST)}`
export function title(r) {
  switch (Math.floor(r() * 7)) {
    case 0: return `${pick(r, HOW)} ${pick(r, WHAT)}`
    case 1: return `${pick(r, DOES)} the ${pick(r, WHAT)}`
    case 2: return `${pick(r, THINGS)} ${pick(r, WHAT)}`
    case 3: return `${pick(r, DOES)} Me ${pick(r, ['Down', 'Out', 'Home', 'Back', 'Under', 'Over'])}`
    case 4: return `${pick(r, WHAT)} ${1 + Math.floor(r() * 40)}`
    case 5: return `${pick(r, WHAT)} of ${pick(r, THINGS)}`
    default: return `The ${pick(r, HOW)} ${pick(r, WHAT)}`
  }
}
export const MIXES = ['', '', '', 'Extended Mix', 'Extended Mix', 'Dub', 'Club Mix', 'Edit']
