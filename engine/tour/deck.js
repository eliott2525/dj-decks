// One deck, made by the real engine (deck.wasm, built from web.rs). This file is loaded twice: in the page, to calculate the
// drawings, and in the part of the browser that makes sound, where nothing may wait.
const PRESS = { play: 0, cueDown: 1, cueUp: 2, quantize: 3, loopIn: 4, loopOut: 5, exit: 6, tempo: 7, keyLock: 8 }
const STATES = ['empty', 'paused', 'playing', 'previewing']

class Deck {
  constructor(code, rate, { samples, fileRate, bpm, first }) {
    this.rate = rate
    this.x = new WebAssembly.Instance(code instanceof WebAssembly.Module ? code : new WebAssembly.Module(code), {}).exports
    const at = this.x.make(rate, samples.length)
    new Float32Array(this.x.memory.buffer, at, samples.length).set(samples)
    this.x.load(fileRate, bpm, first)
  }
  press(name, value, at, heard) { return this.x.press(PRESS[name], Number(value) || 0, at, heard) }
  hand(touch, at, gone, on) { return this.x.hand(touch, at, gone, on ? 1 : 0) }
  render(frames) { const at = this.x.render(frames); return new Float32Array(this.x.memory.buffer, at, frames * 2) }
  status() {
    const s = new Float64Array(this.x.memory.buffer, this.x.status(), 16)
    return {
      frame: s[0], state: STATES[s[1]], position: s[2], cue: s[3], tempo: s[4], speed: s[5], hand: s[6] === 1, keyLock: s[7] === 1,
      loop: s[8] < 0 ? null : { start: s[8], length: s[9] }, mark: s[10] < 0 ? null : s[10], missing: s[11], quantize: s[12] === 1,
    }
  }
}
globalThis.TourDeck = Deck

if (globalThis.registerProcessor) registerProcessor('deck', class extends AudioWorkletProcessor {
  constructor({ processorOptions: { bytes, track } }) {
    super()
    this.deck = new Deck(bytes, sampleRate, track)
    this.delay = Math.ceil(sampleRate * 0.004) + 128
    this.blocks = 0
    this.last = 0
    this.touch = this.shift = 0
    this.port.onmessage = ({ data }) => {
      if (data.stop) { this.over = true; return }
      const now = this.deck.status().frame
      // The same wait for every press. It goes back to the sound that was leaving the speaker.
      if (data.press) this.last = Math.max(this.last, now + this.delay)
      if (data.press) this.deck.press(data.press, data.value, this.last, Math.max(0, now - (data.behind || 0) * sampleRate))
      if (data.hand) {
        const { touch, at, gone, on } = data.hand
        if (touch !== this.touch) { this.touch = touch; this.shift = 0 }
        // Too late, or far too early because the sound got behind: move this report and all after it, so the distances stay right.
        if (at + this.shift < now) this.shift = now - at
        if (at + this.shift > now + sampleRate * 0.1) this.shift = now + sampleRate * 0.03 - at
        this.deck.hand(touch, Math.round(at + this.shift), gone, on)
      }
    }
  }
  process(_, [[left, right]]) {
    if (this.over) return false
    const out = this.deck.render(left.length)
    for (let i = 0; i < left.length; i++) { left[i] = out[2 * i] * 0.8; if (right) right[i] = out[2 * i + 1] * 0.8 }
    if (this.blocks++ % 6 === 0) this.port.postMessage(this.deck.status())
    return true
  }
})
