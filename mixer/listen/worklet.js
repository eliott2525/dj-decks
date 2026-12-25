// The real mixer of this repo, in the part of the browser that makes sound. Nothing here may wait.
//
// Two inputs: the players A and B. Two outputs: the room (0) and the headphones (1).
//
// It also runs the test for leaks of mixer/SPEC.md, live. While a slider is closed, a second mixer does everything that the
// first one does, except that the closed channel gets silence. If one bit of the room differs, something leaks.
//
// Messages in:
//   { turn: [[number of the control, value], ...] }   the numbers are the order of controls.js
//   { burst: 0 or 1 }                                  30 ms of noise into a channel, once
// Messages out, about 60 times a second: a Float64Array with the 8 numbers of `meters` in engine/src/lib.rs, then which
// channels are compared now (1 for A, 2 for B), how many numbers of the room were compared, and how many were different.
const SLIDERS = [10, 11]
const CLOSED = .01

registerProcessor('mixer', class extends AudioWorkletProcessor {
  constructor({ processorOptions: { bytes } }) {
    super()
    const code = new WebAssembly.Module(bytes), one = () => new WebAssembly.Instance(code, {}).exports
    this.mixer = one(); this.twin = one()
    this.sound = this.mixer.make(sampleRate)
    this.block = this.mixer.block()
    this.waiting = []; this.since = 0
    this.closed = [Infinity, Infinity]   // for how many frames each slider has been closed
    this.sliders = [0, 0]
    this.muted = 0; this.compared = 0; this.different = 0
    this.bursts = [0, 0]; this.seed = 1
    this.port.onmessage = ({ data }) => {
      if (data.turn) this.waiting.push(...data.turn)
      if (data.burst !== undefined) this.bursts[data.burst] = Math.round(.03 * sampleRate)
      if (data.stop) this.over = true
    }
  }
  noise() { this.seed = (Math.imul(this.seed, 1664525) + 1013904223) >>> 0; return this.seed / 2147483648 - 1 }
  view(x) { return new Float32Array(x.memory.buffer, this.sound, 8 * this.block) }

  /** Decides if the twin can run, and gives it the memory of the first mixer when it starts: from then on both are the same. */
  watch(n) {
    let muted = 0
    for (const c of [0, 1]) {
      this.closed[c] = this.sliders[c] <= CLOSED ? this.closed[c] + n : 0
      // After 30 ms the slider is exactly closed (rule 5).
      if (this.closed[c] > .032 * sampleRate) muted |= 1 << c
    }
    if (muted && muted !== this.muted) {
      const from = new Uint8Array(this.mixer.memory.buffer), more = from.length - this.twin.memory.buffer.byteLength
      if (more > 0) this.twin.memory.grow(more / 65536)
      new Uint8Array(this.twin.memory.buffer).set(from)
    }
    this.muted = muted
  }

  process(inputs, outputs) {
    if (this.over) return false
    const n = outputs[0][0].length, { mixer, twin } = this
    this.watch(n)
    // A full queue gives the move back. Then the newest ones wait for the next block.
    while (this.waiting.length) {
      const [control, value] = this.waiting[0]
      if (!mixer.turn(control, value, 0)) break
      if (this.muted) twin.turn(control, value, 0)
      const slider = SLIDERS.indexOf(control)
      // The twin stops before a slider opens: from then on the channel belongs in the room.
      if (slider >= 0) { this.sliders[slider] = value; if (value > CLOSED && this.muted >> slider & 1) this.muted = 0 }
      this.waiting.shift()
    }
    const all = this.view(mixer), twins = this.muted ? this.view(twin) : null
    for (let c = 0; c < 2; c++) {
      const [left, right = left] = inputs[c], from = 2 * this.block * c, mute = this.muted >> c & 1
      for (let i = 0; i < n; i++) {
        const l = left ? left[i] : 0, r = right ? right[i] : 0, b = this.bursts[c] > 0 ? (this.bursts[c]--, .4 * this.noise()) : 0
        all[from + 2 * i] = l + b; all[from + 2 * i + 1] = r + b
        if (twins) { twins[from + 2 * i] = mute ? 0 : l + b; twins[from + 2 * i + 1] = mute ? 0 : r + b }
      }
    }
    mixer.render(n)
    if (twins) {
      twin.render(n)
      const from = 4 * this.block
      for (let i = from; i < from + 2 * n; i++) if (all[i] !== twins[i]) this.different++
      this.compared += 2 * n
    }
    for (let o = 0; o < 2; o++) {
      const [left, right] = outputs[o], from = 2 * this.block * (2 + o)
      for (let i = 0; i < n; i++) { left[i] = all[from + 2 * i]; if (right) right[i] = all[from + 2 * i + 1] }
    }
    if ((this.since += n) >= sampleRate / 60) {
      this.since = 0
      const lights = new Float64Array(11)
      lights.set(new Float64Array(mixer.memory.buffer, mixer.meters(), 8))
      lights.set([this.muted, this.compared, this.different], 8)
      this.port.postMessage(lights)
    }
    return true
  }
})
