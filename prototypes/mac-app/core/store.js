// Everything the app knows and does. The three designs share it, and each draws it in its own way.
// Listen with app.on((what) => ...). `what` says what changed: 'tracks', 'grid', 'key', 'lists', 'stick', 'work', 'scan', 'play', 'undo' or 'scene'.
import { SAMPLE, keyOf, library, makePlaylists, reset } from './library.js'
import { copy, nudge, same, setOne, setOneFrom, setTempo, shift } from './grid.js'

/** The analysis takes about 7 seconds for a track on a recent Mac. Calculated from published numbers, not measured. */
export const SECONDS_EACH = 7
/** In the prototype, the time of the analysis runs faster. */
export const FASTER = 90
const heard = new Set(), byId = new Map(library.map((t) => [t.id, t]))
let undos = [], quiet = false

export const app = {
  library, playlists: [], own: null,
  scan: null,        // { folder, files, done, copies, broken }
  work: { running: false, paused: false, done: 0, total: 0, queue: [] },
  stick: { state: 'none' },
  back: [],          // what you repaired on the player: [{ id, what, undone }]
  imported: null,    // { playlists, found, missing }
  playing: { id: null, on: false },

  on(f) { heard.add(f); return () => heard.delete(f) },
  tell(what, more) { if (!quiet) for (const f of heard) f(what, more) },
  track: (id) => byId.get(id),
  /** All tracks that are in the app. */
  get tracks() { return app.added ? (app.own ? [app.own, ...app.list] : app.list) : app.own ? [app.own] : [] },
  added: false, list: [],

  // What needs you. Only beats: a key that isn't sure shows a ? in the list, and never asks for your time.
  needs: (t) => t.state === 'ready' && t.why !== null && !t.checked,
  get todo() { return app.tracks.filter(app.needs) },

  // ---- Undo: each step knows how to go back ----
  did(label, back, more = {}) { undos.push({ label, back, ...more }); app.tell('undo') },
  get canUndo() { return undos.at(-1)?.label ?? null },
  undo() { const u = undos.pop(); if (!u) return null; u.back(); app.tell('undo'); return u },

  // ---- Beat lines ----
  setGrid(id, grid, label) {
    const t = byId.get(id), old = copy(t.grid), was = t.checked
    t.grid = grid; t.checked = true
    app.did(label, () => { t.grid = old; t.checked = was; app.tell('grid', { id }) }, { id })
    app.tell('grid', { id })
  },
  shiftOne(id, beats) { app.setGrid(id, shift(byId.get(id).grid, beats), 'First beat moved') },
  setOne(id, beat, { fromHere = false } = {}) { const g = byId.get(id).grid; app.setGrid(id, fromHere ? setOneFrom(g, beat) : setOne(g, beat), fromHere ? 'First beat set from here on' : 'First beat set') },
  nudge(id, ms) { app.setGrid(id, nudge(byId.get(id).grid, ms), 'Lines moved') },
  setTempo(id, tempo) { app.setGrid(id, setTempo(byId.get(id).grid, tempo), 'Tempo changed') },
  /** You looked, and the lines are right as they are. */
  confirm(id) { app.setGrid(id, copy(byId.get(id).grid), 'Marked as right') },
  /** Several tracks at once count as one step for undo. */
  many(label, ids, change) {
    const before = ids.map((id) => [byId.get(id), copy(byId.get(id).grid), byId.get(id).checked])
    for (const [t] of before) { t.grid = change(t); t.checked = true }
    app.did(label, () => { for (const [t, g, c] of before) { t.grid = g; t.checked = c } app.tell('grid', { ids }) }, { ids })
    app.tell('grid', { ids })
  },
  /** Only for the bar above the window: is it really right? The real app can't know this. */
  isRight: (t) => !t.truth || same(t.grid, t.truth, t.beats, t.bpm),

  // ---- Key ----
  setKey(id, key) {
    const t = byId.get(id), old = t.key.yours
    t.key.yours = key
    app.did('Key changed', () => { t.key.yours = old; app.tell('key', { id }) }, { id }); app.tell('key', { id })
  },

  // ---- Playlists ----
  playlist: (id) => app.playlists.find((p) => p.id === id),
  newList(name, ids = []) {
    const p = { id: `n${Date.now()}${Math.round(Math.random() * 1e4)}`, name: name || 'New playlist', ids: [...ids] }
    app.playlists.push(p); app.did('Playlist made', () => { app.playlists = app.playlists.filter((x) => x !== p); app.stick.chosen?.delete(p.id); app.tell('lists') }); app.tell('lists', { id: p.id })
    return p
  },
  changeList(id, label, change) {
    const p = app.playlist(id), old = { name: p.name, ids: [...p.ids] }
    change(p); app.did(label, () => { Object.assign(p, old); app.tell('lists', { id }) }); app.tell('lists', { id })
  },
  rename: (id, name) => app.changeList(id, 'Playlist renamed', (p) => { p.name = name.trim() || p.name }),
  /** Adds tracks, before position `at` or at the end. A track that is already in it moves. Gives the number of new ones. */
  addTo(id, ids, at = null) {
    let fresh = 0
    app.changeList(id, 'Added to playlist', (p) => {
      fresh = ids.filter((x) => !p.ids.includes(x)).length
      if (at === null) { p.ids.push(...ids.filter((x) => !p.ids.includes(x))); return }
      const before = p.ids.slice(0, at).filter((x) => !ids.includes(x)), after = p.ids.slice(at).filter((x) => !ids.includes(x))
      p.ids = [...before, ...ids, ...after]
    })
    return fresh
  },
  takeFrom: (id, ids) => app.changeList(id, 'Taken out of playlist', (p) => { p.ids = p.ids.filter((x) => !ids.includes(x)) }),
  removeList(id) {
    const at = app.playlists.findIndex((p) => p.id === id), [p] = app.playlists.splice(at, 1)
    app.did('Playlist deleted', () => { app.playlists.splice(at, 0, p); app.tell('lists') }); app.tell('lists')
  },

  // ---- Adding music. In the prototype each folder is the same invented one ----
  addFolder(folder = 'Music/DJ') {
    if (app.added || app.scan) return false
    app.scan = { folder, files: 0, done: false, copies: 0, broken: [] }; app.tell('scan')
    return true
  },
  importRekordbox() {
    if (app.imported) return
    const lists = makePlaylists().map((p) => ({ ...p, id: `r${p.id}` }))
    app.imported = { playlists: lists.length, found: lists.reduce((n, p) => n + p.ids.length, 0), missing: 6 }
    const names = new Set(app.playlists.map((p) => p.name))
    app.playlists.push(...lists.filter((p) => !names.has(p.name))); app.tell('lists')
  },
  finishScan() {
    if (app.scan) Object.assign(app.scan, { files: 2014, done: true, copies: 12, broken: ['Untitled 4.mp3', 'bounce_final2.aif'] })
    app.added = true; app.list = library; app.work = { running: true, paused: false, done: 0, total: library.length, queue: library.map((t) => t.id) }
    // The newest tracks first: those are the ones you want to play.
    app.work.queue.sort((a, b) => byId.get(a).days - byId.get(b).days); app.tell('scan'); app.tell('tracks'); app.tell('work')
  },
  /** These tracks are analysed before all others. */
  first(ids) { const s = new Set(ids); app.work.queue = [...app.work.queue.filter((i) => s.has(i)), ...app.work.queue.filter((i) => !s.has(i))]; app.tell('work') },
  pause(on = !app.work.paused) { app.work.paused = on; app.tell('work') },
  get secondsLeft() { return app.work.queue.length * SECONDS_EACH },
  finishSome(n) {
    const w = app.work, ids = w.queue.splice(0, n)
    for (const id of ids) byId.get(id).state = 'ready'
    for (const id of w.queue.slice(0, 2)) byId.get(id).state = 'work'
    w.done += ids.length
    if (!w.queue.length) w.running = false
    app.tell('work', { ids })
  },

  // ---- The stick ----
  // state: none, check, repair, ready, writing, done, pulled, out
  // `have` remembers which tracks are really on the stick, and with which answers. `written` of `total` counts the chosen ones.
  // `unfinished` is true when something was begun and not completed: then never say that the stick is ready for the player.
  /** kind: 'good' (64 GB), 'small' (32 GB: too small for everything), 'player' (comes back with 3 repairs), 'hurt' (was pulled out while something wrote) */
  putIn(kind = 'good') {
    const old = app.stick, again = old.state === 'pulled'
    if (!['none', 'pulled', 'out'].includes(old.state)) return
    app.stick = again ? { ...old, state: 'check', hurt: true } : { state: 'check', name: kind === 'small' ? 'OLD 32' : 'DECKS', size: kind === 'small' ? 32 : 64, other: kind === 'small' ? 3.1 : 6.4, chosen: new Set(app.playlists.map((p) => p.id)), all: true, written: 0, have: new Map(), unfinished: false, hurt: kind === 'hurt', onIt: kind === 'player' }
    // The same stick again: what was copied before is still on it.
    const known = !again && app.known?.kind === kind ? app.known : null
    if (known) Object.assign(app.stick, { have: known.have, unfinished: known.unfinished, written: known.written, total: known.total, onIt: known.onIt, all: known.all, chosen: new Set([...known.chosen].filter(app.playlist)) })
    app.stick.kind = kind; app.stick.since = performance.now(); app.tell('stick')
  },
  /** What goes on the stick: everything, or the chosen playlists. */
  choose({ all, list, on }) { const s = app.stick; if (all !== undefined) s.all = all; if (list) { s.all = false; on ? s.chosen.add(list) : s.chosen.delete(list) } app.tell('stick') },
  get toWrite() {
    const s = app.stick
    if (!s.chosen) return []
    const ids = s.all ? app.tracks.map((t) => t.id) : [...new Set(app.playlists.filter((p) => s.chosen.has(p.id)).flatMap((p) => p.ids))]
    return ids.filter((id) => byId.get(id)?.state === 'ready' && !byId.get(id).mine)
  },
  gb: (ids) => ids.reduce((n, id) => n + byId.get(id).mb + .25, 0) / 1000,
  get room() { return app.stick.size * .93 - app.stick.other },
  get tooMuch() { return Math.max(0, app.gb(app.toWrite) - app.room) },
  write() {
    const s = app.stick
    if (s.state !== 'ready' || app.tooMuch > 0 || !app.toWrite.length) return false
    s.ids = app.toWrite; s.total = s.ids.length; s.state = 'writing'; s.unfinished = true; onward(s); app.tell('stick')
    return true
  },
  stopWriting() { const s = app.stick; if (s.state === 'writing') { s.state = 'ready'; app.tell('stick') } },
  /** Pulls the stick out. While it writes or repairs a half written stick, that is an accident. */
  pull() {
    const s = app.stick
    if (['none', 'out', 'pulled'].includes(s.state)) return
    app.known = s
    const job = s.unfinished && s.ids && s.state !== 'ready'
    app.stick = job ? { ...s, state: 'pulled' } : s.state === 'done' || s.state === 'ready' ? { state: 'out', gone: true, unfinished: s.unfinished, name: s.name, written: s.written, total: s.total } : { state: 'none' }
    app.tell('stick')
  },
  /** Makes it safe. After this the state is `out`, with `unfinished` when the writing was stopped halfway. `gone`: it is no longer in the port. */
  eject() { const s = app.stick; if (['ready', 'done'].includes(s.state)) { app.known = s; app.stick = { state: 'out', gone: false, unfinished: s.unfinished, name: s.name, written: s.written, total: s.total }; app.tell('stick') } },
  forgetStick() { app.stick = { state: 'none' }; app.tell('stick') },
  /** Takes one correction of the player back. Undo brings it in again. */
  undoBack(i) {
    const b = app.back[i], t = byId.get(b.id), now = { grid: copy(t.grid), key: t.key.yours, checked: t.checked }
    if (b.undone) return
    const tell = () => { app.tell(b.grid ? 'grid' : 'key', { id: b.id }); app.tell('stick') }
    b.undone = true; if (b.grid) { t.grid = copy(b.grid); t.checked = b.checked } else t.key.yours = b.key
    app.did('Correction from the player taken back', () => { b.undone = false; t.grid = now.grid; t.key.yours = now.key; t.checked = now.checked; tell() }, { id: b.id }); tell()
  },

  tick(now) {
    const s = app.stick
    if (app.scan && !app.scan.done) { app.scan.files = Math.min(2014, app.scan.files + 23); if (app.scan.files >= 2014) app.finishScan(); else app.tell('scan') }
    else if (app.work.running && !app.work.paused) app.finishSome(Math.max(1, Math.round(.25 * FASTER / SECONDS_EACH)))
    const gone = now - (s.since ?? 0)
    if (s.state === 'check' && gone > 900) {
      s.since = now
      if (s.hurt) s.state = 'repair'
      else { s.state = 'ready'; if (s.kind === 'player') fromPlayer() }
      app.tell('stick')
    } else if (s.state === 'repair' && gone > 2200) {
      s.hurt = false; s.repaired = true; s.since = now
      // After an accident it goes on by itself, where it stopped.
      if (s.unfinished && s.ids) { s.state = 'writing'; onward(s) } else s.state = 'ready'
      app.tell('stick')
    } else if (s.state === 'writing') {
      if (s.step === 'music') { copyTo(s, Math.max(1, Math.round(s.total / 70))); if (!s.queue.length) { s.step = 'library'; s.since = now } }
      else if (s.step === 'library' && gone > 900) { for (const id of s.ids) s.have.set(id, answers(id)); s.step = 'read'; s.since = now }
      else if (s.step === 'read' && gone > 1600) {
        // Something was repaired while it was writing: then the answers are written once more.
        if (s.ids.some((id) => s.have.get(id) !== answers(id))) { s.step = 'library'; s.since = now }
        else { s.state = 'done'; s.onIt = true; s.unfinished = false }
      }
      app.tell('stick')
    }
  },
  /** Stops all moving things. For pictures and tests. */
  still: false,

  // ---- Moments that you can choose above the window ----
  scene(name) {
    quiet = true // nobody hears of the steps in between
    stop(); for (const t of library) reset(t)
    if (app.own) { byId.delete(app.own.id); app.own = null }
    app.playing = { id: null, on: false }
    undos = []; app.playlists = []; app.scan = null; app.imported = null; app.back = []; app.stick = { state: 'none' }; app.known = null; app.added = false; app.list = []
    app.work = { running: false, paused: false, done: 0, total: 0, queue: [] }
    if (name === 'adding') { app.addFolder(); app.scan.files = 1180 }
    else if (name !== 'empty') {
      app.added = true; app.list = library; app.playlists = makePlaylists()
      if (name === 'analysing') { app.playlists = []; app.finishScan(); app.finishSome(640) }
      else for (const t of library) t.state = 'ready'
    }
    if (name === 'write' || name === 'pulled') { app.putIn('good'); app.stick.state = 'ready'; if (name === 'pulled') { app.write(); copyTo(app.stick, 612); app.stick.state = 'pulled' } }
    if (name === 'full') { app.putIn('small'); app.stick.state = 'ready' }
    if (name === 'back') { app.putIn('player'); app.stick.state = 'ready'; fromPlayer() }
    app.now = name; quiet = false
    app.tell('scene', { name })
  },
}
/** What the app says about a track. When this changes, the stick has an old answer. */
const answers = (id) => { const t = byId.get(id); return t ? `${keyOf(t)} ${JSON.stringify(t.grid)}` : '' }
/** Begins or goes on: only the tracks that aren't on the stick yet are copied. */
function onward(s) {
  s.queue = s.ids.filter((id) => !s.have.has(id)); s.written = s.total - s.queue.length
  s.step = s.queue.length ? 'music' : 'library'; s.since = performance.now()
}
function copyTo(s, n) { for (const id of s.queue.splice(0, n)) s.have.set(id, answers(id)); s.written = s.total - s.queue.length }
// Three repairs that you made on the player come home with the stick.
function fromPlayer() {
  if (app.back.length) return
  const a = byId.get(SAMPLE.hidden), b = byId.get(SAMPLE.key), c = byId.get(1501)
  app.back = [{ id: a.id, what: 'First beat', grid: copy(a.grid), checked: a.checked }, { id: c.id, what: 'First beat', grid: copy(c.grid), checked: c.checked }, { id: b.id, what: 'Key', key: b.key.yours }]
  a.grid = copy(a.truth); a.checked = true; c.grid = copy(c.truth); c.checked = true; b.key.yours = b.key.true
  app.tell('grid', {}); app.tell('key', {})
}

// ---- Playing. Invented tracks have no sound: only the place moves. Your own file does sound. ----
let source = null
export const play = {
  get id() { return app.playing.id },
  get on() { return app.playing.on },
  /** Plays a track from a beat. loop: [from, to] in beats, and it goes round until something else happens. */
  start(id, beat = 0, { loop = null } = {}) {
    const t = byId.get(id)
    stop()
    app.playing = { id, on: true, beat, since: performance.now(), loop }
    if (t.mine) source = t.mine.play(beat, loop)
    app.tell('play')
  },
  stop() { stop(); app.tell('play') },
  toggle(id, beat, more) { if (app.playing.on && app.playing.id === id) play.stop(); else play.start(id, beat ?? (app.playing.id === id ? app.playing.beat : 0), more) },
  /** The place now, in beats. */
  at() {
    const p = app.playing, t = byId.get(p.id), b = place()
    if (p.on && !p.loop && b >= t.beats) play.stop()
    return b
  },
}
function place() {
  const p = app.playing, t = byId.get(p.id)
  if (!t) return 0
  if (!p.on) return p.beat
  let b = p.beat + (source ? source.gone() : (performance.now() - p.since) / 1000) * t.bpm / 60
  if (p.loop) { const [a, z] = p.loop; if (b >= z) b = a + (b - a) % (z - a) }
  return Math.max(0, Math.min(t.beats, b))
}
function stop() {
  app.playing.beat = place()
  app.playing.on = false; source?.stop(); source = null
}
/** Puts your own file into the app. It is never sent anywhere. */
export function addOwn(track) {
  // A new number for each file, so that nothing old is taken for it: no kept picture, no step of undo.
  const old = app.own?.id
  if (old !== undefined) { if (app.playing.id === old) play.stop(); undos = undos.filter((u) => u.id !== old); byId.delete(old); for (const p of app.playlists) p.ids = p.ids.filter((id) => id !== old) }
  track.id = 90000 + ++owns; byId.set(track.id, track); app.own = track; track.state = 'ready'; app.tell('tracks'); app.tell('own', { id: track.id })
}
let owns = 0
app.todoIds = () => app.todo.map((t) => t.id)
