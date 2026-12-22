//! What the `jump_` and `nudge_` tests share: scripts, tracks, and a way to run each test on both decks.

use super::Reference;
use deck_bench::run::{Blocks, Recording, Script, run};
use deck_bench::tracks;
use deck_core::{
    Beats, Deck, Engine, Frame, LOOP_MS, LOOP_SHORT_MS, Loaded, Press, START_MS, STOP_MS, State, Status, Track,
    blend_at, rise,
};
use std::sync::Arc;

/// Makes a new deck for a sound card with this rate.
pub type Make = fn(u32) -> Box<dyn Deck>;

pub fn reference(rate: u32) -> Box<dyn Deck> {
    Box::new(Reference::new(rate))
}

pub fn engine(rate: u32) -> Box<dyn Deck> {
    Box::new(Engine::new(rate))
}

/// The real deck with the key lock that the app uses.
pub fn with_key_lock(rate: u32) -> Box<dyn Deck> {
    Box::new(Engine::with_key_lock(rate, Some(stretch_own::make)))
}

/// Runs each test on the reference deck and on the real one: `reference_deck::name` and `real_deck::name`.
#[macro_export]
macro_rules! on_both_jump_decks {
    ($($name:ident,)*) => {
        mod reference_deck {
            $(#[test] fn $name() { super::$name($crate::jump_reference::tools::reference); })*
        }
        mod real_deck {
            $(#[test] fn $name() { super::$name($crate::jump_reference::tools::engine); })*
        }
    };
}

/// Most tests use this rate for the file and the card, because all the times are whole output frames there.
pub const R: u32 = 48_000;
/// A start: 2 ms are 96 output frames. Many tests count with that number.
pub const S: u64 = frames_of(START_MS);
/// The blend of a jump (rule 72).
pub const SHORT: u64 = frames_of(LOOP_SHORT_MS);
/// A stop.
pub const F: u64 = frames_of(STOP_MS);
/// The blend of a loop.
pub const B: u64 = frames_of(LOOP_MS);
/// One beat at 120 beats a minute.
pub const BEAT: u64 = 24_000;

const fn frames_of(ms: f64) -> u64 {
    (ms * R as f64 / 1000.0) as u64
}

pub fn load_track(track: Arc<Track>, beats: Beats) -> Press {
    Press::Load(Loaded { track, beats: Arc::new(beats) })
}

pub fn load(rate: u32, frames: &[Frame], beats: &[f64]) -> Press {
    load_track(Track::from_frames(rate, frames), Beats::new(beats.iter().copied()))
}

/// Beats with equal gaps, the first one on frame 0.
pub fn steady(gap: f64, frames: usize) -> Vec<f64> {
    (0..).map(|i| f64::from(i) * gap).take_while(|place| *place <= frames as f64).collect()
}

/// A track in which each frame says its own place, with a beat every [`BEAT`] frames.
pub struct Sheet {
    pub frames: Vec<Frame>,
    pub beats: Vec<f64>,
}

impl Sheet {
    pub fn new(frames: usize) -> Sheet {
        Sheet::with(frames, &steady(BEAT as f64, frames))
    }

    pub fn with(frames: usize, beats: &[f64]) -> Sheet {
        Sheet { frames: tracks::places(0, frames), beats: beats.to_vec() }
    }

    pub fn load(&self) -> Press {
        load(R, &self.frames, &self.beats)
    }

    /// A deck that plays from frame 0: track frame `p` sounds at output frame `p + 96`.
    pub fn playing(&self, frames: u64) -> Script {
        Script::new(frames).press(0, self.load()).press(0, Press::Play)
    }

    /// The same with quantize on.
    pub fn quantized(&self, frames: u64) -> Script {
        Script::new(frames).press(0, self.load()).press(0, Press::Quantize(true)).press(0, Press::Play)
    }

    /// From output frame `out` on, `frames` frames are exactly the track from `place` on.
    #[track_caller]
    pub fn plays(&self, sound: &[Frame], out: u64, place: u64, frames: u64) {
        for i in 0..frames {
            let (got, wanted) = (sound[(out + i) as usize], self.frames[(place + i) as usize]);
            assert!(
                got == wanted,
                "output frame {} is track frame {:?}, and should be {}",
                out + i,
                tracks::place(got),
                place + i
            );
        }
    }

    /// The usual blend of a loop, whose next lap begins at output frame `at`: from its end at `end` to its start at `start`.
    #[track_caller]
    pub fn next_lap(&self, sound: &[Frame], at: u64, end: u64, start: u64) {
        self.blends(sound, at - B, B, (end - B) as i64, start as i64 - B as i64);
    }

    /// From output frame `out` on, the track goes from `old` to `new` in a blend of `frames`.
    #[track_caller]
    pub fn blends(&self, sound: &[Frame], out: u64, frames: u64, old: i64, new: i64) {
        let at = |place: i64| {
            let frame = usize::try_from(place).ok().and_then(|place| self.frames.get(place)).copied();
            frame.unwrap_or([0.0; 2]).map(f64::from)
        };
        for i in 0..frames {
            let [down, up] = blend_at(i as usize, frames as usize).map(f64::from);
            let (old, new) = (at(old + i as i64), at(new + i as i64));
            for side in 0..2 {
                let (got, wanted) = (f64::from(sound[(out + i) as usize][side]), old[side] * down + new[side] * up);
                assert!((got - wanted).abs() < 3e-6, "output frame {} is {got}, and should be {wanted}", out + i);
            }
        }
    }
}

/// Plays a script one frame at a time, so that there is a status for each frame.
pub fn play(make: Make, script: &Script) -> Recording {
    run(&mut *make(R), script, &Blocks::Same(1))
}

/// Where the deck stood just before output frame `n`, before the presses of that frame.
pub fn before(recording: &Recording, n: u64) -> Status {
    let status = recording.blocks[n as usize - 1].status;
    assert_eq!(status.frame, n, "the deck counts its output frames wrong");
    status
}

#[track_caller]
pub fn stands(recording: &Recording, n: u64, state: State, position: f64) {
    let status = before(recording, n);
    assert_eq!((status.state, status.position), (state, position), "just before output frame {n}");
}

/// The position just before output frame `n`, to a thousandth of a frame.
#[track_caller]
pub fn place_is(recording: &Recording, n: u64, wanted: f64) {
    let got = before(recording, n).position;
    assert!((got - wanted).abs() < 1e-3, "just before output frame {n} the place is {got}, and should be {wanted}");
}

/// The loop that is on just before output frame `n`: its start, its length and its number of beats.
#[track_caller]
pub fn loop_is(recording: &Recording, n: u64, start: u64, length: f64, beats: Option<f64>) {
    let status = before(recording, n);
    let Some(on) = status.looping else { panic!("no loop is on just before output frame {n}: {status:?}") };
    let near = on.start == start && (on.length - length).abs() < 1e-6;
    let same = match (status.loop_beats, beats) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-9,
        (a, b) => a == b,
    };
    assert!(
        near && same,
        "just before {n} the loop is {on:?} of {:?} beats, and not {start} + {length} of {beats:?}",
        status.loop_beats
    );
}

#[track_caller]
pub fn no_loop(recording: &Recording, n: u64) {
    let status = before(recording, n);
    assert_eq!((status.looping, status.loop_beats), (None, None), "just before output frame {n}");
}

/// The volume of a stop, `k` frames after it began.
pub fn down(k: u64) -> f64 {
    rise(F as usize).get(k as usize).map_or(0.0, |v| 1.0 - f64::from(*v))
}

/// Low notes that start and stop softly, so every click in the sound was made by the deck.
/// `skip` starts them later, to have tracks that differ.
pub fn soft_low_notes(rate: u32, frames: usize, skip: usize) -> Vec<Frame> {
    let mut notes = tracks::low_notes(rate, frames + skip).split_off(skip);
    let edge = rise((rate as usize / 50).min(frames / 2));
    for (i, volume) in edge.iter().enumerate() {
        for at in [i, frames - 1 - i] {
            notes[at] = notes[at].map(|side| side * volume);
        }
    }
    notes
}

/// Numbers that look random and are always the same for the same seed.
pub struct Dice(pub u64);

impl Dice {
    pub fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, end: u64) -> u64 {
        self.draw() % end.max(1)
    }

    /// True `times` times out of 100.
    pub fn chance(&mut self, times: u64) -> bool {
        self.below(100) < times
    }

    pub fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len() as u64) as usize]
    }

    pub fn between(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * self.below(1 << 30) as f64 / (1u64 << 30) as f64
    }
}
