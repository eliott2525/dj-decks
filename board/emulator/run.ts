// Runs the file for the board in an emulated Pico 2, moves its emulated pins, and writes down what comes out of its emulated
// USB port as a tape. The program is the real one. The chip, the hands, the wheel and the cable are not.
//   bun emulator/run.ts EMULATOR board.uf2 emulated.tape
// EMULATOR is the folder `dist/cjs` of https://github.com/c1570/rp2350js. The workflow says how to get it.
import { resolve } from 'node:path'

const [emulator, program, out] = process.argv.slice(2)
if (!emulator || !program || !out) throw new Error('bun emulator/run.ts EMULATOR board.uf2 emulated.tape')
const from = (path: string) => require(resolve(emulator, path))
const { RP2350 } = from('rp2350.js')
const { ConsoleLogger, LogLevel } = from('utils/logging.js')
const usbWords = from('usb/setup.js')

const MS = 1_000_000 // The emulator counts nanoseconds.
const END = 1_300
const PLAY = 2, CUE = 3, A = 4, B = 5, LOOP_IN = 7, LOOP_OUT = 8, FOUR = 9, HAND = 20
const PLAY_LIGHT = 14, CUE_LIGHT = 15, HAND_POWER = 21

const chip = new RP2350({ coreArch: 'arm' })
chip.logger = new ConsoleLogger(LogLevel.Error)
chip.loadFirmware(program, { initChip: false })

// Every switch is open, nobody is at the wheel, and the tempo slider is in its middle.
for (let pin = PLAY; pin <= 12; pin++) chip.gpio[pin].setInputValue(true)
chip.gpio[HAND].setInputValue(false)
chip.adc.channelValues[0] = chip.adc.channelValues[1] = 2048

// The sensor of the wheel answers the question before, with an even number of ones.
let angle = 1000
let answer = 0
let stuck = false
chip.spi[0].onTransmit = (question: number) => {
  const now = answer.toString(2).replaceAll('0', '').length % 2 ? answer | 0x8000 : answer
  answer = question === 0xffff ? angle & 0x3fff : 0
  // When it is stuck, the program waits for ever, and only the watchdog can help.
  if (!stuck) chip.spi[0].completeTransmit(now)
}
chip.reset()

const lines: string[] = []
const later: { at: number; what: () => void }[] = []
let start = 0 // The moment when the player could read for the first time.
const micros = () => Math.round((chip.clock.nanos - start) / 1000)

// The player's end of the cable. It asks the board who it is, and then takes every message.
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
  start ||= chip.clock.nanos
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
  later.push({ at: chip.clock.nanos + MS / 5, what: next })
}
usb.onEndpointRead = (endpoint: number) => {
  if (endpoint !== 0) ordersGoTo = endpoint
}
const orders = (request: number, on: number, touchOff = false) => () => {
  if (!ordersGoTo) throw new Error('the board takes no orders')
  usb.endpointReadDone(ordersGoTo, new Uint8Array([1, touchOff ? 1 : 0, request, 0, on, 0, 0, 0]), 8)
  ordersGoTo = 0
}

const press = (pin: number, down: boolean) => () => chip.gpio[pin].setInputValue(!down)
const must = (what: string, pin: number, high: boolean) => () => {
  if (Boolean(chip.gpio[pin].value) !== high) throw new Error(`${what}: pin GP${pin} must be ${high ? 'high' : 'low'}`)
}
const tap = (pin: number, at: number, held: number): [number, () => void][] => [[at, press(pin, true)], [at + held, press(pin, false)]]
/** What happens, in milliseconds after `start`. `tapes/tests/emulated.rs` knows what must come out. */
const script: [number, () => void][] = [
  // Play trembles.
  ...tap(PLAY, 100, 0.4), ...tap(PLAY, 101, 59),
  [180, orders(1, 1)], [190, must('the player said so', PLAY_LIGHT, true)], [190, must('the player said so', CUE_LIGHT, false)],
  [200, press(CUE, true)],
  // One click of Browse.
  [220, press(A, true)], [225, press(B, true)], [230, press(A, false)], [235, press(B, false)],
  [260, () => (chip.adc.channelValues[0] = chip.adc.channelValues[1] = 3000)],
  [300, () => chip.gpio[HAND].setInputValue(true)],
  ...Array.from({ length: 40 }, (_, i): [number, () => void] => [310 + i, () => (angle += 20)]),
  [360, () => chip.gpio[HAND].setInputValue(false)],
  [370, must('the chip for the hand has power', HAND_POWER, true)], [371, orders(2, 1, true)],
  [380, must('the player took it away', HAND_POWER, false)], [381, orders(3, 1)],
  // Nine changes while nothing arrives: Cue comes up, and four buttons are tapped.
  [400, () => (deaf = true)],
  [405, press(CUE, false)],
  ...[PLAY, LOOP_IN, LOOP_OUT, FOUR].flatMap((pin, i) => tap(pin, 410 + 3 * i, 30)),
  [470, () => (deaf = false)],
  ...tap(PLAY, 520, 40),
  // Cue is held, and the program hangs. The chip has to start again by itself.
  [600, press(CUE, true)],
  [650, () => (stuck = true)], [700, () => (stuck = false)],
  [1_000, press(CUE, false)],
  ...tap(CUE, 1_100, 100),
]

const begun = Date.now()
for (let steps = 1, planned = false; !start || micros() < END * 1000; steps++) {
  chip.step()
  if (steps % 64) continue
  if (start && !planned) {
    planned = true
    later.push(...script.map(([at, what]) => ({ at: start + at * MS, what })))
  }
  const due = later.filter((l) => l.at <= chip.clock.nanos).sort((a, b) => a.at - b.at)
  for (const one of due) {
    later.splice(later.indexOf(one), 1)
    one.what()
  }
  if (!start && chip.clock.nanos > 1000 * MS) throw new Error(`no board on the cable after a second: ${JSON.stringify(answers)}`)
}
const name = Buffer.from(answers.name!.slice(2)).toString('utf16le')
if (name !== 'Button board') throw new Error(`the board says that its name is "${name}"`)
await Bun.write(out, [
  'board-tape 1',
  'title The real program, in an emulated Pico 2',
  'about Everything on the way once. Then nine changes go by unseen, and then the program hangs with Cue held.',
  'hands SIMULATED: the real file for the board, in an emulator. No real chip, button or cable.',
  ...lines, `${END * 1000} end`, '',
].join('\n'))
console.log(`${out}: ${lines.length} lines in ${(Date.now() - begun) / 1000} s`)
