// Tap: the app is a small machine. A track plays, and you tap on the first beat of each bar as you hear it. The red lines go to your taps.
import { app } from '../core/store.js'
import { SAMPLE, allKeys, bpmOf, keyName, keyOf, keySure, likelyKeys, time } from '../core/library.js'
import { barLength, copy, countAt, nudge } from '../core/grid.js'
import { clearest, places } from '../core/music.js'
import { pointer } from '../core/draw.js'
import { el, keys, stage } from '../core/stage.js'
import { addTap, beatOfTap, deck, gridOf, newGroup } from './deck.js'
import { angleAt, wheel } from './wheel.js'
import { crate, keyKnown } from './crate.js'
import { port } from './stick.js'
import { PER, kick, overall, running } from './screen.js'

const n = (x) => x.toLocaleString('en-US'), need = (x) => `${n(x)} ${x === 1 ? 'needs' : 'need'} you`, COUNTDOWN = 3000, PLACE = ['the start', 'the break', 'the end']
const key = (name, words, f, more = {}) => el('button', { type: 'button', className: `key ${name}`, onclick: f, ...more }, el('b', { textContent: words }), el('span'))
const soft = (words, f, more = {}) => el('button', { type: 'button', className: 'soft', textContent: words, onclick: f, ...more })
/** Changes a text only when it is another one. A button that is pressed at this moment stays the same button. */
const write = (e, text) => { if (e.textContent !== text) e.textContent = text }

function mount(win) {
  // What happens on the machine now.
  //   view    track, music, stick, done        guided  the machine goes from track to track, through the ones that need you
  //   place   0 start, 1 after the break, 2 end, or null       answered   places where you gave an answer
  //   phase   listen, set (one bar more), look (the other place), count (the next track comes)
  //   focus   crate: he is in the list, and letters search. machine: he works on this track
  //   asked   the lines are beside the kick, and the display asked about it
  const S = { view: 'music', guided: false, place: null, answered: new Set(), phase: 'listen', until: 0, words: '', group: null, reach: null, lines: null, keys: null, wheel: 'music', focus: 'machine', skipped: new Set(), naming: null, asked: false }
  let dirty = true, seen = {}, before = performance.now(), held = null, stopDrag = null, typed = { word: '', at: 0, back: [] }

  // ---- The parts of the machine ----
  const tracks = crate({ choose: (id, turned) => put(id, { list: true, turned }), play: (id) => { if (deck.on && deck.track?.id === id && S.view === 'track') focus('machine'); else put(id, { playing: true }) }, keep: () => (S.guided ? deck.track?.id : null), say, focus: () => focus('crate'), drag, music: () => show('music'), changed: () => { drawSlots(); labels() } })
  const stick = port({ open: () => show('stick'), say, listen: (id) => put(id, { playing: true }), changed: () => { drawSlots(); labels() } })
  const title = el('h1'), artist = el('p', { className: 'artist' }), queue = el('span'), later = soft('Later', () => goLater(), { title: 'Not now. It comes again at the end' })
  const bpm = el('b'), slower2 = soft('½', () => tempo(.5), { title: 'Half as fast' }), faster2 = soft('×2', () => tempo(2), { title: 'Twice as fast' })
  const keyKey = el('button', { type: 'button', className: 'soft keykey', title: 'Change the key', onclick: () => pickKey(S.keys ? null : 'likely') }, el('b'), el('span'))
  const run = el('canvas', { className: 'run' }), words = el('p', { className: 'message', role: 'status' }), why = el('p', { className: 'why' }), count = el('div', { className: 'count2', hidden: true }, el('span'), el('i'))
  const reach = el('div', { className: 'reach', role: 'group', aria: { label: 'How far' } }, soft('Whole track', () => setReach('whole')), soft('From here on', () => setReach('here')))
  const fix = soft('Put them on the kick', () => onKick(), { className: 'soft strong fix', hidden: true })
  const long = el('canvas'), now = el('i', { className: 'now' }), marks = el('div', { className: 'marks' }), overview = el('div', { className: 'overview', title: 'Click to go there' }, long, marks, now), clock = el('span', { className: 'clock' })
  const picker = el('div', { className: 'picker', hidden: true })
  const trackPage = el('div', { className: 'page trackpage' }, el('div', { className: 'who' }, title, artist), el('div', { className: 'queue' }, queue, later), el('div', { className: 'tempo' }, bpm, el('span', { textContent: 'BPM' }), slower2, faster2), keyKey, run, why, words, reach, fix, count, clock, overview, picker)
  const music = el('div', { className: 'page musicpage' }), done = el('div', { className: 'page donepage' })
  const glass = el('section', { className: 'glass main', aria: { label: 'Display' }, data: { drop: 'machine' } }, trackPage, music, done, stick.page, el('p', { className: 'news', role: 'status', hidden: true }))
  const news = glass.lastChild
  const lamps = el('div', { className: 'lamps', aria: { label: 'The count' } }, [1, 2, 3, 4].map((k) => el('i', { className: k === 1 ? 'lamp first' : 'lamp', textContent: k })))
  const slots = el('div', { className: 'slots' })
  const big = wheel({ grab, turn, release, follow, press: () => { focus(S.wheel === 'music' ? 'crate' : 'machine'); if (S.lines) setLines(false) } })
  const tapKey = el('button', { type: 'button', className: 'key tap', onpointerdown: (e) => { if (!e.button) tap() }, onclick: (e) => { if (!e.detail) tap() } }, el('span', { className: 'dots' }, el('i'), el('i'), el('i')), el('b', { textContent: 'Tap on the first beat' }), el('span', { textContent: 'of each bar, as you hear it' }), el('kbd', { textContent: 'T' }))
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
  /**
   * playing  true, or left out: then it plays on when something played, and stands still when nothing did
   * list     he chose it in the list: the arrows and the wheel stay there
   * turned   he turns the wheel through the list. Then the lines don't open: the same turn would move them
   */
  function put(id, { guided = null, playing, list = false, turned = false } = {}) {
    const t = app.track(id)
    if (!t) return
    if (t.state !== 'ready') { app.first([id]); say(`“${t.title}” isn’t ready yet. It is next in the analysis.`); return }
    if (list && deck.track?.id === id && S.view === 'track') { focus('crate'); tracks.chose(); return drawSlots() }
    const on = playing ?? (deck.on || !!S.lines?.played)
    Object.assign(S, { view: 'track', guided: guided ?? app.needs(t), answered: new Set(), phase: 'listen', group: null, reach: null, lines: null, keys: null, asked: false, place: t.why === 'turn' && !t.checked ? 0 : 1 })
    if (S.guided) S.skipped.delete(id)
    const loop = around(t, S.place)
    if (S.guided && t.why === 'lines' && !turned) { deck.load(id, places(t)[1].beat); setLines(true); S.lines.played = on }
    else if (on) deck.start(id, loop[0], S.guided ? loop : null)
    else deck.load(id, places(t)[S.place].beat)
    focus(list ? 'crate' : 'machine'); opening(t); tracks.chose(); draw()
  }
  /** The first sentence for a track. */
  function opening(t) {
    if (S.lines) return message('Turn the wheel until the red line clicks onto the kick.')
    if (!S.guided) return message(deck.on ? 'Is light 1 wrong? Tap on the first beat of each bar.' : 'Press Play, or turn the wheel.')
    if (t.why === 'lines') return message('The lines are beside the kick. Press Lines, then turn the wheel.')
    const first = deck.on ? '' : 'Press Play. '
    message(t.why === 'tempo' ? `${first}Are the lights too slow? Press ×2, or tap on the first beats.` : t.why === 'turn' ? `${first}First the start. Does light 1 come on at the first beat?` : `${first}Does light 1 come on at the first beat? If not, tap.`)
  }
  const waiting = () => { const all = app.todo.filter((t) => t.id !== deck.track?.id); return all.find((t) => !S.skipped.has(t.id)) ?? all[0] }
  const upcoming = () => { const t = deck.track; return app.todo.find((x) => t && x.id > t.id && !S.skipped.has(x.id)) ?? waiting() }
  function next() {
    const t = deck.track
    if (S.guided || !t) {
      const after = upcoming()
      if (after) put(after.id, { guided: true, playing: true })
      else { deck.stop(); S.guided = false; S.phase = 'listen'; S.lines = null; show('done'); tracks.fill() }
    } else {
      const i = tracks.items.findIndex((x) => x.id === t.id), to = tracks.items.slice(i + 1).find((x) => x.state === 'ready')
      if (to) put(to.id); else say('This was the last track of the list.')
    }
  }
  function newest() { tracks.sort = 'new'; tracks.go('all'); const x = tracks.items.find((t) => t.state === 'ready'); if (x) put(x.id, { playing: true }); else say('No track is ready yet.') }
  function goLater() { const t = deck.track; if (t && waiting()) { S.skipped.add(t.id); next() } else say('This is the only one left.') }

  // ---- Return: the answer to what is on the display ----
  /** He chose a track in the list, and it stands still. */
  const chosenOnly = () => S.focus === 'crate' && S.view === 'track' && !!deck.track && !deck.on && !S.lines && S.phase === 'listen'
  const beside = (t) => Math.abs(t.grid.ms) > 5 && (S.guided || !!S.lines)
  function enter() {
    const t = deck.track
    if (S.view === 'music' && !app.added) return app.scan ? undefined : app.addFolder()
    // While the stick is written, Return never stops it.
    if (S.view === 'stick') { const does = stick.does(); if (does) does.f(); else if (t) show('track'); return }
    if (S.view !== 'track' || !t) { const w = waiting(); return w ? put(w.id, { guided: true, playing: true }) : newest() }
    if (chosenOnly()) return put(t.id, { playing: true })
    // Lines beside the kick are never accepted in silence. The second Return keeps them.
    if (beside(t) && !S.asked) { if (!S.lines) setLines(true); S.asked = true; S.phase = 'listen'; message(`The red line is ${far(t)} the kick. Is that right?`); return draw() }
    if (!S.guided) return next()
    // The start is right. Now the place after the break, because the app isn't sure of that one.
    if (t.why === 'turn' && S.place === 0 && !S.answered.has(1) && S.phase !== 'count') { S.answered.add(0); return look(1) }
    if (!t.checked) app.confirm(t.id)
    next()
  }

  // ---- Tapping ----
  // A tap on a track that needs you moves the red line at once. A track that the app is sure of is safer: the first tap only makes
  // a mark, and the second tap on the same beat of the bar moves the line. So one T, for example of "The ...", never changes a good track.
  function tap() {
    const t = deck.track
    pulse(tapKey)
    if (!t || S.view !== 'track') return
    if (S.lines) setLines(false)
    if (S.keys) pickKey(null)
    focus('machine')
    const on = deck.on, at = deck.at(), beat = on ? beatOfTap(at) : Math.round(at)
    // The first beat moves with the new sound. A tap before it is about the old count.
    if (on && S.place === 1 && reachNow() === 'here' && beat < places(t)[1].beat) return message('That was before the change. Tap when everything comes in.')
    let g = S.group
    if (!g || g.id !== t.id || g.place !== S.place) { g = S.group = newGroup(t, S.place, !S.guided); S.reach = null }
    // Standing still, a tap means the beat under the needle. On a track that the app is sure of, it asks once more.
    if (!on && g.quiet && !g.sure && g.taps.at(-1) !== beat) { g.taps = [beat]; message('Nothing is changed yet. Tap once more, and the first beat is here.'); return draw() }
    const what = addTap(g, beat, !on)
    if (S.reach === null) S.reach = reachNow()
    settle(t, what)
  }
  /** Whole track, unless you already gave an answer at another place of this track. */
  function reachNow() { const i = S.place ?? 1; if ([...S.answered].some((k) => k < i)) return 'here'; if (S.answered.has(1) && i === 0) return 'before'; return 'whole' }
  function settle(t, what) {
    const g = S.group, at = g.sure ?? (what === 'first' ? { beat: g.taps[0], tempo: g.base.tempo } : null)
    const base = at && at.tempo !== g.base.tempo ? { ...copy(g.base), tempo: at.tempo } : g.base
    if (!g.quiet || g.sure) grid(t, g, at ? gridOf(t, base, at.beat, S.reach, S.place, places(t)[1].beat) : copy(g.base), at && Math.abs(base.ms) <= 5 ? true : g.was)
    const same = g.taps.length, sure = what === 'sure' || what === 'faster'
    if (what === 'first') { message(g.quiet ? '1 tap. Nothing is changed yet. Tap on the next first beat too.' : '1 tap. Tap on the next first beat too.'); S.phase = 'listen' }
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
  function setReach(to) { const g = S.group, t = deck.track; if (!g || g.id !== t?.id || !g.sure && (g.quiet || g.taps.length !== 1)) return; S.reach = to === 'whole' ? 'whole' : reachNow() === 'before' ? 'before' : 'here'; settle(t, g.sure ? 'sure' : 'first') }
  const beats = (k) => k * 60000 / deck.track.bpm * (deck.half && !deck.track.mine ? 2 : 1)

  // ---- After the answer: the other place, then the next track ----
  function look(i) {
    const t = deck.track, asks = t.why === 'turn' && i === 1, loop = around(t, i, asks ? 4 : 8), from = Math.max(0, places(t)[i].beat - 4)
    Object.assign(S, { place: i, group: null, reach: null, phase: asks ? 'listen' : 'look', until: performance.now() + beats(8) })
    deck.start(t.id, asks ? loop[0] : from, loop)
    message(asks ? 'After the break. Is light 1 right here? If not, tap.' : `Now ${PLACE[i]}. Wrong here? Tap. If not, do nothing.`); draw()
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
    if (beside(deck.track)) return enter()
    if (deck.track.mine) { S.phase = 'listen'; message('Set. Listen as long as you want.'); draw(); return }
    S.phase = 'count'; S.until = performance.now() + COUNTDOWN; draw()
  }
  function stopCount() { if (S.phase !== 'count') return false; S.phase = 'listen'; message('Stopped. Return goes to the next track.'); draw(); return true }

  // ---- Lines in milliseconds, against one big kick ----
  function setLines(on) {
    const t = deck.track
    S.asked = false
    if (on && !t) return
    if (on) { const played = deck.on; S.view = 'track'; if (deck.on) deck.stop(); S.phase = 'listen'; S.keys = null; S.lines = { id: t.id, base: copy(t.grid), was: t.checked, played, push: 0, last: 0, kept: false, beat: places(t)[S.place ?? 1].beat + 8 }; message('Turn the wheel until the red line clicks onto the kick.') }
    else { S.lines = null; if (t) opening(t) }
    draw()
  }
  const far = (t) => `${n(Math.abs(Math.round(t.grid.ms * 10) / 10))} ms ${t.grid.ms > 0 ? 'after' : 'before'}`
  /**
   * The kick is a strong stop. Lines that come to it or pass it stay on it, however fast the turn was. Only 40 ms more in one movement
   * (two thirds of a turn) leaves it. A scroll wheel and the arrow keys leave it after a short pause.
   */
  const LEAVE = 40
  function moveLines(ms, { key = false, repeat = false, scrolled = false } = {}) {
    const L = S.lines, t = deck.track, old = t.grid.ms, now = performance.now()
    if (now - L.last > 300) { L.push = 0; L.landed = false }
    L.last = now
    let to = old + ms
    if (old === 0) {
      if (key ? repeat || L.landed : scrolled && L.landed) return
      if (!key) { L.push += ms; if (Math.abs(L.push) < LEAVE) return; to = 5 * Math.sign(L.push) }
    } else if (to * old <= 0 || !key && Math.abs(to) < 5) to = 0
    to = Math.max(-90, Math.min(90, Math.round(to * 10) / 10)); L.push = 0
    if (to === old) return
    if (S.phase !== 'listen' || S.asked) { S.phase = 'listen'; S.asked = false; draw() }
    lineTo(to)
    if (to === 0) { L.landed = true; big.stop(); if (S.guided && !held) land() }
  }
  /** Beside the kick, the track still needs you. */
  function lineTo(to) {
    const L = S.lines, t = deck.track
    grid(t, L, nudge(L.base, to - L.base.ms), L.was || Math.abs(to) <= 5, 'Lines moved')
    message(to === 0 ? 'On the kick.' : `The red line is ${far(t)} the kick.`); dirty = true
  }
  function onKick() { S.asked = false; lineTo(0); if (S.guided) land(); draw() }
  const land = () => { S.phase = 'set'; S.until = performance.now() + 700 }

  function tempo(by) {
    const t = deck.track; if (!t) return
    const to = t.grid.tempo * by
    if (to < .5 || to > 2) return say(by > 1 ? 'It is already twice as fast.' : 'It is already half as fast.')
    app.setTempo(t.id, to); S.group = null; message(`${bpmOf(t)} BPM. The lights run ${by > 1 ? 'twice' : 'half'} as fast.`)
    if (S.guided) { S.phase = 'set'; S.answered.add(0); S.answered.add(1); S.until = performance.now() + beats(4) }
    draw()
  }
  function undo() {
    const label = app.canUndo
    if (!label) return say('There is nothing to undo.')
    const u = app.undo(), t = u.id !== undefined ? app.track(u.id) : null
    say(`Undone: ${label.toLowerCase()}${t ? `, “${t.title}”` : ''}.`)
    S.asked = false; S.group = null; S.reach = null; S.answered.clear(); if (S.phase !== 'listen') S.phase = 'listen'
    if (t && !/^(Key|Correction)/.test(label)) { if (t.id !== deck.track?.id || S.view !== 'track') put(t.id, { guided: app.needs(t) }); else { S.guided = app.needs(t); if (S.lines) { setLines(true) } else opening(t) } }
    tracks.fill(); draw()
  }

  // ---- Playing, jumping, and the wheel ----
  function toggle() {
    const t = deck.track
    if (!t) return
    if (S.view !== 'track') show('track')
    focus('machine')
    if (S.lines) setLines(false)
    if (deck.on) { deck.stop(); if (S.phase !== 'listen') S.phase = 'listen'; message('Turn the wheel, and tap at the first beat.') }
    else { const loop = S.guided && S.place !== null ? around(t, S.place) : null; deck.start(t.id, deck.at() >= t.beats - 1 ? 0 : deck.at(), loop); opening(t) }
    draw()
  }
  function slower() { deck.setHalf(!deck.half); draw() }
  /** To the start, after the break, the end, and round again. */
  function jump(to = null) {
    const t = deck.track; if (!t || S.view !== 'track') return
    if (S.lines) setLines(false)
    const i = to ?? ((S.place ?? 2) + 1) % 3, loop = around(t, i); S.place = i; S.group = null; S.reach = null; S.phase = 'listen'
    if (deck.on) deck.start(t.id, loop[0], S.guided ? loop : null); else deck.to(places(t)[i].beat)
    draw()
  }
  function grab() { stopCount(); held = { was: deck.on && S.wheel === 'music' && !S.lines, a: 0 }; if (held.was) deck.stop() }
  function release() { const h = held; held = null; if (!h || !deck.track) return false; if (h.was) { const t = deck.track, b = deck.at(), loop = S.guided && S.place !== null ? around(t, S.place) : null; deck.start(t.id, b, loop); draw(); return true } if (S.lines && deck.track.grid.ms === 0 && S.lines.kept) { if (S.guided) land(); return true } return false }
  let steps = 0
  function turn(by, scrolled = false) {
    const t = deck.track
    if (S.phase === 'count') stopCount()
    if (S.lines) return moveLines(by / (2 * Math.PI) * 60, { scrolled })
    if (S.wheel === 'tracks' || !t) { steps += by / (2 * Math.PI) * 15; const k = Math.trunc(steps); if (k) { steps -= k; tracks.pick(tracks.at + k, false, true) } return }
    if (S.view !== 'track') show('track')
    deck.to(deck.at() + by / (2 * Math.PI) * 4 / t.grid.tempo); if (!deck.on) outside(); dirty = true
  }
  /** Far from the place where the machine began: your taps are about the place where you are. */
  function outside() { const t = deck.track, b = deck.at(), i = S.place; if (i !== null && Math.abs(places(t)[i].beat - b) > 40) { S.place = near(t, b); S.group = null; S.reach = null; labels() } }
  const near = (t, b) => { const p = places(t); return b < p[1].beat - 24 ? 0 : b < (p[1].beat + p[2].beat) / 2 ? 1 : 2 }
  function follow() { const t = deck.track; return t && !S.lines && (S.wheel === 'music' || deck.on) && !(held && S.wheel === 'tracks') ? angleAt(t.grid, deck.at() - late(t)) : null }
  const late = (t) => t.grid.ms * t.bpm / 60000
  let hand = null
  run.addEventListener('pointerdown', (e) => { if (e.button || !deck.track) return; run.setPointerCapture(e.pointerId); focus('machine'); grab(); hand = pointer(e, run).x })
  run.addEventListener('pointermove', (e) => { if (hand === null || !deck.track) return; const x = pointer(e, run).x, d = x - hand; hand = x; if (S.lines) moveLines(d / 940 * 60000 / deck.track.bpm); else { deck.to(deck.at() - d / PER); outside(); dirty = true } })
  for (const end of ['pointerup', 'pointercancel']) run.addEventListener(end, () => { if (hand !== null) { hand = null; release() } })
  overview.addEventListener('pointerdown', (e) => { const t = deck.track; if (!t) return; stopCount(); if (S.lines) setLines(false); const b = Math.round(pointer(e, overview).x / 1040 * t.beats); if (deck.on) deck.start(t.id, b); else deck.to(b); S.place = near(t, b); S.group = null; S.reach = null; if (S.phase !== 'listen') S.phase = 'listen'; dirty = true; draw() })

  // ---- The key of the track ----
  function pickKey(what) { const t = deck.track; if (what && !t) return; S.keys = what && !keyKnown(t) ? 'all' : what; if (what) stopCount(); draw() }
  function setKey(k) { const t = deck.track; app.setKey(t.id, k); pickKey(null); message(`The key is ${k} now, ${keyName(k)}.`) }
  function drawPicker(t) {
    picker.hidden = !S.keys; picker.className = `picker ${S.keys ?? ''}`
    if (!S.keys) return
    const one = (k, i) => el('button', { type: 'button', className: 'pick', aria: { pressed: String(keyKnown(t) && k === keyOf(t)) }, onclick: () => setKey(k) }, el('b', { textContent: k }), S.keys === 'likely' ? el('span', { textContent: `${keyName(k)}${i ? '' : ', the app’s answer'}` }) : el('span', { textContent: keyName(k) }))
    picker.replaceChildren(...(S.keys === 'likely' ? likelyKeys(t.key.heard) : allKeys).map(one), S.keys === 'likely' ? soft('All 24', () => pickKey('all')) : soft(t.mine ? 'Close' : 'Back', () => pickKey(t.mine ? null : 'likely')))
  }

  // ---- The playlist keys ----
  // They mean the row that is lit in the list, and that is the track on the machine. With several rows chosen they mean all of them.
  const forTrack = () => S.view === 'track' ? tracks.selected() : []
  const called = (ids) => ids.length === 1 ? `“${app.track(ids[0]).title}” is` : `${ids.length} tracks are`
  function slot(i) {
    const p = app.playlists[i], ids = forTrack()
    if (!p) { S.naming = i; drawSlots(); return }
    if (S.view === 'stick' && app.stick.state === 'ready') return stick.choose(p.id)
    if (!ids.length) { tracks.open_(p.id); return }
    if (ids.every((id) => p.ids.includes(id))) { app.takeFrom(p.id, ids); say(`${called(ids)} out of “${p.name}”.`) } else { app.addTo(p.id, ids); say(`${called(ids)} in “${p.name}”.`) }
  }
  let slotsNow = ''
  function drawSlots() {
    if (S.naming !== null && slots.querySelector('input')) return
    const ids = forTrack(), choosing = S.view === 'stick' && app.stick.state === 'ready', lit = (p) => choosing ? !app.stick.all && app.stick.chosen.has(p.id) : ids.length > 0 && ids.every((id) => p.ids.includes(id))
    // The keys are only built again when something on them changed.
    const now = JSON.stringify([S.naming, choosing, ids.length > 0, app.playlists.slice(0, 8).map((p) => [p.id, p.name, p.ids.length, lit(p)])])
    if (now === slotsNow && slots.children.length) return
    slotsNow = now
    slots.replaceChildren(...Array.from({ length: 8 }, (_, i) => {
      const p = app.playlists[i]
      if (!p && S.naming === i) {
        const finish = (ok) => { if (S.naming !== i) return; S.naming = null; const made = ok ? input.value.trim() || 'New playlist' : null, into = forTrack(); slots.replaceChildren(); if (made) { app.newList(made, into); say(into.length ? `“${made}” is made. ${called(into)} in it.` : `“${made}” is made.`) } drawSlots() }
        const input = el('input', { type: 'text', maxLength: 60, placeholder: 'Name', spellcheck: false, aria: { label: 'Name of the new playlist' }, onblur: () => finish(!!input.value.trim()), onkeydown: (e) => { if (e.key === 'Enter' || e.key === 'Escape') { finish(e.key === 'Enter'); e.stopPropagation() } } })
        setTimeout(() => input.focus())
        return el('div', { className: 'key slot naming' }, el('i', { className: 'num', textContent: i + 1 }), input)
      }
      const does = p && (choosing ? `${p.name}: on the stick, or not` : ids.length ? `${p.name}: put this track in, or take it out` : `Open “${p.name}”`)
      const k = el('button', { type: 'button', className: `key slot${p ? '' : ' free'}`, title: does ?? 'Make a new playlist', aria: { pressed: String(!!p && lit(p)) }, data: { drop: p ? 'list' : 'new', list: p?.id }, onclick: (e) => { if (p && e.detail === 2) { if (ids.length) { app.undo(); news.hidden = true } if (!choosing) tracks.open_(p.id) } else if (e.detail < 2 || !p) slot(i) } }, el('i', { className: 'num', textContent: i + 1 }), el('i', { className: 'lit' }), el('b', { textContent: p ? p.name : i === app.playlists.length ? '+ New playlist' : '+' }))
      return p ? el('div', { className: 'slotbox' }, k, el('button', { type: 'button', className: 'corner', textContent: n(p.ids.length), title: `Open “${p.name}”`, aria: { label: `Open ${p.name}` }, onclick: () => tracks.open_(p.id) })) : k
    }))
  }

  // ---- Dragging tracks ----
  function drag(e, ids, label, inlist) {
    stopDrag?.()
    const x0 = e.clientX, y0 = e.clientY; let ghost = null, over = null, own = false
    const move = (m) => {
      if (!m.buttons) return up({ type: 'pointercancel' }) // the button was let go outside
      if (!ghost) { if (Math.hypot(m.clientX - x0, m.clientY - y0) < 6) return; ghost = el('div', { className: 'ghost', textContent: label }); document.body.append(ghost); win.classList.add('dragging') }
      ghost.style.transform = `translate(${m.clientX + 12}px, ${m.clientY + 10}px)`
      const hit = document.elementFromPoint(m.clientX, m.clientY), to = hit?.closest('[data-drop]') ?? null
      own = inlist.over(m.clientX, m.clientY, hit)
      if (to !== over) { over?.classList.remove('over'); over = to; over?.classList.add('over') }
    }
    const up = (m) => {
      stopDrag = null
      removeEventListener('pointermove', move); removeEventListener('pointerup', up); removeEventListener('pointercancel', up); ghost?.remove(); win.classList.remove('dragging'); over?.classList.remove('over')
      if (m.type === 'pointercancel') return inlist.none()
      if (!ghost) return inlist.click()
      if (own) return inlist.drop()
      inlist.none()
      const kind = over?.dataset.drop
      if (kind === 'machine') put(ids[0], { playing: true })
      else if (kind === 'list') { const p = app.playlist(over.dataset.list), fresh = app.addTo(p.id, ids); say(fresh ? `${fresh === 1 ? '1 track is' : `${fresh} tracks are`} now in “${p.name}”.` : `Already in “${p.name}”.`) }
      else if (kind === 'new') { const p = app.newList('New playlist', ids); say('New playlist made. Click its name to change it.'); tracks.open_(p.id) }
    }
    addEventListener('pointermove', move); addEventListener('pointerup', up); addEventListener('pointercancel', up)
    stopDrag = () => up({ type: 'pointercancel' })
  }

  // ---- The pages of the display ----
  // Each part is built once. While the analysis runs, only the words change: four times a second a new button would lose slow clicks.
  const M = { head: el('h2'), text: el('p'), add: soft('Add a folder', () => app.addFolder(), { className: 'soft strong huge' }), pause: soft('Pause', () => app.pause()), start: soft('', () => put(waiting().id, { guided: true, playing: true }), { className: 'soft strong' }), broken: el('p', { className: 'small2' }), found: el('p') }
  M.how = el('div', {}, el('p', { textContent: '1. In rekordbox: File > Export Collection in xml format.' }), el('p', { textContent: '2. Choose that file here.' }), el('p', { textContent: 'It brings your playlists. The tracks must be in a folder that you added.' }), soft('Choose the file', () => app.importRekordbox()))
  M.here = el('div', {}, M.found, el('p', { textContent: 'A track is found when its file is in a folder that you added.' }))
  music.append(el('div', { className: 'left' }, M.head, M.text, M.add, el('div', { className: 'softs' }, M.pause, M.start), M.broken), el('div', { className: 'other' }, el('h3', { textContent: 'Bring my rekordbox playlists' }), M.how, M.here))
  function drawMusic() {
    const s = app.scan, w = app.work, lists = app.imported, need = app.todo.length, empty = !s && !app.added, counting = !!s && !s.done
    write(M.head, empty ? 'Your music goes in here' : counting ? `${n(s.files)} files` : w.running ? `${n(w.done)} of ${n(w.total)} tracks are ready` : `${n(app.tracks.length)} tracks are ready`)
    write(M.text, empty ? 'Choose a folder, or drop one on this window. The files stay where they are.' : counting ? `Counting the files in ${s.folder}. Then the app finds the beats, the first beat and the key by itself.`
      : !w.running ? 'New files in your folder are added by themselves.' : w.paused ? 'Paused. The tracks that are ready can be used.' : `About ${tracks.left()} left. You can play the ready ones now, or close the window. The work goes on.`)
    M.add.hidden = !empty; M.pause.hidden = empty || counting || !w.running; write(M.pause, w.paused ? 'Go on' : 'Pause')
    M.start.hidden = empty || counting || !need; write(M.start, need === 1 ? 'Start with the one that needs you' : `Start with the ${need} that need you`)
    M.broken.hidden = !s || counting; if (s && !counting) write(M.broken, `${s.copies} double files are left out. ${s.broken.length} files can’t be read: ${s.broken.join(', ')}.`)
    M.how.hidden = !!lists; M.here.hidden = !lists; if (lists) write(M.found, `${lists.playlists} playlists are here, on the keys below. ${lists.missing} of their tracks weren’t found.`)
  }
  const N = { head: el('h2'), text: el('p'), start: soft('', () => { const w = waiting(); if (w) put(w.id, { guided: true, playing: true }); else newest() }, { className: 'soft strong' }) }
  done.append(el('div', { className: 'left' }, N.head, N.text, el('div', { className: 'softs' }, N.start, soft('Write a stick', () => show('stick')))))
  function drawDone() {
    const left = app.todo.length
    write(N.head, left ? `${left} ${left === 1 ? 'track needs' : 'tracks need'} you` : 'Nothing needs you any more')
    write(N.text, left ? 'The app isn’t sure of their first beat.' : `${n(app.tracks.filter((t) => t.state === 'ready').length)} tracks are ready to play. If you hear a wrong first beat in one of them, tap.`)
    write(N.start, left ? 'Start' : 'Listen to the newest tracks')
  }

  function labels() {
    const t = deck.track, set = (k, main, small = '') => { write(k.children[0], main); write(k.children[1], small) }, shown = S.view === 'track' && !!t
    let works = true
    if (S.view === 'music' && !app.added) { works = !app.scan; set(right, app.scan ? 'Counting' : 'Add a folder') }
    else if (S.view === 'stick') { const does = stick.does(); if (does) set(right, does.words, does.small); else if (t) set(right, 'Back to the track', t.title); else { works = false; set(right, app.stick.state === 'writing' ? 'Writing' : 'Write') } }
    else if (!shown) set(right, app.todo.length ? 'Start' : 'Newest tracks', app.todo.length ? need(app.todo.length) : 'Nothing needs you')
    else if (chosenOnly()) set(right, S.guided && t.why === 'lines' ? 'Look at the lines' : 'Play this track', t.title)
    else if (S.asked) set(right, 'Keep them there', `${far(t)} the kick`)
    else if (S.guided) { const turn = t.why === 'turn' && S.place === 0 && !S.answered.has(1); const fixed = S.group?.sure || t.checked; set(right, fixed && !turn ? 'Next track' : 'It’s right', turn ? 'Then after the break' : '') }
    else set(right, 'Next track')
    right.disabled = !works
    // On the other screens there is nothing to tap on: these keys are off.
    tapKey.disabled = linesKey.disabled = jumpKey.disabled = !shown; slowKey.disabled = !shown || !!t.mine; playKey.disabled = !t; undoKey.disabled = !app.canUndo
    tapKey.querySelector('kbd').hidden = !letterKey('t')
    set(playKey, deck.on ? 'Stop' : 'Play', t && !shown ? t.title : ''); playKey.setAttribute('aria-pressed', String(deck.on))
    slowKey.setAttribute('aria-pressed', String(deck.half)); linesKey.setAttribute('aria-pressed', String(!!S.lines)); set(slowKey, 'Slower', shown && t.mine ? 'not for your file' : ''); set(linesKey, 'Lines', S.lines ? 'with the wheel' : '')
    set(undoKey, 'Undo', app.canUndo ?? '')
    set(jumpKey, 'Jump', shown ? `to ${PLACE[((S.place ?? 2) + 1) % 3]}` : '')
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
      keyKey.firstChild.textContent = !keyKnown(t) ? 'Key' : `${keyOf(t)}${keySure(t) ? '' : '?'}`; keyKey.lastChild.textContent = keyKnown(t) ? keyName(keyOf(t)) : 'Not known'; keyKey.setAttribute('aria-expanded', String(!!S.keys))
      const all = tracks.tab === 'need' ? tracks.items : app.tracks.filter((x) => app.needs(x) || x.id === t.id)
      queue.parentNode.hidden = !S.guided; queue.textContent = all.length > 1 ? `${all.length} left` : 'The last one'
      why.textContent = t.mine ? 'Your own track' : S.guided ? { one: 'Two beats fit equally well', pickup: 'It starts with a few beats before the first bar', turn: 'The first beat seems to move after the break', lines: 'The lines are beside the kick', tempo: 'It could also be twice as fast' }[t.why] ?? '' : ''
      const g = S.group, some = g && g.id === t.id && (g.sure || !g.quiet && g.taps.length === 1) && !S.lines
      reach.hidden = !some || S.phase === 'count'
      if (some) { reach.children[1].textContent = reachNow() === 'before' ? 'Before the break' : 'From here on'; [...reach.children].forEach((b, i) => b.setAttribute('aria-pressed', String((S.reach === 'whole') === !i))) }
      count.hidden = S.phase !== 'count'; fix.hidden = !S.asked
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
  const side = (dir, small) => (e) => { const t = deck.track; if (!t || S.view !== 'track') return false; if (S.lines) moveLines(dir * (small ? 1 : 5), { key: true, repeat: e.repeat }); else if (deck.on) deck.to(deck.at() + dir * barLength(t.grid)); else { deck.to(Math.round(deck.at()) + dir); outside() } dirty = true; return true }
  const step = (d) => () => { focus('crate'); tracks.pick(tracks.at + d) }
  /** In the search field, Return and the arrows work for the list below it. */
  const inField = (f) => (e) => { if (e.target !== tracks.field) return false; tracks.field.blur(); f() }
  const playFound = () => { const t = tracks.chosen ?? tracks.items[0]; if (!t) return; if (deck.on && t.id === deck.track?.id) focus('machine'); else put(t.id, { playing: true }) }
  // Any key stops the countdown. Return goes on at once.
  addEventListener('keydown', (e) => { if (!win.hidden && S.phase === 'count' && !['Enter', 'Shift', 'Meta', 'Control', 'Alt'].includes(e.key)) stopCount() }, true)

  // Letters search. Only four of them are keys, and only while you see the waveform and work on this track. T also works in the list while it
  // plays: then you hear a wrong first beat and tap at once. When one of the four turns out to be the beginning of a word, what it did
  // is taken back, and the search begins with the whole word: "the" searches for "the".
  function letterKey(k) {
    if (S.view !== 'track' || !deck.track || S.keys) return null
    if (k === 't') return S.focus === 'machine' || deck.on ? tap : null
    if (S.focus !== 'machine') return null
    return k === 'l' ? does(linesKey, () => setLines(!S.lines)) : k === 's' && !deck.track.mine ? does(slowKey, slower) : k === 'n' ? () => { if (S.guided) goLater(); else next() } : null
  }
  /** Takes the last tap back, when it was the only one. */
  function untap() { const g = S.group; if (!g || g.taps.length !== 1) return; if (g.kept) app.undo(); S.group = null; S.reach = null }
  addEventListener('keydown', (e) => {
    if (win.hidden || e.metaKey || e.ctrlKey || e.altKey || !/^\p{L}$/u.test(e.key) || e.target.closest?.('input, textarea, select')) return
    e.preventDefault(); if (e.repeat) return
    const k = e.key.toLowerCase(), f = letterKey(k), now = performance.now()
    if (now - typed.at > 1200 || typed.word.endsWith(k)) typed = { word: '', at: 0, back: [] }
    typed.word += k; typed.at = now
    if (f) { f(); if (k === 't') typed.back.push(untap); if (k === 's') typed.back.push(() => { deck.setHalf(!deck.half) }); return }
    const { word, back } = typed; typed = { word: '', at: 0, back: [] }
    for (const b of back.reverse()) b()
    tracks.typeIn(word)
  })
  keys({
    ' ': () => { if (!playKey.disabled) does(playKey, toggle)() }, Enter: () => { if (!right.disabled) does(right, enter)() }, 'mod+z': does(undoKey, undo),
    ArrowLeft: side(-1), ArrowRight: side(1), 'shift+ArrowLeft': side(-1, true), 'shift+ArrowRight': side(1, true), ArrowUp: step(-1), ArrowDown: step(1), '!ArrowUp': inField(step(-1)), '!ArrowDown': inField(step(1)),
    Backspace: () => { const p = tracks.open, at = tracks.at; if (p && S.focus === 'crate' && at >= 0) { app.takeFrom(p, tracks.selected()); say('Taken out of the playlist. Undo puts it back.'); tracks.pick(at) } },
    '!mod+f': () => tracks.find(), '!Enter': inField(playFound),
    '!Escape': () => {
      if (document.activeElement === tracks.field) { tracks.field.value = ''; tracks.field.oninput(); tracks.field.blur() }
      else if (S.keys) pickKey(null); else if (S.lines) setLines(false); else if (tracks.picked.size) { tracks.chose(); drawSlots() } else if (S.view !== 'track' && deck.track) show('track'); else return false
    },
    // While the keys of music are open, a number never means a playlist.
    ...Object.fromEntries(Array.from({ length: 8 }, (_, i) => [String(i + 1), () => { if (S.keys) { if (S.keys === 'likely' && i < 4) setKey(likelyKeys(deck.track.key.heard)[i]); return } const k = slots.children[i]; pulse(k.querySelector('.key') ?? k); slot(i) }])),
  })

  // ---- The app tells what changed ----
  app.on((what, more) => {
    if (what === 'theme') { dirty = true; return }
    if (what === 'size') { seen.size = true; draw(); return }
    if (what === 'scene') return
    if (what === 'work') { ring(); tracks.foot(); if (S.view === 'music') drawMusic(); if (S.view === 'done') drawDone(); if (more?.ids) tracks.fill(); labels(); return }
    if (what === 'scan') { if (S.view === 'music' || !deck.track) show('music'); tracks.foot(); labels(); return }
    if (what === 'stick') { if (app.stick.state !== seen.stick) { seen.stick = app.stick.state; if (app.stick.state === 'check') stick.reset(); if (['check', 'pulled'].includes(app.stick.state) && !deck.on && !S.lines && !S.group) S.view = 'stick'; draw() } else { stick.draw(); if (S.view === 'stick') { drawSlots(); labels() } } return }
    if (what === 'play') { tracks.rows.redraw(); labels(); dirty = true; return }
    if (what === 'undo') return labels()
    if (what === 'tracks' || what === 'lists' || what === 'grid' || what === 'key') { tracks.fill(); draw() }
  })

  function frame(time_) {
    const dt = Math.min(60, time_ - before), t = deck.track; before = time_
    big.frame(dt)
    if (S.phase !== 'listen' && S.view === 'track' && t && !held && !win.hidden) goOn(time_)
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

  /** Everything that a hand began: a drag, a turn, a pull. It ends here and changes nothing. */
  function letGo() { stopDrag?.(); held = null; hand = null; steps = 0; typed = { word: '', at: 0, back: [] }; big.cancel(); stick.cancel(); tracks.cancel() }
  return {
    frame,
    moment(name) {
      letGo(); clearTimeout(newsTimer)
      deck.half = false; deck.stop(); app.playing = { id: null, on: false, beat: 0, loop: null }
      Object.assign(S, { view: 'music', guided: false, place: null, answered: new Set(), phase: 'listen', group: null, reach: null, lines: null, keys: null, skipped: new Set(), naming: null, asked: false }); seen = { stick: app.stick.state }; news.hidden = true; stick.reset(); tracks.sort = 'new'
      slots.replaceChildren(); focus('machine')
      tracks.go(name === 'doubt' ? 'need' : 'all')
      if (name === 'doubt') put(SAMPLE.one, { guided: true, playing: true })
      else if (name === 'key') put(SAMPLE.key, { playing: true })
      else if (name === 'list') { put(tracks.items[0].id, { list: true }) }
      else if (name === 'playlist') { const p = app.playlists[0]; tracks.open_(p.id); put(p.ids[0], { playing: true }) }
      else if (['write', 'full', 'pulled', 'back'].includes(name)) show('stick')
      draw()
    },
    own(id) { letGo(); tracks.go('need'); put(id, { guided: true, playing: true }) },
  }
}

stage({
  name: 'Tap', line: 'A small machine. You listen, and tap the first beat.', mount,
  tries: {
    empty: 'Press “Add a folder”, or drop a folder on the window.',
    adding: 'The files are counted. The double and broken files are named when it is finished.',
    analysing: 'The dots round the wheel show how far it is. Click a ready track and play it meanwhile.',
    list: 'Flip through the tracks with the wheel, the arrow keys or your mouse. Type “hollow engine” and press Return: the app was sure, and it is wrong. Tap on two first beats.',
    doubt: 'Look at the four lights. If light 1 comes on at the wrong beat, press T on the first beat of two bars. Return goes to the next track.',
    key: 'Click on 8B? on the display, then on the right key: 8A.',
    playlist: 'Drag rows to order them. The keys 1 to 8 put the chosen track into a playlist, and take it out again.',
    write: 'Press Write, then pull the stick out before it is finished: drag it to the right, or use the button above.',
    full: 'Everything doesn’t fit. The bar goes past the end. Press playlist keys until it fits.',
    pulled: 'Put the stick back with the button above. It is repaired, and the writing goes on.',
    back: 'Three repairs came home from the player. Undo one.',
  },
})
