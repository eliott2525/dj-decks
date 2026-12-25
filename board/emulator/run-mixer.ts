// Runs the file for the mixer's board in an emulated Pico 2, behind three pretended converters and in front of eight
// pretended light chips, and writes down what comes out of its emulated USB port as a tape. The program is the real one.
// The chip, the hands, the converters, the lights and the cable are not.
//   bun emulator/run-mixer.ts EMULATOR knobs.uf2 emulated-mixer.tape
// EMULATOR is the folder `dist/cjs` of https://github.com/c1570/rp2350js. The workflow says how to get it.
import { resolve } from 'node:path'

// The pictures of the pretended display go into the same place, with `.display` behind the name.
const [emulator, program, out] = process.argv.slice(2)
if (!emulator || !program || !out) throw new Error('bun emulator/run-mixer.ts EMULATOR knobs.uf2 emulated-mixer.tape')
const from = (path: string) => require(resolve(emulator, path))
const { RP2350 } = from('rp2350.js')
const { ConsoleLogger, LogLevel } = from('utils/logging.js')
const usbWords = from('usb/setup.js')

const MS = 1_000_000 // The emulator counts nanoseconds.
const END = 2_400
// As in `mixer-watch/src/pins.rs`.
const CUE_A = 2, CUE_B = 3, EFFECT = 4, TAP = 5, SHORTER = 6, LONGER = 7, TIME_A = 14, TIME_B = 15
const LIGHTS_CLOCK = 10, LIGHTS_DATA = 11, LIGHTS_LATCH = 12, LIGHTS_OFF = 13
const ANSWER = 16, SELECT = 19, CLOCK = 20, QUESTION = 21, BUSY = 26
const SCREEN_DATA = 0, SCREEN_CLOCK = 1, SCREEN_SELECT = 8, SCREEN_DOTS = 9, SCREEN_RESET = 27

// With the time that the flash takes. Without it, every look seems shorter than it is.
const chip = new RP2350({ coreArch: 'arm', xipTiming: true })
chip.logger = new ConsoleLogger(LogLevel.Error)
chip.loadFirmware(program, { initChip: false })

// Every switch is open, all knobs are in the middle, the effect is number 1, and the channel is number 2.
for (const pin of [CUE_A, CUE_B, EFFECT, TAP, SHORTER, LONGER, TIME_A, TIME_B]) chip.gpio[pin].setInputValue(true)
const volts = Array.from({ length: 3 }, () => [2048, 2048, 2048, 2048, 2048, 2048, 0, 2048])
volts[2]![4] = 335
volts[2]![5] = 1985
let plugged = true
// The interrupt that makes a look begins with an alarm, and each look sets the next one. When one alarm is lost, there are
// no looks any more, while the rest of the program goes on. Only the watchdog can help then.
let stuck = false
const ring = chip.timer0.fireAlarm.bind(chip.timer0)
chip.timer0.fireAlarm = (alarm: number) => { if (!stuck) ring(alarm) }
// The main loop runs in a circle for ever, in the middle of a byte for the display. The looks go on. For that, the step that
// comes next in the memory becomes a jump to itself. The new start brings the right one back.
let hang: 'no' | 'soon' | 'now' | 'yes' = 'no'
let hangs = 0 // How many looks there were before it.
let restarts = 0
const restart = chip.reset.bind(chip)
chip.reset = () => {
  if (hang === 'yes' && looks.length - hangs < 400) wrong(`only ${looks.length - hangs} looks while the main loop hung`)
  hang = 'no'
  // From here to the first look is no gap between two looks.
  began = 0
  restarts++
  restart()
}

const nanos = () => chip.clock.nanos
const wrong = (what: string) => { throw new Error(`${what}, at ${(nanos() / MS).toFixed(3)} ms`) }

// Three MCP3208. They read a bit when the clock rises, and put one on the wire when it falls (data sheet p. 21). The times
// are those that p. 3 asks for.
let clocks = 0
let question = 0
let held = [0, 0, 0]
let selected = false
let edge = { clock: 0, select: 0 }
let shortest = { high: Infinity, low: Infinity, pause: Infinity, clock: Infinity }
const ways = Array(8).fill(0)
const say = (bit: (converter: number) => boolean) => {
  // A resistor in the chip holds the wire high when nobody speaks.
  for (let i = 0; i < 3; i++) chip.gpio[ANSWER + i].setInputValue(plugged ? bit(i) : true)
}
say(() => true)
chip.gpio[SELECT].addListener((now: number) => {
  if (now === 0) {
    if (edge.select) shortest.pause = Math.min(shortest.pause, nanos() - edge.select)
    selected = true
    clocks = question = 0
  } else {
    // Not when the chip starts again in the middle of a question.
    if (now === 1 && selected && clocks !== 19) wrong(`a question with ${clocks} clocks and not 19`)
    selected = false
    say(() => true)
  }
  edge.select = nanos()
})
let rose = 0
chip.gpio[CLOCK].addListener((now: number) => {
  if (!selected) return
  const at = nanos()
  if (now === 1) {
    if (clocks > 0) {
      shortest.low = Math.min(shortest.low, at - edge.clock)
      shortest.clock = Math.min(shortest.clock, at - rose)
    } else if (at - edge.select < 100) wrong('the clock begins too early')
    rose = at
    clocks++
    if (clocks <= 5) question = question << 1 | (chip.gpio[QUESTION].value === 1 ? 1 : 0)
    if (clocks === 5) {
      if (question >> 3 !== 3) wrong(`a question that no converter understands: ${question.toString(2)}`)
      ways[question & 7]++
      held = volts.map((all) => all[question & 7]!)
    }
  } else {
    if (clocks > 0) shortest.high = Math.min(shortest.high, at - edge.clock)
    if (clocks === 6) say(() => false)
    if (clocks >= 7) say((i) => Boolean(held[i]! >> (18 - clocks) & 1))
  }
  edge.clock = at
})

// Eight TLC5916 in a chain: one long register. Light 0 is OUT0 of the first chip, the last bit that went in.
let register = 0n
let lit = 0n
let latched = 0
const ALL = (1n << 64n) - 1n
chip.gpio[LIGHTS_CLOCK].addListener((now: number) => {
  if (now === 1) register = (register << 1n | (chip.gpio[LIGHTS_DATA].value === 1 ? 1n : 0n)) & ALL
})
chip.gpio[LIGHTS_LATCH].addListener((now: number) => {
  if (now !== 1) return
  if (selected) wrong('the lights change while the converters measure')
  lit = register
  latched++
})
/** What an eye sees. */
const shine = () => (chip.gpio[LIGHTS_OFF].value === 0 ? lit : 0n)

// The display: an SSD1309 with four wires (data sheet p. 17, 28 and 56). It takes a bit when the clock rises, and with the
// eighth it looks whether they were dots or a word. Only when nobody selects it, it begins to count from the first bit again:
// that is what we expect, the data sheet doesn't say it. It says so for a reset (p. 23), and this one leaves that out, because
// then nothing here would show what the selecting is for.
// It keeps its dots, in 8 strips of 128 columns.
const screen = {
  dots: Array.from({ length: 8 }, () => Array(128).fill(0xa5)), strip: 0, column: 0, on: false, changed: 0, bytes: 0,
  bits: 0, byte: 0, value: 0, spark: false,
  /** Messages that didn't end with a whole byte, and words that it doesn't know. */
  cut: 0, strange: [] as string[],
}
const fastest = { clock: Infinity, high: Infinity, low: Infinity, setup: Infinity, hold: Infinity, select: Infinity, end: Infinity }
const least = (what: keyof typeof fastest, since: number) => { fastest[what] = Math.min(fastest[what], nanos() - since) }
// While the chip starts again it lets go of the wires. The level shifter of the display then holds what was there.
const wires: Record<number, { is: number; since: number }> = {}
const wire = (pin: number, then: (is: number) => void) => {
  const it = (wires[pin] = { is: 1, since: 0 })
  chip.gpio[pin].addListener((now: number) => {
    if (now > 1 || now === it.is) return
    then((it.is = now))
    it.since = nanos()
  })
}
const word = (byte: number) => {
  if (screen.value) return void (screen.value = 0)
  if (byte < 0x10) screen.column = screen.column & 0x70 | byte
  else if (byte < 0x18) screen.column = screen.column & 0x0f | (byte & 7) << 4
  else if (byte >> 3 === 0xb0 >> 3) screen.strip = byte & 7
  else if (byte >> 1 === 0xae >> 1) screen.on = byte === 0xaf
  // What these do is checked in `mixer-watch/tests/display.rs`. The first ones take the next byte as their value.
  else if ([0x20, 0x81, 0xa8, 0xd3, 0xd5, 0xd9, 0xda].includes(byte)) screen.value = byte
  else if (![0x40, 0xa1, 0xa4, 0xa6, 0xc8].includes(byte)) screen.strange.push(byte.toString(16))
}
const bit = () => {
  screen.byte = (screen.byte << 1 | wires[SCREEN_DATA]!.is) & 0xff
  if (++screen.bits % 8) return
  screen.bytes++
  if (!wires[SCREEN_DOTS]!.is) return word(screen.byte)
  screen.dots[screen.strip]![screen.column] = screen.byte
  // At the end of a strip it goes back to the first column of the same one.
  screen.column = (screen.column + 1) % 128
  screen.changed = nanos()
}
let up = 0
wire(SCREEN_DATA, () => { if (!wires[SCREEN_SELECT]!.is) least('hold', up) })
wire(SCREEN_DOTS, () => { if (screen.bits % 8) wrong('dots or words, that changed in the middle of a byte') })
wire(SCREEN_CLOCK, (is) => {
  if (wires[SCREEN_SELECT]!.is || !wires[SCREEN_RESET]!.is) return
  if (!is) return least('high', up)
  // The first clock has nothing before it.
  if (screen.bits) (least('clock', up), least('low', wires[SCREEN_CLOCK]!.since))
  least('setup', Math.max(wires[SCREEN_DATA]!.since, wires[SCREEN_DOTS]!.since))
  least('select', wires[SCREEN_SELECT]!.since)
  up = nanos()
  bit()
  if (screen.spark && wires[SCREEN_DOTS]!.is && screen.strip === 3 && screen.bits % 8 === 3) {
    screen.spark = false
    bit()
  }
  if (hang === 'soon' && screen.bits % 8 === 3) hang = 'now'
})
wire(SCREEN_SELECT, (is) => {
  if (!is) return
  if (screen.bits) least('end', up)
  if (screen.bits % 8) screen.cut++
  screen.bits = 0
})
let held_since = 0
wire(SCREEN_RESET, (is) => {
  if (!is) held_since = nanos()
  else {
    if (nanos() - held_since < 3000) wrong('a reset of the display that is shorter than 3 µs')
    screen.on = false
    screen.value = 0
  }
})
const picture = () => Array.from({ length: 64 }, (_, y) => screen.dots[y >> 3]!.map((column) => (column >> (y & 7) & 1 ? '#' : '.')).join('')).join('\n') + '\n'
const pictures: string[] = []
const look = (what: string, since: number) => () => {
  if (!screen.on) wrong('the display is off')
  pictures.push(picture())
  console.log(`The display shows ${what} ${((screen.changed - start) / MS - since).toFixed(1)} ms after the reason for it.`)
}

// How long each look takes, and how far apart two of them begin.
let began = 0
const looks: number[] = []
let gaps = { least: Infinity, most: 0, at: 0 }
// The pin also falls when the chip starts again, and that ends no look.
let busy = false
chip.gpio[BUSY].addListener((now: number) => {
  if (now === 1) {
    busy = true
    if (start && began && nanos() - began < MS) {
      gaps.least = Math.min(gaps.least, nanos() - began)
      if (nanos() - began > gaps.most) gaps = { ...gaps, most: nanos() - began, at: (nanos() - start) / MS }
    }
    began = nanos()
  } else {
    if (start && busy) looks.push(nanos() - began)
    busy = false
  }
})
chip.reset()
restarts = 0

const lines: string[] = []
const later: { at: number; what: () => void }[] = []
let start = 0 // The moment when the mixer could read for the first time.
const micros = () => Math.round((nanos() - start) / 1000)

// The mixer's end of the cable. It asks the board who it is, and then takes every message.
const usb = chip.usbCtrl
const text = (index: number) => {
  const setup = usbWords.getDescriptorPacket(3, 255, 0x409)
  setup[2] = index
  return setup
}
const report = { dataDirection: 1, type: 0, recipient: 1, bRequest: 6, wValue: 0x2200, wIndex: 0, wLength: 255 }
const questions: [string, () => Uint8Array, number][] = [
  ['address', () => usbWords.setDeviceAddressPacket(1), 0],
  ['device', () => usbWords.getDescriptorPacket(1, 18), 18],
  ['configuration', () => usbWords.getDescriptorPacket(2, 255), 255],
  ['name', () => text(2), 255],
  ['report', () => usbWords.createSetupPacket(report), 255],
  ['configure', () => usbWords.setDeviceConfigurationPacket(1), 0],
]
let asked = -1
let open = false
let deaf = false
let ordersGoTo = 0
const answers: Record<string, number[]> = {}
const next = () => {
  const question = questions[++asked]
  if (question) {
    answers[question[0]] = []
    usb.sendSetupPacket(question[1]())
    return
  }
  start ||= nanos()
  open = true
  lines.push(`${micros()} opened`)
}
usb.onUSBEnabled = () => {
  if (open) lines.push(`${micros()} closed`)
  open = false
  asked = -1
  usb.resetDevice()
}
usb.onResetReceived = next
usb.onEndpointWrite = (endpoint: number, buffer: Uint8Array, length: number) => {
  if (endpoint !== 0) {
    if (open && !deaf) lines.push(`${micros()} message ${Buffer.from(buffer.subarray(0, length)).toString('hex')}`)
    return
  }
  const question = questions[asked]
  if (!question) return
  const [name, , size] = question
  answers[name]!.push(...buffer.subarray(0, length))
  if (length === 64 && answers[name]!.length < size) return
  if (size) usb.endpointReadDone(0, new Uint8Array(0), 0)
  later.push({ at: nanos() + MS / 5, what: next })
  later.sort((a, b) => a.at - b.at)
}
usb.onEndpointRead = (endpoint: number) => {
  if (endpoint !== 0) ordersGoTo = endpoint
}
/** Orders of the mixer: which lights of the buttons, how loud the four columns, and the limiter. */
const orders = (request: number, on: number, levels: number[] = [0, 0, 0, 0], held = 0, shows: number[] = []) => () => {
  if (!ordersGoTo) throw new Error('the board takes no orders')
  const bytes = new Uint8Array(20)
  bytes.set([0x81, 0, request, 0, on, 0, 0, 0, ...levels, held, ...shows])
  usb.endpointReadDone(ordersGoTo, bytes, bytes.length)
  ordersGoTo = 0
}

const press = (pin: number, down: boolean) => () => chip.gpio[pin].setInputValue(!down)
const tap = (pin: number, at: number, held: number): [number, () => void][] => [[at, press(pin, true)], [at + held, press(pin, false)]]
const knob = (converter: number, way: number, code: number) => () => { volts[converter]![way] = code }
const sees = (what: string, lights: bigint) => () => {
  if (shine() !== lights) wrong(`${what}: the lights are ${shine().toString(16)} and must be ${lights.toString(16)}`)
}
const column = (count: number, place: number) => ((1n << BigInt(count)) - 1n) << BigInt(16 * place)
const [CUE_A_LIGHT, CUE_B_LIGHT, EFFECT_LIGHT, LIMITER_LIGHT] = [1n << 15n, 1n << 31n, 1n << 47n, 1n << 63n]
/** What happens, in milliseconds after `start`. `mixer-watch/tests/emulated.rs` knows what must come out. */
const script: [number, () => void][] = [
  [20, sees('nobody said anything yet', 0n)],
  // Cue A trembles.
  ...tap(CUE_A, 100, 0.4), ...tap(CUE_A, 101, 59),
  [180, orders(1, 0b001)], [190, sees('the mixer said so', CUE_A_LIGHT)],
  // -30 dB, 0 dB, -33 dB, and more than there are lights.
  [191, orders(2, 0b110, [60, 120, 54, 255], 3, [0x21, 4, 0, 1280 & 255, 1280 >> 8, 234, 0])],
  [200, sees('four columns', column(1, 0) | column(11, 1) | column(1, 2) | column(15, 3) | CUE_B_LIGHT | EFFECT_LIGHT | LIMITER_LIGHT)],
  // Slider A goes from the middle to the top and to the bottom, in 20 ms each. Its ends are not quite reached.
  ...Array.from({ length: 200 }, (_, i): [number, () => void] => [210 + i / 10, knob(0, 5, 2048 + Math.round((i + 1) * 10))]),
  ...Array.from({ length: 200 }, (_, i): [number, () => void] => [260 + i / 10, knob(0, 5, 4048 - Math.round((i + 1) * 20))]),
  // One knob at each converter.
  [300, knob(0, 0, 1000)], [300, knob(1, 3, 3000)], [300, knob(2, 1, 500)],
  // The display is fine, so it says so: nothing was cut on its way.
  [324, () => { if (screen.cut) wrong(`${screen.cut} messages to the display don't end with a whole byte`) }],
  [325, look('what the mixer said', 191)],
  // One click of TIME forwards, two back.
  ...[[330, TIME_A, TIME_B], [350, TIME_B, TIME_A], [370, TIME_B, TIME_A]].flatMap(([at, one, two]): [number, () => void][] =>
    [[at!, press(one!, true)], [at! + 4, press(two!, true)], [at! + 8, press(one!, false)], [at! + 12, press(two!, false)]]),
  // The effect goes to 2, and touches nothing on its way.
  [400, knob(2, 4, 0)], [410, knob(2, 4, 977)],
  // The plug of the converters comes out for 50 ms.
  [450, () => { plugged = false }], [500, () => { plugged = true }],
  // Seven changes while nothing arrives: one more than a message can hold.
  [540, press(CUE_B, true)],
  [560, () => (deaf = true)],
  [565, press(CUE_B, false)],
  ...[TAP, SHORTER, LONGER].flatMap((pin, i) => tap(pin, 570 + 3 * i, 30)),
  [640, () => (deaf = false)],
  ...tap(TAP, 660, 40),
  // Without orders since 191 ms, the lights of the buttons blink and the columns are dark.
  [750, () => {
    const now = shine()
    if (now !== 0n && now !== (CUE_A_LIGHT | CUE_B_LIGHT | EFFECT_LIGHT)) wrong(`a silent mixer, and the lights are ${now.toString(16)}`)
  }],
  [751, look('that the mixer is silent', 691)],
  // Cue A is held, and the looks stop. The chip has to start again by itself, 50 ms later (the emulator counts twice as fast).
  [780, orders(3, 0b001, [120, 120, 120, 120])],
  [800, press(CUE_A, true)],
  [850, () => { stuck = true }], [851, () => { stuck = false }],
  [910, () => { if (restarts !== 1) wrong('the looks had stopped, and the chip did not start again') }],
  [1_200, press(CUE_A, false)],
  ...tap(CUE_A, 1_300, 100),
  // Half a second after the new start it knows that the mixer is silent. The words and the pictures since then are right.
  [1_480, look('that the mixer is silent, after the hang,', 1_400)],
  // The display loses its power for a moment. It is dark, with anything in its memory, and can't tell anybody.
  [1_500, () => {
    screen.on = false
    for (const strip of screen.dots) strip.fill(0x5a)
  }],
  // When it gets everything again, a spark on the clock makes one bit too many in strip 3. Only that strip may suffer.
  [1_501, () => { screen.spark = true }],
  [2_090, look('all of it again, after its power was gone,', 1_500)],
  // A new picture is on its way, and the main loop hangs after three bits of a byte. The display has got them.
  [2_100, orders(4, 0b001, [120, 120, 120, 120], 0, [0x22, 5, 0, 1280 & 255, 1280 >> 8, 351 & 255, 351 >> 8])],
  [2_105, () => { hang = 'soon' }],
  [2_110, () => { if (hang !== 'yes') wrong('no byte was on its way to the display, so the hang tested nothing') }],
  [2_170, () => { if (restarts !== 2) wrong('the main loop hung, and the chip did not start again') }],
  // The words and the picture after that are right.
  [2_300, orders(5, 0b001, [120, 120, 120, 120], 0, [0x21, 4, 0, 1280 & 255, 1280 >> 8, 234, 0])],
  [2_380, look('what the mixer said, after the main loop hung,', 2_300)],
]

const begun = Date.now()
for (let steps = 1, planned = false; !start || micros() < END * 1000; steps++) {
  chip.step()
  if (hang === 'now' && chip.core[0].regs.ipsr === 0) {
    chip.writeUint16(chip.core[0].PC, 0xe7fe)
    hang = 'yes'
    hangs = looks.length
  }
  if (steps % 16) continue
  if (start && !planned) {
    planned = true
    later.push(...script.map(([at, what]) => ({ at: start + at * MS, what })))
    later.sort((a, b) => a.at - b.at)
  }
  while (later.length && later[0]!.at <= nanos()) later.shift()!.what()
  if (!start && nanos() > 1000 * MS) throw new Error(`no board on the cable after a second: ${JSON.stringify(answers)}`)
}
const name = Buffer.from(answers.name!.slice(2)).toString('utf16le')
if (name !== 'Knob board') throw new Error(`the board says that its name is "${name}"`)
const [vendor, product] = [8, 10].map((at) => answers.device![at]! | answers.device![at + 1]! << 8)
if (vendor !== 0x1209 || product !== 2) throw new Error(`the board says that it is ${vendor}:${product}`)

await Bun.write(out, [
  'board-tape 1',
  "title The real program of the mixer's board, in an emulated Pico 2",
  'about Everything on the way once. Seven changes go by unseen, the converters are away for a moment, and the program hangs with Cue A held.',
  'hands SIMULATED: the real file for the board, in an emulator. No real chip, knob or cable.',
  ...lines, `${END * 1000} end`, '',
].join('\n'))
await Bun.write(`${out}.display`, pictures.join('\n'))

// The display could follow 10 MHz (data sheet p. 56), but over the cable each step gets 0.25 µs, also when a look comes in
// between. The emulator is up to 10 ns off.
if (fastest.clock < 490 || Object.values(fastest).some((ns) => ns < 240)) throw new Error(`too fast for the display: ${JSON.stringify(fastest)}`)
// One was cut by the hang, and one has the bit of the spark.
if (screen.cut !== 2 || screen.strange.length) throw new Error(`the display got ${screen.cut} messages with a part of a byte and not 2, and words that it doesn't know: ${screen.strange}`)

// The clock of the converters: at most 1 MHz, 250 ns for each half, 500 ns between two questions.
if (shortest.clock < 1000 || shortest.high < 250 || shortest.low < 250 || shortest.pause < 500) throw new Error(`too fast for an MCP3208: ${JSON.stringify(shortest)}`)
if (Math.max(...ways) - Math.min(...ways) > 4) throw new Error(`not all ways are asked equally often: ${ways}`)
looks.sort((a, b) => a - b)
const part = (p: number) => (looks[Math.floor(p * (looks.length - 1))]! / 1000).toFixed(1)
if (looks.at(-1)! > 90_000) throw new Error(`a look takes ${part(1)} of its 100 µs`)
console.log(`${looks.length} looks: half of them take less than ${part(0.5)} µs, 99% less than ${part(0.99)}, the longest ${part(1)}. They begin ${gaps.least / 1000} to ${gaps.most / 1000} µs apart, the most at ${gaps.at.toFixed(1)} ms.`)
console.log(`The converters: shortest clock ${shortest.clock} ns, high ${shortest.high}, low ${shortest.low}, pause ${shortest.pause}. The lights changed ${latched} times.`)
console.log(`The display got ${screen.bytes} bytes. In ns: ${JSON.stringify(fastest)}`)
console.log(`${out}: ${lines.length} lines in ${(Date.now() - begun) / 1000} s`)
