//! Plays a plan on the reference deck and on another one, and finds the first difference.

use super::tools::soft_low_notes;
use super::{HandDeck, Place};
use deck_bench::run::{Blocks, Recording, Script, run_with};
use deck_core::{Beats, Deck, Frame, Hand, Loaded, Press, State, Status, Track, TrackWriter, Wheel};
use std::sync::Arc;

/// How far the place of another right deck may be, in track frames, and its speed.
pub const PLACE: f64 = 1e-4;
pub const SPEED: f64 = 1e-6;

/// A script that can be printed, made shorter and played again.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub rate: u32,
    pub wheel: Wheel,
    pub tracks: Vec<TrackPlan>,
    pub presses: Vec<PressPlan>,
    pub hands: Vec<Hand>,
    pub frames: u64,
}

/// Low notes that start and stop softly.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackPlan {
    pub rate: u32,
    pub frames: usize,
    /// Two tracks with another number here sound different.
    pub skip: usize,
    pub beats: Vec<f64>,
    /// From which output frame on how many frames are decoded. The last step also ends the track. Empty: all of it is
    /// there from the start.
    pub grows: Vec<(u64, usize)>,
}

impl TrackPlan {
    pub fn whole(rate: u32, frames: usize) -> TrackPlan {
        TrackPlan { rate, frames, skip: 0, beats: Vec::new(), grows: Vec::new() }
    }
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
    Tempo(f64),
    KeyLock(bool),
}

/// Decodes a track while it plays.
struct Feed {
    writer: Option<TrackWriter>,
    frames: Vec<Frame>,
    pushed: usize,
    steps: Vec<(u64, usize)>,
}

impl Feed {
    fn before(&mut self, frame: u64) {
        while self.steps.first().is_some_and(|step| step.0 <= frame) {
            let until = self.steps.remove(0).1.min(self.frames.len());
            if let Some(writer) = &mut self.writer
                && until > self.pushed
            {
                assert!(writer.push(&self.frames[self.pushed..until]).is_ok());
                self.pushed = until;
            }
            if self.steps.is_empty() {
                self.writer = None;
            }
        }
    }
}

/// The sound of each track of a plan. Making it takes longer than playing it, so it is made once.
fn sounds(plan: &Plan) -> Vec<Vec<Frame>> {
    plan.tracks.iter().map(|track| soft_low_notes(track.rate, track.frames, track.skip)).collect()
}

/// A plan as a script, with new tracks, and what decodes them.
fn script(plan: &Plan, sounds: &[Vec<Frame>]) -> (Script, Vec<Feed>, Vec<Arc<Track>>) {
    let mut feeds = Vec::new();
    let tracks: Vec<Arc<Track>> = plan
        .tracks
        .iter()
        .zip(sounds)
        .map(|(one, sound)| {
            if one.grows.is_empty() {
                return Track::from_frames(one.rate, sound);
            }
            let (writer, track) = Track::new(one.rate, Some(one.frames as u64));
            feeds.push(Feed { writer: Some(writer), frames: sound.clone(), pushed: 0, steps: one.grows.clone() });
            track
        })
        .collect();
    let mut script = Script::new(plan.frames).on_wheel(plan.wheel);
    for press in &plan.presses {
        let what = match press.what {
            What::Load(i) => Press::Load(Loaded {
                track: tracks[i].clone(),
                beats: Arc::new(Beats::new(plan.tracks[i].beats.iter().copied())),
            }),
            What::Play => Press::Play,
            What::CueDown => Press::CueDown,
            What::CueUp => Press::CueUp,
            What::Quantize(on) => Press::Quantize(on),
            What::Tempo(to) => Press::Tempo(to),
            What::KeyLock(on) => Press::KeyLock(on),
        };
        script = script.press_heard(press.at, press.heard, what);
    }
    script.hands = plan.hands.clone();
    (script, feeds, tracks)
}

/// What the reference deck says about a plan.
pub struct Wanted {
    /// Each output frame, and how close another right deck must be.
    pub sound: Vec<(Frame, f32)>,
    /// Just before each output frame, and after the last one.
    pub statuses: Vec<Status>,
    pub deck: HandDeck,
}

impl Wanted {
    pub fn reached(&self) -> impl Iterator<Item = Place> {
        Place::ALL.into_iter().filter(|place| self.deck.reached(*place))
    }
}

/// Plays a plan on the reference deck. `block` only decides how often the decoder is looked at.
pub fn wanted(plan: &Plan, block: usize) -> Wanted {
    wanted_with(plan, &sounds(plan), block)
}

fn wanted_with(plan: &Plan, sounds: &[Vec<Frame>], block: usize) -> Wanted {
    let (script, mut feeds, _) = script(plan, sounds);
    let mut deck = HandDeck::new(plan.rate);
    deck.set_wheel(plan.wheel);
    let (mut presses, mut hands) = (script.presses.into_iter().peekable(), script.hands.into_iter().peekable());
    let mut sound = Vec::with_capacity(plan.frames as usize);
    let mut statuses = vec![deck.status()];
    for n in 0..plan.frames {
        if n % block as u64 == 0 {
            feeds.iter_mut().for_each(|feed| feed.before(n));
            deck.begin_block();
        }
        // The stamps decide, so everything can be handed over when it is due.
        while let Some(press) = presses.next_if(|press| press.at <= n) {
            assert!(deck.press(press).is_ok(), "the reference deck refused a press");
        }
        while let Some(hand) = hands.next_if(|hand| hand.at <= n) {
            assert!(deck.hand(hand).is_ok(), "the reference deck refused a report");
        }
        sound.push(deck.step());
        statuses.push(deck.status());
    }
    Wanted { sound, statuses, deck }
}

/// Plays a plan on any deck.
pub fn record(plan: &Plan, make: &dyn Fn(u32) -> Box<dyn Deck>, blocks: &Blocks) -> Recording {
    record_with(plan, &sounds(plan), make, blocks).0
}

fn record_with(
    plan: &Plan,
    sounds: &[Vec<Frame>],
    make: &dyn Fn(u32) -> Box<dyn Deck>,
    blocks: &Blocks,
) -> (Recording, Vec<Arc<Track>>) {
    let (script, mut feeds, tracks) = script(plan, sounds);
    let mut deck = make(plan.rate);
    let feed = &mut |frame| feeds.iter_mut().for_each(|feed| feed.before(frame));
    (run_with(&mut *deck, &script, blocks, feed), tracks)
}

/// What is different between two statuses, if anything is.
fn status_differs(got: &Status, wanted: &Status) -> Option<String> {
    let exact = |s: &Status| (s.frame, s.state, s.track, s.cue, s.quantize, s.tempo, s.key_lock, s.hand);
    // Written so that a number that isn't one is different.
    let near = |a: f64, b: f64, most: f64| (a - b).abs() <= most;
    // On a deck without a track, nothing moves and nothing is held.
    let empty = wanted.state == State::Empty && got.state == State::Empty;
    let same = exact(got) == exact(wanted)
        && near(got.position, wanted.position, PLACE)
        && near(got.speed, wanted.speed, SPEED);
    // A paused place is a whole frame (rules 9 and 63).
    let whole = wanted.state != State::Paused || wanted.hand || got.position == wanted.position;
    (!empty && !(same && whole)).then(|| format!("the status is\n  {got:?}\nand should be\n  {wanted:?}"))
}

/// The first thing that `make` does in another way than the reference deck. `block` is how the card asks for sound.
pub fn difference(plan: &Plan, make: &dyn Fn(u32) -> Box<dyn Deck>, block: usize) -> (Wanted, Option<String>) {
    let sounds = sounds(plan);
    let wanted = wanted_with(plan, &sounds, block);
    let (recording, tracks) = record_with(plan, &sounds, make, &Blocks::Same(block));
    let found = first_difference(plan, &wanted, &recording, &tracks);
    (wanted, found)
}

fn first_difference(plan: &Plan, wanted: &Wanted, got: &Recording, tracks: &[Arc<Track>]) -> Option<String> {
    let mut found: Option<(u64, String)> = None;
    for (n, (one, (right, tolerance))) in got.sound.iter().zip(&wanted.sound).enumerate() {
        // Up to 8 falls can sound at once, and the notes stay below full volume.
        let sane = one.iter().all(|side| side.is_finite() && side.abs() < 8.0);
        // Nobody hears what is below -400 dB.
        let near = (0..2).all(|side| (one[side] - right[side]).abs() <= tolerance.max(1e-20));
        if !sane || !near {
            found = Some((n as u64, format!("output frame {n} is {one:?}, and should be {right:?} to {tolerance}")));
            break;
        }
    }
    for block in &got.blocks {
        let end = block.status.frame;
        if found.as_ref().is_some_and(|found| found.0 < end) {
            break;
        }
        if let Some(what) = status_differs(&block.status, &wanted.statuses[end as usize]) {
            found = Some((end, what));
            break;
        }
        let (missing, right) = (block.status.missing, wanted.statuses[end as usize].missing);
        // How many frames after a place the filter needs is left open. It counts at each edge that is crossed.
        let open = if right == 0 && plan.tracks.iter().all(|track| track.grows.is_empty()) { 0 } else { 4000 };
        if missing.abs_diff(right) > open {
            found =
                Some((end, format!("just before output frame {end}, {missing} frames are missing, and not {right}")));
            break;
        }
    }
    if let Some((_, what)) = found {
        return Some(what);
    }
    // Rule 23: every track but the last one comes back once, in order.
    let loads: Vec<(usize, u64)> = plan
        .presses
        .iter()
        .filter(|press| press.at < plan.frames)
        .filter_map(|press| if let What::Load(i) = press.what { Some((i, press.at)) } else { None })
        .collect();
    let old = &loads[..loads.len().saturating_sub(1)];
    // An old track is only free once it no longer sounds, 10 ms after the next one came.
    let least = loads.iter().skip(1).filter(|next| next.1 + u64::from(plan.rate) / 50 < plan.frames).count();
    let back = (least..=old.len()).contains(&got.returned.len())
        && got.returned.iter().zip(old).all(|(loaded, load)| loaded.track.same(&tracks[load.0]));
    (!back).then(|| format!("{} tracks came back, and {} should have, in order", got.returned.len(), old.len()))
}

/// Stops the test with the plan when `make` differs from the reference deck.
#[track_caller]
pub fn same(plan: &Plan, make: &dyn Fn(u32) -> Box<dyn Deck>, block: usize, what: &str) {
    let (wanted, found) = difference(plan, make, block);
    assert_eq!(wanted.deck.unsure(), None, "{what}: the rules leave this script open");
    if let Some(found) = found {
        panic!("{what}: {found}\n{plan:?}");
    }
}
