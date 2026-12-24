// Every wire of the player: on the breadboard, at the plugs of the button board, and from box to box.
// The pictures, the diagrams and the tables of the manual are all drawn from these lists. check.ts follows each wire and compares it with the pin table of the board's program.

// ---- the breadboard. A hole is a letter and a number, as printed on it: rows a to e hang together, and rows f to j. T+ T- are the rails at the top, B+ B- at the bottom.
export type Bit = { step: string; kind: 'wire' | 'part' | 'out'; a: string; b?: string; what?: string; to?: string; colour?: string }
const RED = '#d6372b', DARK = '#3a3a3c', BLUE = '#2b6cb0', GREEN = '#2f8f4e', AMBER = '#c98a00', VIOLET = '#7a4fb5'
export const COLOURS = { RED, DARK, BLUE, GREEN, AMBER, VIOLET }

/** The Pico sits with its USB socket at the left end: legs 1 to 20 in row c, legs 40 to 21 in row h. */
export const legHole = (leg: number) => leg <= 20 ? `c${leg}` : `h${41 - leg}`
const near = (leg: number, row: 'a' | 'b' | 'i' | 'j') => `${row}${leg <= 20 ? leg : 41 - leg}` // a free hole beside a leg

const key = (step: string, leg: number, to: string, ohm = '4.7 kΩ'): Bit[] => [
  { step, kind: 'part', a: near(leg, 'a'), b: `B+${leg}`, what: ohm },
  { step, kind: 'out', a: near(leg, 'b'), to: to, colour: BLUE },
]
export const BOARD: Bit[] = [
  { step: '2.1', kind: 'wire', a: near(36, 'j'), b: 'T+5', colour: RED },
  { step: '2.1', kind: 'wire', a: near(38, 'j'), b: 'T-3', colour: DARK },
  { step: '2.1', kind: 'wire', a: 'T+62', b: 'B+62', colour: RED },
  { step: '2.1', kind: 'wire', a: 'T-60', b: 'B-60', colour: DARK },
  ...key('2.3', 4, 'Play'), ...key('2.3', 5, 'Cue'), { step: '2.3', kind: 'out', a: 'B-2', to: 'Ground of the keys', colour: DARK },
  ...key('2.4', 10, 'Loop in'), ...key('2.4', 11, 'Loop out'), ...key('2.4', 12, '4 beat'), ...key('2.4', 14, '8 beat'),
  ...key('2.5', 15, 'Jump back'), ...key('2.5', 16, 'Jump ahead'),
  ...key('2.6', 6, 'Browse A'), ...key('2.6', 7, 'Browse B'), ...key('2.6', 9, 'Browse push', '2.2 kΩ'), { step: '2.6', kind: 'out', a: 'B-21', to: 'Browse C and push', colour: DARK },
  { step: '2.7', kind: 'wire', a: near(31, 'j'), b: 'j34', colour: GREEN }, { step: '2.7', kind: 'wire', a: near(33, 'j'), b: 'j36', colour: DARK },
  { step: '2.7', kind: 'wire', a: near(32, 'j'), b: 'j38', colour: GREEN }, { step: '2.7', kind: 'wire', a: near(35, 'j'), b: 'j40', colour: RED },
  { step: '2.7', kind: 'part', a: 'h34', b: 'h36', what: '100 nF' }, { step: '2.7', kind: 'part', a: 'g36', b: 'g38', what: '100 nF' },
  { step: '2.7', kind: 'out', a: 'f34', to: 'Slider 2', colour: GREEN }, { step: '2.7', kind: 'out', a: 'f36', to: "Slider 1 and 1'", colour: DARK },
  { step: '2.7', kind: 'out', a: 'f38', to: "Slider 2'", colour: GREEN }, { step: '2.7', kind: 'out', a: 'f40', to: "Slider 3 and 3'", colour: RED },
  { step: '2.8', kind: 'part', a: near(19, 'a'), b: 'a24', what: '330 Ω' }, { step: '2.8', kind: 'part', a: near(20, 'b'), b: 'b27', what: '330 Ω' },
  { step: '2.8', kind: 'out', a: 'c24', to: 'Play light +', colour: AMBER }, { step: '2.8', kind: 'out', a: 'c27', to: 'Cue light +', colour: AMBER }, { step: '2.8', kind: 'out', a: 'B-30', to: 'Both lights -', colour: DARK },
  { step: '3.2', kind: 'wire', a: near(26, 'j'), b: 'j46', colour: VIOLET }, { step: '3.2', kind: 'part', a: 'g46', b: 'g50', what: '330 Ω' },
  { step: '3.2', kind: 'part', a: 'i46', b: 'T-46', what: '4.7 kΩ' }, { step: '3.2', kind: 'part', a: 'h46', b: 'h48', what: '100 nF' }, { step: '3.2', kind: 'wire', a: 'j48', b: 'T-48', colour: DARK },
  { step: '3.2', kind: 'out', a: 'f50', to: 'Touch OUT', colour: VIOLET }, { step: '3.2', kind: 'out', a: near(27, 'i'), to: 'Touch VDD', colour: VIOLET }, { step: '3.2', kind: 'out', a: 'T-52', to: 'Touch GND', colour: DARK },
  { step: '3.7', kind: 'out', a: 'T+16', to: 'Sensor 3.3', colour: RED }, { step: '3.7', kind: 'out', a: 'T-18', to: 'Sensor GND', colour: DARK },
  { step: '3.7', kind: 'out', a: near(22, 'i'), to: 'Sensor CS', colour: BLUE }, { step: '3.7', kind: 'out', a: near(24, 'i'), to: 'Sensor CLK', colour: BLUE },
  { step: '3.7', kind: 'out', a: near(21, 'i'), to: 'Sensor MISO', colour: BLUE }, { step: '3.7', kind: 'out', a: near(25, 'i'), to: 'Sensor MOSI', colour: BLUE },
]

/** What the pin table of the program (board/watch/src/pins.rs) calls a wire, and what we call it here. */
export const NAMES: Record<string, string> = {
  Play: 'Play', Cue: 'Cue', 'Browse A': 'Browse A', 'Browse B': 'Browse B', 'Browse push': 'Browse push', 'Loop in': 'Loop in', 'Loop out / Exit': 'Loop out', '4 beat ½×': '4 beat', '8 beat 2×': '8 beat',
  'Jump back': 'Jump back', 'Jump ahead': 'Jump ahead', 'Play light': 'Play light +', 'Cue light': 'Cue light +', 'Wheel sensor: data out': 'Sensor MISO', 'Wheel sensor: select': 'Sensor CS',
  'Wheel sensor: clock': 'Sensor CLK', 'Wheel sensor: data in': 'Sensor MOSI', 'Hand on the wheel': 'Touch OUT', 'Power of the touch board': 'Touch VDD', 'Tempo track 1': 'Slider 2', 'Tempo track 2': "Slider 2'",
}

// ---- the six plugs of the button board in the box. The carrier with these plugs has not been drawn: the order of the contacts is agreed between the teams, not real.
export type Plug = { id: string; name: string; step: string; side: string; contacts: { is: string; leg: string; to: string }[]; cut: string; from: string }
export const PLUGS: Plug[] = [
  { id: 'P1', name: 'Keys', step: '5.3', side: 'front, left', cut: '200 to Play and Cue, 190 to the other four', from: 'the six keys of the field sheet', contacts: [
    { is: 'Play', leg: '4', to: 'K2' }, { is: 'Cue', leg: '5', to: 'K1' }, { is: 'Loop in', leg: '10', to: 'K3' }, { is: 'Loop out', leg: '11', to: 'K4' }, { is: '4 beat', leg: '12', to: 'K5' }, { is: '8 beat', leg: '14', to: 'K6' }, { is: 'Ground', leg: 'GND', to: 'other contact of all six' }] },
  { id: 'P2', name: 'Lights', step: '5.3', side: 'front, left', cut: '200', from: 'the lights beside Play and Cue', contacts: [{ is: 'Play light +', leg: '19 through 330 Ω', to: 'E5, plus' }, { is: 'Cue light +', leg: '20 through 330 Ω', to: 'E6, plus' }, { is: 'Ground', leg: 'GND', to: 'minus of both' }] },
  { id: 'P3', name: 'Tempo', step: '5.3', side: 'right, front corner', cut: '220', from: 'the slider', contacts: [{ is: 'Top', leg: '35', to: "3 and 3'" }, { is: 'Track 1', leg: '31', to: '2' }, { is: 'Track 2', leg: '32', to: "2'" }, { is: 'Bottom', leg: '33', to: "1 and 1'" }] },
  { id: 'P4', name: 'Wheel angle', step: '5.3', side: 'right, back corner', cut: '170', from: 'the sensor board S2', contacts: [{ is: '3.3 V', leg: '36', to: '3.3' }, { is: 'Ground', leg: 'GND', to: 'GND' }, { is: 'Select', leg: '22', to: 'CS' }, { is: 'Clock', leg: '24', to: 'CLK' }, { is: 'Data out', leg: '21', to: 'MISO' }, { is: 'Data in', leg: '25', to: 'MOSI' }] },
  { id: 'P5', name: 'Wheel touch', step: '5.3', side: 'front, middle', cut: '170', from: 'the touch board T4', contacts: [{ is: '3.3 V', leg: '36', to: 'nothing. Leave it empty' }, { is: 'Ground', leg: 'GND', to: 'GND' }, { is: 'Hand', leg: '26 through 330 Ω', to: 'OUT' }, { is: 'Power', leg: '27', to: 'VDD' }] },
  { id: 'P6', name: 'Browse and Jump', step: '5.1', side: 'right, middle', cut: '330', from: 'the screen sheet', contacts: [{ is: 'Browse A', leg: '6', to: 'A' }, { is: 'Browse B', leg: '7', to: 'B' }, { is: 'Browse push', leg: '9', to: 'one push contact' }, { is: 'Jump back', leg: '15', to: 'K7' }, { is: 'Jump ahead', leg: '16', to: 'K8' }, { is: 'Ground', leg: 'GND', to: 'C, the other push contact, other contact of K7 and K8' }, { is: '3.3 V', leg: '36', to: 'nothing. Leave it empty' }] },
]

// ---- the cables from box to box. `cad` is the name of the cable in the model.
export type Link = { no: string; name: string; from: string; to: string; way: string; long: string; cad: string; box: string; desk?: string }
export const LINKS: Link[] = [
  { no: '4', name: 'Power', from: 'Supply 4', to: 'Computer 1, USB-C socket', way: 'USB-C goes in both ways round. It is the only USB-C socket of the computer', long: '1200', cad: 'power cable', box: '4.8', desk: '1.2' },
  { no: '8', name: 'USB of the sound card', from: 'Computer 1, USB 2, lower', to: 'Sound card 5, USB', way: 'square plug: the two cut corners up', long: '450', cad: 'USB of the sound card', box: '4.8', desk: '1.4' },
  { no: '17', name: 'USB of the button board', from: 'Computer 1, USB 2, upper', to: 'Button board 16, Micro-USB', way: 'Micro-USB goes in one way only. Compare the shapes first and never force it', long: '500', cad: 'USB of the control board', box: '4.8', desk: '1.6' },
  { no: '14', name: 'USB of the music sockets', from: 'Computer 1, USB 3, lower', to: 'Cable of the hub 13', way: 'blue inside at both ends', long: '500', cad: 'USB of the hub', box: '4.8', desk: '1.7' },
  { no: '6', name: 'Sound inside', from: 'Sound card 5, OUTPUTS 1 (L) and 2 (R)', to: 'Sound sockets 7', way: 'white to white, red to red', long: '500', cad: 'sound 1', box: '4.8' },
  { no: '10', name: 'Flat cable of the screen', from: 'Computer 1, CAM/DISP 1', to: 'Screen 9', way: 'at the computer the metal contacts face the USB sockets', long: '200', cad: 'flat cable', box: '5.1', desk: '1.9' },
  { no: '11', name: '5 V of the screen', from: 'Computer 1, pins 2 and 6', to: 'Screen 9', way: 'red on pin 2, black on pin 6, nothing on pin 4', long: '210', cad: '5 V for the screen', box: '5.1', desk: '1.9' },
  { no: '31', name: 'Sound to the mixer', from: 'Sound card 5 on the table, sockets 7 in the box', to: 'Mixer, LINE', way: 'white is left, red is right. Never PHONO', long: '1000', cad: '', box: '5.5', desk: '1.5' },
]

/** Follows the wires: every hole gets the name of its group. Parts are not wires. */
export function nets(bits: Bit[]) {
  const up = new Map<string, string>(); const top = (h: string): string => { const u = up.get(h); return u && u !== h ? top(u) : h }
  const strip = (h: string) => /^[TB][+-]/.test(h) ? h.slice(0, 2) : `${'abcde'.includes(h[0]) ? 'low' : 'high'}${h.slice(1)}`
  const join = (a: string, b: string) => up.set(top(a), top(b))
  for (const b of bits) if (b.kind === 'wire') join(strip(b.a), strip(b.b!))
  return (hole: string) => top(strip(hole))
}
