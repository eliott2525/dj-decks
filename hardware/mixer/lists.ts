// The tables of README.md, made from the plan.
import { ALLOWED, BEFORE_LISTENING, CHECKS, fails, MISSING, type Need, READS, STOPS, WRONGS } from "./bench.ts";
import { analogue, BASKETS, type Cable, type Design, INPUTS, network, OUTPUTS, PARTS, part, total } from "./plan.ts";

const row = (...cells: (string | number)[]) => `| ${cells.join(" | ")} |`;
const table = (head: string[], rows: (string | number)[][]) => ["", row(...head), row(...head.map(() => "---")), ...rows.map((r) => row(...r)), ""].join("\n");
const euros = (n: number) => `€${n.toFixed(2)}`;
const boxName = (design: Design, socket: string) => {
  const box = design.boxes.find((b) => b.id === socket.split(/[.#]/)[0]);
  return box?.name.replace(/ \(.*/, "").replace(/:.*/, "") ?? socket;
};
const socketName = (design: Design, socket: string) =>
  design.boxes.flatMap((b) => b.sockets).find((s) => s.id === socket.split("#")[0])?.says;
const plugs: Record<string, string> = { RCA: "RCA", "jack 6.3": "jack 6.3 mm", "jack 3.5": "small jack 3.5 mm", DC: "round power plug", mains: "wall plug", RJ45: "network plug", "own cable": "their own cable" };

function end(design: Design, cable: Cable, which: "from" | "to") {
  const wires = cable.kind === "numbers" ? cable.wires.slice(0, 1) : cable.wires;
  const sockets = [...new Set(wires.map((w) => socketName(design, w[which])).filter(Boolean))].join(" and ");
  const name = boxName(design, wires[0]![which]);
  const plug = plugs[cable[which]] ?? cable[which];
  const two = new Set(wires.map((w) => w[which].split("#")[0])).size > 1;
  return `${name}${sockets ? `: ${sockets}` : ""} (${two ? "2 x " : ""}${plug})`;
}
const cables = (design: Design) => table(["No.", "Cable", "From", "To", "Carries"], design.cables.map((c) => [
  c.no, c.name, end(design, c, "from"), end(design, c, "to"),
  { voltage: "sound, as a voltage", numbers: "sound, as numbers", power: "power" }[c.kind],
]));

const needs = (list: Need[]) => table(["", "What", "On 25 December"], list.map((n, i) => [i + 1, n.what, n.now]));
const checks = () => ["", ...CHECKS.flatMap((c, i) => [
  `**${i + 1}. ${c.title}**`, "",
  `- *Plugged in:* ${c.plugged.map((p) => ALLOWED[p].says).join(" ")}`, `- *Do:* ${c.doing}`, `- *Passes only when:* ${c.passes}`, `- *It can't tell:* ${c.not}`, ...(c.expected ? [`- *No reason to stop here:* ${c.expected}`] : []), "",
])].join("\n");
/** Which check finds which mistake, asked of the model. */
const finds = () => table(["Mistake", "Found by check"], WRONGS.map((w) => {
  const by = CHECKS.flatMap((c, i) => (c.looks.length && fails(c, w).length ? [i + 1] : []));
  return [w.name, by.length ? by.join(", ") : "**none.** Only by looking"];
}));

type Loss = { id: string; name: string; side: string; doubt: boolean; still: Record<string, boolean> };
const heard = (still: Record<string, boolean>, to: string) => ["A", "B"].filter((s) => still[`${s} ${to}`]).join(" and ") || "nothing";

export function lists(losses: (design: Design) => Loss[]): Record<string, string> {
  const lost = (design: Design) => table(["Taken away", "The room still gets", "The headphones can still get"],
    losses(design).map((l) => l.doubt ? [l.name, "not known", "not known"] : [l.name, heard(l.still, "room"), heard(l.still, "phones")]));
  return {
    inputs: table(["In", "What", "Socket on the card"], INPUTS.map((i) => [i.channel, i.what, i.socket])),
    outputs: table(["Out", "What", "Socket on the card"], OUTPUTS.map((o) => [o.channel, o.what, o.socket])),
    "cables of way 1": cables(analogue),
    "cables of way 2": cables(network),
    "losses of way 1": lost(analogue),
    "losses of way 2": lost(network),
    missing: needs(MISSING),
    stops: ["", ...STOPS.map((s) => `- ${s}`), ""].join("\n"),
    checks: checks(),
    finds: finds(),
    "before listening": needs(BEFORE_LISTENING),
    reads: table(["Value", "Part of", "What it says"], Object.entries(READS).map(([name, r]) => [`\`${name}\``, `\`${r.at}\``, r.says])),
    parts: table(["Part", "Price", "Shop", "On 24 December"], PARTS.map((p) => [p.maker ? `[${p.name}](${p.maker})` : p.name, euros(p.euros), `[${p.shop}](${p.url})`, p.stock])),
    baskets: table(["Basket", "Sum", "What is in it", "Not in the sum"], BASKETS.map((b) => [
      b.name, `**${euros(total(b))}**`,
      Object.entries(b.parts).map(([id, n]) => `${n > 1 ? `${n} x ` : ""}${part(id)!.name.split(",")[0]}`).join(", "), b.missing ?? "",
    ])),
  };
}
