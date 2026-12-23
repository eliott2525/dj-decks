//! Key lock: a driver that plays a [`Stretch`] as the deck will, test sounds that we can also calculate directly at
//! another tempo, and the measures that compare the two. What each measure means for the ear, with sources, is in
//! `engine/notes/03-key-lock-measures.md`.
//!
//! Places are in material frames, moments in output frames.

pub mod exam;
pub mod second;

use super::fft::{Complex, fft_in_place};
use crate::tracks::{KICK_DURATION, kick_sample};
use deck_core::{Frame, LOOP_MS, SILENCE, Stretch, blend, frames_in};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

// ---------------------------------------------------------------------------------------------------------------------
// The driver

/// Which place of the material belongs to each output frame.
pub enum Ride {
    Steady { start: f64, speed: f64 },
    Moving { places: Vec<f64>, first: f64, last: f64 },
}

impl Ride {
    /// `percent` is the tempo: 0 is normal speed, 8 is 8% faster.
    pub fn steady(start: f64, percent: f64) -> Self {
        Self::Steady { start, speed: 1.0 + percent / 100.0 }
    }

    /// A tempo that changes. `percent` gives it for a moment in seconds. After `frames` frames it stays as it is.
    pub fn moving(start: f64, rate: u32, frames: usize, percent: impl Fn(f64) -> f64) -> Self {
        let speed = |n: usize| 1.0 + percent(n as f64 / f64::from(rate)) / 100.0;
        let mut place = start;
        let places = (0..=frames)
            .map(|n| {
                let here = place;
                place += speed(n);
                here
            })
            .collect();
        Self::Moving { places, first: speed(0), last: speed(frames) }
    }

    /// The place that belongs to an output frame. Before frame 0, the tempo is the first one.
    pub fn place(&self, out: i64) -> f64 {
        match self {
            Self::Steady { start, speed } => start + out as f64 * speed,
            Self::Moving { places, first, last } => {
                let end = places.len() as i64 - 1;
                if out < 0 {
                    places[0] + out as f64 * first
                } else if out > end {
                    places[end as usize] + (out - end) as f64 * last
                } else {
                    places[out as usize]
                }
            }
        }
    }

    /// The moment when a place sounds, if it is within the first `frames` output frames.
    pub fn when(&self, place: f64, frames: usize) -> Option<f64> {
        let (mut low, mut high) = (0, frames as i64);
        if place < self.place(low) || place >= self.place(high) {
            return None;
        }
        while high - low > 1 {
            let middle = low.midpoint(high);
            if self.place(middle) <= place { low = middle } else { high = middle }
        }
        let (a, b) = (self.place(low), self.place(high));
        Some(low as f64 + (place - a) / (b - a))
    }
}

/// Where the driver reads the track.
pub trait Material {
    /// The frames from place `first` on. Silence where there is no track.
    fn read(&self, first: i64, out: &mut [Frame]);
}

fn at(track: &[Frame], place: i64) -> Frame {
    usize::try_from(place).ok().and_then(|i| track.get(i)).copied().unwrap_or(SILENCE)
}

impl Material for Vec<Frame> {
    fn read(&self, first: i64, out: &mut [Frame]) {
        for (i, frame) in out.iter_mut().enumerate() {
            *frame = at(self, first + i as i64);
        }
    }
}

/// A piece that comes again and again, for a track of any length.
pub struct Again<'a>(pub &'a [Frame]);

impl Material for Again<'_> {
    fn read(&self, first: i64, out: &mut [Frame]) {
        for (i, frame) in out.iter_mut().enumerate() {
            *frame = self.0[(first + i as i64).rem_euclid(self.0.len() as i64) as usize];
        }
    }
}

/// A loop, with its laps already joined as rules 30 and 31 of the spec say. Its places are straight: they go on as if
/// the loop had never jumped.
pub struct Laps<'a> {
    track: &'a [Frame],
    shape: Loop,
    blend: Box<[[f32; 2]]>,
}

/// Where a loop starts, and how long it is. The length can have a fraction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loop {
    pub start: i64,
    pub length: f64,
}

impl Loop {
    /// How far lap `k` lies behind the straight place.
    fn back(self, lap: i64) -> i64 {
        (lap as f64 * self.length + 0.5).floor() as i64
    }

    /// The last lap that has begun at a straight place.
    fn lap(self, straight: f64) -> i64 {
        let mut lap = ((straight - self.start as f64) / self.length).floor().max(0.0) as i64;
        while (self.start + self.back(lap + 1)) as f64 <= straight {
            lap += 1;
        }
        while lap > 0 && (self.start + self.back(lap)) as f64 > straight {
            lap -= 1;
        }
        lap
    }

    /// The place of the track that sounds at a straight place.
    pub fn fold(self, straight: f64) -> f64 {
        straight - self.back(self.lap(straight)) as f64
    }

    /// The straight place where each lap begins, from the second lap on.
    pub fn joins(self) -> impl Iterator<Item = f64> {
        (1..).map(move |lap| (self.start + self.back(lap)) as f64)
    }
}

impl<'a> Laps<'a> {
    pub fn new(track: &'a [Frame], rate: u32, shape: Loop) -> Self {
        let frames = frames_in(LOOP_MS, rate).min((shape.length / 2.0) as u64);
        Self { track, shape, blend: blend(frames as usize) }
    }
}

impl Material for Laps<'_> {
    fn read(&self, first: i64, out: &mut [Frame]) {
        for (i, frame) in out.iter_mut().enumerate() {
            let straight = first + i as i64;
            let lap = self.shape.lap(straight as f64);
            let old = at(self.track, straight - self.shape.back(lap));
            let join = self.shape.start + self.shape.back(lap + 1);
            let into = straight - (join - self.blend.len() as i64);
            *frame = match usize::try_from(into).ok().and_then(|i| self.blend.get(i)) {
                Some([down, up]) => {
                    let new = at(self.track, straight - self.shape.back(lap + 1));
                    [old[0] * down + new[0] * up, old[1] * down + new[1] * up]
                }
                None => old,
            };
        }
    }
}

/// Plays a material through a grain machine, as the deck does.
pub struct Driver<'a> {
    machine: &'a mut dyn Stretch,
    material: &'a dyn Material,
    ride: &'a Ride,
    /// The output frame in the middle of the next grain.
    middle: i64,
    /// The place of the grain before, once there is one.
    before: Option<i64>,
    around: Vec<Frame>,
    out: Vec<Frame>,
}

impl<'a> Driver<'a> {
    /// Begins a new sound. The lead grains are made here, so the first [`Driver::next`] starts at output frame 0.
    pub fn new(machine: &'a mut dyn Stretch, material: &'a dyn Material, ride: &'a Ride) -> Self {
        machine.begin();
        let (hop, lead) = (machine.hop(), machine.lead());
        let middle = machine.behind() as i64 - (lead * hop) as i64;
        let around = vec![SILENCE; 2 * machine.reach()];
        let mut driver = Self { machine, material, ride, middle, before: None, around, out: vec![SILENCE; hop] };
        for _ in 0..lead {
            driver.next(&mut |grain| grain());
        }
        driver
    }

    /// Makes the next `hop()` frames. `call` runs the grain machine, and can time it or watch its memory.
    pub fn next(&mut self, call: &mut dyn FnMut(&mut dyn FnMut())) -> &[Frame] {
        let hop = self.machine.hop();
        // The exact place is rounded for each grain by itself, so no error adds up.
        let place = self.ride.place(self.middle).round() as i64;
        let moved = self.before.map_or(hop, |before| (place - before).clamp(0, 2 * hop as i64) as usize);
        self.material.read(place - self.machine.reach() as i64, &mut self.around);
        // The interface allows any content here, so a machine that adds to it instead of writing is caught.
        self.out.fill([0.7, -0.7]);
        call(&mut || self.machine.grain(&self.around, moved, &mut self.out));
        self.before = Some(place);
        self.middle += hop as i64;
        &self.out
    }
}

/// The first `frames` output frames of a ride.
pub fn play(machine: &mut dyn Stretch, material: &dyn Material, ride: &Ride, frames: usize) -> Vec<Frame> {
    let mut driver = Driver::new(machine, material, ride);
    let mut sound = Vec::with_capacity(frames);
    while sound.len() < frames {
        let made = driver.next(&mut |grain| grain());
        sound.extend_from_slice(&made[..made.len().min(frames - sound.len())]);
    }
    sound
}

/// The time of each grain in nanoseconds, the fastest of `runs` runs, so other work on the machine counts little.
pub fn grain_times(
    machine: &mut dyn Stretch,
    material: &dyn Material,
    ride: &Ride,
    grains: usize,
    runs: usize,
) -> Vec<u64> {
    let mut best = vec![u64::MAX; grains];
    for _ in 0..runs {
        let mut driver = Driver::new(machine, material, ride);
        for best in &mut best {
            driver.next(&mut |grain| {
                let start = std::time::Instant::now();
                grain();
                *best = (*best).min(start.elapsed().as_nanos() as u64);
            });
        }
    }
    best
}

/// The same places read without key lock: the pitch follows the tempo, as on a record player.
pub fn without_key_lock(material: &dyn Material, ride: &Ride, frames: usize) -> Vec<Frame> {
    const HALF: i64 = 32;
    let turn = |angle: f64| Complex::new(angle.cos(), angle.sin());
    let mut around = vec![SILENCE; 2 * HALF as usize];
    (0..frames as i64)
        .map(|n| {
            let place = ride.place(n);
            let first = place.floor() as i64 - HALF + 1;
            material.read(first, &mut around);
            // Above normal speed, notes that would end up over half the rate are taken out first.
            let cut = 0.97 * (1.0 / (ride.place(n + 1) - place)).min(1.0);
            // A sine and a cosine that turn a bit further for each frame, because calculating them each time is slow.
            let from = first as f64 - place;
            let mut wave = turn(PI * cut * from);
            let mut window = turn(PI * from / HALF as f64);
            let (wave_step, window_step) = (turn(PI * cut), turn(PI / HALF as f64));
            let mut sum = [0.0; 2];
            for (i, frame) in around.iter().enumerate() {
                let x = from + i as f64;
                let sinc = if x.abs() < 1e-9 { cut } else { wave.im / (PI * x) };
                let weight = sinc * (0.5 + 0.5 * window.re);
                sum[0] += weight * f64::from(frame[0]);
                sum[1] += weight * f64::from(frame[1]);
                wave = wave.mul(wave_step);
                window = window.mul(window_step);
            }
            sum.map(|side| side as f32)
        })
        .collect()
}

/// The simplest grain machine: plain windows that overlap. At normal speed it gives the material back. At any other, the
/// windows don't fit together: notes buzz and get out of tune, and kicks get soft. It is here to prove that the measures hear it.
pub struct Windows {
    window: Vec<f32>,
    sum: Vec<Frame>,
    hop: usize,
}

impl Windows {
    pub fn new(rate: u32) -> Self {
        let hop = if rate > 50_000 { 512 } else { 256 };
        let size = 4 * hop;
        // Four of them overlap and add up to 2.
        let window = (0..size).map(|i| (0.25 - 0.25 * (TAU * i as f64 / size as f64).cos()) as f32).collect();
        Self { window, sum: vec![SILENCE; size], hop }
    }
}

impl Stretch for Windows {
    fn hop(&self) -> usize {
        self.hop
    }

    fn reach(&self) -> usize {
        2 * self.hop
    }

    fn behind(&self) -> usize {
        2 * self.hop
    }

    fn lead(&self) -> usize {
        3
    }

    fn begin(&mut self) {
        self.sum.fill(SILENCE);
    }

    fn grain(&mut self, material: &[Frame], _moved: usize, out: &mut [Frame]) {
        for ((sum, frame), weight) in self.sum.iter_mut().zip(material).zip(&self.window) {
            sum[0] += frame[0] * weight;
            sum[1] += frame[1] * weight;
        }
        out.copy_from_slice(&self.sum[..self.hop]);
        self.sum.copy_within(self.hop.., 0);
        let kept = self.sum.len() - self.hop;
        self.sum[kept..].fill(SILENCE);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The test sounds

/// Seconds from one kick to the next: 124 beats a minute.
pub const BEAT: f64 = 60.0 / 124.0;
/// The first kick, in seconds.
pub const FIRST: f64 = 0.25;
/// Every partial of the held sounds is a multiple of this, so their level over a few periods of it never moves.
pub const COMMON_HZ: f64 = 27.5;

/// A sound that we can write directly at any tempo. Its notes keep their pitch, and everything that happens over time
/// (beats, fades, vibrato) follows the tempo. That is what a perfect key lock gives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Piece {
    /// A kick on every beat, and silence between them.
    Kicks,
    /// The same kicks over a held bass and chord, which have nothing above 700 Hz.
    KicksInMusic,
    /// One pure note. Right is a quarter of a turn behind left.
    Note(f64),
    /// A held bass of 55 Hz with its overtones.
    Bass,
    /// Two low notes held together, a fifth apart: 55 and 82.5 Hz.
    Fifth,
    /// A held chord of four notes from 220 Hz on.
    Chord,
    /// Noise, not the same on both sides.
    Noise,
    /// A wide sound: notes that are turned between left and right, and noise that is partly the same on both sides.
    Wide,
    /// A sung note that slides and trembles.
    Voice,
    /// Kick, bass, chord, hi-hat and voice. The kick pushes the others down (side-chain).
    Mix,
    /// The same mix with a steady noise over it, as shakers and cymbals give. Its level hardly depends on how long each
    /// drum is, so it can be compared to a tenth of a dB.
    NoisyMix,
    /// Low notes only. What appears above 3 kHz was made by the machine.
    Low,
    /// A bass of 55 Hz with many overtones, and a filter that opens and closes slowly.
    FilterBass,
    /// A bass note with a chord over it that is this much quieter, in dB.
    BassAndChord(f64),
    /// Two and four notes at once, from different octaves.
    TwoNotes,
    FourNotes,
    /// A note whose pitch trembles.
    Vibrato,
    /// A chord where each note is played twice, a little out of tune, so it beats slowly by itself.
    Pad,
    /// A held bass under a kick that pushes it down (side-chain).
    BassUnderKick,
    /// Three held notes above the kick, which hides nothing of them.
    UnderKick,
    /// One bass note that runs through every kick, at the same level.
    ThroughKicks,
    /// Short chords that start and stop sharply, with silence between them.
    Stabs,
    /// A sound that is chosen by a seed.
    Exam(exam::Sound),
}

/// Two sounds that differ in a way that nobody hears. Both are perfect, so a measure must accept both.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Taste {
    /// Kicks and hats keep their own length at every tempo. If not, they get longer or shorter with the track.
    pub whole_drums: bool,
    /// How far each held note is turned, in turns.
    pub turn: f64,
    /// How far the partials of held notes are turned against each other. The ear hears next to nothing of it.
    pub apart: f64,
    /// Another noise of the same kind.
    pub noise: u64,
}
/// One moment of a sound that is being written.
struct Now {
    /// The place in the track, in seconds.
    track: f64,
    /// How much of the track passes in one second.
    speed: f64,
    /// Seconds between two frames.
    step: f64,
    /// Seconds of sound since the place 0, at the speed of the ride.
    sound: f64,
    taste: Taste,
}

trait Part {
    fn next(&mut self, now: &Now) -> [f64; 2];
}

/// One partial of a note that never stops.
struct Partial {
    hz: f64,
    level: f64,
    /// The turn of left and of right, as a cosine and a sine.
    sides: [Complex; 2],
    /// Where its wave is now. It is turned a bit further for each frame, because calculating it each time is slow.
    wave: Option<(Complex, Complex)>,
}

/// What happens to held notes over time.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Steady,
    /// A filter that opens by some octaves and closes again, once in `every` seconds.
    Filter {
        every: f64,
        low: f64,
        octaves: f64,
    },
    /// The pitch trembles some times a second, by some hundredths of a semitone.
    Vibrato {
        hz: f64,
        cents: f64,
    },
    /// The kick pushes them down.
    Ducked(Groove),
}

/// Notes that never stop.
struct Held {
    partials: Vec<Partial>,
    shape: Shape,
}

/// A wave after this many turns.
fn turn(turns: f64) -> Complex {
    Complex::new((TAU * turns).cos(), (TAU * turns).sin())
}

impl Held {
    fn new(partials: impl IntoIterator<Item = (f64, f64, [f64; 2])>, shape: Shape) -> Self {
        let partial =
            |(hz, level, turns): (f64, f64, [f64; 2])| Partial { hz, level, sides: turns.map(turn), wave: None };
        Self { partials: partials.into_iter().map(partial).collect(), shape }
    }
}

impl Part for Held {
    fn next(&mut self, now: &Now) -> [f64; 2] {
        let (mut all, mut open, mut faster) = (1.0, None, None);
        match self.shape {
            Shape::Steady => {}
            Shape::Filter { every, low, octaves } => {
                open = Some(low * 2.0_f64.powf(octaves * (0.5 - 0.5 * (TAU * now.track / every).cos())));
            }
            Shape::Vibrato { hz, cents } => {
                faster = Some(2.0_f64.powf(cents / 1200.0 * (TAU * hz * now.track).sin()));
            }
            Shape::Ducked(groove) => all = 1.0 - 0.9 * groove.pushed(now.track),
        }
        let mut sum = [0.0; 2];
        for (i, partial) in self.partials.iter_mut().enumerate() {
            let hz = partial.hz;
            let (wave, step) = partial.wave.get_or_insert_with(|| {
                // Numbers that don't fit together, so no two partials are turned alike.
                let own = now.taste.turn + now.taste.apart * (0.618 * (i + 1) as f64).fract();
                (turn(hz * now.sound + own), turn(hz * now.step))
            });
            let volume = all * partial.level / open.map_or(1.0, |open| (1.0 + (hz / open).powi(4)).sqrt());
            for (sum, side) in sum.iter_mut().zip(partial.sides) {
                *sum += volume * wave.mul(side).im;
            }
            let step = faster.map_or(*step, |faster| turn(hz * now.step * faster));
            *wave = wave.mul(step);
        }
        sum
    }
}

/// When the kicks of a track come.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Groove {
    /// The first one, in seconds.
    pub first: f64,
    /// Seconds from one beat to the next.
    pub beat: f64,
    /// After this many beats, the kicks come again in the same way.
    bar: f64,
    /// The kicks of one bar, in beats after its start. The first one is 0.
    kicks: &'static [f64],
}

impl Groove {
    const PLAIN: Self = Self { first: FIRST, beat: BEAT, bar: 1.0, kicks: &[0.0] };

    /// Seconds since the last kick at this moment of the track.
    fn since_kick(self, track: f64) -> f64 {
        let place = ((track - self.first) / self.beat).rem_euclid(self.bar);
        let last = self.kicks.iter().rev().find(|&&kick| kick <= place).copied().unwrap_or(0.0);
        (place - last) * self.beat
    }

    /// How far the kick pushes the others down: 0 not at all, 1 as far as it can.
    fn pushed(self, track: f64) -> f64 {
        let since_kick = self.since_kick(track);
        smooth(since_kick / 0.003) * (1.0 - smooth(since_kick / 0.25))
    }

    /// The shortest time from one kick to the next, in seconds.
    fn room(self) -> f64 {
        let next = self.kicks.iter().skip(1).copied().chain([self.bar]);
        self.kicks.iter().zip(next).map(|(kick, next)| next - kick).fold(f64::INFINITY, f64::min) * self.beat
    }

    /// Something that starts `at` beats after the start of a bar, again after each `bar` beats.
    fn clock(self, at: f64, bar: f64) -> Clock {
        Clock::new(self.first + at * self.beat, bar * self.beat)
    }

    /// The places of the kicks in the first `frames` frames.
    pub fn starts(self, rate: u32, frames: usize) -> Vec<f64> {
        let place = move |kick: f64| (self.first + kick * self.beat) * f64::from(rate);
        let bars = (0..).flat_map(|bar| self.kicks.iter().map(move |kick| f64::from(bar) * self.bar + kick));
        bars.map(place).take_while(|&place| place < frames as f64).collect()
    }
}

fn held(common: f64, partials: &[(f64, f64)], level: f64) -> Box<dyn Part> {
    // Different turns, so the peaks don't add up, and left and right differ.
    let turns = |i: usize| [0.13 + 0.381 * i as f64, 0.31 + 0.217 * i as f64];
    let partials = partials.iter().enumerate().map(|(i, &(n, a))| (n * common, a * level, turns(i)));
    Box::new(Held::new(partials, Shape::Steady))
}

/// Notes with their overtones, each a bit different in level: what lies between a pure note and music.
fn shaped(notes: &[(f64, f64)], overtones: &[f64], shape: Shape) -> Box<dyn Part> {
    let all = notes.iter().flat_map(|&(hz, level)| {
        overtones.iter().enumerate().map(move |(i, overtone)| (hz * (i + 1) as f64, level * overtone))
    });
    let turned = |(i, (hz, level)): (usize, (f64, f64))| {
        let start = 0.13 + 0.381 * i as f64;
        (hz, level, [start, start + 0.08])
    };
    Box::new(Held::new(all.enumerate().map(turned), shape))
}

const BASS: [(f64, f64); 8] =
    [(2.0, 1.0), (4.0, 0.6), (6.0, 0.4), (8.0, 0.25), (10.0, 0.15), (12.0, 0.1), (14.0, 0.06), (16.0, 0.04)];
const FIFTH: [(f64, f64); 5] = [(2.0, 1.0), (3.0, 0.8), (4.0, 0.3), (6.0, 0.3), (9.0, 0.1)];
const CHORD: [(f64, f64); 8] =
    [(8.0, 1.0), (10.0, 0.9), (12.0, 0.8), (15.0, 0.7), (20.0, 0.2), (24.0, 0.2), (30.0, 0.15), (48.0, 0.1)];

/// Finds when something that comes again and again started last, and counts the time since, in the track and in sound.
struct Clock {
    first: f64,
    every: f64,
    count: i64,
    track: f64,
    sound: f64,
}

impl Clock {
    fn new(first: f64, every: f64) -> Self {
        Self { first, every, count: i64::MIN, track: 0.0, sound: 0.0 }
    }

    /// Says whether it has just started again. In a loop it also starts again when the track jumps back.
    fn next(&mut self, now: &Now) -> bool {
        let count = ((now.track - self.first) / self.every).floor() as i64;
        let since = now.track - self.first - count as f64 * self.every;
        let new = count != self.count || since < self.track;
        self.sound = if new { since / now.speed } else { self.sound + now.step };
        self.count = count;
        self.track = since;
        new && count >= 0
    }

    /// The time that a drum follows.
    fn drum(&self, now: &Now) -> f64 {
        if now.taste.whole_drums { self.sound } else { self.track }
    }
}

/// How many turns the kick of [`crate::tracks::kicks`] has made after `t` seconds: the body of each side, then the click.
fn kick_turns(t: f64) -> [[f64; 2]; 2] {
    let body = |low: f64, high: f64, fall: f64| low * t + (high - low) * fall * (1.0 - (-t / fall).exp());
    [[body(50.0, 180.0, 0.022), body(55.0, 165.0, 0.025)], [2200.0 * t, 2750.0 * t]]
}

/// The kick of [`crate::tracks::kicks`]. At another tempo it gets longer or shorter, and keeps its pitch.
struct Kicks {
    clock: Clock,
    turns: [[f64; 2]; 2],
    before: f64,
    level: f64,
}

impl Kicks {
    fn boxed(level: f64) -> Box<dyn Part> {
        Box::new(Self { clock: Clock::new(FIRST, BEAT), turns: [[0.0; 2]; 2], before: 0.0, level })
    }
}

impl Part for Kicks {
    fn next(&mut self, now: &Now) -> [f64; 2] {
        if self.clock.next(now) {
            self.turns = [[0.0; 2]; 2];
            self.before = 0.0;
        }
        if self.clock.count < 0 {
            return [0.0; 2];
        }
        let t = self.clock.drum(now);
        if t >= KICK_DURATION {
            return [0.0; 2];
        }
        if now.taste.whole_drums || now.speed == 1.0 {
            return kick_sample(t).map(|side| self.level * side);
        }
        let (new, old) = (kick_turns(t), kick_turns(self.before));
        self.before = t;
        for (turns, (new, old)) in self.turns.iter_mut().zip(new.iter().zip(&old)) {
            for (turns, (new, old)) in turns.iter_mut().zip(new.iter().zip(old)) {
                *turns += (new - old) / now.speed;
            }
        }
        let attack = if t < 0.0005 { 0.5 - 0.5 * (PI * t / 0.0005).cos() } else { 1.0 };
        let left = (KICK_DURATION - t).min(0.020);
        let window = self.level * attack * (0.5 - 0.5 * (PI * left / 0.020).cos());
        let side = |i: usize, body: f64, click: f64| {
            let body = 0.68 * (-t / body).exp() * (TAU * self.turns[0][i]).sin();
            window * (body + 0.25 * (-t / click).exp() * (TAU * self.turns[1][i]).sin())
        };
        [side(0, 0.036, 0.0025), side(1, 0.038, 0.0022)]
    }
}

/// Notes that start again and again, each with its own pitch.
struct Notes {
    clock: Clock,
    /// How long each one lasts, and how long it rises and falls, in seconds of the track.
    length: f64,
    edge: f64,
    /// The notes of each start, in turn.
    hz: Vec<Vec<f64>>,
    /// The level of each overtone.
    overtones: Vec<f64>,
    /// How far right is turned from left.
    wide: f64,
    /// How often a second the pitch trembles, and how far, in hundredths of a semitone.
    tremble: (f64, f64),
    /// How far the pitch slides up at the start.
    slide: f64,
    /// How much the kick pushes it down: 0 not at all, 1 to silence.
    duck: f64,
    groove: Groove,
    level: f64,
    /// Seconds of sound since the start, stretched where the pitch is higher.
    turns: f64,
}

impl Notes {
    fn new(clock: Clock, groove: Groove) -> Self {
        Self {
            clock,
            length: 0.0,
            edge: 0.0,
            hz: Vec::new(),
            overtones: Vec::new(),
            wide: 0.0,
            tremble: (0.0, 0.0),
            slide: 0.0,
            duck: 0.0,
            groove,
            level: 0.0,
            turns: 0.0,
        }
    }
}

/// A smooth way from 0 to 1.
fn smooth(x: f64) -> f64 {
    0.5 - 0.5 * (PI * x.clamp(0.0, 1.0)).cos()
}

impl Part for Notes {
    fn next(&mut self, now: &Now) -> [f64; 2] {
        let new = self.clock.next(now);
        let t = self.clock.track;
        let (often, far) = self.tremble;
        let cents = far * (TAU * often * t).sin() * smooth(t / 0.3) - self.slide * (1.0 - smooth(t / 0.12));
        let faster = 2.0_f64.powf(cents / 1200.0);
        self.turns = if new { self.clock.sound * faster } else { self.turns + now.step * faster };
        if self.clock.count < 0 || t >= self.length {
            return [0.0; 2];
        }
        let volume = self.level
            * smooth(t / self.edge)
            * smooth((self.length - t) / self.edge)
            * (1.0 - self.duck * self.groove.pushed(now.track));
        let mut sum = [0.0; 2];
        for hz in &self.hz[self.clock.count as usize % self.hz.len()] {
            for (i, overtone) in self.overtones.iter().enumerate() {
                let turns = hz * (i + 1) as f64 * self.turns;
                sum[0] += overtone * (TAU * (turns + now.taste.turn)).sin();
                sum[1] += overtone * (TAU * (turns + now.taste.turn - self.wide)).sin();
            }
        }
        sum.map(|side| side * volume)
    }
}

/// A closed hi-hat between the beats: six high notes that don't fit together. Each has a critical band for itself.
struct Hats(Clock);

impl Part for Hats {
    fn next(&mut self, now: &Now) -> [f64; 2] {
        self.0.next(now);
        let t = self.0.drum(now);
        if self.0.count < 0 || t > 0.15 {
            return [0.0; 2];
        }
        let volume = 0.03 * smooth(t / 0.0004) * (-t / 0.03).exp();
        let mut sum = [0.0; 2];
        for (i, hz) in [5130.0, 6340.0, 7890.0, 9710.0, 11_900.0, 14_600.0].into_iter().enumerate() {
            let turns = hz * self.0.sound + 0.29 * i as f64;
            sum[0] += (TAU * turns).sin();
            sum[1] += (TAU * (turns + 0.11 * i as f64)).sin();
        }
        sum.map(|side| side * volume)
    }
}

/// Noise that is the same each time. `shared` is the part that left and right have in common.
struct Hiss {
    count: u64,
    shared: f64,
    level: f64,
    /// Takes away what is below 500 Hz.
    low: [f64; 2],
    cut: bool,
}

impl Hiss {
    /// `seed` has 40 bits at most.
    fn new(seed: u64, shared: f64, level: f64, cut: bool) -> Self {
        Self { count: seed, shared, level, low: [0.0; 2], cut }
    }
}

/// A number between -1 and 1 that depends only on `n`.
fn scatter(n: u64) -> f64 {
    let mut z = n.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

impl Part for Hiss {
    fn next(&mut self, now: &Now) -> [f64; 2] {
        let count = 3 * (self.count + (now.taste.noise << 42));
        let both = scatter(count + 1);
        let mut sides = [scatter(count + 2), scatter(count + 3)];
        self.count += 1;
        for (side, low) in sides.iter_mut().zip(&mut self.low) {
            *side = self.level * (self.shared.sqrt() * both + (1.0 - self.shared).sqrt() * *side);
            *low += (1.0 - (-TAU * 500.0 * now.step).exp()) * (*side - *low);
            if self.cut {
                *side -= *low;
            }
        }
        sides
    }
}

impl Piece {
    fn parts(self) -> Vec<Box<dyn Part>> {
        let hiss = |shared, level, cut| -> Box<dyn Part> { Box::new(Hiss::new(0, shared, level, cut)) };
        let voice = |level, duck| -> Box<dyn Part> {
            // The overtones are loud where a sung "ah" has them: around 700, 1200 and 2600 Hz.
            let sung = |hz: f64| {
                [(700.0, 1.0), (1200.0, 0.5), (2600.0, 0.2)]
                    .iter()
                    .map(|(middle, level)| level / (1.0 + ((hz - middle) / 150.0_f64).powi(2)))
                    .sum::<f64>()
                    + 0.05
            };
            Box::new(Notes {
                length: 3.2 * BEAT,
                edge: 0.05,
                hz: vec![vec![220.0], vec![261.6]],
                overtones: (1..=14).map(|i| sung(230.0 * f64::from(i))).collect(),
                tremble: (5.5, 35.0),
                slide: 200.0,
                duck,
                level,
                ..Notes::new(Clock::new(FIRST + 0.5 * BEAT, 4.0 * BEAT), Groove::PLAIN)
            })
        };
        match self {
            Self::Kicks => vec![Kicks::boxed(1.0)],
            Self::KicksInMusic => {
                vec![Kicks::boxed(0.6), held(COMMON_HZ, &BASS, 0.12), held(COMMON_HZ, &CHORD[..7], 0.04)]
            }
            Self::Note(hz) => vec![Box::new(Held::new([(hz, 0.5, [0.0, -0.25])], Shape::Steady))],
            Self::Bass => vec![held(COMMON_HZ, &BASS, 0.3)],
            Self::Fifth => vec![held(COMMON_HZ, &FIFTH, 0.3)],
            Self::Chord => vec![held(COMMON_HZ, &CHORD, 0.15)],
            Self::Noise => vec![hiss(0.0, 0.5, false)],
            Self::Wide => {
                // A turn of 60 to 100 degrees between the sides: the sum of both is quieter, but not hollow.
                let notes = [(110.0, 0.17), (165.0, 0.22), (277.0, 0.28), (392.0, 0.2), (554.0, 0.25)];
                let notes = notes.iter().enumerate().map(|(i, &(hz, turn))| {
                    let start = 0.37 * i as f64;
                    (hz, 0.1, [start, start + turn])
                });
                vec![Box::new(Held::new(notes, Shape::Steady)), hiss(0.6, 0.25, true)]
            }
            Self::Voice => vec![voice(0.25, 0.0)],
            Self::Mix => vec![
                Kicks::boxed(0.5),
                Box::new(Notes {
                    length: 0.45 * BEAT,
                    edge: 0.006,
                    hz: vec![vec![55.0], vec![55.0], vec![65.4], vec![49.0]],
                    overtones: vec![1.0, 0.6, 0.45, 0.3, 0.2, 0.12, 0.08, 0.05],
                    duck: 0.9,
                    level: 0.12,
                    ..Notes::new(Clock::new(FIRST + 0.5 * BEAT, 0.5 * BEAT), Groove::PLAIN)
                }),
                Box::new(Notes {
                    length: 4.0 * BEAT,
                    edge: 0.02,
                    hz: vec![vec![220.0, 329.6, 523.3], vec![174.6, 261.6, 440.0]],
                    overtones: vec![1.0, 0.0, 0.25],
                    wide: 0.12,
                    duck: 0.8,
                    level: 0.045,
                    ..Notes::new(Clock::new(FIRST, 4.0 * BEAT), Groove::PLAIN)
                }),
                Box::new(Hats(Clock::new(FIRST + 0.5 * BEAT, BEAT))),
                voice(0.07, 0.3),
            ],
            Self::Low => {
                let notes = [(53.0, 61.0), (89.0, 103.0), (137.0, 149.0), (181.0, 193.0)];
                let left = notes.iter().map(|&(hz, _)| (hz, [0.24, 0.0], 0.0));
                let right = notes.iter().map(|&(_, hz)| (hz, [0.0, 0.24], 0.0));
                vec![Box::new(Sides(left.chain(right).collect()))]
            }
            Self::NoisyMix => {
                let mut parts = Self::Mix.parts();
                parts.push(hiss(0.3, 0.04, true));
                parts
            }
            Self::FilterBass => {
                let saw: Vec<f64> = (1..=24).map(|i| 1.0 / f64::from(i)).collect();
                vec![shaped(&[(55.0, 0.3)], &saw, Shape::Filter { every: 4.0, low: 300.0, octaves: 2.0 })]
            }
            Self::BassAndChord(quieter) => {
                let level = 0.4 * 10.0_f64.powf(quieter / 20.0);
                vec![
                    shaped(&[(55.0, 0.4)], &[1.0, 0.1], Shape::Steady),
                    shaped(&[(220.0, level), (330.0, level), (440.0, level)], &[1.0], Shape::Steady),
                ]
            }
            Self::TwoNotes => vec![shaped(&[(61.7, 0.3), (523.3, 0.15)], &[1.0], Shape::Steady)],
            Self::FourNotes => {
                let notes = [(46.2, 0.25), (185.0, 0.12), (622.3, 0.1), (2093.0, 0.05)];
                vec![shaped(&notes, &[1.0], Shape::Steady)]
            }
            Self::Vibrato => {
                vec![shaped(&[(220.0, 0.3)], &[1.0, 0.5, 0.3, 0.2, 0.1], Shape::Vibrato { hz: 5.5, cents: 35.0 })]
            }
            Self::Pad => {
                // They beat 2, 2.5 and 3 times a second.
                let voices = [(330.0, 0.1), (332.0, 0.06), (495.0, 0.1), (497.5, 0.06), (742.5, 0.1), (745.5, 0.06)];
                vec![shaped(&voices, &[1.0], Shape::Steady)]
            }
            Self::BassUnderKick => {
                vec![
                    Kicks::boxed(0.6),
                    shaped(&[(55.0, 0.25)], &[1.0, 0.5, 0.3, 0.2, 0.1], Shape::Ducked(Groove::PLAIN)),
                ]
            }
            Self::UnderKick => {
                let notes: Vec<_> = self.followed().into_iter().zip([0.15, 0.12, 0.1]).collect();
                vec![Kicks::boxed(0.6), shaped(&notes, &[1.0], Shape::Steady)]
            }
            Self::ThroughKicks => {
                vec![Kicks::boxed(0.6), shaped(&[(self.followed()[0], 0.22)], &[1.0, 0.4, 0.25, 0.1], Shape::Steady)]
            }
            Self::Stabs => {
                let (first, every, length) = self.stabs();
                vec![Box::new(Notes {
                    length,
                    edge: 0.003,
                    hz: vec![vec![220.0, 277.2, 329.6]],
                    overtones: vec![1.0, 0.4, 0.2],
                    level: 0.1,
                    ..Notes::new(Clock::new(first, every), Groove::PLAIN)
                })]
            }
            Self::Exam(sound) => sound.parts(),
        }
    }

    /// When the kicks come, for a piece that has them.
    pub fn groove(self) -> Groove {
        if let Self::Exam(sound) = self { sound.groove() } else { Groove::PLAIN }
    }

    /// The notes to follow in [`Piece::UnderKick`], and the one in [`Piece::ThroughKicks`].
    pub fn followed(self) -> Vec<f64> {
        match self {
            Self::Exam(sound) => sound.followed(),
            Self::ThroughKicks => vec![49.0],
            _ => vec![554.4, 830.6, 1244.5],
        }
    }

    /// When the kick is over, in seconds of the track after its start, also when it keeps its length while the tempo goes
    /// up.
    fn kick_over(self) -> f64 {
        if let Self::Exam(sound) = self { sound.kick_over() } else { 0.235 }
    }

    /// The first chord of [`Piece::Stabs`], the time from one to the next, and how long each lasts, in seconds of the
    /// track.
    fn stabs(self) -> (f64, f64, f64) {
        if let Self::Exam(sound) = self { sound.stabs() } else { (FIRST, BEAT, 0.4 * BEAT) }
    }

    /// The sound as a perfect key lock gives it on this ride. In a loop, it jumps back without a blend.
    pub fn direct(self, rate: u32, ride: &Ride, frames: usize, turns: Option<Loop>, taste: Taste) -> Vec<Frame> {
        let step = 1.0 / f64::from(rate);
        let start = ride.place(0) * step;
        let mut parts = self.parts();
        (0..frames as i64)
            .map(|n| {
                let place = ride.place(n);
                let now = Now {
                    track: turns.map_or(place, |turns| turns.fold(place)) * step,
                    speed: ride.place(n + 1) - place,
                    step,
                    sound: start + n as f64 * step,
                    taste,
                };
                let mut sum = [0.0; 2];
                for part in &mut parts {
                    let [left, right] = part.next(&now);
                    sum[0] += left;
                    sum[1] += right;
                }
                sum.map(|side| side as f32)
            })
            .collect()
    }

    /// The track itself: the sound at normal speed, from its start.
    pub fn material(self, rate: u32, frames: usize) -> Vec<Frame> {
        self.direct(rate, &Ride::steady(0.0, 0.0), frames, None, Taste::default())
    }
}

/// Held notes with a level for each side, and how far right is turned from left.
struct Sides(Vec<(f64, [f64; 2], f64)>);

impl Sides {
    fn turned(partials: Vec<(f64, [f64; 2], f64)>) -> Self {
        Self(partials)
    }
}

impl Part for Sides {
    fn next(&mut self, now: &Now) -> [f64; 2] {
        let mut sum = [0.0; 2];
        for (i, &(hz, levels, wide)) in self.0.iter().enumerate() {
            let turns = hz * now.sound + 0.23 * i as f64 + now.taste.turn;
            sum[0] += levels[0] * (TAU * turns).sin();
            sum[1] += levels[1] * (TAU * (turns + wide)).sin();
        }
        sum
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The measures

/// A level in dB from a power, never below -140, so silence can be compared.
fn db(power: f64) -> f64 {
    10.0 * power.max(1e-14).log10()
}

/// Both sides of a sound, by frequency.
struct Spectrum {
    sides: [Vec<Complex>; 2],
    size: usize,
    rate: f64,
    frames: usize,
}

impl Spectrum {
    fn new(sound: &[Frame], rate: u32) -> Self {
        // Room after the end, so the end doesn't run into the start.
        let size = (sound.len() + rate as usize / 10).next_power_of_two();
        let mut both = vec![Complex::default(); size];
        for (both, frame) in both.iter_mut().zip(sound) {
            *both = Complex::new(f64::from(frame[0]), f64::from(frame[1]));
        }
        fft_in_place(&mut both, false);
        // Left went in as the real part and right as the imaginary one. This takes them apart again.
        let mirror = |k: usize| both[(size - k) % size];
        let left = (0..size / 2)
            .map(|k| Complex::new(0.5 * (both[k].re + mirror(k).re), 0.5 * (both[k].im - mirror(k).im)))
            .collect();
        let right = (0..size / 2)
            .map(|k| Complex::new(0.5 * (both[k].im + mirror(k).im), 0.5 * (mirror(k).re - both[k].re)))
            .collect();
        Self { sides: [left, right], size, rate: f64::from(rate), frames: sound.len() }
    }

    /// What a band holds over time, for each side: its size at a moment is the level of the band, without the wave
    /// itself. There is one number for each `step` frames, at most `longest`.
    fn band(&self, from: f64, to: f64, longest: usize, weight: impl Fn(f64) -> f64) -> ([Vec<Complex>; 2], usize) {
        let bin = self.rate / self.size as f64;
        let first = (from / bin).ceil().max(1.0) as usize;
        let last = ((to / bin).floor() as usize).min(self.size / 2 - 1).max(first);
        let small = (last - first + 1).next_power_of_two().max(self.size.div_ceil(longest)).next_power_of_two();
        let step = self.size / small;
        let sides = self.sides.each_ref().map(|side| {
            let mut band = vec![Complex::default(); small];
            for (i, value) in band.iter_mut().take(last - first + 1).enumerate() {
                let scale = 2.0 / step as f64 * weight((first + i) as f64 * bin);
                *value = Complex::new(side[first + i].re * scale, side[first + i].im * scale);
            }
            fft_in_place(&mut band, true);
            band.truncate(self.frames / step);
            band
        });
        (sides, step)
    }

    /// Band number `i` of [`BANDS`], one critical band wide.
    fn critical(&self, i: usize, longest: usize) -> ([Vec<Complex>; 2], usize) {
        let middle = 1.5 + i as f64;
        // The squares of two neighbours add up to 1, so no sound is counted twice or lost.
        self.band(erb_hz(middle - 1.0), erb_hz(middle + 1.0), longest, |hz| {
            (FRAC_PI_2 * (erb(hz) - middle).clamp(-1.0, 1.0)).cos()
        })
    }
}

/// Critical bands from 30 Hz to 16 kHz.
const BANDS: usize = 38;

/// The number of critical bands below a frequency (Glasberg and Moore 1990), and back.
fn erb(hz: f64) -> f64 {
    21.4 * (1.0 + 0.00437 * hz).log10()
}

fn erb_hz(bands: f64) -> f64 {
    (10.0_f64.powf(bands / 21.4) - 1.0) / 0.00437
}

/// How one kick came out, against the same kick calculated directly. Levels are in dB, times in ms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// How late its click is: the moment when it reaches half its height. Below 0 it is early.
    pub late: f64,
    /// The same for its low body.
    pub body_late: f64,
    /// How much longer its click takes to rise.
    pub rise: f64,
    /// The energy from 1 to 40 ms before it, against the kick. The original has none: below -100.
    pub before: f64,
    /// The same in the pieces of [`Hit::EARLY_MS`]. The closer to the kick, the more the ear forgives.
    pub early: [f64; 3],
    /// How much louder its first 5 ms are.
    pub attack: f64,
    /// How much louder its first 80 ms are.
    pub level: f64,
    /// The loudest click that shouldn't be there, against the click of the kick.
    pub echo: f64,
}

impl Hit {
    /// An echo above this is heard as a second kick.
    pub const TWICE: f64 = -12.0;
    /// A kick is missing when less than this is left of it, or of its click.
    pub const GONE: f64 = -12.0;
    pub const CLICK_GONE: f64 = -30.0;
    /// From and to how long before the kick, in ms.
    pub const EARLY_MS: [(f64, f64); 3] = [(1.0, 5.0), (5.0, 20.0), (20.0, 40.0)];

    pub fn missing(&self) -> bool {
        self.late.is_nan()
    }

    pub fn twice(&self) -> bool {
        self.echo > Self::TWICE
    }
}

/// A line of numbers with one for each `step` frames, read at any moment.
struct Line {
    values: Vec<f64>,
    step: f64,
}

impl Line {
    /// The level of a band, both sides together.
    fn level(spectrum: &Spectrum, from: [f64; 2], to: [f64; 2], longest: usize) -> Self {
        let edge = |hz: f64, [low, high]: [f64; 2]| smooth((hz - low) / (high - low));
        let (sides, step) = spectrum.band(from[0], to[1], longest, |hz| edge(hz, from) * (1.0 - edge(hz, to)));
        let values = sides[0].iter().zip(&sides[1]).map(|(l, r)| (l.norm_sq() + r.norm_sq()).sqrt()).collect();
        Self { values, step: step as f64 }
    }

    /// The numbers between two moments, each with its moment.
    fn between(&self, from: f64, to: f64) -> impl DoubleEndedIterator<Item = (f64, f64)> {
        let first = ((from / self.step).ceil().max(0.0) as usize).min(self.values.len());
        let last = ((to / self.step).ceil().max(0.0) as usize).clamp(first, self.values.len());
        self.values[first..last].iter().enumerate().map(move |(i, &v)| ((first + i) as f64 * self.step, v))
    }

    fn peak(&self, from: f64, to: f64) -> f64 {
        self.between(from, to).map(|(_, value)| value).fold(0.0, f64::max)
    }

    fn energy(&self, from: f64, to: f64) -> f64 {
        self.between(from, to).map(|(_, value)| value * value).sum()
    }

    /// The first moment from `from` on where it reaches `height`, between two numbers.
    fn reaches(&self, height: f64, from: f64, to: f64) -> Option<f64> {
        let mut before: Option<(f64, f64)> = None;
        for (moment, value) in self.between(from, to) {
            if value >= height {
                return Some(before.map_or(moment, |(m, v)| m + (moment - m) * (height - v) / (value - v)));
            }
            before = Some((moment, value));
        }
        None
    }

    /// The last moment before `to` where it is below `height`.
    fn last_below(&self, height: f64, from: f64, to: f64) -> f64 {
        let mut after: Option<(f64, f64)> = None;
        for (moment, value) in self.between(from, to).rev() {
            if value < height {
                return after.map_or(moment, |(m, v)| moment + (m - moment) * (height - value) / (v - value));
            }
            after = Some((moment, value));
        }
        from
    }

    /// When it reaches half of its peak near `kick`, and how long it takes from a tenth to nine tenths.
    fn attack(&self, kick: f64, near: f64) -> Option<(f64, f64, f64)> {
        let (from, to) = (kick - near, kick + near);
        let peak = self.peak(from, to);
        let half = self.reaches(0.5 * peak, from, to)?;
        let high = self.reaches(0.9 * peak, half, to)?;
        Some((half, high - self.last_below(0.1 * peak, from, half), peak))
    }
}

/// Compares each kick of `sound` with the same one in `wanted`, the sound of a perfect key lock. `at` says when each one
/// is wanted. `alone` says that there is nothing but kicks. If not, only the click above 1 kHz is compared, because the
/// other sounds of the music hide the rest.
pub fn hits(sound: &[Frame], wanted: &[Frame], rate: u32, at: &[f64], alone: bool) -> Vec<Hit> {
    let ms = f64::from(rate) / 1000.0;
    let lines = |sound: &[Frame]| {
        let spectrum = Spectrum::new(sound, rate);
        let click = Line::level(&spectrum, [800.0, 1600.0], [9000.0, 11_000.0], 4);
        let body = Line::level(&spectrum, [15.0, 40.0], [200.0, 320.0], 16);
        let power = |f: &Frame| (f64::from(f[0]).powi(2) + f64::from(f[1]).powi(2)).sqrt();
        let all = Line { values: sound.iter().map(power).collect(), step: 1.0 };
        (click, body, all)
    };
    let (click, body, all) = lines(sound);
    let (click_wanted, body_wanted, all_wanted) = lines(wanted);
    let (whole, whole_wanted) = if alone { (&all, &all_wanted) } else { (&click, &click_wanted) };

    at.iter()
        .enumerate()
        .filter_map(|(i, &kick)| {
            let (half, rise, peak) = click_wanted.attack(kick, 5.0 * ms)?;
            let missing = Hit {
                late: f64::NAN,
                body_late: f64::NAN,
                rise: f64::NAN,
                before: -140.0,
                early: [-140.0; 3],
                attack: f64::NAN,
                level: f64::NAN,
                echo: -140.0,
            };
            // A kick that is far too late or too early is caught as missing here and as an echo there.
            let Some((half_now, rise_now, peak_now)) = click.attack(kick, 25.0 * ms) else { return Some(missing) };
            let left = all.energy(kick - 25.0 * ms, kick + 80.0 * ms) / all_wanted.energy(kick, kick + 80.0 * ms);
            if 2.0 * db(peak_now / peak) < Hit::CLICK_GONE || (alone && db(left) < Hit::GONE) {
                return Some(missing);
            }
            let late = half_now - half;
            let start = kick + late;
            let end = at.get(i + 1).map_or(f64::INFINITY, |next| next - 30.0 * ms).min(kick + 400.0 * ms);
            let loud = |frames: f64| {
                db(whole.energy(start, start + frames) / whole_wanted.energy(kick, kick + frames).max(1e-30))
            };
            let first = whole_wanted.energy(kick, kick + 40.0 * ms);
            let before = |to: f64, from: f64| db(whole.energy(start - from * ms, start - to * ms) / first);
            let body_late = if alone {
                let moment = |line: &Line| line.attack(kick, 30.0 * ms).map(|(half, ..)| half);
                moment(&body).zip(moment(&body_wanted)).map_or(f64::NAN, |(now, wanted)| (now - wanted) / ms)
            } else {
                0.0
            };
            // What the kick itself may still sound like at this distance from its start. A machine may make it a bit
            // longer or shorter, and may move it a little: that is measured above.
            let allowed = |moment: f64| {
                let away = moment - start;
                let play = ms + 0.2 * away.abs();
                1.3 * click_wanted.peak(kick + away - play, kick + away + play)
            };
            // An echo is a click of its own: between it and the kick it gets quieter first. A click that is only longer is
            // measured by its rise and its level.
            let highest = click.between(start - 25.0 * ms, start + 25.0 * ms).max_by(|a, b| a.1.total_cmp(&b.1));
            let top = highest.map_or(start, |(moment, _)| moment);
            let own_click = |moments: &mut dyn Iterator<Item = (f64, f64)>| {
                let (mut quietest, mut echo) = (f64::INFINITY, 0.0_f64);
                for (moment, value) in moments {
                    quietest = quietest.min(value);
                    if quietest < 0.6 * value && value > 0.003 * peak_now {
                        echo = echo.max(value - allowed(moment));
                    }
                }
                echo
            };
            let echo =
                own_click(&mut click.between(top, end)).max(own_click(&mut click.between(kick - 30.0 * ms, top).rev()));
            Some(Hit {
                late: late / ms,
                body_late,
                rise: (rise_now - rise) / ms,
                before: before(1.0, 40.0),
                early: Hit::EARLY_MS.map(|(to, from)| before(to, from)),
                attack: loud(5.0 * ms),
                level: if alone { loud(80.0 * ms) } else { 0.0 },
                echo: db((echo / peak_now).powi(2)),
            })
        })
        .collect()
}

/// The power of `line` over a smooth window of four periods of [`COMMON_HZ`], every `every` numbers. Every partial of
/// the held sounds is a multiple of it, so what beats between them falls out exactly.
fn steady_level(power: &[f64], per_second: f64, every: usize) -> Vec<f64> {
    let width = 4.0 / COMMON_HZ * per_second;
    let size = width.floor() as usize + 1;
    let window: Vec<f64> = (0..size).map(|i| 1.0 - (TAU * i as f64 / width).cos()).collect();
    power
        .windows(size)
        .step_by(every)
        .map(|part| part.iter().zip(&window).map(|(p, w)| p * w).sum::<f64>() / width)
        .collect()
}

/// How a held sound came out, against the same sound calculated directly. Levels are in dB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Steadiness {
    /// How far the level moves that shouldn't, from the quietest to the loudest moment, in the critical band where it
    /// moves most.
    pub moves: f64,
    /// How fast it goes up and down there, in times a second.
    pub moves_hz: f64,
    /// Everything between the notes, against the sound.
    pub added: f64,
    /// How rough it is, in the band where it is roughest: the depth of fast ups and downs that the sound itself doesn't
    /// have. A level that moves by a tenth of itself gives -20.
    pub rough: f64,
}

/// What a held sound must be like, so that machines can be compared with it. It is made once and used for all of them.
///
/// Two sounds whose partials are turned against each other are the same for the ear, so nothing here compares waves. It
/// only takes from `sound` what no perfect sound has.
pub struct Model {
    rate: u32,
    /// For each critical band and moment: the power, and how much is hidden by the other bands.
    levels: Vec<Vec<(f64, f64)>>,
    /// Whether the level of a moment counts, for a sound with kicks.
    clean: Vec<bool>,
    /// The sound beats by itself, and a perfect key lock may move its beats. So only how loud and how quiet it gets is
    /// compared, and not when.
    beats: bool,
    /// How far the level moves between two perfect sounds, because their beats lie elsewhere.
    own_moves: f64,
    /// The most power that each 1 Hz may have.
    lines: Vec<f64>,
    /// For each wide band: the mean square of its power, and the most that each 0.5 Hz of its ups and downs may have.
    rough: Vec<(f64, Vec<f64>)>,
    /// How much each frame counts for roughness: nothing while a kick sounds.
    gate: Vec<f64>,
}

/// Wide bands for roughness, in Hz. A critical band of low notes is too narrow to hold a fast up and down, so these are
/// wider there.
const WIDE: [(f64, f64); 5] = [(20.0, 450.0), (450.0, 1000.0), (1000.0, 2000.0), (2000.0, 4000.0), (4000.0, 9000.0)];
/// How many ups and downs a second are heard as roughness. Below that, it is a level that moves.
const ROUGH_HZ: (f64, f64) = (15.0, 300.0);
/// Four times the power of what a perfect sound has near a frequency still passes, because two partials that are turned
/// differently can add up to more.
const PLAY: f64 = 4.0;

impl Model {
    pub fn new(piece: Piece, rate: u32, ride: &Ride, frames: usize) -> Self {
        let tastes = [
            Taste::default(),
            Taste { whole_drums: true, turn: 0.31, apart: 1.0, noise: 1 },
            Taste { whole_drums: false, turn: 0.77, apart: 2.7, noise: 2 },
        ];
        let sounds = tastes.map(|taste| piece.direct(rate, ride, frames, None, taste));
        let (kicks, beats) = match piece {
            Piece::Exam(sound) => (sound.has_side_chain(), sound.beats_by_itself()),
            _ => (piece == Piece::BassUnderKick, piece == Piece::Pad),
        };
        // After the kick the bass is alone until the next one.
        let groove = piece.groove();
        let (from, to) = (piece.kick_over(), groove.beat - 0.010);
        let since_kick = |n: i64| groove.since_kick(ride.place(n) / f64::from(rate));
        let gate =
            (0..frames as i64)
                .map(|n| {
                    if kicks {
                        smooth((since_kick(n) - from) / 0.03) * smooth((to - since_kick(n)) / 0.03)
                    } else {
                        1.0
                    }
                })
                .collect();
        let mut model = Self {
            rate,
            levels: Vec::new(),
            clean: Vec::new(),
            beats,
            own_moves: 0.0,
            lines: Vec::new(),
            rough: Vec::new(),
            gate,
        };
        let half = 2.0 / COMMON_HZ;
        let powers = model.levels(&Spectrum::new(&sounds[0], rate));
        model.clean = (0..powers[0].len())
            .map(|i| {
                let middle = ((0.1 + i as f64 / 200.0 + half) * f64::from(rate)) as i64;
                let edge = (half * f64::from(rate)) as i64;
                !kicks
                    || (since_kick(middle - edge) > from
                        && since_kick(middle + edge) < to
                        && since_kick(middle - edge) < since_kick(middle + edge))
            })
            .collect();
        model.levels = hidden(powers);
        if model.beats {
            let others = sounds[1..].iter().map(|sound| model.moves(&model.levels(&Spectrum::new(sound, rate))).0);
            model.own_moves = others.fold(0.0, f64::max);
        }
        for sound in &sounds {
            let near = |now: Vec<f64>, reach: usize| -> Vec<f64> {
                (0..now.len())
                    .map(|i| {
                        now[i.saturating_sub(reach)..(i + reach + 1).min(now.len())].iter().copied().fold(0.0, f64::max)
                    })
                    .collect()
            };
            let most = |old: &mut Vec<f64>, now: Vec<f64>| {
                old.resize(now.len(), 0.0);
                // A kick and a bass on the same frequency add up in many ways, so there each version adds some room.
                old.iter_mut().zip(now).for_each(|(old, now)| *old = if kicks { *old + now } else { old.max(now) });
            };
            let cells = |bins: &[f64], per: f64| -> Vec<f64> {
                let mut cells = vec![0.0_f64; (bins.len() as f64 * per) as usize + 1];
                bins.iter()
                    .enumerate()
                    .for_each(|(k, v)| cells[(k as f64 * per) as usize] = v.max(cells[(k as f64 * per) as usize]));
                cells
            };
            let (bins, bin) = spectrum_lines(sound, rate);
            most(&mut model.lines, near(cells(&bins, bin), 4));
            let spectrum = Spectrum::new(sound, rate);
            for (i, band) in WIDE.into_iter().enumerate() {
                let (power, bins, bin) = model.ups_and_downs(&spectrum, band);
                if model.rough.len() == i {
                    model.rough.push((power, Vec::new()));
                }
                most(&mut model.rough[i].1, near(cells(&bins, 2.0 * bin), 9));
            }
        }
        model
    }

    /// The power of each critical band, 200 times a second.
    fn levels(&self, spectrum: &Spectrum) -> Vec<Vec<f64>> {
        let count = ((spectrum.frames as f64 / spectrum.rate - 0.25 - 4.0 / COMMON_HZ) * 200.0) as usize;
        (0..BANDS)
            .map(|i| {
                let (sides, step) = spectrum.critical(i, 64);
                let per_second = f64::from(self.rate) / step as f64;
                let power: Vec<f64> = sides[0].iter().zip(&sides[1]).map(|(l, r)| l.norm_sq() + r.norm_sq()).collect();
                // The sound is cut at both ends, and a band hears that cut for a moment.
                let cut = (0.1 * per_second) as usize;
                let size = (4.0 / COMMON_HZ * per_second) as usize + 1;

                // Moments that don't depend on the band, so that bands can be compared.
                (0..count)
                    .map(|n| {
                        let first = cut + (n as f64 / 200.0 * per_second).round() as usize;
                        steady_level(&power[first..first + size], per_second, 1)[0]
                    })
                    .collect()
            })
            .collect()
    }

    /// The mean square of the power of a wide band, and the spectrum of its ups and downs, with the Hz between two numbers.
    /// The sum of that spectrum is the square of the depth, times that mean square.
    fn ups_and_downs(&self, spectrum: &Spectrum, (low, high): (f64, f64)) -> (f64, Vec<f64>, f64) {
        let weight = |hz: f64| smooth((hz - 0.85 * low) / (0.3 * low)) * smooth((1.15 * high - hz) / (0.3 * high));
        let (sides, step) = spectrum.band(0.85 * low, 1.15 * high, 16, weight);
        let count = sides[0].len();
        let size = count.next_power_of_two();
        let window = |i: usize| (0.5 - 0.5 * (TAU * (i as f64 + 0.5) / count as f64).cos()) * self.gate[i * step];
        let (mut sum, mut weights, mut squares, mut power) = (0.0, 0.0, 0.0, 0.0);
        let mut ups = vec![Complex::default(); size];
        for (i, up) in ups.iter_mut().take(count).enumerate() {
            up.re = window(i) * (sides[0][i].norm_sq() + sides[1][i].norm_sq());
            sum += up.re;
            weights += window(i);
            squares += window(i).powi(2);
            power += up.re.powi(2);
        }
        let mean = sum / weights;
        for (i, up) in ups.iter_mut().take(count).enumerate() {
            up.re -= window(i) * mean;
        }
        fft_in_place(&mut ups, false);
        let bin = f64::from(self.rate) / step as f64 / size as f64;
        // A level that moves by the part `m` of itself moves its power by `2 m`. The mean square of that is `2 m²`, and
        // half of it lies in the bins above 0.
        let scale = 1.0 / (squares * size as f64);
        let last = ((ROUGH_HZ.1 / bin) as usize).min(size / 2);
        (power / squares, ups[..last].iter().map(|v| scale * v.norm_sq()).collect(), bin)
    }

    pub fn compare(&self, sound: &[Frame]) -> Steadiness {
        let spectrum = Spectrum::new(sound, self.rate);
        let (moves, moves_hz) = self.moves(&self.levels(&spectrum));
        let (bins, bin) = spectrum_lines(sound, self.rate);
        let over = |bins: &[f64], per: f64, most: &[f64], from: usize| -> f64 {
            let limit = |k: usize| most.get((k as f64 * per) as usize).copied().unwrap_or(0.0);
            bins.iter().enumerate().skip(from).map(|(k, power)| (power - PLAY * limit(k)).max(0.0)).sum()
        };
        let added = db(over(&bins, bin, &self.lines, 0) / bins.iter().sum::<f64>().max(1e-30));

        let all: f64 = self.rough.iter().map(|(square, _)| square.sqrt()).sum();
        let rough = WIDE.into_iter().zip(&self.rough).filter(|(_, (square, _))| square.sqrt() > 1e-5 * all).map(
            |(band, (square, most))| {
                let (_, bins, bin) = self.ups_and_downs(&spectrum, band);
                // Against the power that belongs there, with a floor of 45 dB below the whole sound.
                let belongs = (square.sqrt() + 3e-5 * all).powi(2);
                db(over(&bins, 2.0 * bin, most, (ROUGH_HZ.0 / bin) as usize) / belongs)
            },
        );
        Steadiness { moves, moves_hz, added, rough: rough.fold(-140.0, f64::max) }
    }

    /// How far the level moves that shouldn't, and how often.
    fn moves(&self, levels: &[Vec<f64>]) -> (f64, f64) {
        let mut worst = (0.0, 0.0);
        for (now, wanted) in levels.iter().zip(&self.levels) {
            let counts = |i: &usize| self.clean[*i] && wanted[*i].0 > wanted[*i].1;
            let moments: Vec<usize> = (0..now.len().min(wanted.len())).filter(counts).collect();
            // A band that is hidden most of the time has nothing to say.
            if moments.len() < 20 {
                continue;
            }
            let level = |power: f64, i: usize| db(power + wanted[i].1);
            let mut pairs: Vec<(f64, f64)> =
                moments.iter().map(|&i| (level(now[i], i), level(wanted[i].0, i))).collect();
            if self.beats {
                let mut sides: (Vec<f64>, Vec<f64>) = pairs.into_iter().unzip();
                sides.0.sort_by(f64::total_cmp);
                sides.1.sort_by(f64::total_cmp);
                // The deepest dips depend on luck, so the quietest quarter is left out.
                pairs = sides.0.into_iter().zip(sides.1).skip(moments.len() / 4).collect();
            }
            let off: Vec<f64> = pairs.iter().map(|(now, wanted)| now - wanted).collect();
            let range = off.iter().copied().fold(f64::MIN, f64::max) - off.iter().copied().fold(f64::MAX, f64::min);
            if range > worst.0 {
                let middle = off.iter().sum::<f64>() / off.len() as f64;
                let size = off.iter().map(|l| (l - middle).powi(2)).sum::<f64>();
                let change = off.windows(2).map(|w| ((w[1] - w[0]) * 200.0).powi(2)).sum::<f64>();
                worst = (range, (change / size.max(1e-30)).sqrt() / TAU);
            }
        }
        ((worst.0 - self.own_moves).max(0.0), worst.1)
    }
}

/// Adds to each power how much of it the other bands hide. A sound hides more above it than below it: it falls by 10 dB
/// for each band upwards and by 25 dB downwards. 65 dB below the whole sound, everything is hidden.
fn hidden(powers: Vec<Vec<f64>>) -> Vec<Vec<(f64, f64)>> {
    let moments = powers[0].len();
    let all = powers.iter().flatten().sum::<f64>() / moments as f64;
    let mut out: Vec<Vec<(f64, f64)>> =
        powers.iter().map(|band| band.iter().map(|power| (*power, 10.0_f64.powf(-6.5) * all)).collect()).collect();
    for n in 0..moments {
        let mut up = 0.0;
        for i in 0..powers.len() {
            out[i][n].1 += up;
            up = 0.1 * (up + powers[i][n]);
        }
        let mut down = 0.0;
        for i in (0..powers.len()).rev() {
            out[i][n].1 += down;
            down = 10.0_f64.powf(-2.5) * (down + powers[i][n]);
        }
    }
    out
}

/// The power at each frequency of a held sound, both sides together, and the Hz between two numbers.
fn spectrum_lines(sound: &[Frame], rate: u32) -> (Vec<f64>, f64) {
    // A smooth window over the whole sound, so its two ends add nothing. With 4 s of sound, a partial is 1 Hz wide.
    let size = sound.len() as f64;
    let mut faded = sound.to_vec();
    for (i, frame) in faded.iter_mut().enumerate() {
        let turn = TAU * (i as f64 + 0.5) / size;
        let weight = 0.35875 - 0.48829 * turn.cos() + 0.14128 * (2.0 * turn).cos() - 0.01168 * (3.0 * turn).cos();
        *frame = frame.map(|side| (f64::from(side) * weight) as f32);
    }
    let spectrum = Spectrum::new(&faded, rate);
    let [left, right] = &spectrum.sides;
    let powers = left.iter().zip(right).map(|(l, r)| l.norm_sq() + r.norm_sq()).collect();
    (powers, spectrum.rate / spectrum.size as f64)
}

/// What became of notes that are held while kicks come.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Followed {
    /// How far the level of one note moves on one side, from the quietest to the loudest moment, in dB.
    pub moves: f64,
    /// For [`under_kicks`]: how far left and right are turned against each other, compared with the original, in degrees.
    /// For [`through_kicks`]: how far a kick turns the note itself.
    pub turns: f64,
}

/// One note on each side over `window` frames from `first` on, without the wave itself: its size is the level.
fn one_note(sound: &[Frame], rate: u32, hz: f64, first: usize, window: usize) -> [Complex; 2] {
    let mut sum = [Complex::default(); 2];
    let step = turn(-hz / f64::from(rate));
    // The turn is counted from the first frame of the sound, so a note that just goes on always gives the same number.
    let mut wave = turn(-(hz / f64::from(rate) * first as f64).fract());
    for (i, frame) in sound[first..first + window].iter().enumerate() {
        let weight = (0.5 - 0.5 * (TAU * (i as f64 + 0.5) / window as f64).cos()) * 2.0 / window as f64;
        for (sum, side) in sum.iter_mut().zip(frame) {
            *sum = sum.add(Complex::new(weight * f64::from(*side) * wave.re, weight * f64::from(*side) * wave.im));
        }
        wave = wave.mul(step);
    }
    sum
}

/// The turn from `b` to `a`.
fn between(a: Complex, b: Complex) -> Complex {
    a.mul(Complex::new(b.re, -b.im))
}

fn degrees(a: Complex) -> f64 {
    a.im.atan2(a.re).to_degrees()
}

/// Listens to [`Piece::UnderKick`]: do its notes go on as they are while a kick sounds? Each is followed in pieces of 30
/// ms. A note that stops, dips, gets another colour or moves to one side at a kick is caught.
pub fn under_kicks(sound: &[Frame], wanted: &[Frame], rate: u32, notes: &[f64]) -> Followed {
    let (window, every) = (rate as usize * 30 / 1000, rate as usize / 400);
    let mut worst = Followed { moves: 0.0, turns: 0.0 };
    for &hz in notes {
        let mut ranges = [(f64::MAX, f64::MIN); 2];
        for first in (0..sound.len().min(wanted.len()) - window).step_by(every) {
            let [now, wanted] = [sound, wanted].map(|sound| one_note(sound, rate, hz, first, window));
            let off = [0, 1].map(|side| db(now[side].norm_sq()) - db(wanted[side].norm_sq()));
            for (range, off) in ranges.iter_mut().zip(off) {
                *range = (range.0.min(off), range.1.max(off));
            }
            // What is almost gone has no side any more, and its level says enough.
            if off.iter().all(|off| *off > -12.0) {
                let apart = between(between(now[1], now[0]), between(wanted[1], wanted[0]));
                worst.turns = worst.turns.max(degrees(apart).abs());
            }
        }
        worst.moves = ranges.iter().map(|(low, high)| high - low).fold(worst.moves, f64::max);
    }
    worst
}

/// Listens to [`Piece::ThroughKicks`]: is the bass after each kick still the same wave as before it? The kick hides the
/// bass itself, so it is compared in the middle of each piece between two kicks. A note that starts anew at each kick is
/// caught.
pub fn through_kicks(sound: &[Frame], wanted: &[Frame], rate: u32, piece: Piece, ride: &Ride) -> Followed {
    let window = rate as usize * 120 / 1000;
    let groove = piece.groove();
    let frames = sound.len().min(wanted.len());
    let middle = 0.5 * (piece.kick_over() + groove.beat) * f64::from(rate);
    let starts = groove.starts(rate, 2 * frames).into_iter();
    let gaps: Vec<usize> = starts
        .filter_map(|kick| ride.when(kick + middle, frames))
        .filter_map(|n| (n as usize).checked_sub(window / 2))
        .filter(|first| first + window <= frames)
        .collect();
    let mut worst = Followed { moves: 0.0, turns: 0.0 };
    for hz in piece.followed().into_iter().flat_map(|hz| [hz, 2.0 * hz]) {
        let notes: Vec<_> =
            gaps.iter().map(|&first| [sound, wanted].map(|sound| one_note(sound, rate, hz, first, window))).collect();
        for side in 0..2 {
            let off = notes.iter().map(|[now, wanted]| db(now[side].norm_sq()) - db(wanted[side].norm_sq()));
            let (low, high) = off.fold((f64::MAX, f64::MIN), |(low, high), off| (low.min(off), high.max(off)));
            worst.moves = worst.moves.max(high - low);
            for pair in notes.windows(2) {
                let [now, wanted] = [0, 1].map(|which| between(pair[1][which][side], pair[0][which][side]));
                worst.turns = worst.turns.max(degrees(between(now, wanted)).abs());
            }
        }
    }
    worst
}

/// Listens to [`Piece::Stabs`]: what is heard from 4 to 30 ms before each chord, and from 10 to 50 ms after it, in dB
/// against the chord. The original has silence there.
pub fn beside_stabs(sound: &[Frame], rate: u32, piece: Piece, ride: &Ride) -> [f64; 2] {
    let (first, every, length) = piece.stabs();
    let ms = f64::from(rate) / 1000.0;
    let loud = |from: f64, to: f64| {
        let part = &sound[from as usize..to as usize];
        power(part, 0) + power(part, 1)
    };
    let mut worst = [f64::MIN; 2];
    for i in 0.. {
        let place = |seconds: f64| ride.when(seconds * f64::from(rate), sound.len());
        let start = first + f64::from(i) * every;
        let (Some(start), Some(stop)) = (place(start), place(start + length)) else { break };
        if stop + 50.0 * ms >= sound.len() as f64 {
            break;
        }
        let chord = loud(start + 10.0 * ms, stop - 5.0 * ms);
        let beside = [loud(start - 30.0 * ms, start - 4.0 * ms), loud(stop + 10.0 * ms, stop + 50.0 * ms)];
        for (worst, beside) in worst.iter_mut().zip(beside) {
            *worst = worst.max(db(beside / chord));
        }
    }
    worst
}

/// The largest difference in level between a held sound and the material at the same place, in dB. For loops, where the
/// material itself gets quieter for a moment at each join.
pub fn level_off(sound: &[Frame], material: &[Frame], rate: u32, ride: &Ride) -> f64 {
    let every = rate as usize / 200;
    let level = |sound: &[Frame], side: usize| {
        let power: Vec<f64> = sound.iter().map(|f| f64::from(f[side]).powi(2)).collect();
        steady_level(&power, f64::from(rate), every)
    };
    // Number `i` of a level belongs to the middle of its window.
    let half = 2.0 / COMMON_HZ * f64::from(rate);
    let mut worst = 0.0_f64;
    for side in 0..2 {
        let (now, wanted) = (level(sound, side), level(material, side));
        for (i, now) in now.iter().enumerate() {
            let place = ride.place(((i * every) as f64 + half) as i64) - half;
            if let Some(wanted) = wanted.get((place / every as f64).round().max(0.0) as usize) {
                worst = worst.max((db(*now) - db(*wanted)).abs());
            }
        }
    }
    worst
}

fn power(sound: &[Frame], side: usize) -> f64 {
    sound.iter().map(|frame| f64::from(frame[side]).powi(2)).sum::<f64>() / sound.len().max(1) as f64
}

/// How much louder `sound` is than `original`, in dB, on the side where they differ most.
pub fn louder(sound: &[Frame], original: &[Frame]) -> f64 {
    let sides = [0, 1].map(|side| db(power(sound, side)) - db(power(original, side)));
    if sides[0].abs() > sides[1].abs() { sides[0] } else { sides[1] }
}

/// How much louder everything above 3 kHz is. That is where drums and noise are.
pub fn louder_highs(sound: &[Frame], original: &[Frame], rate: u32) -> f64 {
    let highs = |sound: &[Frame]| {
        let spectrum = Spectrum::new(sound, rate);
        Line::level(&spectrum, [2800.0, 3200.0], [18_000.0, 20_000.0], 1).values.iter().map(|v| v * v).sum::<f64>()
            / sound.len() as f64
    };
    db(highs(sound)) - db(highs(original))
}

/// How loud a sound is for the ear, in dB (ITU-R BS.1770, without the gate: use it for sounds without long
/// silences).
pub fn loudness(sound: &[Frame], rate: u32) -> f64 {
    let turn = |hz: f64| (PI * hz / f64::from(rate)).tan();
    // High sounds count a bit more, and very low ones hardly at all. The numbers give the filters of the standard at
    // 48 kHz, and the same ones at other rates.
    let (k, q, high) = (turn(1681.974450955533), 0.7071752369554196, 10.0_f64.powf(3.999843853973347 / 20.0));
    let (middle, under) = (high.powf(0.4996667741545416), 1.0 + k / q + k * k);
    let shelf = [
        (high + middle * k / q + k * k) / under,
        2.0 * (k * k - high) / under,
        (high - middle * k / q + k * k) / under,
        2.0 * (k * k - 1.0) / under,
        (1.0 - k / q + k * k) / under,
    ];
    let (k, q) = (turn(38.13547087602444), 0.5003270373238773);
    let under = 1.0 + k / q + k * k;
    let low = [1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / under, (1.0 - k / q + k * k) / under];
    let mut sum = 0.0;
    for side in 0..2 {
        let mut memory = [[0.0; 2]; 2];
        for frame in sound {
            let mut x = f64::from(frame[side]);
            for ([b0, b1, b2, a1, a2], memory) in [shelf, low].into_iter().zip(&mut memory) {
                let y = b0 * x + memory[0];
                *memory = [b1 * x - a1 * y + memory[1], b2 * x - a2 * y];
                x = y;
            }
            sum += x * x;
        }
    }
    -0.691 + 10.0 * (sum / sound.len() as f64).max(1e-12).log10()
}

/// The same for the critical band where they differ most, from 300 Hz up. Below that, a few seconds of noise are too
/// short for a sure number. Bands more than 40 dB below the loudest one don't count.
pub fn louder_band(sound: &[Frame], original: &[Frame], rate: u32) -> f64 {
    worst_band(sound, original, rate, |[left, right]| left.norm_sq() + right.norm_sq())
}

/// How much quieter or louder the sum of left and right got, against the level of both sides, in dB, in the critical
/// band where it changed most. A sum that got quieter sounds hollow on one speaker.
pub fn hollow(sound: &[Frame], original: &[Frame], rate: u32) -> f64 {
    let sum = |[left, right]: [Complex; 2]| left.add(right).norm_sq();
    let change = band_powers(sound, original, rate, sum);
    let whole = band_powers(sound, original, rate, |[left, right]| left.norm_sq() + right.norm_sq());
    let loudest = whole.iter().map(|(_, original)| *original).fold(0.0, f64::max);
    change
        .iter()
        .zip(&whole)
        .filter(|(_, (_, original))| *original > 1e-4 * loudest)
        .map(|((sum, sum_original), (all, all_original))| db(sum / all) - db(sum_original / all_original))
        .fold(0.0, |worst: f64, off| if off.abs() > worst.abs() { off } else { worst })
}

/// The power of each critical band in both sounds, without the 0.1 s at each end: a band hears the cut there.
fn band_powers(sound: &[Frame], original: &[Frame], rate: u32, of: impl Fn([Complex; 2]) -> f64) -> Vec<(f64, f64)> {
    let spectra = [Spectrum::new(sound, rate), Spectrum::new(original, rate)];
    (0..BANDS)
        .map(|i| {
            let [now, wanted] = spectra.each_ref().map(|spectrum| {
                let ([left, right], step) = spectrum.critical(i, 256);
                let cut = rate as usize / 10 / step;
                let inside = cut..left.len() - cut;
                let powers = left[inside.clone()].iter().zip(&right[inside.clone()]).map(|(l, r)| of([*l, *r]));
                powers.sum::<f64>() / inside.len() as f64
            });
            (now, wanted)
        })
        .collect()
}

fn worst_band(sound: &[Frame], original: &[Frame], rate: u32, of: impl Fn([Complex; 2]) -> f64) -> f64 {
    let bands = band_powers(sound, original, rate, of);
    let loudest = bands.iter().map(|(_, original)| *original).fold(0.0, f64::max);
    bands
        .iter()
        .enumerate()
        .filter(|(i, (_, original))| erb_hz(1.5 + *i as f64) > 300.0 && *original > 1e-4 * loudest)
        .map(|(_, (now, original))| db(*now) - db(*original))
        .fold(0.0, |worst: f64, off| if off.abs() > worst.abs() { off } else { worst })
}

/// How far left and right are from being the same, in dB against the sound. For a sound that is the same on both sides.
pub fn sides_apart(sound: &[Frame]) -> f64 {
    let apart: Vec<Frame> = sound.iter().map(|[left, right]| [left - right, 0.0]).collect();
    db(power(&apart, 0)) - db(power(sound, 0))
}

/// How loud the right side is against the left one, in dB. For a sound that is on the left side only.
pub fn leak(sound: &[Frame]) -> f64 {
    db(power(sound, 1)) - db(power(sound, 0))
}

/// What must be added to `original` to get `sound`, in dB against `original`, number by number.
pub fn rest(sound: &[Frame], original: &[Frame]) -> f64 {
    let rest: Vec<Frame> = sound.iter().zip(original).map(|(a, b)| [a[0] - b[0], a[1] - b[1]]).collect();
    db(power(&rest, 0) + power(&rest, 1)) - db(power(original, 0) + power(original, 1))
}

/// How different two sounds are for the ear, in dB: the difference in level in each critical band and each 3 ms, on
/// average. Loud parts count more, and what a louder neighbour hides counts little. The 0.1 s at each end are left out.
pub fn distance(sound: &[Frame], wanted: &[Frame], rate: u32) -> f64 {
    let (now, wanted) = (heard(sound, rate), heard(wanted, rate));
    let loudest = wanted.iter().flatten().flatten().copied().fold(0.0, f64::max);
    // 70 dB below the loudest moment, nobody hears anything in music.
    let floor = 1e-7 * loudest + 1e-20;
    let loudness = |power: f64| (power + floor).powf(0.23) - floor.powf(0.23);
    let (mut sum, mut weights) = (0.0, 0.0);
    for (now, wanted) in now.iter().flatten().flatten().zip(wanted.iter().flatten().flatten()) {
        let weight = loudness(now.max(*wanted));
        sum += weight * (10.0 * ((now + floor) / (wanted + floor)).log10()).abs();
        weights += weight;
    }
    if weights > 0.0 { sum / weights } else { 0.0 }
}

/// What reaches the ear: for each side and critical band, the power in each cell of 128 frames, with what it hides in
/// the bands beside it and just after it.
fn heard(sound: &[Frame], rate: u32) -> [Vec<Vec<f64>>; 2] {
    const CELL: usize = 128;
    let spectrum = Spectrum::new(sound, rate);
    let cut = rate as usize / 10 / CELL;
    let mut cells = [Vec::new(), Vec::new()];
    for i in 0..BANDS {
        let (sides, step) = spectrum.critical(i, CELL);
        for (cells, side) in cells.iter_mut().zip(sides) {
            let per_cell = CELL / step;
            let powers: Vec<f64> = side
                .chunks_exact(per_cell)
                .map(|c| c.iter().map(|v| v.norm_sq()).sum::<f64>() / per_cell as f64)
                .collect();
            cells.push(powers[cut.min(powers.len())..powers.len().saturating_sub(cut)].to_vec());
        }
    }
    // A sound hides more above it than below it: it falls by 10 dB for each band upwards and by 25 dB downwards.
    let (up, down) = (0.1, 10.0_f64.powf(-2.5));
    // It hides less and less after it: 60 dB less after 0.2 s.
    let after = 10.0_f64.powf(-0.3 * 0.1 * CELL as f64 / f64::from(rate) * 1000.0);
    cells.map(|mut bands| {
        for i in 1..bands.len() {
            let (below, here) = bands.split_at_mut(i);
            here[0].iter_mut().zip(&below[i - 1]).for_each(|(here, below)| *here += up * below);
        }
        for i in (1..bands.len()).rev() {
            let (here, above) = bands.split_at_mut(i);
            here[i - 1].iter_mut().zip(&above[0]).for_each(|(here, above)| *here += down * above);
        }
        for band in &mut bands {
            let mut hidden = 0.0_f64;
            for cell in band {
                hidden = (hidden * after).max(*cell);
                *cell = hidden;
            }
        }
        bands
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plain phase vocoder. Everybody knows its faults: a long window smears kicks, and a short one can't hold a bass.
    struct Vocoder {
        size: usize,
        hop: usize,
        /// Left and right turn together. If not, each goes its own way, and wide sounds get hollow.
        linked: bool,
        turned: [Vec<Complex>; 2],
        fresh: bool,
        sum: Vec<Frame>,
    }

    impl Vocoder {
        fn new(size: usize, linked: bool) -> Self {
            let turned = [vec![Complex::new(1.0, 0.0); size], vec![Complex::new(1.0, 0.0); size]];
            Self { size, hop: size / 8, linked, turned, fresh: true, sum: vec![SILENCE; size] }
        }

        fn window(&self, i: usize) -> f64 {
            0.5 - 0.5 * (TAU * i as f64 / self.size as f64).cos()
        }
    }

    impl Stretch for Vocoder {
        fn hop(&self) -> usize {
            self.hop
        }
        fn reach(&self) -> usize {
            self.size / 2 + self.hop
        }
        fn behind(&self) -> usize {
            self.size / 2
        }
        fn lead(&self) -> usize {
            7
        }
        fn begin(&mut self) {
            self.sum.fill(SILENCE);
            self.fresh = true;
        }
        fn grain(&mut self, material: &[Frame], _moved: usize, out: &mut [Frame]) {
            let mut turns = std::mem::take(&mut self.turned);
            let spectrum = |from: usize, of: &dyn Fn(Frame) -> f64| {
                let mut bins: Vec<Complex> =
                    (0..self.size).map(|i| Complex::new(of(material[from + i]) * self.window(i), 0.0)).collect();
                fft_in_place(&mut bins, false);
                bins
            };
            let unit = |c: Complex| {
                let size = c.norm_sq().sqrt();
                if size > 1e-12 { Complex::new(c.re / size, c.im / size) } else { Complex::new(1.0, 0.0) }
            };
            let conj = |c: Complex| Complex::new(c.re, -c.im);
            let mut made = Vec::new();
            for side in 0..2 {
                let guide: Box<dyn Fn(Frame) -> f64> = if self.linked {
                    Box::new(|f| f64::from(f[0] + 0.7 * f[1]))
                } else {
                    Box::new(move |f| f64::from(f[side]))
                };
                // The piece one hop earlier tells how far each note turns in one hop.
                let (now, before) = (spectrum(self.hop, &guide), spectrum(0, &guide));
                let mut bins = spectrum(self.hop, &|f| f64::from(f[side]));
                for (((bin, now), before), turned) in bins.iter_mut().zip(&now).zip(&before).zip(&mut turns[side]) {
                    // `turned` is the phase that the guide has in the sound that was made.
                    *turned = if self.fresh { unit(*now) } else { unit(turned.mul(unit(now.mul(conj(*before))))) };
                    *bin = bin.mul(turned.mul(conj(unit(*now))));
                }
                fft_in_place(&mut bins, true);
                made.push(bins);
            }
            self.turned = turns;
            self.fresh = false;
            for i in 0..self.size {
                // Eight squared windows add up to 3.
                let weight = self.window(i) / 3.0;
                self.sum[i][0] += (made[0][i].re * weight) as f32;
                self.sum[i][1] += (made[1][i].re * weight) as f32;
            }
            out.copy_from_slice(&self.sum[..self.hop]);
            self.sum.copy_within(self.hop.., 0);
            let kept = self.size - self.hop;
            self.sum[kept..].fill(SILENCE);
        }
    }

    const RATE: u32 = 48_000;

    fn by(machine: &mut dyn Stretch, piece: Piece, percent: f64, seconds: f64) -> (Vec<Frame>, Vec<Frame>, Vec<f64>) {
        let frames = (seconds * f64::from(RATE)) as usize;
        let ride = Ride::steady(0.0, percent);
        let material = piece.material(RATE, (frames as f64 * 1.2) as usize + 9000);
        let sound = play(machine, &material, &ride, frames);
        let wanted = piece.direct(RATE, &ride, frames, None, Taste::default());
        let at = piece
            .groove()
            .starts(RATE, material.len())
            .into_iter()
            .filter_map(|b| ride.when(b, frames - 24_000))
            .collect();
        (sound, wanted, at)
    }

    /// The known faults of the phase vocoder (Laroche and Dolson 1997): a longer window holds notes better and smears
    /// kicks more, and sides that turn apart make a wide sound hollow.
    #[test]
    fn the_faults_of_a_phase_vocoder_are_heard() {
        for percent in [-16.0, 4.0] {
            let kicks = |size: usize| {
                let (sound, wanted, at) = by(&mut Vocoder::new(size, true), Piece::Kicks, percent, 2.0);
                let found = hits(&sound, &wanted, RATE, &at, true);
                let worst = |of: fn(&Hit) -> f64| found.iter().map(of).fold(f64::NEG_INFINITY, f64::max);
                (worst(|hit| hit.rise), worst(|hit| hit.before))
            };
            let ((short, _), (long, before)) = (kicks(512), kicks(2048));
            assert!(before > -35.0, "{percent}%: {before} dB before the kick");
            assert!(short > 2.0 && long > short + 3.0, "{percent}%: slower by {short} and {long} ms");

            let chord = |size: usize, linked: bool| by(&mut Vocoder::new(size, linked), Piece::Chord, percent, 2.0).0;
            let (short, long) = (chord(512, true), chord(4096, true));
            let model = Model::new(Piece::Chord, RATE, &Ride::steady(0.0, percent), short.len());
            let (gurgles, holds) = (model.compare(&short), model.compare(&long));
            let why = format!("{percent}%: {gurgles:?} and {holds:?}");
            assert!(gurgles.moves > 3.0 && holds.moves < 0.5, "{why}");
            assert!(gurgles.added > holds.added + 20.0 && gurgles.rough > holds.rough + 20.0, "{why}");

            let part = Piece::Chord.material(RATE, short.len());
            let (linked, apart) = (hollow(&long, &part, RATE), hollow(&chord(4096, false), &part, RATE));
            assert!(apart.abs() > linked.abs() + 1.0, "{percent}%: {linked} and {apart}");
        }
    }
}
