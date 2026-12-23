//! Makes the reports of a disc that goes on turning after a push (rule 70a of `engine/SPEC.md`).
//!
//! The deck gets reports of the same touch, as from a real wheel, and never knows the difference. They are made in the
//! sound card's callback, so a late window doesn't change them. The block is cut at the frames where something happens to
//! the disc. The sound of the deck doesn't depend on the size of blocks, and like this, neither does the disc.

use crate::average::Average;
use crate::disc::{Disc, Weight};
use deck_core::{Deck, Frame, HAND_ROOM, Hand, Press, ROOM, State, Status, Wheel, frames_in};
use std::collections::VecDeque;

/// The time between two reports of the disc, in milliseconds. A deck draws straight lines between them.
const REPORT_MS: f64 = 4.0;

/// The room for presses that wait in the deck. Without room, the disc sees that press a few milliseconds late.
const PRESS_ROOM: usize = 2 * ROOM;

/// What the window says about the hand.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Kind {
    /// Where the hand is, or its release.
    Hand,
    /// A release that turns the disc, if it is fast enough.
    Push(Push),
    /// Nobody watches the disc any more: it lets go.
    Stop,
}

/// How the hand moved when it let go.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Push {
    pub speed: f64,
    /// Seconds between the last report of the hand and its release.
    pub since: f64,
    pub weight: Weight,
    /// `None` without a track.
    pub size: Option<Size>,
}

/// What the disc must know about the track.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Size {
    pub rate: u32,
    /// In track frames. `None` while the file was still being decoded at the push.
    pub len: Option<u64>,
}

/// Whether a press ends the turning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ends {
    No,
    /// It doesn't, but it changes what the next press at the same frame finds.
    Play,
    /// The hand lets go one frame before.
    Yes,
    /// The same, but on a paused deck the hand lets go at the same frame, after the press. Then the cue point comes
    /// where the disc was heard, as under a hand (rule 66).
    Cue,
    /// The release of Cue counts only if the track plays because Cue is held.
    IfPreviewing,
}

impl Ends {
    pub(crate) fn of(press: &Press) -> Ends {
        match press {
            Press::Load(_) => Ends::Yes,
            Press::CueDown => Ends::Cue,
            Press::Play => Ends::Play,
            Press::CueUp => Ends::IfPreviewing,
            _ => Ends::No,
        }
    }

    fn can_end(self) -> bool {
        !matches!(self, Ends::No | Ends::Play)
    }
}

/// A release that was a push.
#[derive(Debug, Clone, Copy)]
struct Turn {
    release: Hand,
    push: Push,
    /// `None` until the frame of the release.
    disc: Option<Turning>,
}

/// The disc turns.
#[derive(Debug, Clone, Copy)]
struct Turning {
    disc: Disc,
    /// The output frame at which `disc` begins, and the total way of the touch there.
    from: f64,
    gone: f64,
    /// The first frame of the turning, and the track of that moment.
    began: u64,
    track: u64,
    next_report: u64,
    /// It stands at an edge of the track, until this frame.
    stands: Option<u64>,
}

impl Turning {
    fn seconds(&self, frame: u64, rate: u32) -> f64 {
        (frame as f64 - self.from) / f64::from(rate)
    }

    fn gone_at(&self, frame: u64, rate: u32) -> f64 {
        if self.stands.is_some() { self.gone } else { self.gone + self.disc.way_after(self.seconds(frame, rate)) }
    }

    /// The frame of the release. The deck takes the last `gap` before a release as one straight line, so the disc keeps
    /// the speed of the deck for that long. Then the hand has exactly this speed when it lets go.
    fn ends_at(&self, rate: u32, gap_ms: f64) -> u64 {
        if let Some(frame) = self.stands {
            return frame;
        }
        (self.from + (self.disc.time() + gap_ms / 1000.0) * f64::from(rate)).ceil() as u64
    }
}

/// The disc, and what must wait for it.
#[derive(Debug)]
pub(crate) struct DiscDriver {
    rate: u32,
    gap_ms: f64,
    turn: Option<Turn>,
    /// What the hand did after the push. The deck gets it when its frame comes, because reports of the disc come before it.
    waiting: VecDeque<(Hand, Kind)>,
    /// The frames of presses that the deck has.
    presses: VecDeque<(u64, Ends)>,
    /// What the hand does after a press that ends the turning stays after it, also when both are late.
    hands_from: u64,
    wheel: Wheel,
    average: Average,
    /// A position of the deck, in track frames, and how far it had followed this touch there.
    seen: Option<(f64, f64)>,
    seen_track: u64,
}

impl DiscDriver {
    /// All memory is reserved here.
    pub(crate) fn new(rate: u32) -> DiscDriver {
        DiscDriver {
            rate,
            gap_ms: Wheel::default().gap,
            turn: None,
            waiting: VecDeque::with_capacity(HAND_ROOM),
            presses: VecDeque::with_capacity(PRESS_ROOM),
            hands_from: 0,
            wheel: Wheel::default(),
            average: Average::new(rate, Wheel::default()),
            seen: None,
            seen_track: 0,
        }
    }

    pub(crate) fn set_wheel(&mut self, wheel: Wheel) {
        // The same limits as in the deck.
        let clean = |ms: f64, usual: f64, least: f64| if ms.is_nan() { usual } else { ms.clamp(least, 50.0) };
        let usual = Wheel::default();
        self.gap_ms = clean(wheel.gap, usual.gap, 0.5);
        self.wheel = Wheel { gap: self.gap_ms, smooth: clean(wheel.smooth, usual.smooth, 0.0) };
        self.average.set(self.rate, self.wheel);
    }

    /// A disc turns, or will. Then the hand must go through [`DiscDriver::wait`].
    pub(crate) fn is_busy(&self) -> bool {
        self.turn.is_some() || !self.waiting.is_empty()
    }

    /// Keeps what the hand did until its frame. `false` without room.
    pub(crate) fn wait(&mut self, hand: Hand, kind: Kind) -> bool {
        let room = self.waiting.len() < HAND_ROOM;
        if room {
            self.waiting.push_back((Hand { at: hand.at.max(self.hands_from), ..hand }, kind));
        }
        room
    }

    /// When a press can take effect. One that ends the turning needs a frame for the release before it, also when it is
    /// late.
    pub(crate) fn press_at(&self, ends: Ends, at: u64, now: u64) -> u64 {
        if self.is_busy() && ends.can_end() { at.max(now.saturating_add(1)) } else { at }
    }

    /// The deck took a press, and does it at `at`.
    pub(crate) fn pressed(&mut self, ends: Ends, at: u64, now: u64) {
        // A press never takes effect before an earlier one (rule 3).
        let at = at.max(now).max(self.presses.back().map_or(0, |&(last, _)| last));
        if ends.can_end() && self.is_busy() {
            self.hands_from = at;
        }
        if self.presses.len() < PRESS_ROOM {
            self.presses.push_back((at, ends));
        }
    }

    /// Makes the next frames of the deck, with the reports of the disc in between.
    pub(crate) fn render<D: Deck>(&mut self, deck: &mut D, out: &mut [Frame]) {
        self.look(&deck.status());
        let mut rest = out;
        // Each round makes at least one frame.
        while self.is_busy() && !rest.is_empty() {
            let now = deck.status().frame;
            self.serve(deck, now);
            let len = self.next_cut(now).map_or(rest.len(), |cut| {
                usize::try_from(cut.saturating_sub(now)).map_or(rest.len(), |len| len.clamp(1, rest.len()))
            });
            let (part, after) = std::mem::take(&mut rest).split_at_mut(len);
            deck.render(part);
            rest = after;
        }
        if !rest.is_empty() {
            deck.render(rest);
        }
        self.forget_presses_before(deck.status().frame);
    }

    /// Another sound card: the disc lets go, and all that waits goes to the deck, which does it at once.
    pub(crate) fn set_rate<D: Deck>(&mut self, deck: &mut D, rate: u32) {
        let now = deck.status().frame;
        if let Some(turn) = self.turn.take() {
            self.waiting.push_front((self.release_of(&turn, now), Kind::Hand));
        }
        self.waiting.retain(|(_, kind)| !matches!(kind, Kind::Stop));
        for (_, kind) in &mut self.waiting {
            *kind = Kind::Hand;
        }
        while let Some(&(hand, _)) = self.waiting.front()
            && self.hand(deck, hand)
        {
            self.waiting.pop_front();
        }
        self.presses.clear();
        self.rate = rate;
        self.average.set(rate, self.wheel);
    }

    /// Gives a report to the deck. `false` if it has no room.
    pub(crate) fn hand<D: Deck>(&mut self, deck: &mut D, hand: Hand) -> bool {
        let taken = deck.hand(hand).is_ok();
        if taken && self.average.add(hand, deck.status().frame) {
            self.seen = None;
        }
        taken
    }

    /// Remembers where the deck is under the hand. From that, [`DiscDriver::edge`] knows where the hand is.
    fn look(&mut self, status: &Status) {
        if status.track != self.seen_track {
            self.seen_track = status.track;
            self.seen = None;
        }
        // Outside the track, the deck says the edge, which is a whole frame. A hand that has moved is almost never on one,
        // so then what was seen before still counts.
        if status.hand
            && (self.seen.is_none() || status.position.fract() != 0.0)
            && let Some(gone) = self.average.at(status.frame)
        {
            self.seen = Some((status.position, gone));
        }
    }

    /// When the disc gets to the start or to the end of the track, in output frames, and its total way there. `None` if
    /// it doesn't, as far as one can know now.
    fn edge(&self, on: &Turning, push: &Push, now: u64) -> Option<(f64, f64)> {
        if on.stands.is_some() {
            return None;
        }
        let (position, followed) = self.seen?;
        let size = push.size?;
        let touched = position / f64::from(size.rate) - followed;
        let time = on.seconds(now, self.rate);
        let gone = on.gone_at(now, self.rate);
        let speed = on.disc.speed_after(time);
        let disc = on.disc.turn_to(time, on.disc.to());
        // A hand can have pulled the track over an edge. Then the push is over at once, unless it brings the track back.
        let start = -touched;
        let to_start = if gone > start { disc.time_to(start - gone) } else { (speed < 0.0).then_some(0.0) };
        // A tenth of a frame further: just before the end, a paused deck would stand on the last frame and not at the end.
        let end = size.len.map(|len| (len as f64 + 0.1) / f64::from(size.rate) - touched);
        let to_end = end.and_then(|end| {
            let time = if gone < end { disc.time_to(end - gone) } else { (speed > 0.0).then_some(0.0) };
            time.map(|time| (time, end))
        });
        let (time, edge) =
            to_start.map(|time| (time, start)).into_iter().chain(to_end).min_by(|a, b| a.0.total_cmp(&b.0))?;
        Some((now as f64 + time * f64::from(self.rate), edge))
    }

    /// Does everything that is due before the deck makes the frame `now`.
    fn serve<D: Deck>(&mut self, deck: &mut D, now: u64) {
        self.forget_presses_before(now);
        let status = deck.status();
        // Each round takes something out of `waiting`, or ends a turn that came from there.
        for _ in 0..=2 * HAND_ROOM {
            let done = match self.turn {
                Some(turn) => self.serve_turn(deck, turn, &status, now),
                None => self.serve_waiting(deck),
            };
            if done {
                break;
            }
        }
    }

    /// Without a disc, the next thing that waits. Gives back whether that was all.
    fn serve_waiting<D: Deck>(&mut self, deck: &mut D) -> bool {
        let Some(&(hand, kind)) = self.waiting.front() else {
            return true;
        };
        match kind {
            Kind::Hand => {
                if !self.hand(deck, hand) {
                    return true;
                }
            }
            Kind::Push(push) => self.turn = Some(Turn { release: hand, push, disc: None }),
            Kind::Stop => {}
        }
        self.waiting.pop_front();
        false
    }

    /// The disc at the frame `now`. Gives back whether that was all for this frame.
    fn serve_turn<D: Deck>(&mut self, deck: &mut D, mut turn: Turn, status: &Status, now: u64) -> bool {
        if turn.release.at > now {
            return true;
        }
        let to = speed_without_hand(status);
        let mut on = match turn.disc {
            Some(on) => on,
            None => {
                let Some(on) = self.begin(&turn, status, to, now) else {
                    return !self.let_go(deck, turn.release);
                };
                on
            }
        };

        // At an edge of the track the push is over. The disc stands there for one `gap`, because a hand that lets go while
        // it moves would take the track further.
        self.look(status);
        if let Some((_, gone)) = self.edge(&on, &turn.push, now).filter(|&(at, _)| at <= now as f64) {
            let stands = Some(now + frames_in(self.gap_ms, self.rate).max(1));
            on = Turning { gone, stands, next_report: now, ..on };
        }

        // A new touch catches the disc where it is.
        let next = self.waiting.front().filter(|(hand, _)| hand.at <= now).map(|&(_, kind)| kind);
        let here = Hand { at: now, gone: on.gone_at(now, self.rate), on: true, ..turn.release };
        if matches!(next, Some(Kind::Hand | Kind::Push(_))) {
            let caught = self.hand(deck, here);
            if caught {
                self.turn = None;
            }
            return !caught;
        }

        // The deck has forgotten this touch, for example because it has no track.
        let forgotten = now > on.began && (!status.hand || status.track != on.track);
        if forgotten
            || matches!(next, Some(Kind::Stop))
            || self.a_press_ends_it(status, now, now > on.began)
            || now >= on.ends_at(self.rate, self.gap_ms)
        {
            return !self.let_go(deck, Hand { on: false, ..here });
        }

        if to != on.disc.to() && on.stands.is_none() {
            let disc = on.disc.turn_to(on.seconds(now, self.rate), to);
            on = Turning { disc, from: now as f64, gone: here.gone, next_report: now, ..on };
        }
        if on.next_report <= now && self.hand(deck, here) {
            on.next_report = now + frames_in(REPORT_MS.min(self.gap_ms), self.rate).max(1);
        }
        turn.disc = Some(on);
        self.turn = Some(turn);
        true
    }

    /// The disc at the frame of the release, or at the first one after a late release. `None` if the push was too slow.
    ///
    /// The finger left between its last report and the release. So the disc turns since that report, and the deck draws a
    /// straight line from there. If it began at the release, the track would stand still for up to 17 ms.
    fn begin(&self, turn: &Turn, status: &Status, to: f64, now: u64) -> Option<Turning> {
        let disc = Disc::push(turn.push.weight, turn.push.speed, to)?;
        let since = turn.push.since.clamp(0.0, self.gap_ms / 1000.0);
        let from = now as f64 - since * f64::from(self.rate);
        Some(Turning {
            disc,
            from,
            gone: turn.release.gone,
            began: now,
            track: status.track,
            next_report: now,
            stands: None,
        })
    }

    /// The hand lets go. `false` if the deck has no room: then the disc tries again later.
    fn let_go<D: Deck>(&mut self, deck: &mut D, release: Hand) -> bool {
        let taken = self.hand(deck, release);
        if taken {
            self.turn = None;
        }
        taken
    }

    fn release_of(&self, turn: &Turn, now: u64) -> Hand {
        turn.disc.map_or(turn.release, |on| Hand {
            at: now,
            gone: on.gone_at(now, self.rate),
            on: false,
            ..turn.release
        })
    }

    /// The release goes out one frame before the press, or right after a Cue on a paused deck. `began` is whether the disc
    /// turned before the presses of this frame.
    fn a_press_ends_it(&self, status: &Status, now: u64, began: bool) -> bool {
        self.ends_with(status.state, now + 1, |ends, state| match ends {
            Ends::No | Ends::Play => false,
            Ends::Yes => true,
            Ends::Cue => state != State::Paused,
            Ends::IfPreviewing => state == State::Previewing,
        }) || (began && self.ends_with(status.state, now, |ends, state| ends == Ends::Cue && state == State::Paused))
    }

    /// Whether `ends` is true for a press at the frame `at`. It gets the state that this press finds: a Play that the deck
    /// hasn't done yet can come before it, for example when both are late.
    fn ends_with(&self, mut state: State, at: u64, ends: impl Fn(Ends, State) -> bool) -> bool {
        self.presses.iter().take_while(|press| press.0 <= at).any(|&(frame, press)| {
            let found = state;
            if press == Ends::Play {
                state = match state {
                    State::Playing => State::Paused,
                    State::Paused | State::Previewing => State::Playing,
                    State::Empty => State::Empty,
                };
            }
            frame == at && ends(press, found)
        })
    }

    /// The next frame after `now` at which something happens to the disc.
    fn next_cut(&self, now: u64) -> Option<u64> {
        let turn = self.turn?;
        let own = match turn.disc {
            None => turn.release.at,
            Some(on) => {
                let edge = self.edge(&on, &turn.push, now).map_or(u64::MAX, |(at, _)| at.ceil() as u64);
                on.next_report.min(on.ends_at(self.rate, self.gap_ms)).min(edge)
            }
        };
        let hand = self.waiting.front().map(|(hand, _)| hand.at);
        // One frame before a press, at it, and right after it, when the deck shows what it did.
        let presses = self.presses.iter().flat_map(|&(at, _)| [at.saturating_sub(1), at, at.saturating_add(1)]);
        presses.chain([own]).chain(hand).filter(|&frame| frame > now).min()
    }

    fn forget_presses_before(&mut self, now: u64) {
        while self.presses.pop_front_if(|&mut (at, _)| at < now).is_some() {}
    }
}

/// The speed that the deck would have without a hand.
fn speed_without_hand(status: &Status) -> f64 {
    match status.state {
        State::Playing | State::Previewing => 1.0 + status.tempo,
        State::Paused | State::Empty => 0.0,
    }
}
