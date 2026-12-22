//! What the second exam asks: each line with its limit, why a DJ would hear it, and how much it counts.

/// The parts of the table, and what each one counts. All together make 100.
pub const PARTS: [(&str, f64); 10] = [
    ("Drums close together", 15.0),
    ("Rolls", 8.0),
    ("Notes under drums", 15.0),
    ("Voice", 8.0),
    ("Left and right", 7.0),
    ("Loud mixes", 11.0),
    ("Tempo that moves", 7.0),
    ("Kicks in a dense mix", 12.0),
    ("Held pads", 10.0),
    ("Time and memory", 7.0),
];

/// Which of all numbers of a line stands in the table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Aim {
    /// The one that this part of all numbers doesn't pass, without their sign.
    Most(f64),
    /// How far the one in the middle is from 0. What is only chance goes away in it.
    Middle,
    /// The one furthest from 0.
    Largest,
    /// How many of them are 1, in percent.
    Share,
}

pub struct Line {
    pub part: usize,
    pub name: &'static str,
    pub unit: &'static str,
    /// Up to here, a DJ doesn't hear it. More than this fails.
    pub limit: f64,
    /// From here on, it is as bad as it can get.
    pub bad: f64,
    pub aim: Aim,
    /// What a DJ hears above the limit.
    pub why: &'static str,
}

const MIDDLE: Aim = Aim::Middle;
const LARGEST: Aim = Aim::Largest;
const NINE: Aim = Aim::Most(0.90);
const NEARLY_ALL: Aim = Aim::Most(0.95);
const WORST: Aim = Aim::Most(1.0);

const fn new(
    part: usize,
    name: &'static str,
    (limit, bad, unit): (f64, f64, &'static str),
    aim: Aim,
    why: &'static str,
) -> Line {
    Line { part, name, unit, limit, bad, aim, why }
}

pub const LINES: &[Line] = &[
    new(0, "close: attacks off their time", (1.0, 5.0, "ms"), NEARLY_ALL, "The target of SPEC. Later kicks blur a mix"),
    new(0, "close: attacks lost", (2.0, 25.0, "%"), Aim::Share, "Two hits become one soft hit: a flam or clap is gone"),
    new(0, "close: attacks louder or softer", (2.0, 8.0, "dB"), NINE, "One hit of a group stands out or falls back"),
    new(1, "roll: attacks off their time", (1.0, 5.0, "ms"), NEARLY_ALL, "The roll stumbles"),
    new(1, "roll: attacks lost", (2.0, 25.0, "%"), Aim::Share, "The roll turns into a hiss before the drop"),
    new(1, "roll: attacks louder or softer", (2.0, 8.0, "dB"), NINE, "Single hits jump out of the roll"),
    new(1, "roll: note out of tune", (5.0, 40.0, "cents"), NINE, "The held note bends while the roll plays"),
    new(1, "roll: note louder or softer", (1.5, 8.0, "dB"), NINE, "The held note pumps under the roll"),
    new(2, "notes: out of tune after 100 ms", (5.0, 40.0, "cents"), NINE, "Two tracks in one key clash"),
    new(2, "notes: out of tune in the first 100 ms", (15.0, 60.0, "cents"), NINE, "Each new note starts with a bend"),
    new(2, "notes: in tune after", (60.0, 180.0, "ms"), NINE, "A quick bass line sounds sour"),
    new(2, "notes: louder or softer", (1.5, 8.0, "dB"), NINE, "The bass pumps with the drums"),
    new(3, "voice: out of tune", (8.0, 40.0, "cents"), NINE, "Slides and vibrato get steps or go flat"),
    new(3, "voice: louder or softer", (1.5, 8.0, "dB"), NINE, "The voice gurgles"),
    new(3, "voice: S louder or softer", (4.0, 12.0, "dB"), NINE, "An S lisps, or is heard before its time"),
    new(3, "voice: breath louder or softer", (2.0, 8.0, "dB"), NINE, "The voice sounds dull"),
    new(3, "voice in a mix: out of tune", (12.0, 50.0, "cents"), NINE, "The drums bend the voice"),
    new(3, "voice in a mix: louder or softer", (2.0, 8.0, "dB"), NINE, "The drums make the voice stutter"),
    new(4, "sides: heard on the other side", (-25.0, -8.0, "dB"), NINE, "A sound on one side moves to the middle"),
    new(
        4,
        "sides: turned against each other",
        (15.0, 80.0, "deg"),
        NINE,
        "A wide pad swims, and gets thin on one speaker",
    ),
    new(4, "sides: one gets louder than the other", (1.5, 6.0, "dB"), NINE, "The sound wanders from side to side"),
    new(5, "loud mix: highest peak", (1.0, 5.0, "dB"), WORST, "A master has no room: what goes over crackles"),
    new(
        5,
        "loud mix: a beat gets louder or softer",
        (1.0, 4.0, "dB"),
        NEARLY_ALL,
        "The drive of the track goes up and down",
    ),
    new(5, "loud mix: distance to perfect", (2.5, 6.0, "dB"), WORST, "The whole track sounds thin, blurred or phasey"),
    new(
        6,
        "moving: attacks off their time",
        (1.0, 5.0, "ms"),
        NEARLY_ALL,
        "The beat slips while two tracks are matched",
    ),
    new(6, "moving: attacks lost", (2.0, 25.0, "%"), Aim::Share, "Kicks go soft when the tempo is touched"),
    new(6, "moving: attacks louder or softer", (2.0, 8.0, "dB"), NINE, "Kicks jump when the tempo is touched"),
    new(6, "moving: note out of tune", (5.0, 40.0, "cents"), NINE, "The pitch follows the hand"),
    new(6, "moving: note louder or softer", (1.5, 8.0, "dB"), NINE, "Notes pump while the tempo moves"),
    new(7, "dense mix: kicks rise, 60 to 120 Hz", (2.0, 7.0, "dB"), MIDDLE, "The kick has no drive, or stands out"),
    new(7, "dense mix: kicks rise, 120 to 300 Hz", (2.0, 7.0, "dB"), MIDDLE, "The kick sounds soft, or hard"),
    new(7, "dense mix: level of kicks below 60 Hz", (2.0, 7.0, "dB"), MIDDLE, "The floor shakes less or more"),
    new(
        7,
        "dense mix: one kick rises less or more",
        (5.0, 12.0, "dB"),
        LARGEST,
        "Now and then a kick is soft, or heard twice",
    ),
    new(7, "dense mix: one kick louder or softer", (3.0, 9.0, "dB"), LARGEST, "One kick falls out of the row"),
    new(
        7,
        "dense mono mix: kicks rise, 60 to 120 Hz",
        (2.0, 7.0, "dB"),
        MIDDLE,
        "The kick has no drive, or stands out",
    ),
    new(7, "dense mono mix: kicks rise, 120 to 300 Hz", (2.0, 7.0, "dB"), MIDDLE, "The kick sounds soft, or hard"),
    new(7, "dense mono mix: level of kicks below 60 Hz", (2.0, 7.0, "dB"), MIDDLE, "The floor shakes less or more"),
    new(
        7,
        "dense mono mix: one kick rises less or more",
        (5.0, 12.0, "dB"),
        LARGEST,
        "Now and then a kick is soft, or heard twice",
    ),
    new(7, "dense mono mix: one kick louder or softer", (3.0, 9.0, "dB"), LARGEST, "One kick falls out of the row"),
    new(8, "pads: out of tune", (5.0, 40.0, "cents"), NINE, "A held chord swims, and clashes with the other track"),
    new(8, "pads: level moves", (1.5, 8.0, "dB"), NINE, "A held chord trembles or gurgles"),
    new(8, "pads over soft kicks: out of tune", (5.0, 40.0, "cents"), NINE, "The kicks bend the chord"),
    new(8, "pads over soft kicks: level moves", (1.5, 8.0, "dB"), NINE, "The kicks make the chord stutter"),
    new(8, "mono pads: out of tune", (5.0, 40.0, "cents"), NINE, "The same on one speaker, as in many clubs"),
    new(8, "mono pads: level moves", (1.5, 8.0, "dB"), NINE, "The same on one speaker, as in many clubs"),
    new(8, "mono pads over soft kicks: out of tune", (5.0, 40.0, "cents"), NINE, "The kicks bend the chord"),
    new(8, "mono pads over soft kicks: level moves", (1.5, 8.0, "dB"), NINE, "The kicks make the chord stutter"),
    new(
        9,
        "time: slowest block, normal cards",
        (10.0, 50.0, "%"),
        WORST,
        "The target of SPEC. A late block is a crackle",
    ),
    new(9, "time: slowest block, fast cards", (10.0, 50.0, "%"), WORST, "The same at 96 and 192 kHz"),
    new(9, "memory: reserved", (5.0, 20.0, "MB"), WORST, "SPEC gives 20 MB to everything"),
    new(9, "memory: asked for while it plays", (0.0, 1.0, "times"), WORST, "The system may answer late: a crackle"),
];

/// The place of a line in [`LINES`]. A name with a mistake in it stops here, and can't get lost.
pub fn line(name: &str) -> usize {
    LINES.iter().position(|line| line.name == name).unwrap_or_else(|| panic!("no line is called {name:?}"))
}

/// The tempos up to 8% are what DJs use, and count three times as much as the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Near,
    Far,
}

impl Zone {
    pub const ALL: [Self; 2] = [Self::Near, Self::Far];

    fn counts(self) -> f64 {
        if self == Self::Near { 3.0 } else { 1.0 }
    }
}

/// The number of one line in one zone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    pub line: usize,
    pub zone: Zone,
    pub value: f64,
    /// How many numbers it stands for.
    pub count: usize,
}

impl Seen {
    pub fn new(line: usize, zone: Zone, values: &[f64]) -> Option<Self> {
        let value = match LINES[line].aim {
            Aim::Share => 100.0 * values.iter().sum::<f64>() / values.len().max(1) as f64,
            Aim::Middle => {
                let mut sizes = values.to_vec();
                sizes.sort_by(f64::total_cmp);
                sizes.get(sizes.len() / 2).map_or(f64::NAN, |middle| middle.abs())
            }
            Aim::Largest => values.iter().fold(0.0, |most, value| value.abs().max(most)),
            Aim::Most(part) => {
                // A level far below 0 is good, so its sign counts.
                let signed = LINES[line].limit < 0.0 || part == 1.0;
                let mut sizes: Vec<f64> = values.iter().map(|v| if signed { *v } else { v.abs() }).collect();
                sizes.sort_by(f64::total_cmp);
                let place = (part * sizes.len() as f64).ceil() as usize;
                sizes.get(place.max(1) - 1).copied().unwrap_or(f64::NAN)
            }
        };
        (!values.is_empty()).then_some(Self { line, zone, value, count: values.len() })
    }

    pub fn passes(&self) -> bool {
        self.value <= LINES[self.line].limit
    }

    /// 0 when nobody hears it, 100 when it is as bad as it can get.
    pub fn fault(&self) -> f64 {
        let line = &LINES[self.line];
        if self.value.is_nan() {
            return 100.0;
        }
        100.0 * ((self.value - line.limit) / (line.bad - line.limit)).clamp(0.0, 1.0)
    }
}

/// The faults of each part and of all together, between 0 and 100. Lower is better. A part without a number has none.
pub fn score(seen: &[Seen]) -> ([Option<f64>; PARTS.len()], f64) {
    let mean = |pairs: &mut dyn Iterator<Item = (f64, f64)>| {
        let (sum, weights) = pairs.fold((0.0, 0.0), |(s, w), (value, weight)| (s + value * weight, w + weight));
        (weights > 0.0).then(|| sum / weights)
    };
    let parts = std::array::from_fn(|part| {
        mean(&mut seen.iter().filter(|s| LINES[s.line].part == part).map(|s| (s.fault(), s.zone.counts())))
    });
    let all = parts.iter().zip(PARTS).filter_map(|(fault, (_, weight))| Some(((*fault)?, weight)));
    (parts, mean(&mut { all }).unwrap_or(f64::NAN))
}
