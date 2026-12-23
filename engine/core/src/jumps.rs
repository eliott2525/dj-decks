//! Loop sizes, the automatic loop and the beat jump on the deck, and the jump that nobody could foresee (rules 72 to 82 of
//! `engine/SPEC.md`). How far each of them goes is calculated in `sizes.rs`, `auto_loop.rs` and `beat_jump.rs`.

use crate::auto_loop::automatic_loop;
use crate::beat_jump::{BeatJump, MovedLoop, beat_jump};
use crate::engine::{Engine, Playback, TrackSnap};
use crate::falls::Curve;
use crate::laps::Laps;
use crate::loops::{Fade, blend_frames, short_blend_frames, wrap_paused_pos};
use crate::place::{Line, Playhead, step_for};
use crate::sizes::{Grid, SAME, SizedLoop};
use crate::voice::{BlendWeight, Source};
use crate::{LOOP_SHORT_MS, Loop, State};

impl Engine {
    /// What the track on the deck knows about its beats and its length.
    pub(crate) fn grid(&self, snap: TrackSnap) -> Option<Grid<'_>> {
        let loaded = self.track.as_ref()?;
        Some(Grid { beats: &loaded.beats, end: snap.len, file_rate: loaded.track.rate() })
    }

    /// The automatic loop that a press would turn on while no loop is on. `heard` is the place that was heard (rule 75).
    pub(crate) fn automatic(&self, heard: u64, count: f64, snap: TrackSnap) -> Option<SizedLoop> {
        automatic_loop(&self.grid(snap)?, heard as f64, count, self.quantize)
    }

    /// Handles `Press::LoopBeats` without a hand (rule 75). With a loop on, also in the glide after a release.
    pub(crate) fn apply_loop_beats(&mut self, count: f64, heard: u64, snap: TrackSnap) {
        if self.looping.is_some() {
            self.apply_new_size(snap, |on, grid| on.with_beats(grid, count));
            return;
        }
        let Some(place) = self.place_for_loop_in(heard, snap) else {
            return;
        };
        if let (Some(on), Some(loaded)) = (self.automatic(place, count, snap), &self.track) {
            let file_rate = loaded.track.rate();
            self.turn_loop_on(on, snap, file_rate);
        }
    }

    /// The loop that is on gets another size, if `size` gives one (rule 76).
    pub(crate) fn apply_new_size(
        &mut self,
        snap: TrackSnap,
        size: impl Fn(&SizedLoop, &Grid<'_>) -> Option<SizedLoop>,
    ) {
        if let (Some(on), Some(grid)) = (self.looping, self.grid(snap))
            && let Some(new) = size(&on, &grid)
        {
            self.resize_loop(new, snap);
        }
    }

    /// The loop is `new` from now on. The place goes back by whole laps when it would be after the end (rule 76).
    fn resize_loop(&mut self, new: SizedLoop, snap: TrackSnap) {
        let (Some(old), Some(file_rate)) = (self.loop_on(), self.track.as_ref().map(|loaded| loaded.track.rate()))
        else {
            return;
        };
        self.looping = Some(new);
        let (now, id) = (self.frame, self.next_loop_id());
        if let Some(hm) = &mut self.hand_mode {
            // In the glide after a release there are no laps, also not back to the new end (rule 69). The deck looks at its loop
            // when that is over.
            hm.head.start_loop(id, new.lp);
            self.ghost_follows_loop(old);
            return;
        }
        let mut sounds = false;
        match &mut self.playback {
            Playback::None => {
                let place = wrap_paused_pos(self.position.max(0.0) as u64, new.lp, snap.len) as f64;
                if place != self.position {
                    self.position = place;
                    self.ended_while_playing = None;
                }
            }
            Playback::StartWaiting { start_pos } => {
                let back = Laps::default().resize(*start_pos, old.length, &new.lp);
                *start_pos -= back as f64;
                self.line_of_ghost_moved(-back);
            }
            Playback::Sounding { head, .. } | Playback::UnderrunSilent { head } => {
                let before = *head;
                let straight = head.voice_place_at(0, now, self.start_frames, file_rate, self.rate);
                let back = head.resize_loop(id, straight, new.lp);
                if back != 0 {
                    if now < head.still_until {
                        head.shift_point(-back);
                    }
                    head.voice_since = now;
                }
                let head = *head;
                self.on_new_size_key_lock(old, new.lp, before, head, file_rate);
                sounds = true;
            }
        }
        self.ghost_follows_loop(old);
        if sounds {
            self.after_jump(snap);
        }
    }

    /// Handles `Press::Jump` without a hand, also in the glide after a release (rules 78 to 80).
    pub(crate) fn apply_beat_jump(&mut self, count: f64, heard: u64, snap: TrackSnap) {
        let place = self.free_place();
        let Some(jump) = self.grid(snap).and_then(|grid| beat_jump(&grid, place, count, self.looping.as_ref())) else {
            return;
        };
        let BeatJump { distance, looping } = jump;
        let now = self.frame;
        let ghost = self.ghost_jumps(count, distance, snap);
        // What the deck itself has moved for later presses (rule 73).
        let mut further = 0;
        match (&mut self.hand_mode, &mut self.playback) {
            (Some(hm), _) => {
                hm.head.jump(distance);
                if now < hm.head.start_heard_at {
                    // The hand came and left in the 2 ms of a start, which takes its starting point along (rule 80).
                    hm.head.shift_point(distance);
                } else {
                    further = distance;
                }
            }
            (None, Playback::None) => {
                self.position += distance as f64;
                self.ended_while_playing = None;
            }
            (None, Playback::StartWaiting { start_pos }) => {
                *start_pos += distance as f64;
                self.line_of_ghost_moved(distance);
            }
            (None, Playback::Sounding { head, .. } | Playback::UnderrunSilent { head }) => {
                head.jump(distance);
                head.voice_since = now;
                if now < head.still_until {
                    // The start takes its starting point along (rule 80).
                    head.shift_point(distance);
                } else {
                    further = distance;
                }
            }
        }
        if further != 0 || ghost.is_some() {
            self.history.push_jump(heard, now, further, ghost.unwrap_or(distance));
        }
        match looping {
            // The laps go on (rule 79).
            Some(MovedLoop::Same(new)) => self.looping = Some(new),
            Some(MovedLoop::Resized(new)) => {
                let length = self.looping.map_or(new.lp.length, |on| on.lp.length);
                self.looping = Some(SizedLoop { lp: Loop { length, ..new.lp }, ..new });
                self.resize_loop(new, snap);
                return;
            }
            None => {}
        }
        self.after_jump(snap);
    }

    /// The deck's place. A hand can leave it before the track, where the position is 0 (rule 63).
    fn free_place(&self) -> f64 {
        let Some(file_rate) = self.track.as_ref().map(|loaded| loaded.track.rate()) else {
            return 0.0;
        };
        match (&self.hand_mode, &self.playback) {
            (Some(hm), _) if self.frame < hm.head.still_until => hm.head.point,
            (Some(hm), _) => {
                let moved = self.moved(self.path.peek());
                hm.place_minus(hm.head.behind(), self.frame, moved, file_rate, self.rate)
            }
            (None, Playback::Sounding { head, .. } | Playback::UnderrunSilent { head }) => {
                head.place_at(self.frame, self.start_frames, file_rate, self.rate)
            }
            (None, Playback::None | Playback::StartWaiting { .. }) => self.current_position(),
        }
    }

    /// The deck is on its new place. A start that hasn't sounded yet simply begins there, on the line of the ghost if it began
    /// on that (rule 90), and what is silent has nothing to blend. Everything else follows as soon as it can (rule 72).
    pub(crate) fn after_jump(&mut self, snap: TrackSnap) {
        match &mut self.playback {
            Playback::Sounding { head, rise_at, .. } if *rise_at == self.frame => {
                let head = *head;
                if head.start_at() == self.frame && head.start_heard_at <= head.free_at {
                    // A move of the tempo since the start still waits (rule 42).
                    self.begin_start_at_speed(head.point, head.line.own_speed_at(self.frame), snap);
                    if let Playback::Sounding { head: new, .. } = &mut self.playback {
                        new.pending_start_tempo = head.pending_start_tempo;
                    }
                    self.line_of_ghost_moved((head.point - head.line.start_pos).round() as i64);
                } else if let Some(loaded) = &self.track {
                    let file_rate = loaded.track.rate();
                    self.start_on_line(head, snap, file_rate);
                }
            }
            Playback::UnderrunSilent { head } => head.be_there(),
            _ => {}
        }
    }

    /// The sound begins to follow the deck, if a jump waits and no other blend goes on (rule 72). The next lap of the loop can
    /// begin in this blend, or too soon after it for a blend of its own: then the sound goes straight there. After a return, it
    /// comes in when the sound of the hand falls.
    pub(crate) fn begin_waiting_jump(&self, head: &mut Playhead, file_rate: u32) -> bool {
        let (now, short) = (self.frame, short_blend_frames(self.rate));
        let enters = head.enters;
        let waits = enters.map_or(head.sound != head.behind(), |fade| now >= fade.start_frame);
        if !waits || head.blend.is_some() || head.pending_exit.is_some() {
            return false;
        }
        let mut len = short;
        let mut to_next_lap = false;
        if let Some(lp) = self.loop_on() {
            len = blend_frames(LOOP_SHORT_MS, lp, file_rate, self.rate);
            let next = head.next_jump(lp, self.start_frames, file_rate, self.rate);
            to_next_lap = next < now.saturating_add((len + short) as u64);
            if to_next_lap {
                let straight = head.straight_place_at(now, self.start_frames, file_rate, self.rate);
                head.go_straight_to_lap(head.laps.last_begun(&lp, straight).max(head.laps.lap.saturating_add(1)));
            }
        }
        head.voice_since = now;
        if len == 0 {
            head.be_there();
        } else {
            head.blend_to_deck(enters.unwrap_or(Fade::new(now, len)), to_next_lap);
            // The sound of the hand falls by itself, so only the new one is part of this blend.
            if let Some(b) = head.blend.as_mut().filter(|_| enters.is_some()) {
                b.alone = true;
            }
            head.enters = None;
        }
        true
    }

    /// The new place isn't decoded far enough. The old sound falls in its blend, and the deck goes on in silence, as in a hole
    /// (rules 24 and 81).
    pub(crate) fn jump_into_hole(&mut self, mut head: Playhead, snap: TrackSnap) {
        self.cancel_preparing();
        self.tidy_voice();
        let fade = head.blend.map_or(Fade::new(self.frame, 0), |b| b.fade);
        let voice = std::mem::take(&mut self.voice);
        self.push_fall(voice, Curve::Blend(BlendWeight::Old(fade)), fade.end_frame(), snap.len);
        self.hole_falls_until = fade.end_frame();
        head.be_there();
        self.playback = Playback::UnderrunSilent { head };
    }

    /// Rule 82: the output frame at which a new natural sound on lap `behind` is on the line of the deck. That is the first
    /// beat that it meets between `from` and the end of the blend that begins at `until`, where the stretched sound takes
    /// over. Without one, it is `otherwise`, or halfway.
    pub(crate) fn meeting_frame(
        &self,
        head: Playhead,
        behind: i64,
        [from, until]: [u64; 2],
        otherwise: Option<u64>,
        file_rate: u32,
    ) -> u64 {
        let otherwise = otherwise.unwrap_or(from.saturating_add(until.saturating_sub(from) / 2));
        let Some(loaded) = &self.track else {
            return otherwise;
        };
        let place = |n: u64| head.line.pos_minus(behind, n, self.start_frames, file_rate, self.rate);
        let beats = loaded.beats.places();
        let here = place(from);
        let Some(beat) = beats.get(beats.partition_point(|beat| *beat < here - SAME)) else {
            return otherwise;
        };
        let at = head.line.first_frame_at_or_after(behind, *beat, self.start_frames, file_rate, self.rate).max(from);
        let over = until.saturating_add(self.key_lock_blend_frames as u64);
        // At a slow tempo the natural sound runs ahead. It could come to a beat just before the stretched sound does, and that
        // kick would sound twice.
        let ahead = (*beat - place(otherwise)) / step_for(file_rate, self.rate);
        if at <= over || otherwise as f64 + ahead < over as f64 { at } else { otherwise }
    }

    /// Rule 82, when a press lets a natural sound stay for longer than it was made for: no lap puts it back on its line, and
    /// the machine that gets ready may begin again. If it comes to a beat before the stretched sound takes over, it goes over
    /// to a natural sound that is on its line there.
    pub(crate) fn meet_next_beat(&mut self, head: Playhead, file_rate: u32) {
        let (now, behind) = (self.frame, head.behind());
        let ready =
            self.preparing.and_then(|slot| self.stretch_pool.as_ref()?.slots.get(slot)).map(|s| s.session.ready_at);
        let (Some(ready), Some(loaded), Some(Source::Natural { line, .. })) =
            (ready, &self.track, self.voice.staying_on(behind))
        else {
            return;
        };
        let places = [head.line, line].map(|line| line.pos_minus(behind, now, self.start_frames, file_rate, self.rate));
        let beats = loaded.beats.places();
        let first = places[0].min(places[1]) - SAME;
        // When one of the two has passed the beat already, it is too late.
        let Some(beat) =
            beats.get(beats.partition_point(|b| *b < first)).filter(|b| places.iter().all(|p| *p <= **b + SAME))
        else {
            return;
        };
        let at = |line: Line| line.first_frame_at_or_after(behind, *beat, self.start_frames, file_rate, self.rate);
        let (right, old) = (at(head.line), at(line));
        let next_jump = self.loop_on().map(|lp| head.next_jump(lp, self.start_frames, file_rate, self.rate));
        let over = ready.saturating_add(self.key_lock_blend_frames as u64);
        if right.min(old) > over || right.abs_diff(old) <= 1 || next_jump.is_some_and(|jump| jump <= right) {
            return;
        }
        // The kick comes after the blend. Shorter than the shortest blend would click.
        let room = usize::try_from(right.min(old).saturating_sub(now)).unwrap_or(usize::MAX);
        // Many quick presses don't pile up.
        if room < short_blend_frames(self.rate) || self.voice.sounds().count() > 4 {
            return;
        }
        let fade = Fade::new(now, room.min(self.key_lock_blend_frames));
        self.voice.cross_to(fade, Source::Natural { line: self.natural_line(head, right, file_rate), behind });
    }

    /// The place where a loop would begin without quantize, if one can begin: the one that was heard (rules 27 and 94).
    pub(crate) fn place_for_loop_in(&self, heard: u64, snap: TrackSnap) -> Option<u64> {
        match self.state {
            State::Playing | State::Previewing => Some(self.heard_playing_pos(heard, snap.len)),
            State::Paused if !self.is_at_end(snap.len) => Some(crate::place::round_pause_pos(self.position, snap.len)),
            State::Paused | State::Empty => None,
        }
    }
}
