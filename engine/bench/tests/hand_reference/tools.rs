//! What the `hand_` tests share: scripts, tracks, and a way to run each test on both decks.

use super::HandDeck;
use deck_bench::run::{Blocks, Recording, Script, run};
use deck_bench::tracks;
use deck_core::{Beats, Deck, Engine, Frame, Hand, Loaded, Press, SILENCE, Stamped, State, Status, Track, rise};
use std::sync::Arc;

/// Makes a new deck for a sound card with this rate.
pub type Make = fn(u32) -> Box<dyn Deck>;

pub fn reference(rate: u32) -> Box<dyn Deck> {
    Box::new(HandDeck::new(rate))
}

pub fn engine(rate: u32) -> Box<dyn Deck> {
    Box::new(Engine::new(rate))
}

/// Runs each test on the reference deck and on the real one: `reference_deck::name` and `real_deck::name`.
#[macro_export]
macro_rules! on_both_hand_decks {
    ($($(#[$note:meta])* $name:ident,)*) => {
        mod reference_deck {
            $($(#[$note])* #[test] fn $name() { super::$name($crate::hand_reference::tools::reference); })*
        }
        mod real_deck {
            $($(#[$note])* #[test] fn $name() { super::$name($crate::hand_reference::tools::engine); })*
        }
    };
}

/// Most tests use this rate for the file and the card. All times of the hand are whole output frames there.
pub const R: u32 = 48_000;
/// 2 ms: a start.
pub const S: u64 = 96;
/// 10 ms: a stop, a touch, a release and a tempo move.
pub const F: u64 = 480;
/// The `gap` and the `smooth` of a trackpad, and the time after which its hand is heard: `gap` and half of `smooth`.
pub const GAP: u64 = 576;
pub const SMOOTH: u64 = 768;
pub const DELAY: u64 = 960;
/// How long after the last movement of a trackpad the sound rests.
pub const REST: u64 = GAP + SMOOTH;

pub fn load(rate: u32, frames: &[Frame]) -> Press {
    load_track(Track::from_frames(rate, frames), Beats::default())
}

pub fn load_track(track: Arc<Track>, beats: Beats) -> Press {
    Press::Load(Loaded { track, beats: Arc::new(beats) })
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

/// A track that never changes. What comes out is the volume times this.
pub const LEVEL: Frame = [0.5, -0.25];

pub fn level(frames: usize) -> Vec<Frame> {
    vec![LEVEL; frames]
}

/// A deck that plays `track` from its first frame, at normal speed. Just before output frame `n` it is at track frame
/// `n - 96`.
pub fn playing(track: Press, frames: u64) -> Script {
    Script::new(frames).press(0, track).press(0, Press::Play)
}

/// A deck that is paused at `position`, which isn't 0, and silent from output frame `position + 1000` on.
pub fn standing(position: u64, track: Press, more: u64) -> Script {
    playing(track, position + 1000 + more).press(position + S, Press::Play)
}

/// The hand of touch `touch` moves at a steady `speed` from output frame `from` for `frames`, with a report every `every`.
/// It begins at `gone` seconds. The last report is at `from + frames`.
pub fn steady(mut script: Script, touch: u64, from: u64, frames: u64, every: u64, gone: f64, speed: f64) -> Script {
    for k in (0..=frames).step_by(every as usize) {
        script = script.hand(from + k, touch, gone + speed * k as f64 / f64::from(R));
    }
    script
}

/// Plays a script one frame at a time, so that there is a status for each frame.
pub fn play(make: Make, script: &Script) -> Recording {
    play_at(make, R, script)
}

pub fn play_at(make: Make, rate: u32, script: &Script) -> Recording {
    run(&mut *make(rate), script, &Blocks::Same(1))
}

/// Where the deck stood just before output frame `n`, in a recording made one frame at a time.
pub fn before(recording: &Recording, n: u64) -> Status {
    let status = recording.blocks[n as usize - 1].status;
    assert_eq!(status.frame, n, "the deck counts its output frames wrong");
    status
}

/// The place just before output frame `n`, to a ten thousandth of a frame.
#[track_caller]
pub fn place_is(recording: &Recording, n: u64, wanted: f64) {
    let got = before(recording, n).position;
    assert!((got - wanted).abs() < 1e-4, "just before output frame {n} the place is {got}, and should be {wanted}");
}

#[track_caller]
pub fn speed_is(recording: &Recording, n: u64, wanted: f64) {
    let got = before(recording, n).speed;
    assert!((got - wanted).abs() < 1e-6, "just before output frame {n} the speed is {got}, and should be {wanted}");
}

#[track_caller]
pub fn stands(recording: &Recording, n: u64, state: State, position: f64) {
    let status = before(recording, n);
    assert_eq!((status.state, status.position), (state, position), "just before output frame {n}");
}

/// The hand is on the wheel, or the track still follows it.
#[track_caller]
pub fn hand_is(recording: &Recording, n: u64, on: bool) {
    assert_eq!(before(recording, n).hand, on, "whether the track follows the hand just before output frame {n}");
}

#[track_caller]
pub fn silent(sound: &[Frame], from: u64, to: u64) {
    for n in from..to {
        assert!(sound[n as usize] == SILENCE, "output frame {n} is {:?}, and should be silent", sound[n as usize]);
    }
}

#[track_caller]
pub fn close(got: Frame, wanted: [f64; 2], tolerance: f64, n: u64) {
    // Written so that a sound that isn't a number is far too.
    let near = (0..2).all(|side| (f64::from(got[side]) - wanted[side]).abs() <= tolerance);
    assert!(near, "output frame {n} is {got:?}, and should be {wanted:?}");
}

/// Output frame `n` is `track` at `place`, times `volume`. Only for [`soft_low_notes`].
#[track_caller]
pub fn sounds(sound: &[Frame], n: u64, track: &[Frame], place: f64, volume: f64) {
    let wanted = between(track, place).map(|side| side * volume);
    close(sound[n as usize], wanted, f64::from(super::FILTERED), n);
}

/// The volume of output frame `n`, on a track of [`level`].
#[track_caller]
pub fn volume_is(sound: &[Frame], n: u64, volume: f64) {
    close(sound[n as usize], LEVEL.map(|side| f64::from(side) * volume), 1e-4, n);
}

/// A track of low notes between two of its frames, by the curve through the four frames around the place.
pub fn between(track: &[Frame], place: f64) -> [f64; 2] {
    let at = |i: f64| track.get(i as usize).filter(|_| i >= 0.0).copied().unwrap_or(SILENCE).map(f64::from);
    let (first, x) = (place.floor(), place - place.floor());
    let near = [at(first - 1.0), at(first), at(first + 1.0), at(first + 2.0)];
    let weights = [
        -x * (x - 1.0) * (x - 2.0) / 6.0,
        (x + 1.0) * (x - 1.0) * (x - 2.0) / 2.0,
        -(x + 1.0) * x * (x - 2.0) / 2.0,
        (x + 1.0) * x * (x - 1.0) / 6.0,
    ];
    [0, 1].map(|side| near.iter().zip(weights).map(|(frame, weight)| frame[side] * weight).sum())
}

/// The volume of a stop, `k` frames after it began. From 1 down to 0.
pub fn down(k: u64) -> f64 {
    rise(F as usize).get(k as usize).map_or(0.0, |v| 1.0 - f64::from(*v))
}

pub fn up(k: u64) -> f64 {
    rise(S as usize).get(k as usize).map_or(1.0, |v| f64::from(*v))
}

/// A deck pressed by hand, for what a script can't do: reports that come late, early or too many at once.
pub struct ByHand {
    pub deck: Box<dyn Deck>,
}

impl ByHand {
    pub fn new(make: Make) -> ByHand {
        ByHand { deck: make(R) }
    }

    #[track_caller]
    pub fn press(&mut self, at: u64, press: Press) {
        assert!(self.deck.press(Stamped { press, at, heard: at }).is_ok(), "the deck refused a press");
    }

    #[track_caller]
    pub fn hand(&mut self, at: u64, touch: u64, gone: f64) {
        assert!(self.deck.hand(Hand { touch, at, gone, on: true }).is_ok(), "the deck refused a report");
    }

    #[track_caller]
    pub fn release(&mut self, at: u64, touch: u64, gone: f64) {
        assert!(self.deck.hand(Hand { touch, at, gone, on: false }).is_ok(), "the deck refused a release");
    }

    /// Plays up to output frame `until`.
    pub fn render_to(&mut self, until: u64) -> Vec<Frame> {
        let mut out = vec![[f32::NAN; 2]; (until - self.deck.status().frame) as usize];
        self.deck.render(&mut out);
        out
    }

    #[track_caller]
    pub fn place_is(&self, wanted: f64) {
        let status = self.deck.status();
        let far = (status.position - wanted).abs();
        assert!(
            far < 1e-4,
            "at output frame {} the place is {}, and should be {wanted}",
            status.frame,
            status.position
        );
    }
}
