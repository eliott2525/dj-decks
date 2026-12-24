//! Hands that do anything: scripts of moves made from a seed, and every rule that must hold whatever they do.
//!
//! The same seed always gives the same script, on every computer. When a rule breaks, [`shortest`] leaves out moves for as
//! long as it still breaks, so that a person can read what is left.

use crate::leaks::{self, Instead};
use crate::signals::{Random, impulse, noise, note};
use crate::{Heard, Mix, at, play};
use mixer_core::{CEILING, Channel, Control, Frame, Meters, Move};

/// Two sounds, a script, and the sizes of the blocks. Everything that is needed to play the same thing again.
#[derive(Debug, Clone)]
pub struct Scene {
    pub rate: u32,
    /// In the order of their moments.
    pub moves: Vec<Move>,
    pub sound: [Vec<Frame>; 2],
    pub blocks: Vec<usize>,
}

impl Scene {
    pub fn frames(&self) -> usize {
        self.sound[0].len()
    }

    /// Plays it through a new mixer. Also gives what the lights show at the end.
    pub fn hear<M: Mix>(&self, make: &impl Fn(u32) -> M) -> (Heard, Meters) {
        let mut mix = make(self.rate);
        let heard = self.through(&mut mix);
        (heard, mix.meters())
    }

    /// Plays it through this mixer.
    pub fn through(&self, mix: &mut impl Mix) -> Heard {
        play(mix, &self.moves, [&self.sound[0], &self.sound[1]], &self.blocks)
    }

    /// Adds moves and puts all of them in the order of their moments. Moves of the same moment keep their order, and the
    /// new ones come last.
    pub fn with(mut self, more: impl IntoIterator<Item = Move>) -> Self {
        self.moves.extend(more);
        self.moves.sort_by_key(|m| m.at);
        self
    }
}

/// How many moves may fall into one block. The queue holds 256. With more, a move would come late by an amount that
/// depends on the size of the block, and the rule about block sizes wouldn't hold for it.
const MOST: usize = 200;
/// The largest block of a random script.
const LARGEST: usize = 1024;

/// The rates of a sound card, with the two that few people use.
const RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

/// A place for a control: often an end, the middle, or almost an end, and sometimes not a place at all.
pub fn place(random: &mut Random, control: Control) -> f32 {
    let (low, start, high) = control.range();
    let way = high - low;
    match random.below(16) {
        0 | 1 => low,
        2 | 3 => high,
        4 => start,
        // Inside the last hundredth, where a slider must already be closed.
        5 => low + way * 0.01 * random.unit(),
        6 => high - way * 0.01 * random.unit(),
        // Just outside of it.
        7 => low + way * (0.01 + 0.01 * random.unit()),
        8 => [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30, low - 5.0, high + 5.0][random.below(6)],
        _ => low + way * random.unit(),
    }
}

/// A script and two sounds from a seed.
pub fn scene(seed: u64) -> Scene {
    let mut random = Random::new(seed.wrapping_mul(0x5851_f42d_4c95_7f2d));
    let rate = RATES[random.below(RATES.len())];
    let ms = |x: f32| (x * rate as f32 / 1000.0) as usize;
    // Every tenth script is longer than the longest echo, for faults that come late.
    let length = if seed % 10 == 9 { 4200.0 } else { 200.0 };
    let frames = ms(length + 200.0 * random.unit());
    let mut moves = Vec::new();

    // A new mixer is silent. So most volumes are opened first, or there would be little to test.
    for control in Control::ALL {
        let volume = matches!(control, Control::Slider(_) | Control::Main | Control::Phones);
        if volume && random.below(8) > 0 {
            moves.push(at(0, control, 0.3 + 0.7 * random.unit()));
        } else if random.below(2) == 0 {
            moves.push(at(0, control, place(&mut random, control)));
        }
    }
    for _ in 0..4 + random.below(16) {
        let start = random.below(frames);
        let control = Control::ALL[random.below(Control::ALL.len())];
        let (low, _, high) = control.range();
        match random.below(8) {
            // From place to place, in no time.
            0 | 1 => moves.push(at(start, control, place(&mut random, control))),
            // A hand that needs a while.
            2 | 3 => {
                let (from, to) = (place(&mut random, control), place(&mut random, control));
                let count = 5 + random.below(40);
                let apart = ms(1.0 + 4.0 * random.unit());
                for i in 0..=count {
                    let value = from + (to - from) * i as f32 / count as f32;
                    moves.push(at(start + i * apart, control, value));
                }
            }
            // A worn slider, or a hand that isn't still.
            4 => {
                let (middle, width) = (place(&mut random, control), (high - low) * [0.005, 0.01, 0.1][random.below(3)]);
                for i in 0..10 + random.below(50) {
                    let value = middle + width * random.unit();
                    moves.push(at(start + i * ms(0.7), control, value));
                }
            }
            // Everything at once.
            5 => {
                for c in Control::ALL {
                    moves.push(at(start, c, place(&mut random, c)));
                }
            }
            // Many moves in one step. Only the last one counts.
            6 => {
                for _ in 0..2 + random.below(60) {
                    moves.push(at(start + random.below(16), control, place(&mut random, control)));
                }
            }
            // A slider closes. This is the case that the whole project is about, so it happens often.
            _ => {
                let channel = Channel::ALL[random.below(2)];
                moves.push(at(start, Control::Slider(channel), 0.01 * random.unit()));
            }
        }
    }
    moves.sort_by_key(|m| m.at);
    thin(&mut moves, LARGEST);

    let sound = [0, 1].map(|i| sound(&mut random, seed ^ i, rate, frames));
    let blocks = match random.below(3) {
        0 => vec![[1, 7, 16, 64, 127, 256, 512, LARGEST][random.below(8)]],
        _ => (0..20).map(|_| random.below(LARGEST)).chain([1]).collect(),
    };
    Scene { rate, moves, sound, blocks }
}

/// Leaves out moves where too many come together for the queue, in blocks of up to `largest` frames.
pub fn thin(moves: &mut Vec<Move>, largest: usize) {
    // Two of the longest steps more, because moves are sent early.
    let window = largest as u64 + 128;
    let mut kept: Vec<Move> = Vec::with_capacity(moves.len());
    for &m in moves.iter() {
        let crowded = kept.len() >= MOST && kept[kept.len() - MOST].at + window > m.at;
        if !crowded {
            kept.push(m);
        }
    }
    *moves = kept;
}

fn sound(random: &mut Random, seed: u64, rate: u32, frames: usize) -> Vec<Frame> {
    let level = [0.05, 0.5, 1.0, 8.0][random.below(4)];
    let mut sound = match random.below(4) {
        0 => note(f64::from(30.0 + 8000.0 * random.unit().powi(3)), f64::from(level), rate, frames),
        1 => impulse(level, random.below(frames), frames),
        _ => noise(seed, level, frames),
    };
    // One time in four, something in front of the mixer is broken for a while.
    if random.below(4) == 0 {
        let start = random.below(frames);
        let end = (start + random.below(3000)).min(frames);
        let kind = Instead::ALL[random.below(Instead::ALL.len())];
        kind.fill(&mut sound[start..end], seed);
    }
    sound
}

/// A mixer whose lights are looked at after each block.
pub struct Watched<M> {
    mix: M,
    /// The first bad thing that a light showed.
    pub fault: Option<String>,
}

impl<M> Watched<M> {
    pub fn new(mix: M) -> Self {
        Self { mix, fault: None }
    }
}

impl<M: Mix> Mix for Watched<M> {
    fn rate(&self) -> u32 {
        self.mix.rate()
    }
    fn delay(&self) -> usize {
        self.mix.delay()
    }
    fn turn(&mut self, m: Move) -> Result<(), Move> {
        self.mix.turn(m)
    }
    fn render(&mut self, sound: [&[Frame]; 2], room: &mut [Frame], phones: &mut [Frame]) {
        self.mix.render(sound, room, phones);
        if self.fault.is_none() {
            self.fault = lights(&self.mix.meters()).err();
        }
    }
    fn meters(&self) -> Meters {
        self.mix.meters()
    }
}

/// The lights show numbers that are finite and not negative, and a limiter never makes a sound louder.
pub fn lights(m: &Meters) -> Result<(), String> {
    let good = [m.channels[0], m.channels[1], m.room, m.phones].iter().all(|x| x.is_finite() && *x >= 0.0);
    let held = [m.room_held, m.phones_held].iter().all(|x| (0.0..=1.0).contains(x));
    if good && held { Ok(()) } else { Err(format!("a light shows a bad number: {m:?}")) }
}

/// No bad number, and nothing above the ceiling.
pub fn good_numbers(name: &str, sound: &[Frame]) -> Result<(), String> {
    match sound.iter().position(|x| x.iter().any(|v| !v.is_finite() || v.abs() > CEILING)) {
        None => Ok(()),
        Some(i) => Err(format!("{name}, frame {i}: {:?} is not allowed to come out", sound[i])),
    }
}

/// The same control of the other channel. What is there once stays what it is.
pub fn swapped(control: Control) -> Control {
    let of = |make: fn(Channel) -> Control, channel| make(leaks::other(channel));
    match control {
        Control::Gain(c) => of(Control::Gain, c),
        Control::Low(c) => of(Control::Low, c),
        Control::Mid(c) => of(Control::Mid, c),
        Control::High(c) => of(Control::High, c),
        Control::Filter(c) => of(Control::Filter, c),
        Control::Slider(c) => of(Control::Slider, c),
        Control::Cue(c) => of(Control::Cue, c),
        Control::Echo(c) => of(Control::Echo, c),
        Control::Reverb(c) => of(Control::Reverb, c),
        once => once,
    }
}

/// Both channels are built the same. So when both sounds and all hands change places, the same comes out in every bit.
pub fn channels_alike<M: Mix>(make: &impl Fn(u32) -> M, scene: &Scene, base: &(Heard, Meters)) -> Result<(), String> {
    let mut other = scene.clone();
    other.sound.swap(0, 1);
    other.moves.iter_mut().for_each(|m| m.control = swapped(m.control));
    let (heard, meters) = other.hear(make);
    leaks::same("the room with A and B changed over", &base.0.room, &heard.room, 0..scene.frames())?;
    leaks::same("the headphones with A and B changed over", &base.0.phones, &heard.phones, 0..scene.frames())?;
    let [a, b] = meters.channels;
    if [b, a].map(f32::to_bits) == base.1.channels.map(f32::to_bits) {
        Ok(())
    } else {
        Err(format!("the lights with A and B changed over: {:?} and {:?}", base.1.channels, meters.channels))
    }
}

/// Every rule that always holds, for one script.
pub fn check<M: Mix>(make: &impl Fn(u32) -> M, scene: &Scene, seed: u64) -> Result<(), String> {
    let mut watched = Watched::new(make(scene.rate));
    let heard = scene.through(&mut watched);
    let meters = watched.meters();
    if let Some(fault) = watched.fault {
        return Err(fault);
    }
    good_numbers("the room", &heard.room)?;
    good_numbers("the headphones", &heard.phones)?;

    let mut other = scene.clone();
    other.blocks = if scene.blocks == [64] { vec![127] } else { vec![64] };
    let (again, _) = other.hear(make);
    leaks::same("the room in other blocks", &heard.room, &again.room, 0..scene.frames())?;
    leaks::same("the headphones in other blocks", &heard.phones, &again.phones, 0..scene.frames())?;

    let base = (heard, meters);
    channels_alike(make, scene, &base)?;
    let mut random = Random::new(seed);
    for channel in Channel::ALL {
        let kind = Instead::ALL[random.below(Instead::ALL.len())];
        leaks::room_twin(make, scene, &base, channel, kind)?;
        leaks::uncued_twin(make, scene, &base, channel, kind)?;
    }
    leaks::phones_side_twin(make, scene, &base, seed)?;
    leaks::cue_twin(make, scene, &base, seed)?;
    Ok(())
}

/// Leaves out moves for as long as `fails` still says yes: first large pieces, then single moves. It stops after `tries`,
/// because each try plays the script some times and a person waits for the answer.
pub fn shortest(scene: &Scene, mut tries: usize, fails: impl Fn(&Scene) -> bool) -> Scene {
    let mut best = scene.clone();
    let mut piece = best.moves.len().div_ceil(2);
    while piece > 0 && tries > 0 {
        let mut start = 0;
        while start < best.moves.len() && tries > 0 {
            let mut less = best.clone();
            less.moves.drain(start..(start + piece).min(best.moves.len()));
            tries -= 1;
            if fails(&less) { best = less } else { start += piece }
        }
        piece /= 2;
    }
    best
}

/// The seeds to try: `MIXER_SEEDS=0-20` in the environment, or `small` when it isn't there.
pub fn seeds(small: std::ops::RangeInclusive<u64>) -> std::ops::RangeInclusive<u64> {
    let Ok(text) = std::env::var("MIXER_SEEDS") else { return small };
    let (first, last) = text.split_once('-').unwrap_or((&text, &text));
    let number = |x: &str| x.trim().parse::<u64>().expect("MIXER_SEEDS looks like 0-20");
    number(first)..=number(last)
}

/// Tries all rules with this seed. The fault, when there is one, comes with the seed and the shortest script.
pub fn try_seed<M: Mix>(make: &impl Fn(u32) -> M, seed: u64) -> Result<(), String> {
    let scene = scene(seed);
    let Err(fault) = check(make, &scene, seed) else { return Ok(()) };
    let short = shortest(&scene, 300, |s| check(make, s, seed).is_err());
    let now = check(make, &short, seed).err().unwrap_or_default();
    let moves: Vec<String> =
        short.moves.iter().map(|m| format!("  {:>6}  {:?} = {}", m.at, m.control, m.value)).collect();
    Err(format!(
        "seed {seed}, rate {}, {} frames, blocks {:?}: {fault}\nThe shortest script, {} of {} moves: {now}\n{}",
        scene.rate,
        scene.frames(),
        scene.blocks,
        short.moves.len(),
        scene.moves.len(),
        moves.join("\n"),
    ))
}
