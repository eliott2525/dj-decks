// Direction "Column": the waveform falls on the left and never moves. A finger does the rest beside it.
// Every place to touch has `data-do`, and answers when the finger lands. Only the list waits for the release: a finger there can also drag.
import { CRATES, find, fitsFirst, letterOf, nextLetters, tracks } from '../core/library.js'
import { put, Rows } from '../core/list.js'
import { beatsText, clock, percent } from '../core/player.js'
import { el, reach, stage } from '../core/stage.js'
import { Tape, Whole } from '../core/wave.js'

const HOLD = 600, SIZES = [1 / 4, 1 / 2, 1, 2, 4, 8, 16, 32]
// Sorted by what is written big in a row, so that the letters at the edge are those of the titles.
const LISTS = {
  all: { ask: () => ({ sort: 'title' }) },
  fits: { name: 'Fits now', ask: (v) => ({ near: { bpm: v.with.bpm, reach: .05 }, fits: v.with.track, sort: 'title' }) },
  new: { name: 'New', fits: true, ask: () => ({ crate: 'New this week', sort: 'added' }) },
  bpm: { name: 'By BPM', ask: () => ({ sort: 'bpm' }) },
  ...Object.fromEntries(CRATES.slice(1).map((crate) => [crate, { name: crate, fits: true, ask: () => ({ crate, sort: 'title' }) }])),
}
// Find, pressed again, goes through these without a finger on the screen.
const QUICK = ['all', 'fits', 'new', 'bpm']
const clamp = (x, low, high) => Math.max(low, Math.min(high, x))
const many = (n, word) => `${n.toLocaleString('en')} ${word}${n === 1 ? '' : 's'}`

function mount(screen, { player }) {
  const $ = (name, ...inside) => el('div', { className: name }, ...inside), T = (name, words = '') => el('span', { className: name, textContent: words })
  const pad = (does, name, ...inside) => { const e = $(`pad ${name}`, ...inside); e.dataset.do = does; return e }

  // The column
  const tapeCanvas = el('canvas'), wholeCanvas = el('canvas'), column = $('column-left', $('tape', tapeCanvas), $('whole', wholeCanvas))
  column.dataset.do = 'close'

  // The line on top. Time left and the pad in the corner keep their place, whatever is under them.
  const title = T('title'), artist = T('artist'), left = T('time'), leftWord = T('word', 'left'), corner = pad('corner', 'corner', T('', 'Find'))
  const typed = T('typed'), count = T('count'), field = pad('field', 'field', typed, count), clear = pad('clear', 'clear', T('', 'Clear'))
  const chipWords = T(''), chipUnit = T('unit'), chip = pad('leave', 'chip', el('span', { className: 'size' }, chipWords, chipUnit), T('note', 'Leave'), $('lap', el('i')))
  const top = $('above', $('names', title, artist), field, clear, chip, $('left', leftWord, left), corner)

  // The normal screen
  const lamps = [1, 2, 3, 4].map((n) => T('', String(n))), barWords = T('small'), beats = pad('beats', 'beats', $('lamps', lamps), barWords)
  const bpm = T('big'), tempo = T('small'), key = T('big'), lock = T('small')
  const loopWord = T('word'), loopSize = T('size'), loopNote = T('note'), leave = pad('leave', 'leave', T('', 'Leave'))
  const sizes = SIZES.map((n) => { const e = pad('loop', 'size', T('n', beatsText(n)), T('says')); e.dataset.arg = n; return e })
  const why = T('why'), offerWords = T('what'), offer = pad('offer', 'offer', offerWords, why)
  const undo = pad('undo', 'undo', T('', 'Undo')), keep = pad('keep', 'keep', T('', 'Keep'))
  const fix = $('fix', offer, pad('earlier', 'move', T('arrow', '↓'), T('', '1 beat earlier')), pad('later', 'move', T('arrow', '↑'), T('', '1 beat later')), pad('here', 'here', T('', 'This is beat 1')), undo, keep)
  const loop = $('loop', $('state', $('reading', loopWord, loopSize, loopNote), leave, $('lap', el('i'))), $('sizes', sizes), fix)
  const deck = $('deck', $('facts', beats, $('fact', bpm, tempo), $('fact', key, lock)), loop)

  // Searching
  const filters = Object.fromEntries(QUICK.slice(1).map((k) => { const e = pad('list', 'filter', T('', LISTS[k].name)); e.dataset.arg = k; return [k, e] }))
  const crate = pad('crates', 'filter crates', T('', 'Crates')), abc = pad('abc', 'abc', T('', '1 2 3'))
  const rowsBox = $('page'), load = $('load', T('')), rail = $('rail'), nothing = $('nothing'), list = $('list', rowsBox, rail, nothing), letter = $('letter')
  rowsBox.append(load)
  const cell = (c) => { const e = pad('key', 'key', T('', c.toUpperCase())); e.dataset.arg = c; return e }
  const back = () => pad('delete', 'key delete', T('', '×'))
  const faces = {
    letters: $('keys letters', [...'abcdefghijklmnopqrstuvwxyz'].map(cell), back()),
    digits: $('keys digits', [...'1234567890'].map(cell), pad('space', 'key space', T('', 'Next word')), back()),
    crates: $('keys crate-list', CRATES.slice(1).map((c) => { const e = pad('list', 'key', T('', c)); e.dataset.arg = c; return e })),
  }
  const keyboard = $('keyboard', Object.values(faces)), body = $('body', list, letter, keyboard)
  const finder = $('finder', $('filters', Object.values(filters), crate, abc), body)

  screen.append(el('div', { className: 'column' }, column, $('side', top, deck, finder)))
  const root = screen.firstChild
  // The same scale and the same line of now on every player: that is what makes two columns comparable.
  const tape = new Tape(tapeCanvas, { vertical: true, seconds: 6, head: .27, flag: 5.4 }), whole = new Whole(wholeCanvas, { vertical: true }), rows = new Rows(rowsBox)

  // `pos` is the row at the top of the list, with a fraction. `at` is the chosen one.
  const s = { open: false, face: 'letters', list: 'all', text: '', ids: [], at: 0, pos: 0, places: {}, stops: [], next: new Map(), begin: new Map(), glide: null, drag: null, hold: null, hint: 0, armed: 0, runs: 0, fix: null, shown: '' }
  const size = { row: 1, n: 1, few: 1, mm: 4 }

  /** Rows have one height, whether the keyboard covers some of them or not. One more than fits is made, for the fraction. */
  function measure() {
    const css = getComputedStyle(list)
    size.mm = parseFloat(css.getPropertyValue('--mm')); size.n = Number(css.getPropertyValue('--rows')); size.few = Number(css.getPropertyValue('--few'))
    size.row = list.clientHeight / size.n || 1
    rowsBox.style.height = `${size.row * (size.n + 1)}px`; rows.rowMm = size.row / size.mm
  }
  const seen = () => s.face ? size.few : size.n, last = () => Math.max(0, s.ids.length - seen())

  // Finding

  function refresh(v, stay) {
    const { ask } = LISTS[s.list], asked = ask(v)
    s.sort = asked.sort
    s.ids = find({ ...asked, text: s.text })
    // Without letters, what goes with the playing track stands on top.
    if (LISTS[s.list].fits && !s.text) s.ids = fitsFirst(s.ids, v.with)
    s.next = nextLetters(s.text, asked)
    // A letter that can't go on with this word may begin the next one: the space comes by itself.
    s.begin = s.text && !s.text.endsWith(' ') ? nextLetters(`${s.text} `, asked) : s.next
    if (!stay) {
      const near = s.list === 'bpm' ? Math.max(0, s.ids.findIndex((id) => tracks[id].bpm >= v.with.bpm - .05)) : 0
      const place = (!s.text && s.places[s.list]) || { at: s.text ? 0 : near, pos: s.text ? 0 : near - 1 }
      s.at = place.at; s.pos = place.pos
    }
    s.at = clamp(s.at, 0, Math.max(0, s.ids.length - 1)); s.pos = clamp(Math.round(s.pos), 0, last()); s.glide = null; s.hint = 0
    s.stops = []
    if (!s.text && s.ids.length > size.n * 3) s.ids.forEach((id, at) => { if (at < (s.ids.fits ?? 0)) return; const name = letterOf(id, s.sort); if (s.stops.at(-1)?.name !== name) s.stops.push({ name, at }) })
    if (s.stops.some((x) => x.name.length > 3) || s.stops.length < 4) s.stops = []
    paint()
  }
  const keepPlace = () => { if (!s.text) s.places[s.list] = { at: s.at, pos: s.pos } }

  /** What changes with a press, and not with each picture. */
  function paint() {
    root.classList.toggle('finding', s.open)
    root.classList.toggle('railed', s.stops.length > 0)
    put(corner.firstChild, s.open ? 'Close' : 'Find')
    if (!s.open) return
    keyboard.dataset.face = s.face ?? ''
    for (const [name, e] of Object.entries(filters)) e.classList.toggle('on', s.list === name)
    const crated = !QUICK.includes(s.list)
    crate.classList.toggle('on', crated); crate.classList.toggle('open', s.face === 'crates'); put(crate.firstChild, crated ? s.list : 'Crates')
    for (const e of faces.crates.children) e.classList.toggle('on', e.dataset.arg === s.list)
    put(abc.firstChild, s.face === 'letters' ? '1 2 3' : 'A B C')
    // Lit: goes on with this word, or begins the next one. Without a box: leads to no track.
    for (const e of keyboard.querySelectorAll('[data-do="key"]')) {
      e.toggleAttribute('data-dead', !s.next.has(e.dataset.arg) && !s.begin.has(e.dataset.arg))
    }
    for (const e of keyboard.querySelectorAll('.delete')) e.toggleAttribute('data-dead', !s.text)
    keyboard.querySelector('.space').toggleAttribute('data-dead', !s.text || s.text.endsWith(' ') || s.ids.length < 2)
    root.classList.toggle('typing', s.text !== '')
    put(typed, s.text ? s.text.toUpperCase().replace(/ $/, '_') : 'Type a name'); put(count, s.face && s.ids.length > size.few && s.ids.length <= size.n ? `${size.few} of ${s.ids.length}` : `${s.ids.fits ? `${s.ids.fits} fit, ` : ''}${many(s.ids.length, 'track')}`)
    nothing.classList.toggle('on', !s.ids.length)
    if (!s.ids.length) put(nothing, s.list === 'all' ? 'No track with this name.' : `No track here. ${LISTS[s.list].name} is on. Tap it to look in all tracks.`)
    const fit = Math.max(2, Math.floor(rail.clientHeight / size.mm / 5)), each = Math.ceil(s.stops.length / fit), marks = s.stops.filter((_, i) => i % each === 0)
    if (rail.children.length !== marks.length || marks.some((x, i) => rail.children[i].textContent !== x.name)) rail.replaceChildren(...marks.map((x) => T('', x.name)))
    // The keyboard covers the lower ones: none of them may be cut in half.
    ;[...rail.children].forEach((e) => { e.style.visibility = s.face && e.offsetTop + e.offsetHeight > size.few * size.row ? 'hidden' : '' })
    s.shown = ''
  }
  function face(name) { s.face = name; s.pos = clamp(s.pos, 0, last()); paint() }

  function open(name, v) {
    s.open = true; s.face = name; s.fix = null; s.drag = null
    root.classList.add('finding'); measure(); refresh(v, s.ids.length > 0)
  }
  function shut() {
    if (s.open) keepPlace()
    // The loop pads come where the letters were. A finger that still types must not set a loop, so they wait a moment.
    if (s.open) s.armed = performance.now() + 400
    s.open = false; s.hold = s.drag = s.glide = s.fix = null; s.hint = 0
    paint()
  }
  function type(text, v) {
    if (!s.text) keepPlace()
    s.text = text; refresh(v)
  }
  function choose(name, v) { keepPlace(); s.list = s.list === name ? 'all' : name; s.face = null; refresh(v) }

  function take(v) {
    if (!s.ids.length || s.ids[s.at] === v.track.id) return
    player.load(s.ids[s.at])
    shut(); s.text = ''; s.ids = []
  }
  /** The start of a press on Load. While a track plays it must last. */
  function press(by, t) { s.hint = 0; s.hold = { by, from: t } }
  function release(v) {
    if (!s.hold) return
    s.hold = null
    if (v.playing) s.hint = performance.now() + 2600; else take(v)
  }

  // The list under the finger

  const onLoad = (e) => e.target.closest('.load')
  /** The place of the list that is drawn. Beyond its ends it follows the finger less. */
  const soft = (pos) => pos < 0 ? pos * .35 : pos > last() ? last() + (pos - last()) * .35 : pos
  function jumpTo(y) {
    const box = rail.getBoundingClientRect(), stop = s.stops[clamp(Math.floor((y - box.top) / box.height * s.stops.length), 0, s.stops.length - 1)]
    if (s.face) face(null)
    s.at = stop.at; s.pos = clamp(stop.at, 0, last()); s.glide = null; s.runs = performance.now() + 500; put(letter, stop.name); s.shown = ''
  }
  list.addEventListener('pointerdown', (e) => {
    const t = performance.now(), v = player.view()
    if (s.drag) return
    list.setPointerCapture(e.pointerId)
    if (e.target.closest('.rail')) { s.drag = { id: e.pointerId, rail: true }; rail.classList.add('down'); jumpTo(e.clientY); return }
    const y = e.clientY - list.getBoundingClientRect().top, running = Boolean(s.glide && Math.abs(s.glide.to - s.pos) > .25)
    s.glide = null
    s.drag = { id: e.pointerId, y: e.clientY, pos: s.pos, trail: [], row: Math.floor(y / size.row + s.pos), running }
    if (running) return
    if (onLoad(e)) { if (s.ids[s.at] !== v.track.id) { s.drag.load = true; load.classList.add('down'); press('finger', t) } }
    s.shown = ''
  })
  list.addEventListener('pointermove', (e) => {
    const d = s.drag
    if (d?.id !== e.pointerId) return
    if (d.rail) { jumpTo(e.clientY); return }
    if (!d.moved) {
      if (Math.abs(e.clientY - d.y) < 2 * size.mm) return
      d.moved = true; d.y = e.clientY; s.hold = null; load.classList.remove('down')
      if (s.face) { face(null); d.pos = s.pos }
    }
    s.pos = soft(d.pos - (e.clientY - d.y) / size.row); s.shown = ''
    d.trail.push([e.timeStamp, s.pos]); while (d.trail.length > 2 && e.timeStamp - d.trail[0][0] > 90) d.trail.shift()
  })
  const lift = (e) => {
    const d = s.drag
    if (d?.id !== e.pointerId) return
    s.drag = null; s.shown = ''; rail.classList.remove('down'); load.classList.remove('down')
    if (d.rail) return
    if (d.moved) {
      const [from, to] = [d.trail[0], d.trail.at(-1)], fresh = from && e.timeStamp - to[0] < 60 && to[0] > from[0], speed = fresh ? (to[1] - from[1]) / (to[0] - from[0]) : 0
      // It goes on by itself, gets slower, and stops with a whole row at the top.
      const tau = Math.abs(speed) > .002 ? 340 : 90
      s.glide = { from: s.pos, to: clamp(Math.round(s.pos + speed * tau), 0, last()), tau, t: performance.now() }
    } else if (e.type === 'pointercancel') s.hold = null
    else if (d.load) release(player.view())
    else if (!d.running && s.ids[d.row] !== undefined) { s.at = d.row; s.hint = 0 }
    // A list that was stopped, or caught at the very end of its way, still ends on a whole row.
    if (!d.moved && s.pos % 1) s.glide = { from: s.pos, to: clamp(Math.round(s.pos), 0, last()), tau: 90, t: performance.now() }
  }
  list.addEventListener('pointerup', lift); list.addEventListener('pointercancel', lift)

  // The pads

  const change = (by) => { s.fix.steps.push({ shift: player.barShift, fixed: player.fixed }); by() }
  const does = {
    corner: (v) => s.open ? shut() : open(s.text && s.ids.length <= size.n ? null : 'letters', v),
    close: () => shut(),
    field: () => face('letters'),
    clear: (v) => { s.text = ''; s.face = 'letters'; refresh(v) },
    key: (v, c) => type(s.text + (!s.next.has(c) && s.text && !s.text.endsWith(' ') ? ' ' : '') + c, v),
    delete: (v) => type(s.text.trimEnd().slice(0, -1).trimEnd(), v),
    space: (v) => type(`${s.text} `, v),
    list: (v, name) => choose(name, v),
    crates: () => face(s.face === 'crates' ? null : 'crates'),
    abc: () => face(s.face === 'letters' ? 'digits' : 'letters'),
    leave: () => player.press('loopExit'),
    loop: (v, n) => {
      n = Number(n)
      if (v.loop && v.loop.beats === n) { player.press('loopExit'); return }
      // After Loop in, the loop begins at that mark. With a loop on, the engine keeps its start.
      if (v.would) player.press('loopOut')
      if (v.would?.beats !== n) player.press('loopBeats', n)
    },
    beats: () => { s.fix = s.fix ? null : { steps: [] } },
    offer: () => { const on = player.changesFallOn(); if (on) change(() => player.moveBars(on === 4 ? -1 : on - 1)) },
    earlier: () => change(() => player.moveBars(-1)),
    later: () => change(() => player.moveBars(1)),
    here: (v, _, t) => change(() => player.barHere(t)),
    // One step at a time, and then what was kept before.
    undo: () => { const last = s.fix.steps.pop(); player.putBars(last ? last.shift : player.analysed, last?.fixed ?? false) },
    keep: () => { player.fixed = true; s.fix = null },
  }
  const pressed = new Map()
  root.addEventListener('pointerdown', (e) => {
    const p = e.target.closest('[data-do]')
    if (!p || p.hasAttribute('data-dead') || p.dataset.do === 'loop' && performance.now() < s.armed) return
    pressed.set(e.pointerId, p); p.classList.add('down')
    does[p.dataset.do](player.view(), p.dataset.arg, e.timeStamp)
  })
  const up = (e) => { pressed.get(e.pointerId)?.classList.remove('down'); pressed.delete(e.pointerId) }
  addEventListener('pointerup', up); addEventListener('pointercancel', up)
  new ResizeObserver(() => { if (s.open) { measure(); s.pos = clamp(s.pos, 0, last()); paint() } }).observe(screen)

  function drawList(v, t) {
    const g = s.glide
    if (g) {
      const rest = Math.exp(-(t - g.t) / g.tau)
      s.pos = g.to + (g.from - g.to) * Math.min(1, rest)
      if (Math.abs(s.pos - g.to) < .02) { s.pos = g.to; s.glide = null }
    }
    const now = `${s.pos} ${s.at} ${s.ids.length} ${v.track.id} ${v.with.track.id} ${v.with.bpm.toFixed(1)} ${s.hint > t} ${v.playing} ${s.drag?.moved ? '' : s.drag?.row}`
    if (now === s.shown) return
    s.shown = now
    const first = clamp(Math.floor(s.pos), 0, Math.max(0, s.ids.length - size.n - 1))
    rows.free = first; rows.show(s.ids, s.at, v.with)
    rowsBox.style.transform = `translateY(${(first - s.pos) * size.row}px)`
    for (const r of rows.rows) {
      if (r.id === undefined) continue
      const { title: name, mix, artist: who } = tracks[r.id], here = r.at === s.at
      // Two versions of a track differ in the second line: the title gets the room.
      put(r.title, name); put(r.artist, here && s.hint > t ? 'Too short. Keep it pressed' : `${who}${mix === 'Original Mix' ? '' : ` · ${mix}`}`)
      r.title.classList.toggle('long', here && name.length > 14)
      r.e.classList.toggle('hinted', here && s.hint > t)
      r.e.classList.toggle('down', Boolean(s.drag && !s.drag.moved && !s.drag.running && !s.drag.load && s.drag.row === r.at))
    }
    const id = s.ids[s.at], same = id === v.track.id
    load.hidden = id === undefined
    load.style.top = `${(s.at - first) * size.row}px`; load.style.height = `${size.row}px`
    load.classList.toggle('slow', v.playing && !same); load.classList.toggle('same', same)
    put(load.firstChild, same ? 'On now' : v.playing ? 'Hold to load' : 'Load')
  }

  return {
    input(e, v) {
      const t = performance.now()
      if (e.id === 'wave') { if (e.kind === 'down') shut(); return true }
      if (e.id === 'find') {
        if (e.kind !== 'down') return true
        if (!s.open) does.corner(v)
        else { const next = QUICK[(QUICK.indexOf(s.list) + 1) % QUICK.length]; keepPlace(); s.list = next; s.face = null; refresh(v) }
        return true
      }
      if (e.id !== 'knob') return false
      if (e.kind === 'turn') {
        if (s.fix) { change(() => player.moveBars(e.steps)); return true }
        if (!s.open) { open(null, v); return true }
        if (s.hold?.by === 'knob') s.hold = null
        if (s.face) face(null)
        const step = reach(e.rate, s.ids.length)
        // The finger may have moved the list away from the chosen row. Go on from what is seen.
        if (s.at < s.pos - .5 || s.at > s.pos + seen() - .5) s.at = Math.round(s.pos)
        s.at = clamp(s.at + e.steps * step, 0, Math.max(0, s.ids.length - 1))
        s.pos = clamp(clamp(s.pos, s.at - seen() + 2, s.at - 1), 0, last()); s.glide = null; s.hint = 0
        if (step > 1) { put(letter, letterOf(s.ids[s.at], s.sort)); s.runs = t + 450 }
        return true
      }
      if (e.kind === 'down') {
        if (s.fix) does.keep()
        else if (!s.open) open(null, v)
        else if (s.at < s.pos - .5 || s.at > s.pos + seen() - .5) s.pos = clamp(s.at - 1, 0, last())
        else if (s.ids.length && s.ids[s.at] !== v.track.id) press('knob', t)
      } else if (s.hold?.by === 'knob') release(v)
      return true
    },

    frame(v, t) {
      const held = s.hold && v.playing ? clamp((t - s.hold.from) / HOLD, 0, 1) : 0
      if (held === 1) { s.hold = s.drag = null; load.classList.remove('down'); take(v) }
      if (s.serial !== player.serial) {
        s.serial = player.serial; s.fix = null
        if (s.open) refresh(v, true)
      }
      tape.draw(player, v); whole.draw(player, v)
      put(left, clock(v.left)); root.classList.toggle('soon', v.playing && v.left < 30)
      root.classList.toggle('looping', Boolean(v.loop)); root.classList.toggle('marked', Boolean(v.would)); root.classList.toggle('fixing', Boolean(s.fix))
      root.style.setProperty('--done', String(v.loop ? v.loop.done : 0))
      const on = v.loop ?? v.would, beatsOn = on?.beats ?? null, length = on ? beatsOn ? beatsText(beatsOn) : `${(v.loop?.lap ?? (v.would.end - v.would.start) / (1 + v.tempo)).toFixed(2)} s` : ''
      const unit = beatsOn ? beatsOn > 1 ? 'beats' : 'beat' : ''
      if (s.open) {
        put(chipWords, `Loop ${length}`); put(chipUnit, unit && ` ${unit}`)
        letter.classList.toggle('on', t < s.runs)
        load.style.setProperty('--held', String(held))
        put(filters.fits.firstChild, `Fits ${Math.round(v.with.bpm)} ${v.with.track.key}`)
        drawList(v, t)
        return
      }

      put(title, v.track.title); title.classList.toggle('long', v.track.title.length > 17)
      put(artist, `${v.track.artist}${v.track.mix === 'Original Mix' ? '' : ` · ${v.track.mix}`}`)
      lamps.forEach((e, i) => { e.className = v.beat === i + 1 ? 'on' : '' })
      beats.dataset.grid = v.grid
      put(barWords, v.grid === 'unsure' ? 'First beat not sure' : v.grid === 'doubtful' ? 'First beat looks wrong' : v.grid === 'checking' ? 'Checking first beat' : `Bar ${v.bar}`)
      put(bpm, v.bpm.toFixed(1)); put(tempo, `BPM ${percent(v.tempo)}`)
      put(key, v.track.key); put(lock, v.keyLock ? 'Key lock' : `No lock ${v.bend < 0 ? '−' : '+'}${Math.abs(v.bend).toFixed(1)}`)

      put(loopWord, v.loop ? 'Loop' : v.would ? 'Out now' : s.fix ? 'Where does a bar begin?' : 'Loop off'); put(loopSize, length); put(loopNote, on ? unit : s.fix ? '' : 'Tap a number of beats')
      put(leave.firstChild, v.loop ? 'Leave' : 'Cancel')
      root.classList.toggle('arming', t < s.armed)
      if (!s.fix) {
        sizes.forEach((e, i) => {
          const mine = SIZES[i] === beatsOn
          e.classList.toggle('on', Boolean(v.loop) && mine); e.classList.toggle('next', Boolean(v.would) && mine)
          put(e.lastChild, mine ? v.loop ? 'On' : 'Out now' : '')
        })
        return
      }
      const falls = player.changesFallOn(), wrong = falls && falls !== 1, by = falls === 4 ? 1 : falls - 1
      offer.toggleAttribute('data-dead', !wrong); undo.toggleAttribute('data-dead', !player.fixed)
      // While the lines look wrong, the proposal is the bright one.
      keep.classList.toggle('doubted', v.grid !== 'sure' && v.grid !== 'set'); put(keep.firstChild, wrong ? 'Keep anyway' : 'Keep')
      put(offerWords, wrong ? `Move the red lines ${by} ${by === 1 ? 'beat' : 'beats'} ${falls === 4 ? 'earlier' : 'later'}` : falls ? 'The red lines are at the right place' : 'Listen for the first beat')
      put(why, wrong ? 'The parts of this track begin there' : falls ? 'The parts of this track begin on them' : 'Tap “This is beat 1” when you hear it')
    },
  }
}

stage({
  name: 'Column', line: 'The waveform falls on the left and never moves. Your finger does the rest', mount, touch: true,
  controls: [['cue', 'play'], ['in', 'out', 'halve', 'double'], ['back', 'ahead'], ['find', 'wave', 'knob']],
  knob: 'Browse',
  tries: [
    'Press Space to play. Tap Find on the screen, then T, I, D, E. Letters that would lead to no track go dark. Tap the waveform: you are back.',
    'Tap 4 for a loop of 4 beats. Tap 1: it gets shorter and keeps its start. Tap 1 again to leave.',
    'While a track plays, tap Find, then C, R, S, T for “The Crooked Station”. Choose it and keep your finger on Load.',
    'Play “The Crooked Station”: its first beat is wrong. Tap “First beat looks wrong”, then the big pad on top, then Keep.',
    'Choose “2 players” and play both. Match the BPM with − and +, then push one with N and M until the red lines lie at the same height.',
    'Tap Find, then “Fits 136 12B”: what goes with the music of now. Throw the list with your finger, or slide along the letters at its edge.',
  ],
})
