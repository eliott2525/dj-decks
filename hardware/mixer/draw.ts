// The drawing of the sockets and the numbered cables of way 1. The panels follow the maker's own pictures of the UMC404HD:
// https://www.behringer.com/en/products/0805-AAT. Simplified, and not to scale.
import { analogue } from "./plan.ts";

const STYLE = `
text { font: 600 18.5px ui-sans-serif, system-ui, sans-serif; fill: #201a3d; }
.box, .plain { fill: #f6f5fa; stroke: #201a3d; stroke-width: 2.5; } .plain { fill: #fff; stroke-width: 2; }
.panel { fill: #201a3d; } .on { fill: #fff; } .metal { fill: #d9d6e6; } .hole { fill: #201a3d; }
.c { fill: none; stroke: #201a3d; stroke-width: 6; stroke-linecap: round; stroke-linejoin: round; }
.sa { stroke: #6a4cff; } .sb { stroke: #ff5a36; } .thin { stroke-width: 4; } .halo { stroke: #fff; stroke-width: 11; }
.tag { fill: #201a3d; stroke: #fff; stroke-width: 2; } .tag + text { fill: #fff; }
.no { fill: none; stroke: #ff5a36; stroke-width: 4; stroke-linecap: round; } .m { text-anchor: middle; } .e { text-anchor: end; }`;

const text = (x: number, y: number, s: string, c = "") => `<text x="${x}" y="${y}"${c ? ` class="${c}"` : ""}>${s}</text>`;
const jack = (x: number, y: number) => `<circle cx="${x}" cy="${y}" r="15" class="metal"/><circle cx="${x}" cy="${y}" r="8" class="hole"/>`;
const rca = (x: number, y: number, red: boolean) => `<circle cx="${x}" cy="${y}" r="13" class="metal"/><circle cx="${x}" cy="${y}" r="9" fill="${red ? "#d8262f" : "#fff"}"/><circle cx="${x}" cy="${y}" r="3.5" class="hole"/>`;
const xlr = (x: number, y: number) => `<circle cx="${x}" cy="${y}" r="22" class="metal"/><circle cx="${x}" cy="${y}" r="17" class="hole"/>` + [[-7, -4], [7, -4], [0, 7]].map(([a, b]) => `<circle cx="${x + a!}" cy="${y + b!}" r="2.6" class="metal"/>`).join("");

/** One numbered cable. It has a white edge, so that a crossing stays readable. */
const cable = (no: number, ways: [d: string, c: string][], at: [number, number]) => {
  if (!analogue.cables.some((c) => c.no === no)) throw new Error(`there is no cable ${no}`);
  return `<g data-cable="${no}">${ways.map(([d]) => `<path class="c halo" d="${d}"/>`).join("")}${ways.map(([d, c]) => `<path class="c ${c}" d="${d}"/>`).join("")}<circle class="tag" cx="${at[0]}" cy="${at[1]}" r="15"/><text x="${at[0]}" y="${at[1] + 6.5}" class="m on">${no}</text></g>`;
};

/** What stands still: boxes and sockets. */
function boxes() {
  let s = "";
  // player A, from behind, and the other source
  s += `<rect class="box" x="6" y="6" width="210" height="104" rx="10"/>` + text(20, 34, "Player A, back") + rca(62, 76, false) + rca(134, 76, true) + text(83, 83, "L") + text(155, 83, "R");
  s += `<rect class="box" x="262" y="6" width="104" height="104" rx="14"/>` + text(314, 40, "Phone,", "m") + text(314, 62, "later B", "m") + `<circle cx="314" cy="92" r="8" class="metal"/><circle cx="314" cy="92" r="4" class="hole"/>`;
  s += `<path d="M440 96V72A46 46 0 0 1 532 72V96" class="c"/><rect class="plain" x="428" y="74" width="24" height="44" rx="8"/><rect class="plain" x="520" y="74" width="24" height="44" rx="8"/>`;
  // the front of the card
  s += `<rect class="panel" x="6" y="232" width="548" height="134" rx="10"/>`;
  [44, 104, 164, 224].forEach((x, i) => { s += `<circle cx="${x}" cy="284" r="26" class="metal"/><circle cx="${x}" cy="284" r="21" class="hole"/>` + jack(x, 284) + text(x, 340, `${i + 1}`, "m on"); });
  s += text(270, 262, "Sound card, front", "on");
  s += `<circle cx="300" cy="298" r="16" class="metal"/><path d="M300 298l11 9" stroke="#201a3d" stroke-width="4" stroke-linecap="round"/>` + text(300, 340, "MIX", "m on");
  s += `<rect x="374" y="284" width="34" height="28" rx="4" class="metal"/><path d="M382 298h18" stroke="#201a3d" stroke-width="4" stroke-linecap="round"/>` + text(391, 340, "MONITOR", "m on");
  s += jack(498, 298) + text(498, 340, "PHONES", "m on");
  // the back of the card
  s += `<rect class="panel" x="6" y="452" width="548" height="150" rx="10"/>` + text(362, 482, "Sound card, back", "on");
  s += `<rect x="26" y="508" width="28" height="28" rx="3" class="metal"/><circle cx="40" cy="522" r="8" class="hole"/>` + text(40, 494, "DC", "m on");
  s += `<rect x="83" y="508" width="30" height="28" rx="3" class="metal"/><rect x="90" y="514" width="16" height="16" rx="2" class="hole"/>` + text(98, 494, "USB", "m on");
  s += `<rect x="150" y="514" width="36" height="16" rx="3" class="metal"/><rect x="150" y="514" width="18" height="16" rx="3" class="hole" stroke="#d9d6e6" stroke-width="2"/>` + text(168, 494, "+48 V", "m on") + text(168, 556, "off", "m on");
  s += rca(244, 510, false) + rca(244, 546, true) + text(244, 584, "B", "m on") + rca(308, 510, false) + rca(308, 546, true) + text(308, 584, "A", "m on");
  s += xlr(412, 528) + xlr(482, 528) + text(447, 584, "MAIN OUT", "m on") + `<path class="no" d="M390 506L504 550M504 506L390 550"/>`;
  // the computer, the speakers and the power
  s += `<rect class="box" x="66" y="694" width="196" height="118" rx="10"/><rect x="84" y="684" width="30" height="24" rx="3" class="metal"/>` + text(164, 744, "The computer", "m") + text(164, 768, "Raspberry Pi 5", "m") + `<rect x="210" y="800" width="34" height="16" rx="8" class="metal"/>`;
  for (const [x, side] of [[340, "L"], [456, "R"]] as const) s += `<rect class="box" x="${x}" y="694" width="84" height="118" rx="8"/><circle class="plain" cx="${x + 42}" cy="722" r="11"/><circle class="plain" cx="${x + 42}" cy="768" r="26"/>` + text(x + 42, 775, side, "m");
  s += text(440, 840, "The room", "m");
  s += `<rect class="box" x="6" y="870" width="256" height="50" rx="8"/>` + [36, 227].map((x) => `<circle class="plain" cx="${x}" cy="895" r="13"/><circle cx="${x - 5}" cy="895" r="2.4" class="hole"/><circle cx="${x + 5}" cy="895" r="2.4" class="hole"/>`).join("") + text(132, 902, "Power strip", "m");
  return s;
}

function cables() {
  return cable(1, [["M227 895V816", "thin"]], [227, 846])
    + cable(2, [["M36 895V640C36 600 40 580 40 522", "thin"]], [36, 660])
    + cable(3, [["M98 522V696", "thin"]], [98, 640])
    + cable(4, [["M498 298V190C498 150 440 160 440 118", ""], ["M498 298V190C498 150 532 160 532 118", ""]], [498, 206])
    + cable(5, [["M308 510H352V640C352 672 368 660 368 694", ""], ["M308 546H334V654C334 680 484 640 484 694", ""]], [343, 624])
    + cable(6, [["M62 76V170C62 220 44 220 44 284", "sa"], ["M134 76V160C134 220 104 210 104 284", "sa"]], [88, 176])
    + cable(7, [["M314 92V140C314 210 164 180 164 284", "sb"], ["M314 92V150C314 220 224 200 224 284", "sb"]], [290, 172]);
}

export const LABEL = "The sockets of player A, of a phone, of the front and the back of the sound card, of the computer and of the speakers, with seven numbered cables between them";
/** `inner` is the drawing without its own colours, for a page that has them. */
export const inner = () => `${boxes()}${cables()}`;
export const drawing = () => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 560 976" role="img" aria-label="${LABEL}. For planning only: no order of plugging and no listening test"><style>${STYLE}</style><rect width="560" height="976" fill="#fff"/>${inner()}${text(280, 958, "For planning only. Not a listening test.", "m")}</svg>\n`;
export { STYLE };
