// The five wires, once. The check compares the KiCad files with this table, and the drawings print it.
// Plugs P1 and P2: the proposed plugs of the board that carries the Pico. Nobody has drawn that board yet.
export const WIRES = [
  { contact: 1, net: '/PLAY_KEY', name: 'Play key', plug: 'P1', plugContact: 1, gp: 2, use: 'Key(Button::Play)', on: ['SW2.1'] },
  { contact: 2, net: '/CUE_KEY', name: 'Cue key', plug: 'P1', plugContact: 2, gp: 3, use: 'Key(Button::Cue)', on: ['SW1.1'] },
  { contact: 3, net: '/PLAY_LIGHT', name: 'Play light +', plug: 'P2', plugContact: 1, gp: 14, use: 'Light(Button::Play)', on: ['D2.2'] },
  { contact: 4, net: '/CUE_LIGHT', name: 'Cue light +', plug: 'P2', plugContact: 2, gp: 15, use: 'Light(Button::Cue)', on: ['D1.2'] },
  { contact: 5, net: '/GND', name: 'Ground', plug: 'P1', plugContact: 7, gp: null, use: '', on: ['SW1.2', 'SW2.2', 'D1.1', 'D2.1'] },
] as const

/** Heights in mm, seen from the upper face of the metal sheet, so below it is negative. */
export const HEIGHT = {
  top: -12, // upper side of the board: 5 under the plate of the switches (Cherry), which hardware/player puts at -7
  spacer: 1.5, // between the bottom of a boss of the tray (-10.5) and the board
  nut: 4, // lock nut M3 with a plastic ring, DIN 985, at most
  screw: 20, // M3 countersunk: the length includes the head
  socket: 1.8, // Kailh PG151101S11, below the board
  plug: 6.1, // S5B-XH-A, "insulation height" at DigiKey
  light: 1.1, // Würth 150120VS75000
  solder: 1.8, // legs of J1 that stick out on the upper side: 3.4 long (JST) less 1.6. The solder itself is not counted
  plugOut: 13.8, // free way in front of J1, to pull the cable out: the plug is 7.75 long (JST), which leaves 6 for its wires to bend. That 6 is a guess
} as const

export const FILES = { board: 'button-board.kicad_pcb', circuit: 'button-board.kicad_sch', symbols: 'button-board.kicad_sym', footprints: 'button-board.pretty', project: 'button-board.kicad_pro' } as const
