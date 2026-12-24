// The loop is one zone where it lies in the track, in every state. Run: bun test strip-3/track.test.js
import { afterAll, beforeAll, expect, test } from 'bun:test'
import { Player } from '../core/player.js'
import { beatLines } from '../core/wave.js'
import { Meter, stretch, Track, zoneOf } from './track.js'

const BPM = 136, BEAT = 60 / BPM, FIRST = .05, W = 938, LENGTH = 227
const SIZES = [1 / 32, 1 / 16, 1 / 8, 1 / 4, 1 / 2, 1, 2, 4, 8, 16, 32, 64], ZOOMS = [2, 12, 32]
const at = (beat) => FIRST + beat * BEAT
/** What `player.view()` gives, as far as the waveform reads it. */
const view = (place, more = {}) => ({ place, length: LENGTH, tempo: 0, loop: null, mark: null, would: undefined, ghost: null, cue: 0, grid: 'sure', ...more })
const looped = (place, beat, beats, more) => view(place, { loop: { start: at(beat), length: beats * BEAT, beats }, ...more })
/** The real counting of beats and bars, without the sound. */
const player = (more = {}) => Object.assign(Object.create(Player.prototype), { track: { bpm: BPM, first: FIRST, seconds: LENGTH }, barShift: 0, bands: { data: new Uint8Array(3000).fill(200), ready: 1000 } }, more)

// Geometry

test('the loop stays at its own place in the track, lap after lap', () => {
  for (const seconds of ZOOMS) for (const beats of SIZES) for (const tempo of [-.08, 0, .06]) {
    const start = at(100), length = beats * BEAT, scale = W / seconds / (1 + tempo)
    for (let i = 0; i < 200; i++) {
      const place = start + (i * .0618 * length) % length, map = stretch(looped(place, 100, beats, { tempo }), W, seconds), zone = zoneOf(looped(place, 100, beats, { tempo }), map)
      expect(map.now).toBe(W / 2)
      expect(map.scale).toBeCloseTo(scale, 9)
      expect(zone.from).toBeCloseTo(Math.max(0, W / 2 + (start - place) * scale), 6)
      expect(zone.to).toBeCloseTo(Math.min(W, W / 2 + (start + length - place) * scale), 6)
      expect(zone).toMatchObject({ on: true, open: false, starts: (place - start) * scale <= W / 2, ends: (start + length - place) * scale <= W / 2 })
      // The line of now is always in the loop.
      expect(zone.from).toBeLessThanOrEqual(map.now); expect(zone.to).toBeGreaterThanOrEqual(map.now)
    }
  }
})

test('at the end of a lap, the line is on the start again, and the track after the loop is on the right', () => {
  const before = looped(at(104) - 1e-6, 100, 4), after = looped(at(100), 100, 4)
  expect(zoneOf(before, stretch(before, W, 12)).to).toBeCloseTo(W / 2, 3)
  const map = stretch(after, W, 12), zone = zoneOf(after, map)
  expect(zone.from).toBeCloseTo(W / 2, 6)
  expect(zone.to).toBeCloseTo(map.x(at(104)), 6)
  // One piece, in the order of the track. So right of the loop come beats 104, 105 and so on, and none of them twice.
  expect(map.pieces).toHaveLength(1)
  const numbers = beatLines(player(), after, map).map((l) => l.n), right = beatLines(player(), after, map).filter((l) => l.at >= zone.to - 1e-6).map((l) => l.n)
  expect(numbers).toEqual(numbers.map((_, i) => numbers[0] + i))
  expect(right[0]).toBe(104); expect(right.at(-1)).toBe(Math.floor(100 + 6 / BEAT))
})

test('halve and double keep the start, a jump moves the zone with the track', () => {
  const zone = (beat, beats) => { const v = looped(at(101), beat, beats); return zoneOf(v, stretch(v, W, 12)) }
  const four = zone(100, 4), two = zone(100, 2), eight = zone(100, 8)
  expect(two.from).toBe(four.from); expect(eight.from).toBe(four.from)
  expect(two.to - two.from).toBeCloseTo((four.to - four.from) / 2, 6); expect(eight.to - eight.from).toBeCloseTo((four.to - four.from) * 2, 6)
  const v = looped(at(105), 104, 4), jumped = zoneOf(v, stretch(v, W, 12))
  expect(jumped.from).toBeCloseTo(four.from, 6); expect(jumped.to).toBeCloseTo(four.to, 6)
})

test('a loop out of view is no zone, and no loop is no zone', () => {
  const far = looped(at(10), 100, 4)
  expect(zoneOf(far, stretch(far, W, 12))).toBeNull()
  expect(zoneOf(view(at(10)), stretch(view(at(10)), W, 12))).toBeNull()
})

test('after Loop in: one open zone, also in the first moment', () => {
  const v = view(at(102.3), { mark: at(100), would: { start: at(100), beats: 2, end: at(102) } }), map = stretch(v, W, 12)
  const zone = zoneOf(v, map)
  expect(zone).toMatchObject({ on: false, open: true, starts: true, ends: true })
  expect(zone.from).toBeCloseTo(map.x(at(100)), 6); expect(zone.to).toBeCloseTo(map.x(at(102)), 6)
  const free = view(at(100), { mark: at(100), would: { start: at(100), beats: null, end: at(100) } }), first = zoneOf(free, stretch(free, W, 12))
  expect(first.from).toBeCloseTo(W / 2, 6); expect(first.to).toBeCloseTo(W / 2, 6)
})

test('nothing is drawn before the start and after the end of the track', () => {
  const start = stretch(view(1), W, 12), end = stretch(view(LENGTH - 1), W, 12)
  expect(start.u(start.pieces[0].from)).toBeCloseTo(start.x(0), 6); expect(start.pieces[0].place).toBeCloseTo(0, 9)
  expect(end.u(end.pieces[0].to)).toBeCloseTo(end.x(LENGTH), 6)
})

// The drawing itself, on a canvas that only writes down what it is asked

const LOOK = { ground: '#000', ink: '#fff', quiet: '#aaa', first: '#f00', loop: '#fa0', cue: '#c8f', head: '#fffffe', low: '#111', mid: '#222', high: '#333' }
const kept = {}, FAKES = ['window', 'document', 'getComputedStyle', 'ResizeObserver']
beforeAll(() => {
  for (const name of FAKES) kept[name] = globalThis[name]
  globalThis.window = { devicePixelRatio: 1 }; globalThis.document = { documentElement: {} }
  globalThis.getComputedStyle = () => ({ getPropertyValue: (name) => name === '--mm' ? '6.5' : LOOK[name.slice(2)] ?? 'x' })
  globalThis.ResizeObserver = class { observe() {} disconnect() {} }
})
afterAll(() => { for (const name of FAKES) if (kept[name] === undefined) delete globalThis[name]; else globalThis[name] = kept[name] })
function paper(width, height) {
  const rects = [], ctx = { globalAlpha: 1, globalCompositeOperation: 'source-over', fillRect(x, y, w, h) { rects.push({ x, y, w, h, colour: this.fillStyle, alpha: this.globalAlpha, how: this.globalCompositeOperation }) } }
  for (const name of ['clearRect', 'beginPath', 'moveTo', 'lineTo', 'fill', 'save', 'restore', 'rect', 'clip']) ctx[name] = () => {}
  return { canvas: { getContext: () => ctx, getBoundingClientRect: () => ({ width, height }) }, rects }
}

test('the picture has one amber ground, at the zone, in every lap and on both heights', () => {
  for (const height of [390, 110, 60]) for (const beats of SIZES) for (let i = 0; i < 40; i++) {
    const { canvas, rects } = paper(W, height), track = new Track(canvas), v = looped(at(100) + (i * .0618 * beats % beats) * BEAT, 100, beats)
    track.draw(player(), v)
    const grounds = rects.filter((r) => r.colour === LOOK.loop && r.how === 'destination-over')
    expect(grounds).toHaveLength(1)
    expect(grounds[0].x).toBe(track.zone.from); expect(grounds[0].w).toBe(track.zone.to - track.zone.from); expect(grounds[0].h).toBe(height)
    // One edge for each end that is in view, and it can be seen beside the line of now, also for the shortest loop.
    const edges = rects.filter((r) => r.colour === LOOK.loop && r.how === 'source-over' && r.h === height), line = rects.findLast((r) => r.colour === LOOK.ground && r.h === height && r.w < 40)
    expect(edges).toHaveLength(track.zone.starts + track.zone.ends)
    if (beats <= 1 / 16) for (const e of edges) expect(e.x + e.w <= line.x || e.x >= line.x + line.w).toBe(true)
    // The line of now comes last, over everything.
    expect(rects.at(-1).colour).toBe(LOOK.head); expect(rects.at(-1).x + rects.at(-1).w / 2).toBe(track.now)
  }
})

test('two players in time: their marks have the same place and width, also at another tempo', () => {
  const other = player({ track: { bpm: 128, first: .31, seconds: 300 } }), tempo = BPM / 128 - 1
  for (const seconds of ZOOMS) for (const phase of [0, .13, .5, .77]) {
    const a = paper(W, 390), b = paper(W, 52), mine = player()
    const track = new Track(a.canvas); track.seconds = seconds; track.draw(mine, view(at(200 + phase)))
    new Meter(b.canvas).draw(other, view(.31 + (100 + phase) * 60 / 128, { tempo, length: 300 }), seconds)
    const marks = (rects, y) => rects.filter((r) => [LOOK.ink, LOOK.first].includes(r.colour) && y(r)).map((r) => [r.colour, r.x, r.w])
    const ours = marks(a.rects, (r) => r.y === 0), theirs = marks(b.rects, (r) => Math.abs(r.y + r.h - 52) < 1e-6)
    expect(ours.length).toBeGreaterThan(3); expect(theirs).toHaveLength(ours.length)
    ours.forEach(([colour, x, w], i) => { expect(theirs[i][0]).toBe(colour); expect(theirs[i][1]).toBeCloseTo(x, 6); expect(theirs[i][2]).toBe(w) })
  }
})

test('red marks are hollow while the first beat is not certain', () => {
  const reds = (grid) => { const { canvas, rects } = paper(W, 390); new Track(canvas).draw(player(), view(at(200), { grid })); return rects.filter((r) => r.colour === LOOK.first && r.y === 0 && r.h > 20 && r.alpha === 1).map((r) => r.w) }
  for (const grid of ['sure', 'set']) expect(Math.min(...reds(grid))).toBe(5)
  for (const grid of ['unsure', 'doubtful', 'checking']) expect(Math.max(...reds(grid))).toBeLessThan(3)
})
