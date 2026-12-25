// Follows every sound and every clock through the plan, and pulls out each cable and each box in turn.
//   bun hardware/mixer/check.ts          checks the plan, the lists in README.md, the drawing, and itself
//   bun hardware/mixer/check.ts --write  writes the lists, the drawing and channels.json again
// It calculates. It says nothing about hum, clicks, how loud something is for an ear, or a real sound card.
import { ALLOWED, type Check, CHECKS, fails, MISSING, read, READ_BY, READS, right, type Wire, WRONGS } from "./bench.ts";
import { drawing } from "./draw.ts";
import { lists } from "./lists.ts";
import { BASKETS, type Basket, type Cable, type Design, DESIGNS, INPUTS, insides, LEVELS, OUTPUTS, PARTS, part, total } from "./plan.ts";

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

type Lists = { inputs: typeof INPUTS; outputs: typeof OUTPUTS; baskets: Basket[]; designs: Design[] };
const LISTS: Lists = { inputs: INPUTS, outputs: OUTPUTS, baskets: BASKETS, designs: DESIGNS };

function rest({ inputs, outputs, baskets, designs }: Lists): string[] {
  const bad: string[] = [];
  for (const [i, x] of inputs.entries()) if (x.channel !== i + 1 || x.name !== SOUNDS[i]) bad.push(`input ${i + 1} is ${x.name}`);
  for (const [i, x] of outputs.entries()) if (x.channel !== i + 1 || x.name !== EARS[i]) bad.push(`output ${i + 1} is ${x.name}`);
  // The names in the two lists are the ones that stand on the card.
  const sockets = designs[0]!.boxes.flatMap((b) => b.sockets);
  for (const x of [...inputs, ...outputs]) {
    const says = sockets.find((s) => s.id === base(x.at))?.says;
    if (!says || !x.socket.startsWith(says)) bad.push(`${x.what} is on "${x.socket}" in the list, and on "${says}" in the plan`);
  }

  // The loudest player stays below the most that the maker allows on LINE.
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
  return bad;
}

// ---- the checks before anybody listens ----------------------------------------------------------------------------------------

/** Words from the listening steps that were taken back on 25 December 2026. They set the volume by ear, with a quiet tone. */
const TAKEN_BACK = [/until you hear/i, /near your ears/i, /headphones in your hand/i, /go on when/i, /turn (them|phones|the speakers) up/i, /order of plugging/i, /the only guard/i, /\b(is|are) safe\b/i, /\bsafe (for|level|volume|place)/i];
export const takenBack = (text: string) => TAKEN_BACK.filter((words) => words.test(text)).map((words) => `it says ${words} again. Those steps could end very loud in an ear`);

/** A fingerprint of README.md. When a word changes, somebody who didn't write it has to read it again. */
export const fingerprint = (readme: string) => new Bun.CryptoHasher("sha256").update(readme).digest("hex").slice(0, 16);
export const unread = (readme: string) => (fingerprint(readme) === READ_BY.words ? [] : [
  "README.md has changed since somebody who didn't write it read it. They must read it again, all of it. READ_BY in bench.ts says how that is written down",
]);

function bench(checks: Check[], readme: string): string[] {
  const bad = takenBack(readme);
  const needs = new Set(MISSING.map((m) => m.id));
  for (const c of checks) {
    for (const name of c.reads) if (!READS[name]) bad.push(`check "${c.title}" reads ${name}, which the program doesn't have`);
    for (const id of c.needs) if (!needs.has(id)) bad.push(`check "${c.title}" needs ${id}, which isn't on the list`);
    for (const word of ["passes", "not", "doing"] as const) if (!c[word]) bad.push(`check "${c.title}" has no "${word}"`);
    // Nothing that sounds: only what stands in the list of plugs, and the model follows the same wires as the words.
    for (const p of c.plugged) if (!ALLOWED[p]) bad.push(`check "${c.title}" has something plugged in that isn't on the list: ${p}`);
    const wires = new Set(c.plugged.flatMap((p) => ALLOWED[p]?.wires ?? []).map(String));
    for (const w of c.looks.flatMap((l) => l.wires)) if (!wires.has(String(w))) bad.push(`check "${c.title}" measures ${w.join(" to input ")}, and its words don't plug it in`);
    if (c.plugged.some((p) => p === "player A" || p === "source B") && !c.plugged.includes("empty")) bad.push(`check "${c.title}" has a source, and doesn't say that the outputs are empty`);
    // Silence is also what a dead card gives. So each check that reads something also reads the card.
    if (c.reads.length && !["card", "losses", "blocks", "short", "full"].every((x) => c.reads.includes(x))) bad.push(`check "${c.title}" doesn't look whether the card runs`);
    for (const why of fails(c)) bad.push(`check "${c.title}" fails with everything right: ${why}`);
  }
  if (!/There is no listening test/.test(readme)) bad.push("README.md doesn't say that there is no listening test");
  for (const [name, p] of Object.entries(ALLOWED)) if (/cables? (\d, )*[45]|speakers|headphones|ears/i.test(p.says)) bad.push(`the plug "${name}" can sound`);
  if (checks.map((c) => c.id).join() !== "eyes,card,room,mix,phones,leak,player A,player B,lost player,lost card") bad.push("a check is gone, or stands in another place");

  // Silence proves nothing alone. An input that must be silent also moves in the same check, or the cable to it may be out.
  for (const c of checks) {
    const moved = new Set(c.looks.flatMap((l) => l.moves));
    for (const l of c.looks) for (const [from, input] of l.wires) if (!moved.has(input)) bad.push(`check "${c.title}" trusts the silence of input ${input}, and nothing shows that ${from} is connected`);
  }

  // Each mistake is found by the checks that WRONGS names, and by no other.
  for (const w of WRONGS) {
    const by = checks.filter((c) => c.looks.length && fails(c, w).length).map((c) => c.id);
    const said = w.found === "eyes" ? [] : w.found;
    if (by.join() !== said.join()) bad.push(`"${w.name}" is found by ${by.join(", ") || "nothing"}, and the list says ${said.join(", ") || "nothing"}`);
  }

  // When a check moves a switch, a later one proves that it stands right again.
  const byId = (id: string) => checks.find((c) => c.id === id);
  const order = checks.flatMap((c) => [c, ...(c.again ?? []).flatMap((id) => byId(id) ?? [])])
    .flatMap((c) => c.looks.map((look): Check => ({ ...c, set: { ...c.set, ...look.set }, looks: [look], known: false, ratio: false })));
  for (const [key, name] of [["monitor", "`MONITOR` on A"], ["mix", "`MIX` clearly away from its end"]] as const) {
    const last = order.findLastIndex((c) => c.set?.[key] !== undefined && c.set[key] !== right()[key]);
    const wrong = WRONGS.find((w) => w.name === name)!;
    if (!order.slice(last + 1).some((c) => fails(c, wrong).length)) bad.push(`nothing proves afterwards that ${key} stands right again`);
  }
  return bad;
}

/** The old steps, asked of the same model. They passed with these mistakes, and that is why they are gone. */
function oldSteps(): string[] {
  const bad: string[] = [];
  const say = (ok: boolean, text: string) => { if (!ok) bad.push(`the model is too kind: ${text}`); };
  const plugs: Wire[] = [["A.L", 1], ["A.R", 2]], swapped: Wire[] = [["A.R", 1], ["A.L", 2]];
  const both = { "A.L": 0, "A.R": 0 };
  say(read(right(), plugs, both).dB.join() === read(right(), swapped, both).dB.join(), "a tone on both sides must not find left and right changed over");
  const cut = read({ ...right(), gain: [30, 30, 0, 0] }, plugs, both);
  say(cut.dB[0] === cut.dB[1] && cut.full[0]!, "the same number on both sides must also come from two cut waves");
  const dead = read({ ...right(), runs: "dead" }, plugs, {});
  say(dead.dB.every((x) => x === -Infinity) && !dead.running, "a dead card must look silent");
  const weak = read({ ...right(), monitor: "A", mix: "between" }, [["out3", 1], ["phones.L", 3]], { out3: -20 });
  say(weak.dB[2] < -60 && weak.dB[2] > -70, "a wrong MIX must be too weak for a limit of -60 dB");
  const quiet = read(right(), plugs, {}), away = read({ ...right(), runs: "back" }, plugs, {});
  say(quiet.dB.join() === away.dB.join() && away.lost, "a card that was away must look the same, apart from the count");
  const between = read({ ...right(), mix: "between" }, plugs, both);
  say(between.dB.join() === read(right(), plugs, both).dB.join(), "with MONITOR on B, silence must not find a wrong MIX");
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
];
const change = (id: string, make: (c: Check) => void) => { const all = structuredClone(CHECKS); make(all.find((c) => c.id === id)!); return all; };
const WRONG_CHECKS: [name: string, checks: Check[], mustSay: RegExp][] = [
  ["headphones in a check", change("phones", (c) => { c.plugged.push("your headphones" as never); }), /isn't on the list: your headphones/],
  ["a source, and full outputs", change("lost card", (c) => { c.plugged = c.plugged.filter((p) => p !== "empty"); }), /doesn't say that the outputs are empty/],
  ["words that plug in something else than the model", change("leak", (c) => { c.plugged = ["power", "B to 1, 2", "phones to 3, 4"]; }), /its words don't plug it in/],
  ["the last check left out", CHECKS.slice(0, -1), /a check is gone/],
  ["a check that trusts silence", change("leak", (c) => { c.reads = ["levels"]; }), /doesn't look whether the card runs/],
  ["silence without a proof that the cable is in", change("mix", (c) => { c.looks = c.looks.slice(3); }), /trusts the silence of input 3/],
  ["a value that the program doesn't have", change("room", (c) => { c.reads.push("phones_volume"); }), /phones_volume/],
  ["a note on both sides at once", change("player A", (c) => { for (const l of c.looks) { const loud = Math.max(...Object.values(l.sounds)); l.sounds = { "A.L": loud, "A.R": loud }; l.moves = [1, 2]; } }), /Left and right changed over at player A" is found by nothing/],
  ["a source that must be silent on its other side", change("player A", (c) => { c.apart = false; }), /fails with everything right: input 2 moves/],
  ["no quieter note", change("player A", (c) => { c.ratio = false; }), /cut before the numbers are full/],
  ["MONITOR never put back", CHECKS.map((c) => ({ ...c, again: undefined })).toSorted((a, b) => Number(a.id === "mix") - Number(b.id === "mix")), /monitor stands right again/],
  ["MIX never looked at again", CHECKS.map((c) => ({ ...c, again: undefined })), /mix stands right again/],
];
/** Dangerous words that no list of words finds. Only the fingerprint does. */
const NEW_WORDS = ["Put your headphones into PHONES and put them on.", "`+48 V` on, `INST` four times.", "A quarter turn of PHONES is good for the ears."];
const OLD_WORDS = ["Turn PHONES up until you hear it well", "Hold them near your ears, not on them.", "Go on when: 1 and 2 are silent", "## The order of plugging"];

function itself(text: string): string[] {
  return MISTAKES.flatMap(([name, n, make, mustSay]) => {
    const d = copy(DESIGNS[n]!);
    make(d);
    const said = faults(d);
    return missed(name, said, mustSay);
  }).concat(WRONG_LISTS.flatMap(([name, make, mustSay]) => {
    const l = structuredClone(LISTS);
    make(l);
    return missed(name, rest(l), mustSay);
  }), WRONG_CHECKS.flatMap(([name, checks, mustSay]) => missed(name, bench(checks, ""), mustSay)),
  NEW_WORDS.flatMap((words) => missed(`new words that nobody has read: "${words}"`, unread(`${text}${words}\n`), /must read it again/)),
  OLD_WORDS.flatMap((words) => missed(`the old step "${words}"`, takenBack(words), /again/)));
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
  if (process.argv.includes("--fingerprint")) { console.log(fingerprint(filled(text))); process.exit(0); }
  const files: [string, string][] = [[readme, filled(text)], [`${here}/connections.svg`, drawing()], [`${here}/channels.json`, channels]];
  const bad = [...DESIGNS.flatMap(faults), ...rest(LISTS), ...bench(CHECKS, filled(text)), ...unread(filled(text)), ...oldSteps(), ...itself(filled(text))];
  if (process.argv.includes("--write")) for (const [path, body] of files) await Bun.write(path, body);
  for (const [path, body] of files) {
    const now = await Bun.file(path).text().catch(() => "");
    if (now !== body) bad.push(`${path.slice(here.length + 1)} is old. Run it with --write`);
  }
  for (const line of bad) console.error(line);
  if (bad.length) process.exit(1);
  const ways = DESIGNS.reduce((n, d) => n + heard(d).size, 0);
  const pulled = DESIGNS.reduce((n, d) => n + losses(d).length, 0);
  console.log(`Fine: ${ways} ways of sound followed, ${pulled} cables and boxes taken away, ${MISTAKES.length + WRONG_LISTS.length + WRONG_CHECKS.length + NEW_WORDS.length + OLD_WORDS.length} mistakes on purpose found. ${CHECKS.length} checks before anybody listens, asked about ${WRONGS.length} mistakes.`);
}
