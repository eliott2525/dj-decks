// Direction "Strip", second round: laid out and worked like a CDJ-3000, with one thing more: the moving waveform stays while you browse.
// Two screens. On the waveform the knob zooms, in a list it moves through the tracks.
import { CRATES, find, fitsFirst, letterOf, nextLetters, tracks } from '../core/library.js'
import { put, Rows } from '../core/list.js'
import { beatsText, clock, percent } from '../core/player.js'
import { el, reach, stage } from '../core/stage.js'
import { Tape, Whole } from '../core/wave.js'

const HOLD = 600
/** Seconds of music across the screen, from close to far. */
const WIDTHS = [2, 3, 4, 6, 8, 12, 16, 24, 32]
const LOOPS = [1 / 4, 1 / 2, 1, 2, 4, 8, 16, 32], JUMPS = [[1 / 2, 1, 2, 4], [8, 16, 32, 64]]
const KEYS = ['abcdefghijklm', 'nopqrstuvwxyz', '0123456789']
/** The lists behind each button above the screen. */
const LISTS = {
  browse: [
    { name: 'Tracks', list: (v, sort) => find({ sort }), sort: 'artist' },
    { name: 'Fits now', list: (v, sort) => find({ near: { bpm: v.with.bpm, reach: .05 }, fits: v.with.track, sort }), sort: 'artist' },
    { name: 'New', list: (v, sort) => fitsFirst(find({ crate: 'New this week', sort }), v.with), sort: 'added' },
    { name: 'BPM', list: (v, sort) => find({ sort }), sort: 'bpm' },
    { name: 'Key', list: (v, sort) => find({ sort }), sort: 'key' },
  ],
  playlist: CRATES.slice(1).map((name) => ({ name, list: (v, sort) => fitsFirst(find({ crate: name, sort }), v.with), sort: 'artist' })),
}
const tagged = new Set()

function mount(screen, { player }) {
  const $ = (name, ...inside) => el('div', { className: name }, ...inside), T = (name, words = '') => el('span', { className: name, textContent: words })
  /** A key on the glass. */
  const K = (name, words, go) => { const b = el('button', { type: 'button', className: `key ${name}`, tabIndex: -1 }, words); b.onclick = () => { go(player.view()); b.blur() }; return b }

  // The top bar
  const back = K('back', '‹ Back', (v) => up(v)), title = T('title'), artist = T('artist'), about = T('info'), on = T('on')
  const tabLoop = K('tab', 'Beat loop', () => panel('loop')), tabJump = K('tab', 'Beat jump', () => panel('jump'))
  const head = $('head', back, $('names', $('one', title, artist), about), on, tabLoop, tabJump)
  // What the other player does, or the beat
  const otherCanvas = el('canvas'), otherWords = T('words'), lamps = [1, 2, 3, 4].map(() => el('i')), other = $('other', otherCanvas, otherWords, $('lamps', lamps))
  // The waveform
  const tapeCanvas = el('canvas'), warn = $('warn'), tape = $('tape', tapeCanvas, warn)
  const loopNow = T('now'), far = [4, 8, 16, 32].map((n) => T('far', String(n))), pill = $('pill', T('zoom', 'Zoom'), T('grid', 'Grid')), marks = $('marks', loopNow, far, pill)
  // The keys that open under it
  const loopKeys = LOOPS.map((n) => K('size', beatsText(n), (v) => player.press(v.loop?.beats === n ? 'loopExit' : 'loopBeats', n)))
  const jumpKeys = $('pairs'), gridNote = T('note'), done = K('go', 'Done', () => leaveGrid())
  const rowLoop = $('keys loops', loopKeys), rowJump = $('keys jumps', jumpKeys, K('page', '1 | 2', () => { s.page = 1 - s.page; pairs() }))
  const rowGrid = $('keys grids', K('', 'First beat here', () => { player.barHere(); s.proposed = false }), K('', '‹ 1 beat', () => move(-1)), K('', '1 beat ›', () => move(1)), K('', 'Reset', () => { player.putBars(player.analysed, false); s.proposed = false }), gridNote, done)
  // Time, tempo, the whole track
  const label = T('label', 'Remain'), big = T('big'), small = T('tenth'), slip = T('slip', 'Slip'), tempo = T('value'), bpm = T('big'), key = T('value'), lock = T('label')
  const time = K('time', [label, el('span', {}, big, small)], () => { s.elapsed = !s.elapsed })
  const quant = T('box', 'Quantize'), jump = T('box'), wholeCanvas = el('canvas')
  const facts = $('facts', $('boxes', quant, jump), time, slip, $('fact', T('label', 'Tempo'), tempo), $('fact', lock, key), $('fact bpm', T('label', 'BPM'), bpm)), whole = $('whole', wholeCanvas)
  // Lists and search
  const side = $('side'), order = $('order'), rowsBox = $('list'), rail = $('rail', el('i')), letter = $('letter'), help = T('help'), where = T('where'), foot = $('foot', help, where), text = $('text'), board = $('board')
  const lists = $('lists', side, $('body', order, $('rowsbox', rowsBox, rail, letter)))
  screen.append(el('div', { className: 'strip' }, head, other, tape, marks, rowLoop, rowJump, rowGrid, text, lists, board, foot, facts, whole))

  const root = screen.firstChild, moving = new Tape(tapeCanvas, { seconds: 16, head: .5, flag: 0, real: true }), second = new Tape(otherCanvas, { seconds: 16, head: .5, flag: 0, real: true }), all = new Whole(wholeCanvas)
  const rows = new Rows(rowsBox, { rowMm: 9.4, lead: 3, onrow: (at) => touchRow(at) })
  const s = { on: 'wave', lit: 'list', view: { browse: 0, playlist: 0 }, sort: null, ids: [], at: 0, places: {}, panel: '', page: 0, zoom: 6, elapsed: false, text: '', steps: [], letters: [], key: 0, pressed: 0, proposed: false, runs: 0, said: '', saidTill: 0, load: false, track: 0 }

  // Which list
  const group = () => LISTS[s.on], view = () => group()?.[s.view[s.on]], place = () => `${s.on} ${s.view[s.on] ?? ''}`
  const sort = () => s.sort ?? view()?.sort ?? 'artist'
  function refresh(v) {
    s.ids = s.on === 'search' ? find({ text: s.text, sort: 'title' }) : s.on === 'tags' ? find({ sort: sort() }).filter((id) => tagged.has(id)) : view().list(v, sort())
    const kept = s.ids.indexOf(s.places[place()])
    // By BPM and by key begin at what plays now.
    const near = sort() === 'bpm' ? s.ids.findIndex((id) => tracks[id].bpm >= v.with.bpm - .05) : sort() === 'key' ? s.ids.findIndex((id) => tracks[id].key === v.with.track.key) : 0
    s.at = s.on === 'search' ? 0 : Math.max(0, kept >= 0 ? kept : near)
    s.load = false
    if (s.on !== 'search') return
    const next = nextLetters(s.text)
    s.letters = [...KEYS.join('')].filter((c) => next.has(c))
    if (s.text && !s.text.endsWith(' ') && s.ids.length > 1) s.letters.push(' ')
    if (s.text) s.letters.push('delete', 'list')
    s.key = 0
  }
  function open(on, v) {
    if (on !== s.on) { s.on = on; s.sort = null; s.lit = on === 'search' ? 'letters' : 'list'; s.text = ''; s.steps = [] }
    s.panel = ''; s.pressed = 0; s.saidTill = 0; refresh(v); paint(v)
  }
  function shut() { s.on = 'wave'; s.pressed = 0; s.load = false; s.said = ''; root.dataset.on = 'wave' }
  /** One level up, as Back does on a CDJ: from the tracks to the names of the lists, and from there to the waveform. */
  function up(v) {
    if (s.panel) { if (s.panel === 'grid') leaveGrid(); s.panel = ''; return }
    if (s.on === 'search' && s.lit === 'list') s.lit = 'letters'
    else if (group() && s.lit === 'list') s.lit = 'side'
    else { shut(); return }
    s.load = false; paint(v)
  }
  function load() { player.load(s.ids[s.at]); s.text = ''; s.steps = []; shut() }
  function touchRow(at) {
    const v = player.view()
    // Touch: choose. Again: the word Load. On that: load it. So a track that plays is never replaced by one touch.
    if (at !== s.at || s.lit !== 'list') { s.at = at; s.lit = 'list'; s.load = false } else if (s.load) { load(); return } else s.load = true
    s.places[place()] = s.ids[s.at]
    paint(v)
  }
  /** Takes a letter. A finger types and the knob picks, so after a touch the knob is in the results. Nothing is added by itself: who types a whole word gets that word. */
  function type(c, v, touched = false) {
    if (c === 'list') { s.lit = 'list'; paint(v); return }
    if (c === 'delete') s.text = s.steps.pop() ?? ''
    else { s.steps.push(s.text); s.text += c }
    refresh(v)
    s.lit = s.text && (touched || s.ids.length <= rows.visible) ? 'list' : 'letters'
    paint(v)
  }
  const say = (words) => { s.said = words; s.saidTill = performance.now() + 4000 }

  // The rows of keys
  function panel(name) { if (s.panel === 'grid') leaveGrid(); s.panel = s.panel === name ? '' : name }
  function pairs() { jumpKeys.replaceChildren(...JUMPS[s.page].flatMap((n) => [K('left', `◀ ${beatsText(n)}`, () => player.press('jump', -n)), K('right', `${beatsText(n)} ▶`, () => player.press('jump', n))])) }
  function move(beats) { player.moveBars(beats); s.proposed = false }
  const doubts = (v) => v.grid === 'unsure' || v.grid === 'doubtful'
  function enterGrid() {
    s.panel = 'grid'; s.proposed = false
    // When the track itself says where the first beat is, start from there.
    const on = player.changesFallOn()
    if (on && on !== 1) { player.moveBars(on - 1); s.proposed = true }
  }
  function leaveGrid() { player.fixed = true; s.panel = '' }

  function paint(v) {
    root.dataset.on = s.on; root.dataset.lit = s.lit
    if (s.on === 'wave') return
    const names = group()
    side.replaceChildren(...(names ?? []).map((x, i) => K(i === s.view[s.on] ? 'on' : '', x.name, (now) => { s.view[s.on] = i; s.sort = null; s.lit = 'list'; refresh(now); paint(now) })))
    order.replaceChildren(...[['title', 'Track'], ['artist', 'Artist'], ['', ''], ['bpm', 'BPM'], ['', ''], ['key', 'Key']].map(([by, words]) => by ? K(sort() === by ? 'on' : '', words, (now) => { if (s.on === 'search') return; s.sort = by; refresh(now); paint(now) }) : T('')))
    rows.show(s.ids, s.at, v.with)
    for (const r of rows.rows) { r.e.classList.toggle('load', s.load && r.at === s.at); r.e.classList.toggle('tagged', tagged.has(r.id)) }
    letter.classList.toggle('high', s.at - rows.top >= rows.visible / 2)
    if (s.on === 'search') {
      put(text, s.text ? s.text.toUpperCase().replace(/ $/, ' ·') : 'Search'); text.classList.toggle('typed', Boolean(s.text))
      text.append(el('small', { textContent: `${s.ids.length.toLocaleString('en')} ${s.ids.length === 1 ? 'track' : 'tracks'}` }))
      const cell = (c, words = c.toUpperCase()) => { const can = s.letters.includes(c), b = K(`${can ? '' : 'dead'} ${s.lit === 'letters' && s.letters[s.key] === c ? 'on' : ''}`, words, (now) => { if (can) type(c, now, true) }); return b }
      board.replaceChildren($('line', [...KEYS[0]].map((c) => cell(c))), $('line', [...KEYS[1]].map((c) => cell(c))), $('line', [...KEYS[2]].map((c) => cell(c)), $('wide', cell(' ', 'Next word')), $('wide', cell('delete', '⌫')), $('wide', cell('list', 'List ▲'))))
    }
    const lists = s.on === 'tags' ? 'Tag list' : view()?.name
    put(back, '‹ Back')
    s.help = !s.ids.length ? s.on === 'tags' ? 'Nothing here yet. Press Tag track on a track in a list.' : 'Nothing found.'
      : s.lit === 'side' ? 'Turn to choose a list. Push to go in.' : s.lit === 'letters' ? 'Touch the letters, or turn and push. Grey ones lead to no track.' : v.playing ? 'Hold the knob to load.' : 'Push the knob to load.'
    s.where = s.on === 'search' ? '' : `${lists}, ${s.ids.length.toLocaleString('en')}`
  }
  pairs()

  return {
    lamp: (id) => id === s.on && 'ink',
    input(e, v) {
      const t = performance.now()
      if (e.id in LISTS || e.id === 'search' || e.id === 'tags') { if (e.kind === 'down') s.on === e.id ? shut() : open(e.id, v); return true }
      if (e.id === 'wave') { if (e.kind === 'down') { shut(); if (s.panel === 'grid') leaveGrid(); s.panel = '' } return true }
      if (e.id === 'up') { if (e.kind === 'down') up(v); return true }
      if (e.id === 'tag') {
        // In a list it is the chosen track. On the waveform it is the one that is on.
        const id = s.on === 'wave' ? v.track.id : s.ids[s.at]
        if (e.kind === 'down' && id !== undefined) { tagged.has(id) ? tagged.delete(id) : tagged.add(id); say(tagged.has(id) ? 'On the tag list.' : 'Taken off the tag list.'); if (s.on === 'tags') refresh(v); if (s.on !== 'wave') paint(v) }
        return true
      }
      if (e.id !== 'knob') return false

      if (e.kind === 'turn') {
        s.pressed = 0
        if (s.on === 'wave') {
          if (s.panel === 'grid') move(e.steps)
          // To the right comes closer.
          else s.zoom = Math.max(0, Math.min(WIDTHS.length - 1, s.zoom - e.steps))
          return true
        }
        if (s.lit === 'letters') s.key = ((s.key + e.steps) % s.letters.length + s.letters.length) % s.letters.length
        else if (s.lit === 'side') { s.view[s.on] = Math.max(0, Math.min(group().length - 1, s.view[s.on] + Math.sign(e.steps))); s.sort = null; refresh(v) }
        else {
          const step = reach(e.rate, s.ids.length)
          s.at = Math.max(0, Math.min(s.ids.length - 1, s.at + e.steps * step)); s.places[place()] = s.ids[s.at]; s.load = false
          if (step > 1) { put(letter, letterOf(s.ids[s.at], sort())); s.runs = t }
        }
        paint(v)
        return true
      }
      if (e.kind === 'down') { s.pressed = t; return true }
      const was = s.pressed
      s.pressed = 0
      if (!was) return true
      if (s.on === 'wave') { if (s.panel === 'grid') leaveGrid(); return true }
      if (s.lit === 'letters') { type(s.letters[s.key], v); return true }
      if (s.lit === 'side') s.lit = 'list'
      else if (!s.ids.length) return true
      else if (!v.playing) { load(); return true }
      else say('A track is playing. Keep the knob pressed to replace it.')
      paint(v)
      return true
    },

    frame(v, t) {
      const held = s.pressed ? (t - s.pressed) / HOLD : 0
      if (held >= 1) {
        if (s.on === 'wave') { s.pressed = 0; s.panel === 'grid' ? leaveGrid() : enterGrid() }
        else if (s.lit === 'list' && s.ids.length) { s.pressed = 0; load() }
      }
      if (s.on !== 'wave' && s.track !== player.serial) paint(v)
      s.track = player.serial
      root.dataset.panel = s.panel; root.dataset.on = s.on
      root.classList.toggle('looping', Boolean(v.loop)); root.classList.toggle('marked', Boolean(v.would))
      root.style.setProperty('--held', String(s.on !== 'wave' && s.lit === 'list' && v.playing ? Math.min(1, held) : 0))
      letter.classList.toggle('on', t - s.runs < 450)

      const want = WIDTHS[s.zoom]
      moving.seconds = Math.abs(moving.seconds - want) < .02 ? want : moving.seconds + (want - moving.seconds) * .3
      moving.draw(player, v)
      const mate = player.partner
      root.classList.toggle('two', Boolean(mate))
      if (mate && s.on === 'wave') { const w = mate.view(t); second.seconds = moving.seconds; second.draw(mate, w); put(otherWords, `Other player  ${w.bpm.toFixed(1)}  ${w.track.key}`) }
      else lamps.forEach((e, i) => { e.className = v.beat === i + 1 ? 'on' : '' })
      other.dataset.grid = v.grid
      all.draw(player, v)

      put(title, v.track.full); put(artist, v.track.artist); put(about, `${clock(v.length)}   ${v.track.bpm.toFixed(1)}   ${v.track.key}`)
      const loop = v.loop ? v.loop.beats ? beatsText(v.loop.beats) : `${v.loop.lap.toFixed(2)} s` : ''
      put(tabLoop, loop ? `Loop ${loop}` : 'Beat loop'); tabLoop.classList.toggle('on', s.panel === 'loop'); tabJump.classList.toggle('on', s.panel === 'jump')
      put(loopNow, loop ? `↻ ${loop}` : v.would ? `↻ ${v.would.beats ?? ''}` : `↻ ${beatsText(player.loopSize)}`)
      // How far 4, 8, 16 and 32 beats are from here: where a loop or a jump of that size would end.
      const beat = player.beat / (1 + v.tempo) / moving.seconds
      far.forEach((e, i) => { const at = .5 + [4, 8, 16, 32][i] * beat; e.style.left = `${at * 100}%`; e.hidden = at > .8 || at < (i ? .59 : .57) })
      put(on, loop ? `↻ ${loop}` : ''); if (s.on !== 'wave') put(where, s.where)
      loopKeys.forEach((e, i) => e.classList.toggle('on', v.loop?.beats === LOOPS[i]))
      put(quant, v.quantize ? 'Quantize' : 'Quantize off'); quant.classList.toggle('on', v.quantize); put(jump, `Jump ${beatsText(player.jumpSize)}`)
      const seconds = s.elapsed ? v.place / (1 + v.tempo) : v.left
      put(label, s.elapsed ? 'Time' : 'Remain'); put(big, clock(seconds)); put(small, `.${Math.floor(Math.max(0, seconds) * 10) % 10}`)
      time.classList.toggle('soon', v.playing && v.left < 30)
      slip.hidden = !v.slip
      put(tempo, percent(v.tempo)); put(bpm, v.bpm.toFixed(1)); put(key, v.track.key); put(lock, v.keyLock ? 'Key lock' : `Key ${v.bend >= 0 ? '+' : '−'}${Math.abs(v.bend).toFixed(1)}`)

      const falls = player.changesFallOn(), words = s.panel === 'grid' ? '' : v.grid === 'checking' ? 'Checking the first beat' : v.grid === 'unsure' ? 'First beat not sure. Hold the knob to set it.' : v.grid === 'doubtful' ? `First beat looks wrong: this track changes on beat ${falls}. Hold the knob to fix it.` : ''
      put(warn, words); warn.classList.toggle('on', Boolean(words))
      put(gridNote, s.proposed ? 'Proposed from the track itself' : falls === 1 ? 'The track changes on beat 1' : 'Turn the knob to move the red lines')
      if (s.on !== 'wave') { const alarm = t < s.saidTill; put(help, alarm ? s.said : s.help ?? ''); foot.classList.toggle('alarm', alarm) }
    },
  }
}

stage({
  name: 'Strip', line: 'Second round. It works like a CDJ-3000, and the waveform stays while you browse', mount, touch: true,
  top: ['browse', 'tags', 'playlist', 'search'], hidden: ['wave'],
  controls: [['cue', 'play'], ['in', 'end', 'exit'], ['four', 'eight'], ['loopknob'], ['back', 'ahead'], ['up', 'tag', 'knob']],
  knob: 'Browse, zoom',
  tries: [
    'Press Space to play. Turn the big knob (↑ ↓): the waveform comes closer or goes away. In a list, the same knob moves through the tracks.',
    'Press 4: a loop of 4 beats turns orange where it lies in the track. 4 again halves it, 8 doubles it, E leaves.',
    'Touch “Beat loop” in the top bar: eight sizes open under the waveform. Touch the orange one again to leave the loop.',
    'Now the same with the loop knob: L starts and leaves the loop, Z and X make it shorter and longer. Which way do you prefer?',
    'Press B to browse while a loop plays. The waveform stays on top. Press B again: you are back.',
    'Press F. Touch C, R, O, Next word, S, T: “The Crooked Station” is in the list. Grey letters lead to no track. Turn to it, and hold the knob to load while another track plays.',
    'Play “The Crooked Station”: its first beat is wrong. Hold Enter on the waveform to go from Zoom to Grid, as on a CDJ.',
    'Choose “2 players”: the other waveform stands above yours, so you can line up the beats by eye.',
  ],
})
