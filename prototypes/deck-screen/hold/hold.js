// Direction "Hold": the waveform is the whole screen. The list is there only while you hold Find, so letting go is coming back.
// While you hold it, the big wheel moves through the list and the knob changes which list. Otherwise the knob is for loops only.
import { find, fitsFirst, letterOf, tracks } from '../core/library.js'
import { fade, put, Rows } from '../core/list.js'
import { beatsText, clock, percent } from '../core/player.js'
import { el, reach, stage } from '../core/stage.js'
import { Tape, Whole } from '../core/wave.js'

const HOLD = 600, TAP = 250, TWICE = 350, ROWS_A_TURN = 14, LETTERS_A_TURN = 12, FAST = .8
const LISTS = [
  { name: 'All by artist', list: () => find({}), sort: 'artist' },
  { name: 'All by title', list: () => find({ sort: 'title' }), sort: 'title' },
  { name: 'Fits now', list: (v) => find({ near: { bpm: v.with.bpm, reach: .05 }, fits: v.with.track }), sort: 'artist' },
  { name: 'New', list: (v) => fitsFirst(find({ crate: 'New this week', sort: 'added' }), v.with), sort: 'added' },
  { name: 'By BPM', list: () => find({ sort: 'bpm' }), sort: 'bpm' },
  { name: 'Peak time', list: (v) => fitsFirst(find({ crate: 'Peak time' }), v.with), sort: 'artist' },
  { name: 'Rollers', list: (v) => fitsFirst(find({ crate: 'Rollers' }), v.with), sort: 'artist' },
  { name: 'Warm-up', list: (v) => fitsFirst(find({ crate: 'Warm-up' }), v.with), sort: 'artist' },
]

const beatsWord = (n) => n === 1 ? '1 beat' : `${n} beats`

function mount(screen, { player }) {
  const $ = (name, ...inside) => el('div', { className: name }, ...inside), T = (name, words = '') => el('span', { className: name, textContent: words })
  const lampsOf = () => $('lamps', [1, 2, 3, 4].map((n) => T('', String(n)))), two = (...lines) => $('two', lines)
  const tapeCanvas = el('canvas'), wholeCanvas = el('canvas'), lowCanvas = el('canvas')
  const title = T('title'), artist = T('artist'), lefts = [T('left'), T('left')], lamps = [lampsOf(), lampsOf()], note = $('note')
  const size = T('big'), unit = T(''), does = T('does'), lap = el('i')
  const bar = T('bar'), bpm = T('big'), tempo = T('change'), key = T('big'), lock = T('change')
  const chip = T('chip'), playing = T('playing'), lists = $('lists'), rowsBox = $('list'), sign = $('sign'), empty = $('empty', 'No track in this list'), says = T('says'), tip = T('tip', 'Find twice: stays open'), foot = $('foot', says, tip)
  screen.append($('hold',
    $('live', $('head', $('names', title, artist), lefts[0]), $('tape', tapeCanvas, note), $('whole', wholeCanvas),
      $('facts', $('loop', size, two(unit, does), $('lap', lap)), $('beats', lamps[0], two(T('', 'Bar'), bar)), $('fact', bpm, two(T('', 'BPM'), tempo)), $('fact', key, two(T('', 'Key'), lock)))),
    $('finder', $('band', lamps[1], $('low', lowCanvas, chip), $('now', lefts[1], playing)), lists, $('body', rowsBox, empty, sign), foot)))
  const root = screen.firstChild, tape = new Tape(tapeCanvas, { flag: 6 }), whole = new Whole(wholeCanvas), low = new Tape(lowCanvas, { seconds: 5, flag: 0 }), rows = new Rows(rowsBox, { rowMm: 8.6 })

  // `kept`: the list stays without a hand. `tapTill`: a short press waits for a second one until then.
  const s = { open: false, kept: false, holding: false, opened: 0, used: false, tapTill: 0, list: 0, ids: [], at: 0, places: {}, dirty: false,
    speed: 0, moved: 0, rest: 0, tail: 0, signTill: 0, pressed: 0, late: false, hinted: false, sizeTill: 0, bar: null, before: null, known: false, asks: '', asksFrom: 0, words: '', wordsTill: 0 }
  player.addEventListener('load', () => { s.wordsTill = 0; s.before = s.bar = null; s.known = false; s.dirty = true })

  const say = (words, ms = 4000) => { s.words = words; s.wordsTill = performance.now() + ms }

  // The list

  function refresh(v) {
    const kept = s.places[s.list], ids = s.ids = LISTS[s.list].list(v), id = kept?.id ?? v.with.track.id, at = ids.indexOf(id)
    s.at = at >= 0 ? at : Math.max(0, Math.min(kept?.at ?? 0, ids.length - 1))
    s.rest = 0; s.signTill = 0; s.hinted = false; s.dirty = true
  }
  function open(v) { s.open = true; refresh(v); root.classList.add('finding') }
  function shut() { s.open = s.kept = s.hinted = false; s.tapTill = s.pressed = 0; root.classList.remove('finding') }
  function load() { player.load(s.ids[s.at]); s.places[s.list] = { id: s.ids[s.at], at: s.at }; shut() }

  function go(at) {
    s.at = Math.max(0, Math.min(s.ids.length - 1, at))
    s.places[s.list] = { id: s.ids[s.at], at: s.at }
    s.used = s.dirty = true; s.hinted = false
  }
  /** The first two letters of what the list is sorted by, or nothing when it isn't sorted by a name. */
  const start = (i) => { const { sort } = LISTS[s.list], t = tracks[s.ids[i]]; return sort === 'artist' ? t.artist.slice(0, 2) : sort === 'title' ? t.full.replace(/^The /, '').slice(0, 2) : '' }
  const group = (i) => { const { sort } = LISTS[s.list], d = tracks[s.ids[i]].days; return sort === 'added' ? d ? `${d} ${d === 1 ? 'day' : 'days'} ago` : 'Today' : letterOf(s.ids[i], sort) }
  /** To the first track of the next letter, or of the one before. `of` says what a letter is: `group` or `start`. */
  function letters(steps, of) {
    const n = s.ids.length, first = (i) => { while (i > 0 && of(i - 1) === of(i)) i--; return i }
    let at = s.at
    for (let k = Math.abs(steps); k; k--) {
      if (steps < 0) { at = first(at); if (at) at = first(at - 1) } else { let i = at; while (i < n && of(i) === of(at)) i++; if (i < n) at = i }
    }
    go(at)
  }
  function sayLetter(ms, words) { s.signTill = performance.now() + ms; put(sign, words); sign.classList.toggle('long', words.length > 3) }

  function wheel(e, t) {
    if (e.kind === 'down') { s.rest = s.speed = 0; s.moved = t; return }
    if (e.kind !== 'move' || s.pressed || !s.ids.length) return
    const gap = Math.max(8, t - s.moved), alone = gap > 160
    s.moved = t
    // Turns in a second
    if (alone) s.speed = s.rest = 0; else s.speed += (Math.abs(e.turns) * 1000 / gap - s.speed) * (1 - Math.exp(-gap / 90))
    if (e.edge && !e.scrolled) {
      s.rest += e.turns * LETTERS_A_TURN
      const steps = Math.trunc(s.rest)
      if (!steps) return
      s.rest -= steps
      // One letter can hold 500 tracks. So a slow turn stops at each second letter too: Ca, Ce, Ch.
      const fine = s.ids.length > 300 && s.speed < FAST && start(s.at) !== ''
      letters(steps, fine ? start : group)
      sayLetter(700, fine ? start(s.at) : group(s.at))
      return
    }
    let far = e.turns * ROWS_A_TURN
    // One click of a mouse wheel is worth two rows. Alone, it goes one row, so that every row can be reached.
    if (alone && e.scrolled && Math.abs(far) < 3) far = Math.max(-1, Math.min(1, far))
    const more = reach(s.speed * ROWS_A_TURN, s.ids.length)
    s.rest += far * more
    const steps = Math.trunc(s.rest)
    if (!steps) return
    s.rest -= steps
    go(s.at + steps)
    if (more > 1) sayLetter(450, start(s.at) || group(s.at))
  }

  function paint(v) {
    s.dirty = false
    lists.replaceChildren(...LISTS.map((x, i) => i === s.list ? el('span', { className: 'on' }, x.name, el('small', { textContent: s.ids.fits ? `${s.ids.fits} fit, ${s.ids.length}` : s.ids.length.toLocaleString('en') })) : T('', x.name)))
    const on = lists.children[s.list]
    lists.scrollLeft = on.offsetLeft - (lists.clientWidth - on.offsetWidth) / 2
    fade(lists)
    root.dataset.sort = LISTS[s.list].sort
    rows.lead = Math.floor(rows.visible / 2)
    rows.show(s.ids, s.at, v.with)
    empty.classList.toggle('on', !s.ids.length)
    // The big letter stands on the half without the chosen row.
    sign.classList.toggle('low', s.at - rows.top < Math.floor(rows.visible / 2))
  }

  // The first beat

  // A short press takes what the screen proposes, and the next one takes it back. A long press says “the beat I pressed on is beat 1”.
  function put1(change) {
    const shift = player.barShift, before = { shift, fixed: player.fixed }
    change()
    s.before = before
    const by = (player.barShift - shift + 4) % 4
    say(`${by ? `First beat moved by ${beatsWord(by === 3 ? 1 : by)}` : 'First beat confirmed'}.\nPress again to undo.`)
  }
  function firstBeat(at) {
    const on = player.changesFallOn(), { grid } = player
    if (grid === 'set') {
      const back = s.before ?? { shift: player.analysed, fixed: false }
      player.putBars(back.shift, back.fixed); s.before = null
      s.known = true
      say(back.fixed ? 'Undone.' : 'First beat is back where the analysis put it.', 2500)
    } else if (grid === 'checking') say('Still checking the first beat.', 2500)
    else if (grid === 'sure') say('First beat looks right.\nWrong? Hold this button on the right beat.')
    // A sentence that has only just appeared can't be the reason for this press.
    else if (on && (s.known || at - s.asksFrom > 250)) put1(() => player.moveBars(on - 1))
    else if (!on) put1(() => player.putBars(s.bar.n, true))
  }
  function ask(v) {
    const on = player.changesFallOn()
    if (v.grid === 'doubtful') return `First beat looks wrong. Music changes on beat ${on}.\nPress First beat to fix it.`
    if (v.grid === 'checking') return 'Checking the first beat'
    if (v.grid !== 'unsure') return ''
    return !on ? 'First beat not sure.\nWhen you hear one, press First beat.' : on === 1 ? 'First beat not sure, but music changes on it.\nPress First beat to keep it.' : `First beat not sure. Music changes on beat ${on}.\nPress First beat to move it.`
  }

  // The loop: a push makes the one that the screen shows, or leaves the one that is on.

  function push(v, t) {
    if (v.loop) player.press('loopExit')
    else if (v.would && t > s.sizeTill) player.press('loopOut')
    else player.press('loopBeats', player.loopSize)
  }
  function resize(steps, v, t) {
    for (let k = Math.abs(steps); k; k--) {
      if (v.loop) player.press(steps < 0 ? 'halve' : 'double')
      else { player.loopSize = Math.max(1 / 32, Math.min(64, player.loopSize * (steps < 0 ? .5 : 2))); s.sizeTill = t + 1500 }
    }
  }

  function letGo() {
    s.holding = false
    if (!s.open || s.kept) return
    if (performance.now() - s.opened < TAP && !s.used) s.tapTill = performance.now() + TWICE; else shut()
  }

  function input(e, v) {
    const t = performance.now()
    if (e.id === 'find') {
      if (e.kind === 'up') { if (s.holding) letGo(); return true }
      if (s.kept) { shut(); return true }
      s.holding = true
      if (s.open && s.tapTill) { s.kept = true; s.tapTill = 0; return true }
      s.opened = t; s.used = false; s.wordsTill = 0
      open(v)
      return true
    }
    if (e.id === 'bar') {
      if (e.kind === 'down') s.bar = { at: t, n: Math.round(v.n) }
      else if (s.bar) { firstBeat(s.bar.at); s.bar = null }
      return true
    }
    if (e.id === 'wheel') {
      if (!e.scrolled) { if (e.kind === 'down' && !s.open) return false; if (s.open) wheel(e, t); return true }
      // A trackpad goes on by itself for a moment. What began in the list must not push the track after it.
      if (s.open) { s.tail = t; wheel(e, t); return true }
      if (t - s.tail < 160) { s.tail = t; return true }
      return false
    }
    if (e.id !== 'knob') return false
    if (e.kind === 'turn') {
      s.pressed = 0
      if (!s.open) { resize(e.steps, v, t); return true }
      const to = Math.max(0, Math.min(LISTS.length - 1, s.list + e.steps))
      s.used = true
      if (to !== s.list) { s.list = to; refresh(v) }
    } else if (e.kind === 'down') {
      s.hinted = false
      if (s.open && !s.ids.length) return true
      if (s.open && v.playing) s.pressed = t
      // Dragged with the mouse, the knob may still turn. Then the push waits for the release.
      else if (e.drag) s.late = true
      else if (s.open) load()
      else push(v, t)
    } else {
      if (s.pressed) s.hinted = true
      s.pressed = 0
      if (s.late && !e.turned) { if (!s.open) push(v, t); else if (s.ids.length) load() }
      s.late = false
    }
    return true
  }

  return {
    wantsWheel: () => s.open,
    input,

    frame(v, t) {
      if (s.tapTill && t > s.tapTill) { shut(); say('Hold Find to see the list.\nPress it twice and the list stays.') }
      if (s.bar && t - s.bar.at > HOLD) { const { n } = s.bar; s.bar = null; put1(() => player.putBars(n, true)) }
      const held = s.pressed ? (t - s.pressed) / HOLD : 0
      if (held >= 1) load()
      // After a loop, the knob offers the same size again.
      if (v.loop?.beats && Number.isInteger(Math.log2(v.loop.beats))) player.loopSize = v.loop.beats

      const asks = ask(v), told = t < s.wordsTill, firm = v.grid === 'sure' || v.grid === 'set'
      if (asks !== s.asks) { s.asks = asks; s.asksFrom = t }
      const time = clock(v.left)
      root.dataset.loop = v.loop ? 'on' : v.would ? 'marked' : 'off'
      const now = s.open ? 1 : 0
      put(lefts[now], time); lefts[now].classList.toggle('soon', v.playing && v.left < 30)
      lamps[now].classList.toggle('open', !firm)
      ;[...lamps[now].children].forEach((e, i) => { e.className = v.beat === i + 1 ? 'on' : '' })

      const sizing = !v.loop && t < s.sizeTill, made = v.loop ?? (sizing ? null : v.would), beats = made ? made.beats : player.loopSize
      const words = beats ? beatsText(beats) : (v.loop ? v.loop.lap : (made.end - made.start) / (1 + v.tempo)).toFixed(2)
      if (s.open) {
        if (s.dirty) paint(v)
        low.draw(player, v)
        put(chip, v.loop ? `Loop ${words}${beats ? '' : ' s'}` : v.would ? `Out now: ${words}${beats ? '' : ' s'}` : '')
        sign.classList.toggle('on', t < s.signTill)
        root.style.setProperty('--held', String(Math.min(1, held)))
        put(says, told ? s.words : s.pressed ? 'Keep it pressed to load.' : s.hinted ? 'A track is playing. Keep the knob pressed to load another one.' : `Wheel: tracks. Knob: lists${!s.ids.length ? '' : v.playing ? ', hold it to load' : ', push it to load'}. ${s.kept ? 'Find' : 'Let go'}: back.`)
        foot.classList.toggle('alarm', s.hinted || Boolean(s.pressed))
        tip.hidden = s.kept || s.hinted || told || Boolean(s.pressed)
        put(playing, `${v.with.own ? '' : 'Other '}${v.with.bpm.toFixed(1)}  ${v.with.track.key}`)
        return
      }
      tape.draw(player, v); whole.draw(player, v)
      put(title, v.track.full); put(artist, v.track.artist)
      put(note, told ? s.words : asks); note.classList.toggle('on', told || Boolean(asks)); note.classList.toggle('asks', !told && v.grid !== 'checking')
      put(size, words); put(unit, beats ? beats === 1 || beats < 1 ? 'beat' : 'beats' : 'sec')
      put(does, v.loop ? 'Push: leave' : made ? 'Push or Out' : 'Push: loop')
      lap.style.transform = `scaleX(${v.loop ? v.loop.done : 0})`
      put(bar, `${v.bar}${firm ? '' : ' ?'}`)
      put(bpm, v.bpm.toFixed(1)); put(tempo, percent(v.tempo))
      put(key, v.track.key); put(lock, v.keyLock ? 'locked' : Math.abs(v.bend) < .05 ? 'free' : `${v.bend < 0 ? '−' : '+'}${Math.abs(v.bend).toFixed(1)}`)
    },
  }
}

stage({
  name: 'Hold', line: 'The list is there only while you hold a button. No touch needed', mount,
  controls: [['cue', 'play'], ['in', 'out'], ['back', 'ahead'], ['find', 'bar', 'knob']],
  knob: 'Loop, lists',
  tries: [
    'Press Space to play. Hold F: there is the list, and scrolling moves it. Let go of F: you are back at the waveform.',
    'Find “Late Light”. Hold F, press ↓ once for “All by title”, drag the edge of the wheel to La, then scroll. Let go: nothing was loaded.',
    'Press F twice: the list stays, and your hand is free. Hold Enter to load a track while another one plays, or press F to go back.',
    'Press Enter: a loop, as long as the number at the bottom left says. ↑ halves it, ↓ doubles it, Enter leaves it. I and O make one by ear.',
    'Load “The Crooked Station” and play it: its first beat is wrong. Do you see it? Press G, and press it again to undo. To say “this is beat 1” yourself, press G on that beat and hold it.',
    'Choose “2 players”. Tab changes the player. Hold F and go to “Fits now”, load a track, match the BPM with − and +, then push it with N and M.',
  ],
})
