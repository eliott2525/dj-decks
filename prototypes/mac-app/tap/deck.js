// The place in the music, also at half speed, and what a tap means. No drawing here.
import { app, play } from '../core/store.js'
import { barLength, copy, mod, nearestOne, setOne, setOneFrom } from '../core/grid.js'
import { places } from '../core/music.js'

// Half speed is only for tracks without sound: then this file keeps the time, and the core only knows that something plays.
let slow = null
const clamp = (t, b) => Math.max(0, Math.min(t.beats - .01, b))
export const deck = {
  half: false,
  get track() { return app.track(play.id) },
  get on() { return play.on },
  at() {
    const t = deck.track
    if (!t) return 0
    if (!slow || !play.on) return play.at()
    let b = slow.beat + (performance.now() - slow.since) * t.bpm / 120000
    if (slow.loop && b >= slow.loop[1]) b = slow.loop[0] + (b - slow.loop[0]) % (slow.loop[1] - slow.loop[0])
    if (b >= t.beats) { slow = null; play.stop(); return app.playing.beat = t.beats }
    return b
  },
  start(id, beat, loop = null) {
    const t = app.track(id); beat = clamp(t, beat)
    if (loop && !(beat >= loop[0] && beat < loop[1])) loop = null
    slow = deck.half && !t.mine ? { beat, loop, since: performance.now() } : null
    play.start(id, beat, { loop })
  },
  stop() { const b = deck.at(); play.stop(); app.playing.beat = b; slow = null },
  /** Puts a track on the machine without playing it. */
  load(id, beat) { play.stop(); slow = null; app.playing = { id, on: false, beat: clamp(app.track(id), beat), loop: null }; app.tell('play') },
  /** Another place in the same track. It plays on if it played. */
  to(beat) { const t = deck.track; if (!t) return; if (play.on) deck.start(t.id, beat, app.playing.loop); else app.playing.beat = clamp(t, beat) },
  setHalf(on) { const b = deck.at(), was = play.on, loop = app.playing.loop; deck.half = on; if (was) deck.start(play.id, b, loop) },
}

/**
 * Which kick does a tap mean? A hand is more often late than early. A tap up to 60% of a beat after a kick belongs to that kick.
 * The last 40% before a kick belongs to the kick that comes. At 130 BPM: up to 275 ms late, or up to 185 ms early.
 */
export const beatOfTap = (place) => Math.floor(place + .4)

/**
 * All taps at one place of a track are one group, and one step for undo.
 *   taps   the beats you tapped     sure   the last answer that you gave twice, or null
 *   base   the lines before the first tap
 *   quiet  nothing asked about this track: one tap only counts, and the second one on the same beat of the bar moves the line
 */
export const newGroup = (t, place, quiet = false) => ({ id: t.id, place, quiet, base: copy(t.grid), was: t.checked, taps: [], sure: null, kept: false })
/** One more tap. Gives what it means: 'first', 'sure', 'faster' (sure, and the lines ran at half speed) or 'apart' (the taps don't agree). */
export function addTap(g, beat, still) {
  const bar = barLength(g.base), before = g.taps.at(-1)
  g.taps.push(beat)
  if (still) { g.sure = { beat, tempo: g.base.tempo, times: 1 }; return 'sure' }
  if (before === undefined) return 'first'
  const same = mod(beat - before, bar) === 0
  // You count each 4 beats and the lines only each 8: then the lines are too slow, and your taps say it.
  const faster = g.base.tempo === .5 && mod(beat - before, 4) === 0 && (!same || g.sure?.tempo === 1)
  if (!same && !faster) return 'apart'
  const again = g.sure && mod(g.sure.beat - beat, faster ? 4 : bar) === 0
  g.sure = { beat, tempo: faster ? 1 : g.base.tempo, times: again ? g.sure.times + 1 : 2 }
  return faster ? 'faster' : 'sure'
}

/** Where a new first beat begins, when it isn't for the whole track: the change of the sound that you listen to. */
export function edge(t, beat, place) {
  const p = place !== null ? places(t)[place].beat : null
  if (p !== null && Math.abs(beat - p) < 40) return p
  return t.changes.findLast?.((c) => c.beat <= beat + 2)?.beat ?? 0
}
/**
 * The lines after a tap. reach: 'whole' track, 'here' (from the change on), or 'before' (only up to the change `until`).
 */
export function gridOf(t, base, beat, reach, place, until = null) {
  const bar = barLength(base)
  if (reach === 'here') { const e = edge(t, beat, place); return setOneFrom(base, beat + Math.round((e - beat) / bar) * bar) }
  if (reach === 'before' && until !== null) {
    const g = copy(base), one = nearestOne(base, until)
    g.parts = [{ from: 0, one: beat }, { from: one, one }]
    return g
  }
  return setOne(base, beat)
}
