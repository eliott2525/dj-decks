//! The track goes on in secret while slip is on: when the ghost begins and ends, and how it moves (rules 87 to 89, 92 and 93
//! of `engine/SPEC.md`). Where it is in a loop is calculated in `ghost.rs`, and the way back is in `slip_return.rs`.

use crate::engine::{Engine, Playback, TrackSnap};
use crate::ghost::Ghost;
use crate::laps::Laps;
use crate::path::Path;
use crate::place::{NO_LOOP, Playhead};
use crate::scratch::{HandMode, Moved, OwnSpeed};
use crate::{Loop, State};

/// How the ghost moves while the deck does something else: a hand is on, or the deck is paused.
#[derive(Debug, Clone, Copy)]
#[allow(clippy::large_enum_variant)] // There is one of them, and playing asks for no memory.
pub(crate) enum Away {
    /// On the line of a deck that plays on.
    Runs(Playhead),
    /// In the glide after a release that was going on when the action began (rule 88). It moves with `Slip::path` and
    /// `Slip::own`.
    Glides(HandMode),
}

/// What the deck knows about slip.
#[derive(Debug)]
pub(crate) struct Slip {
    pub on: bool,
    /// There is one from the first action on, until none is left (rule 88).
    pub ghost: Option<Ghost>,
    /// `None` while the ghost is on the line of the deck itself. Then the deck plays in a loop that was turned on in slip.
    pub away: Option<Away>,
    /// The output frame of the first action.
    pub since: u64,
    /// The path of the hand whose glide the ghost is in, and what still comes back of the deck's own speed (rule 59).
    pub path: Path,
    pub own: OwnSpeed,
    /// The glide as it was before the reports of this frame, and the number of its touch.
    kept: Option<(HandMode, u64)>,
    /// Until this output frame, the sound of a hand that has left still falls.
    pub left_until: u64,
}

impl Slip {
    pub fn new(rate: u32, touch_frames: u64) -> Slip {
        Slip {
            on: false,
            ghost: None,
            away: None,
            since: 0,
            path: Path::new(rate),
            own: OwnSpeed::new(touch_frames),
            kept: None,
            left_until: 0,
        }
    }

    /// The ghost is gone, and nothing moves (rule 93).
    pub fn forget_ghost(&mut self) {
        (self.ghost, self.away, self.kept) = (None, None, None);
    }

    /// The ghost lasts until no action is left (rule 88).
    pub fn drop_ghost_if_over(&mut self) {
        if self.ghost.is_some_and(|ghost| ghost.is_over(self.away.is_some())) {
            self.forget_ghost();
        }
    }
}

impl Engine {
    /// Where the deck is in its loop, for a ghost that is in the same place.
    pub(crate) fn deck_laps(&self) -> Laps {
        if let Some(hm) = &self.hand_mode {
            return hm.head.laps;
        }
        match &self.playback {
            Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } => {
                let mut laps = head.laps_of_position();
                // A lap can begin at this very frame, before the deck has gone on to it (rule 30).
                if let (Some(lp), Some(loaded)) = (self.loop_on().filter(|_| head.loop_id != 0), &self.track) {
                    laps.turn(self.straight_on(head, self.frame, loaded.track.rate()), &lp);
                }
                laps
            }
            Playback::None | Playback::StartWaiting { .. } => Laps::default(),
        }
    }

    /// One of the three actions of rule 87 begins. The first one makes the ghost, if the deck plays and no other hand is on.
    pub(crate) fn begin_action(&mut self) {
        let under_hand = self.hand_mode.as_ref().is_some_and(|hm| hm.touch_on);
        if self.slip.on && self.slip.ghost.is_none() && self.state == State::Playing && !under_hand {
            self.slip.ghost = Some(Ghost::begin(self.deck_laps()));
            self.slip.since = self.frame;
        }
    }

    /// Reports of a hand take effect at this frame. During a glide, the ghost goes on as if they hadn't come (rule 88), so this
    /// keeps the glide.
    pub(crate) fn keep_glide(&mut self) {
        if let Some(hm) = self.hand_mode.filter(|hm| !hm.touch_on)
            && self.slip.on
            && self.slip.away.is_none()
            && self.state == State::Playing
        {
            self.slip.path.move_like(&self.path);
            self.slip.own.copy(&self.own);
            self.slip.kept = Some((hm, self.path.touch()));
        }
    }

    /// Whether a hand came and went at this very frame, during a glide.
    pub(crate) fn was_tapped(&self) -> bool {
        self.slip.kept.as_ref().is_some_and(|(_, touch)| *touch != self.path.touch())
    }

    /// A hand touches, or the deck pauses. The ghost was on the line of the deck, and goes on alone from here (rule 88).
    pub(crate) fn leave_ghost(&mut self) {
        let kept = self.slip.kept.take().filter(|(_, touch)| *touch != self.path.touch());
        let Some(mut ghost) = self.slip.ghost.filter(|_| self.slip.away.is_none()) else {
            return;
        };
        let alone = |head: Playhead| Playhead {
            blend: None,
            before: None,
            pending_exit: None,
            enters: None,
            resized: false,
            ..head
        };
        let away = match (self.hand_mode, self.playback) {
            (Some(hm), _) => {
                let glide = match kept {
                    Some((glide, _)) => glide,
                    None => {
                        self.slip.path.move_like(&self.path);
                        self.slip.own.copy(&self.own);
                        hm
                    }
                };
                Away::Glides(HandMode { head: alone(glide.head), fade_out: None, ..glide })
            }
            (None, Playback::Sounding { head, .. } | Playback::UnderrunSilent { head }) => Away::Runs(alone(head)),
            (None, Playback::StartWaiting { start_pos }) => Away::Runs(self.start_of_ghost(start_pos)),
            (None, Playback::None) => Away::Runs(self.start_of_ghost(self.position)),
        };
        // In a glide there are no laps, so the place in the loop is right already.
        if matches!(away, Away::Runs(_)) {
            ghost.is_with(self.deck_laps());
        }
        (self.slip.ghost, self.slip.away) = (Some(ghost), Some(away));
    }

    /// A ghost that starts at this frame, at the straight place `straight`. Its laps are in `Ghost`.
    pub(crate) fn start_of_ghost(&self, straight: f64) -> Playhead {
        Playhead::new(self.frame, self.start_frames, straight, self.wanted_speed(), 0, NO_LOOP)
    }

    /// The straight place of the ghost at the next output frame.
    pub(crate) fn ghost_straight(&self) -> f64 {
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return 0.0;
        };
        match &self.slip.away {
            Some(Away::Runs(head)) => self.straight_on(head, self.frame, file_rate),
            Some(Away::Glides(hm)) => {
                let moved = Moved::by(self.slip.path.peek(), &self.slip.own, self.frame);
                hm.place_minus(0, self.frame, moved, file_rate, self.rate)
            }
            None => match (&self.hand_mode, &self.playback) {
                (Some(hm), _) => hm.place_minus(0, self.frame, self.moved(self.path.peek()), file_rate, self.rate),
                (None, Playback::Sounding { head, .. } | Playback::UnderrunSilent { head }) => {
                    self.straight_on(head, self.frame, file_rate)
                }
                (None, Playback::StartWaiting { start_pos }) => *start_pos,
                (None, Playback::None) => self.position,
            },
        }
    }

    /// The straight place on the line of `head` at the output frame `n`. During the 2 ms of a start it stands still.
    pub(crate) fn straight_on(&self, head: &Playhead, n: u64, file_rate: u32) -> f64 {
        head.line.pos_minus(0, n.max(head.free_at), self.start_frames, file_rate, self.rate)
    }

    /// Where the ghost is, for `Status::ghost`.
    pub(crate) fn ghost_place(&self) -> Option<f64> {
        let place = self.slip.ghost?.place(self.ghost_straight(), self.loop_on().as_ref());
        Some(place.clamp(0.0, self.known_len.unwrap_or(crate::MAX_FRAMES) as f64))
    }

    /// Keeps where the ghost is at the output frame `frame`, while it is on the line of the deck. A return is seen from there by
    /// later presses (rule 73).
    #[inline]
    pub(crate) fn record_shared_ghost(&mut self, frame: u64, straight: f64) {
        if let Some(ghost) = self.slip.ghost
            && self.slip.away.is_none()
        {
            let place = ghost.place(straight, self.loop_on().as_ref());
            self.history.set_ghost(frame, place);
        }
    }

    /// The same for the next `frames` output frames of a deck that plays on `head`.
    pub(crate) fn record_ghost_on(&mut self, head: &Playhead, file_rate: u32, frames: usize) {
        if self.slip.ghost.is_none() || self.slip.away.is_some() {
            return;
        }
        for i in 0..frames {
            let n = self.frame.saturating_add(i as u64);
            self.record_shared_ghost(n, self.straight_on(head, n, file_rate));
        }
    }

    /// `frames` output frames go by, and the ghost runs on alone (rule 88).
    pub(crate) fn run_ghost(&mut self, frames: usize) {
        let end = self.frame.saturating_add(frames as u64);
        let (Some(file_rate), Some(mut ghost)) =
            (self.track.as_ref().map(|loaded| loaded.track.rate()), self.slip.ghost)
        else {
            self.pass(frames);
            return;
        };
        // A glide can turn into a line, and never back.
        if let Some(Away::Glides(hm)) = self.slip.away {
            self.slip.away = Some(self.glide_ghost(hm, &ghost, end, file_rate));
        }
        if let Some(Away::Runs(mut head)) = self.slip.away {
            self.run_ghost_on_line(&mut head, &mut ghost, end, file_rate);
            self.slip.away = Some(Away::Runs(head));
        }
        self.slip.ghost = Some(ghost);
        self.pass(usize::try_from(end.saturating_sub(self.frame)).unwrap_or(0));
    }

    fn run_ghost_on_line(&mut self, head: &mut Playhead, ghost: &mut Ghost, end: u64, file_rate: u32) {
        let on = self.loop_on();
        let left = usize::try_from(end.saturating_sub(self.frame)).unwrap_or(usize::MAX);
        // Each turn takes at least one frame.
        for _ in 0..left {
            let left = usize::try_from(end.saturating_sub(self.frame)).unwrap_or(usize::MAX);
            if left == 0 {
                break;
            }
            head.apply_pending_start_tempo(self.frame, self.tempo_frames, file_rate, self.rate);
            let run = self.follow_edge(head, file_rate, left).min(head.frames_until_free(self.frame)).max(1);
            for i in 0..run {
                let n = self.frame.saturating_add(i as u64);
                let straight = self.straight_on(head, n, file_rate);
                ghost.turn(straight, on.as_ref());
                self.history.set_ghost(n, ghost.place(straight, on.as_ref()));
            }
            self.pass(run);
        }
        head.apply_pending_start_tempo(self.frame, self.tempo_frames, file_rate, self.rate);
        ghost.turn(self.straight_on(head, self.frame, file_rate), on.as_ref());
    }

    /// A glide has no laps, as under the hand of a deck. It ends where that of a deck would end.
    fn glide_ghost(&mut self, mut hm: HandMode, ghost: &Ghost, end: u64, file_rate: u32) -> Away {
        let on = self.loop_on();
        let speed = Some(self.wanted_speed());
        loop {
            hm.settle(&mut self.slip.own, self.frame, speed, self.tempo_frames, file_rate, self.rate);
            let moved = Moved::by(self.slip.path.peek(), &self.slip.own, self.frame);
            if hm.rests(&self.slip.path, &self.slip.own) {
                let place = hm.raw_place_exact(self.frame, moved, file_rate, self.rate);
                return Away::Runs(hm.free_head(self.frame, place, self.start_frames));
            }
            if self.frame >= end {
                return Away::Glides(hm);
            }
            let straight = hm.place_minus(0, self.frame, moved, file_rate, self.rate);
            self.history.set_ghost(self.frame, ghost.place(straight, on.as_ref()));
            self.slip.path.next_alone();
            self.pass(1);
        }
    }

    /// The ghost takes a move of the tempo or of the bend at once, as in rule 41 (rule 88).
    pub(crate) fn ghost_takes_speed(&mut self, speed: f64) {
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return;
        };
        match &mut self.slip.away {
            Some(Away::Runs(head)) if self.frame < head.free_at => {
                head.pending_start_tempo = Some((speed, self.frame));
            }
            Some(Away::Runs(head)) => head.line.move_to(self.frame, speed, self.tempo_frames, file_rate, self.rate),
            // In a release it waits for the end of that, as in a deck (rule 65).
            Some(Away::Glides(hm)) if self.slip.own.is_empty() => {
                hm.head.line.move_to(self.frame, speed, self.tempo_frames, file_rate, self.rate);
            }
            Some(Away::Glides(_)) | None => {}
        }
    }

    /// The loop `lp` is turned on in slip (rule 89).
    pub(crate) fn ghost_takes_loop(&mut self, lp: Loop) {
        let straight = self.ghost_straight();
        if let Some(ghost) = &mut self.slip.ghost {
            ghost.loop_on(straight, &lp);
        }
    }

    /// The loop that was `old` has another size by now, or it is off (rules 37 and 89). The deck has followed already.
    pub(crate) fn ghost_follows_loop(&mut self, old: Loop) {
        let Some(mut ghost) = self.slip.ghost else {
            return;
        };
        match self.loop_on() {
            Some(new) => {
                // In a glide there are no laps (rule 69), so the deck isn't in the right one yet.
                let laps = self.slip.away.is_none() && self.hand_mode.is_none();
                let deck = laps.then(|| self.deck_laps());
                ghost.resize(self.ghost_straight(), &old, &new, deck);
            }
            None => ghost.loop_off(&old),
        }
        self.slip.ghost = Some(ghost);
        self.slip.drop_ghost_if_over();
    }

    /// A beat jump by `count` beats, which moves the deck and its loop by `distance` frames (rule 89). Gives how far the ghost
    /// goes, if there is one.
    pub(crate) fn ghost_jumps(&mut self, count: f64, distance: i64, snap: TrackSnap) -> Option<i64> {
        let mut ghost = self.slip.ghost?;
        let way = ghost.jump(&self.grid(snap)?, self.ghost_straight(), count, self.loop_on().as_ref(), distance);
        self.slip.ghost = Some(ghost);
        Some(way)
    }

    /// The line of the deck begins `by` frames further than it was, and the deck is in lap 0 on it. The ghost, which is on the
    /// same line, stays where it is.
    pub(crate) fn line_of_ghost_moved(&mut self, by: i64) {
        if let Some(ghost) = &mut self.slip.ghost
            && self.slip.away.is_none()
        {
            ghost.line_moved(by);
            ghost.is_with(Laps::default());
        }
    }

    /// Another sound card (rule 93). `straight` is where the ghost was. It waits as long as the deck does in its new start.
    pub(crate) fn set_rate_of_ghost(&mut self, straight: f64) {
        self.slip.path = Path::new(self.rate);
        self.slip.own = OwnSpeed::new(self.touch_frames);
        (self.slip.kept, self.slip.left_until, self.slip.since) = (None, 0, self.frame);
        if self.slip.away.is_some() {
            self.slip.away = Some(Away::Runs(self.start_of_ghost(straight)));
        }
    }
}
