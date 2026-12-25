// Asks the search and the lists of the prototype, for `catalogue/tests/prototype.rs`: the real screen must answer the same.
//
//   bun screen/test/search.js > screen/catalogue/tests/prototype.txt
//
// It runs the prototype's own code, with 300 of its songs. Two things are changed in it: the whole title counts, also the
// name of the mix (rule S1), and some names get an accent.
const core = `${import.meta.dir}/../../prototypes/deck-screen/core`
const change = (code, from, to) => { if (!code.includes(from)) throw Error(`the prototype has no more: ${from}`); return code.replace(from, to) }
let code = await Bun.file(`${core}/library.js`).text()
code = change(code, "'./structure.js'", JSON.stringify(`${core}/structure.js`))
code = change(code, 'title: plain(t.title).split', 'title: plain(t.full).split')
// Two songs with the same title have no fixed order in the prototype, so each title is there once.
code = change(code, 'export const tracks = make()', `
const once = new Set(), accents = { e: 'é', a: 'å', u: 'ü', o: 'Ö', c: 'ç' }
export const tracks = make().filter((t) => { const name = t.full.replace('The ', ''); return !once.has(name) && once.add(name) }).slice(0, 300).map((t, i) => {
  const mark = (s) => i % 7 ? s : s.replace(/[eauoc]/, (c) => accents[c])
  return { ...t, id: i, full: mark(t.full), artist: i % 3 ? t.artist : mark(t.artist) }
})`)
const file = `${import.meta.dir}/.search-${process.pid}.js`
await Bun.write(file, code)
const { tracks, find, nextLetters, letterOf, CRATES } = await import(file).finally(() => Bun.file(file).delete())

const TODAY = 20811, out = []
const say = (...parts) => out.push(parts.join('\t'))
for (const t of tracks) say('song', t.full, t.artist, t.bpm, t.key, TODAY - t.days, t.crates.join(';'))

const texts = ['a', 'S', 'm', 'w', '1', '12', '128', '126', '9', 'late', 'late l', 'L L', 'slow r', 'signal', 'of', 'of s', 'cl', 'club mix', 'mix club',
  'e', 'ex mi', 'dub', 'i', 'i i', 'm m m', 'marsk', 'VOSS', 'voss s', '128 v', 'r 12', 'yann', 'Motörs', 'cedar', 'copper ', 'the', 't', 'zz', 'club zz', 'station 1',
  'orla quill', 'quill orla', 'st s', 's st', 'neon edit', 'd', 'k', 'body b', '130', '13 1', 'low', 'ferry ferry', 'original']
for (const text of texts) {
  say('find', text, '', find({ text, sort: 'title' }).join(' '))
  for (const sort of ['title', 'artist', 'bpm', 'key', 'added']) { const ids = new Set(find({ text })); say('find', text, sort, find({ sort }).filter((id) => ids.has(id)).join(' ')) }
}
for (const text of ['', ...texts, 'sl', 'slow ', 'copper s', 'l', '13', 'mix ', 'm m ']) {
  // As the keys of the prototype's search: Space only while more than one song is left.
  const space = text && !text.endsWith(' ') && find({ text }).length > 1 && nextLetters(`${text} `).size
  say('next', text, [...nextLetters(text).keys()].sort().join(''), space ? 'space' : '')
}
for (const sort of ['title', 'artist', 'bpm', 'key', 'added']) {
  say('all', sort, find({ sort }).join(' '))
  say('letters', sort, tracks.map((t) => letterOf(t.id, sort)).join('|'))
}
const group = (get) => { const all = new Map(); for (const id of find({ sort: 'title' })) { const k = get(tracks[id]); all.set(k, [...all.get(k) ?? [], id]) } return all }
const names = (kind, all, order) => { for (const name of order) say('name', kind, name, (all.get(name) ?? []).join(' ')) }
// `localeCompare` leaves accents out, as rule L11 wants.
const artists = group((t) => t.artist); names('artist', artists, [...artists.keys()].sort((a, b) => a.localeCompare(b)))
const tempos = group((t) => String(Math.floor(t.bpm))); names('bpm', tempos, [...tempos.keys()].sort((a, b) => a - b))
const keys = group((t) => t.key); names('key', keys, Array.from({ length: 24 }, (_, i) => `${1 + (i >> 1)}${i % 2 ? 'B' : 'A'}`).filter((k) => keys.has(k)))
for (const name of CRATES) say('name', 'playlist', name, find({ crate: name, sort: 'title' }).join(' '))
for (const [id, bpm] of [[0, 126], [5, 124.3], [17, 128], [42, 131.7], [99, 140], [120, 60]]) say('matching', id, bpm, find({ near: { bpm, reach: .05 }, fits: tracks[id], sort: 'bpm' }).join(' '))
console.log(out.join('\n'))
