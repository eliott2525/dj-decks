// Tap: the app is a small machine. A track plays, and you tap on the first beat of each bar as you hear it. The red lines go to your taps.
import { app } from '../core/store.js'
import { SAMPLE, allKeys, bpmOf, keyName, keyOf, keySure, likelyKeys, time } from '../core/library.js'
import { barLength, copy, countAt, nudge } from '../core/grid.js'
import { clearest, places } from '../core/music.js'
import { pointer } from '../core/draw.js'
import { el, keys, stage } from '../core/stage.js'
import { addTap, beatOfTap, deck, gridOf, newGroup } from './deck.js'
import { angleAt, wheel } from './wheel.js'
import { crate } from './crate.js'
import { inside, port } from './stick.js'
import { PER, kick, overall, running } from './screen.js'

const n = (x) => x.toLocaleString('en-US'), need = (x) => `${n(x)} ${x === 1 ? 'needs' : 'need'} you`, COUNTDOWN = 3000, PLACE = ['the start', 'the break', 'the end']
const key = (name, words, f, more = {}) => el('button', { type: 'button', className: `key ${name}`, onclick: f, ...more }, el('b', { textContent: words }), el('span'))
const soft = (words, f, more = {}) => el('button', { type: 'button', className: 'soft', textContent: words, onclick: f, ...more })

function mount(win) {
  // What happens on the machine now.
  //   view    track, music, stick, done        guided  the machine goes from track to track, through the ones that need you
  //   place   0 start, 1 after the break, 2 end, or null       answered   places where you gave an answer
  //   phase   listen, set (one bar more), look (the other place), count (the next track comes)
  const S = { view: 'music', guided: false, place: null, answered: new Set(), phase: 'listen', until: 0, words: '', group: null, reach: null, lines: null, keys: null, wheel: 'music', focus: 'machine', skipped: new Set(), naming: null }
  let dirty = true, seen = {}, before = performance.now(), held = null

  // ---- The parts of the machine ----
  const tracks = crate({ put: (id) => put(id), keep: () => (S.guided ? deck.track?.id : null), say, focus: () => focus('crate'), drag, music: () => show('music'), changed: () => labels() })
  const stick = port({ open: () => show('stick'), say, listen: (id) => put(id) })
  const title = el('h1'), artist = el('p', { className: 'artist' }), queue = el('span'), later = soft('Later', () => goLater(), { title: 'Not now. It comes again at the end' })
  const bpm = el('b'), slower2 = soft('½', () => tempo(.5), { title: 'Half as fast' }), faster2 = soft('×2', () => tempo(2), { title: 'Twice as fast' })
  const keyKey = el('button', { type: 'button', className: 'soft keykey', title: 'Change the key', onclick: () => pickKey(S.keys ? null : 'likely') }, el('b'), el('span'))
  const run = el('canvas', { className: 'run' }), words = el('p', { className: 'message', role: 'status' }), why = el('p', { className: 'why' }), count = el('div', { className: 'count2', hidden: true }, el('span'), el('i'))
  const reach = el('div', { className: 'reach', role: 'group', aria: { label: 'How far' } }, soft('Whole track', () => setReach('whole')), soft('From here on', () => setReach('here')))
  const long = el('canvas'), now = el('i', { className: 'now' }), marks = el('div', { className: 'marks' }), overview = el('div', { className: 'overview', title: 'Click to go there' }, long, marks, now), clock = el('span', { className: 'clock' })
  const picker = el('div', { className: 'picker', hidden: true })
  const trackPage = el('div', { className: 'page trackpage' }, el('div', { className: 'who' }, title, artist), el('div', { className: 'queue' }, queue, later), el('div', { className: 'tempo' }, bpm, el('span', { textContent: 'BPM' }), slower2, faster2), keyKey, run, why, words, reach, count, clock, overview, picker)
  const music = el('div', { className: 'page musicpage' }), done = el('div', { className: 'page donepage' })
  const glass = el('section', { className: 'glass main', aria: { label: 'Display' }, data: { drop: 'machine' } }, trackPage, music, done, stick.page, el('p', { className: 'news', role: 'status', hidden: true }))
  const news = glass.lastChild
  const lamps = el('div', { className: 'lamps', aria: { label: 'The count' } }, [1, 2, 3, 4].map((k) => el('i', { className: k === 1 ? 'lamp first' : 'lamp', textContent: k })))
  const slots = el('div', { className: 'slots' })
  const big = wheel({ grab, turn, release, follow, press: () => { focus(S.wheel === 'music' ? 'crate' : 'machine'); if (S.lines) setLines(false) } })
  const tapKey = el('button', { type: 'button', className: 'key tap', onpointerdown: (e) => { if (!e.button) tap() }, onclick: (e) => { if (!e.detail) tap() } }, el('span', { className: 'dots' }, el('i'), el('i'), el('i')), el('b', { textContent: 'Tap' }), el('span', { textContent: 'on the first beat of each bar' }), el('kbd', { textContent: 'T' }))
  const right = key('right', 'It’s right', () => enter()), playKey = key('play', 'Play', () => toggle()), slowKey = key('slower', 'Slower', () => slower()), linesKey = key('lines', 'Lines', () => setLines(!S.lines)), undoKey = key('undo', 'Undo', () => undo()), jumpKey = key('jump', 'Jump', () => jump())
  right.append(el('kbd', { textContent: 'Return' })); playKey.append(el('kbd', { textContent: 'Space' }))
  win.append(tracks.root, el('main', { className: 'machine' }, glass, lamps, slots, big.box, tapKey, right, playKey, slowKey, linesKey, undoKey, jumpKey, stick.root))
  // A click on a key doesn't take the keyboard away: Return and Space always work for the machine.
  win.addEventListener('mousedown', (e) => { if (!e.target.closest('input')) { e.preventDefault(); if (document.activeElement?.tagName === 'INPUT') document.activeElement.blur() } })

  // ---- Words on the display ----
  let newsTimer = 0
  /** A short sentence for something that isn't about the first beat. */
  function say(text) { news.textContent = text; news.hidden = false; clearTimeout(newsTimer); newsTimer = setTimeout(() => { news.hidden = true }, 4200) }
  function message(text) { S.words = text; words.textContent = text }
  function show(view) { S.view = view; draw() }
  function focus(to) { if (S.focus === to && S.wheel === (to === 'crate' ? 'tracks' : 'music')) return; S.focus = to; S.wheel = to === 'crate' ? 'tracks' : 'music'; labels() }

  // ---- A track goes on the machine ----
  const around = (t, i, lead = 8) => { const a = Math.max(0, places(t)[i].beat - lead); return [a, Math.min(t.beats - .01, a + 32)] }
  function put(id, { guided = null, playing = true } = {}) {
    const t = app.track(id)
    if (!t) return
    if (t.state !== 'ready') { app.first([id]); say(`“${t.title}” isn’t ready yet. It is next in the analysis.`); return }
    Object.assign(S, { view: 'track', guided: guided ?? app.needs(t), answered: new Set(), phase: 'listen', group: null, reach: null, lines: null, keys: null, place: t.why === 'turn' && !t.checked ? 0 : 1 })
    if (S.guided) S.skipped.delete(id)
    const loop = around(t, S.place)
    if (S.guided && t.why === 'lines') { deck.load(id, places(t)[1].beat); setLines(true) }
    else if (playing) deck.start(id, loop[0], S.guided ? loop : null)
    else deck.load(id, places(t)[1].beat)
    focus('machine'); opening(t); tracks.fill(); tracks.pickId(id); draw()
  }
  /** The first sentence for a track. */
  function opening(t) {
    if (S.lines) return message('Turn the wheel until the red line clicks onto the kick.')
    if (!S.guided) return message(deck.on ? 'Is lamp 1 wrong? Tap on the first beat of each bar.' : 'Press Play, or turn the wheel.')
    message(t.why === 'tempo' ? 'Are the lamps too slow? Press ×2, or tap on the first beats.' : t.why === 'turn' ? 'First the start. Does lamp 1 light on the first beat?' : 'Does lamp 1 light on the first beat? If not, tap.')
  }
  const waiting = () => { const all = app.todo.filter((t) => t.id !== deck.track?.id); return all.find((t) => !S.skipped.has(t.id)) ?? all[0] }
  const upcoming = () => { const t = deck.track; return app.todo.find((x) => t && x.id > t.id && !S.skipped.has(x.id)) ?? waiting() }
  function next() {
    const t = deck.track
    if (S.guided || !t) {
      const after = upcoming()
      if (after) put(after.id, { guided: true })
      else { deck.stop(); S.guided = false; S.phase = 'listen'; S.lines = null; show('done'); tracks.fill() }
    } else {
      const i = tracks.items.findIndex((x) => x.id === t.id), to = tracks.items.slice(i + 1).find((x) => x.state === 'ready')
      if (to) put(to.id); else say('This was the last track of the list.')
    }
  }
  function newest() { tracks.sort = 'new'; tracks.go('all'); const x = tracks.items.find((t) => t.state === 'ready'); if (x) put(x.id); else say('No track is ready yet.') }
  function goLater() { const t = deck.track; if (t && waiting()) { S.skipped.add(t.id); next() } else say('This is the only one left.') }

  const stickDoes = () => { const s = app.stick.state; return s === 'done' ? 'Take it out' : s === 'ready' && !app.tooMuch && app.toWrite.length ? 'Write' : null }

  // ---- Return: the answer to what is on the display ----
  function enter() {
    const c = tracks.chosen, t = deck.track
    if (S.focus === 'crate' && tracks.tab !== 'lists' && c && (c.id !== t?.id || S.view !== 'track')) return put(c.id)
    if (S.focus === 'crate' && tracks.open && c && c.id !== t?.id) return put(c.id)
    if (S.view === 'music' && !app.added) return app.addFolder() || say('The files are being counted.')
    // While the stick is written, Return never stops it: it takes you back to the tracks.
    if (S.view === 'stick') { const does = stickDoes(); if (does) return does === 'Write' ? stick.write() : stick.out(); if (t) return show('track') }
    if (S.view !== 'track' || !t) { const w = waiting(); return w ? put(w.id, { guided: true }) : newest() }
    if (!S.guided) return next()
    // The start is right. Now the place after the break, because the app isn't sure of that one.
    if (t.why === 'turn' && S.place === 0 && !S.answered.has(1) && S.phase !== 'count') { S.answered.add(0); return look(1) }
    if (!t.checked) app.confirm(t.id)
    next()
  }

  // ---- Tapping ----
  function tap() {
    const t = deck.track
    pulse(tapKey)
    if (!t) return say('Put a track on the machine first.')
    if (S.view !== 'track') { show('track'); return }
    if (S.lines) setLines(false)
    if (S.keys) pickKey(null)
    focus('machine')
    const on = deck.on, at = deck.at(), beat = on ? beatOfTap(at) : Math.round(at)
    // The first beat moves with the new sound. A tap before it is about the old count.
    if (on && S.place === 1 && reachNow() === 'here' && beat < places(t)[1].beat) return message('That was before the change. Tap when everything comes in.')
    let g = S.group
    if (!g || g.id !== t.id || g.place !== S.place) { g = S.group = newGroup(t, S.place); S.reach = null }
    const what = addTap(g, beat, !on)
    if (S.reach === null) S.reach = reachNow()
    settle(t, what)
  }
  /** Whole track, unless you already gave an answer at another place of this track. */
  function reachNow() { const i = S.place ?? 1; if ([...S.answered].some((k) => k < i)) return 'here'; if (S.answered.has(1) && i === 0) return 'before'; return 'whole' }
  function settle(t, what) {
    const g = S.group, at = g.sure ?? (what === 'first' ? { beat: g.taps[0], tempo: g.base.tempo } : null)
    const base = at && at.tempo !== g.base.tempo ? { ...copy(g.base), tempo: at.tempo } : g.base
    grid(t, g, at ? gridOf(t, base, at.beat, S.reach, S.place, places(t)[1].beat) : copy(g.base), at ? true : g.was)
    const same = g.taps.length, sure = what === 'sure' || what === 'faster'
    if (what === 'first') { message('1 tap. Tap on the next first beat too.'); S.phase = 'listen' }
    else if (what === 'apart') { message('Your taps are on different beats. Listen for one more bar.'); S.phase = 'listen' }
    else if (!deck.on) message('Set. The first beat is under the needle.')
    else message(`${what === 'faster' ? 'Set, and twice as fast.' : 'Set.'} Heard ${g.sure.times === 2 ? 'twice' : `${g.sure.times} times`}.`)
    if (sure) { S.answered.add(S.place ?? 1); if (deck.on && S.guided) { S.phase = 'set'; S.until = performance.now() + beats(4) } else S.phase = 'listen' }
    ;[...tapKey.querySelector('.dots').children].forEach((d, i) => d.classList.toggle('on', i < Math.min(3, sure ? g.sure.times : what === 'first' ? 1 : 0)))
    seen.taps = same; draw()
  }
  /** All changes of one group are one step for undo: only the first one tells the core how to go back. */
  function grid(t, g, lines, checked, label = 'First beat set') {
    if (!g.kept) { g.kept = true; app.setGrid(t.id, lines, label) } else { t.grid = lines; t.checked = checked; app.tell('grid', { id: t.id }) }
    if (!checked) { t.checked = false; app.tell('grid', { id: t.id }) }
  }
  function setReach(to) { const g = S.group, t = deck.track; if (!g || g.id !== t?.id || !g.sure && g.taps.length !== 1) return; S.reach = to === 'whole' ? 'whole' : reachNow() === 'before' ? 'before' : 'here'; settle(t, g.sure ? 'sure' : 'first') }
  const beats = (k) => k * 60000 / deck.track.bpm * (deck.half && !deck.track.mine ? 2 : 1)

  // ---- After the answer: the other place, then the next track ----
  function look(i) {
    const t = deck.track, asks = t.why === 'turn' && i === 1, loop = around(t, i, asks ? 4 : 8), from = Math.max(0, places(t)[i].beat - 4)
    Object.assign(S, { place: i, group: null, reach: null, phase: asks ? 'listen' : 'look', until: performance.now() + beats(8) })
    deck.start(t.id, asks ? loop[0] : from, loop)
    message(asks ? 'After the break. Is lamp 1 right here? If not, tap.' : `Now ${PLACE[i]}. Wrong here? Tap. If not, do nothing.`); draw()
  }
  function goOn(time_) {
    const t = deck.track
    if (S.phase === 'count') { if (time_ >= S.until) next(); return }
    if (time_ < S.until) return
    const other = S.place === 0 ? 1 : 0
    if (S.phase === 'set' && !S.answered.has(other) && t.why !== 'tempo' && deck.on) return look(other)
    startCount()
  }
  function startCount() {
    if (deck.track.mine) { S.phase = 'listen'; message('Set. Listen as long as you want.'); draw(); return }
    S.phase = 'count'; S.until = performance.now() + COUNTDOWN; draw()
  }
  function stopCount() { if (S.phase !== 'count') return false; S.phase = 'listen'; message('Stopped. Return goes to the next track.'); draw(); return true }

  // ---- Lines in milliseconds, against one big kick ----
  function setLines(on) {
    const t = deck.track
    if (on && !t) return say('Put a track on the machine first.')
    if (on) { if (S.view !== 'track') S.view = 'track'; if (deck.on) deck.stop(); if (S.phase !== 'listen') S.phase = 'listen'; S.keys = null; S.lines = { id: t.id, base: copy(t.grid), was: t.checked, raw: t.grid.ms, kept: false, beat: places(t)[S.place ?? 1].beat + 8 }; message('Turn the wheel until the red line clicks onto the kick.') }
    else { S.lines = null; if (t) opening(t) }
    draw()
  }
  function moveLines(ms) {
    const L = S.lines, t = deck.track, old = t.grid.ms
    if (S.phase === 'count') S.phase = 'listen'
    L.raw = Math.max(-90, Math.min(90, L.raw + ms))
    const to = Math.abs(L.raw) < 5 ? 0 : Math.round(L.raw * 10) / 10 // it clicks into place on the kick
    if (to === old) return
    grid(t, L, nudge(L.base, to - L.base.ms), true, 'Lines moved')
    message(to === 0 ? 'On the kick.' : `The red line is ${to > 0 ? 'after' : 'before'} the kick.`)
    if (to === 0 && S.guided && !held) landed()
    dirty = true
  }
  const landed = () => { S.phase = 'set'; S.until = performance.now() + 700 }

  function tempo(by) {
    const t = deck.track; if (!t) return
    const to = t.grid.tempo * by
    if (to < .5 || to > 2) return say(by > 1 ? 'It is already twice as fast.' : 'It is already half as fast.')
    app.setTempo(t.id, to); S.group = null; message(`${bpmOf(t)} BPM. The lamps run ${by > 1 ? 'twice' : 'half'} as fast.`)
    if (S.guided) { S.phase = 'set'; S.answered.add(0); S.answered.add(1); S.until = performance.now() + beats(4) }
    draw()
  }
  function undo() {
    const label = app.canUndo
    if (!label) return say('There is nothing to undo.')
    const u = app.undo(), t = u.id !== undefined ? app.track(u.id) : null
    say(`Undone: ${label.toLowerCase()}${t ? `, “${t.title}”` : ''}.`)
    S.group = null; S.reach = null; S.answered.clear(); if (S.phase !== 'listen') S.phase = 'listen'
    if (t && !label.startsWith('Key')) { if (t.id !== deck.track?.id || S.view !== 'track') put(t.id, { guided: app.needs(t) }); else { S.guided = app.needs(t); if (S.lines) { setLines(true) } else opening(t) } }
    tracks.fill(); draw()
  }

  // ---- Playing, jumping, and the wheel ----
  function toggle() {
    const t = deck.track
    if (!t) { const c = tracks.chosen ?? tracks.items[0]; return c ? put(c.id) : say('Add a folder first.') }
    if (S.view !== 'track') show('track')
    if (S.lines) setLines(false)
    if (deck.on) { deck.stop(); if (S.phase !== 'listen') S.phase = 'listen'; message('Turn the wheel, and tap at the first beat.') }
    else { const loop = S.guided && S.place !== null ? around(t, S.place) : null; deck.start(t.id, deck.at() >= t.beats - 1 ? 0 : deck.at(), loop); opening(t) }
    draw()
  }
  function slower() { if (deck.track?.mine) return say('Slower only works for the tracks without sound here.'); deck.setHalf(!deck.half); draw() }
  /** To the start, after the break, the end, and round again. */
  function jump(to = null) {
    const t = deck.track; if (!t) return say('Put a track on the machine first.')
    if (S.view !== 'track') S.view = 'track'
    if (S.lines) setLines(false)
    const i = to ?? ((S.place ?? 2) + 1) % 3, loop = around(t, i); S.place = i; S.group = null; S.reach = null; S.phase = 'listen'
    if (deck.on) deck.start(t.id, loop[0], S.guided ? loop : null); else deck.to(places(t)[i].beat)
    draw()
  }
  function grab() { stopCount(); held = { was: deck.on && S.wheel === 'music' && !S.lines, a: 0 }; if (held.was) deck.stop() }
  function release() { const h = held; held = null; if (h?.was) { const t = deck.track, b = deck.at(), loop = S.guided && S.place !== null ? around(t, S.place) : null; deck.start(t.id, b, loop); draw(); return true } if (S.lines && deck.track.grid.ms === 0 && S.lines.kept && S.guided) landed(); return false }
  let steps = 0
  function turn(by) {
    const t = deck.track
    if (S.phase === 'count') stopCount()
    if (S.lines) return moveLines(by / (2 * Math.PI) * 60)
    if (S.wheel === 'tracks' || !t) { steps += by / (2 * Math.PI) * 15; const k = Math.trunc(steps); if (k) { steps -= k; tracks.pick(tracks.at + k); labels() } return }
    if (S.view !== 'track') show('track')
    deck.to(deck.at() + by / (2 * Math.PI) * 4 / t.grid.tempo); if (!deck.on) outside(); dirty = true
  }
  /** Far from the place where the machine began: your taps are about the place where you are. */
  function outside() { const t = deck.track, b = deck.at(), i = S.place; if (i !== null && Math.abs(places(t)[i].beat - b) > 40) { S.place = near(t, b); S.group = null; S.reach = null; labels() } }
  const near = (t, b) => { const p = places(t); return b < p[1].beat - 24 ? 0 : b < (p[1].beat + p[2].beat) / 2 ? 1 : 2 }
  function follow() { const t = deck.track; return t && !S.lines && (S.wheel === 'music' || deck.on) && !(held && S.wheel === 'tracks') ? angleAt(t.grid, deck.at() - late(t)) : null }
  const late = (t) => t.grid.ms * t.bpm / 60000
  let hand = null
  run.addEventListener('pointerdown', (e) => { if (e.button || !deck.track) return; run.setPointerCapture(e.pointerId); grab(); hand = pointer(e, run).x })
  run.addEventListener('pointermove', (e) => { if (hand === null) return; const x = pointer(e, run).x, d = x - hand; hand = x; if (S.lines) moveLines(d / 940 * 60000 / deck.track.bpm); else { deck.to(deck.at() - d / PER); outside(); dirty = true } })
  run.addEventListener('pointerup', () => { if (hand !== null) { hand = null; release() } })
  overview.addEventListener('pointerdown', (e) => { const t = deck.track; if (!t) return; stopCount(); if (S.lines) setLines(false); const b = Math.round(pointer(e, overview).x / 1040 * t.beats); if (deck.on) deck.start(t.id, b); else deck.to(b); S.place = near(t, b); S.group = null; S.reach = null; if (S.phase !== 'listen') S.phase = 'listen'; dirty = true; draw() })

  // ---- The key of the track ----
  function pickKey(what) { if (what && !deck.track) return; S.keys = what; if (what) stopCount(); draw() }
  function setKey(k) { const t = deck.track; app.setKey(t.id, k); pickKey(null); message(`The key is ${k} now, ${keyName(k)}.`) }
  function drawPicker(t) {
    picker.hidden = !S.keys; picker.className = `picker ${S.keys ?? ''}`
    if (!S.keys) return
    const one = (k, i) => el('button', { type: 'button', className: 'pick', aria: { pressed: String(k === keyOf(t)) }, onclick: () => setKey(k) }, el('b', { textContent: k }), S.keys === 'likely' ? el('span', { textContent: `${keyName(k)}${i ? '' : ', the app’s answer'}` }) : el('span', { textContent: keyName(k) }))
    picker.replaceChildren(...(S.keys === 'likely' ? likelyKeys(t.key.heard) : allKeys).map(one), S.keys === 'likely' ? soft('All 24', () => pickKey('all')) : soft('Back', () => pickKey('likely')))
  }

  // ---- The playlist keys ----
  function slot(i) {
    const p = app.playlists[i]
    if (!p) { S.naming = i; drawSlots(); return }
    if (S.view === 'stick' && app.stick.state === 'ready') return stick.choose(p.id)
    const t = deck.track
    if (!t) { tracks.open_(p.id); return }
    if (p.ids.includes(t.id)) { app.takeFrom(p.id, [t.id]); say(`“${t.title}” is out of “${p.name}”.`) } else { app.addTo(p.id, [t.id]); say(`“${t.title}” is in “${p.name}”.`) }
  }
  function drawSlots() {
    if (S.naming !== null && slots.querySelector('input')) return
    const t = deck.track, choosing = S.view === 'stick' && inside() && app.stick.chosen
    slots.classList.toggle('choosing', !!choosing)
    slots.replaceChildren(...Array.from({ length: 8 }, (_, i) => {
      const p = app.playlists[i]
      if (!p && S.naming === i) {
        const finish = (ok) => { if (S.naming !== i) return; S.naming = null; const made = ok ? input.value.trim() || 'New playlist' : null; slots.replaceChildren(); if (made) { app.newList(made, t && S.view === 'track' ? [t.id] : []); say(t && S.view === 'track' ? `“${made}” is made, with “${t.title}” in it.` : `“${made}” is made.`) } drawSlots() }
        const input = el('input', { type: 'text', maxLength: 60, placeholder: 'Name', spellcheck: false, aria: { label: 'Name of the new playlist' }, onblur: () => finish(!!input.value.trim()), onkeydown: (e) => { if (e.key === 'Enter' || e.key === 'Escape') { finish(e.key === 'Enter'); e.stopPropagation() } } })
        setTimeout(() => input.focus())
        return el('div', { className: 'key slot naming' }, el('i', { className: 'num', textContent: i + 1 }), input)
      }
      const lit = p && (choosing ? !app.stick.all && app.stick.chosen.has(p.id) : t && p.ids.includes(t.id))
      const k = el('button', { type: 'button', className: `key slot${p ? '' : ' free'}`, title: p ? (choosing ? `${p.name}: on the stick, or not` : `${p.name}: put this track in, or take it out`) : 'Make a new playlist', aria: { pressed: String(!!lit) }, data: { drop: p ? 'list' : 'new', list: p?.id }, onclick: (e) => { if (p && e.detail === 2) { if (deck.track && !choosing) { app.undo(); news.hidden = true } tracks.open_(p.id) } else if (e.detail < 2 || !p) slot(i) } }, el('i', { className: 'num', textContent: i + 1 }), el('i', { className: 'lit' }), el('b', { textContent: p ? p.name : i === app.playlists.length ? '+ New playlist' : '+' }))
      return p ? el('div', { className: 'slotbox' }, k, el('button', { type: 'button', className: 'corner', textContent: n(p.ids.length), title: `Open “${p.name}”`, aria: { label: `Open ${p.name}` }, onclick: () => tracks.open_(p.id) })) : k
    }))
  }

  // ---- Dragging tracks ----
  function drag(e, ids, label, inlist) {
    const x0 = e.clientX, y0 = e.clientY; let ghost = null, over = null, own = false
    const move = (m) => {
      if (!ghost) { if (Math.hypot(m.clientX - x0, m.clientY - y0) < 6) return; ghost = el('div', { className: 'ghost', textContent: label }); document.body.append(ghost); win.classList.add('dragging') }
      ghost.style.transform = `translate(${m.clientX + 12}px, ${m.clientY + 10}px)`
      const hit = document.elementFromPoint(m.clientX, m.clientY), to = hit?.closest('[data-drop]') ?? null
      own = inlist.over(m.clientX, m.clientY, hit)
      if (to !== over) { over?.classList.remove('over'); over = to; over?.classList.add('over') }
    }
    const up = (m) => {
      removeEventListener('pointermove', move); removeEventListener('pointerup', up); removeEventListener('pointercancel', up); ghost?.remove(); win.classList.remove('dragging'); over?.classList.remove('over')
      if (!ghost || m.type === 'pointercancel') return inlist.none()
      if (own) return inlist.drop()
      inlist.none()
      const kind = over?.dataset.drop
      if (kind === 'machine') put(ids[0])
      else if (kind === 'list') { const p = app.playlist(over.dataset.list), fresh = app.addTo(p.id, ids); say(fresh ? `${fresh === 1 ? '1 track is' : `${fresh} tracks are`} now in “${p.name}”.` : `Already in “${p.name}”.`) }
      else if (kind === 'new') { const p = app.newList('New playlist', ids); say('New playlist made. Click its name to change it.'); tracks.open_(p.id) }
    }
    addEventListener('pointermove', move); addEventListener('pointerup', up); addEventListener('pointercancel', up)
  }

  // ---- The pages of the display ----
  function drawMusic() {
    const s = app.scan, w = app.work, lists = app.imported, need = app.todo.length
    const left = !s && !app.added ? [el('h2', { textContent: 'Your music goes in here' }), el('p', { textContent: 'Choose a folder, or drop one on this window. The files stay where they are.' }), soft('Add a folder', () => app.addFolder(), { className: 'soft strong huge' })]
      : s && !s.done ? [el('h2', { textContent: `${n(s.files)} files` }), el('p', { textContent: `Counting the files in ${s.folder}. Then the app finds the beats, the first beat and the key by itself.` })]
        : [el('h2', { textContent: w.running ? `${n(w.done)} of ${n(w.total)} tracks are ready` : `${n(app.tracks.length)} tracks are ready` }),
          el('p', { textContent: w.running ? w.paused ? 'Paused. The tracks that are ready can be used.' : `About ${tracks.left()} left. You can play the ready ones now, or close the window. The work goes on.` : 'New files in your folder are added by themselves.' }),
          el('div', { className: 'softs' }, w.running ? soft(w.paused ? 'Go on' : 'Pause', () => app.pause()) : null, need ? soft(need === 1 ? 'Start with the one that needs you' : `Start with the ${need} that need you`, () => { const x = waiting(); put(x.id, { guided: true }) }, { className: 'soft strong' }) : null),
          s ? el('p', { className: 'small2', textContent: `${s.copies} double files are left out. ${s.broken.length} files can’t be read: ${s.broken.join(', ')}.` }) : null]
    const other = [el('h3', { textContent: 'Bring my rekordbox playlists' })]
    if (lists) other.push(el('p', { textContent: `${lists.playlists} playlists are here, on the keys below. ${lists.missing} of their tracks weren’t found.` }), el('p', { textContent: 'A track is found when its file is in a folder that you added.' }))
    else other.push(el('p', { textContent: '1. In rekordbox: File > Export Collection in xml format.' }), el('p', { textContent: '2. Choose that file here.' }), el('p', { textContent: 'It brings your playlists. The tracks must be in a folder that you added.' }), soft('Choose the file', () => app.importRekordbox()))
    music.replaceChildren(el('div', { className: 'left' }, left), el('div', { className: 'other' }, other))
  }
  function drawDone() {
    done.replaceChildren(el('div', { className: 'left' }, el('h2', { textContent: app.todo.length ? `${app.todo.length} ${app.todo.length === 1 ? 'track needs' : 'tracks need'} you` : 'Nothing needs you any more' }), el('p', { textContent: app.todo.length ? 'The app isn’t sure of their first beat.' : `${n(app.tracks.filter((t) => t.state === 'ready').length)} tracks are ready to play. If you hear a wrong first beat in another track, put it on and tap.` }),
      el('div', { className: 'softs' }, app.todo.length ? soft('Start', () => put(waiting().id, { guided: true }), { className: 'soft strong' }) : soft('Listen to the newest tracks', () => newest(), { className: 'soft strong' }), soft('Write a stick', () => show('stick')))))
  }

  function labels() {
    const t = deck.track, c = tracks.chosen, set = (k, main, small = '') => { if (k.children[0].textContent !== main) k.children[0].textContent = main; if (k.children[1].textContent !== small) k.children[1].textContent = small }
    const load = S.focus === 'crate' && (tracks.tab !== 'lists' || tracks.open) && c && (c.id !== t?.id || S.view !== 'track')
    if (load) set(right, 'Put it on', c.title)
    else if (S.view === 'music' && !app.added) set(right, app.scan ? 'Counting' : 'Add a folder')
    else if (S.view === 'stick' && (stickDoes() || t)) set(right, stickDoes() ?? 'Back to the track', stickDoes() ? '' : t.title)
    else if (S.view !== 'track' || !t) set(right, app.todo.length ? 'Start' : 'Newest tracks', app.todo.length ? need(app.todo.length) : 'Nothing needs you')
    else if (S.guided) { const turn = t.why === 'turn' && S.place === 0 && !S.answered.has(1); const fixed = S.group?.sure || t.checked; set(right, fixed && !turn ? 'Next track' : 'It’s right', turn ? 'Then after the break' : '') }
    else set(right, 'Next track')
    set(playKey, deck.on ? 'Stop' : 'Play'); playKey.setAttribute('aria-pressed', String(deck.on))
    slowKey.setAttribute('aria-pressed', String(deck.half)); linesKey.setAttribute('aria-pressed', String(!!S.lines)); set(linesKey, 'Lines', S.lines ? 'with the wheel' : '')
    set(undoKey, 'Undo', app.canUndo ?? ''); undoKey.classList.toggle('off', !app.canUndo)
    set(jumpKey, 'Jump', `to ${PLACE[((S.place ?? 2) + 1) % 3]}`)
    big.label(S.lines ? 'Lines' : S.wheel === 'tracks' || !t ? 'Tracks' : 'Music', 'What the wheel turns. Press to change it')
  }
  /** Draws everything that isn't in motion. */
  function draw() {
    const t = deck.track, v = S.view
    if (v === 'track' && !t) S.view = app.added ? 'done' : 'music'
    trackPage.hidden = S.view !== 'track'; music.hidden = S.view !== 'music'; done.hidden = S.view !== 'done'; stick.page.hidden = S.view !== 'stick'
    if (S.view === 'music') drawMusic(); if (S.view === 'done') drawDone(); stick.draw()
    if (S.view === 'track') {
      title.textContent = t.name; title.title = t.name; artist.textContent = t.artist; bpm.textContent = bpmOf(t)
      keyKey.firstChild.textContent = `${keyOf(t)}${keySure(t) ? '' : '?'}`; keyKey.lastChild.textContent = keyName(keyOf(t)); keyKey.setAttribute('aria-expanded', String(!!S.keys))
      const all = tracks.tab === 'need' ? tracks.items : app.tracks.filter((x) => app.needs(x) || x.id === t.id)
      queue.parentNode.hidden = !S.guided; queue.textContent = all.length > 1 ? `${all.length} left` : 'The last one'
      why.textContent = t.mine ? 'Your own track' : S.guided ? { one: 'Two beats fit equally well', pickup: 'It starts with a few beats before the first bar', turn: 'The first beat seems to move after the break', lines: 'The lines are beside the kick', tempo: 'It could also be twice as fast' }[t.why] ?? '' : ''
      const g = S.group, some = g && g.id === t.id && (g.sure || g.taps.length === 1) && !S.lines
      reach.hidden = !some || S.phase === 'count'
      if (some) { reach.children[1].textContent = reachNow() === 'before' ? 'Before the break' : 'From here on'; [...reach.children].forEach((b, i) => b.setAttribute('aria-pressed', String((S.reach === 'whole') === !i))) }
      count.hidden = S.phase !== 'count'
      if (seen.track !== t.id || seen.size) { seen.track = t.id; seen.size = false; overall(long, t, 1040, 32); marks.replaceChildren(...places(t).map((p) => { const m = el('i'); m.style.left = `${p.beat / t.beats * 1040}px`; return m })) }
      drawPicker(t)
    }
    if (S.group === null || S.group.id !== t?.id) for (const d of tapKey.querySelector('.dots').children) d.classList.remove('on')
    drawSlots(); labels(); ring(); dirty = true
  }
  function ring() { const w = app.work; big.lamps(w.running ? w.done / Math.max(1, w.total) : null) }
  function pulse(k) { k.classList.add('down'); clearTimeout(k.timer); k.timer = setTimeout(() => k.classList.remove('down'), 110) }

  // ---- The keyboard ----
  const does = (k, f) => () => { pulse(k); f() }
  const side = (dir, far) => () => { const t = deck.track; if (!t || S.view !== 'track') return false; if (S.lines) moveLines(dir * (far ? 1 : 5)); else if (deck.on) deck.to(deck.at() + dir * barLength(t.grid)); else { deck.to(Math.round(deck.at()) + dir); outside() } dirty = true; return true }
  const step = (d) => () => { focus('crate'); tracks.pick(tracks.at + d); labels() }
  // Any key stops the countdown. Return goes on at once.
  addEventListener('keydown', (e) => { if (S.phase === 'count' && !['Enter', 'Shift', 'Meta', 'Control', 'Alt'].includes(e.key)) stopCount() }, true)
  keys({
    t: (e) => { if (!e.repeat) tap() }, ' ': (e) => { if (!e.repeat) does(playKey, toggle)() }, Enter: (e) => { if (!e.repeat) does(right, enter)() }, s: does(slowKey, slower), l: does(linesKey, () => setLines(!S.lines)), j: does(jumpKey, () => jump()), '!mod+z': does(undoKey, undo),
    n: () => { if (S.guided) goLater(); else next() }, k: () => pickKey(S.keys ? null : 'likely'), d: () => tempo(2), h: () => tempo(.5), f: () => setReach(S.reach === 'whole' ? 'here' : 'whole'),
    ArrowLeft: side(-1), ArrowRight: side(1), 'shift+ArrowLeft': side(-1, true), 'shift+ArrowRight': side(1, true), ArrowUp: step(-1), ArrowDown: step(1),
    Backspace: () => { if (tracks.open && S.focus === 'crate' && tracks.picked.size) { app.takeFrom(tracks.open, [...tracks.picked]); say('Taken out of the playlist. Undo puts it back.') } },
    '!mod+f': () => tracks.find(), '!Escape': () => { if (S.keys) pickKey(null); else if (S.lines) setLines(false); else if (document.activeElement === tracks.field) { tracks.field.value = ''; tracks.field.oninput(); tracks.field.blur() } else if (S.view !== 'track' && deck.track) show('track'); else return false },
    '!Enter': (e) => { if (e.target === tracks.field) { tracks.field.blur(); focus('crate'); if (tracks.items[0]) enter() } else return false },
    ...Object.fromEntries(Array.from({ length: 8 }, (_, i) => [String(i + 1), () => { if (S.keys === 'likely' && i < 4) setKey(likelyKeys(deck.track.key.heard)[i]); else { const k = slots.children[i]; pulse(k.querySelector('.key') ?? k); slot(i) } }])),
  })

  // ---- The app tells what changed ----
  app.on((what, more) => {
    if (what === 'theme') { dirty = true; return }
    if (what === 'size') { seen.size = true; draw(); return }
    if (what === 'scene') return
    if (what === 'work') { ring(); tracks.foot(); if (S.view === 'music') drawMusic(); if (more?.ids) tracks.fill(); labels(); return }
    if (what === 'scan') { if (S.view === 'music' || !deck.track) show('music'); tracks.foot(); labels(); return }
    if (what === 'stick') { if (app.stick.state !== seen.stick) { seen.stick = app.stick.state; if (app.stick.state === 'check') stick.reset(); if (!deck.on && app.stick.state !== 'none') S.view = 'stick'; draw() } else { stick.draw(); if (S.view === 'stick') { drawSlots(); labels() } } return }
    if (what === 'play') { tracks.rows.redraw(); labels(); dirty = true; return }
    if (what === 'undo') return labels()
    if (what === 'tracks' || what === 'lists' || what === 'grid' || what === 'key') { tracks.fill(); draw() }
  })

  function frame(time_) {
    const dt = Math.min(60, time_ - before), t = deck.track; before = time_
    big.frame(dt)
    if (S.phase !== 'listen' && S.view === 'track' && t && !held) goOn(time_)
    const on = deck.on, live = S.view === 'track' && t
    if (live && (on || dirty || S.phase === 'count')) {
      const at = deck.at()
      if (S.lines) kick(run, t, S.lines.beat, t.grid.ms === 0); else running(run, t, at, { taps: S.group?.id === t.id ? S.group.taps : [] })
      now.style.transform = `translateX(${(at / t.beats * 1040).toFixed(1)}px)`; const c = time(at * 60 / t.bpm); if (clock.textContent !== c) clock.textContent = c
      if (S.phase === 'count') { const s = Math.max(0, S.until - time_), w = upcoming(); count.firstChild.textContent = w ? `Next: ${w.title}, ${Math.ceil(s / 1000)}` : `Finished in ${Math.ceil(s / 1000)}`; count.lastChild.style.transform = `scaleX(${s / COUNTDOWN})` }
    }
    const lit = live && !S.lines ? countAt(t.grid, deck.at() - late(t)) : 0
    if (lit !== seen.lit) { seen.lit = lit; [...lamps.children].forEach((l, i) => l.classList.toggle('on', i + 1 === lit)) }
    dirty = false
  }

  return {
    frame,
    moment(name) {
      deck.half = false; deck.stop(); app.playing = { id: null, on: false, beat: 0, loop: null }
      Object.assign(S, { view: 'music', guided: false, place: null, answered: new Set(), phase: 'listen', group: null, reach: null, lines: null, keys: null, skipped: new Set(), naming: null }); seen = { stick: app.stick.state }; news.hidden = true; stick.reset(); tracks.sort = 'new'
      slots.replaceChildren(); focus('machine')
      tracks.go(name === 'doubt' ? 'need' : 'all')
      if (name === 'doubt') put(SAMPLE.one, { guided: true })
      else if (name === 'key') { put(SAMPLE.key) }
      else if (name === 'list') { put(tracks.items[0].id, { playing: false }); focus('crate') }
      else if (name === 'playlist') { const p = app.playlists[0]; tracks.open_(p.id); put(p.ids[0]) }
      else if (['write', 'full', 'pulled', 'back'].includes(name)) show('stick')
      draw()
    },
    own(id) { tracks.go('need'); put(id, { guided: true }) },
  }
}

stage({
  name: 'Tap', line: 'A small machine. You listen, and tap the first beat.', mount,
  tries: {
    empty: 'Press “Add a folder”, or drop a folder on the window.',
    adding: 'The files are counted. The double and broken files are named when it is finished.',
    analysing: 'The lamps round the wheel show how far it is. Double click a ready track and play it meanwhile.',
    list: 'Flip through the tracks with the wheel, the arrow keys or your mouse. Search “hollow engine”: the app was sure, and it is wrong. Put it on and tap.',
    doubt: 'Look at the lamps. If lamp 1 lights on the wrong beat, press T on the first beat of two bars. Return goes to the next track.',
    key: 'Click on 8B? on the display, then on the right key: 8A.',
    playlist: 'Drag rows to order them. The keys 1 to 8 put the playing track into a playlist, and take it out again.',
    write: 'Press Write, then pull the stick out before it is finished: drag it to the right, or use the button above.',
    full: 'Everything doesn’t fit. The lamps go past the end. Press playlist keys until it fits.',
    pulled: 'Put the stick back with the button above. It is repaired, and the writing goes on.',
    back: 'Three repairs came home from the player. Undo one.',
  },
})
