//! The measures of the second exam. Each one compares what a machine made with the same song drawn directly.

use super::song::{Filter, window};
use crate::measure::fft::Complex;
use deck_core::Frame;
use std::f64::consts::TAU;

fn db(power: f64) -> f64 {
    10.0 * power.max(1e-30).log10()
}

// ---------------------------------------------------------------------------------------------------------------------
// Attacks

/// The bands in which attacks are looked for: where the body of a kick is, its click, a snare, and a hat.
const BANDS: [(f64, f64); 4] = [(45.0, 260.0), (900.0, 3500.0), (3500.0, 8000.0), (8000.0, 15_500.0)];
/// S sounds are in these.
pub const HIGH: &[usize] = &[2, 3];
/// No note has an overtone here, so breath is heard by itself.
pub const HIGHEST: &[usize] = &[3];

/// The energy of a sound in each band and on each side, added up from its start.
pub struct Edges {
    rate: f64,
    added: Vec<[Vec<f64>; 2]>,
}

impl Edges {
    pub fn new(sound: &[Frame], rate: u32) -> Self {
        Self::of(&BANDS, sound, rate)
    }

    fn of(bands: &[(f64, f64)], sound: &[Frame], rate: u32) -> Self {
        let rate = f64::from(rate);
        let side = |band: (f64, f64), side: usize| {
            // The highest band is cut twice, because there everything else is much louder.
            let mut filters = vec![Filter::band(band.0, band.1, rate); if band.0 > 5000.0 { 2 } else { 1 }];
            let mut sum = 0.0;
            let mut all = Vec::with_capacity(sound.len() + 1);
            all.push(0.0);
            for frame in sound {
                sum += filters.iter_mut().fold(f64::from(frame[side]), |x, filter| filter.next(x)).powi(2);
                all.push(sum);
            }
            all
        };
        Self { rate, added: bands.iter().map(|&band| [side(band, 0), side(band, 1)]).collect() }
    }

    /// The energy between two moments in seconds, on one side.
    pub fn side(&self, band: usize, side: usize, from: f64, to: f64) -> f64 {
        let added = &self.added[band][side];
        let until = |t: f64| {
            let place = (t * self.rate).clamp(0.0, (added.len() - 1) as f64);
            let i = (place as usize).min(added.len() - 2);
            added[i] + (added[i + 1] - added[i]) * (place - i as f64)
        };
        until(to) - until(from)
    }

    fn both(&self, band: usize, from: f64, to: f64) -> f64 {
        self.side(band, 0, from, to) + self.side(band, 1, from, to)
    }

    /// The step up at a moment, in dB: the mean power after it against the mean power before it. 20 dB is all that
    /// counts, because more can't be heard so close to a loud sound.
    fn step(&self, band: usize, at: f64, look: Look) -> f64 {
        let after = self.both(band, at, at + look.after) / look.after;
        let before = self.both(band, at - look.before, at) / look.before;
        db((after + 1e-15) / (before + 0.01 * after + 1e-15))
    }

    /// How loud it is around a moment, 4 times a millisecond.
    fn shape(&self, band: usize, at: f64, look: Look) -> Vec<f64> {
        let count = ((look.before + look.after) / 0.00025) as usize;
        let middle = |i: usize| at - look.before + i as f64 * 0.00025;
        (0..=count)
            .map(|i| self.both(band, middle(i) - look.blur / 2.0, middle(i) + look.blur / 2.0).max(0.0).sqrt())
            .collect()
    }
}

/// Where a kick is in a mix, in Hz: its deepest part, its low part, and the lower middle where it starts.
pub const KICK: [(f64, f64); 3] = [(25.0, 60.0), (60.0, 120.0), (120.0, 300.0)];

/// How a kick came out in one band of [`KICK`], in dB.
#[derive(Debug, Clone, Copy)]
pub struct Kicked {
    /// The 30 ms after its start against the 20 ms before it.
    pub rise: f64,
    /// Its first 80 ms.
    pub level: f64,
}

/// What each band of [`KICK`] does when a kick starts, at each moment.
pub fn kicked(sound: &[Frame], rate: u32, at: &[f64]) -> Vec<[Kicked; 3]> {
    let edges = Edges::of(&KICK, sound, rate);
    let look = Look { before: 0.020, after: 0.030, blur: 0.0 };
    let band =
        |band: usize, at: f64| Kicked { rise: edges.step(band, at, look), level: db(edges.both(band, at, at + 0.080)) };
    at.iter().map(|&at| [0, 1, 2].map(|i| band(i, at))).collect()
}

/// How far around an attack to look, in seconds.
#[derive(Clone, Copy)]
struct Look {
    before: f64,
    after: f64,
    blur: f64,
}

/// How one attack came out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attack {
    /// Which of the given moments.
    pub which: usize,
    /// How many ms it comes too late.
    pub late: f64,
    /// How many dB louder its first ms are.
    pub louder: f64,
    /// It is not there, or so soft that it is no attack any more.
    pub lost: bool,
}

/// How much two shapes are alike: 1 when one is the other at another volume.
fn alike(a: &[f64], b: &[f64]) -> f64 {
    let middle = |all: &[f64]| all.iter().sum::<f64>() / all.len() as f64;
    let (ma, mb) = (middle(a), middle(b));
    let (mut ab, mut aa, mut bb) = (0.0, 1e-30, 1e-30);
    for (a, b) in a.iter().zip(b) {
        ab += (a - ma) * (b - mb);
        aa += (a - ma).powi(2);
        bb += (b - mb).powi(2);
    }
    ab / f64::sqrt(aa * bb)
}

/// Looks for the attacks that belong at these moments, in seconds. Each one is looked for in the band where it stands
/// out most in the right sound. One that a louder drum hides there is left out. `wanted` has two right ways to play the
/// drums, and what lies between them is right too. `notes` is everything but the drums.
pub fn attacks(heard: &Edges, wanted: &[Edges; 2], notes: &Edges, at: &[f64]) -> Vec<Attack> {
    let mut found = Vec::new();
    for (which, &moment) in at.iter().enumerate() {
        let before = if which == 0 { 1.0 } else { moment - at[which - 1] };
        let after = at.get(which + 1).map_or(1.0, |next| next - moment);
        // Low waves are slow, so their attack takes longer.
        let look = |band: usize| {
            let [most_before, most_after, blur] =
                if band == 0 { [0.006, 0.012, 0.003] } else { [0.003, 0.005, 0.0006] };
            Look { before: (0.7 * before).min(most_before), after: (0.9 * after).min(most_after), blur }
        };
        let loud = |band: usize| wanted[0].both(band, moment, moment + look(band).after);
        let loudest = (0..BANDS.len()).map(loud).fold(0.0, f64::max);
        let clear = |band: usize| {
            let step = wanted.iter().map(|w| w.step(band, moment, look(band))).fold(f64::INFINITY, f64::min);
            // The time of a low attack is less sure, so another band is taken when there is one.
            // Notes swing against each other in many right ways. Where they are loud, a step says nothing about a drum.
            let Look { before, after, .. } = look(band);
            let quiet = notes.both(band, moment - before, moment + after) < 0.03 * loud(band) + 1e-12;
            if !quiet || loud(band) < 0.003 * loudest { 0.0 } else { step * if band == 0 { 0.6 } else { 1.0 } }
        };
        let Some(band) = (0..BANDS.len()).max_by(|&a, &b| clear(a).total_cmp(&clear(b))) else { continue };
        if clear(band) < 6.0 {
            continue;
        }
        let look = look(band);
        let most = (0.6 * before.min(after)).clamp(0.0025, 0.010);
        let right = wanted[0].shape(band, moment, look);
        let steps = (most / 0.00005) as i64;
        let (mut best, mut late) = (f64::NEG_INFINITY, 0.0);
        for step in -steps..=steps {
            let lag = step as f64 * 0.00005;
            let same = alike(&heard.shape(band, moment + lag, look), &right);
            if same > best + 1e-9 || (same > best - 1e-9 && lag.abs() < f64::abs(late)) {
                (best, late) = (same, lag);
            }
        }
        let first = |edges: &Edges, moment: f64| db(edges.both(band, moment, moment + look.after));
        let now = first(heard, moment + late);
        let [a, b] = [0, 1].map(|i| first(&wanted[i], moment));
        let louder = now - now.clamp(a.min(b), a.max(b));
        let step = wanted.iter().map(|w| w.step(band, moment, look)).fold(f64::INFINITY, f64::min);
        let lost = heard.step(band, moment + late, look) < 0.5 * step || louder < -10.0;
        found.push(Attack { which, late: late * 1000.0, louder, lost });
    }
    found
}

// ---------------------------------------------------------------------------------------------------------------------
// Notes

/// A sound with only what is below 1200 Hz, and few numbers a second. Notes are looked for in it.
pub struct Slow {
    pub rate: f64,
    pub sides: [Vec<f64>; 2],
}

impl Slow {
    pub fn new(sound: &[Frame], rate: u32) -> Self {
        let every = (f64::from(rate) / 2900.0).round() as usize;
        let slow = f64::from(rate) / every as f64;
        let half = 10 * every as i64;
        let cut = 1300.0 / f64::from(rate);
        let weights: Vec<f64> = (-half..=half)
            .map(|i| {
                let x = i as f64;
                let sinc = if i == 0 { 2.0 * cut } else { (TAU * cut * x).sin() / (std::f64::consts::PI * x) };
                sinc * (0.5 + 0.5 * (std::f64::consts::PI * x / (half + 1) as f64).cos())
            })
            .collect();
        let side = |side: usize| {
            (0..sound.len().div_ceil(every))
                .map(|n| {
                    let first = (n * every) as i64 - half;
                    let skipped = (-first).max(0) as usize;
                    let from = (first + skipped as i64) as usize;
                    let sum = sound[from.min(sound.len())..].iter().zip(&weights[skipped..]);
                    sum.map(|(frame, weight)| f64::from(frame[side]) * weight).sum()
                })
                .collect()
        };
        Self { rate: slow, sides: [side(0), side(1)] }
    }
}

/// A note as [`fit`] looks for it.
pub struct Tone<'a> {
    pub hz: f64,
    /// How loud each overtone is.
    pub overtones: &'a [f64],
    /// What lies below this many Hz is not used to find the pitch, because a kick is there.
    pub lowest: f64,
    /// How loud it is at a moment in seconds.
    pub volume: &'a dyn Fn(f64) -> f64,
}

/// Directions that are at right angles to each other.
#[derive(Default)]
struct Corner(Vec<Vec<f64>>);

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn take(from: &mut [f64], direction: &[f64], size: f64) {
    from.iter_mut().zip(direction).for_each(|(from, direction)| *from -= size * direction);
}

impl Corner {
    /// Adds what is new in a column, and says which part of its power that was.
    fn add(&mut self, mut column: Vec<f64>, others: &Self) -> f64 {
        let size = dot(&column, &column);
        for direction in others.0.iter().chain(&self.0) {
            let along = dot(&column, direction);
            take(&mut column, direction, along);
        }
        let left = dot(&column, &column);
        // What the others nearly hold already would only follow the noise.
        if left > 1e-3 * size && left > 0.0 {
            let one = 1.0 / left.sqrt();
            column.iter_mut().for_each(|c| *c *= one);
            self.0.push(column);
        }
        left / size.max(1e-30)
    }

    /// The power of a sound along all directions.
    fn holds(&self, sound: &[f64]) -> f64 {
        self.0.iter().map(|direction| dot(sound, direction).powi(2)).sum()
    }
}

/// The pitch and the level of one note between two moments.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    /// How many cents it is off. It is looked for up to [`FAR`] on each side.
    pub cents: f64,
    /// How many dB louder it is than in the right sound.
    pub louder: f64,
}

pub const FAR: f64 = 130.0;

/// Finds the pitch of `note`: the one with which it explains most of the sound, next to `others` and to what `drums`
/// hold. A note that shares most of its frequencies with others can't be told from them, and gives nothing.
pub fn fit(
    heard: &Slow,
    right: &Slow,
    drums: &[Slow],
    note: &Tone,
    others: &[Tone],
    from: f64,
    to: f64,
) -> Option<Found> {
    let first = (from * heard.rate).ceil() as usize;
    let size = ((to * heard.rate) as usize).min(heard.sides[0].len()).saturating_sub(first);
    let time = |i: usize| (first + i) as f64 / heard.rate;
    // Flat in the middle, with soft ends.
    let weights: Vec<f64> = (0..size)
        .map(|i| {
            let end = (i.min(size - 1 - i) as f64 + 0.5) / (0.2 * size as f64);
            if end < 1.0 { window((end * 500.0) as usize, 1000) } else { 1.0 }
        })
        .collect();
    let columns = |tone: &Tone, faster: f64, hz: std::ops::Range<f64>| -> Vec<(f64, Vec<f64>)> {
        let volume: Vec<f64> = (0..size).map(|i| weights[i] * (tone.volume)(time(i))).collect();
        (1..)
            .zip(tone.overtones)
            .filter(|(n, _)| hz.contains(&(f64::from(*n) * tone.hz)))
            .flat_map(|(n, level)| {
                let hz = f64::from(n) * tone.hz * faster;
                let step = Complex::new((TAU * hz / heard.rate).cos(), (TAU * hz / heard.rate).sin());
                let mut wave = Complex::new(1.0, 0.0);
                let (mut cos, mut sin) = (Vec::with_capacity(size), Vec::with_capacity(size));
                for volume in &volume {
                    cos.push(volume * wave.re);
                    sin.push(volume * wave.im);
                    wave = wave.mul(step);
                }
                [(level * level, cos), (level * level, sin)]
            })
            .collect()
    };
    let mut fixed = Corner::default();
    let nothing = Corner::default();
    for drums in drums {
        for side in &drums.sides {
            // Also 1 ms earlier and later. A drum may be that much off its time, and what is then left of a kick must
            // not count as a note.
            for shift in [3, 0, 6] {
                let at = |i: usize| (first + i + shift).checked_sub(3).and_then(|i| side.get(i)).unwrap_or(&0.0);
                fixed.add((0..size).map(|i| weights[i] * at(i)).collect(), &nothing);
            }
        }
    }
    for other in others {
        for (_, column) in columns(other, 1.0, 0.0..1150.0) {
            fixed.add(column, &nothing);
        }
    }
    for (_, column) in columns(note, 1.0, 0.0..note.lowest) {
        fixed.add(column, &nothing);
    }
    let own = note.lowest..1150.0;
    let (mut left, mut all, mut corner) = (0.0, 1e-30, Corner::default());
    for (power, column) in columns(note, 1.0, own.clone()) {
        left += power * corner.add(column, &fixed);
        all += power;
    }
    if left < 0.5 * all {
        return None;
    }
    let cut = |sound: &Slow| {
        [0, 1].map(|side| {
            let mut part: Vec<f64> = (0..size).map(|i| weights[i] * sound.sides[side][first + i]).collect();
            for direction in &fixed.0 {
                let along = dot(&part, direction);
                take(&mut part, direction, along);
            }
            part
        })
    };
    let holds = |sound: &[Vec<f64>; 2], cents: f64| {
        let mut corner = Corner::default();
        for (_, column) in columns(note, 2.0_f64.powf(cents / 1200.0), own.clone()) {
            corner.add(column, &fixed);
        }
        corner.holds(&sound[0]) + corner.holds(&sound[1])
    };
    let sound = cut(heard);
    // A quarter of a turn from one end to the other is where the sum begins to fall.
    let step = (0.25 / ((to - from) * note.hz * 2.0) * 1731.0).min(20.0);
    let count = (FAR / step).ceil() as i64;
    let (mut cents, mut most) = (0.0, 0.0);
    for i in -count..=count {
        let now = holds(&sound, i as f64 * step);
        if now > most {
            (cents, most) = (i as f64 * step, now);
        }
    }
    let mut step = step;
    while step > 0.2 {
        step /= 2.0;
        for way in [-step, step] {
            let now = holds(&sound, cents + way);
            if now > most {
                (cents, most) = (cents + way, now);
                break;
            }
        }
    }
    let cents = cents.clamp(-FAR, FAR);
    Some(Found { cents, louder: db(most) - db(holds(&cut(right), 0.0)) })
}

/// A partial that should keep one pitch, on one side: the sound turned back by that pitch, for `size` seconds.
pub(super) fn partial(sound: &Slow, side: usize, hz: f64, from: f64, size: f64) -> Complex {
    let first = (from * sound.rate) as usize;
    let count = (size * sound.rate) as usize;
    let mut sum = Complex::default();
    for (i, value) in sound.sides[side].iter().skip(first).take(count).enumerate() {
        let (sin, cos) = (TAU * ((first + i) as f64 * hz / sound.rate).fract()).sin_cos();
        let value = 2.0 * window(i, count) / count as f64 * value;
        sum = sum.add(Complex::new(value * cos, -value * sin));
    }
    sum
}

/// How one overtone of a note is on each side: a wave that is turned back by the turns that it should have made, and
/// added up under a window.
pub(super) fn turned_back(sound: &[Frame], turns: &[f64], overtone: f64) -> [Complex; 2] {
    let size = sound.len().min(turns.len());
    let mut sum = [Complex::default(); 2];
    for (i, (frame, turns)) in sound.iter().zip(turns).enumerate() {
        let (sin, cos) = (TAU * (overtone * turns).fract()).sin_cos();
        let weight = 2.0 * window(i, size) / size as f64;
        for (sum, side) in sum.iter_mut().zip(frame) {
            let value = weight * f64::from(*side);
            *sum = sum.add(Complex::new(value * cos, -value * sin));
        }
    }
    sum
}

/// How a wave `a` is turned against a wave `b`, in turns between -0.5 and 0.5.
pub(super) fn between(a: Complex, b: Complex) -> f64 {
    let turned = a.mul(Complex::new(b.re, -b.im));
    turned.im.atan2(turned.re) / TAU
}

/// One moment of a voice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sung {
    /// Seconds after its start.
    pub at: f64,
    /// How many cents it is off.
    pub cents: f64,
    /// How many dB louder it is.
    pub louder: f64,
}

/// Follows a voice whose pitch moves all the time. `turns` says how it should turn, from frame `first` on.
pub fn follow(heard: &[Frame], wanted: &[Frame], rate: u32, first: usize, turns: &[f64]) -> Vec<Sung> {
    const OVERTONES: usize = 4;
    let rate = f64::from(rate);
    let (size, hop) = ((0.040 * rate) as usize, (0.020 * rate) as usize);
    // The soft start and end of the note are left out.
    let places: Vec<usize> = (hop..turns.len().saturating_sub(size + hop)).step_by(hop).collect();
    let both = |sound: &[Frame], at: usize, n: usize| {
        let [left, right] = turned_back(&sound[first + at..first + at + size], &turns[at..], n as f64);
        left.add(right)
    };
    let all: Vec<[[Complex; 2]; OVERTONES]> =
        places.iter().map(|&at| std::array::from_fn(|n| [both(heard, at, n + 1), both(wanted, at, n + 1)])).collect();
    let power = |now: &[[Complex; 2]; OVERTONES], which: usize| now.iter().map(|n| n[which].norm_sq()).sum::<f64>();
    all.windows(2)
        .zip(&places)
        .map(|(pair, &at)| {
            let (mut sum, mut weights) = (0.0, 1e-30);
            for (n, (old, new)) in pair[0].iter().zip(&pair[1]).enumerate() {
                // Against the right sound, so what the breath and a filter do to both goes away.
                let further = between(new[0], new[1]) - between(old[0], old[1]);
                let further = further - further.round();
                let weight = new[1].norm_sq() * ((n + 1) as f64).powi(2);
                sum += weight * further / (n + 1) as f64;
                weights += weight;
            }
            let wanted = (turns[at + hop + size / 2] - turns[at + size / 2]).max(1e-9);
            let louder = db(power(&pair[1], 0)) - db(power(&pair[1], 1));
            Sung {
                at: (at + hop) as f64 / rate,
                cents: 1200.0 * (1.0 + sum / weights / wanted).max(0.1).log2(),
                louder,
            }
        })
        .collect()
}

/// How many dB louder the highs are between two moments. `wanted` has the same song with another noise in each, because
/// one noise is never exactly as loud as another. What is far below `loud` can't be heard and counts as silence.
pub fn highs(heard: &Edges, wanted: &[Edges; 2], bands: &[usize], loud: f64, from: f64, to: f64) -> f64 {
    let level = |edges: &Edges| high_power(edges, bands, from, to);
    let right = 0.5 * (level(&wanted[0]) + level(&wanted[1]));
    db((level(heard) + 0.003 * loud) / (right + 0.003 * loud))
}

/// The mean power of the highs between two moments in the right sound.
pub fn high_power(wanted: &Edges, bands: &[usize], from: f64, to: f64) -> f64 {
    bands.iter().map(|&band| wanted.both(band, from, to)).sum::<f64>() / (to - from)
}
