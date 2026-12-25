// What has to be measured before anybody listens to this mixer, and a small model that asks: would the check notice?
//
// Nothing that can make a sound is plugged in. The card measures its own outputs, through the cables 6 and 7.
// The model knows what the maker's guide says about the switches. It knows nothing about a real card.
import { LEVELS } from "./plan.ts";

/** The program behind the mixer's inputs. It isn't merged yet, and was only tested with a pretend card. */
export const PROGRAM = { what: "`mixer/live`", commit: "d2e4573e" };

/** Every value that a check may read, and where it stands in that program. */
export const READS: Record<string, { at: string; says: string }> = {
  card: { at: "View", says: "`Running`, or `Gone` 200 ms after the last block" },
  losses: { at: "View", says: "how often the card was away and came back. It starts at 0 again with the program" },
  unfed: { at: "View", says: "for how many seconds the card has brought too little" },
  outs: { at: "View", says: "how many outputs the card has" },
  levels: { at: "View", says: "the peak of the inputs 1 to 4, after the trim. Nothing while the card isn't running" },
  full: { at: "View", says: "how many numbers came in at full volume on each input, before the trim. It never goes down" },
  quiet: { at: "Seen", says: "for how many seconds an input has been below -60 dB" },
  blocks: { at: "Shared", says: "how many blocks were made. It stands still when the card does" },
  trim: { at: "Shared", says: "a factor for one input, from 0 to 4" },
  meters: { at: "Shared", says: "how loud the room and the headphones are, as numbers" },
  card_gone: { at: "Shared", says: "the driver's word that the card is gone" },
};

/** From the program: below this an input counts as silent. */
export const SILENT = -60;

/** PROPOSED by us, for numbers in a cable. None of them says how loud something may be for an ear. */
export const PROPOSED = {
  /** The test tone of the bench program, below the loudest number, in dB. */
  tone: -20,
  /** So far may a level be from the calculated one. INST in place of LINE is 23 dB away. */
  window: 10,
  /** So far may the four inputs be from each other, with every GAIN knob at its lowest place. */
  alike: 3,
  /** A sound that is 20 dB quieter must be measured 20 dB lower, give or take this. */
  ratio: 1,
};

// ---- what must exist first ---------------------------------------------------------------------------------------------------

export type Need = { id: string; what: string; now: string };
/** Without these, not even the first check can be done. */
export const MISSING: Need[] = [
  { id: "opens", what: "A program that opens this one card by its name and its USB number, with the same block and the same number of blocks in and out. It never takes another card.", now: "Missing. The part behind it exists: `mixer/live`, tested with a pretend card" },
  { id: "tone", what: "A test tone on exactly one of the four outputs, **in place of the mix**, at a level that the program states. It starts with a press, ends by itself, and stays off when the card comes back.", now: "Missing" },
  { id: "log", what: "A log with the time, for each second and each change: `card`, `losses`, `unfed`, `outs`, `blocks`, `levels`, `full`, `quiet`. And the longest pause between two blocks, because a pause below 200 ms counts as no loss. When asked, it also writes the four outputs into a file.", now: "The values exist. The log and the longest pause don't" },
  { id: "notes", what: "Test sounds for the players: a note on the left side only, one on the right side only, one at the full volume of a file, and the same one 20 dB quieter.", now: "Missing" },
  { id: "adapter", what: "An adapter from the small jack of cable 7 to the large socket `PHONES`.", now: "Not in any sum. [€2.99](https://www.thomann.fr/the_tbone_headphone_adapter.htm)" },
];

/** Without these, nobody can say how loud it would be. So this plan has no listening test. */
export const BEFORE_LISTENING: Need[] = [
  { id: "passed", what: "Every check above has passed twice, with its numbers written down.", now: "None has been done" },
  { id: "volts", what: "The voltage at `PHONES`, with the headphones in it and nobody wearing them, for each marked place of the knob. Measured at the loudest that the program can send (0.89 of full volume, its limiter), and never at a quiet tone.", now: "Not measured. The maker prints one number for all outputs (+3 dBu), and doesn't say if it counts for `PHONES`" },
  { id: "headphones", what: "How loud these headphones are at 1 volt, from their maker. The same for the speakers, or a sound level meter in the room.", now: "Not known: no headphones are chosen" },
  { id: "limit", what: "The loudest level that is allowed at the ear, and for how long, from a health authority that the plan names.", now: "Not chosen. **We name no number**" },
  { id: "return", what: "What the mixer does when its card comes back. Today it plays again by itself after 40 ms, as loud as before.", now: "Open. The owner decides" },
  { id: "order", what: "An order for switching on and off. What can sound is plugged in last and pulled out first. It is out before anybody touches cable 1, 2 or 3, and after each loss of the card.", now: "Not written" },
  { id: "reader", what: "A listening test, written with these numbers, that also looks where cable 5 goes, and read by somebody who didn't write it.", now: "Not written" },
];

/** Each one ends the check at once. */
export const STOPS: string[] = [
  "`card` isn't `Running`, `losses` is higher than when the check began, or `blocks` stands still or began again at 0.",
  "`unfed` is above 0, or `outs` is below 4.",
  "`full` rises on any input, or a `CLIP` lamp lights up.",
  "An input moves that should be silent, or the one that should move is silent.",
  "A level rises while the tone stays the same.",
  "The lamp `+48 V` is lit, or something gets warm that was cold.",
];

// ---- a card as the guide describes it -------------------------------------------------------------------------------------------

type Four = [number, number, number, number];
export type Card = {
  monitor: "A" | "B";
  mix: "playback" | "between";
  mono: boolean;
  phantom: boolean;
  inst: boolean[];
  /** How much each PAD and each GAIN knob changes, in dB. */
  pad: Four;
  gain: Four;
  /** Where the wave is cut. It can happen before the numbers are full. */
  cut: number;
  /** `back`: it was away during the check, and is back before anybody looks. */
  runs: "yes" | "dead" | "back";
};
const four = (x: number): Four => [x, x, x, x];
/** Every switch as it should be. */
export const right = (): Card => ({ monitor: "B", mix: "playback", mono: false, phantom: false, inst: [false, false, false, false], pad: four(0), gain: four(0), cut: 0, runs: "yes" });

/** A wire from a socket to an input of the card. The sockets: `out1` to `out4` are the PLAYBACK OUTPUTS, `A.L` is a player. */
export type Wire = [from: string, input: 1 | 2 | 3 | 4];
/** Which outputs or players sound, in dB below their loudest. */
export type Sounds = Record<string, number>;
export type Reading = { running: boolean; lost: boolean; dB: Four; full: boolean[] };

const linear = (dB: number) => 10 ** (dB / 20);
/** PHONES is at one marked place. How loud that is, nobody knows, so the model takes something. */
const PHONES = -10;

/** What the program would show. */
export function read(card: Card, wires: Wire[], sounds: Sounds): Reading {
  if (card.runs === "dead") return { running: false, lost: false, dB: four(-Infinity), full: [false, false, false, false] };
  const out = (n: number) => (`out${n}` in sounds ? linear(LEVELS.mixerGives + sounds[`out${n}`]!) : 0);
  let into: number[] = four(0);
  // Three rounds, because a wrong MIX sends the inputs to PHONES, and cable 7 brings PHONES to the inputs.
  for (let round = 0; round < 3; round++) {
    const raw = into;
    const phones = (side: 0 | 1) => {
      if (card.monitor === "B") return out(3 + side) * linear(PHONES);
      const both = raw[0]! + raw[1]! + raw[2]! + raw[3]!;
      const direct = card.mix === "playback" ? 0 : card.mono ? both : raw[side]! + raw[side + 2]!;
      return (out(1 + side) + direct) * linear(PHONES);
    };
    const at = (place: string) => {
      if (place.startsWith("out")) return out(Number(place.slice(3)));
      if (place.startsWith("phones")) return phones(place.endsWith("L") ? 0 : 1);
      return place in sounds ? linear(sounds[place]!) : 0;
    };
    into = [1, 2, 3, 4].map((input) => wires.filter((w) => w[1] === input).reduce((sum, w) => sum + at(w[0]), 0));
  }
  const free = into.map((x, i) => 20 * Math.log10(x) - (card.inst[i] ? LEVELS.instrument : LEVELS.line) - card.pad[i]! + card.gain[i]!);
  return {
    running: true, lost: card.runs === "back",
    dB: free.map((x) => Math.min(x, card.cut)) as Four,
    full: free.map((x) => Math.min(x, card.cut) >= 0),
  };
}

// ---- the checks -------------------------------------------------------------------------------------------------------------------

/** One reading: which inputs must move, and all others must be silent. `set` moves a switch for this reading only. */
export type Look = { wires: Wire[]; sounds: Sounds; moves: number[]; set?: Partial<Card> };
export type Check = {
  id: string;
  title: string;
  plugged: string;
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
  /** Checks that must be done again after this one, because it moved a switch. */
  again?: string[];
};

const LOOP6: Wire[] = [["out1", 1], ["out2", 2]];
const LOOP6B: Wire[] = [["out1", 3], ["out2", 4]];
const OUTS_B: Wire[] = [["out3", 1], ["out4", 2]];
const LOOP7: Wire[] = [["phones.L", 3], ["phones.R", 4]];
const one = (wires: Wire[], out: string, moves: number[]): Look => ({ wires, sounds: { [out]: PROPOSED.tone }, moves });
const player = (id: "A" | "B", first: 1 | 3): Look[] => {
  const wires: Wire[] = [[`${id}.L`, first], [`${id}.R`, (first + 1) as 2 | 4]];
  return ([["L", first], ["R", first + 1]] as const).flatMap(([side, input]) =>
    [0, -20].map((dB) => ({ wires, sounds: { [`${id}.${side}`]: dB }, moves: [input] })));
};

export const CHECKS: Check[] = [
  {
    id: "eyes", title: "The switches, by eye", plugged: "Nothing. No power.",
    doing: "Write down what you see, and only then compare it with this list. Do it twice, better with a second person. `+48 V` off, `LINE` four times, no `PAD`, no `MONO`, `MIX` at the end marked PB, `MONITOR` pressed, the four `GAIN` knobs and `PHONES` at their lowest end. Each player has a charger or a battery of its own.",
    passes: "Both readings are the same as this list.",
    not: "For three of the mistakes in the table below, this look is the only check.",
    reads: [], needs: [], looks: [],
  },
  {
    id: "card", title: "The card alone", plugged: "Cables 1, 2 and 3.",
    doing: "Let the program run for two hours without any tone. Write down the four levels, the name of the card, and where the volume controls stand that Linux has for it. They must not move again until the last check.",
    passes: "`card` is `Running` all the time, `outs` is 4, `losses` and `unfed` are 0, `blocks` goes on rising, `full` doesn't, and `quiet` counts on for all four inputs. The lamp for power is lit and `+48 V` is dark.",
    not: "Four silent inputs are also what a card shows whose inputs don't work. The next check finds that.",
    reads: ["card", "losses", "unfed", "outs", "blocks", "full", "quiet", "levels"], needs: ["opens", "log"],
    looks: [{ wires: [], sounds: {}, moves: [] }],
  },
  {
    id: "room", title: "The outputs of the room, measured by the card", plugged: "Cable 6 from `PLAYBACK OUTPUTS A` to `INPUT 1` and `2`. Later the same plugs in `INPUT 3` and `4`.",
    doing: "The tone on output 1, then 2, 3 and 4, one at a time. Then all of it again with the plugs in `INPUT 3` and `4`.",
    passes: `Output 1 moves only input 1, and output 2 only input 2. Later it is 3 and 4. Outputs 3 and 4 move nothing. With the tone ${-PROPOSED.tone} dB below full, each level is within ${PROPOSED.window} dB of ${LEVELS.mixerGives + PROPOSED.tone - LEVELS.line} dB [calculated], and the four are within ${PROPOSED.alike} dB of each other.`,
    not: "It doesn't see cable 5 or the speakers. If PAD is pressed on all four inputs, nobody knows whether the level leaves the window: the maker doesn't say how much PAD takes away.",
    reads: ["levels", "quiet", "full", "card", "losses"], needs: ["opens", "tone", "log"], known: true,
    looks: [
      ...[1, 2, 3, 4].map((n) => one(LOOP6, `out${n}`, n < 3 ? [n] : [])),
      ...[1, 2, 3, 4].map((n) => one(LOOP6B, `out${n}`, n < 3 ? [n + 2] : [])),
    ],
  },
  {
    id: "mix", title: "Is `MIX` really at its end?", plugged: "Cable 6 from `PLAYBACK OUTPUTS B` to `INPUT 1` and `2`. Cable 7, with the adapter, from `PHONES` to `INPUT 3` and `4`.",
    doing: "Put `MONITOR` on A, for this check only. Turn `PHONES` from its lowest end to its middle, and mark the place. The tone on output 1, then 2: this shows that `PHONES` and cable 7 work. Then `MIX` to its middle, and the tone on output 3: this shows that the check can see `MIX`. Then `MIX` back to PB, and the tone on output 3, then 4.",
    passes: "Output 1 moves only input 3, and output 2 only input 4. With `MIX` in the middle, output 3 moves the inputs 1 and 3. If input 4 moves too, `MONO` is pressed. With `MIX` at PB, output 3 moves only input 1, and output 4 only input 2.",
    not: "It follows from the guide: with `MONITOR` on A, `MIX` also works on `PHONES`. Nobody has tried it. If the middle place doesn't move input 3, this check is worth nothing, and only the eye is left. A knob that is almost at its end can stay below -60 dB.",
    reads: ["levels", "quiet", "full", "card", "losses"], needs: ["opens", "tone", "log", "adapter"], set: { monitor: "A" },
    looks: [
      one([...OUTS_B, ...LOOP7], "out1", [3]), one([...OUTS_B, ...LOOP7], "out2", [4]),
      { ...one([...OUTS_B, ...LOOP7], "out3", [1, 3]), set: { mix: "between" } },
      one([...OUTS_B, ...LOOP7], "out3", [1]), one([...OUTS_B, ...LOOP7], "out4", [2]),
    ],
  },
  {
    id: "phones", title: "The headphones socket, measured by the card", plugged: "The same.",
    doing: "Put `MONITOR` back on B. The tone on output 1, then 2, 3 and 4. Mark the plug of cable 7 that moves input 3: it is the left one.",
    passes: "Outputs 1 and 2 move nothing. Output 3 moves only the inputs 1 and 3, and output 4 only 2 and 4.",
    not: "It doesn't say how loud headphones would be. For that, the voltage has to be measured.",
    reads: ["levels", "quiet", "full", "card", "losses"], needs: ["opens", "tone", "log", "adapter"],
    looks: [1, 2, 3, 4].map((n) => one([...OUTS_B, ...LOOP7], `out${n}`, n < 3 ? [] : [n - 2, n])),
  },
  {
    id: "leak", title: "Does `MIX` reach the sockets of the room?", plugged: "Cable 6 from `PLAYBACK OUTPUTS A` to `INPUT 1` and `2`. Cable 7 stays.",
    doing: "With `MIX` at PB, the tone on output 1, then 2: this shows that cable 6 works. Then the tone on output 3. While it plays, turn `MIX` slowly to its other end, and back to PB. The same with output 4. Then do the last two checks again, in the same order: they prove where both switches stand now. `PHONES` goes back to its lowest end.",
    passes: "Output 1 moves only input 1, and output 2 only input 2. Output 3 moves only input 3, and output 4 only input 4, at every place of `MIX`. If input 1 or 2 moves when `MIX` turns, the room's sockets aren't clean, and this wiring has to change.",
    not: "The guide speaks only of `MAIN OUT` and `PHONES`. So this asks something that nobody knows. That `MIX` really let something through at that moment isn't shown: `MAIN OUT` would show it, and no cable of this plan fits there.",
    reads: ["levels", "quiet", "full", "card", "losses"], needs: ["opens", "tone", "log", "adapter"], set: { mix: "between" }, again: ["mix", "phones"],
    looks: [
      { ...one([...LOOP6, ...LOOP7], "out1", [1]), set: { mix: "playback" } }, { ...one([...LOOP6, ...LOOP7], "out2", [2]), set: { mix: "playback" } },
      one([...LOOP6, ...LOOP7], "out3", [3]), one([...LOOP6, ...LOOP7], "out4", [4]),
    ],
  },
  ...(["A", "B"] as const).map((id): Check => {
    const [first, no, name] = id === "A" ? [1, 6, "Player A"] as const : [3, 7, "The other source"] as const;
    return {
      id: `player ${id}`, title: `${name}, at its loudest`, plugged: `Cable ${no}, from ${id === "A" ? "player A" : "the source"} to \`INPUT ${first}\` and \`${first + 1}\`. Nothing in the outputs, nothing in \`PHONES\`.`,
      doing: `Every volume of the source at its **highest** place, because it can be turned there later. The note on the left side only, at the full volume of a file, then 20 dB quieter. The same on the right side. All trims are 1.${id === "B" ? " The marked plug belongs in `INPUT 3`." : ""}`,
      passes: `Left moves only input ${first}, right only input ${first + 1}. The quieter note is measured 20 dB lower, within ${PROPOSED.ratio} dB. \`full\` doesn't rise and \`CLIP\` stays dark. Then \`trim\` makes both sides equal, and never the \`GAIN\` knobs.`,
      not: `Two equal levels prove nothing: they are also equal when both sides are cut. That is why the quieter note is there. A volume of the source that wasn't at its highest place isn't found.`,
      reads: ["levels", "quiet", "full", "trim", "card", "losses"], needs: ["opens", "log", "notes"], ratio: true, looks: player(id, first),
    };
  }),
  {
    id: "lost player", title: "One source goes", plugged: "Cables 6 and 7, from both sources. **Nothing in the outputs, nothing in `PHONES`.**",
    doing: "Both sources play, both sliders are up. Pull cable 6 out of the card 20 times, then switch player A off. Then the same with cable 7 and the other source. The program writes its four outputs into a file.",
    passes: "The levels of the other source go on. `card` stays `Running`, `losses` stays the same, and `blocks` goes on rising. The file has no gap in the other source.",
    not: "The size of the click is in the file. With a pretend cable it was clear: only 8 to 11 dB below the note.",
    reads: ["levels", "card", "losses", "blocks", "meters"], needs: ["opens", "log", "notes"], looks: [],
  },
  {
    id: "lost card", title: "The card goes and comes back", plugged: "The same. **Nothing in the outputs, nothing in `PHONES`.**",
    doing: "Pull cable 3 and put it back, 20 times. Then only cable 2, once. Then both.",
    passes: "The program says that the card is gone, shows no levels, and blames neither player. Afterwards it is the same card with 4 outputs, `losses` is one higher for each time that it was gone, and check 3 passes again.",
    not: "A pause below 200 ms that the driver doesn't report isn't counted. Only the longest pause in the log shows it. After a return the mix plays again by itself: that is why nothing may be plugged into the outputs here.",
    reads: ["card", "card_gone", "losses", "levels", "outs", "blocks"], needs: ["opens", "tone", "log", "notes"], looks: [],
  },
];

// ---- would the check notice? ----------------------------------------------------------------------------------------------------------

/** What can be wrong. `wires` changes where the plugs are, for the checks in which that cable has its final place. */
export type Wrong = { name: string; card?: (c: Card) => void; wires?: (w: Wire[]) => Wire[]; found: "eyes" | string[] };
const swap = (one: string, two: string) => (wires: Wire[]): Wire[] => wires.map(([from, to]) => [from === one ? two : from === two ? one : from, to]);

/** `found` is what README.md says. check.ts compares it with what the model finds. */
export const WRONGS: Wrong[] = [
  { name: "The card is dead", card: (c) => { c.runs = "dead"; }, found: ["card", "room", "mix", "phones", "leak", "player A", "player B"] },
  { name: "The card was away for a moment", card: (c) => { c.runs = "back"; }, found: ["card", "room", "mix", "phones", "leak", "player A", "player B"] },
  { name: "`MONITOR` on A", card: (c) => { c.monitor = "A"; }, found: ["phones", "leak"] },
  { name: "`MIX` not at its end", card: (c) => { c.mix = "between"; }, found: ["mix"] },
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
  let before: { look: Look; reading: Reading } | undefined;
  for (const look of check.looks) {
    const card = { ...right(), ...structuredClone(check.set ?? {}), ...structuredClone(look.set ?? {}) };
    wrong?.card?.(card);
    const reading = read(card, wrong?.wires?.(look.wires) ?? look.wires, look.sounds);
    if (!reading.running) why.push("the card isn't running");
    if (reading.lost) why.push("losses went up");
    if (reading.full.includes(true)) why.push("full went up");
    for (const input of [1, 2, 3, 4]) {
      const dB = reading.dB[input - 1]!, moves = dB > SILENT;
      if (moves !== look.moves.includes(input)) why.push(`input ${input} ${moves ? "moves" : "is silent"}`);
      if (moves && check.known) {
        levels.push(dB);
        if (Math.abs(dB - (LEVELS.mixerGives + PROPOSED.tone - LEVELS.line)) > PROPOSED.window) why.push(`input ${input} is far from the calculated level`);
      }
    }
    if (check.ratio && before) {
      const input = look.moves[0]! - 1;
      if (Math.abs(before.reading.dB[input]! - reading.dB[input]! - 20) > PROPOSED.ratio) why.push(`input ${input + 1} doesn't follow the quieter note`);
      before = undefined;
    } else before = { look, reading };
  }
  if (levels.length && Math.max(...levels) - Math.min(...levels) > PROPOSED.alike) why.push("the inputs aren't alike");
  return [...new Set(why)];
}
