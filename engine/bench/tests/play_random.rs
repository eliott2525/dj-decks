//! Random scripts, repeatable from a number. The real deck must do the same as the reference deck in `tests/reference`:
//! the same sound, the same status before every output frame that a block ends on, and every old track given back once.
//! It must also give the same sound at every block size, to the last digits.
//!
//! The scripts press everything, loops included. After Loop in, Loop out often comes soon, and many presses fall close to a
//! jump. In half of the scripts, the length of the blend changes too. The reference deck says what happened in each script,
//! and a test fails when one of the difficult places is never reached, such as an Exit during a blend.
//!
//! There are three families of scripts:
//!
//! - `same`: files at the rate of the card, of 0, 1, few and many frames. Each frame of a track says its own place, so a
//!   sound that is one frame off is caught.
//! - `rates`: low notes at other rates than the card, and a card that changes its rate.
//! - `growing`: tracks that are still being decoded while they play.
//!
//! How close the sound must be, frame by frame:
//!
//! - bit for bit where one sound is at full volume and the rates are the same;
//! - 0.000001 (-120 dB) for each sound that rises or falls, and for a sum: that is a few roundings of 32-bit numbers;
//! - 0.00002 (-94 dB) for each sound read between two frames;
//! - about as far as the music moves in the time that a grain lies beside its line, where key lock stretches;
//! - finite and not above the loudest possible sum near the loud edge of a file that is read between two frames, and in
//!   such files of less than 2000 frames. There a right filter can give many answers. The same goes for the few
//!   milliseconds in which nobody can say from outside whether a grain machine is ready (rule 49).
//!
//! Tempo and key lock join all three, with one of the grain machines of `tests/reference/machines.rs`.
//!
//! A script is only judged up to the output frame where its answer hangs on the last digit of a fraction, such as a pause
//! exactly between two track frames, on a stop or a jump just before the decoded part runs out, or on a place where the
//! rules can be read in two ways (see `loop_rules.rs` and `tempo_rules.rs`). After that, it must still give a sound
//! without bad values, a possible status and the same result at every block size. The test stops when too little could be
//! judged.
//!
//! When a script fails, the test makes it shorter as long as it still fails, and prints the number and what is left.
//!
//! - `DECK_SCRIPTS=20000` plays that many scripts of each family instead of the numbers in `SCRIPTS`. 5000 of
//!   each took 2 to 3 minutes, with 4 threads for each family.
//! - `DECK_SEED=1234` plays only that one.

mod reference;

use deck_bench::measure;
use deck_bench::run::{Blocks, Recording, Script, run_with};
use deck_bench::tracks;
use deck_core::{Beats, CHUNK, Deck, Frame, LOOP_MS, Loaded, Press, Stamped, State, Status, Track, rise};
use reference::Reference;
use reference::compare::Right;
use reference::loops::{EVENTS, Event, Planted};
use reference::machines::{self, MACHINES, Machine};
use reference::tools::{BlendLengths, Feed, engine_with, soft_low_notes};
use std::cell::Cell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, Once};

/// Scripts of each family in a normal run.
const SCRIPTS: [(Family, u64); 3] = [(Family::Same, 200), (Family::Rates, 60), (Family::Growing, 100)];

/// Makes a deck for a card with this rate. Its key lock uses this grain machine.
type Make = fn(u32, Machine) -> Box<dyn Deck>;

fn reference_deck(rate: u32, _: Machine) -> Box<dyn Deck> {
    Box::new(Reference::new(rate))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Same,
    Rates,
    Growing,
}

/// Numbers that look random and are always the same for the same seed.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, end: u64) -> u64 {
        self.next() % end.max(1)
    }

    /// True `times` times out of 100.
    fn chance(&mut self, times: u64) -> bool {
        self.below(100) < times
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len() as u64) as usize]
    }
}

/// A script that can be printed, changed and played again.
#[derive(Debug, Clone, PartialEq)]
struct Plan {
    rate: u32,
    machine: Machine,
    tracks: Vec<TrackPlan>,
    presses: Vec<PressPlan>,
    rates: Vec<(u64, u32)>,
    /// New lengths for the blend at a jump, in milliseconds, each set just before an output frame. None is a length that
    /// isn't a number.
    blends: Vec<(u64, Option<f64>)>,
    frames: u64,
}

#[derive(Debug, Clone, PartialEq)]
struct TrackPlan {
    /// Each frame says its place, or low notes.
    places: bool,
    rate: u32,
    frames: usize,
    beats: Vec<f64>,
    /// When it isn't decoded from the start: from which output frame on how many frames are decoded, and whether the
    /// last step ends the track.
    grows: Option<(Vec<(u64, usize)>, bool)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct PressPlan {
    what: What,
    at: u64,
    heard: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    Load(usize),
    Play,
    CueDown,
    CueUp,
    Quantize(bool),
    LoopIn,
    LoopOut,
    LoopExit,
    /// In thousandths, or [`NOT_A_NUMBER`].
    Tempo(i32),
    KeyLock(bool),
}

const NOT_A_NUMBER: i32 = i32::MAX;

/// What a script knows about its own loop, in output frames. It is only a guess: a pause, a cue or a beat changes it.
/// That is good enough to press often where it is difficult.
#[derive(Clone, Copy)]
enum Guess {
    Nothing,
    /// The start was heard at this output frame.
    Marked(u64),
    /// The first jump comes at `jump`, and then one every `length`.
    On {
        jump: u64,
        length: u64,
    },
}

/// The first track of a script, when it is made for one difficult place.
#[derive(Debug, Clone, Copy, PartialEq)]
enum First {
    Usual,
    /// It starts with one [`CHUNK`] ready, and has long beats.
    PastDecoded,
    /// Its first beat, at [`DOUBLE_TIME`], is half as long as the others.
    DoubleTime,
    /// It has `frames` frames, and `last` is its last beat with a beat's room after it, or nearly.
    AtTheEnd {
        frames: usize,
        last: f64,
    },
}

/// The moves of the tempo and of key lock in a script. They have their own numbers, so the scripts without them are still
/// the ones from before the tempo.
struct Moves {
    dice: Dice,
    tempo: bool,
    key_lock: bool,
    speed: f64,
}

impl Moves {
    fn new(seed: u64) -> Moves {
        let mut dice = Dice(seed.wrapping_mul(0x9e6c_63d0_876a_3f6b) ^ 0x7e3b0);
        let tempo = dice.chance(55);
        // Without a tempo, key lock changes nothing at all.
        let key_lock = dice.chance(if tempo { 60 } else { 15 });
        Moves { dice, tempo, key_lock, speed: 1.0 }
    }

    fn any(&self) -> bool {
        self.tempo || self.key_lock
    }

    fn next(&mut self) -> What {
        if self.key_lock && (!self.tempo || self.dice.chance(35)) {
            return What::KeyLock(self.dice.chance(65));
        }
        let to = match self.dice.below(12) {
            0..2 => 160,
            2..4 => -160,
            4..6 => 0,
            6 => self.dice.pick(&[500, -500, NOT_A_NUMBER]),
            _ => self.dice.below(321) as i32 - 160,
        };
        if to != NOT_A_NUMBER {
            self.speed = 1.0 + f64::from(to.clamp(-160, 160)) / 1000.0;
        }
        What::Tempo(to)
    }
}

impl Guess {
    /// The same jumps at another speed, from output frame `at` on.
    fn faster(self, at: u64, times: f64) -> Guess {
        let sooner = |frames: u64| (frames as f64 / times) as u64;
        match self {
            Guess::On { jump, length } => {
                Guess::On { jump: at + sooner(jump.saturating_sub(at)), length: sooner(length).max(1) }
            }
            other => other,
        }
    }
}

fn random_plan(seed: u64, family: Family) -> Plan {
    let mut dice = Dice(seed.wrapping_mul(0x2545_f491_4f6c_dd1d) ^ family as u64);
    let mut moves = Moves::new(seed ^ (family as u64) << 60);
    let rate = match family {
        // A slow card makes more happen in fewer frames.
        Family::Same => dice.pick(&[44_100, 44_100, 48_000, 96_000, 8000, 8000, 22_050]),
        Family::Rates => dice.pick(&[44_100, 48_000, 96_000]),
        Family::Growing => dice.pick(&[44_100, 48_000]),
    };
    let ms = |ms: u64| ms * u64::from(rate) / 1000;

    let mut presses = Vec::new();
    let mut loads = 0;
    let mut at = dice.pick(&[0, 0, 1, 500]);
    let mut held = false;
    let mut guess = Guess::Nothing;
    let mut sounds = false;
    let mut first = First::Usual;
    // Changes of the card at a difficult place.
    let mut cards = Vec::new();
    if !dice.chance(5) {
        presses.push(PressPlan { what: What::Load(0), at, heard: at });
        loads = 1;
        // Only with quantize, the end of a loop can be past what is decoded: here by less than a beat of the first track.
        if family == Family::Growing && dice.chance(25) {
            first = First::PastDecoded;
            let decoded = at + CHUNK as u64;
            let start = at + dice.below(12_000);
            let end = decoded - 1500 + dice.below(1200);
            let set = [(What::Quantize(true), at), (What::Play, at), (What::LoopIn, start), (What::LoopOut, end)];
            presses.extend(set.map(|(what, at)| PressPlan { what, at, heard: at }));
            at = end;
            guess = Guess::On { jump: decoded + 1300, length: LONG_BEAT as u64 };
            sounds = true;
        }
        // A loop from the last beat, that ends with the track, up to one frame after it, or too far.
        if family == Family::Same && dice.chance(10) {
            let frames = dice.pick(&[2000, 9000]);
            let last = frames as f64 - LAST_BEAT + dice.pick(&[0.0, 0.25, 0.5, 1.0, 1.25, 2.0, 300.0]);
            first = First::AtTheEnd { frames, last };
            let mut start = at + ms(2) + last as u64 + dice.below(500);
            let mut end = start + dice.below(500);
            // Or from the beat before, and Out comes so late that two beats are nearer than one, also when they don't fit.
            if dice.chance(40) {
                start = start.saturating_sub(LAST_BEAT as u64).max(at + ms(2));
                end = at + ms(2) + last as u64 + 750 + dice.below(600);
            }
            let set = [(What::Quantize(true), at), (What::Play, at), (What::LoopIn, start), (What::LoopOut, end)];
            presses.extend(set.map(|(what, at)| PressPlan { what, at, heard: at }));
            guess = Guess::On { jump: at + ms(2) + frames as u64, length: LAST_BEAT as u64 };
            // Often a pause in the second half of the last beat, and a Cue. This has its own numbers, so the other scripts
            // stay the same.
            let mut own = Dice(seed ^ 0x51f0_3a77);
            let pause = end.max(at + ms(2) + last as u64 + 750 + own.below(600));
            at = end;
            sounds = true;
            if own.chance(50) {
                at = pause + own.below(ms(20));
                for (what, at) in [(What::Play, pause), (What::CueDown, at)] {
                    presses.push(PressPlan { what, at, heard: at });
                }
                (sounds, held) = (false, true);
            }
        }
        // A pause two short beats after the start, or one frame beside it. The second lap of the loop is one frame longer
        // than the first, so that place minus one lap is still the first frame of the next lap.
        if first == First::Usual && family == Family::Same && dice.chance(8) {
            first = First::DoubleTime;
            let start = at + ms(2) + DOUBLE_TIME[0] as u64;
            let beat = (DOUBLE_TIME[1] - DOUBLE_TIME[0]) as u64;
            let there = start + 2 * beat - 1 + dice.below(3);
            // Loop out on the paused deck, or one that takes effect late, with a pause that was heard before that.
            let late = dice.chance(50);
            let out = there + 1 + dice.below(500);
            let heard = if late { start + beat + dice.below(300) } else { out };
            let mut set = vec![
                PressPlan { what: What::Quantize(true), at, heard: at },
                PressPlan { what: What::Play, at, heard: at },
                PressPlan { what: What::LoopIn, at: start, heard: start },
                PressPlan { what: What::Play, at: if late { out } else { there }, heard: there },
            ];
            set.insert(if late { 3 } else { 4 }, PressPlan { what: What::LoopOut, at: out, heard });
            presses.extend(set);
            at = out;
            guess = Guess::On { jump: start + beat, length: beat };
        }
        // An Exit in the blend of a short loop, heard a lap or more before, so its way back waits. Then another card.
        if first == First::Usual && family != Family::Growing && dice.chance(8) {
            let start = at + ms(5) + dice.below(ms(20));
            let length = ms(11) + dice.below(ms(20));
            let jump = start + length * (2 + dice.below(2));
            let exit = jump - 1 - dice.below(ms(5));
            let set = [(What::Play, at), (What::LoopIn, start), (What::LoopOut, start + length)];
            presses.extend(set.map(|(what, at)| PressPlan { what, at, heard: at }));
            presses.push(PressPlan { what: What::LoopExit, at: exit, heard: exit - length - dice.below(ms(5)) });
            cards.push(exit + 1 + dice.below(jump - exit));
            at = exit;
            sounds = true;
        }
    }
    for _ in 0..if moves.any() { moves.dice.below(3) } else { 0 } {
        presses.push(PressPlan { what: moves.next(), at, heard: at });
    }
    let count = if family == Family::Growing { 2 + dice.below(12) } else { 1 + dice.below(24) };
    let longest = if family == Family::Growing { ms(400) } else { ms(60) };
    for _ in 0..count {
        // Often close to the press before it: in a start, in a fall or in a blend.
        while moves.any() && moves.dice.chance(40) {
            let old = moves.speed;
            let far = moves.dice.pick(&[1, 3, ms(3), ms(14), ms(45), ms(110)]);
            at += moves.dice.below(far);
            presses.push(PressPlan { what: moves.next(), at, heard: at });
            guess = guess.faster(at, moves.speed / old);
        }
        // A grain machine needs a moment to get ready, and the grains contain a jump only when it was known for long enough.
        if moves.key_lock && matches!(guess, Guess::On { .. }) && moves.dice.chance(25) {
            at += ms(120) + moves.dice.below(ms(150));
        }
        let gap = match dice.below(10) {
            0 | 1 => 0,
            2 => dice.below(4),
            3 | 4 => dice.below(ms(2) + 2),
            5 | 6 => dice.below(ms(12)),
            _ => dice.below(longest),
        };
        let before = at;
        // An Exit just after a jump, that was heard before it, and then a press that was heard after the jump.
        if let Guess::On { jump, length } = guess
            && dice.chance(20)
        {
            let jump = jump + (before + length).saturating_sub(jump) / length * length;
            at = jump + 1 + dice.below(ms(30));
            let heard = (jump - 1).saturating_sub(dice.below(ms(20)));
            presses.push(PressPlan { what: What::LoopExit, at, heard });
            at += dice.below(ms(40));
            let heard = jump + dice.below(at - jump + 1);
            let what = dice.pick(&[What::LoopIn, What::LoopIn, What::Play]);
            presses.push(PressPlan { what, at, heard });
            sounds = what == What::LoopIn;
            guess = if sounds { Guess::Marked(heard) } else { Guess::Nothing };
            continue;
        }
        // A pause somewhere in the loop, and a Cue with quantize on.
        if let Guess::On { length, .. } = guess
            && sounds
            && dice.chance(15)
        {
            let pause = before + ms(2) + dice.below(2 * length);
            at = pause + dice.below(ms(20));
            for (what, at) in [(What::Quantize(true), before), (What::Play, pause), (What::CueDown, at)] {
                presses.push(PressPlan { what, at, heard: at });
            }
            (sounds, held) = (false, true);
            continue;
        }
        at += gap;
        let what = match guess {
            _ if held && dice.chance(40) => What::CueUp,
            // Out comes a little more than 10 ms after In, or later, or at once.
            Guess::Marked(start) if dice.chance(if sounds { 75 } else { 10 }) => {
                let length = match dice.below(8) {
                    0 => dice.below(ms(12)),
                    1..4 => ms(10) + dice.below(ms(20)),
                    _ => ms(10) + dice.below(ms(150)),
                };
                at = before.max(start + length);
                What::LoopOut
            }
            // Around the blend of one of the next jumps.
            Guess::On { jump, length } if dice.chance(60) => {
                let laps = (before + length).saturating_sub(jump) / length + dice.below(3);
                let near = (jump + laps * length).saturating_sub(ms(LOOP_MS as u64 + 4)) + dice.below(ms(60));
                at = before.max(near);
                // The loop needs time to come to the edge of the decoded part.
                if family == Family::Growing && dice.chance(60) {
                    at = before + ms(100) + dice.below(ms(500));
                }
                match dice.below(12) {
                    0..4 => What::Play,
                    4..6 => What::CueDown,
                    6..10 => What::LoopExit,
                    10 => What::LoopOut,
                    _ => {
                        loads += 1;
                        What::Load(loads - 1)
                    }
                }
            }
            // Not much happens on a deck that stands still.
            _ if !sounds && dice.chance(50) => What::Play,
            _ => match dice.below(100) {
                0..32 => What::Play,
                32..54 => What::CueDown,
                54..58 => What::CueUp,
                58..65 => What::Quantize(dice.chance(70)),
                65..86 => What::LoopIn,
                86..90 => What::LoopOut,
                90..93 => What::LoopExit,
                _ => {
                    loads += 1;
                    What::Load(loads - 1)
                }
            },
        };
        held = what == What::CueDown || (held && what != What::CueUp);
        sounds = match what {
            What::Play => !sounds,
            What::CueDown | What::CueUp | What::Load(_) => false,
            _ => sounds,
        };
        // Some are stamped before the press before them. What was heard is then recent, because of the reading of rule 3
        // that has its own test.
        let early = dice.chance(10);
        let stamp = if early { at.saturating_sub(dice.below(ms(30))) } else { at };
        let delay = match dice.below(10) {
            0..3 => 0,
            3..5 => dice.below(ms(4)),
            5..9 => dice.below(ms(40)),
            _ if early => 0,
            _ => dice.below(ms(1300)),
        };
        let (stamp, heard) = match guess {
            // What Out heard is the end that was chosen, and it takes effect later, sometimes by whole laps.
            Guess::Marked(start) if what == What::LoopOut => {
                let laps = if dice.chance(20) { stamp.saturating_sub(start) * (1 + dice.below(3)) } else { 0 };
                at = stamp + delay + laps.min(ms(500));
                (at, stamp)
            }
            _ => (stamp, stamp.saturating_sub(delay)),
        };
        guess = match (what, guess) {
            (What::LoopIn, Guess::On { .. }) => guess,
            (What::LoopIn, _) => Guess::Marked(heard),
            (What::LoopOut, Guess::Marked(start)) if heard >= start + ms(10) => {
                Guess::On { jump: heard, length: (heard - start).max(1) }
            }
            (What::LoopExit | What::Load(_), _) => Guess::Nothing,
            _ => guess,
        };
        presses.push(PressPlan { what, at: stamp, heard });
        // When quantize was off, the start isn't on a beat, and the loop still gets whole beats.
        if what == What::LoopIn && dice.chance(20) {
            presses.push(PressPlan { what: What::Quantize(true), at: stamp, heard: stamp });
        }
        // By chance, the cue point is never after the end of a loop. It takes a pause and a Cue between In and Out, and
        // an Out that goes back to a beat before them.
        if what == What::LoopIn && dice.chance(12) {
            let pause = at + ms(60) + dice.below(ms(120));
            let next = [What::Play, What::CueDown, What::CueUp, What::Quantize(true), What::LoopOut, What::Play];
            for (after, what) in (0..).zip(next).chain([(1 + dice.below(ms(50)), What::CueDown)]) {
                presses.push(PressPlan { what, at: pause + after, heard: pause + after });
                at = pause + after;
            }
            (guess, sounds, held) = (Guess::Nothing, false, true);
        }
    }

    let end = at + ms(30) + 1100 + dice.below(longest);
    let mut tracks: Vec<TrackPlan> = (0..loads.max(1))
        .map(|i| random_track(&mut dice, family, rate, end, if i == 0 { first } else { First::Usual }))
        .collect();
    // Nobody can say what is right between two frames of noise.
    for track in &mut tracks {
        track.places &= !moves.tempo || moves.dice.chance(10);
    }
    let mut rates = Vec::new();
    if family == Family::Rates || dice.chance(10) {
        for _ in 0..dice.below(4) {
            // The other families keep their exact sound, so they only get another card with the same rate.
            let new = if family == Family::Rates { dice.pick(&[44_100, 48_000, 96_000]) } else { rate };
            rates.push((dice.below(end), new));
        }
    }
    for at in cards {
        rates.push((at, if family == Family::Rates { dice.pick(&[44_100, 48_000, 96_000]) } else { rate }));
    }
    rates.sort_unstable();
    rates.dedup_by_key(|change| change.0);
    let mut blends = Vec::new();
    if dice.chance(50) {
        for _ in 0..1 + dice.below(3) {
            let ms = [3.0, 5.0, 7.3, 10.0, 15.0, 20.0, 33.3, 40.0, 60.0].map(Some);
            blends.push((dice.below(end), if dice.chance(10) { None } else { dice.pick(&ms) }));
        }
        if dice.chance(50) {
            blends[0].0 = 0;
        }
        blends.sort_by_key(|change| change.0);
    }
    Plan { rate, machine: moves.dice.pick(&MACHINES), tracks, presses, rates, blends, frames: end }
}

/// The length of a long beat, in track frames. The fourth one is a little after the first [`CHUNK`].
const LONG_BEAT: f64 = 5800.2371;

/// The length of a beat at the end of a track, in track frames. At least 10 ms at every rate.
const LAST_BEAT: f64 = 1400.25;

/// The start of a loop, and the end of its first beat. Later beats are twice as long. Two laps of 1000.37 frames begin
/// 1000 and 2001 frames after the start.
const DOUBLE_TIME: [f64; 2] = [1500.3, 2500.67];

fn random_track(dice: &mut Dice, family: Family, card: u32, end: u64, first: First) -> TrackPlan {
    let rate = if family == Family::Rates { dice.pick(&[44_100, 48_000, 96_000]) } else { card };
    let mut grows = None;
    let frames = match family {
        _ if let First::AtTheEnd { frames, .. } = first => frames,
        _ if first == First::DoubleTime => dice.pick(&[9000, 20_000]),
        Family::Same if dice.chance(30) => dice.pick(&[0, 1, 2, 20, 88, 89, 441, 500]),
        Family::Same => dice.pick(&[2000, 9000, 20_000, 60_000]),
        // No round numbers, or many tracks would end exactly on an output frame.
        Family::Rates if dice.chance(20) => dice.pick(&[0, 1, 20, 500]),
        Family::Rates => dice.pick(&[2501, 9001, 20_011, 60_013]),
        Family::Growing => {
            let mut frames = dice.pick(&[0, 300, 3000, CHUNK, CHUNK + 1, 25_000, 2 * CHUNK, 60_000]);
            let mut steps = vec![(0, dice.pick(&[0, 0, CHUNK, CHUNK, 2 * CHUNK]))];
            if first == First::PastDecoded {
                (frames, steps[0].1) = (frames.max(CHUNK + 1), CHUNK);
            }
            let mut at = 0_u64;
            while steps[steps.len() - 1].1 < frames && at < end {
                // Often around the moment where the decoded part runs out, if it plays since the start.
                let runs_out = steps[steps.len() - 1].1 as u64;
                at = if dice.chance(50) && runs_out > at {
                    runs_out - 500 + dice.below(1200)
                } else {
                    at + dice.below(30_000)
                };
                steps.push((at, steps[steps.len() - 1].1 + CHUNK));
            }
            grows = Some((steps, dice.chance(80)));
            frames
        }
    };
    let beats = match dice.below(6) {
        _ if first == First::PastDecoded => (0..12).map(|i| 210.3 + f64::from(i) * LONG_BEAT).collect(),
        // The ones after the end of the track don't count.
        _ if let First::AtTheEnd { last, .. } = first => {
            (-2..3).map(|i| last + f64::from(i) * LAST_BEAT).filter(|beat| *beat >= 0.0).collect()
        }
        _ if first == First::DoubleTime => {
            let [start, next] = DOUBLE_TIME;
            std::iter::once(start).chain((0..10).map(|i| next + f64::from(i) * 2.0 * (next - start))).collect()
        }
        0 => Vec::new(),
        1 => vec![dice.below(3000) as f64],
        2 => (0..90).map(|i| 210.3 + f64::from(i) * 700.2371).collect(),
        // The first one comes late, so many loops start long before it.
        3 => (0..40).map(|i| 4000.7 + f64::from(i) * 1234.5671).collect(),
        4 => (0..10).map(|_| dice.below(20_000) as f64 + 0.25).collect(),
        _ => vec![1000.0, 1100.0, frames as f64 - 0.4, frames as f64 + 500.0],
    };
    // Low notes when a filter may read them: nobody can say what is right between two frames of noise.
    let places = family != Family::Rates && dice.chance(80);
    TrackPlan { places, rate, frames, beats, grows }
}

/// The sound of a track. `which` makes two tracks of the same script differ.
fn sound_of(plan: &TrackPlan, which: usize) -> Vec<Frame> {
    if plan.places {
        tracks::places(which as u64 * 1_000_000, plan.frames)
    } else {
        soft_low_notes(plan.rate, plan.frames, which * 777)
    }
}

/// A track needs a list of 65,536 empty places, so finished ones are made once and shared.
fn finished_track(plan: &TrackPlan, which: usize) -> Arc<Track> {
    type Key = (bool, u32, usize, usize);
    static MADE: LazyLock<Mutex<HashMap<Key, Arc<Track>>>> = LazyLock::new(Mutex::default);
    let which = which % 4;
    let key = (plan.places, plan.rate, plan.frames, which);
    if let Some(track) = MADE.lock().unwrap().get(&key) {
        return track.clone();
    }
    let track = Track::from_frames(plan.rate, &sound_of(plan, which));
    MADE.lock().unwrap().entry(key).or_insert(track).clone()
}

struct Played {
    recording: Recording,
    /// The tracks that were loaded, in order.
    loaded: Vec<Arc<Track>>,
}

/// Plays a plan on a deck. A growing track is made again each time, because it can grow only once.
fn play(deck: &mut dyn Deck, plan: &Plan, blocks: &Blocks) -> Played {
    let mut feeds = Vec::new();
    let tracks: Vec<Loaded> = plan
        .tracks
        .iter()
        .enumerate()
        .map(|(which, track)| {
            let beats = Arc::new(Beats::new(track.beats.iter().copied()));
            let track = match &track.grows {
                None => finished_track(track, which),
                Some((steps, ends)) => {
                    let (feed, shared) = Feed::new(track.rate, sound_of(track, which), steps, *ends);
                    feeds.push(feed);
                    shared
                }
            };
            Loaded { track, beats }
        })
        .collect();
    let mut loaded = Vec::new();
    let presses = plan.presses.iter().map(|press| {
        let what = match press.what {
            What::Load(which) => {
                loaded.push(tracks[which].track.clone());
                Press::Load(tracks[which].clone())
            }
            What::Play => Press::Play,
            What::CueDown => Press::CueDown,
            What::CueUp => Press::CueUp,
            What::Quantize(on) => Press::Quantize(on),
            What::LoopIn => Press::LoopIn,
            What::LoopOut => Press::LoopOut,
            What::LoopExit => Press::LoopExit,
            What::Tempo(NOT_A_NUMBER) => Press::Tempo(f64::NAN),
            What::Tempo(to) => Press::Tempo(f64::from(to) / 1000.0),
            What::KeyLock(on) => Press::KeyLock(on),
        };
        Stamped { press: what, at: press.at, heard: press.heard }
    });
    let script =
        Script { presses: presses.collect(), rates: plan.rates.clone(), frames: plan.frames, ..Script::default() };
    let lengths: Vec<_> = plan.blends.iter().map(|(at, ms)| (*at, ms.unwrap_or(f64::NAN))).collect();
    let mut deck = BlendLengths { deck, lengths: &lengths };
    let recording = run_with(&mut deck, &script, blocks, &mut |frame| {
        for feed in &mut feeds {
            feed.before(frame);
        }
    });
    Played { recording, loaded }
}

/// Which of [`EVENTS`] happened in a script.
type Seen = [bool; EVENTS.len()];

/// What a script says when nothing is wrong.
struct Verdict {
    seen: Seen,
    /// How much of it could be judged, from 0 to 1, and in how much the sound could be compared too.
    judged: f64,
    known: f64,
}

fn right(plan: &Plan, blocks: &Blocks) -> Result<(Right, Seen), String> {
    let mut deck = Reference::new(plan.rate);
    deck.loose = plan.machine.loose();
    let played = play(&mut deck, plan, blocks);
    check_alone(plan, &played).map_err(|wrong| format!("the REFERENCE deck: {wrong}"))?;
    Ok((Right::new(&deck, played.recording), EVENTS.map(|event| deck.saw(event))))
}

/// What must hold for any deck, without knowing the right answer.
fn check_alone(plan: &Plan, played: &Played) -> Result<(), String> {
    let loudest = 1.0 + plan.presses.len() as f32;
    for (n, frame) in played.recording.sound.iter().enumerate() {
        if frame.iter().any(|side| !side.is_finite() || side.abs() > loudest) {
            return Err(format!("output frame {n} is {frame:?}"));
        }
    }
    for block in &played.recording.blocks {
        let status = block.status;
        let len = (status.track > 0).then(|| played.loaded[status.track as usize - 1].len()).flatten();
        let inside = status.position >= 0.0 && (plan.growing() || len.is_none_or(|len| status.position <= len as f64));
        if status.frame != block.from + block.frames as u64 || !inside {
            return Err(format!("a bad status after the block at {}: {status:?}", block.from));
        }
        if !matches!(status.state, State::Playing | State::Previewing) && status.position.fract() != 0.0 {
            return Err(format!("paused between two frames: {status:?}"));
        }
        if !plan.growing()
            && let (Some(on), Some(len)) = (status.looping, len)
            && (on.end() > len as f64 + 1.0 + 1e-6 || on.length <= 0.0 || status.mark.is_some())
        {
            return Err(format!("a loop that can't be: {status:?}"));
        }
    }
    // Every track that was loaded comes back, but for the last one. Loads from the same plan share their sound.
    let mut wanted: Vec<_> = played.loaded.iter().rev().skip(1).collect();
    for back in &played.recording.returned {
        match wanted.iter().position(|track| track.same(&back.track)) {
            Some(i) => drop(wanted.remove(i)),
            None => return Err("a track came back that is still on the deck, or came back before".into()),
        }
    }
    if wanted.is_empty() { Ok(()) } else { Err(format!("{} tracks never came back", wanted.len())) }
}

impl Plan {
    fn growing(&self) -> bool {
        self.tracks.iter().any(|track| track.grows.is_some())
    }

    /// Whether every place is a whole frame.
    fn whole(&self) -> bool {
        let rates = self.rates.iter().map(|change| change.1).chain(self.tracks.iter().map(|track| track.rate));
        let moves = self.presses.iter().any(|press| matches!(press.what, What::Tempo(_)));
        !moves && rates.into_iter().all(|rate| rate == self.rate)
    }
}

/// How much two block sizes may differ here: a few times the last digit, -120 dB. `tempo_edges.rs` asks for no difference
/// at all. Here that would hide every mistake that comes later in the same script.
const ROUNDING: f32 = 1e-6;

/// Plays a plan on the reference deck and on the deck from `make`, with each of `blocks`.
fn check(make: Make, plan: &Plan, blocks: &[Blocks]) -> Result<Verdict, String> {
    let mut first: Option<Vec<Frame>> = None;
    // With one block for each frame, the reference deck has a status for every output frame.
    let mut all = if plan.growing() { None } else { Some(right(plan, &Blocks::Same(1))?) };
    let mut verdict = Verdict { seen: [false; EVENTS.len()], judged: 1.0, known: 1.0 };
    for blocks in blocks {
        // What is decoded is looked at once in each block, so here both decks need the same blocks (rule 24).
        if plan.growing() {
            all = Some(right(plan, blocks)?);
        }
        let Some((right, seen)) = &all else { continue };
        machines::listen(0);
        let played = quietly(|| play(&mut *make(plan.rate, plan.machine), plan, blocks))
            .map_err(|panic| format!("with {blocks:?}: it stopped with an error: {panic}"))?;
        let judged = check_alone(plan, &played).and_then(|()| right.check(&played.recording, plan.whole()));
        judged.and(machines::broken().map_or(Ok(()), Err)).map_err(|wrong| format!("with {blocks:?}: {wrong}"))?;
        for (seen, now) in verdict.seen.iter_mut().zip(seen) {
            *seen |= now;
        }
        verdict.judged = verdict.judged.min(right.until as f64 / plan.frames as f64);
        verdict.known = verdict.known.min(right.known as f64 / plan.frames as f64);
        if plan.growing() {
            continue;
        }
        match &first {
            None => first = Some(played.recording.sound),
            Some(sound) => {
                if let Some(n) = measure::first_difference(sound, &played.recording.sound, ROUNDING) {
                    return Err(format!("with {blocks:?}: output frame {n} differs from the one with other blocks"));
                }
            }
        }
    }
    Ok(verdict)
}

thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// Runs `work` and returns the message if it panics, without printing it: a failing script is played hundreds of times
/// while it is made shorter.
fn quietly<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let usual = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !QUIET.get() {
                usual(info);
            }
        }));
    });
    let before = QUIET.replace(true);
    let result = catch_unwind(AssertUnwindSafe(work));
    QUIET.set(before);
    result.map_err(|panic| {
        let text = panic.downcast_ref::<String>().cloned();
        text.or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_string())).unwrap_or_default()
    })
}

/// The blocks for a script: a big one, and two others that change from script to script.
fn random_blocks(seed: u64) -> Vec<Blocks> {
    let mut dice = Dice(seed ^ 0xb10c);
    let mut blocks = vec![Blocks::Same(512)];
    for _ in 0..2 {
        blocks.push(match dice.below(8) {
            0 => Blocks::Same(1),
            1 => Blocks::Same(64),
            2 => Blocks::Same(127),
            3 => Blocks::Same(256),
            4 => Blocks::Same(2206),
            5 => Blocks::Cycle(vec![512, 1, 0, 2206, 64]),
            _ => Blocks::Cycle((0..5).map(|_| 1 + dice.below(700) as usize).collect()),
        });
    }
    blocks
}

/// The fewest frames that a plan can have. Tracks are only given back after their fall, so some frames must stay after the
/// last press.
fn least_frames(plan: &Plan) -> u64 {
    let last = plan.presses.iter().map(|press| press.at).chain(plan.rates.iter().map(|r| r.0)).max().unwrap_or(0);
    last + u64::from(plan.rate) / 50 + 1100
}

/// Makes a failing script shorter as long as `fails` says that it still fails. It stops at `enough` presses.
fn shorten(mut plan: Plan, enough: usize, fails: &dyn Fn(&Plan) -> bool) -> Plan {
    // The end goes first: with fewer frames to play, everything below takes less time.
    let mut cut = plan.presses.len() / 2;
    while cut > 0 {
        keep_if(&mut plan, fails, |less| {
            less.presses.truncate((less.presses.len() - cut).max(1));
            let last = less.presses.last().map_or(0, |press| press.at);
            less.rates.retain(|change| change.0 <= last);
            less.blends.retain(|change| change.0 <= last);
            less.frames = less.frames.min(least_frames(less));
        });
        cut /= 2;
    }
    loop {
        let before = plan.clone();
        // Fewer presses: first half of them at once, then fewer, then one by one.
        let mut size = plan.presses.len().div_ceil(2);
        while size > 0 {
            let mut from = 0;
            while from < plan.presses.len() {
                let mut less = plan.clone();
                less.presses.drain(from..(from + size).min(plan.presses.len()));
                if fails(&less) { plan = less } else { from += 1 }
            }
            size /= 2;
        }
        if plan.presses.len() <= enough {
            return plan;
        }
        for i in (0..plan.rates.len()).rev() {
            keep_if(&mut plan, fails, |less| {
                less.rates.remove(i);
            });
        }
        for i in (0..plan.blends.len()).rev() {
            keep_if(&mut plan, fails, |less| {
                less.blends.remove(i);
            });
        }
        // Simpler presses and tracks.
        for i in 0..plan.presses.len() {
            keep_if(&mut plan, fails, |less| less.presses[i].heard = less.presses[i].at);
        }
        for i in 0..plan.tracks.len() {
            keep_if(&mut plan, fails, |less| less.tracks[i].beats.clear());
            keep_if(&mut plan, fails, |less| less.tracks[i].grows = None);
        }
        // Less time between two presses.
        for i in 0..plan.presses.len() {
            let start = if i == 0 { 0 } else { plan.presses[i - 1].at };
            let mut cut = plan.presses[i].at.saturating_sub(start);
            while cut > 0 {
                keep_if(&mut plan, fails, |less| {
                    for press in &mut less.presses[i..] {
                        press.at = press.at.saturating_sub(cut);
                        press.heard = press.heard.saturating_sub(cut);
                    }
                    let rates = less.rates.iter_mut().map(|change| &mut change.0);
                    let blends = less.blends.iter_mut().map(|change| &mut change.0);
                    for at in rates.chain(blends).filter(|at| **at > start) {
                        *at = at.saturating_sub(cut);
                    }
                    less.frames = less.frames.saturating_sub(cut);
                });
                cut /= 2;
            }
        }
        let least = least_frames(&plan);
        let mut cut = plan.frames.saturating_sub(least);
        while cut > 0 {
            if plan.frames.saturating_sub(cut) >= least {
                keep_if(&mut plan, fails, |less| less.frames -= cut);
            }
            cut /= 2;
        }
        // Tracks that nobody loads any more.
        for i in (0..plan.tracks.len()).rev() {
            if !plan.presses.iter().any(|press| press.what == What::Load(i)) {
                keep_if(&mut plan, fails, |less| {
                    less.tracks.remove(i);
                    for press in &mut less.presses {
                        if let What::Load(which) = &mut press.what
                            && *which > i
                        {
                            *which -= 1;
                        }
                    }
                });
            }
        }
        if plan == before {
            return plan;
        }
    }
}

fn keep_if(plan: &mut Plan, fails: &dyn Fn(&Plan) -> bool, change: impl FnOnce(&mut Plan)) {
    let mut other = plan.clone();
    change(&mut other);
    if other != *plan && fails(&other) {
        *plan = other;
    }
}

fn number_from(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.parse().ok()
}

/// What a failure looks like: the number, the shortest script, and what is wrong with it.
struct Failure {
    seed: u64,
    plan: Plan,
    wrong: String,
}

/// What [`search`] found.
struct Found {
    /// The failure with the lowest number, made shorter.
    failure: Option<Failure>,
    played: u64,
    /// How much of all the scripts could be judged, from 0 to 1, and in how much the sound could be compared too.
    judged: f64,
    known: f64,
    /// In how many scripts each of [`EVENTS`] happened.
    seen: [u64; EVENTS.len()],
}

/// Plays scripts on several threads.
fn search(make: Make, family: Family, count: u64, enough: usize) -> Found {
    let only = number_from("DECK_SEED");
    let (from, until) = only.map_or((0, count), |seed| (seed, seed + 1));
    let next = AtomicU64::new(from);
    let failed = AtomicU64::new(u64::MAX);
    let judged = Mutex::new([0.0; 2]);
    let seen = EVENTS.map(|_| AtomicU64::new(0));
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    // After a failure, only the numbers below it still matter.
                    if seed >= until || seed > failed.load(Ordering::Relaxed) {
                        return;
                    }
                    match check(make, &random_plan(seed, family), &random_blocks(seed)) {
                        Ok(verdict) => {
                            let mut sum = judged.lock().unwrap();
                            *sum = [sum[0] + verdict.judged, sum[1] + verdict.known];
                            for (count, _) in seen.iter().zip(verdict.seen).filter(|(_, now)| *now) {
                                count.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        Err(_) => drop(failed.fetch_min(seed, Ordering::Relaxed)),
                    }
                }
            });
        }
    });
    let seed = failed.into_inner();
    let failure = (seed != u64::MAX).then(|| {
        let mut blocks = random_blocks(seed);
        // Making a script shorter plays it hundreds of times, so with only one size of blocks when that is enough.
        let plan = random_plan(seed, family);
        if let Some(one) = blocks.iter().find(|one| check(make, &plan, std::slice::from_ref(*one)).is_err()) {
            blocks = vec![one.clone()];
        }
        // Shorter, but still the same kind of failure: a script cut too short fails for a reason of its own.
        let kind = |plan: &Plan| {
            let wrong = check(make, plan, &blocks).err()?;
            Some((wrong.contains("REFERENCE"), wrong.contains("never came back")))
        };
        let first = kind(&random_plan(seed, family));
        let plan = shorten(random_plan(seed, family), enough, &|plan| first.is_some() && kind(plan) == first);
        let wrong = check(make, &plan, &blocks).err().unwrap_or_default();
        Failure { seed, plan, wrong }
    });
    let played = until - from;
    let [judged, known] = judged.into_inner().unwrap().map(|sum| sum / played as f64);
    Found { failure, played, judged, known, seen: seen.map(AtomicU64::into_inner) }
}

/// Plays one family on a deck. Returns how many of them had each of
/// [`EVENTS`].
fn random_scripts(make: Make, family: Family) -> [u64; EVENTS.len()] {
    let usual = SCRIPTS.iter().find(|(of, _)| *of == family).map_or(0, |(_, count)| *count);
    let count = number_from("DECK_SCRIPTS").unwrap_or(usual);
    let Found { failure, played, judged, known, seen } = search(make, family, count, 0);
    if let Some(Failure { seed, plan, wrong }) = failure {
        panic!("script {seed} of {family:?} fails: {wrong}\nThe shortest script that still fails:\n{plan:#?}");
    }
    let [judges, compares] = [judged, known].map(|share| share * 100.0);
    println!("{family:?}: {played} scripts, {judges:.0}% of them could be judged, and {compares:.0}% of the sound");
    let least = if family == Family::Growing { 0.7 } else { 0.9 };
    assert!(judged > least || played < 8, "only {judged:.2} of {played} scripts could be judged");
    seen
}

#[test]
fn real_deck_same_rates() {
    random_scripts(engine_with, Family::Same);
}

#[test]
fn real_deck_other_rates() {
    random_scripts(engine_with, Family::Rates);
}

#[test]
fn real_deck_growing_tracks() {
    random_scripts(engine_with, Family::Growing);
}

/// The loudest click in random scripts on low notes. Files that start or stop softly, so every click is the deck's.
fn no_random_script_clicks(make: Make) {
    let count = number_from("DECK_SCRIPTS").unwrap_or(60);
    let mut played = 0;
    for seed in 0..count {
        let family = if seed % 2 == 0 { Family::Same } else { Family::Growing };
        let mut plan = random_plan(seed, family);
        // A change of card cuts what the old one played, and a slow card has no sound above 3 kHz to speak of.
        plan.rates.clear();
        // The other machines make clicks of their own.
        plan.machine = Machine::Smooth;
        if plan.rate < 44_100 {
            continue;
        }
        for track in &mut plan.tracks {
            track.places = false;
            track.frames = track.frames.max(9000);
            // A track that never ends would be cut where its writer stops, and that is not its own soft end.
            if let Some((steps, ends)) = &mut track.grows {
                *ends = true;
                if let Some(last) = steps.last_mut() {
                    last.1 = last.1.max(track.frames);
                }
            }
        }
        // The rules don't say what to do when a press needs sound that isn't decoded. Only what comes before is measured.
        let mut right = Reference::new(plan.rate);
        play(&mut right, &plan, &Blocks::Same(256));
        let mut sound = play(&mut *make(plan.rate, plan.machine), &plan, &Blocks::Same(256)).recording.sound;
        if plan.growing()
            && let Some((_, until)) = right.unsure()
        {
            sound.truncate(until as usize);
            // An end that is cut would be a click too.
            let fall = rise((plan.rate as usize / 100).min(sound.len()));
            for (frame, volume) in sound.iter_mut().rev().zip(&fall) {
                *frame = frame.map(|side| side * volume);
            }
        }
        let click = measure::click(&sound, plan.rate);
        assert!(click.db < -80.0, "script {seed}: {:.1} dB at {}\n{plan:#?}", click.db, click.frame);
        played += 1;
    }
    assert!(played > count / 3);
}

#[test]
fn reference_deck_never_clicks() {
    no_random_script_clicks(reference_deck);
}

#[test]
fn real_deck_never_clicks() {
    no_random_script_clicks(engine_with);
}

// The tests of the test: the reference deck against itself, and decks with one mistake each.

#[test]
fn reference_deck_agrees_with_itself_and_reaches_every_difficult_place() {
    let mut total = [0; EVENTS.len()];
    for (family, _) in SCRIPTS {
        let seen = random_scripts(reference_deck, family);
        for (total, count) in total.iter_mut().zip(seen) {
            *total += count;
        }
    }
    // These are the first scripts of every longer run too, so the real deck meets the same places.
    if number_from("DECK_SEED").or(number_from("DECK_SCRIPTS")).is_some() {
        return;
    }
    for (event, count) in EVENTS.into_iter().zip(total) {
        println!("{count} scripts with {event:?}");
    }
    let never: Vec<Event> = EVENTS.into_iter().zip(total).filter(|(_, count)| *count == 0).map(|pair| pair.0).collect();
    assert!(never.is_empty(), "no script reaches {never:?}");
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mistake {
    /// Takes what is made for what is heard.
    Heard,
    /// Every press takes effect one frame late.
    OneLate,
    /// A press takes effect at the start of the next block.
    BlockStart,
    /// Loses a release that comes in the same frame as the press before it.
    LostRelease,
    /// One frame out of 5000 is a thousandth too quiet.
    Quiet,
    /// Says the position of the next frame.
    Position,
}

/// The reference deck with one mistake.
struct Wrong {
    deck: Reference,
    mistake: Mistake,
    last: u64,
}

impl Deck for Wrong {
    fn press(&mut self, mut press: Stamped) -> Result<(), Stamped> {
        match self.mistake {
            Mistake::Heard => press.heard = press.at,
            Mistake::OneLate => press.at += 1,
            Mistake::BlockStart => press.at = self.deck.status().frame,
            Mistake::LostRelease if matches!(press.press, Press::CueUp) && press.at == self.last => return Ok(()),
            _ => {}
        }
        self.last = press.at;
        self.deck.press(press)
    }

    fn render(&mut self, out: &mut [Frame]) {
        let from = self.deck.status().frame;
        self.deck.render(out);
        if self.mistake == Mistake::Quiet {
            for (n, frame) in (from..).zip(out) {
                if n % 5000 == 4999 {
                    *frame = frame.map(|side| side * 0.999);
                }
            }
        }
    }

    fn status(&self) -> Status {
        let mut status = self.deck.status();
        if self.mistake == Mistake::Position && status.state == State::Playing {
            status.position += 1.0;
        }
        status
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.deck.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        self.deck.set_rate(rate);
    }

    fn set_loop_blend(&mut self, ms: f64) {
        self.deck.set_loop_blend(ms);
    }
}

fn wrong(rate: u32, mistake: Mistake) -> Box<dyn Deck> {
    Box::new(Wrong { deck: Reference::new(rate), mistake, last: u64::MAX })
}

#[test]
fn random_scripts_find_each_planted_mistake_and_make_it_short() {
    let decks: [(Mistake, Make); 6] = [
        (Mistake::Heard, |rate, _| wrong(rate, Mistake::Heard)),
        (Mistake::OneLate, |rate, _| wrong(rate, Mistake::OneLate)),
        (Mistake::BlockStart, |rate, _| wrong(rate, Mistake::BlockStart)),
        (Mistake::LostRelease, |rate, _| wrong(rate, Mistake::LostRelease)),
        (Mistake::Quiet, |rate, _| wrong(rate, Mistake::Quiet)),
        (Mistake::Position, |rate, _| wrong(rate, Mistake::Position)),
    ];
    for (mistake, make) in decks {
        find_and_make_short(make, &format!("{mistake:?}"), 0, 4);
    }
}

/// The deck makes a mistake, a random script notices it, and what is left of that script has at most `most` presses.
/// Making it shorter stops at `enough` presses, because the last steps take the most time.
fn find_and_make_short(make: Make, mistake: &str, enough: usize, most: usize) {
    let Found { failure, .. } = search(make, Family::Same, 400, enough);
    let Some(Failure { seed, plan, wrong }) = failure else { panic!("nobody noticed {mistake}") };
    println!("{mistake}: script {seed}, {} presses left. {wrong}", plan.presses.len());
    assert!(plan.presses.len() <= most, "{mistake} needs at most {most} presses, and this has more: {plan:#?}");
}

#[test]
fn random_scripts_find_each_mistake_with_loops_and_tempo_and_make_it_short() {
    fn deck(rate: u32, mistake: Planted) -> Box<dyn Deck> {
        Box::new(Reference::with(rate, mistake))
    }
    let decks: [(Planted, Make); 26] = [
        (Planted::OneEarly, |rate, _| deck(rate, Planted::OneEarly)),
        (Planted::Drift, |rate, _| deck(rate, Planted::Drift)),
        (Planted::RestDropped, |rate, _| deck(rate, Planted::RestDropped)),
        (Planted::LateOnStart, |rate, _| deck(rate, Planted::LateOnStart)),
        (Planted::ExitJumps, |rate, _| deck(rate, Planted::ExitJumps)),
        (Planted::ExitStays, |rate, _| deck(rate, Planted::ExitStays)),
        (Planted::ExitWaits, |rate, _| deck(rate, Planted::ExitWaits)),
        (Planted::BlendAfter, |rate, _| deck(rate, Planted::BlendAfter)),
        (Planted::NeverShort, |rate, _| deck(rate, Planted::NeverShort)),
        (Planted::LoadKeepsLoop, |rate, _| deck(rate, Planted::LoadKeepsLoop)),
        (Planted::PauseInNewestLap, |rate, _| deck(rate, Planted::PauseInNewestLap)),
        (Planted::EndOnBeat, |rate, _| deck(rate, Planted::EndOnBeat)),
        (Planted::NeverFewerBeats, |rate, _| deck(rate, Planted::NeverFewerBeats)),
        (Planted::HeardInLeftLap, |rate, _| deck(rate, Planted::HeardInLeftLap)),
        (Planted::CueTakesTheEnd, |rate, _| deck(rate, Planted::CueTakesTheEnd)),
        (Planted::BlendStays, |rate, _| deck(rate, Planted::BlendStays)),
        (Planted::MoveAtOnce, |rate, _| deck(rate, Planted::MoveAtOnce)),
        (Planted::MoveJumps, |rate, _| deck(rate, Planted::MoveJumps)),
        (Planted::MoveTouchesFall, |rate, _| deck(rate, Planted::MoveTouchesFall)),
        (Planted::HeardAtNewSpeed, |rate, _| deck(rate, Planted::HeardAtNewSpeed)),
        (Planted::BlendAtThisSpeed, |rate, _| deck(rate, Planted::BlendAtThisSpeed)),
        (Planted::KeyLockMoves, |rate, _| deck(rate, Planted::KeyLockMoves)),
        (Planted::LoadForgetsTempo, |rate, _| deck(rate, Planted::LoadForgetsTempo)),
        (Planted::WayBackAsSet, |rate, _| deck(rate, Planted::WayBackAsSet)),
        (Planted::FoldedOnce, |rate, _| deck(rate, Planted::FoldedOnce)),
        (Planted::CardForgetsWayBack, |rate, _| deck(rate, Planted::CardForgetsWayBack)),
    ];
    std::thread::scope(|scope| {
        for (mistake, make) in decks {
            // Load, Play, Loop in, Loop out, and what shows the mistake. Some need quantize for a fraction.
            scope.spawn(move || find_and_make_short(make, &format!("{mistake:?}"), 10, 10));
        }
    });
}
