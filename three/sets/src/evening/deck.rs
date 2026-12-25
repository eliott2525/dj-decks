//! The thread of the sound in a player program. It asks nobody, so all of its pieces can be made in advance, on a processor of
//! their own.

pub use crate::deck::Sound;

use super::time::{MS, Threads, Ticks, US, nanos, some};
use crate::plan::world::Deck;
use crate::plan::{Drift, Life, Plan, Who};
use crate::{PIECE, RATE};
use mixer_core::{Channel, Frame, SILENCE};
use mixer_live::Nanos;
use std::sync::mpsc::{Receiver, sync_channel};

/// A piece on its way.
#[derive(Debug, Clone)]
pub struct Piece {
    /// The number of its first frame since the player started.
    pub number: u64,
    pub sound: Box<[Frame]>,
    /// What the player made, in one number. So the judge knows whether the same comes out of the cable.
    mark: u64,
}

impl Piece {
    pub fn new(number: u64, sound: Box<[Frame]>) -> Piece {
        Piece { number, mark: Piece::sum(number, &sound), sound }
    }

    fn sum(number: u64, sound: &[Frame]) -> u64 {
        sound.iter().fold(number, |sum, [l, r]| {
            let both = u64::from(l.to_bits()) << 32 | u64::from(r.to_bits());
            (sum ^ both).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29)
        })
    }

    pub fn is_as_made(&self) -> bool {
        Piece::sum(self.number, &self.sound) == self.mark
    }
}

/// What comes from the decks of one channel.
#[derive(Debug)]
pub enum Comes {
    /// A player program starts. Its deck begins to run now.
    Starts,
    Piece(Piece),
    /// The program ends, and everything that it had.
    Ends,
}

/// When each deck plays something, as the plan has it: a song that runs, and no hand on it. In a set without songs, a player
/// makes sound for as long as it lives.
pub fn plays(plan: &Plan) -> Vec<(Channel, f64, f64)> {
    let mut all = Vec::new();
    if plan.songs.is_empty() {
        for (c, lives) in Channel::ALL.into_iter().zip(&plan.lives) {
            all.extend(lives.iter().map(|life| (c, life.at, life.until)));
        }
        return all;
    }
    let mut since = [None; 2];
    let mut look = |now: f64, plays: [bool; 2]| {
        for ((c, since), plays) in Channel::ALL.into_iter().zip(&mut since).zip(plays) {
            if plays {
                since.get_or_insert(now);
            } else if let Some(from) = since.take() {
                all.push((c, from, now));
            }
        }
    };
    plan.follow(|world, _| {
        let plays = |deck: &Deck| deck.sounds() && !deck.scratched() && !deck.is_still() && deck.left() > 0.1;
        look(world.now, world.decks.each_ref().map(|deck| deck.as_ref().is_some_and(plays)));
    });
    look(plan.seconds, [false; 2]);
    all
}

/// About two seconds of sound may wait.
const WAITING: usize = 400;

/// Everything that the decks of a channel do in the set, each with its moment, in the order of time. `sound` makes the deck
/// of a life. It runs on a thread of its own.
pub fn play<S: Sound>(
    plan: &Plan,
    channel: Channel,
    seed: u64,
    sound: impl Fn(&Life) -> S + Send + 'static,
) -> Receiver<(Nanos, Comes)> {
    let (to, from) = sync_channel(WAITING);
    let place = usize::from(channel == Channel::B);
    let (lives, drift) = (plan.lives[place].clone(), plan.drifts[place].clone());
    let (end, mut threads) = (nanos(plan.seconds), Threads::new(plan, Who::Player(channel), seed));
    std::thread::spawn(move || {
        for life in lives {
            let until = nanos(life.until).min(end);
            if to.send((nanos(life.at), Comes::Starts)).is_err() {
                return;
            }
            let pieces = one_life(&life, until, &drift, &mut threads, sound(&life));
            for piece in pieces {
                if to.send(piece).is_err() {
                    return;
                }
            }
            if to.send((until, Comes::Ends)).is_err() {
                return;
            }
        }
    });
    from
}

/// As `engine/play/src/clock.rs` does it: a pretend card with room for two blocks. When the thread comes too late, the deck
/// goes on with the first block that can still be in time, and the ones before it never exist.
fn one_life<S: Sound>(
    life: &Life,
    until: Nanos,
    drift: &Drift,
    threads: &mut Threads,
    mut sound: S,
) -> impl Iterator<Item = (Nanos, Comes)> {
    let mut ticks = Ticks::new(drift, nanos(life.at), PIECE, RATE);
    let (mut slot, mut number, mut free) = (0_u64, 0_u64, 0);
    std::iter::from_fn(move || {
        let wakes = threads.wakes(ticks.now().max(free));
        while wakes >= ticks.end() {
            ticks.next();
            slot += 1;
        }
        let mut out = vec![SILENCE; PIECE].into_boxed_slice();
        let begins = slot * PIECE as u64 * 1_000_000_000 / u64::from(RATE);
        // 0.05 to 1 ms of work, and it can be frozen in the middle.
        let long = some(threads.dice(), 50.0, 1000.0, US);
        let given = threads.works(wakes, long);
        if given >= until {
            return None;
        }
        sound.piece(begins, &mut out);
        let piece = Piece::new(number, out);
        number += PIECE as u64;
        slot += 1;
        ticks.next();
        free = given;
        Some((given, Comes::Piece(piece)))
    })
}

/// A sound that never repeats and never stops, as long as no real deck is needed: noise with a tone in it. Every number
/// follows from the life and the place, so nothing can be mistaken for something else.
#[derive(Debug, Clone)]
pub struct Hum {
    seed: u64,
    at: u64,
    loud: f32,
}

impl Hum {
    pub fn new(seed: u64, loud: f32) -> Hum {
        Hum { seed, at: 0, loud }
    }
}

impl Sound for Hum {
    fn piece(&mut self, _now: Nanos, out: &mut [Frame]) {
        for frame in out {
            // Different numbers for each place, and the ones beside each other have nothing in common.
            let mut z = (self.seed.rotate_left(32) ^ self.at).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            z = (z ^ (z >> 32)).wrapping_mul(0xD6E8_FEB8_6659_FD93);
            z ^= z >> 32;
            let side = |bits: u64| (bits as u32 as f32 / 4_294_967_296.0 - 0.5) * 1.2;
            let turn = (self.at % 480) as f32 / 480.0;
            // A tone of 100 Hz made of straight lines.
            let tone = 1.6 * ((turn - 0.5).abs() - 0.25);
            *frame = [(side(z) + tone) * self.loud, (side(z >> 32) + tone) * self.loud];
            self.at += 1;
        }
    }
}

/// How long the cable thread sleeps between two looks.
pub const LOOKS: Nanos = MS + 60 * US;
