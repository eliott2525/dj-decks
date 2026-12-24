// The first mixer on a table: every box, socket, cable, price and step. Nothing is bought.
// The lists in README.md, the drawing and the check all come from this file.

export type Plug = "RCA" | "jack 6.3" | "jack 3.5" | "USB-A" | "USB-B" | "USB-C" | "RJ45" | "DC" | "mains" | "own cable";
export type Kind = "voltage" | "numbers" | "power";

/** A socket and the plugs that fit into it. */
export type Socket = { id: string; takes: Plug[]; says?: string };

/** `clock` is the name of the clock that this box counts with. `needs` are the boxes that give it power. `part` is what to buy. */
export type Box = { id: string; name: string; sockets: Socket[]; needs: string[]; clock?: string; side: "A" | "B" | "mixer" | "out"; part?: string };

/** One cable. Each wire goes from a socket to a socket, and carries the named sides. A cable has a plug at both ends. */
export type Cable = {
  no: number;
  name: string;
  kind: Kind;
  from: Plug;
  to: Plug;
  wires: { from: string; to: string; carries: string[] }[];
  part?: string;
  side: "A" | "B" | "mixer";
  /** Nobody knows for sure what stops without this cable. */
  doubt?: boolean;
};

/** What happens inside a box: `[from, to, kind]`. A `via` is a point that the check asks for by name. */
export type Inside = [from: string, to: string, kind: Kind];

export type Settings = { mix: "playback" | "between"; monitor: "A" | "B"; phantom: boolean; line: boolean };

export type Design = {
  id: "analogue" | "network";
  name: string;
  boxes: Box[];
  cables: Cable[];
  inside: Inside[];
  /** Points where the program corrects the speed of a source that has another clock. */
  corrects: string[];
  settings: Settings;
};

const SIDES = ["L", "R"] as const;

// ---- the numbers of the mixer ------------------------------------------------------------------------------------------

/** `at` is the place in the plan. The check compares it with the way of the sound. */
export const INPUTS = [
  { channel: 1, what: "Player A, left", name: "A.L", at: "card.in1", socket: "INPUT 1" },
  { channel: 2, what: "Player A, right", name: "A.R", at: "card.in2", socket: "INPUT 2" },
  { channel: 3, what: "Player B, left", name: "B.L", at: "card.in3", socket: "INPUT 3" },
  { channel: 4, what: "Player B, right", name: "B.R", at: "card.in4", socket: "INPUT 4" },
];
export const OUTPUTS = [
  { channel: 1, what: "Room, left", name: "room.L", at: "card.play1", socket: "PLAYBACK OUTPUTS A, 1/L (white)" },
  { channel: 2, what: "Room, right", name: "room.R", at: "card.play2", socket: "PLAYBACK OUTPUTS A, 2/R (red)" },
  { channel: 3, what: "Headphones, left", name: "phones.L", at: "card.phones#L", socket: "PHONES, left ear, with MONITOR on B" },
  { channel: 4, what: "Headphones, right", name: "phones.R", at: "card.phones#R", socket: "PHONES, right ear, with MONITOR on B" },
];

// ---- the boxes ---------------------------------------------------------------------------------------------------------

const strip: Box = {
  id: "strip", name: "One power strip", side: "mixer", needs: [],
  sockets: [1, 2, 3, 4].map((n) => ({ id: `strip.${n}`, takes: ["mains"] as Plug[] })),
};
const computer: Box = {
  id: "computer", name: "Computer of the mixer (Raspberry Pi 5)", side: "mixer", needs: ["strip"], part: "pi",
  sockets: [
    { id: "computer.power", takes: ["USB-C"], says: "USB-C, for power only" },
    { id: "computer.usb", takes: ["USB-A"], says: "USB 2, lower" },
    { id: "computer.controls", takes: ["USB-A"], says: "USB 2, upper. Kept for the knobs and sliders" },
    { id: "computer.net", takes: ["RJ45"], says: "network" },
  ],
};
const speakers: Box = {
  id: "speakers", name: "Speakers with their own power", side: "out", needs: [],
  sockets: SIDES.map((s) => ({ id: `speakers.${s}`, takes: ["RCA"] as Plug[], says: "check what your speakers have" })),
};
const headphones: Box = { id: "headphones", name: "Your headphones", side: "out", needs: [], sockets: [{ id: "headphones", takes: ["own cable"] }] };

/** The two sound cards of Behringer's U-Phoria row that send outputs 3 and 4 to the headphones. */
const card = (inputs: 2 | 4): Box => ({
  id: "card", name: inputs === 4 ? "Sound card (Behringer UMC404HD)" : "Sound card (Behringer UMC204HD)", side: "mixer",
  needs: inputs === 4 ? ["strip", "computer"] : ["computer"], clock: "the sound card", part: inputs === 4 ? "card" : "card2",
  sockets: [
    ...Array.from({ length: inputs }, (_, i) => ({ id: `card.in${i + 1}`, takes: ["jack 6.3"] as Plug[], says: `INPUT ${i + 1}` })),
    { id: "card.phones", takes: ["jack 6.3"], says: "PHONES" },
    { id: "card.play1", takes: ["RCA"], says: "PLAYBACK OUTPUTS A, 1/L" },
    { id: "card.play2", takes: ["RCA"], says: "PLAYBACK OUTPUTS A, 2/R" },
    { id: "card.play3", takes: ["RCA"], says: "PLAYBACK OUTPUTS B, 3/L" },
    { id: "card.play4", takes: ["RCA"], says: "PLAYBACK OUTPUTS B, 4/R" },
    { id: "card.main1", takes: ["jack 6.3"], says: "MAIN OUT, L" },
    { id: "card.main2", takes: ["jack 6.3"], says: "MAIN OUT, R" },
    { id: "card.usb", takes: ["USB-B"], says: "USB" },
    ...(inputs === 4 ? [{ id: "card.dc", takes: ["DC"] as Plug[], says: "DC IN" }] : []),
  ],
});

/** Everything that sound does inside the card and the computer. The settings decide where the raw inputs also go. */
export function insides(settings: Settings, inputs: 0 | 4): Inside[] {
  const all: Inside[] = [];
  for (let i = 1; i <= inputs; i++) {
    all.push([`card.in${i}`, `card.usb#in${i}`, "numbers"], [`computer.usb#in${i}`, `mix.${INPUTS[i - 1]!.name}`, "numbers"]);
    // The guide: "MIX knob adjusts the level of input signal to playback 1-2 signal at the MAIN OUT and at the phones
    // output (if MONITOR A is selected)".
    if (settings.mix === "between") {
      all.push([`card.in${i}`, `card.main${i % 2 ? 1 : 2}`, "voltage"]);
      if (settings.monitor === "A") all.push([`card.in${i}`, `card.phones#${i % 2 ? "L" : "R"}`, "voltage"]);
    }
  }
  for (const source of ["A", "B"]) for (const side of SIDES) for (const to of ["room", "phones"]) {
    all.push([`mix.${source}.${side}`, `mix.${to}.${side}`, "numbers"]);
  }
  for (const out of OUTPUTS) {
    all.push([`mix.${out.name}`, `computer.usb#out${out.channel}`, "numbers"]);
    all.push([`card.usb#out${out.channel}`, `card.play${out.channel}`, "voltage"]);
    if (out.channel < 3) all.push([`card.usb#out${out.channel}`, `card.main${out.channel}`, "voltage"]);
    if (settings.monitor === (out.channel < 3 ? "A" : "B")) {
      all.push([`card.usb#out${out.channel}`, `card.phones#${out.channel % 2 ? "L" : "R"}`, "voltage"]);
    }
  }
  return all;
}

const settings: Settings = { mix: "playback", monitor: "B", phantom: false, line: true };

// ---- the cables that both ways share -----------------------------------------------------------------------------------

const powerOfComputer: Cable = {
  no: 1, name: "Power of the computer", kind: "power", from: "mains", to: "USB-C", side: "mixer", part: "supply",
  wires: [{ from: "strip.1", to: "computer.power", carries: ["power"] }],
};
const usb = (inputs: 0 | 4): Cable => ({
  no: 3, name: "Sound card to computer", kind: "numbers", from: "USB-B", to: "USB-A", side: "mixer", part: inputs === 4 ? "card" : "card2",
  wires: [
    { from: "card.usb", to: "computer.usb", carries: Array.from({ length: inputs }, (_, i) => `#in${i + 1}`) },
    { from: "computer.usb", to: "card.usb", carries: ["#out1", "#out2", "#out3", "#out4"] },
  ],
});
const phones: Cable = {
  no: 4, name: "Headphones", kind: "voltage", from: "jack 6.3", to: "own cable", side: "mixer",
  wires: [{ from: "card.phones", to: "headphones", carries: ["#L", "#R"] }],
};
const room: Cable = {
  no: 5, name: "Room", kind: "voltage", from: "RCA", to: "RCA", side: "mixer", part: "roomCable",
  wires: [
    { from: "card.play1", to: "speakers.L", carries: ["L"] },
    { from: "card.play2", to: "speakers.R", carries: ["R"] },
  ],
};

// ---- way 1: red and white cables -----------------------------------------------------------------------------------------

export const analogue: Design = {
  id: "analogue", name: "Red and white cables", settings, corrects: [], inside: insides(settings, 4),
  boxes: [
    strip, computer, card(4), speakers, headphones,
    {
      id: "A", name: "Player A", side: "A", needs: [], clock: "player A",
      sockets: [
        { id: "A.L", takes: ["RCA"], says: "white, left" },
        { id: "A.R", takes: ["RCA"], says: "red, right" },
      ],
    },
    {
      id: "B", name: "Another source: a phone, later player B", side: "B", needs: [], clock: "source B",
      sockets: [{ id: "B.out", takes: ["jack 3.5"], says: "headphones socket" }],
    },
  ],
  cables: [
    powerOfComputer,
    {
      no: 2, name: "Power of the sound card", kind: "power", from: "mains", to: "DC", side: "mixer", part: "card", doubt: true,
      wires: [{ from: "strip.2", to: "card.dc", carries: ["power"] }],
    },
    usb(4), phones, room,
    {
      no: 6, name: "Player A", kind: "voltage", from: "RCA", to: "jack 6.3", side: "A", part: "cableA",
      wires: [
        { from: "A.L", to: "card.in1", carries: ["L"] },
        { from: "A.R", to: "card.in2", carries: ["R"] },
      ],
    },
    {
      no: 7, name: "Source B", kind: "voltage", from: "jack 3.5", to: "jack 6.3", side: "B", part: "cableB",
      wires: [
        { from: "B.out#L", to: "card.in3", carries: ["L"] },
        { from: "B.out#R", to: "card.in4", carries: ["R"] },
      ],
    },
  ],
};

// ---- way 2: a network cable for each player --------------------------------------------------------------------------------

const switchBox: Box = {
  id: "switch", name: "Network switch, 5 sockets", side: "mixer", needs: ["strip"], part: "switch",
  sockets: [1, 2, 3].map((n) => ({ id: `switch.${n}`, takes: ["RJ45"] as Plug[] })).concat({ id: "switch.dc", takes: ["DC"] }),
};
const player = (id: "A" | "B"): Box => ({
  id, name: `Player ${id}`, side: id, needs: [], clock: `player ${id}`, sockets: [{ id: `${id}.net`, takes: ["RJ45"], says: "network" }],
});
const net = (id: "A" | "B", no: number, port: number): Cable => ({
  no, name: `Player ${id}`, kind: "numbers", from: "RJ45", to: "RJ45", side: id, part: "netCable",
  wires: [{ from: `${id}.net`, to: `switch.${port}`, carries: [`#${id}.L`, `#${id}.R`] }],
});

export const network: Design = {
  id: "network", name: "One network cable for each player", settings,
  corrects: ["computer.correct.A", "computer.correct.B"],
  boxes: [strip, computer, card(2), speakers, headphones, switchBox, player("A"), player("B")],
  cables: [
    powerOfComputer,
    {
      no: 2, name: "Power of the switch", kind: "power", from: "mains", to: "DC", side: "mixer", part: "switch",
      wires: [{ from: "strip.2", to: "switch.dc", carries: ["power"] }],
    },
    usb(0), phones, room, net("A", 6, 1), net("B", 7, 2),
    {
      no: 8, name: "Switch to computer", kind: "numbers", from: "RJ45", to: "RJ45", side: "mixer", part: "netCable",
      wires: [{ from: "switch.3", to: "computer.net", carries: ["#A.L", "#A.R", "#B.L", "#B.R"] }],
    },
  ],
  inside: [
    ...insides(settings, 0),
    ...(["A", "B"] as const).flatMap((id, i) => SIDES.flatMap((side): Inside[] => [
      [`${id}.${side}`, `${id}.net#${id}.${side}`, "numbers"],
      [`switch.${i + 1}#${id}.${side}`, `switch.3#${id}.${side}`, "numbers"],
      [`computer.net#${id}.${side}`, `computer.correct.${id}#${side}`, "numbers"],
      [`computer.correct.${id}#${side}`, `mix.${id}.${side}`, "numbers"],
    ])),
  ],
};

export const DESIGNS = [analogue, network];

// ---- how loud, in dBu ----------------------------------------------------------------------------------------------------

export const dBu = (volts: number) => 20 * Math.log10(volts / 0.7746);
/** The loudest that each part gives or takes, from its maker. */
export const LEVELS = {
  gives: [
    { what: "the test sound card of the player (Behringer UM2)", dBu: 0, from: "https://www.behringer.com/en/products/0805-AAL?tab=specifications" },
    { what: "the later sound card of the player (Raspberry Pi DAC+, 2 V)", dBu: dBu(2), from: "https://www.raspberrypi.com/products/dac-plus/" },
  ],
  /** With LINE chosen and the gain knob at its lowest place. */
  line: 20,
  instrument: -3,
  mixerGives: 3,
  from: "https://www.behringer.com/en/products/0805-AAT",
};

// ---- what it costs ---------------------------------------------------------------------------------------------------------

export type Part = { id: string; name: string; euros: number; shop: string; url: string; stock: string; maker?: string };
const kubii = "https://www.kubii.com/fr/";
const thomann = "https://www.thomann.fr/";

/** Read on the shop pages on 2026-12-24. VAT included. */
export const PARTS: Part[] = [
  { id: "pi", name: "Raspberry Pi 5, 4 GB", euros: 139.8, shop: "Kubii", url: `${kubii}cartes-nano-ordinateurs/4106-raspberry-pi-5-3272496315938.html`, stock: "in stock", maker: "https://www.raspberrypi.com/products/raspberry-pi-5/" },
  { id: "supply", name: "Official 27 W supply", euros: 12.9, shop: "Kubii", url: `${kubii}alimentations/4107-1818-alimentation-raspberry-pi-27w-usb-c-3272496315761.html`, stock: "in stock", maker: "https://www.raspberrypi.com/products/27w-power-supply/" },
  { id: "cooler", name: "Official Active Cooler", euros: 6, shop: "Kubii", url: `${kubii}ventilateurs-dissipateurs-thermiques/4109-ventilateur-dissipateur-officiel-pour-raspberry-pi-5.html`, stock: "in stock", maker: "https://www.raspberrypi.com/products/active-cooler/" },
  { id: "sd", name: "Official microSD, 32 GB", euros: 34.8, shop: "Kubii", url: `${kubii}support-de-stockage/4392-2101-carte-sd-officielle-raspberry-pi-3272496319158.html`, stock: "in stock" },
  { id: "card", name: "Behringer UMC404HD, with its supply and its USB cable", euros: 95, shop: "Thomann", url: `${thomann}behringer_umc404hd.htm`, stock: "in stock", maker: "https://www.behringer.com/en/products/0805-AAT" },
  { id: "cableA", name: "Cordial EU 1 PC, two RCA to two jacks 6.3, 1 m", euros: 6.6, shop: "Thomann", url: `${thomann}cordial_eu_1_pc_elements.htm`, stock: "in stock" },
  { id: "cableB", name: "the sssnake YPK2030, one small jack 3.5 to two jacks 6.3, 3 m", euros: 3.85, shop: "Thomann", url: `${thomann}the_sssnake_ypk2030.htm`, stock: "in stock" },
  { id: "roomCable", name: "the sssnake SRR2030, two RCA to two RCA, 3 m", euros: 5.6, shop: "Thomann", url: `${thomann}the_sssnake_cck3.htm`, stock: "in stock" },
  { id: "card2", name: "Behringer UMC204HD, 2 in and 4 out", euros: 69, shop: "Thomann", url: `${thomann}behringer_u_phoria_umc204hd.htm`, stock: "**in 5 to 7 weeks**" },
  { id: "switch", name: "TP-Link LS1005G, 5 sockets, with its supply", euros: 16.95, shop: "LDLC", url: "https://www.ldlc.com/fiche/PB00389134.html", stock: "**not online**, in 10 shops", maker: "https://www.tp-link.com/us/home-networking/5-port-switch/ls1005g/" },
  { id: "netCable", name: "Network cable, category 6, 1 m", euros: 1.5, shop: "LDLC", url: "https://www.ldlc.com/fiche/PB00183933.html", stock: "in stock" },
  { id: "dac8x", name: "HiFiBerry DAC8x, 8 ways out, on the pins of the Pi 5", euros: 59.9, shop: "HiFiBerry", url: "https://www.hifiberry.com/shop/boards/hifiberry-dac8x/", stock: "**out of stock**", maker: "https://hifiberry.com/?p=201764" },
  { id: "adc8x", name: "HiFiBerry ADC8x, 8 ways in, on top of the DAC8x", euros: 69.9, shop: "HiFiBerry", url: "https://www.hifiberry.com/shop/boards/hifiberry-adc8x/", stock: "in stock", maker: "https://www.hifiberry.com/docs/data-sheets/datasheet-adc8x-add-on/" },
  { id: "amp", name: "Behringer HA400, headphones amplifier", euros: 15.9, shop: "Thomann", url: `${thomann}behringer_ha400.htm`, stock: "in stock" },
  { id: "smallCable", name: "the sssnake YRK2015, one small jack 3.5 to two RCA, 1.5 m", euros: 2.4, shop: "Thomann", url: `${thomann}the_sssnake_yrk2015.htm`, stock: "in stock" },
];

const COMPUTER = { pi: 1, supply: 1, cooler: 1, sd: 1 };
/** `builds` is the way that it is for. What it borrows from the first player is not in the sum. */
export type Basket = { id: string; name: string; parts: Record<string, number>; missing?: string; builds?: Design["id"]; borrows?: string[] };
export const BASKETS: Basket[] = [
  { id: "try", name: "First try, with parts of the first player", builds: "analogue", borrows: Object.keys(COMPUTER), parts: { card: 1, cableA: 1, cableB: 1, roomCable: 1 }, missing: "the computer and the small sound card of the first player, a Mac and a phone. The program for live sound isn't written" },
  { id: "analogue", name: "Way 1: red and white cables, with its own computer", builds: "analogue", parts: { ...COMPUTER, card: 1, cableA: 1, cableB: 1, roomCable: 1 }, missing: "the same program" },
  { id: "network", name: "Way 2: network cables, with its own computer", builds: "network", parts: { ...COMPUTER, card2: 1, roomCable: 1, switch: 1, netCable: 3 }, missing: "shipping from LDLC. The program that sends the sound doesn't exist" },
  { id: "boards", name: "Way 1 later, inside a box: two boards on the computer", parts: { ...COMPUTER, dac8x: 1, adc8x: 1, amp: 1, smallCable: 3 }, missing: "shipping from HiFiBerry, and a cable from a small jack to the stereo jack 6.3 of the amplifier" },
];
export const part = (id: string) => PARTS.find((p) => p.id === id);
export const total = (basket: Basket) =>
  Object.entries(basket.parts).reduce((sum, [id, count]) => sum + (part(id)?.euros ?? NaN) * count, 0);

// ---- in which order to plug ------------------------------------------------------------------------------------------------

export type Step = { title: string; cables: number[]; doing: string; check: string };
export const STEPS: Step[] = [
  {
    title: "Set the card before anything has power", cables: [],
    doing: "+48 V off. LINE for the four inputs, with no PAD and no MONO pressed. MIX all the way to PB. MONITOR pressed, so on B. The four GAIN knobs, PHONES and the speakers all the way down.",
    check: "Everything is right when you look a second time. The program can't see these switches.",
  },
  {
    title: "Computer and card", cables: [1, 2, 3],
    doing: "Plug in the supply of the card, then its USB cable, then the supply of the computer.",
    check: "Linux finds one card with 4 ways in and 4 ways out. The lamp +48 V stays dark.",
  },
  {
    title: "Your headphones", cables: [4],
    doing: "Hold them near your ears, not on them. A quiet test tone plays on output 3. Turn PHONES up until you hear it well, and leave the knob there. Then the tone on 4, 1 and 2.",
    check: "3 is the left ear, 4 the right ear. 1 and 2 are silent. If you hear 1 and 2, MONITOR is on A.",
  },
  {
    title: "The room", cables: [5],
    doing: "Plug the cable in while the speakers are off. Switch them on, still turned down. The tone plays on output 1. Turn them up until you hear it well. Then the tone on 2, 3 and 4.",
    check: "1 is the left speaker, 2 the right one. 3 and 4 are silent in the room.",
  },
  {
    title: "Player A", cables: [6],
    doing: "Both sliders closed, no Cue, headphones in your hand. Player A plays a test tone. Turn up GAIN 1 and 2 until the program shows the same number for both. Then turn MIX to the middle, and back to PB.",
    check: "Only inputs 1 and 2 move: white moves 1, red moves 2. The room and the headphones stay silent, also while MIX turns.",
  },
  {
    title: "The other source", cables: [7],
    doing: "The same with a phone, and GAIN 3 and 4.",
    check: "Only inputs 3 and 4 move. The room and the headphones stay silent.",
  },
  {
    title: "Now pull one out", cables: [],
    doing: "Headphones in your hand, speakers low. Both play, both sliders up, Cue on B. Pull cable 6 out of the card, and put it back. Then switch player A off. Switch it on again and put Cue on A. Now the same with cable 7 and source B.",
    check: "The other source never stops, in the room and in the headphones, and Linux still shows the card. Write down every click and hum.",
  },
];
