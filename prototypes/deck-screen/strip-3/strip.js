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
/** A worn contact gives two presses for one. Nobody pushes a knob twice in this many milliseconds. */
const BOUNCE = 300

function mount(screen, { player }) {
  const now = () => player.view()

  // The bar on top says which screen is on, and goes to it
  const tabs = { wave: 'Waveform', browse: 'Browse', search: 'Search' }
  const bar = $('bar', Object.entries(tabs).map(([on, words]) => K(`tab to-${on}`, words, () => go(on))))
  // The column on the left: which player this is, and three switches
  const number = T('digit'), which = $('number', T('label', 'Player'), number), slip = K('switch', 'Slip', () => player.press('slip', !now().slip))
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
  const does = T('does'), knobWords = $('knob-does', T('label', 'Knob'), does), right = $('right', loopBox, jumpBox, knobWords)
  // Below: the time, the tempo, and the whole track
  const time = T('time'), tempo = T('tempo'), bpm = T('bpm'), wholeCanvas = el('canvas')
  const facts = $('facts', $('fact remain', T('label', 'Remain'), time), $('fact', T('label', 'Tempo'), tempo)), bpmBox = $('box', T('label', 'BPM'), bpm), whole = $('whole', wholeCanvas)
  // While you look for a track: the time and the loop, next to the small waveform
  const smallTime = T('time'), smallLoop = T('small-loop'), glance = $('glance', smallTime, smallLoop)

  const lists = finder({ player, onload: () => go('wave') })
  const root = $('strip', which, bar, left, name, meterBox, tapeBox, right, facts, bpmBox, whole, glance, lists.root)
  screen.append(root)

  const track = new Track(tapeCanvas), meter = new Meter(meterCanvas), all = new Whole(wholeCanvas)
  const s = { on: 'wave', grid: false, before: null, proposed: false, zoom: 5, pressed: 0, drag: false, looped: 0, pushed: false, pushedAt: 0, sizedAt: -9999, forgot: 0, serial: player.serial }

  function go(on) {
    // Only a push of the knob keeps the red lines where they are now. Going somewhere else puts them back.
    if (s.grid) leaveGrid(false)
    s.pressed = 0; s.on = root.dataset.on = on
    if (on !== 'wave') lists.open(on, now())
  }
  /** In beats: what the loop knob is set to, or the loop that is on. */
  const beats = (v) => v.loop?.beats ?? player.loopSize
  function jump(way) { if (s.grid) { player.moveBars(way); s.proposed = false } else player.press('jump', way * beats(now())) }
  function enterGrid() {
    s.grid = true; s.proposed = false; s.before = { shift: player.barShift, fixed: player.fixed }
    // When the track itself says where the first beat is, start from there.
    const on = player.changesFallOn()
    if (on && on !== 1) { player.moveBars(on - 1); s.proposed = true }
  }
  function leaveGrid(keep) { if (keep) player.fixed = true; else player.putBars(s.before.shift, s.before.fixed); s.grid = false }

  function loopKnob(e, v) {
    if (e.kind === 'turn') {
      s.sizedAt = performance.now()
      if (!v.loop) player.loopSize = Math.max(SMALLEST, Math.min(LARGEST, player.loopSize * 2 ** e.steps))
      // The engine doesn't jump further than 64 beats, and the arrows jump by the length of the loop.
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
        // Pushing and turning at once also goes to the red lines. The first step only opens them: it may have moved them already.
        const opens = s.pressed && !s.drag && !s.grid
        s.pressed = 0
        if (opens) enterGrid()
        else if (s.grid) { player.moveBars(e.steps); s.proposed = false } else s.zoom = Math.max(0, Math.min(WIDTHS.length - 1, s.zoom - e.steps))
      } else if (e.kind === 'down') { s.pressed = performance.now(); s.drag = Boolean(e.drag) } else { if (s.pressed && s.grid) leaveGrid(true); s.pressed = 0 }
      return true
    },

    frame(v, t) {
      // Another track has its own red lines.
      if (s.serial !== player.serial) { s.serial = player.serial; s.grid = false; s.pressed = 0 }
      if (s.on === 'wave' && s.pressed && t - s.pressed >= HOLD) { s.pressed = 0; s.grid ? leaveGrid(true) : enterGrid() }
      // A Loop in that waits for longer than the longest loop was a mistake. Forget it, before it colours the whole track.
      if (v.would?.beats > LARGEST && t - s.forgot > 1000) { s.forgot = t; player.press('loopExit') }
      const mate = player.partner, want = WIDTHS[s.zoom], lit = (e, on) => e.classList.toggle('on', Boolean(on))
      root.dataset.on = s.on; root.dataset.grid = s.grid ? 'on' : ''
      root.classList.toggle('two', Boolean(mate)); root.classList.toggle('looping', Boolean(v.loop)); root.classList.toggle('marked', Boolean(v.would))
      bar.childNodes.forEach((e, i) => lit(e, Object.keys(tabs)[i] === s.on))

      track.seconds = Math.abs(track.seconds - want) < .02 ? want : track.seconds + (want - track.seconds) * .3
      track.draw(player, v)
      const loop = v.loop ? v.loop.beats ? beatsText(v.loop.beats) : `${v.loop.lap.toFixed(1)} s` : ''
      put(number, String((window.deck?.players.indexOf(player) ?? 0) + 1))
      if (s.on !== 'wave') { put(smallTime, clock(v.left)); smallTime.classList.toggle('soon', v.playing && v.left < 30); put(smallLoop, loop ? `Loop ${loop}` : t - s.sizedAt < 2000 ? `Loop ${beatsText(player.loopSize)}` : `${v.bpm.toFixed(1)} BPM`); lists.frame(v, t); return }

      if (mate) { const w = mate.view(t); meter.draw(mate, w, track.seconds); put(who, `Player ${window.deck ? window.deck.players.indexOf(mate) + 1 : 2}`); put(theirs, `${w.bpm.toFixed(1)}`) }
      all.draw(player, v)
      put(title, v.track.full); put(artist, v.track.artist); put(key, Math.abs(v.bend) < .05 ? v.track.key : `${v.track.key} ${v.bend > 0 ? '+' : '−'}${Math.abs(v.bend).toFixed(1)}`)
      lit(slip, v.slip); lit(quantize, v.quantize); lit(lock, v.keyLock)
      const words = loop || (v.would ? beatsText(v.would.beats) || '…' : beatsText(player.loopSize))
      put(size, words); size.dataset.long = words.length > 4 ? 'very' : words.length > 2 ? 'yes' : ''
      put(does, s.grid ? 'lines' : 'zoom')
      put(jumpWords, s.grid ? 'Red lines' : beatsText(beats(v)).length > 4 ? beatsText(beats(v)) : `Jump ${beatsText(beats(v))}`)
      put(time, clock(v.left)); time.classList.toggle('soon', v.playing && v.left < 30)
      put(tempo, percent(v.tempo)); put(bpm, v.bpm.toFixed(1))
      const say = s.grid ? s.proposed ? 'Red lines moved. Push to keep, or turn' : 'Turn to move the red lines, push to keep' : v.grid === 'unsure' ? 'First beat not sure. Hold the knob' : v.grid === 'doubtful' ? 'The red lines look wrong. Hold the knob' : ''
      put(note, say); lit(note, say)
    },
  }
}

stage({
  name: 'Strip 3', line: 'Third round: the layout you liked, with fewer buttons', mount, touch: true, rest: [],
  hidden: ['wave', 'browse', 'search', 'back', 'ahead'],
  controls: [['cue', 'play'], ['in', 'end'], ['loopknob'], ['knob']],
  knob: 'Zoom, browse', below: 150,
  tries: [
    'Press Space to play. Press L: a loop of 4 beats turns orange where it lies in the track. At its end, the white line is on its first beat again. To the right you see what comes after the loop.',
    'Z makes the loop half as long, X double. L leaves it. This is one knob: push it to start and leave, turn it for the size.',
    'Now by hand: I is Loop in, O is Loop out. O again leaves the loop. Pressed I by mistake? L forgets it.',
    'Turn the big knob (↑ ↓): the waveform comes closer or goes away.',
    'Touch Browse in the bar on top, and turn the same knob. Touch Waveform: you are back.',
    'Touch Search, then L, A, T, Next word, L, I: “Late Light” is in the list. Hold the knob (Enter) to load it while another track plays.',
    'Load “The Crooked Station” and play it: its red lines are wrong. Hold Enter: they move to where the track changes. Push Enter to keep them. Touch Waveform to put them back.',
    'Choose “2 players”. The short lines on top of the waveform are the beats of the other player. Zoom in, and turn the edge of the wheel (N, M) until red stands on red.',
  ],
})
