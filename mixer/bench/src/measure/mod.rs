//! What came out of a mixer, against what should have. Nothing here knows how the mixer works inside: it only sends sounds
//! in, moves controls and reads what comes out.
//!
//! - [`ideal`]: what the words of `mixer/SPEC.md` ask for, as formulas;
//! - [`curve`]: how loud and how late each frequency comes out;
//! - [`follow`]: how a volume runs after a hand;
//! - [`hands`]: what a moving control adds to a low note;
//! - [`echo`], [`reverb`], [`limiter`]: one for each;
//! - [`Bent`]: a mixer with a known fault, to prove that a measure can fail.
//!
//! Volumes are factors of one track at full volume, unless a name ends in `db`. The mixer halves everything (rule 51), so
//! what comes out is doubled before it is compared. From the engine come [`click`], which hears what is above 3 kHz, and
//! [`noise`], which gives everything that isn't the note, against the note.

pub mod curve;
pub mod echo;
pub mod follow;
pub mod fourier;
pub mod hands;
pub mod ideal;
pub mod limiter;
pub mod reverb;

use crate::{Heard, Mix, at, play};
use mixer_core::{Channel, Control, Frame, Meters, Move};

pub use deck_bench::measure::{click, noise, pitch};

/// The seconds after which every control stands still. Rule 5 asks for 30 ms.
pub const SETTLED: f64 = 0.05;

/// A factor in dB. Nothing at all is minus infinity.
pub fn db(factor: f64) -> f64 {
    20.0 * factor.abs().log10()
}

pub fn from_db(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}

pub fn frames(seconds: f64, rate: u32) -> usize {
    (seconds * f64::from(rate)).round() as usize
}

/// Channel A alone at full volume in the room and in the headphones, everything else in the middle.
pub fn open() -> Vec<Move> {
    use Control::*;
    [Slider(Channel::A), Main, Phones, Cue(Channel::A)].map(|c| at(0, c, 1.0)).to_vec()
}

/// The same, with more controls at their places from the start.
pub fn open_with(places: &[(Control, f64)]) -> Vec<Move> {
    let mut moves = open();
    moves.extend(places.iter().map(|&(c, v)| at(0, c, v as f32)));
    moves
}

/// The number to send so that a knob with a middle stands at this part of its way, from -1 to 1. Rule 2: 0.02 on each side
/// of the middle and the last 0.01 don't count.
pub fn knob(place: f64) -> f64 {
    if place == 0.0 { 0.0 } else { place.signum() * (0.02 + 0.97 * place.abs()) }
}

/// The same for a slider or a knob without a middle, from 0 to 1.
pub fn slide(place: f64) -> f64 {
    0.01 + 0.98 * place
}

/// Plays a sound through channel A of a new mixer, in blocks of 256. What comes out is cut so that its first frame belongs to
/// the first frame of the input, and doubled.
pub fn through(mix: &mut impl Mix, moves: &[Move], sound: &[Frame]) -> Heard {
    both_through(mix, moves, [sound, &vec![mixer_core::SILENCE; sound.len()]])
}

/// The same with a sound for each channel.
pub fn both_through(mix: &mut impl Mix, moves: &[Move], sound: [&[Frame]; 2]) -> Heard {
    let late = mix.delay();
    let longer = sound.map(|s| {
        let mut s = s.to_vec();
        s.resize(s.len() + late, mixer_core::SILENCE);
        s
    });
    let mut heard = play(mix, moves, [&longer[0], &longer[1]], &[256]);
    for side in [&mut heard.room, &mut heard.phones] {
        side.drain(..late);
        for x in side.iter_mut() {
            *x = x.map(|n| n * 2.0);
        }
    }
    heard
}

/// The loudest number, on either side.
pub fn peak(sound: &[Frame]) -> f64 {
    sound.iter().flatten().fold(0.0, |m, &x| f64::from(x.abs()).max(m))
}

/// How alike left and right are: 1 is the same, 0 is nothing in common, -1 is the same upside down.
pub fn correlation(sound: &[Frame]) -> f64 {
    let (mut ll, mut rr, mut lr) = (0.0, 0.0, 0.0);
    for x in sound {
        let [l, r] = x.map(f64::from);
        (ll, rr, lr) = (ll + l * l, rr + r * r, lr + l * r);
    }
    if ll * rr == 0.0 { f64::NAN } else { lr / (ll * rr).sqrt() }
}

/// What a fault does to the sound: it gets the number of the first frame, both inputs, the room and the headphones.
pub type Spoil = Box<dyn FnMut(usize, [&[Frame]; 2], &mut [Frame], &mut [Frame])>;

/// A mixer with a known fault. The mixer inside is right. The fault is made from outside: it changes the moves on their way
/// in, or the sound on its way out.
pub struct Bent<M> {
    mix: M,
    hand: Box<dyn Fn(Move) -> Move>,
    spoil: Spoil,
    done: usize,
}

impl<M: Mix> Bent<M> {
    /// Every move goes through `hand` first.
    pub fn hand(mix: M, hand: impl Fn(Move) -> Move + 'static) -> Self {
        Self { mix, hand: Box::new(hand), spoil: Box::new(|_, _, _, _| ()), done: 0 }
    }

    /// `spoil` changes what comes out.
    pub fn sound(mix: M, spoil: impl FnMut(usize, [&[Frame]; 2], &mut [Frame], &mut [Frame]) + 'static) -> Self {
        Self { mix, hand: Box::new(|m| m), spoil: Box::new(spoil), done: 0 }
    }
}

impl<M: Mix> Mix for Bent<M> {
    fn rate(&self) -> u32 {
        self.mix.rate()
    }
    fn delay(&self) -> usize {
        self.mix.delay()
    }
    fn turn(&mut self, m: Move) -> Result<(), Move> {
        self.mix.turn((self.hand)(m)).map_err(|_| m)
    }
    fn render(&mut self, sound: [&[Frame]; 2], room: &mut [Frame], phones: &mut [Frame]) {
        self.mix.render(sound, room, phones);
        (self.spoil)(self.done, sound, room, phones);
        self.done += room.len();
    }
    fn meters(&self) -> Meters {
        self.mix.meters()
    }
}
