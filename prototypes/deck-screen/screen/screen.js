// The screen of the player, fourth round. Everything stands where a CDJ-3000 has it (manual, pages 19 to 23). Only the colours, the
// letters and the finish are ours. What our player can't do has no place here: hot cues, key shift, sync.
import { put } from '../core/list.js'
import { beatsText, clock, percent } from '../core/player.js'
import { el, stage } from '../core/stage.js'
import { fitsKey } from '../core/library.js'
import { browser } from './browse.js'
import { card, cover } from './cover.js'
import { icon } from './icons.js'
import { $, K, masterOf, numberOf, T } from './parts.js'
import { Meter, Track, Whole } from './wave.js'

const HOLD = 600
/** Seconds of music across the waveform, from close to far. A CDJ-3000 begins with about 33: 71 beats at 128 BPM. */
const WIDTHS = [2, 3, 4, 6, 8, 12, 16, 24, 33, 48]
const SMALLEST = 1 / 32, LARGEST = 64
/** A worn contact gives two presses for one. Nobody pushes a knob twice in this many milliseconds. */
const BOUNCE = 300
const LOOPS = [1 / 4, 1 / 2, 1, 2, 4, 8, 16, 32], JUMPS = [1, 4, 16, 32]

function mount(screen, { player }) {
  const now = () => player.view()
  // The top: where the track comes from, the track, and two keys that open a row under the waveform
  const picture = el('canvas', { className: 'cover' }), title = T('title'), length = T('length'), tempoOf = T('tempo-of'), keyOf = T('key-of')
  const track = K('track', [picture, $('words', $('title-line', icon('note'), title), $('facts', length, tempoOf, keyOf, icon('info')))], () => toggle('info'))
  const loopKey = K('opens', [T('', 'Beat'), T('', 'loop')], () => toggle('loop')), jumpKey = K('opens', [T('', 'Beat'), T('', 'jump')], () => toggle('jump'))
  const top = $('top', $('source', icon('usb'), T('', 'USB')), track, $('tools', loopKey, jumpKey))
  // The two players, beat by beat
  const meterCanvas = el('canvas'), mine = T('mine'), theirs = T('theirs'), phase = $('phase', $('who', theirs, mine), meterCanvas)
  // The waveform, and what stands under it
  const waveCanvas = el('canvas'), loopWords = T('n'), loopMark = $('loop-mark', icon('loop'), loopWords), zoom = T('', 'Zoom'), grid = T('', 'Grid'), mode = $('mode', zoom, grid), about = card(), over = $('over', about.root)
  const wave = $('wave', waveCanvas, loopMark, mode)
  // The rows of keys
  const loopKeys = LOOPS.map((n) => K('size', beatsText(n), () => loopTo(n))), jumpKeys = JUMPS.map((n) => $('pair', K('go', '◀', () => jump(-n)), T('n', String(n)), K('go', '▶', () => jump(n))))
  const reset = K('size', 'Reset', () => player.putBars(player.analysed, false)), rowsOf = { loop: $('row-of loops', loopKeys), jump: $('row-of jumps', jumpKeys), grid: $('row-of grids', K('size', '◀ 1 beat', () => player.moveBars(-1)), K('size', '1 beat ▶', () => player.moveBars(1)), reset) }
  // Below: the player, the times, the tempo, and the whole track
  const playerBox = () => { const n = T('n'); return [$('player', T('label', 'Player'), n), n] }, bpmBox = () => { const n = T('n'), part = T('part'), m = T('master-word', 'Master'); return { e: $('bpm-box', T('label', 'BPM'), m, $('v', n, part)), n, part } }
  const [box, number] = playerBox(), slip = K('flag slip', 'Slip', () => player.press('slip', !now().slip))
  const timeName = T('label'), time = T('time'), part = T('part'), timeKey = K('time-of', [timeName, $('v', time, part)], () => { s.gone = !s.gone })
  const tempo = T('v'), range = T('range'), smallRange = T('range'), bpm = bpmBox(), quantize = K('little quantize', [T('label', 'Quantize'), T('v', '1')], () => player.press('quantize', !now().quantize)), jumpSize = T('v'), jumpBox = K('little jump', [T('label', 'Beat jump'), jumpSize], () => toggle('jump'))
  const mt = K('flag mt', 'MT', () => player.press('keyLock', !now().keyLock)), key = T('v'), wholeCanvas = el('canvas')
  const below = $('below', box, slip, timeKey, $('tempo-box', T('label', 'Tempo'), range, tempo), bpm.e, quantize, jumpBox, $('whole', wholeCanvas), mt, $('key-box', T('label', 'Key'), key))
  // The same in one line, under a list. Touch it to go back to the waveform.
  const [stripBox, stripNumber] = playerBox(), stripTime = T('v'), stripCanvas = el('canvas'), stripTempo = T('v'), stripKey = T('v'), stripBpm = bpmBox()
  const strip = K('strip', [stripBox, $('time-of', T('label', 'Remain'), stripTime), $('whole', stripCanvas), $('pair-of', $('', T('mt-word', 'MT'), smallRange), $('', stripKey, stripTempo)), stripBpm.e], () => go('wave'))

  const lists = browser({ player, onload: () => go('wave'), onleave: () => go('wave') })
  const root = $('deck', $('playing', top, phase, wave, over, Object.values(rowsOf), below), $('looking', lists.root, strip))
  screen.append(root)

  const tape = new Track(waveCanvas), meter = new Meter(meterCanvas), whole = new Whole(wholeCanvas, true), small = new Whole(stripCanvas, false)
  const s = { on: 'wave', open: '', zoom: 8, pressed: 0, drag: false, gone: false, looped: 0, pushed: false, pushedAt: 0, forgot: 0, serial: player.serial }

  function go(on) { s.pressed = 0; if (s.open === 'grid' || s.open === 'info') s.open = ''; s.on = root.dataset.on = on; if (on !== 'wave') lists.open(on, now()) }
  function toggle(row) { s.open = s.open === row ? '' : row }
  function jump(beats) { player.press('jump', beats); player.jumpSize = Math.abs(beats) }
  function loopTo(n) {
    const v = now(), on = v.loop?.beats
    player.loopSize = n
    if (!v.loop) { player.press('loopBeats', n); return }
    if (on === n) { player.press('loopExit'); return }
    const steps = on ? Math.log2(n / on) : NaN
    if (Number.isInteger(steps)) for (let i = 0; i < Math.abs(steps); i++) player.press(steps > 0 ? 'double' : 'halve')
    else { player.press('loopExit'); player.press('loopBeats', n) }
  }
  function loopKnob(e, v) {
    if (e.kind === 'turn') {
      if (!v.loop) player.loopSize = Math.max(SMALLEST, Math.min(LARGEST, player.loopSize * 2 ** e.steps))
      else for (let i = 0, n = v.loop.beats ?? 1; i < Math.abs(e.steps); i++) { n *= e.steps > 0 ? 2 : .5; if (n <= LARGEST) player.press(e.steps > 0 ? 'double' : 'halve') }
    } else {
      // Push: leaves the loop that is on, or the one that Loop in began. Without one, it starts a loop.
      const push = () => { const t = performance.now(); if (t - s.pushedAt < BOUNCE) return; s.pushedAt = t; player.press(v.loop || v.would ? 'loopExit' : 'loopBeats', player.loopSize) }
      // It counts from the moment the knob goes down. Only the mouse must wait: it may still turn.
      if (e.kind === 'down') { s.pushed = !e.drag; if (s.pushed) push() } else { if (!s.pushed && !e.turned) push(); s.pushed = false }
    }
    return true
  }
  function loopOut(v) {
    const t = performance.now()
    // The same button leaves the loop. A button that bounces must not.
    if (!v.loop) { player.press('loopOut'); s.looped = t } else if (t - s.looped > 500) player.press('loopExit')
    return true
  }
  const decimals = (x, box) => { const [a, b] = x.toFixed(1).split('.'); put(box.n, a); put(box.part, `.${b}`) }

  return {
    // For tests: what is on the screen now.
    get seen() { return { ...s, zone: tape.zone, now: tape.now, width: waveCanvas.width, seconds: tape.seconds, list: lists.seen } },
    lamp: (id) => id === s.on ? 'ink' : '',
    input(e, v) {
      if (e.id === 'browse' || e.id === 'search') { if (e.kind === 'down') go(e.id === s.on ? 'wave' : e.id); return true }
      if (e.id === 'wave') { if (e.kind === 'down') go('wave'); return true }
      if (e.id === 'up') { if (e.kind === 'down') s.on === 'wave' ? s.open = '' : lists.up(); return true }
      if (e.id === 'loopknob') return loopKnob(e, v)
      if (e.id === 'end') return e.kind === 'down' ? loopOut(v) : true
      if (e.id === 'back' || e.id === 'ahead') { if (e.kind === 'down') player.press('jump', (e.id === 'back' ? -1 : 1) * player.jumpSize); return true }
      if (e.id !== 'knob') return false
      if (s.on !== 'wave') return lists.knob(e, v)
      // As on a CDJ: turning zooms. A hold goes to Grid, where turning moves the marks of the bars, and a hold goes back.
      if (e.kind === 'turn') { s.pressed = 0; if (s.open === 'grid') player.moveBars(e.steps); else s.zoom = Math.max(0, Math.min(WIDTHS.length - 1, s.zoom - e.steps)) }
      else s.pressed = e.kind === 'down' ? performance.now() : 0
      return true
    },

    frame(v, t) {
      // Another track: close what belonged to the last one.
      if (s.serial !== player.serial) { s.serial = player.serial; s.open = ''; s.pressed = 0 }
      if (s.on === 'wave' && s.pressed && t - s.pressed >= HOLD) { s.pressed = 0; s.open = s.open === 'grid' ? '' : 'grid' }
      // A Loop in that waits for longer than the longest loop was a mistake. Forget it, before it colours the whole track.
      if (v.would?.beats > LARGEST && t - s.forgot > 1000) { s.forgot = t; player.press('loopExit') }
      root.dataset.on = s.on; root.dataset.open = s.open
      const lit = (e, on) => e.classList.toggle('on', Boolean(on)), mate = player.partner, first = masterOf(t), master = first === player
      root.classList.toggle('master', master); root.classList.toggle('looping', Boolean(v.loop)); root.classList.toggle('two', Boolean(mate))
      root.classList.toggle('soon', v.playing && v.left < 30)
      for (const e of [range, smallRange]) put(e, Math.abs(v.tempo) > .1005 ? '±16' : '±10')
      const id = numberOf(player), fits = !master && first && fitsKey(v.track, first.track), sounds = Math.abs(v.bend) < .05 ? v.track.key : `${v.track.key}${v.bend > 0 ? '+' : '−'}${Math.abs(v.bend).toFixed(1)}`

      if (s.on !== 'wave') {
        put(stripNumber, String(id)); put(stripTime, clock(v.left).padStart(5, '0')); put(stripTempo, percent(v.tempo, 2)); put(stripKey, sounds); lit(stripKey, fits); decimals(v.bpm, stripBpm)
        lit(strip.querySelector('.mt-word'), v.keyLock); small.draw(player, v); lists.frame(v, t); return
      }

      const want = WIDTHS[s.zoom]
      tape.seconds = Math.abs(tape.seconds - want) < .02 ? want : tape.seconds + (want - tape.seconds) * .3
      tape.draw(player, v); meter.draw(player, v, t); whole.draw(player, v)
      const drawn = `${v.track.id} ${picture.clientWidth}`
      if (s.drawn !== drawn) { s.drawn = drawn; cover(picture, v.track) }
      put(title, v.track.full); put(length, clock(v.track.seconds).padStart(5, '0')); put(tempoOf, v.track.bpm.toFixed(1)); put(keyOf, v.track.key)
      if (s.open === 'info') about.show(v.track, master ? null : first?.track)
      lit(loopKey, s.open === 'loop'); lit(jumpKey, s.open === 'jump'); lit(zoom, s.open !== 'grid'); lit(grid, s.open === 'grid')
      put(mine, `Player ${id}`)
      if (mate) put(theirs, `Player ${numberOf(mate)}`)
      const size = v.loop ? v.loop.beats ? beatsText(v.loop.beats) : `${v.loop.lap.toFixed(1)} s` : v.would?.beats ? beatsText(v.would.beats) : beatsText(player.loopSize)
      put(loopWords, size); lit(loopMark, v.loop)
      loopKeys.forEach((b, i) => lit(b, v.loop && v.loop.beats === LOOPS[i]))
      put(number, String(id)); lit(slip, v.slip); lit(quantize, v.quantize); lit(mt, v.keyLock); put(jumpSize, String(player.jumpSize))
      const shown = s.gone ? v.place / (1 + v.tempo) : v.left
      put(timeName, s.gone ? 'Time' : 'Remain'); put(time, clock(shown).padStart(5, '0')); put(part, `.${String(Math.floor(shown * 1000 % 1000)).padStart(3, '0')}`)
      put(tempo, percent(v.tempo, 2)); decimals(v.bpm, bpm); put(key, sounds); lit(key, fits)
    },
  }
}

stage({
  name: 'The screen', line: 'Laid out like a CDJ-3000, in our own colours', mount, touch: true, rest: [],
  top: ['browse', 'search'], hidden: ['up', 'wave'],
  controls: [['cue', 'play'], ['in', 'end'], ['back', 'ahead'], ['loopknob'], ['knob']],
  knob: 'Zoom, browse', below: 260,
  tries: [
    'Press Browse (B) above the screen and turn the big knob (↑ ↓). The right side follows: cover, BPM, key and the rest of the track you are on.',
    'Touch Info or Preview on top: one hides the right side, the other shows the small waveforms.',
    'On the left, touch Artist, BPM, Key or Playlist. Push the knob (Enter) to open one, touch the arrow to go back.',
    'Push the knob on a track to load it. While a track plays, hold it. B again, or a touch on the line at the bottom, goes back to the waveform.',
    'Press Search (F) and touch 1, 2, 8: the tracks of 128 BPM. Or the first letters of a title or an artist.',
    'On the waveform, touch Beat loop and then a size. Touch the orange one again to leave. The loop knob (L, Z, X) does the same.',
    'Choose “2 players” and play both. The one that has played the longest is the master: its BPM is orange.',
  ],
})
