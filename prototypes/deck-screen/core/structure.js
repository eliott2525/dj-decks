// The plan of an invented track: its parts, in bars, and what plays in each. The music and the small drawings both follow it.
const PARTS = {
  i: { name: 'Intro', kick: 1 }, h: { name: 'Intro', kick: 1, hat: 1, clap: 1 }, g: { name: 'Groove', kick: 1, hat: 1, clap: 1, bass: 1 },
  s: { name: 'Groove', kick: 1, hat: 1, clap: 1, bass: 1, stab: 1 }, b: { name: 'Break', pad: 1, stab: 1 }, t: { name: 'Break', hat: 1, bass: 1 },
  d: { name: 'Drop', kick: 1, hat: 1, clap: 1, bass: 1, stab: 1, lead: 1 }, p: { name: 'Drop', kick: 1, hat: 1, clap: 1, bass: 1, stab: 1, pad: 1 },
  l: { name: 'Break', pad: 1, lead: 1 }, o: { name: 'Outro', kick: 1, hat: 1 },
}
// Each letter is a part, each number its length in bars.
const PLANS = [
  'i8h8g16s16b16d32o8l8p16h8i8', 'h16g24b8s32t8d24l16d16h8', 'i16g16s16b8d16g8b16p32o16', 'h8g32t8s24l24d32h16i8',
  'i8h8s16b24d32g16t8p16o8', 'h16s32t8s16b8p32t4d16h8i8', 'i16h8g24l16d40o16i8', 'h8g16b8d16t8s16l16p40o16',
]
const read = PLANS.map((plan) => [...plan.matchAll(/([a-z])(\d+)/g)].map(([, part, bars]) => ({ bars: Number(bars), ...PARTS[part] })))
export const structure = (t) => read[((t.id * 2654435761) >>> 5) % read.length]
