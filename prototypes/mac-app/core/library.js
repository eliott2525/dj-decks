// 2,000 invented tracks, with what the analysis found and what is really true. The app never looks at `truth`:
// only the bar above the window does, to tell you if a repair was right.
import { MIXES, artist, dice, pick, title } from './names.js'
import { giveMusic } from './music.js'
import { copy, setTempo, shift } from './grid.js'

export const COUNT = 2000
const MINOR = ['A♭ minor', 'E♭ minor', 'B♭ minor', 'F minor', 'C minor', 'G minor', 'D minor', 'A minor', 'E minor', 'B minor', 'F♯ minor', 'D♭ minor']
const MAJOR = ['B major', 'F♯ major', 'D♭ major', 'A♭ major', 'E♭ major', 'B♭ major', 'F major', 'C major', 'G major', 'D major', 'A major', 'E major']
/** A key is a text as '8A'. The number goes round a circle of 12, A is minor and B is major. */
export const keyName = (k) => (k.endsWith('A') ? MINOR : MAJOR)[parseInt(k) - 1]
const turn = (k, steps) => `${(parseInt(k) - 1 + steps + 12) % 12 + 1}${k.at(-1)}`
/** The answer of the program first, then the keys that it mixes up with it most often. */
export const likelyKeys = (k) => [k, `${parseInt(k)}${k.endsWith('A') ? 'B' : 'A'}`, turn(k, 1), turn(k, -1)]
export const allKeys = Array.from({ length: 24 }, (_, i) => `${i % 12 + 1}${i < 12 ? 'A' : 'B'}`)
/** The same number, one step round the circle, or minor and major of one number. */
export const keysFit = (a, b) => { const d = Math.abs(parseInt(a) - parseInt(b)), steps = Math.min(d, 12 - d); return a.at(-1) === b.at(-1) ? steps <= 1 : steps === 0 }

// Why the program isn't sure. In the words of the app.
export const WHY = {
  one: 'Two beats fit equally well',
  pickup: 'It starts with a few beats before the first bar',
  turn: 'The first beat seems to move after the break',
  lines: 'The lines are beside the kick',
  tempo: 'It could also be twice as fast',
}
// These tracks are always the same, because the pages and the tests name them.
const NAMED = {
  17: { title: 'The Crooked Station', artist: 'Osmin Ferrin', why: 'one', off: 1 },
  42: { title: 'Late Light', artist: 'Copper Assembly', why: 'pickup', lead: 3, off: -3 },
  88: { title: 'Paper Motion', artist: 'Runa Varga', why: 'turn', extra: 2 },
  131: { title: 'Granite Hour', artist: 'Tunnel Works', why: 'lines', ms: 34 },
  212: { title: 'Fever 12', artist: 'Joost Marsk', why: 'tempo', bpm: 174, tempo: .5 },
  305: { title: 'Hollow Engine', artist: 'Wren Okkerse', off: 2 }, // the program is sure, and wrong
  412: { title: 'Slow Circuit', artist: 'Ruta & Milo', key: '8A', heard: '8B', keySure: false },
  // The rest of the tracks that need you
  530: { why: 'one', off: 2 }, 644: { why: 'one', off: 3 }, 791: { why: 'one', off: 1 }, 902: { why: 'one', off: 0 }, 1033: { why: 'pickup', lead: 1, off: -1 },
  1240: { why: 'pickup', lead: 2, off: -2 }, 1388: { why: 'turn', extra: 1 }, 1501: { why: 'one', off: 2 }, 1777: { why: 'lines', ms: -26 },
}
export const SAMPLE = { one: 17, pickup: 42, turn: 88, lines: 131, tempo: 212, hidden: 305, key: 412 }

function make() {
  const r = dice(20261224), artists = new Set(), seen = new Set(Object.values(NAMED).map((n) => n.title)), out = []
  while (artists.size < 420) artists.add(artist(r))
  const names = [...artists]
  while (out.length < COUNT) {
    const id = out.length, n = NAMED[id] ?? {}, t = title(r), who = names[Math.floor(r() ** 1.6 * names.length)], mix = pick(r, MIXES)
    const genre = pick(r, ['House', 'Tech house', 'Tech house', 'Techno', 'Techno', 'Deep house']), [low, high] = { House: [120, 127], 'Tech house': [124, 130], Techno: [130, 142], 'Deep house': [118, 124] }[genre]
    const key = n.key ?? `${1 + Math.floor(r() * 12)}${r() < .78 ? 'A' : 'B'}`, luck = r(), luck2 = r(), form = r() < .7 ? 'MP3' : 'AIFF'
    if (seen.has(t)) { if (out.length > 1200 && !n.title) { if (seen.has(t + who)) continue } else if (!n.title) continue }
    seen.add(t); seen.add(t + who)
    const track = {
      id, seed: id + 1, title: n.title ?? t, mix: n.title ? '' : mix, artist: n.artist ?? who, genre, lead: n.lead ?? 0, extra: n.extra ?? 0,
      bpm: n.bpm ?? Math.round(low + r() * (high - low)), days: Math.floor(r() ** 2.4 * 1400), form, folder: pick(r, ['Bought', 'Bought', 'Promos', 'Friends', 'Old laptop']),
      // About 4 in 10 keys aren't sure. Of those, half are wrong. Of the sure ones, 1 in 6 is wrong. (engine research, 604 pieces)
      key: { true: key, heard: key, sure: n.keySure ?? luck > .41, yours: null },
    }
    if (n.heard) track.key.heard = n.heard
    else if (!n.key && (track.key.sure ? luck2 < .17 : luck2 < .5)) track.key.heard = likelyKeys(key)[1 + Math.floor(luck2 * 997) % 3]
    giveMusic(track)
    track.name = track.mix ? `${track.title} (${track.mix})` : track.title
    track.seconds = track.beats * 60 / track.bpm + 1
    track.mb = track.seconds / 60 * (form === 'MP3' ? 2.4 : 10.1)
    const truth = { ms: 0, tempo: 1, parts: [{ from: 0, one: track.lead }] }
    if (track.extra) { const drop = track.parts.find((s) => s.kind === 'drop').from; truth.parts.push({ from: drop, one: drop }) }
    // What the program found. About 1 in 200 of the tracks that it is sure of has a wrong first beat.
    const off = n.off ?? (!NAMED[id] && luck2 > .9965 ? 1 + Math.floor(luck * 3) : 0)
    let found = shift(truth, off)
    if (n.why === 'turn') found.parts = [found.parts[0]]
    if (n.ms) found.ms = n.ms
    if (n.tempo) found = setTempo(found, n.tempo)
    track.truth = truth; track.found = found
    track.why = n.why ?? null
    out.push(track)
  }
  return out
}
export const library = make()
for (const t of library) reset(t)
/** Puts a track back to what the program found. */
export function reset(t) {
  t.grid = copy(t.found); t.key.yours = null
  t.state = 'wait'      // wait, work, ready
  t.checked = false     // you looked at the beat lines and said they are right, or repaired them
}

export const PLAYLISTS = [['Friday at the Cellar', 38], ['Warm-up', 64], ['Rollers', 112], ['Peak time', 96], ['Closing', 31]]
export function makePlaylists() {
  const r = dice(77), used = new Set()
  return PLAYLISTS.map(([name, n], i) => {
    const ids = i === 0 ? [SAMPLE.one, 305] : []
    while (ids.length < n) { const id = Math.floor(r() * COUNT); if (!ids.includes(id) && !library[id].why && !used.has(id)) { ids.push(id); used.add(id) } }
    // The problem track stands in the middle of the evening, not on top.
    if (i === 0) { ids.splice(0, 2); ids.splice(6, 0, SAMPLE.one); ids.splice(14, 0, 305) }
    return { id: `p${i + 1}`, name, ids }
  })
}
const plain = (s) => s.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/[^a-z0-9]+/g, ' ').trim()
/** Is this word at most one slip away: a letter too many, too few, another one, or two that changed places? Only the beginning of `whole` counts. */
function close(typed, whole) {
  if (typed.length < 4) return whole.startsWith(typed)
  for (const n of [typed.length, typed.length - 1, typed.length + 1]) {
    const w = whole.slice(0, n)
    if (w.length !== n) continue
    let i = 0; while (i < Math.min(typed.length, n) && typed[i] === w[i]) i++
    const a = typed.slice(i), b = w.slice(i)
    if (a.slice(1) === b.slice(1) || a.slice(1) === b || a === b.slice(1) || (a[0] === b[1] && a[1] === b[0] && a.slice(2) === b.slice(2))) return true
  }
  return false
}
/**
 * Tracks where each typed word begins a word of the title, the artist or the genre, or is the key or the tempo.
 * When there are none, tracks with one slip in each word: then the list has `near` set to true, and the design says so.
 */
export function search(list, text) {
  const want = plain(text).split(' ').filter(Boolean)
  if (!want.length) return text.trim() ? [] : list
  const find = (fits) => list.filter((t) => { t.words ??= plain(`${t.name} ${t.artist} ${t.genre}`).split(' '); const k = keyOf(t).toLowerCase(); return want.every((w) => k === w || String(bpmOf(t)) === w || t.words.some((x) => fits(w, x))) })
  const hits = find((w, x) => x.startsWith(w))
  return hits.length ? hits : Object.assign(find(close), { near: true })
}
export const keyOf = (t) => t.key.yours ?? t.key.heard
export const keySure = (t) => t.key.yours !== null || t.key.sure
export const bpmOf = (t) => Math.round(t.bpm * t.grid.tempo * 10) / 10
export const time = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`
