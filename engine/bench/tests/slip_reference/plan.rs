//! A script that can be printed, made shorter and played again, and what must be the same on two right decks.

use super::tools::{PLACE, load_with, soft_low_notes};
use super::{Mistake, SlipDeck};
use deck_bench::run::{Recording, Script};
use deck_core::{Beats, Hand, Nudge, Press, State, Status, Wheel};

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub rate: u32,
    pub wheel: Wheel,
    pub tracks: Vec<TrackPlan>,
    pub presses: Vec<PressPlan>,
    pub hands: Vec<Hand>,
    pub nudges: Vec<Nudge>,
    pub frames: u64,
}

/// Low notes with beats at these places.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackPlan {
    pub rate: u32,
    pub frames: usize,
    pub beats: Vec<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressPlan {
    pub what: What,
    pub at: u64,
    pub heard: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum What {
    Load(usize),
    Play,
    CueDown,
    CueUp,
    Quantize(bool),
    KeyLock(bool),
    LoopIn,
    LoopOut,
    LoopExit,
    LoopBeats(f64),
    LoopHalve,
    LoopDouble,
    Jump(f64),
    Tempo(f64),
    Bend(f64),
    Slip(bool),
}

pub fn script(plan: &Plan) -> Script {
    let track = |i: usize| {
        let one = &plan.tracks[i];
        load_with(one.rate, &soft_low_notes(one.rate, one.frames), Beats::new(one.beats.iter().copied()))
    };
    let mut script = Script::new(plan.frames).on_wheel(plan.wheel);
    for press in &plan.presses {
        let what = match press.what {
            What::Load(i) => track(i),
            What::Play => Press::Play,
            What::CueDown => Press::CueDown,
            What::CueUp => Press::CueUp,
            What::Quantize(on) => Press::Quantize(on),
            What::KeyLock(on) => Press::KeyLock(on),
            What::LoopIn => Press::LoopIn,
            What::LoopOut => Press::LoopOut,
            What::LoopExit => Press::LoopExit,
            What::LoopBeats(beats) => Press::LoopBeats(beats),
            What::LoopHalve => Press::LoopHalve,
            What::LoopDouble => Press::LoopDouble,
            What::Jump(beats) => Press::Jump(beats),
            What::Tempo(to) => Press::Tempo(to),
            What::Bend(to) => Press::Bend(to),
            What::Slip(on) => Press::Slip(on),
        };
        script = script.press_heard(press.at, press.heard, what);
    }
    script.hands = plan.hands.clone();
    script.nudges = plan.nudges.clone();
    script
}

/// What the reference deck says about a script.
pub struct Wanted {
    pub deck: SlipDeck,
    /// Before each output frame but the first, and whether the rules leave its position and its ghost open there.
    pub statuses: Vec<(Status, bool, bool)>,
    pub recording: Recording,
}

pub fn wanted(rate: u32, script: &Script, mistake: Option<Mistake>) -> Wanted {
    let mut deck = SlipDeck::new(rate, mistake);
    deck.quiet = true;
    let recording = deck.play(script);
    let statuses = recording.blocks.iter().zip(&deck.open).map(|(block, open)| (block.status, open.0, open.1));
    let statuses = statuses.collect();
    Wanted { deck, statuses, recording }
}

/// Whether two places are the same. At the frame where a lap begins, the last digit decides which lap it is.
fn same_place(one: f64, two: f64, status: &Status) -> bool {
    let off = (one - two).abs();
    let near_edge = |on: deck_core::Loop| {
        let edge = |place: f64| (place - on.start as f64).abs().min((place - on.end()).abs()) < 1.5;
        (off - on.length).abs() < 1.5 && edge(one) && edge(two)
    };
    off < PLACE || status.looping.is_some_and(near_edge)
}

/// What differs first between what the reference says and another recording of the same script.
pub fn difference(wanted: &Wanted, other: &Recording) -> Option<String> {
    for block in &other.blocks {
        let got = block.status;
        let Some((right, open, ghost_open)) = got.frame.checked_sub(1).and_then(|i| wanted.statuses.get(i as usize))
        else {
            continue;
        };
        let near = |one: Option<f64>, two: Option<f64>| match (one, two) {
            (Some(one), Some(two)) => (one - two).abs() < 1e-6,
            (one, two) => one.is_none() && two.is_none(),
        };
        let ghost = match (right.ghost, got.ghost) {
            (Some(one), Some(two)) => *ghost_open || same_place(one, two, right),
            (one, two) => one.is_none() && two.is_none(),
        };
        let checks = [
            ("the state", right.state == got.state),
            ("the number of tracks", right.track == got.track),
            ("slip", right.slip == got.slip),
            ("whether there is a ghost", right.ghost.is_some() == got.ghost.is_some()),
            ("the place of the ghost", ghost),
            ("the loop", right.looping.map(|on| on.start) == got.looping.map(|on| on.start)),
            ("its length", near(right.looping.map(|on| on.length), got.looping.map(|on| on.length))),
            ("its beats", near(right.loop_beats, got.loop_beats)),
            ("the marked start", right.mark == got.mark),
            ("the cue point", right.cue == got.cue),
            ("whether the track follows a hand", right.hand == got.hand),
            ("the position", *open || right.state == State::Empty || same_place(right.position, got.position, right)),
        ];
        if let Some((what, _)) = checks.iter().find(|(_, same)| !same) {
            return Some(format!("{what} just before output frame {}:\nright: {right:?}\ngot:   {got:?}", got.frame));
        }
    }
    None
}
