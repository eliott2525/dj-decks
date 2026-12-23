//! The deck goes back to the ghost of slip, or to its place in the loop (rules 90 to 92 of `engine/SPEC.md`).

use crate::engine::{Engine, Playback, TrackSnap};
use crate::laps::Laps;
use crate::loops::{Fade, blend_frames, short_blend_frames};
use crate::place::{NO_LOOP, Playhead};
use crate::slip::Away;
use crate::voice::{Source, Voice};
use crate::{LOOP_SHORT_MS, Loop, State};

impl Engine {
    /// The blend of a jump that nobody could foresee, in output frames (rule 72).
    pub(crate) fn jump_blend(&self, file_rate: u32) -> usize {
        match self.loop_on() {
            Some(lp) => blend_frames(LOOP_SHORT_MS, lp, file_rate, self.rate),
            None => short_blend_frames(self.rate),
        }
    }

    /// Whether the deck goes back when the hand lets go (rule 90).
    pub(crate) fn hand_returns(&self) -> bool {
        self.slip.ghost.is_some() && self.state == State::Playing
    }

    /// The deck on the line of the ghost, in the lap that it goes back to.
    fn returned_head(&mut self, head: Playhead, file_rate: u32) -> Playhead {
        let now = self.frame;
        let looping = self.loop_on();
        let mut head = Playhead {
            laps: self.slip.ghost.map_or(Laps::default(), |ghost| ghost.back()),
            loop_spec: looping.unwrap_or(NO_LOOP),
            loop_id: 0,
            blend: None,
            pending_exit: None,
            before: None,
            enters: None,
            resized: false,
            voice_since: now,
            ..head
        };
        if let Some(lp) = looping {
            head.start_loop(self.next_loop_id(), lp);
        }
        head.sound = head.behind();
        if now < head.free_at {
            head.point_from_line(now, self.start_frames, file_rate, self.rate);
        } else {
            // The start of a return on a line that moves already. After a hand, the track isn't at its starting point any more, but
            // a press can still mean that one (rules 10 and 73).
            head.move_from(now);
        }
        head
    }

    /// The deck comes to the end of the track, or was there already, and pauses there (rules 12 and 92). `heard` is false when it
    /// was paused before.
    fn return_to_end(&mut self, len: u64, head: Option<Playhead>) {
        self.playback = match head {
            Some(head) => {
                let rise_at = self.frame;
                Playback::Sounding { head, rise_at, underrun_fall: None, underrun_line: None }
            }
            None => Playback::None,
        };
        self.finish_at_end(len, head.is_some(), Some(self.frame));
        self.slip.drop_ghost_if_over();
    }

    /// The hand lets go, and the deck goes back at once (rules 90 and 91).
    pub(crate) fn return_from_hand(&mut self, snap: TrackSnap, file_rate: u32) {
        let now = self.frame;
        // This hand came and went before its sound came in after the last return. The deck comes in instead, in the same blend,
        // so quick hands make one more blend at most (rule 72).
        let unheard = self.hand_comes_in().filter(|fade| fade.start_frame >= now);
        let fade = unheard.unwrap_or(Fade::new(self.hand_is_on_one_place_at(), self.jump_blend(file_rate)));
        let straight = self.ghost_straight();
        let end = snap.len.filter(|_| self.looping.is_none());
        let Some(away) = self.slip.away.take() else {
            return;
        };
        if unheard.is_some() {
            self.path.stop_at(now);
            self.drop_hand_mode_silent();
        } else {
            // At the end of the track there is no new sound to wait for.
            let fade = if end.is_some() { self.fade_to_end(fade, straight, end) } else { fade };
            self.let_old_hand_fall(fade, snap, file_rate);
            self.slip.left_until = fade.end_frame();
        }
        let past_end = |head: &Playhead| end.filter(|len| straight - head.behind() as f64 >= *len as f64);
        match away {
            Away::Runs(head) => {
                let mut head = self.returned_head(head, file_rate);
                if let Some(len) = past_end(&head) {
                    self.return_to_end(len, Some(head));
                    return;
                }
                head.enters = Some(fade);
                // It is at full volume in this blend, so no start rises.
                let rise_at = now.saturating_sub(self.start_frames);
                self.playback = Playback::Sounding { head, rise_at, underrun_fall: None, underrun_line: None };
            }
            Away::Glides(mut hm) => {
                hm.head = self.returned_head(hm.head, file_rate);
                if let Some(len) = past_end(&hm.head) {
                    self.return_to_end(len, Some(hm.head));
                    return;
                }
                self.path.move_like(&self.slip.path);
                self.own.copy(&self.slip.own);
                self.glide_like_ghost(hm, Some(fade), snap, file_rate);
            }
        }
        self.slip.drop_ghost_if_over();
    }

    /// The blend in which the old sound falls when the deck goes back to the end of the track, and else `fade`.
    fn fade_to_end(&self, fade: Fade, straight: f64, end: Option<u64>) -> Fade {
        let place = self.slip.ghost.map_or(0.0, |ghost| straight - ghost.back().behind(0.0) as f64);
        if end.is_some_and(|len| place >= len as f64) { Fade::new(self.frame, fade.len) } else { fade }
    }

    /// Play after a pause in slip: a start at the ghost, or at the place in the loop (rule 90).
    pub(crate) fn play_returns(&mut self, snap: TrackSnap, with_fall: bool) {
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return;
        };
        if self.hand_mode.is_some() {
            if with_fall {
                self.begin_hand_fall(snap);
            } else {
                self.drop_hand_mode_silent();
            }
            self.path.forget();
        }
        (self.state, self.cue_held_at_end, self.ended_while_playing) = (State::Playing, false, None);
        match self.slip.away.take() {
            Some(Away::Runs(head)) => {
                let head = self.returned_head(head, file_rate);
                self.start_on_line(head, snap, file_rate);
            }
            Some(Away::Glides(mut hm)) => {
                hm.head = self.returned_head(hm.head, file_rate);
                self.path.move_like(&self.slip.path);
                self.own.copy(&self.slip.own);
                let heard_at = self.frame.saturating_add(self.start_frames);
                let point = self.starting_point_in_glide(hm, heard_at, file_rate);
                if let Some(len) = snap.len.filter(|len| self.looping.is_none() && point >= *len as f64) {
                    self.path.forget();
                    self.own.clear();
                    self.return_to_end(len, None);
                    return;
                }
                (hm.head.point, hm.head.start_heard_at, hm.head.still_until) = (point, heard_at, heard_at);
                self.glide_like_ghost(hm, None, snap, file_rate);
            }
            None => self.begin_start(self.position, snap),
        }
        self.slip.drop_ghost_if_over();
    }

    /// The deck rises over the 2 ms of a start on a line that moves already. The starting point is its place at the end of that,
    /// with the tempo of now (rule 90).
    pub(crate) fn start_on_line(&mut self, mut head: Playhead, snap: TrackSnap, file_rate: u32) {
        let (now, card_rate) = (self.frame, self.rate);
        let heard_at = now.saturating_add(self.start_frames);
        head.line.push(now, 0.0, file_rate, card_rate);
        (head.laps, head.before) = (head.laps_of_position(), None);
        (head.start_heard_at, head.still_until) = (heard_at, heard_at);
        let straight = self.straight_on(&head, heard_at, file_rate);
        let mut then = head.laps;
        if let Some(lp) = self.loop_on() {
            then.turn(straight, &lp);
        }
        head.point = straight - then.behind(head.loop_spec.length) as f64;
        if let Some(len) = snap.len.filter(|len| self.looping.is_none() && head.point >= *len as f64) {
            self.return_to_end(len, None);
            return;
        }
        // The starting point goes by the tempo alone, but from this frame on a nudge moves the deck too (rules 86 and 90).
        if now >= head.free_at {
            head.line.push(now, self.edge.speed(), file_rate, card_rate);
        }
        if let Some(lp) = self.loop_on() {
            // A jump that comes before the sound has risen, or too soon after it, has no blend of its own.
            let next = head.next_jump(lp, self.start_frames, file_rate, card_rate);
            if next < heard_at.saturating_add(short_blend_frames(card_rate) as u64) {
                head.go_straight_to_lap(then.lap.max(head.laps.lap.saturating_add(1)));
            }
        }
        head.sound = head.behind();
        head.voice_since = now;
        self.playback = Playback::Sounding { head, rise_at: now, underrun_fall: None, underrun_line: None };
        if self.can_sound(head, file_rate, snap) {
            self.enter(head, file_rate);
        } else {
            // It doesn't wait for the decoder (rule 81).
            self.cancel_preparing();
            self.clear_voice();
            self.playback = Playback::UnderrunSilent { head };
        }
    }

    /// The deck comes in where nothing of it plays yet, in the blend of `head` or at once. With key lock this is a jump of
    /// rule 82.
    pub(crate) fn enter(&mut self, head: Playhead, file_rate: u32) {
        self.cancel_preparing();
        self.clear_voice();
        let now = self.frame;
        let behind = head.blend.map_or(head.sound, |b| b.new_behind);
        let locked = self.key_lock && self.stretch_pool.is_some();
        let source = if locked {
            let ready = now.saturating_add(self.key_lock_ready_frames);
            let meets = self.meeting_frame(head, behind, now, ready, file_rate);
            Source::Natural { line: self.natural_line(head, meets, file_rate), behind }
        } else {
            Source::Direct { behind }
        };
        self.voice = Voice::rising(source, head.blend.map(|b| b.fade));
        if locked && !head.line.exact_zero {
            self.start_preparing(now, self.loop_on(), head.future_laps());
        }
    }

    /// Until when the deck still stands at the starting point of its last start (rule 11).
    fn still_until(&self) -> u64 {
        match (&self.hand_mode, &self.playback) {
            (Some(hm), _) => hm.head.still_until,
            (None, Playback::Sounding { head, .. } | Playback::UnderrunSilent { head }) => head.still_until,
            (None, Playback::None | Playback::StartWaiting { .. }) => 0,
        }
    }

    /// Exit has turned the loop `lp` off (rules 89 and 90). When the deck goes back to the ghost, this gives where that is.
    pub(crate) fn ghost_leaves_loop(&mut self, lp: Loop, heard: u64) -> Option<Laps> {
        let stands = self.frame < self.still_until();
        let ghost = self.slip.ghost.as_mut()?;
        let returns = ghost.has_loop() && self.slip.away.is_none() && self.state == State::Playing;
        ghost.loop_off(&lp);
        let to = ghost.back();
        // In the 2 ms of a start, the starting point itself moves (rule 80).
        if returns && !stands {
            self.history.push_return(heard.max(self.slip.since), self.frame);
        }
        self.slip.drop_ghost_if_over();
        returns.then_some(to)
    }

    /// Exit takes the deck out of the loop `lp`, to the ghost at `to`, without a hand (rule 90).
    pub(crate) fn exit_to_ghost(&mut self, lp: Loop, to: Laps, snap: TrackSnap, file_rate: u32) {
        let now = self.frame;
        match &mut self.playback {
            Playback::StartWaiting { start_pos } => *start_pos -= to.base as f64,
            Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } => {
                head.finish_blend_if_done(now);
                let before = *head;
                head.leave_loop_to(now, to);
                head.point_from_line(now, self.start_frames, file_rate, self.rate);
                let head = *head;
                // The machine keeps the lap when the ghost is there too.
                let sounds = matches!(self.playback, Playback::Sounding { underrun_fall: None, .. });
                if sounds && head.sound == head.behind() {
                    self.on_no_loop_key_lock(lp, before, before.laps.lap, head.behind(), file_rate);
                }
            }
            Playback::None => {}
        }
        self.after_jump(snap);
    }

    /// The deck stops. What was calculated in advance of a hand that has left stops with it (rule 5).
    pub(crate) fn stop_old_hand(&mut self) {
        if self.frame < self.slip.left_until {
            self.slip.left_until = 0;
            self.falls.stop_made(&self.rise_stop);
        }
    }
}
