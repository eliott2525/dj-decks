// What has to be measured before anybody listens to this mixer, and a small model that asks: would the check notice?
//
// Nothing that can make a sound is plugged in. The card measures its own outputs, through the cables 6 and 7.
// The model knows what the maker's guide says about the switches, and guesses the rest. It knows nothing about a real card.
import { LEVELS } from "./plan.ts";

/**
 * README.md as it was when somebody who didn't write it read it last. So far that was an AI agent, and no person.
 * No program can tell whether a sentence is dangerous. So check.ts only notices that a word changed.
 * After a new reading: write down who and when, and put in `words` what `bun check.ts --fingerprint` says.
 */
export const READ_BY = { on: "2026-12-25", who: "an AI agent that didn't write it", words: "c6526a887e5955ba" };

/** Every value that a check may read, and where it stands in `mixer/live` at commit d2e4573e. That isn't merged yet. */
export const READS: Record<string, { at: string; says: string }> = {
  card: { at: "View", says: "`Running`, or `Gone` 200 ms after the last block" },
  losses: { at: "View", says: "how often the card was away and came back. It counts what the driver reports, and pauses above 200 ms. It starts at 0 again with the program" },
  outs: { at: "View", says: "how many outputs the card has" },
  levels: { at: "View", says: "the peak of the inputs 1 to 4, after the trim. It falls by 20 dB in 1.7 seconds. Nothing while the card isn't running" },
  full: { at: "View", says: "how many numbers came in at full volume on each input, before the trim. It never goes down" },
  blocks: { at: "Shared", says: "how many blocks were made. It stands still when the card does" },
  short: { at: "Shared", says: "how many frames the card asked for and didn't bring. It never goes down" },
  trim: { at: "Shared", says: "a factor for one input, from 0 to 4" },
  meters: { at: "Shared", says: "how loud the room and the headphones are, as numbers" },
  card_gone: { at: "Shared", says: "the driver's word that the card is gone" },
};

/** PROPOSED by us, for numbers in a cable. None of them says how loud something may be for an ear. */
export const PROPOSED = {
  /** The test tone of the bench program, below the loudest number, in dB. */
  tone: -20,
  /** The floor is the level of an input with the tone off. It must be below this, or a hum hides too much. */
  floor: -80,
  /** An input moves when the tone lifts it by this much above its own floor, in dB. */
  moves: 10,
  /** And it is silent when the tone lifts it by less than this. What lies between is a leak. */
  silent: 3,
  /** One side of a source is this much below the other one, while only the other one plays. A real source leaks a little. */
  apart: 30,
  /** So far may a level be from the calculated one. INST in place of LINE is 23 dB away. */
  window: 10,
  /** So far may the four inputs be from each other, with every GAIN knob at its lowest place. */
  alike: 3,
  /** A sound that is 20 dB quieter must be measured 20 dB lower, give or take this. */
  ratio: 1,
  /** Seconds to wait after each change, because the level falls slowly: 90 dB take 7.7 s. */
  wait: 10,
};

// ---- what must exist first ---------------------------------------------------------------------------------------------------

export type Need = { id: string; what: string; now: string };
/** Without these, not even the first check can be done. */
export const MISSING: Need[] = [
  { id: "opens", what: "A program that opens this one card by its name and its USB number, with the same block and the same number of blocks in and out. It never takes another card.", now: "Missing. The part behind it exists: `mixer/live`, tested with a pretend card" },
  { id: "tone", what: "A test tone on exactly one of the four outputs, at a level that the program states. While this tool runs, **the mix reaches no output**. The tone starts with a press, ends by itself, and stays off when the card comes back.", now: "Missing" },
  { id: "log", what: "A log with the time, for each second and each change: `card`, `losses`, `outs`, `blocks`, `short`, `levels` and `full`. Also the longest pause between two blocks, and how often the driver reports a gap, because `losses` misses most short ones. When asked, it writes the four outputs into a file.", now: "The named values exist. The log, the longest pause and the driver's gaps don't" },
  { id: "notes", what: "Test sounds for the players: a note on the left side only, one on the right side only, each at the full volume of a file, and the same two 20 dB quieter.", now: "Missing" },
  { id: "adapter", what: "An adapter from the small jack of cable 7 to the large socket `PHONES`.", now: "Not in any sum. [€2.99](https://www.thomann.fr/the_tbone_headphone_adapter.htm)" },
];

/** Without these, nobody can say how loud it would be. So this plan has no listening test. */
export const BEFORE_LISTENING: Need[] = [
  { id: "passed", what: "Every check above has passed twice, with its numbers written down.", now: "None has been done" },
  { id: "volts", what: "The voltage at `PHONES`, for each place of the knob that will be used. Measured twice, and the higher one counts: with a resistor in place of the headphones, with as many ohms as they have, and with nothing in the socket except the meter. Headphones don't have the same ohms at every pitch, so the resistor alone can show too little. At low and at high pitches, with a meter that is made for them, because a simple one can show too little at high ones. With a steady tone at the loudest number that the program can send (0.89 of full volume, its limiter), and never at a quiet tone.", now: "Not measured. The maker prints one number for all outputs (+3 dBu), and doesn't say if it counts for `PHONES`" },
  { id: "headphones", what: "How loud these headphones are, from their maker, **with its unit**. Some makers say it for 1 volt, others for 1 milliwatt. At 32 ohm, the same headphones are 15 dB louder at 1 volt than at 1 milliwatt. And the number often counts for one pitch only. For the room: a sound level meter.", now: "Not known: no headphones are chosen" },
  { id: "margin", what: "Room for what the steady tone doesn't show. Between two numbers the wave can be higher: up to 4.7 dB was measured behind our limiter. And a wave with a flat top carries 3 dB more than a steady tone with the same peak.", now: "Not included in any number yet" },
  { id: "limit", what: "The loudest level that is allowed at the ear, and for how long, from a health authority that the plan names.", now: "Not chosen. **We name no number**" },
  { id: "return", what: "What the mixer does when its card comes back. Today it plays again by itself after 40 ms, as loud as before.", now: "Open. The owner decides" },
  { id: "order", what: "An order for switching on and off. What can sound is plugged in last and pulled out first. It is out before anybody touches cable 1, 2 or 3, and after each loss of the card.", now: "Not written" },
  { id: "reader", what: "A listening test, written with these numbers, that also looks where cable 5 goes, and read by somebody who didn't write it.", now: "Not written" },
];

/** Each one ends the check at once. */
export const STOPS: string[] = [
  "`card` isn't `Running`, `losses` is higher than when the check began, or `blocks` stands still or began again at 0.",
  "`short` rises after the first 10 seconds of the program, the driver reports a gap, or the longest pause is longer than the card's blocks last together.",
  "`outs` is below 4.",
  "`full` rises on any input, or a `CLIP` lamp lights up.",
  "An input moves or leaks that should be silent, or the one that should move doesn't.",
  "A level rises while the tone stays the same. In the checks 4 to 6, sound can go round inside the card: `INPUT 3`, `MIX`, `PHONES`, cable 7, and `INPUT 3` again.",
  "The lamp `+48 V` is lit, or something gets warm that was cold.",
  "Any sound can be heard, from anything.",
];

// ---- a card as the guide describes it -------------------------------------------------------------------------------------------

type Four = [number, number, number, number];
export type Card = {
  monitor: "A" | "B";
  /** `nearly`: so close to its end that a hand takes it for the end. */
  mix: "playback" | "nearly" | "between";
  mono: boolean;
  phantom: boolean;
  inst: boolean[];
  /** How much each PAD and each GAIN knob changes, in dB. */
  pad: Four;
  gain: Four;
  /** Where the wave is cut. It can happen before the numbers are full. */
  cut: number;
  /** The level of each input with nothing in it. A guess: the maker promises 100 dB between the loudest and the noise. */
  floor: Four;
  /** MIX also sends the inputs to PLAYBACK OUTPUTS A. The guide doesn't say so, and doesn't say no. */
  dirty: boolean;
  /** `back`: it was away, and is back before anybody looks. `paused`: it stood still for less than 200 ms, and nobody said so. */
  runs: "yes" | "dead" | "back" | "paused";
};
const four = (x: number): Four => [x, x, x, x];
/** Every switch as it should be. */
export const right = (): Card => ({
  monitor: "B", mix: "playback", mono: false, phantom: false, inst: [false, false, false, false], pad: four(0), gain: four(0),
  cut: 0, floor: four(-90), dirty: false, runs: "yes",
});

/** A wire from a socket to an input of the card. The sockets: `out1` to `out4` are the PLAYBACK OUTPUTS, `A.L` is a player. */
export type Wire = [from: string, input: 1 | 2 | 3 | 4];
/** Which outputs or players sound, in dB below their loudest. */
export type Sounds = Record<string, number>;
export type Reading = { running: boolean; lost: boolean; paused: boolean; dB: Four; full: boolean[] };

const linear = (dB: number) => 10 ** (dB / 20);
const dB = (x: number) => 20 * Math.log10(x);
/** PHONES is at one marked place. How loud that is, nobody knows, so the model takes something. */
const PHONES = -10;

/** What the program would show, long enough after the last change. */
export function read(card: Card, wires: Wire[], sounds: Sounds): Reading {
  const paused = card.runs === "paused", lost = card.runs === "back";
  if (card.runs === "dead") return { running: false, lost, paused, dB: four(-Infinity), full: [false, false, false, false] };
  const input = (volts: number, i: number) => dB(volts) - (card.inst[i] ? LEVELS.instrument : LEVELS.line) - card.pad[i]! + card.gain[i]!;
  const program = (n: number) => (`out${n}` in sounds ? linear(LEVELS.mixerGives + sounds[`out${n}`]!) : 0);
  let volts: number[] = four(0);
  // Again and again, because a wrong MIX sends the inputs to PHONES, and cable 7 brings PHONES to the inputs.
  for (let round = 0; round < 12; round++) {
    // The inputs on their way through MIX: what would be full volume as a number leaves as the loudest voltage.
    const through = volts.map((x, i) => (card.mix === "playback" ? 0 : linear(Math.min(input(x, i), card.cut) + LEVELS.mixerGives - (card.mix === "nearly" ? 30 : 0))));
    const direct = (side: 0 | 1) => (card.mono ? through.reduce((sum, x) => sum + x, 0) : through[side]! + through[side + 2]!);
    const at = (place: string) => {
      if (place.startsWith("phones")) {
        const side = place.endsWith("L") ? 0 : 1;
        return (card.monitor === "B" ? program(3 + side) : program(1 + side) + direct(side)) * linear(PHONES);
      }
      if (place === "out1" || place === "out2") return program(Number(place[3])) + (card.dirty ? direct(place === "out1" ? 0 : 1) : 0);
      if (place.startsWith("out")) return program(Number(place[3]));
      return place in sounds ? linear(sounds[place]!) : 0;
    };
    volts = [1, 2, 3, 4].map((no) => wires.filter((w) => w[1] === no).reduce((sum, w) => sum + at(w[0]), 0));
  }
  const free = volts.map((x, i) => Math.min(input(x, i), card.cut));
  // Two sounds that have nothing to do with each other: their squares add up.
  return { running: true, lost, paused, dB: free.map((x, i) => dB(Math.hypot(linear(x), linear(card.floor[i]!)))) as Four, full: free.map((x) => x >= 0) };
}

// ---- the checks -------------------------------------------------------------------------------------------------------------------

/** All that may ever be plugged in during a check. The headphones and cable 5 aren't here, and nothing else is possible. */
const PLUGS = {
  nothing: { says: "Nothing. No power.", wires: [] },
  power: { says: "Cables 1, 2 and 3.", wires: [] },
  "room to 1, 2": { says: "Cable 6 from `PLAYBACK OUTPUTS A` to `INPUT 1` and `2`.", wires: [["out1", 1], ["out2", 2]] },
  "room to 3, 4": { says: "Later the same cable to `INPUT 3` and `4`.", wires: [["out1", 3], ["out2", 4]] },
  "B to 1, 2": { says: "Cable 6 from `PLAYBACK OUTPUTS B` to `INPUT 1` and `2`.", wires: [["out3", 1], ["out4", 2]] },
  "phones to 3, 4": { says: "Cable 7, with the adapter, from `PHONES` to `INPUT 3` and `4`.", wires: [["phones.L", 3], ["phones.R", 4]] },
  "player A": { says: "Cable 6 from player A to `INPUT 1` and `2`.", wires: [["A.L", 1], ["A.R", 2]] },
  "source B": { says: "Cable 7 from the other source to `INPUT 3` and `4`.", wires: [["B.L", 3], ["B.R", 4]] },
  empty: { says: "**Nothing in the outputs and nothing in `PHONES`.**", wires: [] },
} satisfies Record<string, { says: string; wires: Wire[] }>;
export type Plug = keyof typeof PLUGS;
export const ALLOWED: Record<Plug, { says: string; wires: Wire[] }> = PLUGS;

/** One reading: which inputs must move, and all others must be silent. `set` moves a switch for this reading only. */
export type Look = { wires: Wire[]; sounds: Sounds; moves: number[]; set?: Partial<Card> };
export type Check = {
  id: string;
  title: string;
  plugged: Plug[];
  doing: string;
  passes: string;
  /** What it can't tell. */
  not: string;
  reads: string[];
  needs: string[];
  /** Switches that stand somewhere else in this check only. */
  set?: Partial<Card>;
  looks: Look[];
  /** The level is near the calculated one, and the four inputs are near each other. */
  known?: boolean;
  /** Each second look is the same sound, 20 dB quieter. */
  ratio?: boolean;
  /** The other side of the same source doesn't have to be silent, only far below. */
  apart?: boolean;
  /** What happens here on purpose, and is no reason to stop. */
  expected?: string;
  /** Checks that must be done again after this one, because it moved a switch. */
  again?: string[];
};

const looks = (from: Plug[], outs: Record<number, number[]>, set?: Partial<Card>): Look[] =>
  Object.entries(outs).map(([n, moves]) => ({ wires: from.flatMap((p) => ALLOWED[p].wires), sounds: { [`out${n}`]: PROPOSED.tone }, moves, ...(set && { set }) }));
const ALWAYS = ["card", "losses", "blocks", "short", "full"];

export const CHECKS: Check[] = [
  {
    id: "eyes", title: "The switches, by eye", plugged: ["nothing"],
    doing: "Write down what you see, and only then compare it with this list. Do it twice, better with a second person. `+48 V` off, `LINE` four times, no `PAD`, no `MONO`, `MIX` at the end marked PB, `MONITOR` pressed, the four `GAIN` knobs and `PHONES` at their lowest end. Each player has a charger or a battery of its own.",
    passes: "Both readings are the same as this list.",
    not: "For some of the mistakes in the table below, looking is the only check.",
    reads: [], needs: [], looks: [],
  },
  {
    id: "card", title: "The card alone", plugged: ["power", "empty"],
    doing: "Let the program run for two hours without any tone. Write down the level of each input: that is its floor. Write down the name of the card, and where the volume controls stand that Linux has for it. They must not move again until the last check.",
    passes: `\`card\` is \`Running\` all the time, \`outs\` is 4, \`losses\` is 0, \`short\` doesn't rise after the first 10 seconds, \`blocks\` goes on rising, \`full\` doesn't, and the driver reports no gap. Each floor is below ${PROPOSED.floor} dB. The lamp for power is lit and \`+48 V\` is dark.`,
    not: "Four silent inputs are also what a card shows whose inputs don't work. The next check finds that.",
    reads: [...ALWAYS, "outs", "levels"], needs: ["opens", "log"],
    looks: [{ wires: [], sounds: {}, moves: [] }],
  },
  {
    id: "room", title: "The outputs of the room, measured by the card", plugged: ["power", "room to 1, 2", "room to 3, 4"],
    doing: "The tone on output 1, then 2, 3 and 4, one at a time. Then all of it again with the plugs in `INPUT 3` and `4`.",
    passes: `Output 1 moves only input 1, and output 2 only input 2. Later it is 3 and 4. Outputs 3 and 4 move nothing. Each level is within ${PROPOSED.window} dB of ${LEVELS.mixerGives + PROPOSED.tone - LEVELS.line} dB [calculated], and the four are within ${PROPOSED.alike} dB of each other.`,
    not: "It doesn't see cable 5 or the speakers. If `PAD` is pressed on all four inputs, nobody knows whether the level leaves the window: the maker doesn't say how much `PAD` takes away.",
    reads: [...ALWAYS, "levels"], needs: ["opens", "tone", "log"], known: true,
    looks: [...looks(["room to 1, 2"], { 1: [1], 2: [2], 3: [], 4: [] }), ...looks(["room to 3, 4"], { 1: [3], 2: [4], 3: [], 4: [] })],
  },
  {
    id: "mix", title: "Is `MIX` at its end?", plugged: ["power", "B to 1, 2", "phones to 3, 4"],
    doing: "Put `MONITOR` on A, for this check only. Turn `PHONES` from its lowest end to its middle, and mark the place. **This mark is for a cable, and never for ears.** The tone on output 1, then 2: this shows that `PHONES` and cable 7 work. Then `MIX` to its middle, and the tone on output 3: this shows that the check can see `MIX`. Then `MIX` back to PB, and the tone on output 3, then 4.",
    passes: "Output 1 moves only input 3, and output 2 only input 4. With `MIX` in the middle, output 3 moves the inputs 1 and 3. If input 4 moves too, `MONO` is pressed. With `MIX` at PB, output 3 moves only input 1, and output 4 only input 2.",
    not: "It follows from the guide: with `MONITOR` on A, `MIX` also works on `PHONES`. Nobody has tried it. **A knob that is only a little away from its end can pass.** With `MIX` in the middle, input 3 gets only a weak sound, at best about -64 dB [a guess], and maybe too little to move. Then this check has failed, and **the plan stops here** until somebody finds a better one. Nobody turns anything up to make it pass.",
    reads: [...ALWAYS, "levels"], needs: ["opens", "tone", "log", "adapter"], set: { monitor: "A" },
    looks: [
      ...looks(["B to 1, 2", "phones to 3, 4"], { 1: [3], 2: [4] }),
      ...looks(["B to 1, 2", "phones to 3, 4"], { 3: [1, 3] }, { mix: "between" }),
      ...looks(["B to 1, 2", "phones to 3, 4"], { 3: [1], 4: [2] }),
    ],
  },
  {
    id: "phones", title: "The headphones socket, measured by the card", plugged: ["power", "B to 1, 2", "phones to 3, 4"],
    doing: "Put `MONITOR` back on B. The tone on output 1, then 2, 3 and 4. Mark the plug of cable 7 that moves input 3: it is the left one.",
    passes: "Outputs 1 and 2 move nothing. Output 3 moves only the inputs 1 and 3, and output 4 only 2 and 4.",
    not: "It doesn't say how loud headphones would be. For that, the voltage has to be measured.",
    reads: [...ALWAYS, "levels"], needs: ["opens", "tone", "log", "adapter"],
    looks: looks(["B to 1, 2", "phones to 3, 4"], { 1: [], 2: [], 3: [1, 3], 4: [2, 4] }),
  },
  {
    id: "leak", title: "Does `MIX` reach the sockets of the room?", plugged: ["power", "room to 1, 2", "phones to 3, 4"],
    doing: "With `MIX` at PB, the tone on output 1, then 2: this shows that cable 6 works. Then the tone on output 3. While it plays, turn `MIX` to its middle, wait 10 seconds and read. Then to its other end, wait and read. Then back to PB. Input 3 shows that the tone still plays. The same with output 4, and input 4. Then do the checks 4 and 5 again, in this order: they prove where both switches stand now. At the end, `PHONES` goes back to its lowest end.",
    passes: "Output 1 moves only input 1, and output 2 only input 2. Output 3 moves only input 3, and output 4 only input 4, at every place of `MIX`. If input 1 or 2 moves or leaks when `MIX` turns, the room's sockets aren't clean, and this wiring has to change.",
    not: "The guide speaks only of `MAIN OUT` and `PHONES`. So this asks something that nobody knows. A leak can be weak here, about -64 dB for the whole track [a guess], and still be clearly heard in a room. So write down how much each input rose, also when it passed.",
    reads: [...ALWAYS, "levels"], needs: ["opens", "tone", "log", "adapter"], set: { mix: "between" }, again: ["mix", "phones"],
    looks: [
      ...looks(["room to 1, 2", "phones to 3, 4"], { 1: [1], 2: [2] }, { mix: "playback" }),
      ...looks(["room to 1, 2", "phones to 3, 4"], { 3: [3], 4: [4] }),
    ],
  },
  ...(["A", "B"] as const).map((id): Check => {
    const [first, name, plug] = id === "A" ? [1, "Player A", "player A"] as const : [3, "The other source", "source B"] as const;
    return {
      id: `player ${id}`, title: `${name}, at its loudest`, plugged: ["power", plug, "empty"],
      doing: `First make the source silent for the room, as above. Then every volume that goes into the cable at its **highest** place, because it can be turned there later. The note on the left side only, at the full volume of a file, then 20 dB quieter. The same on the right side.${id === "B" ? " The marked plug belongs in `INPUT 3`." : ""} **At the end: the note off, then every volume of the source at its lowest place.** Only then may anything else go into it.`,
      passes: `Left moves input ${first}, and input ${first + 1} stays at least ${PROPOSED.apart} dB below it. Right moves input ${first + 1}, and input ${first} stays as far below. The inputs of the other pair are silent. The quieter note is measured 20 dB lower, within ${PROPOSED.ratio} dB. \`full\` doesn't rise and \`CLIP\` stays dark. Write down how far left and right are from each other: \`trim\` can make them equal later, and never the \`GAIN\` knobs.`,
      not: "A source always lets a little of one side into the other, and nobody told us how much. So a silent other side isn't asked for here. Two equal levels prove nothing: they are also equal when both sides are cut. That is why the quieter note is there. A volume of the source that wasn't at its highest place isn't found.",
      reads: [...ALWAYS, "levels", "trim"], needs: ["opens", "log", "notes"], ratio: true, apart: true,
      looks: ([["L", first], ["R", first + 1]] as const).flatMap(([side, input]) =>
        // The other side of a real source isn't quite silent. 60 dB below is a guess.
        [0, -20].map((dB) => ({ wires: ALLOWED[plug].wires, sounds: { [`${id}.${side}`]: dB, [`${id}.${side === "L" ? "R" : "L"}`]: dB - 60 }, moves: [input] }))),
    };
  }),
  {
    id: "lost player", title: "One source goes", plugged: ["power", "player A", "source B", "empty"],
    doing: "Both sources are silent for the room, as above, and play the quieter note at a low volume, at which the inputs still move. Now the mix reaches the outputs, and both sliders are up. The program writes its four outputs into a file. Pull cable 6 out of the card 20 times, then switch player A off. In the first try that means pulling the USB cable out of its sound card. **The Mac may then go on through its own speakers, or through anything it is paired with.** So look once more, before the first pull, that they are muted and that Bluetooth is off. Then the same with cable 7 and the other source. At the end: both notes off, then every volume of the sources at its lowest place.",
    passes: "The levels of the other source go on. `card` stays `Running`, `losses` and `short` stay the same, `blocks` goes on rising, and the driver reports no gap. The file has no gap in the other source.",
    not: "The size of the click is in the file. With a pretend cable it was clear: only 8 to 11 dB below the note.",
    expected: "The two inputs of the pulled source go silent, hum or click, and `full` or `CLIP` may answer on these two. All the rest of the list still counts.",
    reads: [...ALWAYS, "levels", "meters"], needs: ["opens", "log", "notes"], looks: [],
  },
  {
    id: "lost card", title: "The card goes and comes back", plugged: ["power", "player A", "source B", "empty"],
    doing: "Both sources play the quieter note, as before. Pull cable 3 and put it back, 20 times. Then only cable 2, once. Then both. Afterwards: both notes off, every volume of the sources at its lowest place, all trims at 1, and **the tool of the tone running, so that the mix reaches no output.** Only then take cables 6 and 7 out, and do check 3 again with cable 6.",
    passes: "The program says that the card is gone, shows no levels, and blames neither player. Afterwards it is the same card with 4 outputs, `losses` is one higher for each time that it was gone, the volume controls of Linux stand where they stood in check 2, and check 3 passes again.",
    not: "A pause below 200 ms that the driver doesn't report isn't counted. Only the longest pause in the log shows it. After a return the mix plays again by itself: that is why nothing may be plugged into the outputs here.",
    expected: "While the card is away: `card` says `Gone`, `blocks` stands still, `losses` rises when it comes back, `short` may rise, the longest pause is long, the driver reports gaps, and the levels are missing. A few seconds after each return, all that must be over.",
    reads: [...ALWAYS, "card_gone", "levels", "outs"], needs: ["opens", "tone", "log", "notes"], looks: [],
  },
];

// ---- would the check notice? ----------------------------------------------------------------------------------------------------------

/** What can be wrong. `wires` changes where the plugs are, for the checks in which that cable has its final place. */
export type Wrong = { name: string; card?: (c: Card) => void; wires?: (w: Wire[]) => Wire[]; found: "eyes" | string[] };
const swap = (one: string, two: string) => (wires: Wire[]): Wire[] => wires.map(([from, to]) => [from === one ? two : from === two ? one : from, to]);
const EVERY = ["card", "room", "mix", "phones", "leak", "player A", "player B"];

/** `found` is what README.md says. check.ts compares it with what the model finds. */
export const WRONGS: Wrong[] = [
  { name: "The card is dead", card: (c) => { c.runs = "dead"; }, found: EVERY },
  { name: "The card was away for more than 200 ms, or the driver reported it", card: (c) => { c.runs = "back"; }, found: EVERY },
  { name: "The card stood still for less than 200 ms, and only the longest pause in the log shows it", card: (c) => { c.runs = "paused"; }, found: EVERY },
  { name: "Input 1 hums", card: (c) => { c.floor[0] = -55; }, found: EVERY },
  { name: "`MONITOR` on A", card: (c) => { c.monitor = "A"; }, found: ["phones", "leak"] },
  { name: "`MIX` clearly away from its end", card: (c) => { c.mix = "between"; }, found: ["mix"] },
  { name: "`MIX` a little away from its end", card: (c) => { if (c.mix === "playback") c.mix = "nearly"; }, found: "eyes" },
  { name: "`MIX` also reaches the sockets of the room", card: (c) => { c.dirty = true; }, found: ["leak"] },
  { name: "`MONO` pressed", card: (c) => { c.mono = true; }, found: ["mix"] },
  { name: "Left and right changed over at player A", wires: swap("A.L", "A.R"), found: ["player A"] },
  { name: "Left and right changed over at the other source", wires: swap("B.L", "B.R"), found: ["player B"] },
  { name: "Cable 6 isn't in, or is broken", wires: (w) => w.filter(([from]) => !/^out|^A/.test(from)), found: ["room", "mix", "phones", "leak", "player A"] },
  { name: "Cable 7 isn't in, or `PHONES` gives nothing", wires: (w) => w.filter(([from]) => !/^phones|^B/.test(from)), found: ["mix", "phones", "leak", "player B"] },
  { name: "The plugs of the room in `PLAYBACK OUTPUTS B`", wires: (w) => (w.some(([from]) => from === "out3") ? w : w.map(([from, to]) => [from === "out1" ? "out3" : from === "out2" ? "out4" : from, to])), found: ["room", "leak"] },
  { name: "`INST` on one input", card: (c) => { c.inst[0] = true; }, found: ["room", "player A"] },
  { name: "`INST` on all four", card: (c) => { c.inst = [true, true, true, true]; }, found: ["room", "player A", "player B"] },
  { name: "`PAD` pressed on one input", card: (c) => { c.pad[1] = 6; }, found: ["room"] },
  { name: "One `GAIN` knob turned up", card: (c) => { c.gain[0] = 12; }, found: ["room"] },
  { name: "Two `GAIN` knobs so high that both sides are cut", card: (c) => { c.gain = [30, 30, 0, 0]; }, found: ["room", "player A"] },
  { name: "Both sides cut before the numbers are full", card: (c) => { c.gain = [25, 25, 25, 25]; c.cut = -3; }, found: ["room", "player A", "player B"] },
  { name: "`PAD` pressed on all four", card: (c) => { c.pad = four(6); }, found: "eyes" },
  { name: "`+48 V` on", card: (c) => { c.phantom = true; }, found: "eyes" },
  { name: "One charger for both players", found: "eyes" },
  { name: "A source whose own volume can still go up", found: "eyes" },
];

/** Why this check doesn't pass, or nothing. */
export function fails(check: Check, wrong?: Wrong): string[] {
  const why: string[] = [];
  const levels: number[] = [];
  let before: Reading | undefined;
  for (const look of check.looks) {
    const card = { ...right(), ...structuredClone(check.set ?? {}), ...structuredClone(look.set ?? {}) };
    wrong?.card?.(card);
    const wires = wrong?.wires?.(look.wires) ?? look.wires;
    const off = read(card, wires, {}), on = read(card, wires, look.sounds);
    if (!on.running) why.push("the card isn't running");
    if (on.lost) why.push("losses went up");
    if (on.paused) why.push("the longest pause is too long");
    if (on.full.includes(true)) why.push("full went up");
    for (const input of [1, 2, 3, 4]) {
      const level = on.dB[input - 1]!, rose = level - off.dB[input - 1]!;
      const should = look.moves.includes(input);
      if (off.dB[input - 1]! > PROPOSED.floor) why.push(`the floor of input ${input} is too high`);
      const other = check.apart && !should && look.wires.some((w) => w[1] === input);
      if (other) {
        if (level > on.dB[look.moves[0]! - 1]! - PROPOSED.apart) why.push(`input ${input} isn't far below input ${look.moves[0]}`);
      } else if (should ? !(rose >= PROPOSED.moves) : rose >= PROPOSED.silent) why.push(`input ${input} ${should ? "doesn't move" : rose >= PROPOSED.moves ? "moves" : "leaks"}`);
      if (should && check.known) {
        levels.push(level);
        if (Math.abs(level - (LEVELS.mixerGives + PROPOSED.tone - LEVELS.line)) > PROPOSED.window) why.push(`input ${input} is far from the calculated level`);
      }
    }
    if (check.ratio && before) {
      const input = look.moves[0]! - 1;
      if (Math.abs(before.dB[input]! - on.dB[input]! - 20) > PROPOSED.ratio) why.push(`input ${input + 1} doesn't follow the quieter note`);
      before = undefined;
    } else before = on;
  }
  if (levels.length && Math.max(...levels) - Math.min(...levels) > PROPOSED.alike) why.push("the inputs aren't alike");
  return [...new Set(why)];
}
