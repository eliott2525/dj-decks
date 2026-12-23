//! Plays a plan on the reference deck and on another one, and finds the first difference.

use super::tools::soft_low_notes;
use super::{HandDeck, Near, Open, Place};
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
    /// The deck has a grain machine for key lock.
    pub locks: bool,
    /// Another sound card at the end, with this rate. The presses and reports of that moment and later still wait then.
    pub card: Option<u32>,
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
    LoopIn,
    LoopExit,
    /// The beats of this track of the plan, for the track that is on the deck (rule 23a).
    Beats(usize),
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
            What::LoopIn => Press::LoopIn,
            What::LoopExit => Press::LoopExit,
            What::Beats(i) => Press::Beats(Arc::new(Beats::new(plan.tracks[i].beats.iter().copied()))),
        };
        script = script.press_heard(press.at, press.heard, what);
    }
    script.hands = plan.hands.clone();
    (script, feeds, tracks)
}

/// What the reference deck says about a plan.
pub struct Wanted {
    /// Each output frame, and how close another right deck must be.
    pub sound: Vec<(Frame, Near)>,
    /// Just before each output frame, and after the last one.
    pub statuses: Vec<Status>,
    /// Whether the rules leave `Status::hand` open, for each of these statuses.
    pub hand_is_open: Vec<bool>,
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
    deck.locks = plan.locks;
    deck.set_wheel(plan.wheel);
    let (mut presses, mut hands) = (script.presses.into_iter().peekable(), script.hands.into_iter().peekable());
    let mut sound = Vec::with_capacity(plan.frames as usize);
    let (mut statuses, mut hand_is_open) = (vec![deck.status()], vec![false]);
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
        hand_is_open.push(deck.hand_is_open());
    }
    Wanted { sound, statuses, hand_is_open, deck }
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
    let exact = |s: &Status| (s.state, s.track, s.cue, s.quantize, s.tempo, s.key_lock, s.hand, s.mark);
    // Written so that a number that isn't one is different.
    let near = |a: f64, b: f64, most: f64| (a - b).abs() <= most;
    // On a deck without a track, nothing moves and nothing is held.
    let empty = wanted.state == State::Empty && got.state == State::Empty;
    let same = got.frame == wanted.frame
        && exact(got) == exact(wanted)
        && near(got.position, wanted.position, PLACE)
        && near(got.speed, wanted.speed, SPEED);
    // A paused place is a whole frame (rules 9 and 63).
    let whole = wanted.state != State::Paused || wanted.hand || got.position == wanted.position;
    (!empty && !(same && whole)).then(|| format!("the status is\n  {got:?}\nand should be\n  {wanted:?}"))
}

/// The first thing that `make` does in another way than the reference deck. `block` is how the card asks for sound.
pub fn difference(plan: &Plan, make: &dyn Fn(u32) -> Box<dyn Deck>, block: usize) -> (Wanted, Option<String>) {
    let sounds = sounds(plan);
    if let Some(rate) = plan.card {
        return after_another_card(plan, &sounds, make, block, rate);
    }
    let wanted = wanted_with(plan, &sounds, block);
    let (recording, tracks) = record_with(plan, &sounds, make, &Blocks::Same(block));
    let found = first_difference(plan, &wanted, &recording, &tracks);
    (wanted, found)
}

/// Rules 26 and 68. How the hand is heard right after the change is open, so only where the deck is 200 ms later counts.
fn after_another_card(
    plan: &Plan,
    sounds: &[Vec<Frame>],
    make: &dyn Fn(u32) -> Box<dyn Deck>,
    block: usize,
    rate: u32,
) -> (Wanted, Option<String>) {
    let play = |deck: &mut dyn Deck| {
        let (script, mut feeds, _) = script(plan, sounds);
        deck.set_wheel(plan.wheel);
        let (mut presses, mut hands) = (script.presses.into_iter().peekable(), script.hands.into_iter().peekable());
        let mut out = vec![[0.0; 2]; block];
        let mut n = 0;
        while n < plan.frames {
            let end = plan.frames.min(n + block as u64);
            feeds.iter_mut().for_each(|feed| feed.before(n));
            while let Some(press) = presses.next_if(|press| press.at < end) {
                assert!(deck.press(press).is_ok(), "a deck refused a press");
            }
            while let Some(hand) = hands.next_if(|hand| hand.at < end) {
                assert!(deck.hand(hand).is_ok(), "a deck refused a report");
            }
            deck.render(&mut out[..(end - n) as usize]);
            n = end;
        }
        presses.for_each(|press| assert!(deck.press(press).is_ok(), "a deck refused a press"));
        hands.for_each(|hand| assert!(deck.hand(hand).is_ok(), "a deck refused a report"));
        deck.set_rate(rate);
        let mut sound = Vec::new();
        for _ in 0..(rate as usize / 5).div_ceil(block) {
            deck.render(&mut out);
            sound.extend_from_slice(&out);
        }
        while deck.take_back().is_some() {}
        (deck.status(), sound)
    };
    let mut right = HandDeck::new(plan.rate);
    let (wanted, _) = play(&mut right);
    if right.is_near_the_end() {
        right.doubt("the end of the track right after another card");
    }
    let (got, sound) = play(&mut *make(plan.rate));
    let exact = |s: &Status| (s.frame, s.state, s.track, s.cue, s.quantize, s.tempo, s.key_lock, s.hand, s.mark);
    let far = (got.position - wanted.position).abs();
    let same =
        exact(&got) == exact(&wanted) && far <= right.slack.max(PLACE) && (got.speed - wanted.speed).abs() <= SPEED;
    let empty = wanted.state == State::Empty && got.state == State::Empty;
    let sane = sound.iter().flatten().all(|side| side.is_finite() && side.abs() < 8.0);
    let slack = right.slack;
    let found = (!sane || !same && !empty).then(|| {
        format!("200 ms after another card, the status is\n  {got:?}\nand should be, to {slack},\n  {wanted:?}")
    });
    (Wanted { sound: Vec::new(), statuses: Vec::new(), hand_is_open: Vec::new(), deck: right }, found)
}

/// Compares the sound of another deck with the reference, one output frame after the other.
#[derive(Default)]
struct Listener {
    /// Which part of the full volume sounded at the last output frame, and since when that is on the deck.
    part: Option<(f64, u64)>,
}

impl Listener {
    fn hears(&mut self, got: Frame, right: Frame, near: &Near) -> Result<(), String> {
        // Nobody hears what is below -400 dB.
        let by = f64::from(near.by.max(1e-20));
        let (got, right) = (got.map(f64::from), right.map(f64::from));
        // Up to 8 falls can sound at once, and the notes stay below full volume.
        if !got.iter().all(|side| side.is_finite() && side.abs() < 8.0) {
            return Err("isn't a sound".into());
        }
        let before = self.part.take().filter(|part| part.1 == near.since);
        let far = |wanted: [f64; 2]| (0..2).any(|side| (got[side] - wanted[side]).abs() > by);
        let strong = near.full[0].hypot(near.full[1]);
        match near.open {
            Open::Nothing => {
                if far(right) {
                    return Err(format!("should be {right:?} to {by}"));
                }
                self.part = Some((near.part, near.since));
            }
            Open::Loud(loud) => {
                if got.iter().any(|side| side.abs() > loud * 1.4 + by) {
                    return Err(format!("is louder than {loud}"));
                }
            }
            Open::Between(low, high) => {
                if (0..2).any(|side| got[side] < low[side] - by || got[side] > high[side] + by) {
                    return Err(format!("should be between {low:?} and {high:?}"));
                }
            }
            Open::Part => {
                let rest = [0, 1].map(|side| right[side] - near.part * near.full[side]);
                let along = (0..2).map(|side| (got[side] - rest[side]) * near.full[side]).sum::<f64>();
                let part = if strong > 0.0 { (along / (strong * strong)).clamp(0.0, 1.0) } else { 0.0 };
                if far([0, 1].map(|side| rest[side] + part * near.full[side])) {
                    return Err(format!("should be {rest:?} and a part of {:?}", near.full));
                }
                if strong > 0.1 {
                    // How well the part is known hangs on how loud it is.
                    let step = near.step + 3.0 * by / strong;
                    if let Some((before, _)) = before
                        && (part - before).abs() > step
                    {
                        return Err(format!("jumps from {before:.4} to {part:.4} of the full volume, {:?}", near.full));
                    }
                    self.part = Some((part, near.since));
                }
            }
        }
        Ok(())
    }
}

fn first_difference(plan: &Plan, wanted: &Wanted, got: &Recording, tracks: &[Arc<Track>]) -> Option<String> {
    let mut found: Option<(u64, String)> = None;
    let mut listener = Listener::default();
    for (n, (one, (right, near))) in got.sound.iter().zip(&wanted.sound).enumerate() {
        if let Err(why) = listener.hears(*one, *right, near) {
            found = Some((n as u64, format!("output frame {n} is {one:?}, and {why}")));
            break;
        }
    }
    for block in &got.blocks {
        let end = block.status.frame;
        if found.as_ref().is_some_and(|found| found.0 < end) {
            break;
        }
        let right = &wanted.statuses[end as usize];
        let hand = if wanted.hand_is_open[end as usize] { right.hand } else { block.status.hand };
        if let Some(what) = status_differs(&Status { hand, ..block.status }, right) {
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
    // Rules 23 and 23a: every track but the last one and all old beats come back once. An old track is only free once it no
    // longer sounds, 10 ms after the next one came.
    let (mut on_deck, mut old, mut free, mut least) = (None, Vec::new(), 0, 0);
    for press in plan.presses.iter().filter(|press| press.at < plan.frames) {
        // Whether it is old beats, the track, or none, and the track of the plan that has these beats.
        let (gone, after) = match press.what {
            What::Load(i) => {
                (on_deck.replace((i, i)).map(|(track, list)| (false, (Some(track), list))), plan.rate / 50)
            }
            What::Beats(new) => match &mut on_deck {
                Some((track, list)) => (Some((true, (Some(*track), std::mem::replace(list, new)))), 0),
                None => (Some((true, (None, new))), 0),
            },
            _ => (None, 0),
        };
        if let Some(gone) = gone {
            free = free.max(press.at + u64::from(after));
            least += usize::from(free < plan.frames);
            old.push(gone);
        }
    }
    let lists: Vec<Beats> = plan.tracks.iter().map(|track| Beats::new(track.beats.iter().copied())).collect();
    let same = |got: &Loaded, (track, list): &(Option<usize>, usize)| {
        track.map_or(got.track.is_empty(), |i| got.track.same(&tracks[i]))
            && got.beats.places() == lists[*list].places()
    };
    let back = (least..=old.len()).contains(&got.returned.len()) && out_of_order(&got.returned, &old, same).is_none();
    (!back).then(|| format!("{} came back, and {} should have, in order", got.returned.len(), old.len()))
}

/// The number of the first one that came back out of order. `wanted` is in the order in which they left the deck, with
/// `true` for old beats. Tracks come back in that order, and so do beats. Beats needn't wait for an older track that still
/// falls, but a track waits for the beats that left before it.
pub fn out_of_order<T>(got: &[Loaded], wanted: &[(bool, T)], same: impl Fn(&Loaded, &T) -> bool) -> Option<usize> {
    let of = |beats: bool| wanted.iter().enumerate().filter(|(_, one)| one.0 == beats).collect::<Vec<_>>();
    let (beats, tracks) = (of(true), of(false));
    // How many of the ones so far were beats. When a track is loaded twice, one that came back can be either.
    let mut ways = vec![0];
    got.iter().enumerate().position(|(i, got)| {
        let mut next = Vec::new();
        for way in &ways {
            let (list, track) = (beats.get(*way), tracks.get(i - way));
            if track.is_some_and(|track| same(got, &track.1.1) && list.is_none_or(|list| track.0 < list.0)) {
                next.push(*way);
            }
            if list.is_some_and(|list| same(got, &list.1.1)) {
                next.push(way + 1);
            }
        }
        next.dedup();
        ways = next;
        ways.is_empty()
    })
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
