// The music when there are no songs: a house track that we calculate, so nobody else owns it.
export const RATE = 44100
const BPM = 124, BEAT = 60 / BPM * RATE
const tau = 2 * Math.PI

export function makeTrack(bars) {
  const length = Math.round(bars * 4 * BEAT), out = new Float32Array(length * 2)
  let seed = 7
  const noise = () => { seed = (seed * 16807) % 2147483647; return seed / 1073741823.5 - 1 }
  const sound = (seconds, f) => Float32Array.from({ length: Math.round(seconds * RATE) }, (_, i) => f(i / RATE, i))
  const add = (what, sixteenth, level, pan = 0) => {
    const at = Math.round(sixteenth * BEAT / 4), l = level * Math.min(1, 1 - pan), r = level * Math.min(1, 1 + pan)
    for (let i = 0, j = at * 2; i < what.length && j < out.length; i++, j += 2) { out[j] += what[i] * l; out[j + 1] += what[i] * r }
  }
  const kick = sound(.34, (t) => Math.sin(tau * (47 * t + 5.4 * (1 - Math.exp(-t * 34)))) * Math.exp(-t * 9) * Math.min(1, (.34 - t) * 30) + noise() * .12 * Math.exp(-t * 420))
  let h = 0
  const high = (fall) => (t) => { const n = noise(), v = n - h; h = n; return v * Math.exp(-t * fall) * .6 }
  const hat = sound(.07, high(75)), open = sound(.24, high(15))
  const clap = sound(.22, (t) => noise() * (Math.exp(-t * 24) * .7 + (t < .03 ? Math.exp(-((t * 1000) % 10) * .5) * .5 : 0)))
  const tone = (hz, seconds, fall, parts, soft = 1) => sound(seconds, (t) => {
    let v = 0
    for (let n = 1; n <= parts; n++) v += Math.sin(tau * hz * n * t) / n ** 1.5 * Math.exp(-t * fall * (1 + (n - 1) * .5))
    return v * Math.min(1, t * 400 * soft, (seconds - t) * 50)
  })
  const chords = [[220, 261.63, 329.63, 392], [174.61, 220, 261.63, 329.63], [146.83, 220, 261.63, 349.23], [164.81, 196, 246.94, 293.66]]
    .map((notes) => notes.map((hz) => tone(hz, .5, 5.5, 7)))
  const pads = [[110, 164.81, 261.63], [87.31, 130.81, 220], [73.42, 146.83, 261.63], [82.41, 123.47, 196]].map((notes) => notes.map((hz) => tone(hz * 2, 60 / BPM * 4, .25, 4, .02)))
  const basses = [55, 43.65, 36.71, 41.2].map((hz) => [tone(hz, .24, 5, 6), tone(hz * 2, .2, 7, 5)])
  const lead = [659.26, 783.99, 587.33, 523.25, 880].map((hz) => tone(hz, .7, 4, 3))
  for (let bar = 0; bar < bars; bar++) {
    const s = bar * 16, part = bar % 4, middle = bar >= 16 && bar < 20
    for (let i = 0; i < 16; i++) {
      if (i % 4 === 0 && !middle) add(kick, s + i, .62)
      if (i % 4 === 2) add(open, s + i, .15, .2)
      else if (i % 2 || middle) add(hat, s + i, i % 2 ? .07 : .1, -.25)
      if (i % 8 === 4 && !middle) add(clap, s + i, .13, .05)
      if ([2, 3, 6, 10, 11, 14].includes(i) && bar >= 2 && !middle) add(basses[part][i === 11 || i === 3 ? 1 : 0], s + i, .24)
      if ([3, 6, 11, 14].includes(i)) chords[part].forEach((note, n) => add(note, s + i, .07, [-.5, .3, -.2, .5][n]))
    }
    pads[part].forEach((note, n) => add(note, s, middle ? .05 : .025, [-.6, 0, .6][n]))
    if (bar >= 6) [0, 5, 8, 13].forEach((i, n) => add(lead[(n + bar) % 5], s + i, .075, n % 2 ? .4 : -.4))
  }
  // Loud parts bend softly, so nothing goes over full volume.
  for (let i = 0; i < out.length; i++) out[i] = Math.tanh(out[i] * 1.15)
  return { samples: out, fileRate: RATE, bpm: BPM, first: 0, beat: BEAT, loop: { start: 32, beats: 2 } }
}

// In a worker, the page doesn't freeze while the music is made.
if (typeof WorkerGlobalScope !== 'undefined' && globalThis instanceof WorkerGlobalScope) onmessage = ({ data }) => {
  const track = makeTrack(data)
  postMessage(track, [track.samples.buffer])
}
