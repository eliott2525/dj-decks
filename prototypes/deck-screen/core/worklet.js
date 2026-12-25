// The real engine of this repo, in the part of the browser that makes sound. Nothing here may wait.
const PRESS = { play: 0, cueDown: 1, cueUp: 2, quantize: 3, loopIn: 4, loopOut: 5, loopExit: 6, tempo: 7, keyLock: 8, loopBeats: 9, halve: 10, double: 11, jump: 12, bend: 13, slip: 14 }
const FIELDS = 20, BLOCKS = 5

registerProcessor('deck', class extends AudioWorkletProcessor {
  constructor({ processorOptions: { bytes } }) {
    super()
    this.x = new WebAssembly.Instance(new WebAssembly.Module(bytes), {}).exports
    this.buffer = this.x.make(sampleRate)
    this.x.wheel(17, 14)
    this.serial = this.last = this.lastHand = this.zero = 0
    this.report = new Float64Array(FIELDS * BLOCKS); this.filled = 0
    this.port.onmessage = ({ data }) => this.take(data)
  }
  take(m) {
    if (m.music) { m.music.onmessage = ({ data }) => this.music(data); return }
    if (m.stop) { this.over = true; return }
    const now = this.frame ?? 0, at = this.last = Math.max(this.last, now, Math.round(m.at) || 0), heard = Math.max(0, Math.min(at, Math.round(m.heard) || 0))
    if (m.press) this.x.press(PRESS[m.press], Number(m.value) || 0, at, heard)
    if (m.load) { this.serial = m.load.serial; this.x.load(m.load.rate, m.load.frames, m.load.bpm, m.load.first, at, heard) }
    if (m.beats) this.x.beats(m.beats.rate, m.beats.frames, m.beats.bpm, m.beats.first, at, heard)
    if (m.hand) { this.lastHand = Math.max(now, this.lastHand, Math.round(m.hand.at)); this.x.hand(m.hand.touch, this.lastHand, m.hand.gone, m.hand.on ? 1 : 0) }
    if (m.nudge) this.x.nudge(Math.max(now, Math.round(m.nudge.at)), m.nudge.gone)
  }
  music(m) {
    if (m.serial !== this.serial) return
    if (m.pcm) { new Float32Array(this.x.memory.buffer, this.buffer, m.frames * 2).set(new Float32Array(m.pcm, 0, m.frames * 2)); this.x.push(m.frames) }
    if (m.finish) this.x.finish()
  }
  process(_, [[left, right]]) {
    if (this.over) return false
    this.x.render(left.length)
    const out = new Float32Array(this.x.memory.buffer, this.buffer, left.length * 2)
    for (let i = 0; i < left.length; i++) { left[i] = out[2 * i] * .8; if (right) right[i] = out[2 * i + 1] * .8 }
    const s = new Float64Array(this.x.memory.buffer, this.x.status(), FIELDS)
    this.frame = s[0]
    this.report.set(s, this.filled * FIELDS)
    // Where this deck's frames lie on the clock of the sound card.
    this.report[this.filled * FIELDS + FIELDS - 1] = currentFrame + left.length - s[0]
    if (++this.filled === BLOCKS) { this.port.postMessage(this.report); this.filled = 0 }
    return true
  }
})
