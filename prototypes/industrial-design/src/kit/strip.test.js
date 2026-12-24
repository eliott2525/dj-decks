// bun test src/kit/strip.test.js
import { expect, test } from 'bun:test'
import { advance, beatsText, bpmOf, LARGEST, lamps, listOf, PANEL, press, sizeOf, slide, slideOf, SMALLEST, spin, starting, touch, trackOf, turn, under, ZOOMS, zoneOf } from './strip.js'

const at = (beat, more) => Object.assign(starting('B'), { beat }, more)

test('player A starts inside a loop of 4 beats and waits, player B has no loop', () => {
  const a = starting('A'), b = starting('B')
  expect(sizeOf(a)).toBe(4); expect(a.beat > a.loop[0] && a.beat < a.loop[1]).toBe(true); expect(a.playing).toBe(false)
  expect(b.loop).toBe(null); expect([a.player, b.player]).toEqual([1, 2]); expect(trackOf(a)).not.toBe(trackOf(b))
  expect(lamps(a)).toMatchObject({ play: false, cue: true, 'loop-in': true, 'loop-out': true })
})
test('Loop in and Loop out by hand: the nearest beat, a zone that grows, and nothing more during the loop', () => {
  const s = at(63.8, { playing: true })
  press('loop-in', s); expect(zoneOf(s)).toEqual([64, 65])
  s.beat = 66.9; expect(zoneOf(s)).toEqual([64, 67])
  s.beat = 68.2; press('loop-out', s); expect(s.loop).toEqual([64, 68]); expect(s.beat).toBeCloseTo(64.2)
  expect(s.cue).toBe(64) // Loop in moves the cue point too.
  for (const id of ['loop-out', 'loop-in', 'loop-out']) { press(id, s); expect(s.loop).toEqual([64, 68]) } // A contact that bounces must not switch the loop off: see DECISIONS.md.
  press('loop-size', s); expect(s.loop).toBe(null); expect(lamps(s)['loop-in']).toBe(false)
  press('loop-out', s); expect(s.loop).toBe(null) // Without Loop in, there is nothing to end.
})
test('a loop by hand is at least one beat long', () => { const s = at(64.1); press('loop-in', s); press('loop-out', s); expect(s.loop).toEqual([64, 65]) })
test('without quantize, a loop starts where you press', () => { const s = at(64.3, { quantize: false }); press('loop-in', s); s.beat = 66.6; press('loop-out', s); expect(s.loop).toEqual([64.3, 66.6]) })
test('the loop knob: push to start and leave, a click for half or double', () => {
  const s = at(64.2)
  turn('loop-size', s, 1); expect([s.size, s.loop]).toEqual([8, null])
  press('loop-size', s); expect(s.loop).toEqual([64, 72])
  turn('loop-size', s, -2); expect(s.loop).toEqual([64, 66])
  turn('loop-size', s, -20); expect(sizeOf(s)).toBe(SMALLEST); expect(s.beat < s.loop[1]).toBe(true)
  turn('loop-size', s, 30); expect(sizeOf(s)).toBe(LARGEST)
  press('loop-size', s); expect(s.loop).toBe(null)
  press('loop-in', s); press('loop-size', s); expect(zoneOf(s)).toBe(null) // Pressed Loop in by mistake.
})
test('playing stays inside the loop, also when a step is longer than the loop', () => {
  const s = starting('A'); press('play', s)
  for (let i = 0; i < 900; i++) { advance(s, 0.05); expect(s.beat >= s.loop[0] && s.beat < s.loop[1]).toBe(true) }
  turn('loop-size', s, -7); advance(s, 0.05); expect(s.beat >= s.loop[0] && s.beat < s.loop[1]).toBe(true)
})
test('jumps go as far as the loop is long, and take the loop with them', () => {
  const s = at(64.2); press('jump-forward', s); expect(s.beat).toBeCloseTo(68.2); turn('loop-size', s, 1); press('jump-back', s); expect(s.beat).toBeCloseTo(60.2)
  const a = starting('A'), was = a.beat; press('jump-back', a); expect(a.loop).toEqual([184, 188]); expect(a.beat).toBeCloseTo(was - 4)
  const start = at(1); press('jump-back', start); expect(start.beat).toBe(0)
})
test('Cue goes back and waits', () => { const s = at(90, { cue: 64, playing: true }); press('cue', s); expect([s.beat, s.playing]).toEqual([64, false]); expect(lamps(s)).toMatchObject({ play: false, cue: true }) })
test('Cue while the track waits: the start point moves here, to the nearest beat', () => {
  const s = at(90.2, { cue: 64 }); press('cue', s); expect([s.cue, s.beat, s.playing]).toEqual([90, 90, false]); press('cue', s); expect(s.cue).toBe(90)
})
test('the tempo slider: faster is towards you, 8% to each side', () => {
  const s = starting('A'); slide(s, 0); expect(bpmOf(s)).toBeCloseTo(136 * 1.08); slide(s, 1); expect(bpmOf(s)).toBeCloseTo(136 * 0.92); slide(s, 0.505); expect(bpmOf(s)).toBe(136)
  slide(s, 0.3); expect(slideOf(s)).toBeCloseTo(0.3); slide(s, 1, 'x'); expect(s.pitch).toBeCloseTo(0.08)
})
test('the big knob zooms, and in the list it chooses and loads', () => {
  const s = starting('A'); turn('browse', s, 99); expect(ZOOMS[s.zoom]).toBe(2); turn('browse', s, -99); expect(ZOOMS[s.zoom]).toBe(32)
  touch(s, 100, 5); expect(s.on).toBe('browse')
  turn('browse', s, -3); const want = listOf(s)[s.row]; press('browse', s)
  expect(trackOf(s)).toBe(want); expect([s.on, s.loop, s.playing]).toEqual(['wave', null, false])
})
test('the glass: tabs, switches, and nothing elsewhere', () => {
  const s = starting('A')
  touch(s, 100, 5); touch(s, 100, 5); expect(s.on).toBe('wave') // Browse again goes back.
  expect(touch(s, 10, 20)).toBe(true); expect(s.slip).toBe(true); touch(s, 10, 38); expect(s.quantize).toBe(false); touch(s, 10, 55); expect(s.keyLock).toBe(false)
  for (const p of [[100, 50], [10, 5], [180, 40], [-3, 5], [PANEL.w + 1, 5]]) expect(under(s, ...p)).toBe(null)
  touch(s, 180, 5); expect(s.on).toBe('search')
  touch(s, 11 * 15.17 + 5, 88); expect(s.typed).toBe('L'); expect(listOf(s).every((t) => /\bL/i.test(`${t.title} ${t.artist}`))).toBe(true)
  touch(s, 5, 88); touch(s, 190, 110); expect(s.typed).toBe('L')
})
test('Fits now shows only the tracks that the tempo slider can reach', () => {
  const s = starting('A'); touch(s, 100, 5); const all = listOf(s).length
  touch(s, 10, 50); expect(s.fits).toBe(true); const some = listOf(s); expect(some.length > 0 && some.length < all).toBe(true); expect(some.every((t) => Math.abs(bpmOf(s) / t.bpm - 1) <= 0.06)).toBe(true); expect(some[s.row]).toBe(trackOf(s))
  slide(s, 0); expect(s.row < Math.max(1, listOf(s).length)).toBe(true)
  touch(s, 10, 32); expect([s.fits, listOf(s).length]).toEqual([false, all]); expect(under(s, 10, 75)).toBe(null)
})
test('a hand on the wheel: one turn is 1.8 seconds of music, and the edge only pushes', () => {
  const s = at(100); spin(s, 2 * Math.PI, true); expect(s.beat).toBeCloseTo(100 + (1.8 * 134) / 60)
  s.beat = 100; s.playing = true; spin(s, 2 * Math.PI, false); expect(s.beat - 100).toBeLessThan(0.6)
})
test('the end of the track stops the player', () => { const s = at(0); s.beat = trackOf(s).beats - 0.1; press('play', s); advance(s, 1); expect(s.playing).toBe(false) })
test('sizes in words', () => expect([1 / 32, 0.5, 1, 2.5, 64].map(beatsText)).toEqual(['1/32', '1/2', '1', '2.5', '64']))
