//! What is in a track, before any sound is calculated: tempo, sections, patterns, instruments and edits.
//!
//! A pattern is a text with one character for each sixteenth of a bar:
//! `X` very loud, `x` loud, `o` half as loud, `-` a ghost note, `.` nothing.

use super::tools::{Dice, Sound};
use super::{Kind, Split, held_out, tuning};
use deck_core::Frame;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Genre {
    House,
    DeepHouse,
    Techno,
    Minimal,
    Trance,
    Garage,
    Breakbeat,
    Electro,
    DrumAndBass,
    HalfTimeDrumAndBass,
    Jungle,
    Dubstep,
    Dembow,
    AfroHouse,
    Disco,
    HipHop,
    Hardcore,
}

/// One number for each part of the music. Used for how loud something is, and for what plays in a section.
#[derive(Debug, Clone, Copy)]
pub struct Layers {
    pub kick: f64,
    pub snare: f64,
    pub hat: f64,
    pub open: f64,
    pub ride: f64,
    pub shake: f64,
    pub perc: f64,
    pub bass: f64,
    pub chords: f64,
    pub pad: f64,
    pub lead: f64,
    pub voice: f64,
}

impl Layers {
    pub const NONE: Layers = Layers {
        kick: 0.0,
        snare: 0.0,
        hat: 0.0,
        open: 0.0,
        ride: 0.0,
        shake: 0.0,
        perc: 0.0,
        bass: 0.0,
        chords: 0.0,
        pad: 0.0,
        lead: 0.0,
        voice: 0.0,
    };

    pub fn no_drums(self) -> Layers {
        Layers {
            bass: self.bass,
            chords: self.chords,
            pad: self.pad,
            lead: self.lead,
            voice: self.voice,
            ..Layers::NONE
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Intro,
    /// The drums and the bass, without the main tune.
    Groove,
    /// Fewer drums or none.
    Break,
    /// Gets fuller and leads to a drop.
    Build,
    /// Everything.
    Drop,
    Outro,
}

#[derive(Debug, Clone, Copy)]
pub struct Section {
    pub role: Role,
    pub bars: usize,
    pub on: Layers,
    /// How loud the drums are at its start and at its end.
    pub rise: (f64, f64),
    /// The drums sound dull: only what is below this many Hz, at its start and at its end. 0 is not at all.
    pub dull: (f64, f64),
    /// The kick stops for the last bar.
    pub gap: bool,
    /// Snares that come faster and faster.
    pub roll: bool,
    /// The last bar has this many beats, and not 4.
    pub last: usize,
}

impl Section {
    pub fn new(role: Role, bars: usize, on: Layers) -> Section {
        Section { role, bars, on, rise: (1.0, 1.0), dull: (0.0, 0.0), gap: false, roll: false, last: 4 }
    }
}

pub struct Groove {
    pub genre: Genre,
    pub kick: &'static str,
    pub snare: &'static str,
    pub hat: &'static str,
    pub open: &'static str,
    pub shake: &'static str,
    /// `a`, `b` and `c` are three sounds.
    pub perc: &'static str,
    /// The beats of each second bar are cut up and put in another order, as with a sampled break.
    pub chop: bool,
}

/// `[kick, snare, closed hat, open hat, shaker, percussion]`.
pub const fn groove(genre: Genre, lines: [&'static str; 6]) -> Groove {
    let [kick, snare, hat, open, shake, perc] = lines;
    Groove { genre, kick, snare, hat, open, shake, perc, chop: false }
}

pub const fn chopped(genre: Genre, lines: [&'static str; 6]) -> Groove {
    Groove { chop: true, ..groove(genre, lines) }
}

/// The last bar of a section. `=` keeps what the groove plays. In order: kick, snare, percussion.
pub type Fill = [&'static str; 3];

/// The drums of one track.
pub struct Kit {
    pub kick: Sound,
    pub snare: Sound,
    pub ghost: Sound,
    pub hat: Sound,
    pub open: Sound,
    pub ride: Sound,
    pub shake: Sound,
    pub perc: [Sound; 3],
    pub crash: Sound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Bass,
    /// The hard sound between the kicks.
    Pluck,
    Stab,
    Pad,
    Lead,
    Voice,
}

/// How an instrument of one track sounds. Each world reads these numbers in its own way.
#[derive(Debug, Clone, Copy)]
pub struct Timbre {
    pub variant: usize,
    pub bright: f64,
    /// In seconds.
    pub decay: f64,
}

/// A line of notes. `0` to `9`, `a` and `b` are half tones above the root, and `.` is nothing.
#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub steps: &'static str,
    /// The longest a note can be, in sixteenths.
    pub gate: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Pluck,
    Chord,
    OpenHat,
    Snare,
}

/// A loud sound that isn't on the beat.
#[derive(Debug, Clone, Copy)]
pub struct Between {
    pub what: What,
    pub line: Line,
    /// How strong it is, compared with the kick.
    pub ratio: f64,
    /// How much later than its place, in ms.
    pub late_ms: f64,
    /// It goes on when the kicks stop.
    pub alone: bool,
    pub octaves: i32,
}

/// Work on the finished sound. The places are in beats.
#[derive(Debug, Clone, Copy)]
pub enum Edit {
    Remove(f64, f64),
    /// The same piece is there twice.
    Repeat(f64, f64),
}

/// The tempo of a part of the track, compared with the rest.
#[derive(Debug, Clone, Copy)]
pub struct Change {
    pub from: usize,
    pub to: usize,
    pub times: f64,
    /// So many beats to get there. 0 is at once.
    pub ramp: usize,
}

/// A record player whose speed isn't constant.
#[derive(Debug, Clone, Copy)]
pub struct Drift {
    /// The difference between the fastest and the slowest, as a part of the speed.
    pub much: f64,
    /// How often it gets faster and slower. 0 is only slower and slower, or faster and faster.
    pub waves: f64,
}

pub struct Plan {
    pub seed: u64,
    pub genre: Genre,
    pub rate: f64,
    pub bpm: f64,
    /// 0.5 is straight. More plays each second sixteenth later.
    pub swing: f64,
    /// Seconds before the music.
    pub lead: f64,
    /// Beats that are missing at the start, because the file begins in the middle.
    pub trim: f64,
    /// Beats before the first full bar.
    pub pickup: usize,
    pub sections: Vec<Section>,
    /// The second one plays in the later part of the track.
    pub grooves: [&'static Groove; 2],
    pub fills: &'static [Fill],
    pub levels: Layers,
    pub ride: &'static str,
    pub bass: Line,
    pub bass_timbre: Timbre,
    /// The bass line begins this many beats after the bar does.
    pub bass_turn: usize,
    pub chords: &'static str,
    pub stab: Timbre,
    /// Half tones above the root, one number for each `chord_bars`.
    pub roots: &'static [i32],
    pub chord_bars: usize,
    /// The chords change this many sixteenths before the bar.
    pub push: usize,
    pub minor: bool,
    pub key: i32,
    pub pluck: Timbre,
    pub pad: Timbre,
    pub lead_timbre: Timbre,
    pub voice: Timbre,
    pub between: Vec<Between>,
    /// Small errors of the hands that play, in ms.
    pub loose_ms: f64,
    pub change: Option<Change>,
    pub drift: Option<Drift>,
    pub edits: Vec<Edit>,
    /// No kick on the first beat of the bar.
    pub no_one: bool,
    pub about: String,
}

/// The mix before its last step.
pub struct Buses {
    pub kick: Vec<f32>,
    pub drums: Vec<Frame>,
    /// What the kick pushes down.
    pub music: Vec<Frame>,
    /// What it doesn't push down.
    pub air: Vec<Frame>,
    /// What goes into the reverb.
    pub send: Vec<f32>,
    /// Where each kick starts.
    pub kicks: Vec<usize>,
}

/// Everything that is different between the two worlds.
pub struct World {
    /// Some are in the list more than once, because they come more often.
    pub genres: fn(Kind) -> &'static [Genre],
    pub tempo: fn(Genre) -> (f64, f64),
    pub grooves: &'static [Groove],
    /// Grooves with few kicks on the beat.
    pub broken: &'static [Groove],
    pub fills: &'static [Fill],
    /// The sections, for so many times 8 bars.
    pub order: fn(&mut Dice, usize) -> Vec<Section>,
    /// Fills in the rest: levels, lines and instruments.
    pub dress: fn(&mut Plan, &mut Dice),
    pub harden: fn(Kind, &mut Plan, &mut Dice),
    pub kit: fn(&mut Dice, Genre, f64) -> Kit,
    pub note: fn(Tone, Timbre, f64, f64, f64, &mut Dice) -> Sound,
    pub master: fn(Buses, f64, &mut Dice) -> Vec<Frame>,
}

pub fn world(split: Split) -> &'static World {
    match split {
        Split::Tuning => &tuning::WORLD,
        Split::HeldOut => &held_out::WORLD,
    }
}

const NOTHING: Timbre = Timbre { variant: 0, bright: 0.5, decay: 0.2 };

impl Plan {
    pub fn new(world: &'static World, kind: Kind, split: Split, seed: u64) -> Plan {
        let r = &mut Dice::new(&[split as u64 + 1, kind as u64 + 1, seed]);
        // The genres take turns, so that a few seeds already have many of them.
        let genres = (world.genres)(kind);
        let genre = genres[(seed % genres.len() as u64) as usize];

        let (low, high) = (world.tempo)(genre);
        let bpm = r.between(low, high);
        // Most music is made at a round tempo. Records and old edits are not.
        let bpm = match r.unit() {
            x if x < 0.55 => bpm.round(),
            x if x < 0.68 => (bpm * 2.0).round() / 2.0,
            x if x < 0.82 => (bpm * 10.0).round() / 10.0,
            _ => (bpm * 1000.0).round() / 1000.0,
        };
        let seconds = if r.chance(0.85) { r.between(125.0, 172.0) } else { r.between(172.0, 215.0) };
        let eights = ((seconds / (32.0 * 60.0 / bpm)).round() as usize).max(4);
        let sections = (world.order)(r, eights);

        let from = if kind == Kind::Syncopated { world.broken } else { world.grooves };
        let mine: Vec<&'static Groove> = from.iter().filter(|g| g.genre == genre).collect();
        let grooves = [r.pick(&mine), r.pick(&mine)];

        let mut plan = Plan {
            seed,
            genre,
            rate: if r.chance(0.8) { 44_100.0 } else { 48_000.0 },
            bpm,
            swing: 0.5,
            lead: if r.chance(0.35) { r.between(0.0, 0.1) } else { r.between(0.1, 2.0) },
            trim: 0.0,
            pickup: 0,
            sections,
            grooves,
            fills: world.fills,
            levels: Layers::NONE,
            ride: "x...x...x...x...",
            bass: Line { steps: "0...............", gate: 4.0 },
            bass_timbre: NOTHING,
            bass_turn: 0,
            chords: "x...............",
            stab: NOTHING,
            roots: &[0],
            chord_bars: r.pick(&[1, 2, 2, 4]),
            push: 0,
            minor: r.chance(0.7),
            key: 29 + r.below(12) as i32,
            pluck: NOTHING,
            pad: NOTHING,
            lead_timbre: NOTHING,
            voice: NOTHING,
            between: Vec::new(),
            loose_ms: 0.0,
            change: None,
            drift: None,
            edits: Vec::new(),
            no_one: false,
            about: String::new(),
        };
        (world.dress)(&mut plan, r);
        if r.chance(0.1) {
            plan.pickup = r.pick(&[1, 1, 2, 3]);
        } else if r.chance(0.1) {
            (plan.trim, plan.lead) = (r.between(0.05, 2.0), 0.0);
        }
        (world.harden)(kind, &mut plan, r);
        plan
    }

    /// All beats, with the pickup.
    pub fn beats(&self) -> usize {
        self.pickup + self.sections.iter().map(|s| 4 * (s.bars - 1) + s.last).sum::<usize>()
    }

    /// The beat where each section starts, and the end of the last one.
    pub fn borders(&self) -> Vec<usize> {
        let mut at = self.pickup;
        let mut all = vec![at];
        for s in &self.sections {
            at += 4 * (s.bars - 1) + s.last;
            all.push(at);
        }
        all
    }

    pub fn note(&mut self, about: &str) {
        self.about.push_str(", ");
        self.about.push_str(about);
    }
}

/// Makes the sections of a track. Each has at least 8 bars, and what is left over makes some of them longer.
pub fn stretch(r: &mut Dice, eights: usize, orders: &[&[Role]], on: fn(Role, &mut Dice) -> Layers) -> Vec<Section> {
    let most = orders.iter().map(|o| o.len()).filter(|n| *n <= eights).max().unwrap_or(0);
    // Also a shorter one, but not much, or its sections would never end.
    let fit: Vec<&[Role]> = orders.iter().copied().filter(|o| o.len() <= most && o.len() + 2 >= most).collect();
    let order = r.pick(&fit);
    let mut lengths = vec![1; order.len()];
    let mut left = eights - order.len();
    while left > 0 {
        let least = lengths.iter().min().copied().unwrap_or(1);
        let i = r.below(order.len());
        if lengths[i] <= least + 1 && (lengths[i] < 2 || !matches!(order[i], Role::Break | Role::Build) || least > 1) {
            lengths[i] += 1;
            left -= 1;
        }
    }
    // The same role sounds the same each time.
    let mut known: Vec<(Role, Layers)> = Vec::new();
    let mut sections: Vec<Section> = Vec::new();
    for (role, length) in order.iter().zip(lengths) {
        let found = known.iter().find(|k| k.0 == *role).map(|k| k.1);
        let layers = found.unwrap_or_else(|| on(*role, r));
        known.push((*role, layers));
        sections.push(Section::new(*role, 8 * length, layers));
    }
    for i in 1..sections.len() {
        if sections[i].role == Role::Drop {
            sections[i - 1].gap = r.chance(0.4);
        }
    }
    sections
}

/// Whether the genre has a kick on each beat.
pub fn four_kicks(genre: Genre) -> bool {
    use Genre::*;
    matches!(genre, House | DeepHouse | Techno | Minimal | Trance | AfroHouse | Disco | Hardcore)
}
