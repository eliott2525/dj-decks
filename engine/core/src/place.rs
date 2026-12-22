use crate::history::HeardFrame;
use crate::loops::{ActiveBlend, PendingExit};
use crate::sinc::{SincTable, track_pos_lap};
use crate::{Loop, MAX_FRAMES};

/// Where the playhead reads: straight anchor, loop lap offset, and any running blend.
/// Kept separate from volume envelopes so speed changes and jumps stay independent of loudness.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Playhead {
    /// The start that the owner made. Every frame's place is counted from here, also after a hole, so it never picks
    /// up a rounding error.
    pub start_at: u64,
    pub start_pos: f64,
    /// Whole track frames behind the original straight line when lap 0 of the current loop began (or after Exit).
    pub base_behind: u64,
    /// Current lap of the active loop (`0` when no loop is on).
    pub lap: u64,
    /// Active single-voice behind offset (`base_behind + O(lap)`).
    pub behind: u64,
    /// Output frame from which the current position voice has been active, for rule 13 after track end.
    pub voice_since: u64,
    /// Unique id of the current loop playback session (`0` when no loop is on).
    pub loop_id: u32,
    /// Loop geometry that produced the laps recorded under `loop_id`, for rule 29 history corrections.
    pub loop_spec: Loop,
    /// Currently running two-voice blend, if any.
    pub blend: Option<ActiveBlend>,
    /// Return blend waiting for `blend` to end after a late Exit (rule 29).
    pub pending_exit: Option<PendingExit>,
}

impl Playhead {
    pub fn new(start_at: u64, start_pos: f64, loop_id: u32, loop_spec: Loop) -> Playhead {
        Playhead {
            start_at,
            start_pos,
            base_behind: 0,
            lap: 0,
            behind: 0,
            voice_since: start_at,
            loop_id,
            loop_spec,
            blend: None,
            pending_exit: None,
        }
    }

    /// Starts counting laps from 0 on the currently targeted reading line (rules 30 and 37).
    pub fn start_loop(&mut self, loop_id: u32, loop_spec: Loop) {
        let target = self.target_behind();
        self.base_behind = target;
        self.lap = 0;
        if self.blend.is_none() {
            self.behind = target;
        }
        self.loop_id = loop_id;
        self.loop_spec = loop_spec;
        self.pending_exit = None;
    }

    /// The behind offset that will be active once any running blend finishes.
    pub fn target_behind(&self) -> u64 {
        match self.blend {
            Some(b) => b.dest_behind(),
            None => self.behind,
        }
    }

    /// The lap that has begun (the new lap if a loop blend for this loop is running, else the current lap).
    pub fn target_lap(&self) -> u64 {
        match self.blend {
            Some(b) if b.loop_id != 0 && b.loop_id == self.loop_id => b.new_lap,
            _ => self.lap,
        }
    }

    /// Finishes `self.blend` if `frame` has reached its end.
    pub fn finish_blend_if_done(&mut self, frame: u64) {
        if let Some(b) = self.blend
            && frame >= b.end_frame()
        {
            let dest = b.dest_behind();
            self.behind = dest;
            self.voice_since = b.end_frame();
            if let Some((new_id, new_lp)) = b.rebase_on_end {
                self.base_behind = dest;
                self.lap = 0;
                if self.loop_id != 0 {
                    self.loop_id = new_id;
                    self.loop_spec = new_lp;
                }
            } else if b.loop_id != 0 && b.loop_id == self.loop_id {
                self.lap = b.new_lap;
            }
            self.blend = None;
        }
    }

    /// The sound comes back at this frame after a hole: an old lap that was silent takes no part in a blend (rule 37).
    pub fn come_back_alone(&mut self) {
        if let Some(b) = &mut self.blend {
            b.alone = true;
        }
    }

    /// Raw straight place of the current loop (relative to `base_behind`) at output frame `n`, not clamped at rise.
    pub fn straight_place_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
        let k = n.saturating_sub(self.start_at);
        track_pos_lap(self.start_pos, self.base_behind, k, start_frames, file_rate, card_rate)
    }

    /// Track frame for a specific `behind` offset at output frame `n`. During the 2 ms rise it stays at `start_pos`.
    pub fn voice_place_at(&self, behind: u64, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> f64 {
        let k = n.saturating_sub(self.start_at).max(start_frames);
        track_pos_lap(self.start_pos, behind, k, start_frames, file_rate, card_rate)
    }

    /// Position and lap belonging to output frame `n` (rules 11 and 32).
    pub fn heard_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> HeardFrame {
        let clamp_lap = |l: u64| u32::try_from(l).unwrap_or(u32::MAX);
        if n < self.start_at.saturating_add(start_frames) {
            return HeardFrame { pos: self.start_pos, loop_id: self.loop_id, lap: clamp_lap(self.lap) };
        }
        if let Some(b) = self.blend
            && n < b.end_frame()
        {
            if b.back.is_some() {
                let old_pos = self.voice_place_at(b.old_behind, n, start_frames, file_rate, card_rate);
                return HeardFrame { pos: old_pos, loop_id: self.loop_id, lap: 0 };
            }
            // Keep `b.loop_id` while a `pending_exit` waits for `b` to finish, so frames heard during `b`
            // are corrected once that way back begins (rule 29).
            let active_loop = if b.loop_id != 0 && (b.loop_id == self.loop_id || self.pending_exit.is_some()) {
                b.loop_id
            } else {
                0
            };
            let new_pos = self.voice_place_at(b.new_behind, n, start_frames, file_rate, card_rate);
            if b.guard_start.is_some_and(|start| new_pos < start as f64) {
                let old_pos = self.voice_place_at(b.old_behind, n, start_frames, file_rate, card_rate);
                let lap = if active_loop != 0 { clamp_lap(b.old_lap) } else { 0 };
                return HeardFrame { pos: old_pos, loop_id: active_loop, lap };
            }
            let lap = if active_loop != 0 { clamp_lap(b.new_lap) } else { 0 };
            return HeardFrame { pos: new_pos, loop_id: active_loop, lap };
        }
        if let Some(pe) = self.pending_exit {
            let pos = self.voice_place_at(pe.target_behind, n, start_frames, file_rate, card_rate);
            return HeardFrame { pos, loop_id: 0, lap: 0 };
        }
        let pos = self.voice_place_at(self.behind, n, start_frames, file_rate, card_rate);
        HeardFrame { pos, loop_id: self.loop_id, lap: clamp_lap(self.lap) }
    }

    /// Track position belonging to output frame `n` for `status()` (rules 11 and 32).
    pub fn place_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32, looping: Option<Loop>) -> f64 {
        if n < self.start_at.saturating_add(start_frames) {
            return self.start_pos;
        }
        // When blend length is 0 (e.g. 1 Hz card), wrap immediately at `J` so `status()` stays block-size invariant.
        if self.blend.is_none()
            && self.pending_exit.is_none()
            && let Some(lp) = looping
        {
            let straight = self.straight_place_at(n, start_frames, file_rate, card_rate);
            let k = crate::loops::lap_at_place(lp, straight).max(self.lap);
            let eff_behind = self.base_behind.saturating_add(lp.behind(k));
            return self.voice_place_at(eff_behind, n, start_frames, file_rate, card_rate);
        }
        self.heard_at(n, start_frames, file_rate, card_rate).pos
    }

    /// Behind offset of the voice that defines the position at output frame `n`.
    pub fn position_behind_at(&self, n: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> u64 {
        if let Some(b) = self.blend
            && n < b.end_frame()
        {
            if b.back.is_some() {
                return b.old_behind;
            }
            let new_pos = self.voice_place_at(b.new_behind, n, start_frames, file_rate, card_rate);
            if b.guard_start.is_some_and(|start| new_pos < start as f64) {
                return b.old_behind;
            }
            return b.new_behind;
        }
        if let Some(pe) = self.pending_exit {
            return pe.target_behind;
        }
        self.behind
    }

    /// Behind offset of the voice that could run out of decoded audio first (rules 24 and 37).
    /// An outgoing blend voice that finishes before reaching `decoded - reach` will not underrun.
    pub fn underrun_behind(&self, start_frames: u64, file_rate: u32, card_rate: u32, decoded: u64) -> u64 {
        let Some(b) = self.blend else {
            return self.behind;
        };
        if b.alone {
            return b.dest_behind();
        }
        let reach = SincTable::reach(file_rate, card_rate) as f64;
        let out_behind = if b.back.is_some() { b.new_behind } else { b.old_behind };
        let in_behind = b.dest_behind();
        let k_last = b.end_frame().saturating_sub(1).saturating_sub(self.start_at);
        let out_at_last = track_pos_lap(self.start_pos, out_behind, k_last, start_frames, file_rate, card_rate);
        if out_at_last >= decoded as f64 - reach { out_behind.min(in_behind) } else { in_behind }
    }

    /// First output frame `>= self.start_at` where the loop's straight place reaches `target_pos` (rule 30).
    pub fn first_frame_for_straight(&self, target_pos: f64, start_frames: u64, file_rate: u32, card_rate: u32) -> u64 {
        let first = track_pos_lap(self.start_pos, self.base_behind, 0, start_frames, file_rate, card_rate);
        if first >= target_pos {
            return self.start_at;
        }
        let max_k = u64::MAX - self.start_at;
        let about = ((target_pos - first) / step_for(file_rate, card_rate)).ceil().max(0.0);
        let mut k = if about >= max_k as f64 { max_k } else { about as u64 };
        // Fixed 8-step refinement removes any floating-point estimate error.
        for _ in 0..8 {
            let p = track_pos_lap(self.start_pos, self.base_behind, k, start_frames, file_rate, card_rate);
            if p < target_pos && k < max_k {
                k += 1;
            } else if k > 0
                && track_pos_lap(self.start_pos, self.base_behind, k - 1, start_frames, file_rate, card_rate)
                    >= target_pos
            {
                k -= 1;
            } else {
                break;
            }
        }
        self.start_at.saturating_add(k)
    }

    /// The frame where the position goes over from the old lap of a loop jump to the new one, if that is still ahead of
    /// `now` (rule 32).
    pub fn next_position_jump(&self, now: u64, start_frames: u64, file_rate: u32, card_rate: u32) -> Option<u64> {
        let b = self.blend.filter(|b| b.back.is_none())?;
        let begin = b.guard_start?.saturating_add(b.new_behind).saturating_sub(self.base_behind);
        let jump = self.first_frame_for_straight(begin as f64, start_frames, file_rate, card_rate);
        (jump > now).then_some(jump)
    }

    /// Number of frames in `0..=limit` from `k0` until the voice at `behind` reaches `len`.
    /// During the 2 ms of a start the track can't end, because the position doesn't move yet (rule 11).
    #[allow(clippy::too_many_arguments)]
    pub fn frames_until_end(
        &self,
        behind: u64,
        k0: u64,
        start_frames: u64,
        file_rate: u32,
        card_rate: u32,
        len: u64,
        limit: usize,
    ) -> usize {
        let len = len as f64;
        if k0 >= start_frames {
            return frames_until(self.start_pos, behind, k0, start_frames, file_rate, card_rate, len, limit);
        }
        if self.start_pos - behind as f64 >= len {
            return 0;
        }
        let rest = usize::try_from(start_frames - k0).unwrap_or(usize::MAX);
        if rest >= limit {
            return limit;
        }
        rest + frames_until(self.start_pos, behind, start_frames, start_frames, file_rate, card_rate, len, limit - rest)
    }

    /// Number of frames in `0..=limit` from `k0` until the voice at `behind` has only one fall left in the decoded part.
    #[allow(clippy::too_many_arguments)]
    pub fn frames_until_underrun(
        &self,
        behind: u64,
        k0: u64,
        start_frames: u64,
        stop_frames: usize,
        file_rate: u32,
        card_rate: u32,
        decoded: u64,
        limit: usize,
    ) -> usize {
        let end = decoded as f64 - fall_before_underrun(stop_frames, file_rate, card_rate);
        frames_until(self.start_pos, behind, k0, start_frames, file_rate, card_rate, end, limit)
    }

    /// Number of frames in `0..=limit` from `k0` until the voice at `behind` runs out of file (rule 31): at the end of
    /// a finished track, and before that at the end of the decoded part, less what the rate converter needs after it.
    #[allow(clippy::too_many_arguments)]
    pub fn frames_until_file_end(
        &self,
        behind: u64,
        k0: u64,
        start_frames: u64,
        file_rate: u32,
        card_rate: u32,
        len: Option<u64>,
        decoded: u64,
        limit: usize,
    ) -> usize {
        let end = match len {
            Some(l) => l as f64,
            None => decoded as f64 - SincTable::reach(file_rate, card_rate) as f64,
        };
        frames_until(self.start_pos, behind, k0, start_frames, file_rate, card_rate, end, limit)
    }
}

/// Track frames advanced per output frame.
pub(crate) fn step_for(file_rate: u32, card_rate: u32) -> f64 {
    f64::from(file_rate) / f64::from(card_rate)
}

/// Track frames that one fall needs before the decoded part runs out. The last ones are those that the rate converter
/// needs after a place.
pub(crate) fn fall_before_underrun(stop_frames: usize, file_rate: u32, card_rate: u32) -> f64 {
    stop_frames as f64 * step_for(file_rate, card_rate) + SincTable::reach(file_rate, card_rate) as f64
}

/// Rounds a raw track position to a valid paused whole frame (rules 9 and 10).
pub(crate) fn round_pause_pos(raw: f64, len: Option<u64>) -> u64 {
    let whole = if raw.is_finite() && raw >= 0.0 { raw.round().min(MAX_FRAMES as f64) as u64 } else { 0 };
    match len {
        Some(0) => 0,
        Some(l) => whole.min(l - 1),
        None => whole.min(MAX_FRAMES - 1),
    }
}

/// Number of frames in `0..=limit` from `k0` until the voice at `behind` is at `end` or later.
#[allow(clippy::too_many_arguments)]
fn frames_until(
    start_pos: f64,
    behind: u64,
    k0: u64,
    start_frames: u64,
    file_rate: u32,
    card_rate: u32,
    end: f64,
    limit: usize,
) -> usize {
    let place =
        |n: usize| track_pos_lap(start_pos, behind, k0.saturating_add(n as u64), start_frames, file_rate, card_rate);
    let first = place(0);
    if limit == 0 || first >= end {
        return 0;
    }
    let about = ((end - first) / step_for(file_rate, card_rate)).ceil().max(0.0);
    let mut n = if about >= limit as f64 { limit } else { about as usize };
    // The estimate can be a frame off, because `track_pos_lap` rounds in its own way. 8 is more than enough.
    for _ in 0..8 {
        if n < limit && place(n) < end {
            n += 1;
        } else if n > 0 && place(n - 1) >= end {
            n -= 1;
        } else {
            break;
        }
    }
    n
}
