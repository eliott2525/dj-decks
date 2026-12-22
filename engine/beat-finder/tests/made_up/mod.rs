//! Whole tracks that we calculate ourselves, so that we know where each kick starts.
#![allow(dead_code)]

use deck_core::{Frame, Track};
use std::f64::consts::TAU;
use std::sync::Arc;

/// Random numbers that are the same each time for the same seed.
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Random {
        Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x1234_5678_9abc_def0)
    }

    fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// From 0 to 1.
    pub fn unit(&mut self) -> f64 {
        (self.bits() >> 11) as f64 / (1_u64 << 53) as f64
    }

    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    pub fn chance(&mut self, part: f64) -> bool {
        self.unit() < part
    }

    pub fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.bits() as usize % from.len()]
    }

    /// Around 0, mostly between -1 and 1, as people miss a beat.
    pub fn human(&mut self) -> f64 {
        (0..12).map(|_| self.unit()).sum::<f64>() - 6.0
    }
}

/// Where the drums are in a bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Style {
    /// A kick on each beat, as in house and techno.
    House,
    /// Kicks on 1 and 3-and, snares on 2 and 4, as in drum and bass.
    DrumAndBass,
    /// Kicks off the beat too, snares on 2 and 4, as in garage and breaks.
    Broken,
}

/// Everything that makes one track.
#[derive(Debug, Clone)]
pub struct Recipe {
    pub seed: u64,
    pub rate: u32,
    pub seconds: f64,
    pub bpm: f64,
    /// Time of the first beat.
    pub first: f64,
    pub style: Style,
    /// How long the kick takes to reach its full volume, in ms.
    pub attack_ms: f64,
    pub click: f64,
    /// Beats at the start without a kick.
    pub intro: usize,
    /// From and to which beat there are no drums.
    pub pause: (usize, usize),
    /// 0.5 is straight. 0.66 plays every second sixteenth much later.
    pub swing: f64,
    pub hats: f64,
    /// The bass between the kicks.
    pub offbeat_bass: f64,
    /// A bass on each sixteenth.
    pub rolling_bass: f64,
    pub pads: f64,
    pub tune: f64,
    pub noise: f64,
    /// How much a loud master squeezes everything together. 0 is not at all.
    pub squeeze: f64,
    pub volume: f64,
    /// Whether the kick pushes the bass and the pads down for a moment, as in most dance music.
    pub duck: bool,
    /// How far each hit is from its place, in ms.
    pub human_ms: f64,
    /// How far the tempo wanders, as a part of it.
    pub wander: f64,
}

impl Recipe {
    /// A plain house track.
    pub fn plain(seed: u64, bpm: f64, seconds: f64) -> Recipe {
        Recipe {
            seed,
            rate: 44_100,
            seconds,
            bpm,
            first: 0.1,
            style: Style::House,
            attack_ms: 0.5,
            click: 0.2,
            intro: 0,
            pause: (0, 0),
            swing: 0.5,
            hats: 0.15,
            offbeat_bass: 0.0,
            rolling_bass: 0.0,
            pads: 0.0,
            tune: 0.0,
            noise: 0.001,
            squeeze: 0.0,
            volume: 0.8,
            duck: false,
            human_ms: 0.0,
            wander: 0.0,
        }
    }

    /// Any track of dance music, 5 to 8 minutes long.
    pub fn random(seed: u64) -> Recipe {
        let r = &mut Random::new(seed);
        let style = r.pick(&[Style::House, Style::House, Style::House, Style::DrumAndBass, Style::Broken]);
        let bpm = match style {
            Style::House => r.between(95.0, 178.0),
            Style::DrumAndBass => r.between(160.0, 179.0),
            Style::Broken => r.between(95.0, 145.0),
        };
        // Most music is made at a round tempo. Records and old edits are not.
        let bpm = match r.pick(&[0, 0, 1, 2, 3, 3]) {
            0 => bpm.round(),
            1 => (bpm * 2.0).round() / 2.0,
            2 => (bpm * 10.0).round() / 10.0,
            _ => (bpm * 1000.0).round() / 1000.0,
        };
        let seconds = r.between(300.0, 480.0);
        let beats = (seconds * bpm / 60.0) as usize;
        let intro = if r.chance(0.5) { 16 * r.pick(&[1, 2, 4, 6]) } else { 0 };
        let from = 16 * (beats / 32);
        let bass = r.pick(&[0, 1, 2]);
        Recipe {
            seed,
            rate: r.pick(&[44_100, 44_100, 44_100, 48_000, 96_000]),
            seconds,
            bpm,
            first: r.between(0.0, 0.6),
            style,
            attack_ms: r.pick(&[0.2, 1.0, 3.0, 6.0, 10.0]),
            click: r.pick(&[0.0, 0.1, 0.3]),
            intro,
            pause: if r.chance(0.7) { (from, from + 16 * r.pick(&[1, 2, 4])) } else { (0, 0) },
            swing: r.pick(&[0.5, 0.5, 0.56, 0.62, 0.66]),
            hats: r.between(0.05, 0.35),
            offbeat_bass: if bass == 1 { r.between(0.2, 0.6) } else { 0.0 },
            rolling_bass: if bass == 2 { r.between(0.15, 0.4) } else { 0.0 },
            pads: r.between(0.0, 0.25),
            tune: r.between(0.0, 0.25),
            noise: r.pick(&[0.0, 0.003, 0.02]),
            squeeze: r.pick(&[0.0, 0.0, 1.0, 1.0, 3.0]),
            volume: r.pick(&[0.9, 0.9, 0.5, 0.01]),
            duck: r.chance(0.6),
            human_ms: 0.0,
            wander: 0.0,
        }
    }

    /// People who play together without a click in their ears.
    pub fn live(seed: u64) -> Recipe {
        let mut recipe = Recipe::random(seed);
        let r = &mut Random::new(seed ^ 0xffff);
        recipe.style = r.pick(&[Style::House, Style::Broken]);
        recipe.bpm = r.between(85.0, 140.0);
        recipe.seconds = r.between(120.0, 300.0);
        recipe.human_ms = r.between(4.0, 12.0);
        recipe.wander = r.between(0.01, 0.04);
        recipe
    }
}

/// A finished track, and the time in seconds of each beat. Hits lie exactly on them, unless a human plays.
pub struct MadeUp {
    pub track: Arc<Track>,
    pub beats: Vec<f64>,
    /// The beats with a kick or a snare on them.
    pub hit: Vec<f64>,
}

pub fn make(recipe: &Recipe) -> MadeUp {
    let r = &mut Random::new(recipe.seed ^ 0xabcd);
    let rate = f64::from(recipe.rate);
    let mut out = vec![0.0_f32; (recipe.seconds * rate) as usize];
    // The bass and the pads apart, because the kicks push them down.
    let mut soft = out.clone();
    let mut kicked = Vec::new();

    let kick = kick(recipe, r);
    let snare = snare(rate, r);
    let hat = hat(rate, 0.03, r);
    let open_hat = hat_long(rate, r);
    let key = 40.0 * 2_f64.powf(r.unit());
    let bass: Vec<Vec<f32>> = [0, 0, 3, 5, 7]
        .iter()
        .map(|semi| bass(rate, key * 2_f64.powf(f64::from(*semi) / 12.0), 0.35 * 60.0 / recipe.bpm))
        .collect();

    // The beats. A live band drifts slowly around its tempo.
    let mut beats = Vec::new();
    let (mut time, mut drift) = (recipe.first, 0.0);
    while time < recipe.seconds {
        beats.push(time);
        if recipe.wander == 0.0 {
            time = recipe.first + beats.len() as f64 * 60.0 / recipe.bpm;
        } else {
            drift = 0.97 * drift + 0.25 * recipe.wander * r.human();
            time += 60.0 / recipe.bpm * (1.0 + drift);
        }
    }

    let mut hit = Vec::new();
    for (i, &beat) in beats.iter().enumerate() {
        let gap = beats.get(i + 1).map_or(60.0 / recipe.bpm, |next| next - beat);
        let drums = i >= recipe.intro && !(recipe.pause.0..recipe.pause.1).contains(&i);
        // Every eighth bar ends with a small change, as DJs know it.
        let fill = i % 32 == 31;
        let miss = |r: &mut Random| recipe.human_ms / 1000.0 * r.human();
        let mix = |to: &mut [f32], sound: &[f32], at: f64, volume: f64| {
            let start = (at * rate).round().max(0.0) as usize;
            for (to, from) in to.iter_mut().skip(start).zip(sound) {
                *to += from * volume as f32;
            }
        };
        let mut add = |sound: &[f32], at: f64, volume: f64| mix(&mut out, sound, at, volume);
        let sixteenth = |n: usize| beat + gap * [0.0, recipe.swing / 2.0, 0.5, 0.5 + recipe.swing / 2.0][n];

        if drums {
            let place = i % 4;
            let (kicks, snared): (&[f64], bool) = match recipe.style {
                Style::House => (if fill { &[0.0, 0.75] } else { &[0.0] }, place % 2 == 1),
                Style::DrumAndBass => (
                    match place {
                        0 => &[0.0],
                        2 => &[0.5],
                        _ => &[],
                    },
                    place % 2 == 1,
                ),
                Style::Broken => (
                    match place {
                        0 => &[0.0],
                        1 => &[0.75],
                        2 => &[0.5],
                        _ => &[],
                    },
                    place % 2 == 1,
                ),
            };
            for part in kicks {
                let at = beat + part * gap + miss(r);
                add(&kick, at, 0.9);
                kicked.push(at);
            }
            if snared {
                add(&snare, beat + miss(r), if recipe.style == Style::House { 0.3 } else { 0.7 });
            }
            if snared || kicks.contains(&0.0) {
                hit.push(beat);
            }
        }
        // Hats and bass start before the kicks do, and fall silent in part of the pause.
        if drums || i % 32 < 24 {
            for n in 0..4 {
                add(&hat, sixteenth(n) + miss(r), recipe.hats * r.between(0.4, 1.0));
            }
            add(&open_hat, sixteenth(2) + miss(r), recipe.hats);
        }
        let note = &bass[(i / 8) % bass.len()];
        if recipe.offbeat_bass > 0.0 && (drums || i % 64 >= 16) {
            mix(&mut soft, note, sixteenth(2) + miss(r), recipe.offbeat_bass);
        }
        if recipe.rolling_bass > 0.0 && (drums || i % 64 >= 16) {
            for n in 1..4 {
                mix(&mut soft, note, sixteenth(n) + miss(r), recipe.rolling_bass);
            }
        }
        // A tune with notes on any sixteenth, soft or sharp.
        for n in 0..4 {
            if recipe.tune > 0.0 && r.chance(0.3) {
                let hz = 220.0 * 2_f64.powf((r.unit() * 24.0).floor() / 12.0);
                let rise = r.pick(&[0.002, 0.02]);
                add(&tone(rate, hz, rise, r.between(0.1, 0.5)), sixteenth(n) + miss(r), recipe.tune);
            }
        }
        if recipe.pads > 0.0 && i % 16 == 0 {
            let root = key * 4.0 * r.pick(&[1.0, 1.2, 1.335, 1.5]);
            for part in [1.0, 1.5, 2.0] {
                mix(&mut soft, &pad(rate, root * part, 16.0 * gap), beat, recipe.pads / 3.0);
            }
        }
    }

    if recipe.duck {
        for at in kicked {
            let start = (at * rate).round().max(0.0) as usize;
            for (i, x) in soft.iter_mut().skip(start).take((0.12 * rate) as usize).enumerate() {
                let t = i as f64 / rate;
                *x *= (0.15 + 0.85 * (t / 0.12).powi(2)) as f32;
            }
        }
    }
    for (to, from) in out.iter_mut().zip(&soft) {
        *to += from;
    }
    drop(soft);

    let peak = 1.3_f32;
    let (mut writer, track) = Track::new(recipe.rate, Some(out.len() as u64));
    let mut frames: Vec<Frame> = Vec::with_capacity(4096);
    for piece in out.chunks(4096) {
        frames.clear();
        frames.extend(piece.iter().map(|x| {
            let mut x = x / peak + (recipe.noise * (r.unit() - 0.5)) as f32;
            if recipe.squeeze > 0.0 {
                let much = recipe.squeeze as f32;
                x = (x * (1.0 + much)).tanh() / (1.0 + much).tanh();
            }
            let x = x * recipe.volume as f32;
            [x, 0.95 * x]
        }));
        writer.push(&frames).expect("a made-up track isn't that long");
    }
    writer.finish();
    MadeUp { track, beats, hit }
}

/// `f(time in the sound)`, for `seconds`, with a short fade at the end.
fn sound(rate: f64, seconds: f64, mut f: impl FnMut(f64) -> f64) -> Vec<f32> {
    let frames = (seconds * rate) as usize;
    (0..frames)
        .map(|i| {
            let left = (frames - i) as f64 / rate;
            (f(i as f64 / rate) * (left / 0.005).min(1.0)) as f32
        })
        .collect()
}

fn kick(recipe: &Recipe, r: &mut Random) -> Vec<f32> {
    let (low, high) = (r.between(42.0, 60.0), r.between(120.0, 400.0));
    let (fall, length) = (r.between(0.015, 0.045), r.between(0.06, 0.18));
    let attack = recipe.attack_ms / 1000.0;
    let mut dice = Random::new(recipe.seed ^ 0x77);
    sound(f64::from(recipe.rate), 0.35, |t| {
        let turns = low * t + (high - low) * fall * (1.0 - (-t / fall).exp());
        let body = (TAU * turns).sin() * (-t / length).exp();
        let click = recipe.click * (dice.unit() - 0.5) * 2.0 * (-t / 0.003).exp();
        (body + click) * (t / attack).min(1.0)
    })
}

fn snare(rate: f64, r: &mut Random) -> Vec<f32> {
    let mut dice = Random::new(r.bits());
    let hz = r.between(160.0, 220.0);
    sound(rate, 0.2, |t| {
        (0.5 * (TAU * hz * t).sin() * (-t / 0.04).exp() + (dice.unit() - 0.5) * (-t / 0.06).exp())
            * (t / 0.0005).min(1.0)
    })
}

fn hat(rate: f64, length: f64, r: &mut Random) -> Vec<f32> {
    let mut dice = Random::new(r.bits());
    let mut last = 0.0;
    sound(rate, 5.0 * length, |t| {
        let now = dice.unit() - 0.5;
        // The change from one number to the next holds mostly high sounds.
        let high = now - last;
        last = now;
        high * (-t / length).exp()
    })
}

fn hat_long(rate: f64, r: &mut Random) -> Vec<f32> {
    hat(rate, 0.05, r)
}

fn bass(rate: f64, hz: f64, seconds: f64) -> Vec<f32> {
    sound(rate, seconds, |t| {
        let wave = |n: f64| (TAU * hz * n * t).sin() / n;
        (wave(1.0) + wave(2.0) + wave(3.0) + wave(4.0)) * 0.7 * (t / 0.004).min(1.0)
    })
}

fn tone(rate: f64, hz: f64, rise: f64, seconds: f64) -> Vec<f32> {
    sound(rate, seconds, |t| {
        ((TAU * hz * t).sin() + 0.4 * (TAU * 2.0 * hz * t).sin()) * (t / rise).min(1.0) * (-t / 0.2).exp()
    })
}

fn pad(rate: f64, hz: f64, seconds: f64) -> Vec<f32> {
    sound(rate, seconds, |t| (TAU * hz * t).sin() * (t / 0.5).min(1.0) * ((seconds - t) / 0.5).clamp(0.0, 1.0))
}
