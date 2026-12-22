//! Sounds for an exam: the same kinds of music as the fixed test sounds, with everything else chosen by a seed. A machine
//! that was only made to fit the fixed sounds does worse here. The same seed always gives the same sounds.

use super::{Clock, Groove, Held, Hiss, Notes, Now, Part, Shape, Sides, scatter, smooth};
use std::f64::consts::TAU;

/// One sound of an exam.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sound {
    pub kind: Kind,
    pub seed: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Kicks alone: 0 is short, 1 is long and 2 is distorted. Each has its own pattern.
    Kicks(u64),
    /// The same kicks over a held bass and chord.
    KicksInMusic(u64),
    /// A bass note that starts with each kick, or just after it.
    KicksWithBass,
    /// A kick on every beat, for loops and for a tempo that moves.
    House,
    /// A held sound, by its number in [`HELD`].
    Held(u64),
    /// 0: everything together. 1: a break without drums, and their return after a roll. 2: drums only.
    Mix(u64),
    /// Everything together, with a steady noise over it.
    NoisyMix,
    /// A voice with vibrato and consonants.
    Voice,
    Noise,
    /// Other notes on each side, some shared ones, and noise.
    Wide,
    Low,
    UnderKick,
    ThroughKicks,
    Stabs,
}

/// The names of the held sounds. They are short, for a table with a column for each.
pub const HELD: [&str; 10] =
    ["filter", "bass+chd", "2 notes", "4 notes", "vibrato", "pad+hiss", "strings", "chord", "sidechn", "2 sides"];
const PAD: u64 = 5;
const SIDE_CHAIN: u64 = 8;

/// Six tempos up and six down, to a tenth of a percent, and normal speed.
pub fn percents(seed: u64) -> Vec<f64> {
    let mut dice = Dice::new(seed, 1);
    let sizes = [(1.2, 2.4), (2.6, 3.6), (4.6, 5.9), (6.5, 7.9), (9.5, 12.0), (13.0, 15.9)];
    let mut all = vec![0.0];
    for (low, high) in sizes {
        for way in [-1.0, 1.0] {
            all.push(way * (dice.from(low, high) * 10.0).round() / 10.0);
        }
    }
    all
}

/// Numbers that look like chance and depend only on the seed and on what they are for.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64, what: u64) -> Self {
        let mixed = |n: u64| (scatter(n) * (1u64 << 52) as f64) as i64 as u64;
        Self(mixed(seed ^ 0x6578_616d).wrapping_mul(0x2545_f491_4f6c_dd1d) ^ mixed(what.wrapping_add(77)))
    }

    /// Between `low` and `high`.
    pub fn from(&mut self, low: f64, high: f64) -> f64 {
        self.0 = self.0.wrapping_add(1);
        low + (high - low) * (0.5 + 0.5 * scatter(self.0))
    }

    /// The same for a pitch: each octave is as likely as another.
    pub fn hz(&mut self, low: f64, high: f64) -> f64 {
        low * (high / low).powf(self.from(0.0, 1.0))
    }

    pub fn pick<T: Copy>(&mut self, list: &[T]) -> T {
        list[(self.from(0.0, list.len() as f64) as usize).min(list.len() - 1)]
    }
}

const FOUR: &[f64] = &[0.0, 1.0, 2.0, 3.0];
const BROKEN: &[f64] = &[0.0, 0.75, 2.5];
const HALF: &[f64] = &[0.0, 1.5, 2.0];
const ROLL: &[f64] = &[0.0, 1.0, 2.0, 3.0, 3.5];
const BREAKS: &[f64] = &[0.0, 0.5, 2.5, 3.25];
const SLOW: &[f64] = &[0.0, 1.0, 2.5];

/// Notes above the lowest one, in semitones.
const CHORDS: [&[f64]; 6] = [
    &[0.0, 4.0, 7.0],
    &[0.0, 3.0, 7.0],
    &[0.0, 3.0, 7.0, 10.0],
    &[0.0, 4.0, 7.0, 11.0],
    &[0.0, 5.0, 7.0],
    &[0.0, 3.0, 8.0, 12.0],
];

fn up(hz: f64, semitones: f64) -> f64 {
    hz * 2.0_f64.powf(semitones / 12.0)
}

/// A kick drum: a low wave that falls in pitch, with a click. At another tempo it gets longer or shorter, or not, and
/// keeps its pitch.
#[derive(Debug, Clone, Copy)]
struct KickShape {
    low: f64,
    high: f64,
    /// How fast the pitch falls, and the body and the click fade, in seconds.
    fall: f64,
    body: f64,
    click_fall: f64,
    click_hz: f64,
    click: f64,
    rise: f64,
    length: f64,
    /// 0 is clean. More is more distorted.
    drive: f64,
    level: f64,
}

impl KickShape {
    /// `room` is the shortest time from one kick to the next. Each must have ended before the next one, with some silence,
    /// also when it keeps its length while the tempo goes up.
    fn new(dice: &mut Dice, style: u64, room: f64) -> Self {
        let (body, length, drive) = match style {
            0 => (dice.from(0.018, 0.03), dice.from(0.09, 0.13), 0.0),
            1 => (dice.from(0.08, 0.14), dice.from(0.28, 0.38), 0.0),
            _ => (dice.from(0.04, 0.07), dice.from(0.16, 0.24), dice.from(1.5, 2.5)),
        };
        Self {
            low: dice.from(43.0, 62.0),
            high: dice.from(130.0, 250.0),
            fall: dice.from(0.012, 0.035),
            body,
            click_fall: dice.from(0.0015, 0.0035),
            click_hz: dice.hz(1700.0, 3600.0),
            click: dice.from(0.2, 0.35) * if drive > 0.0 { 1.4 } else { 1.0 },
            rise: dice.from(0.0003, 0.0007),
            length: length.min(0.8 * room - 0.055),
            drive,
            level: 0.6,
        }
    }
}

struct Kick {
    clock: Clock,
    shape: KickShape,
    silent: (f64, f64),
    /// How far the body and the click of each side have turned.
    turns: [f64; 3],
    before: f64,
}

/// One for each kick of the pattern.
fn kicks(groove: Groove, shape: KickShape, silent: (f64, f64)) -> impl Iterator<Item = Box<dyn Part>> {
    groove.kicks.iter().map(move |&at| -> Box<dyn Part> {
        Box::new(Kick { clock: groove.clock(at, groove.bar), shape, silent, turns: [0.0; 3], before: 0.0 })
    })
}

/// Whether what started last did so in a part of the track without drums.
fn is_silent(clock: &Clock, now: &Now, (from, to): (f64, f64)) -> bool {
    let start = now.track - clock.track;
    clock.count < 0 || (start > from && start < to)
}

impl Part for Kick {
    fn next(&mut self, now: &Now) -> [f64; 2] {
        if self.clock.next(now) {
            self.turns = [0.0; 3];
            self.before = 0.0;
        }
        let (shape, t) = (self.shape, self.clock.drum(now));
        if t >= shape.length || is_silent(&self.clock, now, self.silent) {
            return [0.0; 2];
        }
        let body = |t: f64| shape.low * t + (shape.high - shape.low) * shape.fall * (1.0 - (-t / shape.fall).exp());
        let turned = |t: f64| [body(t), shape.click_hz * t, 1.13 * shape.click_hz * t];
        let speed = if now.taste.whole_drums { 1.0 } else { now.speed };
        for (turns, (new, old)) in self.turns.iter_mut().zip(turned(t).into_iter().zip(turned(self.before))) {
            *turns += (new - old) / speed;
        }
        self.before = t;
        let window = smooth(t / shape.rise) * smooth((shape.length - t) / 0.02);
        let body = (-t / shape.body).exp() * (TAU * self.turns[0]).sin();
        let body = if shape.drive > 0.0 { (shape.drive * body).tanh() / shape.drive.tanh() } else { body };
        [self.turns[1], self.turns[2]].map(|turns| {
            shape.level * window * (body + shape.click * (-t / shape.click_fall).exp() * (TAU * turns).sin())
        })
    }
}

/// Claps, hats, rolls and consonants: high notes that don't fit together, each in a critical band for itself. Real noise
/// is never twice the same, so nobody could say how far a mix with it is from a perfect one.
struct Cluster {
    clock: Clock,
    hz: Vec<f64>,
    /// When each of its beginnings comes, and how fast it fades.
    bursts: Vec<(f64, f64)>,
    rise: f64,
    length: f64,
    level: f64,
    /// It gets longer or shorter with the track in any case.
    sung: bool,
    silent: (f64, f64),
}

impl Part for Cluster {
    fn next(&mut self, now: &Now) -> [f64; 2] {
        self.clock.next(now);
        let t = if self.sung { self.clock.track } else { self.clock.drum(now) };
        if t >= self.length || is_silent(&self.clock, now, self.silent) {
            return [0.0; 2];
        }
        let burst =
            |&(start, fall): &(f64, f64)| smooth((t - start) / self.rise) * (-(t - start).max(0.0) / fall).exp();
        let volume = self.level * self.bursts.iter().map(burst).fold(0.0, f64::max) * smooth((self.length - t) / 0.01);
        let mut sum = [0.0; 2];
        for (i, hz) in self.hz.iter().enumerate() {
            let turns = hz * self.clock.sound + 0.29 * i as f64;
            sum[0] += volume * (TAU * turns).sin();
            sum[1] += volume * (TAU * (turns + 0.07 * i as f64)).sin();
        }
        sum
    }
}

/// `count` high notes from `hz` on, each `step` times higher than the one before.
fn ladder(hz: f64, step: f64, count: i32) -> Vec<f64> {
    (0..count).map(|i| hz * step.powi(i) * (1.0 + 0.01 * scatter(i as u64 + 5))).filter(|hz| *hz < 16_000.0).collect()
}

/// Claps on two beats of the bar, hats with a shuffle, and a roll in each second bar.
fn drums(groove: Groove, dice: &mut Dice, silent: (f64, f64), roll_from: f64) -> Vec<Box<dyn Part>> {
    let mut parts: Vec<Box<dyn Part>> = Vec::new();
    let mut add = |at: f64, bar: f64, cluster: (Vec<f64>, Vec<(f64, f64)>, f64, f64), silent: (f64, f64)| {
        let (hz, bursts, length, level) = cluster;
        let clock = groove.clock(at, bar);
        parts.push(Box::new(Cluster { clock, hz, bursts, rise: 0.0005, length, level, sung: false, silent }));
    };
    let clap_hz = ladder(dice.from(850.0, 1100.0), 1.23, 11);
    let gap = dice.from(0.008, 0.013);
    let tail = dice.from(0.03, 0.06);
    for at in [1.0, 3.0] {
        let bursts = vec![(0.0, 0.005), (gap, 0.005), (2.0 * gap, tail)];
        add(at, 4.0, (clap_hz.clone(), bursts, 0.16, 0.025), silent);
    }
    let hat_hz = ladder(dice.from(4700.0, 5600.0), 1.21, 6);
    let (late, fall) = (dice.from(0.0, 0.09), dice.from(0.012, 0.03));
    for i in 0..4 {
        for (at, level) in [(0.25 + late, 0.012), (0.5, 0.03), (0.75 + late, 0.016)] {
            add(f64::from(i) + at, 4.0, (hat_hz.clone(), vec![(0.0, fall)], 0.08, level), silent);
        }
    }
    let roll_hz = ladder(dice.from(330.0, 480.0), 1.29, 12);
    for i in 0..8 {
        let hit = (roll_hz.clone(), vec![(0.0, 0.02)], 0.045, 0.006 + 0.002 * f64::from(i));
        add(roll_from + f64::from(i) / 8.0, 8.0, hit, (0.0, 0.0));
    }
    parts
}

const NEVER: (f64, f64) = (0.0, 0.0);

/// Held notes with their overtones. A partial that lies close to a louder one is left out: the two would beat slowly, and
/// how they beat depends on turns that nobody hears.
fn notes(dice: &mut Dice, hz: &[(f64, f64)], overtones: &[f64], wide: f64, shape: Shape) -> Box<dyn Part> {
    let mut all: Vec<(f64, f64)> = hz
        .iter()
        .flat_map(|&(hz, level)| {
            overtones.iter().enumerate().map(move |(i, overtone)| (hz * (i + 1) as f64, level * overtone))
        })
        .collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut kept: Vec<(f64, f64)> = Vec::new();
    for partial in all {
        if kept.iter().all(|other| (other.0 - partial.0).abs() > 22.0) {
            kept.push(partial);
        }
    }
    let turned = |(hz, level)| {
        let start = dice.from(0.0, 1.0);
        (hz, level, [start, start + dice.from(-wide, wide)])
    };
    Box::new(Held::new(kept.into_iter().map(turned).collect::<Vec<_>>(), shape))
}

fn saw(count: u32) -> Vec<f64> {
    (1..=count).map(|i| 1.0 / f64::from(i)).collect()
}

/// A chord in any key, from `low` to an octave above it.
fn chord(dice: &mut Dice, low: f64) -> Vec<f64> {
    let base = dice.hz(low, 2.0 * low);
    dice.pick(&CHORDS).iter().map(|&semitones| up(base, semitones)).collect()
}

impl Sound {
    fn dice(self, what: u64) -> Dice {
        Dice::new(self.seed, what)
    }

    /// Where the noise begins in the long list of numbers that all noise is made of.
    fn noise(self) -> u64 {
        self.dice(90).0 >> 24
    }

    /// When the kicks come.
    pub(super) fn groove(self) -> Groove {
        let (what, patterns, beat): (u64, &[&'static [f64]], _) = match self.kind {
            Kind::Kicks(1) | Kind::KicksInMusic(1) => (11, &[FOUR, SLOW], (0.46, 0.68)),
            Kind::Kicks(style) | Kind::KicksInMusic(style) => {
                (10 + style, &[FOUR, BROKEN, HALF, ROLL, BREAKS], (0.36, 0.6))
            }
            Kind::KicksWithBass => (14, &[FOUR, BROKEN, HALF], (0.42, 0.6)),
            Kind::Mix(which) => (20 + which, &[FOUR, BROKEN, HALF, ROLL, BREAKS], (0.36, 0.6)),
            Kind::NoisyMix => (20, &[FOUR, BROKEN, HALF, ROLL, BREAKS], (0.36, 0.6)),
            Kind::Held(_) | Kind::UnderKick | Kind::ThroughKicks => (15, &[&[0.0]], (0.47, 0.62)),
            _ => (16, &[&[0.0]], (0.44, 0.6)),
        };
        let mut dice = self.dice(what);
        let kicks = dice.pick(patterns);
        let bar = if kicks.len() == 1 { 1.0 } else { 4.0 };
        Groove { first: dice.from(0.14, 0.2), beat: dice.from(beat.0, beat.1), bar, kicks }
    }

    fn kick(self, style: u64) -> KickShape {
        let groove = self.groove();
        KickShape::new(&mut self.dice(30 + style), style, groove.room())
    }

    /// The kick of the sounds where something else is listened to: a short one, with little where the followed notes are.
    fn small_kick(self) -> KickShape {
        let shape = self.kick(0);
        KickShape { click: 0.2, high: shape.high.min(180.0), level: 0.5, ..shape }
    }

    /// When the kick of [`Kind::Held`] and [`Kind::ThroughKicks`] is over, in seconds of the track after its start, also
    /// when it keeps its length while the tempo goes up.
    pub(super) fn kick_over(self) -> f64 {
        1.175 * self.small_kick().length
    }

    pub(super) fn beats_by_itself(self) -> bool {
        self.kind == Kind::Held(PAD)
    }

    pub(super) fn has_side_chain(self) -> bool {
        self.kind == Kind::Held(SIDE_CHAIN)
    }

    /// The notes whose way under the kicks is followed.
    pub(super) fn followed(self) -> Vec<f64> {
        let mut dice = self.dice(40);
        if self.kind == Kind::ThroughKicks {
            return vec![dice.hz(42.0, 75.0)];
        }
        // High enough to be apart from the body of the kick.
        let first = dice.hz(530.0, 640.0);
        let second = first * dice.from(1.45, 1.6);
        vec![first, second, second * dice.from(1.4, 1.5)]
    }

    /// The first short chord, the time from one to the next, and how long each lasts, in seconds of the track.
    pub(super) fn stabs(self) -> (f64, f64, f64) {
        let mut dice = self.dice(41);
        let every = dice.from(0.4, 0.65);
        (dice.from(0.15, 0.25), every, every * dice.from(0.35, 0.6))
    }

    pub(super) fn parts(self) -> Vec<Box<dyn Part>> {
        let groove = self.groove();
        let mut dice = self.dice(100);
        match self.kind {
            Kind::Kicks(style) => kicks(groove, self.kick(style), NEVER).collect(),
            Kind::KicksInMusic(style) => {
                let mut parts: Vec<_> = kicks(groove, self.kick(style), NEVER).collect();
                let bass = [(dice.hz(41.0, 73.0), 0.1)];
                parts.push(notes(&mut dice, &bass, &saw(6), 0.05, Shape::Steady));
                let chord: Vec<_> = chord(&mut dice, 150.0).into_iter().map(|hz| (hz, 0.035)).collect();
                parts.push(notes(&mut dice, &chord, &[1.0], 0.15, Shape::Steady));
                parts
            }
            Kind::KicksWithBass => {
                let late = dice.pick(&[0.0, 0.0, 0.01, 0.025]);
                let root = dice.hz(41.0, 73.0);
                let mut parts: Vec<_> = kicks(groove, self.kick(dice.pick(&[0, 2])), NEVER).collect();
                for (i, &at) in groove.kicks.iter().enumerate() {
                    parts.push(Box::new(Notes {
                        length: 0.75 * groove.room(),
                        edge: 0.006,
                        hz: vec![vec![up(root, [0.0, 0.0, 3.0, 5.0, 7.0][i % 5])]],
                        overtones: vec![1.0, 0.5, 0.35, 0.2, 0.1, 0.05],
                        level: 0.2,
                        ..Notes::new(groove.clock(at + late / groove.beat, groove.bar), groove)
                    }));
                }
                parts
            }
            Kind::House => kicks(groove, self.house_kick(), NEVER).collect(),
            Kind::Held(which) => self.held(which),
            Kind::Mix(0) => self.club(),
            Kind::Mix(1) => self.a_break(),
            Kind::Mix(_) => {
                let mut parts: Vec<_> = kicks(groove, self.kick(dice.pick(&[0, 2])), NEVER).collect();
                parts.extend(drums(groove, &mut dice, NEVER, 7.0));
                parts
            }
            Kind::NoisyMix => {
                let mut parts = Sound { kind: Kind::Mix(0), ..self }.club();
                let (shared, level) = (dice.from(0.2, 0.6), dice.from(0.04, 0.06));
                parts.push(Box::new(Hiss::new(self.noise(), shared, level, true)));
                parts
            }
            Kind::Voice => self.voice(groove, 0.25, 0.0),
            Kind::Noise => {
                vec![Box::new(Hiss::new(
                    self.seed,
                    dice.from(0.0, 0.5),
                    dice.from(0.2, 0.5),
                    dice.from(0.0, 1.0) > 0.5,
                ))]
            }
            Kind::Wide => {
                let hz = chord(&mut dice, 110.0);
                let other = chord(&mut dice, 300.0);
                let shared = [dice.hz(700.0, 900.0), dice.hz(1000.0, 1300.0)];
                let mut partials: Vec<(f64, [f64; 2], f64)> = Vec::new();
                partials.extend(hz.iter().map(|&hz| (hz, [0.1, 0.0], 0.0)));
                partials.extend(other.iter().map(|&hz| (hz, [0.0, 0.08], 0.0)));
                partials.extend(shared.map(|hz| (hz, [0.07, 0.07], dice.from(0.15, 0.27))));
                let hiss = Hiss::new(self.noise(), dice.from(0.4, 0.7), 0.25, true);
                vec![Box::new(Sides::turned(partials)), Box::new(hiss)]
            }
            Kind::Low => {
                let mut partials: Vec<(f64, [f64; 2], f64)> = Vec::new();
                for i in 0..4 {
                    let low = 45.0 + 38.0 * f64::from(i);
                    partials.push((dice.from(low, low + 14.0), [0.24, 0.0], 0.0));
                    partials.push((dice.from(low + 18.0, low + 34.0), [0.0, 0.24], 0.0));
                }
                vec![Box::new(Sides::turned(partials))]
            }
            Kind::UnderKick => {
                let mut parts: Vec<_> = kicks(groove, self.small_kick(), NEVER).collect();
                let levels: Vec<_> = self.followed().into_iter().zip([0.15, 0.12, 0.1]).collect();
                parts.push(notes(&mut dice, &levels, &[1.0], 0.2, Shape::Steady));
                parts
            }
            Kind::ThroughKicks => {
                let mut parts: Vec<_> = kicks(groove, self.small_kick(), NEVER).collect();
                let bass = [(self.followed()[0], 0.22)];
                parts.push(notes(&mut dice, &bass, &[1.0, 0.4, 0.25, 0.1], 0.02, Shape::Steady));
                parts
            }
            Kind::Stabs => {
                let (first, every, length) = self.stabs();
                let chords = (0..3).map(|_| chord(&mut dice, 180.0)).collect();
                let clock = Clock::new(first, every);
                let overtones = saw(dice.pick(&[2, 4, 6]));
                vec![Box::new(Notes {
                    length,
                    edge: 0.003,
                    hz: chords,
                    overtones,
                    level: 0.08,
                    ..Notes::new(clock, groove)
                })]
            }
        }
    }

    /// The kick of [`Kind::House`]. It is over before the beat is, counted from the start of the track.
    fn house_kick(self) -> KickShape {
        let mut dice = self.dice(35);
        let style = dice.pick(&[0, 1, 2]);
        let shape = KickShape::new(&mut dice, style, self.groove().room());
        KickShape { length: shape.length.min(0.2), ..shape }
    }

    fn held(self, which: u64) -> Vec<Box<dyn Part>> {
        let mut dice = self.dice(200 + which);
        let dice = &mut dice;
        match which {
            0 => {
                let bass = [(dice.hz(41.0, 73.0), 0.3)];
                let filter = Shape::Filter {
                    every: dice.from(2.5, 6.0),
                    low: dice.from(180.0, 400.0),
                    octaves: dice.from(1.5, 2.5),
                };
                vec![notes(dice, &bass, &saw(20), 0.08, filter)]
            }
            1 => {
                let bass = [(dice.hz(41.0, 73.0), 0.4)];
                let level = 0.4 * 10.0_f64.powf(dice.from(-45.0, -15.0) / 20.0);
                let over: Vec<_> = chord(dice, 200.0).into_iter().map(|hz| (hz, level)).collect();
                vec![
                    notes(dice, &bass, &[1.0, 0.1], 0.0, Shape::Steady),
                    notes(dice, &over, &[1.0], 0.1, Shape::Steady),
                ]
            }
            2 => {
                let two = [(dice.hz(42.0, 90.0), 0.3), (dice.hz(300.0, 1200.0), 0.15)];
                vec![notes(dice, &two, &[1.0], 0.1, Shape::Steady)]
            }
            3 => {
                let four = [
                    (dice.hz(41.0, 62.0), 0.25),
                    (dice.hz(150.0, 250.0), 0.12),
                    (dice.hz(500.0, 900.0), 0.1),
                    (dice.hz(1700.0, 3000.0), 0.05),
                ];
                vec![notes(dice, &four, &[1.0], 0.1, Shape::Steady)]
            }
            4 => {
                let note = [(dice.hz(150.0, 480.0), 0.25)];
                let shape = Shape::Vibrato { hz: dice.from(4.5, 7.0), cents: dice.from(20.0, 60.0) };
                vec![notes(dice, &note, &saw(8), 0.08, shape)]
            }
            PAD => {
                let mut partials = Vec::new();
                for (i, hz) in chord(dice, 260.0).into_iter().take(3).enumerate() {
                    partials.push((hz, 0.1, [0.31 * i as f64; 2]));
                    partials.push((hz + dice.from(1.8, 3.2), 0.05, [0.17 * i as f64; 2]));
                }
                let hiss = Hiss::new(self.noise(), 0.3, dice.from(0.01, 0.03), true);
                vec![Box::new(Held::new(partials, Shape::Steady)), Box::new(hiss)]
            }
            6 => {
                // Two groups take turns. Each starts and stops so slowly that they cross.
                let every = dice.from(1.6, 2.2);
                let (hz, cents) = (dice.from(4.8, 6.2), dice.from(8.0, 20.0));
                let base = dice.hz(190.0, 330.0);
                let string = |i: usize| -> Box<dyn Part> {
                    let two = [vec![base, base * 1.5], vec![base * 4.0 / 3.0, base * 5.0 / 3.0]];
                    let clock = Clock::new(-0.3 + 0.5 * every * i as f64, every);
                    Box::new(Notes {
                        length: 0.8 * every,
                        edge: 0.28 * every,
                        hz: vec![two[i].clone()],
                        overtones: saw(6),
                        wide: 0.1,
                        tremble: (hz, cents),
                        level: 0.12,
                        ..Notes::new(clock, self.groove())
                    })
                };
                vec![string(0), string(1)]
            }
            7 => {
                let all: Vec<_> = chord(dice, 130.0).into_iter().map(|hz| (hz, 0.1)).collect();
                vec![notes(dice, &all, &[1.0, 0.5, 0.35, 0.2, 0.1], 0.12, Shape::Steady)]
            }
            SIDE_CHAIN => {
                let groove = self.groove();
                let bass = [(dice.hz(42.0, 70.0), 0.25)];
                let mut parts: Vec<_> = kicks(groove, self.small_kick(), NEVER).collect();
                parts.push(notes(dice, &bass, &saw(6), 0.03, Shape::Ducked(groove)));
                parts
            }
            _ => {
                let side = |hz: Vec<f64>, levels: [f64; 2]| hz.into_iter().map(move |hz| (hz, levels, 0.0));
                let mut partials: Vec<_> = side(chord(dice, 110.0), [0.12, 0.0]).collect();
                partials.extend(side(chord(dice, 420.0), [0.0, 0.1]));
                vec![Box::new(Sides::turned(partials))]
            }
        }
    }

    /// A sung melody. Some notes begin with an "s" and some with a "t".
    fn voice(self, groove: Groove, level: f64, duck: f64) -> Vec<Box<dyn Part>> {
        let mut dice = self.dice(50);
        // The overtones that make a vowel: ah, oh, eh and ee.
        let vowels =
            [(700.0, 1200.0, 2600.0), (450.0, 850.0, 2500.0), (550.0, 1800.0, 2500.0), (300.0, 2200.0, 2900.0)];
        let (one, two, three) = dice.pick(&vowels);
        let base = dice.hz(130.0, 330.0);
        let sung = |hz: f64| {
            let near = |middle: f64, level: f64| level / (1.0 + ((hz - middle) / 150.0).powi(2));
            near(one, 1.0) + near(two, 0.5) + near(three, 0.25) + 0.05
        };
        let every = dice.from(1.5, 2.5) * groove.beat;
        let start = groove.first + dice.from(0.1, 0.4);
        let steps = [0.0, dice.pick(&[2.0, 3.0, 5.0]), dice.pick(&[-2.0, 7.0, 4.0])];
        let melody = Notes {
            length: 0.8 * every,
            edge: 0.03,
            hz: steps.iter().map(|&step| vec![up(base, step)]).collect(),
            overtones: (1..=18).map(|i| sung(1.05 * base * f64::from(i))).collect(),
            tremble: (dice.from(4.8, 6.8), dice.from(20.0, 50.0)),
            slide: dice.from(50.0, 250.0),
            duck,
            level,
            ..Notes::new(Clock::new(start, every), groove)
        };
        let consonant = |at: f64, hz: f64, rise: f64, fall: f64, length: f64| -> Box<dyn Part> {
            Box::new(Cluster {
                clock: Clock::new(start + at, 2.0 * every),
                hz: ladder(hz, 1.17, 8),
                bursts: vec![(0.0, fall)],
                rise,
                length,
                level: 0.12 * level,
                sung: true,
                silent: NEVER,
            })
        };
        vec![
            Box::new(melody),
            consonant(-0.09, dice.from(3800.0, 4800.0), 0.03, 0.06, 0.11),
            consonant(every - 0.012, dice.from(2200.0, 3200.0), 0.001, 0.008, 0.04),
        ]
    }

    /// Kicks, drums, a bass line, a chord and a voice.
    fn club(self) -> Vec<Box<dyn Part>> {
        let mut dice = self.dice(60);
        let groove = self.groove();
        let mut parts: Vec<_> = kicks(groove, self.kick(dice.pick(&[0, 2])), NEVER).collect();
        parts.extend(drums(groove, &mut dice, NEVER, 7.0));
        parts.extend(self.tune(&mut dice, groove, 0.8));
        parts.extend(self.voice(groove, 0.07, 0.3));
        parts
    }

    /// A bass line and chords in the same key.
    fn tune(self, dice: &mut Dice, groove: Groove, duck: f64) -> Vec<Box<dyn Part>> {
        let root = dice.hz(41.0, 73.0);
        let steps: [&[f64]; 4] =
            [&[0.0, 0.0, 3.0, -2.0], &[0.0, 7.0, 5.0], &[0.0, 12.0, 0.0, 10.0, 7.0], &[0.0, 0.0, 0.0, 5.0, 3.0]];
        let line = dice.pick(&steps).iter().map(|&step| vec![up(root, step)]).collect();
        let every = dice.pick(&[0.5, 0.75, 1.0]) * groove.beat;
        // Between the kicks, with them, or just after them.
        let late = dice.pick(&[0.5 * groove.beat, 0.0, 0.02]);
        let bass = Notes {
            length: 0.85 * every,
            edge: 0.006,
            hz: line,
            overtones: saw(dice.pick(&[3, 6, 10])),
            duck,
            level: 0.14,
            ..Notes::new(Clock::new(groove.first + late, every), groove)
        };
        let base = up(root, 24.0);
        let kind = dice.pick(&CHORDS);
        let chord = |down: f64| kind.iter().map(|&semitones| up(base, semitones - down)).collect::<Vec<_>>();
        let chords = Notes {
            length: 4.0 * groove.beat,
            edge: dice.from(0.01, 0.2),
            hz: vec![chord(0.0), chord(dice.pick(&[2.0, 4.0, 5.0]))],
            overtones: vec![1.0, 0.3, 0.2],
            wide: dice.from(0.05, 0.2),
            duck,
            level: 0.04,
            ..Notes::new(Clock::new(groove.first, 4.0 * groove.beat), groove)
        };
        vec![Box::new(bass), Box::new(chords)]
    }

    /// The drums stop, the rest goes on, and a roll brings the drums back.
    fn a_break(self) -> Vec<Box<dyn Part>> {
        let mut dice = self.dice(61);
        let groove = self.groove();
        let from = groove.first + 3.5 * groove.beat;
        let back = groove.first + 8.0 * groove.beat;
        let silent = (from, back - 0.01);
        let mut parts: Vec<_> = kicks(groove, self.kick(dice.pick(&[0, 2])), silent).collect();
        parts.extend(drums(groove, &mut dice, silent, 7.0));
        parts.extend(self.held(6));
        parts.extend(self.tune(&mut dice, groove, 0.0));
        parts.extend(self.voice(groove, 0.1, 0.0));
        parts
    }
}
