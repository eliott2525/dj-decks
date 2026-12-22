//! What the `play_` tests share: scripts, tracks, and a way to run each test on both decks.

use super::Reference;
use super::compare::Right;
use super::machines::{self, Machine};
use deck_bench::run::{Blocks, Recording, Script, run, run_with};
use deck_bench::tracks;
use deck_core::{Beats, Deck, Engine, Frame, LOOP_MS, LOOP_SHORT_MS, Loaded, Loop, Press, SILENCE, Stamped};
use deck_core::{State, Status, Track, TrackWriter, blend, blend_at, rise};
use std::sync::Arc;

/// Makes a new deck for a sound card with this rate.
pub type Make = fn(u32) -> Box<dyn Deck>;

pub fn reference(rate: u32) -> Box<dyn Deck> {
    Box::new(Reference::new(rate))
}

pub fn engine(rate: u32) -> Box<dyn Deck> {
    Box::new(Engine::new(rate))
}

/// The real deck with one of the grain machines of the tests.
pub fn engine_with(rate: u32, machine: Machine) -> Box<dyn Deck> {
    Box::new(Engine::with_key_lock(rate, Some(machine.make())))
}

/// Plays a script on the deck and on the reference deck, one frame at a time, and compares all of it up to where the
/// reference deck has a doubt. Returns the sound, and how much of it was compared, from 0 to 1.
#[track_caller]
pub fn agrees(
    make: impl Fn(u32) -> Box<dyn Deck>,
    machine: Option<Machine>,
    rate: u32,
    script: &Script,
) -> (Vec<Frame>, f64) {
    let mut right = Reference::new(rate);
    right.loose = machine.map_or(f64::INFINITY, Machine::loose);
    let recording = run(&mut right, script, &Blocks::Same(1));
    let right = Right::new(&right, recording);
    machines::listen(0);
    let got = run(&mut *make(rate), script, &Blocks::Same(1));
    assert_eq!(machines::broken(), None, "{script:?}");
    if let Err(wrong) = right.check(&got, false) {
        let presses: Vec<_> = script.presses.iter().map(|s| (s.at, s.heard, in_short(&s.press))).collect();
        panic!("{wrong}\nat rate {rate}: {presses:?}");
    }
    (got.sound, right.until as f64 / script.frames as f64)
}

fn in_short(press: &Press) -> String {
    if let Press::Load(loaded) = press { format!("Load({:?})", loaded.track.len()) } else { format!("{press:?}") }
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

/// The same, with a new length for the blend (rule 31) before each of these output frames.
pub fn play_with_blends(make: Make, script: &Script, lengths: &[(u64, f64)]) -> Recording {
    let mut deck = make(R);
    run_with(&mut BlendLengths { deck: &mut *deck, lengths }, script, &Blocks::Same(1), &mut |_| {})
}

/// A deck whose blend gets a new length just before some output frames, in their order. Blocks are cut there.
pub struct BlendLengths<'a> {
    pub deck: &'a mut dyn Deck,
    pub lengths: &'a [(u64, f64)],
}

impl Deck for BlendLengths<'_> {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        self.deck.press(press)
    }

    fn render(&mut self, mut out: &mut [Frame]) {
        while let Some(((at, ms), rest)) = self.lengths.split_first() {
            let before = at.saturating_sub(self.deck.status().frame);
            if before >= out.len() as u64 {
                break;
            }
            if before > 0 {
                let (first, last) = out.split_at_mut(before as usize);
                self.deck.render(first);
                out = last;
            }
            self.deck.set_loop_blend(*ms);
            self.lengths = rest;
        }
        self.deck.render(out);
    }

    fn status(&self) -> Status {
        self.deck.status()
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.deck.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        self.deck.set_rate(rate);
    }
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

/// Rule 31: how many output frames a blend lasts, in a loop that lasts `length` output frames.
pub fn blend_frames(rate: u32, length: f64) -> u64 {
    (LOOP_MS * f64::from(rate) / 1000.0).min(length / 2.0).floor() as u64
}

/// Rules 29 and 31: the shortest blend, in output frames at the rate [`R`].
pub fn short() -> u64 {
    (LOOP_SHORT_MS * f64::from(R) / 1000.0).floor() as u64
}

/// A deck at the rate [`R`] that is paused at `start`, with a loop from `start` to `end` that is on. It is silent from
/// output frame `end + 1000` on, and Play there makes `start` sound at `end + 1088`.
///
/// Track frame `p` sounds at output frame `p + 88` at first. Loop out comes on the paused deck, so there is no late jump.
pub fn loop_set(start: u64, end: u64, load: Press) -> Script {
    Script::new(end + 1000)
        .press(0, load)
        .press(0, Press::Play)
        .press(start + S, Press::LoopIn)
        .press(end + S, Press::Play)
        .press(end + S, Press::LoopOut)
}

/// The same deck, playing the loop. Returns the output frame where `start` sounds for the first time too.
pub fn loop_playing(start: u64, end: u64, load: Press, more: u64) -> (Script, u64) {
    (longer(loop_set(start, end, load), more).press(end + 1000, Press::Play), end + 1000 + S)
}

/// A frame of a track, and silence outside it (rules 8 and 36).
pub fn frame_of(track: &[Frame], place: i64) -> Frame {
    usize::try_from(place).ok().and_then(|place| track.get(place)).copied().unwrap_or(SILENCE)
}

/// Rule 31: from output frame `at`, the lap that is at track frame `old` goes on and falls, and the one at `new` rises.
/// Both are multiplied by `volume`, which is given the number of frames since `at`.
#[track_caller]
pub fn blends_with(
    sound: &[Frame],
    at: u64,
    frames: u64,
    track: &[Frame],
    old: i64,
    new: i64,
    volume: impl Fn(u64) -> f64,
) {
    for (i, [down, up]) in (0..).zip(blend(frames as usize)) {
        let both = plus(
            times(frame_of(track, old + i), f64::from(down) * volume(i as u64)),
            times(frame_of(track, new + i), f64::from(up) * volume(i as u64)),
        );
        let n = at + i as u64;
        close(sound[n as usize], both, 3e-6, n);
    }
}

#[track_caller]
pub fn blends(sound: &[Frame], at: u64, frames: u64, track: &[Frame], old: u64, new: i64) {
    blends_with(sound, at, frames, track, old as i64, new, |_| 1.0);
}

/// Rule 29: from output frame `at`, the lap at track frame `old` blends into the one at `new`, for `frames` frames. At
/// output frame `exit`, an Exit turns that back. All of it is multiplied by `volume`, which is given the output frame.
/// Returns the first output frame where only the old lap sounds.
#[track_caller]
pub fn turns_back(
    sound: &[Frame],
    (at, frames): (u64, u64),
    exit: u64,
    track: &[Frame],
    (old, new): (i64, i64),
    volume: impl Fn(u64) -> f64,
) -> u64 {
    let until = (at + frames).max(exit + short());
    for n in at..until {
        let i = (n - at) as i64;
        let rises = f64::from(blend_at(i as usize, frames as usize)[1]);
        let stays = if n < exit { 1.0 } else { f64::from(blend_at((n - exit) as usize, (until - exit) as usize)[0]) };
        let share = rises * stays;
        let both = plus(
            times(frame_of(track, old + i), (1.0 - share) * volume(n)),
            times(frame_of(track, new + i), share * volume(n)),
        );
        close(sound[n as usize], both, 3e-6, n);
    }
    until
}

/// A loop from `start` that jumps in time. Lap 0 has `start` at output frame `zero`, and lap `k` begins `behind[k - 1]`
/// frames later. Checks every frame up to the blend at the end of the last lap.
#[track_caller]
pub fn laps_are(sound: &[Frame], zero: u64, track: &[Frame], start: u64, behind: &[u64], frames: u64) {
    let mut from = 0;
    for next in behind {
        let length = next - from;
        plays_exactly(sound, zero + from, track, start, length - frames);
        let old = start + length - frames;
        blends(sound, zero + next - frames, frames, track, old, start as i64 - frames as i64);
        from = *next;
    }
}

/// The loop that is on just before output frame `n`: its start and its length.
#[track_caller]
pub fn loop_is(recording: &Recording, n: u64, start: u64, length: f64) {
    let status = before(recording, n);
    let Some(Loop { start: got, length: long }) = status.looping else {
        panic!("no loop is on just before output frame {n}: {status:?}")
    };
    assert!(got == start && (long - length).abs() < 1e-6, "the loop is {status:?} and not {start} + {length}");
    assert_eq!(status.mark, None, "a start is still marked while a loop is on");
}

/// No loop is on just before output frame `n`, and this is the marked start.
#[track_caller]
pub fn no_loop(recording: &Recording, n: u64, mark: Option<u64>) {
    let status = before(recording, n);
    assert_eq!((status.looping, status.mark), (None, mark), "just before output frame {n}");
}

/// Plays `script` one frame at a time on a track that is decoded in `steps`, as in [`Feed::new`]. The track is loaded at
/// output frame 0, before the other presses.
pub fn play_fed(
    make: Make,
    track: &[Frame],
    beats: &[f64],
    steps: &[(u64, usize)],
    ends: bool,
    script: Script,
) -> Recording {
    let (mut feed, shared) = Feed::new(R, track.to_vec(), steps, ends);
    let mut whole = Script::new(script.frames).press(0, load_track(shared, Beats::new(beats.iter().copied())));
    whole.presses.extend(script.presses);
    whole.rates = script.rates;
    run_with(&mut *make(R), &whole, &Blocks::Same(1), &mut |frame| feed.before(frame))
}
