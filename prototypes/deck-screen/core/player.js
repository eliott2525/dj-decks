// One player, as a screen needs it. The real engine makes the sound and says where it is, block by block. This file finds out
// which of those blocks you are hearing right now, so the picture belongs to the sound.
//
// All places are seconds of the track at normal speed. `p.view(t)` gives everything that a screen shows at one moment.
import { tracks } from './library.js'

const RATE = 44100, HOP = 110, FIELDS = 20
/** Columns of the waveform in one second of track. */
export const COLUMNS = RATE / HOP
const STATES = ['empty', 'paused', 'playing', 'previewing']

let context, code
/** The browser's sound. It can only start after a press, so everything waits for `wake`. */
function sound() {
  if (!context) {
    if (navigator.audioSession) navigator.audioSession.type = 'playback'
    context = new AudioContext({ latencyHint: 'interactive' })
    code = Promise.all([
      fetch(new URL('deck.wasm', import.meta.url)).then((r) => { if (!r.ok) throw Error('the engine is missing'); return r.arrayBuffer() }),
      context.audioWorklet.addModule(new URL('worklet.js', import.meta.url)),
    ]).then(([bytes]) => bytes)
  }
  return context
}
/** Starts the sound. Call it on each press: it costs nothing when the sound is on. */
export function wake() { if (sound().state !== 'running') context.resume() }

export class Player extends EventTarget {
  /** `load` tells when another track is on, `sound` when it is all there, `fault` when the sound can't start. */
  constructor(first = 17) {
    super()
    this.serial = 0
    this.log = []
    this.shift = null
    this.touch = 0
    this.edge = 0
    this.kept = {}
    /** The other player, when there is one. */
    this.partner = null
    this.pieces = [{ at: 0, place: 0 }]
    this.waiting = []
    const c = sound()
    this.ready = code.then((bytes) => {
      this.node = new AudioWorkletNode(c, 'deck', { numberOfInputs: 0, outputChannelCount: [2], processorOptions: { bytes } })
      this.gain = new GainNode(c)
      this.node.connect(this.gain).connect(c.destination)
      this.node.port.onmessage = ({ data }) => this.#hear(data)
      for (const m of this.waiting.splice(0)) this.node.port.postMessage(m, m.music ? [m.music] : [])
    }).catch((e) => { console.error(e); this.broken = true; this.dispatchEvent(new CustomEvent('fault', { detail: e })) })
    this.press('quantize', true)
    this.load(first)
  }

  // Doing things

  /** Puts a track on the player, paused at its start. What was playing stops. */
  load(id) {
    const t = tracks[id], serial = ++this.serial
    this.track = t
    /** Beats by which the first beat of the bar was moved by hand, 0 to 3. `off` of the library is the secret truth: a screen may not read it. */
    this.barShift = this.analysed = t.off
    this.fixed = false
    this.bands = { data: new Uint8Array(Math.ceil(t.seconds * COLUMNS) * 3), ready: 0, count: Math.ceil(t.seconds * COLUMNS) }
    this.check = null
    this.maker?.terminate()
    this.maker = new Worker(new URL('maker.js', import.meta.url), { type: 'module' })
    const { port1, port2 } = new MessageChannel()
    this.#send({ music: port2 })
    this.#send({ load: { serial, rate: RATE, frames: Math.round(t.seconds * RATE), bpm: t.bpm, first: t.first } })
    this.maker.onmessage = ({ data: m }) => {
      if (m.serial !== this.serial) return
      if (m.columns) { const room = this.bands.data.length - m.column * 3; this.bands.data.set(room < m.columns.length ? m.columns.subarray(0, Math.max(0, room)) : m.columns, m.column * 3); this.bands.ready = m.column + m.columns.length / 3 }
      if (m.done) { this.check = checkBars(t, this.bands); this.maker.terminate(); this.dispatchEvent(new Event('sound')) }
    }
    this.maker.postMessage({ track: t, port: port1, serial, gentle: this.#now()?.state === 'playing' }, [port1])
    // Until the engine has the new track, show it standing at its start.
    this.log = []
    this.pieces = [{ at: 0, place: 0 }]
    this.dispatchEvent(new Event('load'))
  }

  /**
   * A press, by the names of the engine: play, cueDown, cueUp, quantize (true/false), loopIn, loopOut, loopExit, loopBeats (1/32 to 64),
   * halve, double, jump (beats, below 0 goes back), tempo (0.02 is 2% faster), keyLock, slip, bend (0.02 while held, then 0).
   */
  press(name, value) { this.#send({ press: name, value }) }

  /** The hand on top of the wheel. `gone`: seconds of music since the touch began. Call `touchDown` first. */
  touchDown() { this.touch++; this.hand(0, true) }
  hand(gone, on, stamp = performance.now()) { this.#send({ hand: { touch: this.touch, gone, on, at: this.#frameAt(stamp) + this.#lead(.026) } }) }
  /** The edge of the wheel: moves the track by this many seconds of music. */
  nudge(seconds) { this.edge += seconds; this.#send({ nudge: { gone: this.edge, at: this.#frameAt(performance.now()) + this.#lead(.026) } }) }

  /** Moves the first beat of every bar by whole beats. The beats themselves, the place and the loop stay. */
  moveBars(beats) { this.barShift = ((this.barShift + beats) % 4 + 4) % 4; this.fixed = true; this.dispatchEvent(new Event('bars')) }
  /** Says that the beat nearest to what you hear now is the first of a bar. */
  barHere(t = performance.now()) { this.putBars(Math.round(this.beatAt(this.view(t).place)), true) }
  /** Puts the first beat on beat `n` of the track. `fixed`: it was done by hand. To undo, give back an older `barShift` and `fixed`. */
  putBars(n, fixed) { this.barShift = ((n % 4) + 4) % 4; this.fixed = fixed; this.dispatchEvent(new Event('bars')) }

  // Beats and bars

  get beat() { return 60 / this.track.bpm }
  /** The number of the beat at a place, with a fraction. Beat 0 is the first of the track. */
  beatAt(place) { return (place - this.track.first) / this.beat }
  placeOf(beat) { return this.track.first + beat * this.beat }
  /** Bar and beat as a musician counts: { bar: from 1, beat: 1 to 4 }. `n` is the number of a beat. */
  barOf(n) { const m = Math.floor(n + 1e-6) - this.barShift; return { bar: Math.floor(m / 4) + (this.barShift ? 2 : 1), beat: ((m % 4) + 4) % 4 + 1 } }
  /** checking (the sound isn't all there yet), sure, unsure (the analysis says so itself), doubtful (the big changes of the track fall on another beat), or set (by hand). */
  get grid() {
    if (this.fixed) return 'set'
    if (this.track.grid === 'unsure') return 'unsure'
    if (!this.check) return 'checking'
    return this.changesFallOn() && this.changesFallOn() !== 1 ? 'doubtful' : 'sure'
  }
  /** On which beat of the bar, 1 to 4, the parts of this track begin. Nothing while the sound isn't all there, or without a clear answer. */
  changesFallOn() { return this.check && this.check.clear > 1.1 ? this.barOf(this.check.from + 4).beat : undefined }

  // Seeing

  /** Everything a screen shows at the moment `t` (the time that requestAnimationFrame gives). */
  view(t = performance.now()) {
    const s = this.#at(t), track = this.track, v = { ...s, track, length: track.seconds, bpm: track.bpm * (1 + s.tempo), beatLength: this.beat }
    if (s.loop) {
      // Between two reports of the engine, the place can run a little past the end of the loop. What you hear has gone round.
      const { start, length } = s.loop, over = v.place - start - length
      if (over >= 0 && over < .05 && !s.hand && s.speed > 0) v.place = start + over % length
      s.loop.lap = length / (1 + s.tempo); s.loop.done = Math.min(1, Math.max(0, (v.place - start) / length))
    }
    /** `n`: the number of the beat, with its fraction in `phase`. `bar` counts from 1, `beat` from 1 to 4. */
    v.n = this.beatAt(v.place)
    v.phase = v.n - Math.floor(v.n)
    Object.assign(v, this.barOf(Math.max(0, v.n)))
    v.playing = s.state === 'playing' || s.state === 'previewing'
    /** Seconds on the clock until the track ends, at this tempo. A loop that is on doesn't change it. */
    v.left = Math.max(0, track.seconds - v.place) / (1 + s.tempo)
    v.grid = this.grid
    // What a new track must go with: what the other player plays, or else what is on this one.
    const other = this.partner?.#sounding(t)
    v.with = other ?? { track, bpm: v.bpm, own: true }
    // The key you hear: without key lock, the tempo moves it.
    v.bend = s.keyLock ? 0 : 12 * Math.log2(1 + s.tempo)
    // After Loop in: the loop that Loop out would make now (rule 28 of engine/SPEC.md).
    if (s.mark !== null && !s.loop) {
      // Near the end of the track the engine takes the biggest number of beats that fits.
      const beats = s.quantize ? Math.max(1, Math.min(Math.ceil((s.place - s.mark) / this.beat - .5 - 1e-6), Math.floor((track.seconds - s.mark) / this.beat + 1e-3))) : null
      v.would = { start: s.mark, beats, end: beats ? s.mark + beats * this.beat : Math.max(s.mark, s.place) }
    }
    return v
  }

  /**
   * The track as you hear it, around the playhead: pieces to draw side by side. `from` and `to` are seconds of track from the
   * playhead (below 0 is what you heard), `place` is where `from` lies in the track. In a loop, the laps to come follow each
   * other, so the drawing never jumps. `lap` is true for a piece that repeats.
   */
  tape(v, before, after) {
    const out = [], now = v.at
    for (let i = this.pieces.length - 1; i >= 0; i--) {
      const p = this.pieces[i], next = this.pieces[i + 1], from = i ? Math.max(p.at - now, -before) : -before, to = next ? Math.min(0, next.at - now) : 0
      if (to > from) out.unshift({ from, to, place: p.place + now + from - p.at, lap: Boolean(p.lap) })
      if (p.at - now <= -before) break
    }
    const loop = v.loop, end = loop && loop.start + loop.length
    if (!loop || v.hand || v.place >= end) { out.push({ from: 0, to: after, place: v.place, lap: false }); return joined(out) }
    out.push({ from: 0, to: Math.min(after, end - v.place), place: v.place, lap: false })
    for (let at = end - v.place, n = 0; at < after && n < 600; at += loop.length, n++) out.push({ from: at, to: Math.min(after, at + loop.length), place: loop.start, lap: true })
    return joined(out)
  }

  // How it works

  #sounding(t) { const s = this.#at(t); return s.state === 'playing' ? { track: this.track, bpm: this.track.bpm * (1 + s.tempo), own: false } : null }

  #send(m) {
    if (m.press || m.load) {
      m.heard = this.#frameAt(performance.now())
      // Every press waits the same time after what you heard (rule 2).
      m.at = m.heard + this.#lead(.008)
    }
    if (this.node) this.node.port.postMessage(m, m.music ? [m.music] : []); else this.waiting.push(m)
  }

  /** The engine is this many frames ahead of what you hear, and `extra` seconds more. */
  #lead(extra) { return ((context.outputLatency || context.baseLatency || .01) + extra) * context.sampleRate }

  #hear(report) {
    for (let i = 0; i < report.length; i += FIELDS) {
      const r = report.subarray(i, i + FIELDS), frame = r[0]
      this.zero = r[FIELDS - 1]
      // Still the track from before the last load.
      if (r[16] !== this.serial) continue
      const s = {
        frame, state: STATES[r[1]], place: r[2] / RATE, cue: r[3] / RATE, tempo: r[4], speed: r[5], hand: r[6] === 1, keyLock: r[7] === 1,
        loop: r[8] < 0 ? null : { start: r[8] / RATE, length: r[9] / RATE, beats: r[10] < 0 ? null : r[10] }, mark: r[11] < 0 ? null : r[11] / RATE,
        missing: r[12], quantize: r[13] === 1, slip: r[14] === 1, ghost: r[15] < 0 ? null : r[15] / RATE,
      }
      const last = this.log.at(-1)
      if (last) {
        const run = last.speed * (frame - last.frame) / context.sampleRate, moved = s.place - last.place
        // A place that isn't where the speed leads is a jump: a lap, a beat jump, a cue.
        const near = Math.abs(moved - run) < .004 + Math.abs(run) * .6
        s.at = last.at + (near ? moved : s.state === 'paused' ? 0 : run)
        if (!near) {
          if (s.hand || s.state !== 'playing' || last.state !== 'playing') s.fresh = true
          else s.jump = { at: s.at, place: s.place, lap: Boolean(s.loop && last.loop) }
        } else if (s.hand && !last.hand) s.fresh = true
      } else { s.at = 0; s.fresh = true }
      this.log.push(s)
    }
    if (this.log.length > 900) for (const s of this.log.splice(0, 300)) this.#pass(s)
  }

  /** A moment became audible. Keeps the pieces that `tape` draws. */
  #pass(s) {
    if (s.passed) return
    s.passed = true
    if (s.fresh) this.pieces = [{ at: s.at, place: s.place }]
    if (s.jump) { this.pieces.push(s.jump); if (this.pieces.length > 400) this.pieces.splice(0, 100) }
  }

  /** The output frame that leaves the speaker at a moment of the page's clock. */
  #frameAt(t) {
    if (!context || this.zero === undefined) return 0
    const rate = context.sampleRate, stamp = context.getOutputTimestamp?.()
    const seen = stamp?.performanceTime > 0 ? stamp.contextTime - stamp.performanceTime / 1000 : context.currentTime - (context.outputLatency || .02) - performance.now() / 1000
    // The two clocks drift very slowly, and each look at them is a little off. So follow slowly, and jump only when far away.
    this.shift = this.shift === null || Math.abs(seen - this.shift) > .06 ? seen : this.shift + (seen - this.shift) * .03
    return (this.shift + t / 1000) * rate - this.zero
  }

  #now() { return this.log.at(-1) }

  #at(t) {
    const log = this.log, standing = { state: 'paused', place: 0, cue: 0, tempo: 0, speed: 0, hand: false, keyLock: true, loop: null, mark: null, quantize: true, slip: false, ghost: null, at: 0, missing: 0 }
    if (!log.length) return { ...standing, ...this.kept }
    const want = this.#frameAt(t)
    let a = 0, b = log.length - 1
    while (a < b) { const m = (a + b + 1) >> 1; if (log[m].frame <= want) a = m; else b = m - 1 }
    for (let i = 0; i <= a; i++) this.#pass(log[i])
    const s = log[a], next = log[a + 1], out = { ...s, loop: s.loop && { ...s.loop } }
    const dt = Math.min(.1, Math.max(0, (want - s.frame) / context.sampleRate)), step = next && !next.jump && !next.fresh ? (next.place - s.place) / ((next.frame - s.frame) / context.sampleRate) : s.speed
    out.place += step * dt; out.at += step * dt
    // The buttons stay as they are when a new track comes, except slip.
    this.kept = { tempo: s.tempo, keyLock: s.keyLock, quantize: s.quantize }
    return out
  }
}

/** Neighbours that go on where the last one ended are one piece. */
function joined(list) {
  const out = []
  for (const p of list) {
    const last = out.at(-1)
    if (last && !p.lap && Math.abs(last.place + last.to - last.from - p.place) < 1e-4) last.to = p.to
    else out.push({ ...p })
  }
  return out
}

/**
 * On which beat a track changes. In dance music a part nearly always begins on the first beat of a bar, so the right place for
 * the bar lines is the one with the biggest steps between neighbouring bars. Tries all four and compares them.
 * `from`: 0 to 3, the first beat of the track that begins a bar this way. `clear`: how much better it is than the next best.
 * `places`: the beats where a new part seems to begin.
 */
export function checkBars(t, bands) {
  const beat = 60 / t.bpm, n = Math.floor((t.seconds - t.first) / beat) - 4, loud = []
  for (let i = 0; i < n; i++) {
    const from = Math.floor((t.first + i * beat) * COLUMNS), to = Math.floor((t.first + (i + 1) * beat) * COLUMNS), sum = [0, 0, 0]
    for (let c = from; c < to; c++) for (let k = 0; k < 3; k++) sum[k] += bands.data[c * 3 + k] || 0
    loud.push(sum.map((x) => x / (to - from) / 255))
  }
  const found = [[], [], [], []], steps = [0, 1, 2, 3].map((from) => {
    let sum = 0
    // Two bars before against two bars after, so that a fill in one bar counts for less than a new part.
    for (let i = from + 8; i + 8 <= n; i += 4) {
      let step = 0
      for (let k = 0; k < 3; k++) {
        let d = 0
        for (let j = 0; j < 8; j++) d += loud[i + j][k] - loud[i - 1 - j][k]
        step += (d / 8) ** 4
      }
      found[from].push({ beat: i, step }); sum += step
    }
    return sum
  })
  const [best, next] = [...steps].sort((a, b) => b - a), from = steps.indexOf(best), all = found[from], least = Math.max(...all.map((x) => x.step)) * .02
  const places = all.filter((x, i) => x.step > least && all.slice(Math.max(0, i - 2), i + 3).every((y) => y.step <= x.step)).map((x) => x.beat)
  return { from, clear: best / (next || 1e-9), steps, places }
}

// Words for the screen

/** 0.25 becomes 1/4, and 0.75 becomes 3/4. */
export const beatsText = (n) => {
  if (n === null || n === undefined) return ''
  if (n < 1) for (let part = 2; part <= 256; part *= 2) if (Number.isInteger(n * part)) return `${n * part}/${part}`
  return String(Math.round(n * 100) / 100)
}
export const clock = (seconds) => { const s = Math.max(0, seconds); return `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}` }
export const percent = (x, places = 1) => `${x > 0.00005 ? '+' : x < -0.00005 ? '−' : ''}${Math.abs(x * 100).toFixed(places)}%`
