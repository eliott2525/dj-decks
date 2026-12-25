// 5,000 invented tracks, the same ones each time. Every name is put together by chance: a real one would be a coincidence.
import { structure } from './structure.js'

export const COUNT = 5000

/** Numbers that look random and are the same on every computer. */
export const dice = (seed) => () => {
  seed = (seed + 0x6d2b79f5) | 0
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}
const pick = (r, list) => list[Math.floor(r() * list.length)]

const FIRST = 'Velda Osmin Ruta Ilko Marnie Tovi Baske Nelis Orla Dries Halvar Kesia Jorun Pim Sorrel Anouk Tibor Wren Ezra Lotte Milo Saskia Runa Caspian Imke Odette Yann Petra Ludo Noor Bram Fenna Ivo Zelda Maren Otis Linnea Joost Thea Rufus'.split(' ')
const LAST = 'Korr Tarrow Vanhelm Okkerse Dunlow Marsk Ferrin Quill Abendrot Sollis Hexley Brandt Nakkov Oriel Pastorek Lumley Voss Kettering Ashgrove Zandt Morrow Elstrom Varga Whitlock Rook Tallis Pellegrin Dovrak Styles Harrowgate Nimmo Castellan Ostrow Birk'.split(' ')
const THINGS = 'Harbour Copper Velvet Concrete Paper Signal Lantern Mirror Granite Ferry Orchard Static Marble Tunnel Neon Cinder Amber Salt Voltage Parade Glass Cedar Meridian Gravel Pylon Ribbon Cobalt Thunder Garden Silver'.split(' ')
const GROUPS = 'Club Department Assembly Motors Society Transit Division Works Union Theory Service Ensemble Office Traffic Institute Committee'.split(' ')
const DOES = 'Hold Move Leave Carry Follow Lose Bend Turn Chase Keep Trace Break Lift Drift Burn Wake'.split(' ')
const HOW = 'Slow Late Low Heavy Quiet Loose Blind Warm Distant Endless Hollow Bright Second Last Broken Northern Electric Inner Crooked Golden'.split(' ')
const WHAT = 'Room Signal Hour Machine Corridor Weather Shadow Circuit Window Engine Body Motion Stairs River Floor Pressure Memory Light Station Pattern Rhythm Summer Border Fever Ground Tide Season Number Letter Current'.split(' ')
const MIXES = ['Original Mix', 'Original Mix', 'Original Mix', 'Extended Mix', 'Extended Mix', 'Dub', 'Club Mix', 'Edit']
const LABELS = 'Nightshift,Low Ceiling,Platform Nine,Fold,Subgrid,Oxbow,Quay,Lacquer,Third Rail,Plain Sound'.split(',')
export const CRATES = ['New this week', 'Warm-up', 'Rollers', 'Peak time', 'Closing', 'Dubs and tools', 'Vinyl rips']
const NAMES = ['A♭m', 'E♭m', 'B♭m', 'Fm', 'Cm', 'Gm', 'Dm', 'Am', 'Em', 'Bm', 'F♯m', 'D♭m']
const MAJOR = ['B', 'F♯', 'D♭', 'A♭', 'E♭', 'B♭', 'F', 'C', 'G', 'D', 'A', 'E']
// The lowest note of each key, in half steps above C: 1A is A flat minor, and each step up the wheel is 7 half steps.
const ROOT_A = 8, ROOT_B = 11

function title(r) {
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

const NAMED = [17, 42, 88, 131]
function make() {
  const r = dice(20261223), artists = new Set()
  while (artists.size < 620) artists.add(r() < .62 ? `${pick(r, FIRST)} ${pick(r, LAST)}` : r() < .6 ? `${pick(r, THINGS)} ${pick(r, GROUPS)}` : `${pick(r, FIRST)} & ${pick(r, FIRST)}`)
  const names = [...artists], seen = new Set(), tracks = []
  while (tracks.length < COUNT) {
    const artist = names[Math.floor(r() ** 1.6 * names.length)], name = title(r), mix = pick(r, MIXES)
    if (seen.has(name + artist)) continue
    // The tasks on the page name some tracks: nothing else may have their name.
    if (NAMED.some((i) => tracks[i] && tracks[i].title.replace('The ', '') === name.replace('The ', ''))) continue
    seen.add(name + artist)
    const id = tracks.length
    const genre = pick(r, ['House', 'House', 'Tech house', 'Tech house', 'Tech house', 'Techno', 'Techno', 'Deep house'])
    const [low, high] = { House: [120, 127], 'Tech house': [124, 130], Techno: [130, 142], 'Deep house': [118, 124] }[genre]
    const bpm = Math.round(low + r() * (high - low)) + (r() < .08 ? .5 : 0)
    const number = 1 + Math.floor(r() * 12), minor = r() < .78
    const days = Math.floor(r() ** 2.2 * 1500)
    const crates = CRATES.slice(1).filter((c) => r() < { 'Warm-up': bpm < 124 ? .16 : .02, Rollers: .07, 'Peak time': bpm > 126 ? .12 : .02, Closing: .03, 'Dubs and tools': mix === 'Dub' ? .5 : .02, 'Vinyl rips': .03 }[c])
    if (days < 8) crates.unshift('New this week')
    // What the analysis says about the first beat of the bar. Most are right. Some say themselves that they aren't sure,
    // and a few are wrong without knowing it.
    const luck = r(), grid = luck < .05 ? 'unsure' : 'sure', off = luck < .025 || luck > .985 ? 1 + Math.floor(r() * 3) : 0
    tracks.push({
      id, title: name, mix, artist, label: pick(r, LABELS), genre, bpm, days, crates, grid,
      key: `${number}${minor ? 'A' : 'B'}`, note: (minor ? NAMES : MAJOR)[number - 1], number, minor,
      root: ((minor ? ROOT_A : ROOT_B) + 7 * (number - 1)) % 12, first: .04 + r() * .12, off,
      full: mix === 'Original Mix' ? name : `${name} (${mix})`,
    })
  }
  for (const t of tracks) { t.bars = structure(t).reduce((n, s) => n + s.bars, 0); t.seconds = t.first + t.bars * 240 / t.bpm + 1.2 }
  // The two tracks that each prototype starts with, and the ones that the tasks on the page name.
  Object.assign(tracks[17], { grid: 'sure', off: 0 }); Object.assign(tracks[42], { grid: 'sure', off: 0 })
  Object.assign(tracks[88], { grid: 'sure', off: 2 }); Object.assign(tracks[131], { grid: 'unsure', off: 1 })
  return tracks
}

export const tracks = make()

const plain = (s) => s.toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/[^a-z0-9]+/g, ' ').trim()
// Without the name of the mix: C, L would find every “Club Mix”.
// The tempo is a word too: 128 finds the tracks of 128 BPM.
const words = tracks.map((t) => ({ title: plain(t.title).split(' '), artist: plain(t.artist).split(' '), bpm: [String(Math.floor(t.bpm))] }))
const sortKey = tracks.map((t) => ({ title: plain(t.full).replace(/^the /, ''), artist: plain(t.artist) }))

/** Does this key go well with that one? The same number, one step round the wheel, or minor and major of one number. */
export function fitsKey(a, b) {
  const steps = Math.min((a.number - b.number + 12) % 12, (b.number - a.number + 12) % 12)
  return a.minor === b.minor ? steps <= 1 : steps === 0
}
/** What a DJ can mix into `now` ({ track, bpm }): a key that goes well, and at most 5% of tempo. */
export const goesWith = (t, now) => t.id !== now.track.id && fitsKey(t, now.track) && Math.abs(stretchTo(t, now.bpm)) <= .05
/** The same list, with the tracks that go with `now` on top. `fits` says how many they are. */
export function fitsFirst(ids, now) {
  const good = ids.filter((id) => goesWith(tracks[id], now)), rest = ids.filter((id) => !goesWith(tracks[id], now))
  return Object.assign([...good, ...rest], { fits: good.length })
}
/** How much the tempo of `t` must change to reach `bpm`: 0.02 is 2% faster. */
export const stretchTo = (t, bpm) => bpm / t.bpm - 1

const order = {
  artist: (a, b) => sortKey[a].artist < sortKey[b].artist ? -1 : sortKey[a].artist > sortKey[b].artist ? 1 : sortKey[a].title < sortKey[b].title ? -1 : 1,
  title: (a, b) => sortKey[a].title < sortKey[b].title ? -1 : 1,
  bpm: (a, b) => tracks[a].bpm - tracks[b].bpm || order.artist(a, b),
  added: (a, b) => tracks[a].days - tracks[b].days || a - b,
  key: (a, b) => tracks[a].number - tracks[b].number || Number(tracks[b].minor) - Number(tracks[a].minor) || order.artist(a, b),
}
const sorted = Object.fromEntries(Object.keys(order).map((k) => [k, tracks.map((t) => t.id).sort(order[k])]))

/** Does each asked word begin another word of this track? The longest is placed first, so a short one never takes its word. */
function holds(id, asked, where = [...words[id].title, ...words[id].artist, ...words[id].bpm]) {
  const free = [...where]
  return asked.every((q) => { const i = free.findIndex((w) => w.startsWith(q)); if (i >= 0) free[i] = ''; return i >= 0 })
}
const longest = (list) => [...list].sort((a, b) => b.length - a.length)

/**
 * Finds tracks. Each word of `text` must begin another word of the title, the artist or the BPM, in any order.
 * `crate`, `genre`: only those. `near`: { bpm, reach }, only tracks that get there with at most `reach` of tempo.
 * `fits`: a track, only keys that go well with it. `sort`: artist, title, bpm, added or key.
 * Gives back the ids, in order: first the titles that begin with the text, then those that hold it, then the artists.
 */
export function find({ text = '', crate, genre, near, fits, sort = 'artist' } = {}) {
  const asked = plain(text).split(' ').filter(Boolean), placed = longest(asked)
  const list = sorted[sort].filter((id) => {
    const t = tracks[id]
    return (!crate || t.crates.includes(crate)) && (!genre || t.genre === genre)
      && (!near || Math.abs(stretchTo(t, near.bpm)) <= near.reach) && (!fits || t.id !== fits.id && fitsKey(t, fits))
      && holds(id, placed)
  })
  if (!asked.length) return list
  const whole = asked.join(' '), rank = (id) => sortKey[id].title.startsWith(whole) ? 0 : holds(id, placed, words[id].title) ? 1 : sortKey[id].artist.startsWith(whole) ? 2 : 3
  return list.map((id) => [rank(id), id]).sort((a, b) => a[0] - b[0]).map(([, id]) => id)
}

/** Which letters can come after `text` and still find something, with how many tracks each leaves. ' ' begins a new word. */
export function nextLetters(text, filters = {}) {
  const asked = plain(text).split(' ').filter(Boolean), open = text === '' || text.endsWith(' ')
  const last = open ? '' : asked.pop() ?? '', counts = new Map()
  for (const id of find({ ...filters, text: [...asked, last].join(' ') })) {
    const here = new Set()
    for (const w of [...words[id].title, ...words[id].artist, ...words[id].bpm]) if (w.startsWith(last) && w.length > last.length) here.add(w[last.length])
    if (asked.length) for (const c of here) if (!holds(id, longest([...asked, last + c]))) here.delete(c)
    for (const c of here) counts.set(c, (counts.get(c) ?? 0) + 1)
  }
  return counts
}

/** The first letter that a list in this order shows for a track, for a big letter while the list runs. */
export function letterOf(id, sort = 'artist') {
  if (sort === 'bpm') return String(Math.floor(tracks[id].bpm))
  if (sort === 'key') return tracks[id].key
  if (sort === 'added') { const d = tracks[id].days; return d < 8 ? 'This week' : d < 31 ? 'This month' : d < 366 ? 'This year' : 'Older' }
  const c = sortKey[id][sort][0]; return /[a-z]/.test(c) ? c.toUpperCase() : '0-9'
}

/** The track as a small drawing for a list: `n` heights from 0 to 1 for low and high notes. It comes from the same plan as the music. */
export function shape(t, n = 48) {
  const plan = structure(t), r = dice(t.id * 31 + 5), out = []
  let s = 0, end = plan[0].bars
  for (let i = 0; i < n; i++) {
    const bar = (i + .5) / n * t.bars
    while (bar > end && s < plan.length - 1) end += plan[++s].bars
    const p = plan[s], w = .92 + r() * .16
    out.push({ low: ((p.kick ? .72 : .1) + (p.bass ? .2 : 0)) * w, high: ((p.hat ? .22 : .06) + (p.stab ? .16 : 0) + (p.pad ? .16 : 0) + (p.lead ? .1 : 0)) * w })
  }
  return out
}
