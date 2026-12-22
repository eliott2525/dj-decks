//! What the `play_` tests share: scripts, tracks, and a way to run each test on both decks.

use super::Reference;
use deck_bench::run::{Blocks, Recording, Script, run};
use deck_bench::tracks;
use deck_core::{Beats, Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, State, Status, Track, TrackWriter, rise};
use std::sync::Arc;

/// Makes a new deck for a sound card with this rate.
pub type Make = fn(u32) -> Box<dyn Deck>;

pub fn reference(rate: u32) -> Box<dyn Deck> {
    Box::new(Reference::new(rate))
}

pub fn engine(rate: u32) -> Box<dyn Deck> {
    Box::new(Engine::new(rate))
}

/// Runs each test on the reference deck and on the real one: `reference_deck::name` and `real_deck::name`.
#[macro_export]
macro_rules! on_both_decks {
    ($($(#[$note:meta])* $name:ident,)*) => {
        mod reference_deck {
            $($(#[$note])* #[test] fn $name() { super::$name($crate::reference::tools::reference); })*
        }
        mod real_deck {
            $($(#[$note])* #[test] fn $name() { super::$name($crate::reference::tools::engine); })*
        }
    };
}

/// Most tests use this rate for the file and the card.
pub const R: u32 = 44_100;
/// 2 ms at that rate is 88.2 output frames, and 10 ms is 441.
pub const S: u64 = 88;
pub const F: u64 = 441;

/// A track without beats, from its frames.
pub fn load(rate: u32, frames: &[Frame]) -> Press {
    load_track(Track::from_frames(rate, frames), Beats::default())
}

pub fn load_with_beats(rate: u32, frames: &[Frame], beats: &[f64]) -> Press {
    load_track(Track::from_frames(rate, frames), Beats::new(beats.iter().copied()))
}

pub fn load_track(track: Arc<Track>, beats: Beats) -> Press {
    Press::Load(Loaded { track, beats: Arc::new(beats) })
}

/// A track where each frame says its own place.
pub fn places(frames: usize) -> Vec<Frame> {
    tracks::places(0, frames)
}

/// Loads `press` and brings the deck to a pause at `position`. It is silent from output frame `position + 1000` on.
/// Only for a file and a card at the rate [`R`].
///
/// Play at 0 makes track frame 0 sound at 88, so `position` is heard at `position + 88`.
pub fn paused_at(position: u64, load: Press) -> Script {
    let script = Script::new(position + 1000).press(0, load);
    if position == 0 { script } else { script.press(0, Press::Play).press(position + S, Press::Play) }
}

/// A script that goes on for `more` frames.
pub fn longer(mut script: Script, more: u64) -> Script {
    script.frames += more;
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

#[track_caller]
pub fn stands(recording: &Recording, n: u64, state: State, position: f64) {
    let status = before(recording, n);
    assert_eq!((status.state, status.position), (state, position), "just before output frame {n}");
}

#[track_caller]
pub fn cue_is(recording: &Recording, n: u64, cue: u64) {
    assert_eq!(before(recording, n).cue, cue, "the cue point just before output frame {n}");
}

/// From output frame `out`, `frames` frames are exactly the track from `place` on.
#[track_caller]
pub fn plays_exactly(sound: &[Frame], out: u64, track: &[Frame], place: u64, frames: u64) {
    for i in 0..frames {
        let (got, wanted) = (sound[(out + i) as usize], track[(place + i) as usize]);
        assert!(got == wanted, "output frame {} is {got:?}, and track frame {} is {wanted:?}", out + i, place + i);
    }
}

#[track_caller]
pub fn silent(sound: &[Frame], from: u64, to: u64) {
    for n in from..to {
        assert!(sound[n as usize] == SILENCE, "output frame {n} is {:?}, and should be silent", sound[n as usize]);
    }
}

#[track_caller]
pub fn close(got: Frame, wanted: [f64; 2], tolerance: f64, n: u64) {
    let far = (0..2).any(|side| (f64::from(got[side]) - wanted[side]).abs() > tolerance);
    let bad = got.iter().any(|side| !side.is_finite());
    assert!(!far && !bad, "output frame {n} is {got:?}, and should be {wanted:?}");
}

/// The volumes of a start and of a stop, from [`rise`]. `frames` is how long they last.
pub fn up(k: u64, frames: u64) -> f64 {
    rise(frames as usize).get(k as usize).map_or(1.0, |v| f64::from(*v))
}

pub fn down(k: u64, frames: u64) -> f64 {
    rise(frames as usize).get(k as usize).map_or(0.0, |v| 1.0 - f64::from(*v))
}

pub fn times(frame: Frame, volume: f64) -> [f64; 2] {
    frame.map(|side| f64::from(side) * volume)
}

pub fn plus(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

/// A deck pressed by hand, for what a script can't do: presses that come late, early or too many at once.
pub struct Hand {
    pub deck: Box<dyn Deck>,
}

impl Hand {
    pub fn new(make: Make) -> Hand {
        Hand { deck: make(R) }
    }

    #[track_caller]
    pub fn press(&mut self, at: u64, heard: u64, press: Press) {
        assert!(self.deck.press(Stamped { press, at, heard }).is_ok(), "the deck refused a press");
    }

    pub fn render(&mut self, frames: usize) -> Vec<Frame> {
        let mut out = vec![[f32::NAN; 2]; frames];
        self.deck.render(&mut out);
        out
    }

    #[track_caller]
    pub fn stands(&self, state: State, position: f64) {
        let status = self.deck.status();
        assert_eq!((status.state, status.position), (state, position), "just before output frame {}", status.frame);
    }
}

/// Decodes a track while it plays: hand its [`Feed::before`] to [`deck_bench::run::run_with`].
pub struct Feed {
    writer: Option<TrackWriter>,
    frames: Vec<Frame>,
    pushed: usize,
    /// From this output frame on, this many frames are decoded. The last step also ends the track when `ends`.
    /// The track shows them one [`deck_core::CHUNK`] at a time, and the rest only at the end.
    steps: Vec<(u64, usize)>,
    ends: bool,
}

impl Feed {
    pub fn new(rate: u32, frames: Vec<Frame>, steps: &[(u64, usize)], ends: bool) -> (Feed, Arc<Track>) {
        let (writer, track) = Track::new(rate, Some(frames.len() as u64));
        (Feed { writer: Some(writer), frames, pushed: 0, steps: steps.to_vec(), ends }, track)
    }

    pub fn before(&mut self, frame: u64) {
        while self.steps.first().is_some_and(|step| step.0 <= frame) {
            let (_, until) = self.steps.remove(0);
            let until = until.min(self.frames.len());
            if let Some(writer) = &mut self.writer
                && until > self.pushed
            {
                assert!(writer.push(&self.frames[self.pushed..until]).is_ok());
                self.pushed = until;
            }
            if self.steps.is_empty() && self.ends {
                self.writer = None;
            }
        }
    }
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
