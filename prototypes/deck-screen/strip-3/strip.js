// Third round of Strip. Laid out like the screen of a CDJ-2000NXS2, with most of its keys taken away.
// Three screens: the waveform, the list and the search. On the waveform the knob zooms, in a list it moves through the tracks.
import { put } from '../core/list.js'
import { beatsText, clock, percent } from '../core/player.js'
import { el, stage } from '../core/stage.js'
import { Whole } from '../core/wave.js'
import { finder } from './finder.js'
import { $, K, T } from './parts.js'
import { Meter, Track } from './track.js'

const HOLD = 600
/** Seconds of music across the waveform, from close to far. */
const WIDTHS = [2, 3, 4, 6, 8, 12, 16, 24, 32]
/** The third round has one number for loops and jumps: what the loop knob is set to, or the loop that is on. */
const SMALLEST = 1 / 32, LARGEST = 64

function mount(screen, { player }) {
  const now = () => player.view()

  // The bar on top says which screen is on, and goes to it
  const tabs = { wave: 'Waveform', browse: 'Browse', search: 'Search' }
  const bar = $('bar', Object.entries(tabs).map(([on, words]) => K(`tab to-${on}`, words, () => go(on))))
  // The column on the left: which player this is, and three switches
  const number = T('number'), slip = K('switch', 'Slip', () => player.press('slip', !now().slip))
  const quantize = K('switch', 'Quantize', () => player.press('quantize', !now().quantize)), lock = K('switch', 'Key lock', () => player.press('keyLock', !now().keyLock))
  const left = $('left', slip, quantize, lock)
  // The track
  const title = T('title'), artist = T('artist'), key = T('key-of'), name = $('name', title, artist, key)
  // What the other player does, on the same scale as the waveform under it
  const meterCanvas = el('canvas'), who = T('who'), theirs = T('theirs'), meterBox = $('meter', meterCanvas, who, theirs)
  const tapeCanvas = el('canvas'), note = T('note'), tapeBox = $('tape', tapeCanvas, note)
  // The column on the right: the loop, the jumps, and what the knob does
  const size = T('size'), loopBox = $('loop', T('label', 'Loop'), size)
  const jumpWords = T('label'), back = K('arrow', '◀', () => jump(-1)), ahead = K('arrow', '▶', () => jump(1)), jumpBox = $('jump', jumpWords, $('arrows', back, ahead))
  const pill = $('pill', T('zoom', 'Zoom'), T('grid', 'Grid')), right = $('right', loopBox, jumpBox, pill)
  // Below: the time, the tempo, and the whole track
  const time = T('time'), tempo = T('tempo'), bpm = T('bpm'), wholeCanvas = el('canvas')
  const facts = $('facts', $('fact remain', T('label', 'Remain'), time), $('fact', T('label', 'Tempo'), tempo)), bpmBox = $('box', T('label', 'BPM'), bpm), whole = $('whole', wholeCanvas)
  // While you look for a track: the time and the loop, next to the small waveform
  const smallTime = T('time'), smallLoop = T('small-loop'), glance = $('glance', smallTime, smallLoop)

  const lists = finder({ player, onload: () => go('wave') })
  const root = $('strip', number, bar, left, name, meterBox, tapeBox, right, facts, bpmBox, whole, glance, lists.root)
  screen.append(root)

  const track = new Track(tapeCanvas), meter = new Meter(meterCanvas), all = new Whole(wholeCanvas)
  const s = { on: 'wave', grid: false, proposed: false, zoom: 5, pressed: 0, drag: false, looped: 0, pushed: false }

  function go(on) {
    if (s.grid) leaveGrid()
    s.pressed = 0; s.on = root.dataset.on = on
    if (on !== 'wave') lists.open(on, now())
  }
  /** In beats: what the loop knob is set to, or the loop that is on. */
  const beats = (v) => v.loop?.beats ?? player.loopSize
  function jump(way) { if (s.grid) { player.moveBars(way); s.proposed = false } else player.press('jump', way * beats(now())) }
  function enterGrid() {
    s.grid = true; s.proposed = false
    // When the track itself says where the first beat is, start from there.
    const on = player.changesFallOn()
    if (on && on !== 1) { player.moveBars(on - 1); s.proposed = true }
  }
  function leaveGrid() { player.fixed = true; s.grid = false }

  function loopKnob(e, v) {
    if (e.kind === 'turn') {
      const more = e.steps > 0
      if (v.loop) player.press(more ? 'double' : 'halve'); else player.loopSize = Math.max(SMALLEST, Math.min(LARGEST, player.loopSize * (more ? 2 : .5)))
    } else {
      // A push counts from the moment the knob goes down. Only the mouse must wait: it may still turn.
      const push = () => player.press(v.loop ? 'loopExit' : 'loopBeats', player.loopSize)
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

  return {
    // For tests: what is on the screen now.
    get seen() { return { ...s, zone: track.zone, now: track.now, width: tapeCanvas.width, seconds: track.seconds, list: lists.seen } },
    input(e, v) {
      if (e.id in tabs) { if (e.kind === 'down') go(e.id === s.on ? 'wave' : e.id); return true }
      if (e.id === 'loopknob') return loopKnob(e, v)
      if (e.id === 'end') return e.kind === 'down' ? loopOut(v) : true
      if (e.id === 'back' || e.id === 'ahead') { if (e.kind === 'down') jump(e.id === 'back' ? -1 : 1); return true }
      if (e.id !== 'knob') return false
      if (s.on !== 'wave') return lists.knob(e, v)
      if (e.kind === 'turn') {
        // Pushing and turning at once also moves the red lines.
        if (s.pressed && !s.drag && !s.grid) enterGrid()
        s.pressed = 0
        if (s.grid) { player.moveBars(e.steps); s.proposed = false } else s.zoom = Math.max(0, Math.min(WIDTHS.length - 1, s.zoom - e.steps))
      } else if (e.kind === 'down') { s.pressed = performance.now(); s.drag = Boolean(e.drag) } else { if (s.pressed && s.grid) leaveGrid(); s.pressed = 0 }
      return true
    },

    frame(v, t) {
      if (s.on === 'wave' && s.pressed && t - s.pressed >= HOLD) { s.pressed = 0; s.grid ? leaveGrid() : enterGrid() }
      const mate = player.partner, want = WIDTHS[s.zoom], lit = (e, on) => e.classList.toggle('on', Boolean(on))
      root.dataset.on = s.on; root.dataset.grid = s.grid ? 'on' : ''
      root.classList.toggle('two', Boolean(mate)); root.classList.toggle('looping', Boolean(v.loop)); root.classList.toggle('marked', Boolean(v.would))
      bar.childNodes.forEach((e, i) => lit(e, Object.keys(tabs)[i] === s.on))

      track.seconds = Math.abs(track.seconds - want) < .02 ? want : track.seconds + (want - track.seconds) * .3
      track.draw(player, v)
      const loop = v.loop ? v.loop.beats ? beatsText(v.loop.beats) : `${v.loop.lap.toFixed(1)} s` : ''
      put(number, String((window.deck?.players.indexOf(player) ?? 0) + 1))
      if (s.on !== 'wave') { put(smallTime, clock(v.left)); put(smallLoop, loop ? `Loop ${loop}` : `${v.bpm.toFixed(1)} BPM`); lists.frame(v, t); return }

      if (mate) { const w = mate.view(t); meter.draw(mate, w, track.seconds); put(who, String(window.deck ? window.deck.players.indexOf(mate) + 1 : 2)); put(theirs, w.bpm.toFixed(1)) }
      all.draw(player, v)
      put(title, v.track.full); put(artist, v.track.artist); put(key, Math.abs(v.bend) < .05 ? v.track.key : `${v.track.key} ${v.bend > 0 ? '+' : '−'}${Math.abs(v.bend).toFixed(1)}`)
      lit(slip, v.slip); lit(quantize, v.quantize); lit(lock, v.keyLock)
      const words = loop || (v.would ? beatsText(v.would.beats) || '…' : beatsText(player.loopSize))
      put(size, words); size.dataset.long = String(words.length > 2)
      put(jumpWords, s.grid ? 'Red lines' : `Jump ${beatsText(beats(v))}`)
      put(time, clock(v.left)); time.classList.toggle('soon', v.playing && v.left < 30)
      put(tempo, percent(v.tempo)); put(bpm, v.bpm.toFixed(1))
      const say = s.grid ? `${s.proposed ? 'Moved to where the track changes. ' : ''}Turn to move the red lines, push when they are right` : v.grid === 'unsure' ? 'First beat not sure. Hold the knob' : v.grid === 'doubtful' ? 'The red lines look wrong. Hold the knob' : ''
      put(note, say); lit(note, say)
    },
  }
}

stage({
  name: 'Strip 3', line: 'Third round: the layout you liked, with fewer buttons', mount, touch: true, rest: [],
  hidden: ['wave', 'browse', 'search', 'back', 'ahead'],
  controls: [['cue', 'play'], ['in', 'end'], ['loopknob'], ['knob']],
  knob: 'Zoom, browse',
  tries: [
    'Press Space to play. Press L: a loop of 4 beats turns orange where it lies in the track. At its end, the white line is on its first beat again. To the right you see what comes after the loop.',
    'Z makes the loop half as long, X double. L leaves it. This is one knob: push it to start and leave, turn it for the size.',
    'Now by hand: I is Loop in, O is Loop out. O again leaves the loop.',
    'Turn the big knob (↑ ↓): the waveform comes closer or goes away.',
    'Touch Browse in the bar on top, and turn the same knob. Touch Waveform: you are back.',
    'Touch Search, then L, A, T, Next word, L, I: “Late Light” is in the list. Hold the knob (Enter) to load it while another track plays.',
    'Load “The Crooked Station” and play it: its red lines are wrong. Hold Enter: they move to where the track changes. Push Enter to keep them.',
    'Choose “2 players”. The short lines on top of the waveform are the beats of the other player. Turn the edge of the wheel until red stands on red.',
  ],
})
