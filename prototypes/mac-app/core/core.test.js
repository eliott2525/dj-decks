// bun test prototypes/mac-app/core
import { expect, test } from 'bun:test'
import { copy, countAt, lines, mod, nearestOne, same, setOne, setOneFrom, shift } from './grid.js'
import { SAMPLE, keyOf, library, likelyKeys, search } from './library.js'
import { loudest } from './music.js'
import { app } from './store.js'
import { RATE, bands, changesIn, steady } from './ownfile.js'

const at = (name) => library[SAMPLE[name]]
test('2,000 tracks with different names, and 14 that need you', () => {
  expect(library.length).toBe(2000)
  expect(new Set(library.map((t) => t.name + t.artist)).size).toBe(2000)
  app.scene('list'); expect(app.todo.length).toBe(14)
  const hidden = library.filter((t) => !t.why && !app.isRight(t)).length
  expect(hidden).toBeGreaterThan(3); expect(hidden).toBeLessThan(18)
})
test('a first beat moves in the whole track, and undo brings it back', () => {
  app.scene('doubt'); const t = at('one')
  expect(app.isRight(t)).toBe(false)
  app.shiftOne(t.id, -1); expect(app.isRight(t)).toBe(true); expect(app.needs(t)).toBe(false)
  app.undo(); expect(app.isRight(t)).toBe(false); expect(app.needs(t)).toBe(true)
  app.setOne(t.id, t.changes[2].beat); expect(app.isRight(t)).toBe(true)
})
test('after a break with two extra beats only the end moves', () => {
  app.scene('doubt'); const t = at('turn'), drop = t.parts.find((p) => p.kind === 'drop').from
  expect(countAt(t.grid, drop)).toBe(3)
  app.setOne(t.id, drop); expect(app.isRight(t)).toBe(false); app.undo()
  app.setOne(t.id, drop, { fromHere: true }); expect(app.isRight(t)).toBe(true); expect(countAt(t.grid, 8)).toBe(1)
  // Pressing one bar later is still the same answer for the ear, and one bar earlier too.
  app.undo(); app.setOne(t.id, drop + 4, { fromHere: true }); expect(app.isRight(t)).toBe(true)
})
test('every track in doubt can be repaired with the tools that the designs have', () => {
  app.scene('doubt')
  for (const t of app.todo) {
    if (t.grid.ms) app.nudge(t.id, -t.grid.ms)
    if (t.grid.tempo !== 1) app.setTempo(t.id, 1)
    const last = t.truth.parts.at(-1), first = t.truth.parts[0]
    app.setOne(t.id, first.one + 8)
    if (t.truth.parts.length > 1) app.setOne(t.id, last.one, { fromHere: true })
    expect(app.isRight(t)).toBe(true)
  }
  expect(app.todo.length).toBe(0)
})
test('lines: one in four is red, and half tempo has half as many', () => {
  const g = { ms: 0, tempo: 1, parts: [{ from: 0, one: 1 }] }
  expect(lines(g, 0, 8, 120).map((l) => l.count)).toEqual([4, 1, 2, 3, 4, 1, 2, 3])
  expect(lines({ ...g, tempo: .5 }, 0, 8, 120).length).toBe(4)
  expect(lines({ ...g, tempo: 2 }, 0, 8, 120).length).toBe(16)
  expect(lines({ ...g, ms: 50 }, 0, 4, 120)[0].beat).toBeCloseTo(.1)
  expect(nearestOne(shift(g, 1), 9)).toBe(10); expect(same(g, setOne(g, 5), 400, 120)).toBe(true)
  expect(setOneFrom(copy(g), 0).parts.length).toBe(1)
})
test('the kick is where the picture is loudest', () => {
  const t = library[5], s = t.parts[2]
  expect(loudest(t, s.from + 8, s.from + 8.1)[0]).toBeGreaterThan(.6); expect(loudest(t, s.from + 8.9, s.from + 8.99)[0]).toBeLessThan(.45)
})
test('a wrong key takes one click: the true one is in the list', () => {
  const t = at('key'); app.scene('key')
  expect(keyOf(t)).toBe('8B'); expect(likelyKeys(keyOf(t))).toContain('8A'); app.setKey(t.id, '8A'); expect(keyOf(t)).toBe('8A'); app.undo(); expect(keyOf(t)).toBe('8B')
})
test('search finds the beginning of words, a key and a tempo', () => {
  expect(search(library, 'crook sta').some((t) => t.id === SAMPLE.one)).toBe(true); expect(search(library, 'zzz').length).toBe(0); expect(search(library, '8a').every((t) => keyOf(t) === '8A')).toBe(true)
})
test('the stick: write, full, pulled out, repaired, and on', () => {
  let now = 0; const real = performance.now; performance.now = () => now
  const pass = (ms) => { for (let i = 0; i < ms / 250; i++) app.tick(now += 250) }
  app.scene('list'); app.putIn('good'); pass(1500); expect(app.stick.state).toBe('ready')
  expect(app.write()).toBe(true); pass(5000); expect(app.stick.state).toBe('writing')
  app.pull(); expect(app.stick.state).toBe('pulled'); const n = app.stick.written; pass(1000); expect(app.stick.written).toBe(n)
  app.putIn(); pass(1200); expect(app.stick.state).toBe('repair'); pass(2500); expect(app.stick.state).toBe('writing'); expect(app.stick.written).toBeGreaterThan(n)
  pass(30000); expect(app.stick.state).toBe('done'); app.eject(); expect(app.stick.state).toBe('out')
  app.scene('full'); expect(app.tooMuch).toBeGreaterThan(1); expect(app.write()).toBe(false); app.choose({ all: false }); expect(app.tooMuch).toBe(0)
  performance.now = real
})
test('adding, analysing, and the queue', () => {
  app.scene('empty'); app.addFolder(); for (let i = 0; i < 100; i++) app.tick(0)
  expect(app.added).toBe(true); app.first([1999]); app.finishSome(1); expect(library[1999].state).toBe('ready')
  app.finishSome(2000); expect(app.work.running).toBe(false); expect(app.todo.length).toBe(14)
})
test('playlists: add, order, take out, delete, undo', () => {
  app.scene('playlist'); const p = app.playlists[0], n = p.ids.length
  expect(app.addTo(p.id, [1, 2, p.ids[0]])).toBe(2); expect(p.ids.length).toBe(n + 2)
  app.addTo(p.id, [2], 0); expect(p.ids[0]).toBe(2); app.takeFrom(p.id, [2]); expect(p.ids.includes(2)).toBe(false); app.undo(); expect(p.ids[0]).toBe(2)
  app.removeList(p.id); expect(app.playlists.length).toBe(4); app.undo(); expect(app.playlists[0]).toBe(p)
})
// Only short ticks at even distances, to test the arithmetic of the beat finder. This isn't music.
test('the simple beat finder: tempo and place of even ticks', () => {
  for (const [bpm, first] of [[126, .21], [133.5, .05], [140, .4]]) {
    const rate = 8000, sound = new Float32Array(rate * 200)
    for (let b = 0; ; b++) { const s = Math.round((first + b * 60 / bpm) * rate); if (s + 800 > sound.length) break; for (let i = 0; i < 800; i++) sound[s + i] += Math.sin(i * 2 * Math.PI * 60 / rate) * Math.exp(-i / 200) * (b > 200 ? 1 : .6) }
    const rows = bands(sound, rate), f = steady(rows), off = mod(f.first - first + 30 / bpm, 60 / bpm) - 30 / bpm
    expect(Math.abs(f.bpm - bpm)).toBeLessThan(.02); expect(Math.abs(off)).toBeLessThan(.012)
    expect(rows[0].length).toBe(200 * RATE); expect(changesIn(rows, f, 400).some((c) => Math.abs(c.beat - 201) <= 1)).toBe(true)
  }
})
// ---- Faults that an attacker found ----
const clock = (f) => { let now = 0; const real = performance.now; performance.now = () => now; try { f((ms) => { for (let i = 0; i < ms / 250; i++) app.tick(now += 250) }) } finally { performance.now = real } }
test('stick: another choice after a stop is really copied, and never counts what isn’t there', () => clock((pass) => {
  app.scene('write'); app.write(); pass(4000); app.stopWriting(); const had = new Set(app.stick.have.keys()); expect(had.size).toBeGreaterThan(100)
  app.choose({ all: false }); app.write(); const s = app.stick
  expect(s.written).toBe(s.ids.filter((id) => had.has(id)).length); expect(s.written).toBeLessThan(s.total)
  pass(60000); expect(s.state).toBe('done'); expect(s.ids.every((id) => s.have.has(id))).toBe(true); expect(s.unfinished).toBe(false)
}))
test('stick: taken out halfway is never called finished', () => clock((pass) => {
  app.scene('write'); app.write(); pass(3000); app.stopWriting(); app.eject(); expect(app.stick.state).toBe('out'); expect(app.stick.unfinished).toBe(true)
  app.scene('write'); app.write(); pass(60000); app.eject(); expect(app.stick.unfinished).toBe(false)
}))
test('stick: a repair during the writing is written too', () => clock((pass) => {
  app.scene('write'); app.write(); pass(18600); expect(app.stick.step).not.toBe('music'); expect(app.stick.state).toBe('writing')
  app.shiftOne(3, 1); pass(20000); expect(app.stick.state).toBe('done'); expect(app.stick.have.get(3)).toContain(JSON.stringify(library[3].grid))
}))
test('stick: pulled out during the repair, and during the last step, it still goes on', () => clock((pass) => {
  app.scene('pulled'); app.putIn(); pass(1200); expect(app.stick.state).toBe('repair'); app.pull(); expect(app.stick.state).toBe('pulled')
  app.putIn(); pass(60000); expect(app.stick.state).toBe('done')
  app.scene('write'); app.write(); while (app.stick.step === 'music') pass(250); app.pull(); expect(app.stick.state).toBe('pulled'); app.putIn(); pass(3600); expect(app.stick.state).toBe('writing'); pass(9000); expect(app.stick.state).toBe('done')
}))
test('a correction from the player: undo, and undo of the undo, with its question', () => {
  app.scene('back'); const t = library[1501]
  expect(app.isRight(t)).toBe(true); expect(app.needs(t)).toBe(false)
  app.undoBack(1); expect(app.isRight(t)).toBe(false); expect(app.needs(t)).toBe(true); app.undo(); expect(app.isRight(t)).toBe(true); expect(app.back[1].undone).toBe(false)
})
test('search: a slip is forgiven, and signs find nothing', () => {
  const hits = search(library, 'crooked statoin'); expect(hits.near).toBe(true); expect(hits.some((t) => t.id === SAMPLE.one)).toBe(true); expect(hits.length).toBeLessThan(20)
  for (const s of ['holow engine', 'hollow engin', 'hollow enginee', 'hollow emgine']) expect(search(library, s).some((t) => t.id === SAMPLE.hidden)).toBe(true)
  expect(search(library, '"\'').length).toBe(0); expect(search(library, 'zzzzzz').length).toBe(0); expect(search(library, '').length).toBe(2000); expect(search(library, 'late').near).toBe(undefined)
})
test('stick: put in again after it was taken out halfway, it goes on where it stopped', () => clock((pass) => {
  app.scene('write'); app.write(); pass(3000); app.stopWriting(); const n = app.stick.have.size; app.eject()
  app.putIn('good'); pass(1500); expect(app.stick.state).toBe('ready'); expect(app.stick.unfinished).toBe(true)
  app.write(); expect(app.stick.written).toBe(n); pass(60000); expect(app.stick.state).toBe('done')
  app.eject(); app.putIn('small'); pass(1500); expect(app.stick.have.size).toBe(0)
}))
test('stick: the chosen playlists come back with the stick', () => clock((pass) => {
  app.scene('write'); app.choose({ all: false }); for (const p of app.playlists) app.choose({ list: p.id, on: p.name === 'Rollers' })
  expect(app.toWrite.length).toBe(112); app.write(); pass(1500); app.stopWriting(); const n = app.stick.written; expect(n).toBeLessThan(112); app.eject()
  app.putIn('good'); pass(1500); expect(app.toWrite.length).toBe(112); app.write(); expect(app.stick.total).toBe(112); expect(app.stick.written).toBe(n)
}))
