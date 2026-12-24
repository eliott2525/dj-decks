// Follows every sound and every clock through the plan, and pulls out each cable and each box in turn.
//   bun hardware/mixer/check.ts          checks the plan, the lists in README.md, the drawing, and itself
//   bun hardware/mixer/check.ts --write  writes the lists, the drawing and channels.json again
// It calculates. It says nothing about hum, clicks or a real sound card.
import { drawing } from "./draw.ts";
import { lists } from "./lists.ts";
import { BASKETS, type Basket, type Cable, type Design, DESIGNS, INPUTS, insides, LEVELS, OUTPUTS, PARTS, part, STEPS, total } from "./plan.ts";

const SOUNDS = ["A.L", "A.R", "B.L", "B.R"];
const EARS = ["room.L", "room.R", "phones.L", "phones.R"];
const base = (socket: string) => socket.split("#")[0]!;
const boxOf = (socket: string) => socket.split(/[.#]/)[0]!;

type Edge = { from: string; to: string; kind: string; box?: string; cable?: number };

/** All ways that sound can go. A place is a socket, a channel inside a socket (`card.usb#in1`), or a point of the mix. */
function edges(design: Design): Edge[] {
  const all: Edge[] = design.inside.map(([from, to, kind]) => ({ from, to, kind, box: boxOf(from) === "mix" ? "computer" : boxOf(from) }));
  for (const cable of design.cables) {
    if (cable.kind === "power") continue;
    for (const wire of cable.wires) for (const carried of wire.carries) {
      const channel = carried.startsWith("#") ? carried : "";
      let to = wire.to + channel;
      if (wire.to === "headphones") to = `phones.${carried.slice(1)}`;
      if (wire.to.startsWith("speakers.")) to = `room.${wire.to.slice(-1)}`;
      all.push({ from: wire.from + channel, to, kind: cable.kind, cable: cable.no });
    }
  }
  return all;
}

/** Where each sound begins: at the socket, in the number that leaves the player, or in the phone's socket. */
const starts = (design: Design, sound: string) => {
  const from = new Set(edges(design).map((e) => e.from));
  return [sound, `${sound[0]}.out#${sound[2]}`].filter((place) => from.has(place));
};

/** What fails, with everything that hangs on it: a box without power is gone too. */
function gone(design: Design, what: string): Set<string> {
  const out = new Set([what]);
  for (let again = true; again;) {
    again = false;
    for (const box of design.boxes) {
      if (out.has(box.id)) continue;
      const power = design.cables.filter((c) => c.kind === "power" && c.wires.some((w) => boxOf(w.to) === box.id));
      if (box.needs.some((n) => out.has(n)) || power.some((c) => out.has(`cable ${c.no}`))) {
        out.add(box.id);
        again = true;
      }
    }
  }
  return out;
}

/** Which ears hear which sound, and by which way. */
function heard(design: Design, lost = new Set<string>()): Map<string, string[][]> {
  const all = edges(design).filter((e) => !(e.box && lost.has(e.box)) && !lost.has(`cable ${e.cable}`));
  const ways = new Map<string, string[][]>();
  for (const sound of SOUNDS) {
    if (lost.has(sound[0]!)) continue;
    const walk = (place: string, way: string[]) => {
      if (way.includes(place)) return;
      const next = [...way, place];
      if (EARS.includes(place)) ways.set(`${sound} > ${place}`, [...(ways.get(`${sound} > ${place}`) ?? []), next]);
      for (const e of all) if (e.from === place) walk(e.to, next);
    };
    for (const start of starts(design, sound)) walk(start, []);
  }
  return ways;
}

const WANTED = SOUNDS.flatMap((s) => ["room", "phones"].map((to) => `${s} > ${to}.${s[2]}`));

/** For each cable and each box: which pairs are still heard when it is gone. */
export function losses(design: Design) {
  const things = [
    ...design.cables.map((c) => ({ id: `cable ${c.no}`, name: `Cable ${c.no}: ${c.name}`, side: c.side as string, doubt: !!c.doubt })),
    ...design.boxes.filter((b) => b.side !== "out").map((b) => ({ id: b.id, name: b.name, side: b.side as string, doubt: false })),
  ];
  return things.map((thing) => {
    const still = heard(design, gone(design, thing.id));
    const pair = (s: string, to: string) => ["L", "R"].every((x) => still.has(`${s}.${x} > ${to}.${x}`));
    return { ...thing, still: { "A room": pair("A", "room"), "B room": pair("B", "room"), "A phones": pair("A", "phones"), "B phones": pair("B", "phones") } };
  });
}

// ---- the rules --------------------------------------------------------------------------------------------------------------

export function faults(design: Design): string[] {
  const bad: string[] = [];
  const say = (ok: boolean, text: string) => { if (!ok) bad.push(`${design.id}: ${text}`); };
  const sockets = new Map(design.boxes.flatMap((b) => b.sockets.map((s) => [s.id, s] as const)));

  // Every plug has a socket that it fits, and no socket has two plugs.
  const used = new Map<string, number>();
  const ends = (cable: Cable) => cable.wires.flatMap((w) => [
    // the USB cable has a wire in each direction, so its ends are swapped in the second one
    { socket: base(w.from), plug: boxOf(w.from) === boxOf(cable.wires[0]!.from) ? cable.from : cable.to },
    { socket: base(w.to), plug: boxOf(w.to) === boxOf(cable.wires[0]!.to) ? cable.to : cable.from },
  ]);
  for (const cable of design.cables) for (const end of new Map(ends(cable).map((e) => [e.socket, e])).values()) {
    const socket = sockets.get(end.socket);
    say(!!socket, `cable ${cable.no} goes to ${end.socket}, which doesn't exist`);
    say(!socket || socket.takes.includes(end.plug), `cable ${cable.no} has a plug ${end.plug} that doesn't fit ${end.socket}`);
    say(!used.has(end.socket), `cables ${used.get(end.socket)} and ${cable.no} are in the same socket ${end.socket}`);
    used.set(end.socket, cable.no);
  }
  say(new Set(design.cables.map((c) => c.no)).size === design.cables.length, "two cables have the same number");
  design.cables.forEach((c, i) => say(c.no === i + 1, `cable ${c.no} is number ${i + 1} on the list`));

  // Every box that needs the strip has a cable for it.
  for (const box of design.boxes) for (const need of box.needs) {
    const kind = need === "strip" ? "power" : "numbers";
    say(design.cables.some((c) => c.kind === kind && c.wires.some((w) => [boxOf(w.from), boxOf(w.to)].sort().join() === [need, box.id].sort().join())), `${box.id} gets no cable from ${need}`);
  }

  // The settings are the ones that the guide asks for, and the ways inside the card were made from them.
  const made = insides(design.settings, design.id === "analogue" ? 4 : 0);
  say(JSON.stringify(design.inside.slice(0, made.length)) === JSON.stringify(made), "the ways inside the card don't fit its settings");
  say(design.settings.mix === "playback", "MIX must be on PB");
  say(design.settings.monitor === "B", "MONITOR must be on B");

  // The right sound in the right ear, and nothing else. Everything goes through the mix, over the sockets of the two lists.
  const ways = heard(design);
  for (const want of WANTED) say(ways.has(want), `nobody hears ${want}`);
  for (const [name, all] of ways) {
    say(WANTED.includes(name), `the wrong sound: ${name}`);
    for (const way of all) {
      say(way.some((p) => p.startsWith("mix.")), `${name} goes around the mix, over ${way.slice(1, -1).join(" and ")}`);
      const [sound, to] = name.split(" > ") as [string, string];
      const other = way.find((p) => SOUNDS.some((s) => s !== sound && p === `mix.${s}`));
      say(!other, `the program takes ${sound} for ${other?.slice(4)}`);
      if (design.id === "analogue") say(way.includes(INPUTS.find((x) => x.name === sound)!.at), `${sound} doesn't come in where the list of inputs says`);
      say(way.includes(OUTPUTS.find((x) => x.name === to)!.at), `${to} doesn't leave where the list of outputs says`);
      say(way.includes(`mix.${to}`) || !way.some((p) => p.startsWith("mix.")), `${name} carries the mix of ${to.startsWith("room") ? "the headphones" : "the room"}`);
    }
    say(all.length === 1, `${name} arrives by ${all.length} ways`);
  }

  // Clocks. Turning numbers into a voltage frees a sound from its clock. Numbers from another clock must be corrected.
  const clockOf = new Map(design.boxes.filter((b) => b.clock).map((b) => [b.id, b.clock!]));
  const out = clockOf.get("card");
  for (const [name, all] of ways) for (const way of all) {
    const start = clockOf.get(boxOf(way[0]!));
    const kinds = way.slice(0, -1).map((from, i) => edges(design).find((e) => e.from === from && e.to === way[i + 1])!.kind);
    const beforeMix = kinds.slice(0, way.findIndex((p) => p.startsWith("mix.")));
    const free = beforeMix.includes("voltage") || way.some((p) => design.corrects.includes(base(p)));
    say(start === out || free, `${name} comes with the clock of ${start} and nobody corrects it`);
  }

  // The switches on the card.
  say(!design.settings.phantom, "+48 V must be off");
  say(design.settings.line, "the inputs must be on LINE");

  // One side can go away, with everything that belongs to it.
  const [a, b] = ["A", "B"].map((id) => design.boxes.find((x) => x.id === id)!);
  for (const need of a!.needs) say(!b!.needs.includes(need), `A and B both hang on ${need}`);
  for (const loss of losses(design)) {
    const other = loss.side === "A" ? "B" : loss.side === "B" ? "A" : "";
    if (!other) continue;
    const { still } = loss as { still: Record<string, boolean> };
    say(still[`${other} room`]! && still[`${other} phones`]!, `without ${loss.name}, ${other} is gone too`);
    say(!still[`${loss.side} room`], `without ${loss.name}, ${loss.side} still plays: the plan is wrong`);
  }
  return bad;
}

type Lists = { inputs: typeof INPUTS; outputs: typeof OUTPUTS; baskets: Basket[]; designs: Design[]; order: number[] };
const LISTS: Lists = { inputs: INPUTS, outputs: OUTPUTS, baskets: BASKETS, designs: DESIGNS, order: STEPS.flatMap((s) => s.cables) };

function rest({ inputs, outputs, baskets, designs, order }: Lists): string[] {
  const bad: string[] = [];
  for (const [i, x] of inputs.entries()) if (x.channel !== i + 1 || x.name !== SOUNDS[i]) bad.push(`input ${i + 1} is ${x.name}`);
  for (const [i, x] of outputs.entries()) if (x.channel !== i + 1 || x.name !== EARS[i]) bad.push(`output ${i + 1} is ${x.name}`);
  // The names in the two lists are the ones that stand on the card.
  const sockets = designs[0]!.boxes.flatMap((b) => b.sockets);
  for (const x of [...inputs, ...outputs]) {
    const says = sockets.find((s) => s.id === base(x.at))?.says;
    if (!says || !x.socket.startsWith(says)) bad.push(`${x.what} is on "${x.socket}" in the list, and on "${says}" in the plan`);
  }

  // The loudest player fits into the inputs on LINE, and would not on INST.
  for (const g of LEVELS.gives) if (g.dBu > LEVELS.line - 6) bad.push(`${g.what} is too loud for LINE`);

  // Every part exists, and each basket holds all that its way needs.
  for (const d of designs) for (const x of [...d.cables, ...d.boxes]) if (x.part && !part(x.part)) bad.push(`${d.id}: ${x.name} is an unknown part ${x.part}`);
  for (const b of baskets) {
    for (const id of Object.keys(b.parts)) if (!part(id)) bad.push(`the basket ${b.id} has an unknown part ${id}`);
    if (!Number.isFinite(total(b))) bad.push(`the basket ${b.id} has no sum`);
    const design = designs.find((d) => d.id === b.builds);
    for (const x of design ? [...design.cables, ...design.boxes] : []) {
      if (x.part && !b.parts[x.part] && !b.borrows?.includes(x.part)) bad.push(`the basket ${b.id} lacks ${x.part}, for ${x.name}`);
    }
    const plugs = design?.cables.filter((c) => c.part === "netCable").length ?? 0;
    if (plugs > (b.parts.netCable ?? 0)) bad.push(`the basket ${b.id} has too few network cables`);
  }
  for (const p of PARTS) if (!baskets.some((b) => b.parts[p.id])) bad.push(`${p.id} is in no basket`);

  // The order: each cable once, power first, the headphones before the speakers, the outputs before the players.
  if (order.join() !== designs[0]!.cables.map((c) => c.no).join()) bad.push(`the order of plugging is ${order.join(", ")}`);
  return bad;
}

// ---- mistakes on purpose: each one must be found ------------------------------------------------------------------------------

const copy = (d: Design): Design => structuredClone(d);
const cable = (d: Design, no: number) => d.cables.find((c) => c.no === no)!;
type Mistake = [name: string, design: number, make: (d: Design) => void, mustSay: RegExp];
const MISTAKES: Mistake[] = [
  ["left and right swapped at player A", 0, (d) => { const w = cable(d, 6).wires; [w[0]!.to, w[1]!.to] = [w[1]!.to, w[0]!.to]; }, /wrong sound: A\.L > room\.R/],
  ["both players on the same inputs", 0, (d) => cable(d, 7).wires.forEach((w, i) => { w.to = `card.in${i + 1}`; }), /same socket/],
  ["the room on the sockets of the headphones", 0, (d) => cable(d, 5).wires.forEach((w, i) => { w.from = `card.play${i + 3}`; }), /carries the mix of the headphones/],
  ["MONITOR on A", 0, (d) => { d.settings.monitor = "A"; d.inside = insides(d.settings, 4); }, /carries the mix of the room/],
  ["the room on MAIN OUT, with MIX in the middle", 0, (d) => {
    d.settings.mix = "between"; d.inside = insides(d.settings, 4);
    const c = cable(d, 5); c.from = "jack 6.3"; c.wires.forEach((w, i) => { w.from = `card.main${i + 1}`; });
  }, /goes around the mix/],
  ["MIX in the middle and MONITOR on A", 0, (d) => { d.settings.mix = "between"; d.settings.monitor = "A"; d.inside = insides(d.settings, 4); }, /goes around the mix/],
  ["a plug that doesn't fit", 0, (d) => { cable(d, 6).to = "RCA"; }, /doesn't fit/],
  ["a socket that doesn't exist", 0, (d) => { cable(d, 7).wires[0]!.to = "card.in5"; }, /doesn't exist/],
  ["no power for the card", 0, (d) => { d.cables.splice(1, 1); d.cables.forEach((c, i) => { c.no = i + 1; }); }, /card gets no cable from strip/],
  ["+48 V on", 0, (d) => { d.settings.phantom = true; }, /48 V/],
  ["INST in place of LINE", 0, (d) => { d.settings.line = false; }, /LINE/],
  ["source B gets its power through player A", 0, (d) => {
    d.boxes.find((b) => b.id === "B")!.needs = ["A"];
  }, /without Player A, B is gone too/],
  ["the speed of player B isn't corrected", 1, (d) => { d.corrects.pop(); }, /nobody corrects it/],
  ["player B plugged into player A", 1, (d) => { d.boxes.find((b) => b.id === "B")!.needs = ["A"]; }, /without Player A, B is gone too/],
  ["both players in one socket of the switch", 1, (d) => { cable(d, 7).wires[0]!.to = "switch.1"; }, /same socket/],
  ["player A in the inputs of B, and B in those of A", 0, (d) => {
    cable(d, 6).wires.forEach((w, i) => { w.to = `card.in${i + 3}`; });
    cable(d, 7).wires.forEach((w, i) => { w.to = `card.in${i + 1}`; });
  }, /takes A\.L for B\.L/],
  ["the program mixes up A and B", 1, (d) => {
    d.inside = d.inside.map(([from, to, kind]) => [from, from.startsWith("computer.correct.") ? to.replace(/^mix\.(.)/, (_, x) => `mix.${x === "A" ? "B" : "A"}`) : to, kind]);
  }, /takes A\.L for B\.L/],
  ["a small plug on the headphones", 0, (d) => { cable(d, 4).from = "jack 3.5"; }, /doesn't fit card\.phones/],
  ["one charger for both players", 0, (d) => { for (const b of d.boxes) if (b.side === "A" || b.side === "B") b.needs = ["charger"]; }, /both hang on charger/],
  ["MIX in the middle, with the room on the right sockets", 0, (d) => { d.settings.mix = "between"; d.inside = insides(d.settings, 4); }, /MIX must be on PB/],
];
const WRONG_LISTS: [name: string, make: (l: Lists) => void, mustSay: RegExp][] = [
  ["the list of outputs names MAIN OUT", (l) => { l.outputs[0]!.socket = "MAIN OUT, L"; }, /Room, left is on "MAIN OUT, L"/],
  ["two inputs change places in the list", (l) => { [l.inputs[0], l.inputs[1]] = [l.inputs[1]!, l.inputs[0]!]; }, /input 1 is A\.R/],
  ["the first try without the card", (l) => { delete l.baskets[0]!.parts.card; }, /basket try lacks card/],
  ["the first try without a cable", (l) => { delete l.baskets[0]!.parts.cableB; }, /basket try lacks cableB/],
  ["one network cable too few", (l) => { l.baskets.find((b) => b.id === "network")!.parts.netCable = 2; }, /too few network cables/],
  ["a cable of way 2 that no shop has", (l) => { cable(l.designs[1]!, 6).part = "string"; }, /unknown part string/],
  ["the speakers before the headphones", (l) => { l.order = [1, 2, 3, 5, 4, 6, 7]; }, /order of plugging/],
];

function itself(): string[] {
  return MISTAKES.flatMap(([name, n, make, mustSay]) => {
    const d = copy(DESIGNS[n]!);
    make(d);
    const said = faults(d);
    return missed(name, said, mustSay);
  }).concat(WRONG_LISTS.flatMap(([name, make, mustSay]) => {
    const l = structuredClone(LISTS);
    make(l);
    return missed(name, rest(l), mustSay);
  }));
}
const missed = (name: string, said: string[], mustSay: RegExp) =>
  said.some((s) => mustSay.test(s)) ? [] : [`the check doesn't notice: ${name}. It said: ${said.join("; ") || "nothing"}`];

// ---- files ----------------------------------------------------------------------------------------------------------------------

const here = import.meta.dir;
const readme = `${here}/README.md`;
/** The lists stand in README.md between `<!-- name -->` and `<!-- /name -->`. */
function filled(text: string): string {
  for (const [name, body] of Object.entries(lists(losses))) {
    const spot = new RegExp(`(<!-- ${name} -->\n)[\\s\\S]*?(<!-- /${name} -->)`);
    if (!spot.test(text)) throw new Error(`README.md has no place for the list "${name}"`);
    text = text.replace(spot, (_, open, close) => `${open}${body}\n${close}`);
  }
  return text;
}
const channels = `${JSON.stringify({
  says: "PROPOSED. Nothing is bought or tried. Channels count from 1.",
  rate: 48000,
  inputs: INPUTS.map(({ channel, name, what }) => ({ channel, name, what })),
  outputs: OUTPUTS.map(({ channel, name, what }) => ({ channel, name, what })),
  sources: {
    analogue: { A: { device: "card", first: 1 }, B: { device: "card", first: 3 }, clocks: "one: the card counts for A, B, the room and the headphones" },
    network: { A: { device: "stream A", first: 1 }, B: { device: "stream B", first: 1 }, clocks: "three: A, B and the card. Each source is corrected to the card" },
  },
}, null, 2)}\n`;

if (import.meta.main) {
  const text = await Bun.file(readme).text();
  const files: [string, string][] = [[readme, filled(text)], [`${here}/connections.svg`, drawing()], [`${here}/channels.json`, channels]];
  const bad = [...DESIGNS.flatMap(faults), ...rest(LISTS), ...itself()];
  if (process.argv.includes("--write")) for (const [path, body] of files) await Bun.write(path, body);
  for (const [path, body] of files) {
    const now = await Bun.file(path).text().catch(() => "");
    if (now !== body) bad.push(`${path.slice(here.length + 1)} is old. Run it with --write`);
  }
  for (const line of bad) console.error(line);
  if (bad.length) process.exit(1);
  const ways = DESIGNS.reduce((n, d) => n + heard(d).size, 0);
  const pulled = DESIGNS.reduce((n, d) => n + losses(d).length, 0);
  console.log(`Fine: ${ways} ways of sound followed, ${pulled} cables and boxes taken away, ${MISTAKES.length + WRONG_LISTS.length} mistakes on purpose found.`);
}
