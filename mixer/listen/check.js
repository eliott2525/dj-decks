// Does the page play the same bits as the program that was tested? Plays the same noise and the same moves through
// dist/mixer.wasm and through the mixer as this computer compiles it, and compares the fingerprints of both outputs.
//   mixer/listen/build.sh && bun mixer/listen/check.js
import { NAMES } from './controls.js'

const here = import.meta.dir
const run = Bun.spawnSync(['cargo', 'run', '--quiet', '--locked', '--release', '--manifest-path', `${here}/engine/Cargo.toml`, '--example', 'same'], { stderr: 'inherit' })
if (!run.success) process.exit(1)
const [order, ...native] = run.stdout.toString().trim().split('\n')
// Gain(A) is gainA here.
const names = order.split(' ').map((n) => (n[0].toLowerCase() + n.slice(1)).replace(/\((.)\)/, '$1'))
if (names.join() !== NAMES.join()) { console.error(`controls.js has another order than the mixer:\n${names}\n${NAMES}`); process.exit(1) }

const wasm = await WebAssembly.instantiate(await Bun.file(`${process.argv[2] ?? `${here}/dist`}/mixer.wasm`).arrayBuffer(), {})
const { make, block, controls, range, turn, render, memory } = wasm.instance.exports

function play(rate) {
  const at = make(rate), room = block(), whole = new Float32Array(memory.buffer, at, 8 * room), bits = new Uint32Array(memory.buffer, at, 8 * room)
  let seed = rate, print = 2166136261
  const next = () => { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed / 4294967296 }
  for (const c of [10, 11, 12, 13, 18, 19, 20]) turn(c, .8, 0)
  for (let i = 0; i < Math.floor(5 * rate / 100); i++) {
    const n = [128, 1, 77, 194][i % 4]
    for (let k = 0; k < 4 * room; k++) whole[k] = next() * 2 - 1
    if (i % 3 === 0) { const c = Math.floor(next() * controls()), low = range(c, 0), high = range(c, 2); turn(c, low + (high - low) * next(), 0) }
    render(n)
    for (const out of [2, 3]) for (let k = 2 * room * out; k < 2 * room * out + 2 * n; k++) print = Math.imul(print ^ bits[k], 16777619)
  }
  return print >>> 0
}
for (const line of native) {
  const [rate, print] = line.split(' ').map(Number), page = play(rate)
  if (page !== print) { console.error(`At ${rate} the page gives ${page}, and this computer ${print}.`); process.exit(1) }
}
console.log(`The page plays the same bits as this computer: ${native.join(', ')}.`)
