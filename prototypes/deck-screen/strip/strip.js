// Direction "Strip": the waveform never leaves the screen. Searching makes it smaller, and one button makes it big again.
// The knob turns what is lit, and Find moves the light.
import { find, letterOf, nextLetters, tracks } from '../core/library.js'
import { put, Rows } from '../core/list.js'
import { beatsText, clock, percent } from '../core/player.js'
import { el, reach, stage } from '../core/stage.js'
import { Tape, Whole } from '../core/wave.js'

const HOLD = 600, SIZES = [1 / 8, 1 / 4, 1 / 2, 1, 2, 4, 8, 16, 32], WIDTHS = [3, 4, 6, 8, 12, 16, 24]
const VIEWS = [
  { name: 'All', list: () => find({}), sort: 'artist' },
  { name: 'Fits now', list: (v) => find({ near: { bpm: v.bpm, reach: .05 }, fits: v.track }), sort: 'artist' },
  { name: 'New', list: () => find({ crate: 'New this week', sort: 'added' }), sort: 'added' },
  { name: 'By BPM', list: () => find({ sort: 'bpm' }), sort: 'bpm' },
  { name: 'Peak time', list: () => find({ crate: 'Peak time' }), sort: 'artist' },
  { name: 'Rollers', list: () => find({ crate: 'Rollers' }), sort: 'artist' },
  { name: 'Warm-up', list: () => find({ crate: 'Warm-up' }), sort: 'artist' },
]

function mount(screen, { player }) {
  const $ = (name, ...inside) => el('div', { className: name }, ...inside), T = (name, words = '') => el('span', { className: name, textContent: words })
  const title = T('title'), artist = T('artist'), left = T('left'), chip = T('chip'), warn = $('warn')
  const tapeCanvas = el('canvas'), wholeCanvas = el('canvas')
  const loopWord = T('word'), loopSize = T('size'), loopNote = T('note'), sizes = $('sizes', SIZES.map((n) => T('', beatsText(n)))), lap = $('lap', el('i'))
  const loop = $('loop', $('state', loopWord, loopSize, loopNote), sizes, lap)
  const lamps = [1, 2, 3, 4].map((n) => T('', String(n))), barWords = T('bar'), beats = $('beats', $('lamps', lamps), barWords)
  const bpm = T('big'), tempo = T('small'), key = T('big'), lock = T('small')
  const fix = $('fix', el('p', {}, el('b', { textContent: 'Turn' }), ' to move the red lines. ', el('b', { textContent: 'Push' }), ' to keep them. ', el('b', { textContent: 'Waveform' }), ' to leave them as they were.'), T('moved'))
  const line = $('line'), rowsBox = $('list'), rail = $('rail', el('i')), letter = $('letter'), foot = $('foot')
  screen.append(el('div', { className: 'strip' }, $('head', $('names', title, artist), chip, left), $('tape', tapeCanvas, warn), $('whole', wholeCanvas),
    $('facts', loop, beats, $('fact', bpm, tempo), $('fact', key, lock)), fix, $('finder', line, $('body', rowsBox, rail, letter), foot)))
  const root = screen.firstChild, tape = new Tape(tapeCanvas, { seconds: 8 }), whole = new Whole(wholeCanvas), rows = new Rows(rowsBox, { rowMm: 9.6, lead: 2 })

  // What is lit: the list, the letters or the views
  const s = { open: false, lit: 'list', view: 0, text: '', at: 0, ids: VIEWS[0].list(), letters: [], letter: 0, places: {}, width: 3, fixing: null, pressed: 0, hinted: false, runs: 0 }
  const typed = () => s.text !== ''
  const sort = () => typed() ? 'artist' : VIEWS[s.view].sort

  function refresh(v) {
    s.ids = typed() ? find({ text: s.text }) : VIEWS[s.view].list(v)
    s.at = typed() ? 0 : Math.min(s.places[s.view] ?? 0, Math.max(0, s.ids.length - 1))
    const next = nextLetters(s.text), can = [...next.keys()].filter((c) => /[a-z0-9]/.test(c)).sort((a, b) => /\d/.test(a) - /\d/.test(b) || (a < b ? -1 : 1))
    s.letters = [...(typed() ? ['delete'] : []), ...can, ...(typed() && !s.text.endsWith(' ') && s.ids.length > 1 ? ['space'] : [])]
    s.letter = Math.min(typed() ? 1 : 0, s.letters.length - 1)
  }
  function open(lit, v) { if (!s.open) { s.open = true; refresh(v) } s.lit = lit; paint(v) }
  function shut() { s.open = false; s.hinted = false; root.classList.remove('finding') }

  function paint(v) {
    root.classList.toggle('finding', s.open)
    if (!s.open) return
    root.dataset.lit = s.lit
    const items = s.lit === 'letters'
      ? s.letters.map((c, i) => el('span', { className: `${i === s.letter ? 'on' : ''} ${c.length > 1 ? 'word' : ''}`, textContent: c === 'delete' ? '⌫' : c === 'space' ? 'next word' : c.toUpperCase() }))
      : VIEWS.map((x, i) => el('span', { className: `${i === s.view && !typed() ? 'on' : ''}`, textContent: x.name }))
    line.replaceChildren(el('div', { className: `text ${typed() ? 'typed' : ''}` }, typed() ? s.text.toUpperCase().replace(/ $/, ' ·') : 'Find', el('small', { textContent: String(s.ids.length) })), el('div', { className: 'items' }, items))
    line.querySelector('.items .on')?.scrollIntoView({ block: 'nearest', inline: 'center' })
    rows.show(s.ids, s.at, { track: v.track, bpm: v.bpm })
    if (!s.ids.length) put(foot, 'Nothing found.')
    else put(foot, s.lit === 'letters' ? typed() ? 'Turn to a letter, push to take it. Find: go to the list.' : 'Turn to a letter, push to take it. Find: other lists.' : s.lit === 'views' ? 'Turn to choose a list, push to go in.' : v.playing ? s.hinted ? 'This track is playing. Keep the knob pressed to put the other one in its place.' : 'Hold the knob to load. Find: search by letter.' : 'Push to load. Find: search by letter.')
    foot.classList.toggle('alarm', s.hinted && s.lit === 'list')
  }

  function load() { player.load(s.ids[s.at]); shut() }

  return {
    input(e, v) {
      const t = performance.now()
      if (e.id === 'knob' && e.kind === 'up' && s.fixing) s.pressed = 0
      if (s.fixing) {
        if (e.id === 'knob' && e.kind === 'turn') { player.moveBars(e.steps); s.fixing.moved += e.steps; s.fixing.touched = true; return true }
        if (e.id === 'knob' && e.kind === 'up') { if (s.fixing.ready) { player.fixed = true; s.fixing = null } else s.fixing.ready = true; return true }
        if (e.id === 'wave' && e.kind === 'down') { player.barShift = s.fixing.shift; player.fixed = s.fixing.fixed; s.fixing = null; return true }
        if (e.id === 'find' && e.kind === 'down') { player.barShift = s.fixing.shift; player.fixed = s.fixing.fixed; s.fixing = null }
      }
      if (e.id === 'wave') {
        s.zoom = e.kind === 'down'
        if (e.kind === 'down') shut()
        return true
      }
      if (e.id === 'find') {
        if (e.kind === 'down') open(!s.open ? 'letters' : { letters: typed() ? 'list' : 'views', views: 'list', list: 'letters' }[s.lit], v)
        return true
      }
      if (e.id !== 'knob') return false
      if (e.kind === 'turn') {
        s.pressed = 0
        if (s.zoom) { s.width = Math.max(0, Math.min(WIDTHS.length - 1, s.width + Math.sign(e.steps))); return true }
        if (!s.open) { open('list', v); return true }
        if (s.lit === 'letters') s.letter = (s.letter + e.steps + s.letters.length * 9) % s.letters.length
        else if (s.lit === 'views') { s.view = Math.max(0, Math.min(VIEWS.length - 1, s.view + Math.sign(e.steps))); s.text = ''; refresh(v) }
        else {
          const step = reach(e.rate, s.ids.length)
          s.at = Math.max(0, Math.min(s.ids.length - 1, s.at + e.steps * step))
          if (!typed()) s.places[s.view] = s.at
          if (step > 1) { put(letter, letterOf(s.ids[s.at], sort())); s.runs = t }
          s.hinted = false
        }
        paint(v)
        return true
      }
      if (e.kind === 'down') { s.pressed = t; return true }
      // The knob comes up.
      const was = s.pressed
      s.pressed = 0
      if (!was) return true
      if (!s.open) { open('list', v); return true }
      if (s.lit === 'letters') {
        const c = s.letters[s.letter]
        s.text = c === 'delete' ? s.text.trimEnd().slice(0, -1).trimEnd() : c === 'space' ? `${s.text} ` : s.text + (c ?? '')
        refresh(v)
        // Few enough to see them all: go to them.
        if (typed() && s.ids.length <= rows.visible) s.lit = 'list'
      } else if (s.lit === 'views') s.lit = 'list'
      else if (!v.playing && s.ids.length) { load(); return true }
      else s.hinted = true
      paint(v)
      return true
    },

    frame(v, t) {
      const held = s.pressed ? (t - s.pressed) / HOLD : 0
      if (held >= 1) {
        if (s.open && s.lit === 'list' && v.playing && s.ids.length) { s.pressed = 0; load() }
        else if (!s.open && !s.fixing) {
          s.pressed = 0
          s.fixing = { shift: player.barShift, fixed: player.fixed, moved: 0, ready: false }
          // When the track itself says where the first beat is, start from there.
          const on = player.changesFallOn()
          if (on && on !== 1) { player.moveBars(on - 1); s.fixing.moved = on - 1; s.fixing.offered = true }
        }
      }
      root.classList.toggle('fixing', Boolean(s.fixing))
      root.style.setProperty('--held', String(s.open && s.lit === 'list' && v.playing ? Math.min(1, held) : 0))
      letter.classList.toggle('on', t - s.runs < 450)
      if (s.open && s.track !== player.serial) { s.track = player.serial; paint(v) }

      tape.seconds = WIDTHS[s.width]
      tape.draw(player, v)
      if (!s.open) whole.draw(player, v)
      root.classList.toggle('looping', Boolean(v.loop)); root.classList.toggle('marked', Boolean(v.would))
      put(title, v.track.full); put(artist, v.track.artist)
      put(left, clock(v.left)); left.classList.toggle('soon', v.playing && v.left < 30)
      put(chip, v.loop ? `Loop ${v.loop.beats ? beatsText(v.loop.beats) : `${v.loop.lap.toFixed(2)} s`}` : v.slip ? 'Slip' : '')

      const on = player.changesFallOn()
      const words = s.fixing ? '' : v.grid === 'unsure' ? 'First beat not sure. Hold the knob to set it.' : v.grid === 'doubtful' ? `First beat looks wrong: this track changes on beat ${on}. Hold the knob to fix it.` : ''
      put(warn, words); warn.classList.toggle('on', Boolean(words))
      if (s.fixing) put(fix.querySelector('.moved'), s.fixing.moved ? `${s.fixing.offered && !s.fixing.touched ? 'Proposed: ' : 'Moved '}${s.fixing.moved > 0 ? '+' : '−'}${Math.abs(s.fixing.moved)} ${Math.abs(s.fixing.moved) === 1 ? 'beat' : 'beats'}${on === 1 ? '. The changes of the track now fall on beat 1.' : ''}` : 'Not moved yet.')
      if (s.open) return

      const size = v.loop?.beats ?? v.would?.beats ?? (v.loop || v.would ? null : player.loopSize)
      put(loopWord, v.loop ? 'Loop' : v.would ? 'Out now' : 'Loop off')
      put(loopSize, v.loop || v.would ? size ? beatsText(size) : `${((v.loop?.lap ?? v.would.end - v.would.start)).toFixed(2)} s` : '')
      put(loopNote, (v.loop || v.would) && size ? size > 1 ? 'beats' : 'beat' : '')
      ;[...sizes.children].forEach((e, i) => { e.className = SIZES[i] === size ? 'on' : '' })
      lap.firstChild.style.transform = `scaleX(${v.loop ? v.loop.done : 0})`
      lamps.forEach((e, i) => { e.className = v.beat === i + 1 ? 'on' : '' })
      beats.dataset.grid = v.grid
      put(barWords, v.grid === 'sure' || v.grid === 'set' ? `Bar ${v.bar}` : `Bar ${v.bar} ?`)
      put(bpm, v.bpm.toFixed(1)); put(tempo, `BPM  ${percent(v.tempo)}`)
      put(key, v.track.key); put(lock, v.keyLock ? 'Key lock' : `No lock ${v.bend >= 0 ? '+' : '−'}${Math.abs(v.bend).toFixed(1)}`)
    },
  }
}

stage({
  name: 'Strip', line: 'The waveform never leaves. One knob, no touch needed', mount,
  controls: [['cue', 'play'], ['in', 'out', 'halve', 'double', 'auto'], ['back', 'ahead'], ['find', 'wave', 'knob']],
  knob: 'Browse',
  tries: [
    'Press Space to play. Turn the knob (↑ ↓) to look through the tracks, then press W: you are back at the waveform.',
    'Find “The Crooked Station” while the track plays. Press F, turn to a letter with ↑ ↓, push with Enter. In the list, hold Enter to load it.',
    'Press I on a red line, look at the amber number, and press O. Then H for half, D for double, and O to leave.',
    'Play “The Crooked Station”: its first beat is wrong. Do you see it? Hold Enter on the waveform to fix it.',
    'Choose “2 players”. Match the BPM with − and +, then push one track with N and M until the red lines are at the same place. Tab changes the player.',
    'Hold W and turn the knob: the waveform comes closer or goes further away.',
  ],
})
