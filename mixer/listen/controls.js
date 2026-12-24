// The controls of the mixer, by name. Their order is the one of `Control::ALL` in mixer/core/src/control.rs, and
// check.js compares both.
export const NAMES = [
  'gainA', 'gainB', 'lowA', 'lowB', 'midA', 'midB', 'highA', 'highB', 'filterA', 'filterB', 'sliderA', 'sliderB',
  'cueA', 'cueB', 'echoA', 'echoB', 'reverbA', 'reverbB', 'blend', 'phones', 'main', 'echoAmount', 'echoBeats',
  'reverbAmount', 'reverbLength', 'tempo', 'resonance', 'kill',
]
export const NUMBER = Object.fromEntries(NAMES.map((name, i) => [name, i]))
