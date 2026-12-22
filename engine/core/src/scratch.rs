use crate::engine::{EndedInfo, Engine, Playback, TrackSnap, frames_in};
use crate::falls::{BlendWeight, Fall, FallCtx, Loudness};
use crate::history::HeardFrame;
use crate::key_lock::{BaseVoice, OutgoingVoice, VoiceMode};
use crate::loops::{
    ActiveBlend, BLEND_CHUNK, Mark, min_loop_frames, nearest_beat_inclusive, one_beat_gap, wrap_paused_pos,
};
use crate::path::{Bends, Path, Step};
use crate::place::{ExactPos, Line, Playhead, SpeedRamp, round_pause_pos};
use crate::sinc::{HAND_FILTER, ReadPoint};
use crate::{
    Frame, HAND_ROOM, HAND_SILENT, Loop, MAX_FRAMES, Press, SILENCE, STOP_MS, State, TEMPO_MAX, blend_at, hand_volume,
    soft,
};

/// Chunk size matching `sinc::SUB_BLOCK` for stack-allocated read-point buffers.
const HAND_CHUNK: usize = 256;

/// A volume below this is 0 (-240 dB). Otherwise a sound times such a volume can be too small for a normal `f32`, and a
/// processor calculates those very slowly.
const LOWEST_GAIN: f32 = 1e-12;

/// Outgoing key-lock voice fading into direct hand reading over `KEY_LOCK_BLEND_MS` (rule 70).
#[derive(Debug, Clone, Copy)]
pub(crate) struct HandFadeOut {
    pub from: OutgoingVoice,
    pub line: Line,
    pub start_frame: u64,
    pub len: usize,
}

/// The volume that the decoder allows became another one at once: more of the track arrived, or a hand came while the sound
/// fell for that reason. The old volume goes on, and the new one takes its place over 2 ms (rule 64).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Arrival {
    pub at: u64,
    pub old: Loudness,
}

impl Arrival {
    /// `part` is the volume that the place has by itself.
    #[inline]
    fn volume(&self, frame: u64, part: f32, rise: &[f32]) -> f32 {
        let k = usize::try_from(frame.saturating_sub(self.at)).unwrap_or(usize::MAX);
        rise.get(k).map_or(part, |new| self.old.at(frame) * (1.0 - new) + part * new)
    }
}

/// How far the hand and the deck's own steps (`Engine::own`) have come at one output frame, and how fast the track goes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moved {
    /// Place of the averaged path, in seconds of music.
    pub hand: f64,
    /// What the steps in `Engine::own` add to `HandMode::deck_line`, in output frames.
    pub own: f64,
    /// Speed of the path and of those steps together.
    pub speed: f64,
}

/// Active hand-on-the-wheel state while a hand is touching or finishing its post-release tail (rules 55 to 70).
#[derive(Debug, Clone, Copy)]
pub(crate) struct HandMode {
    /// Deck's own trajectory, without the steps of touch and release that are still in `Engine::own` (rule 59).
    /// Anchored with `ExactPos` so 3 hours with a touch every second stays within 1 frame of the exact sum (rule 58).
    pub deck_line: Line,
    /// Speed of the deck itself once all steps in `Engine::own` are over.
    pub own_to: f64,
    /// `path.peek().place` when `HandMode` started, so `(path_place - path_origin) * file_rate` is the hand delta.
    pub path_origin: f64,
    /// Loop and blend state carried across the touch (rule 69).
    pub base_behind: u64,
    pub lap: u64,
    pub behind: u64,
    pub loop_id: u32,
    pub blend: Option<ActiveBlend>,
    /// Preserves an already-running 2 ms start rise.
    pub rise_at: Option<u64>,
    /// Preserves the last actual start (`start_at`, `start_pos`) across hand mode for rule 10 `pause_position_at`.
    pub orig_start_at: Option<u64>,
    pub orig_start_pos: f64,
    /// Before this output frame, 2 ms after the last start, the starting point is what was heard (rule 10). That holds also
    /// when the hand came earlier, and when the deck was paused under it. 0 without such a start.
    pub start_heard_at: u64,
    /// True while silent in an undecoded hole.
    pub in_hole: bool,
    /// What the decoder had ready at the last output frame, and the last time that this changed the volume (rule 64).
    pub seen: TrackSnap,
    pub arrival: Option<Arrival>,
    /// The volume of rule 64 at the last output frame: of the place by itself, and what sounded after an arrival.
    pub part: f32,
    pub decoded: f32,
    /// The volume at the last output frame, without the rise of a start. `None` before the first one.
    pub loud: Option<f64>,
    /// 10 ms fade from stretched/natural reading into direct hand reading on touch (rule 70).
    pub fade_out: Option<HandFadeOut>,
    /// Tracks `path.is_on()` at the previous frame to detect exact touch and release frames.
    pub touch_on: bool,
    /// First frame of the current excursion at or past `snap.len`, for rule 13 if release pauses at the end.
    pub crossed_end_frame: Option<u64>,
}

impl HandMode {
    /// Exact raw straight track position (before subtracting `behind`) as one sum (rule 58).
    #[inline]
    pub fn raw_place_exact(&self, frame: u64, moved: Moved, file_rate: u32, card_rate: u32) -> ExactPos {
        let own = moved.own * f64::from(file_rate) / f64::from(card_rate.max(1));
        let deck = self.deck_line.pos_exact_at(frame, file_rate, card_rate).add(ExactPos::from_f64(own));
        let delta_sec = ExactPos::from_f64(moved.hand).sub(ExactPos::from_f64(self.path_origin));
        let hand_frames = delta_sec.mul(ExactPos::from_f64(f64::from(file_rate)));
        deck.add(hand_frames)
    }

    #[inline]
    pub fn place_minus(&self, behind: u64, frame: u64, moved: Moved, file_rate: u32, card_rate: u32) -> f64 {
        let raw = self.raw_place_exact(frame, moved, file_rate, card_rate);
        if behind == 0 { raw.to_f64() } else { raw.sub(ExactPos::from_f64(behind as f64)).to_f64() }
    }

    #[inline]
    pub fn speed_at(&self, frame: u64, moved: Moved) -> f64 {
        self.deck_line.speed_at(frame) + moved.speed
    }

    /// The volume at `frame` because of what the decoder has ready, with the place `lead` as the most forward one, and
    /// whether that place is missing (rule 64). `rise` is the curve of 2 ms.
    #[inline]
    fn decoded_volume(
        &mut self,
        frame: u64,
        lead: f64,
        speed: f64,
        snap: TrackSnap,
        edge: Edge,
        rise: &[f32],
    ) -> (f32, bool) {
        let (part, missing) = edge.volume(lead, speed, snap);
        if snap.decoded != self.seen.decoded || snap.len != self.seen.len {
            let before = edge.volume(lead, speed, self.seen).0;
            if part > before {
                let volume = self.arrival.map_or(before, |a| a.volume(frame, before, rise));
                let change = if volume == 0.0 { 0.0 } else { f64::from(volume) - f64::from(self.decoded) };
                self.arrival =
                    Some(Arrival { at: frame, old: Loudness::new(frame, f64::from(volume), change, edge.stop_frames) });
            }
            self.seen = snap;
        }
        self.in_hole = snap.len.is_none() && part == 0.0;
        self.part = part;
        self.decoded = self.arrival.map_or(part, |a| a.volume(frame, part, rise));
        (self.decoded, missing)
    }

    /// The most forward place that sounds.
    fn lead(&self, frame: u64, moved: Moved, file_rate: u32, card_rate: u32) -> f64 {
        let behind = match self.blend {
            Some(b) if frame < b.end_frame() => b.old_behind.min(b.new_behind),
            _ => self.target_behind(),
        };
        self.place_minus(behind, frame, moved, file_rate, card_rate)
    }

    #[inline]
    pub fn target_behind(&self) -> u64 {
        match self.blend {
            Some(b) => b.new_behind,
            None => self.behind,
        }
    }

    pub fn finish_blend_if_done(&mut self, frame: u64) {
        if let Some(b) = self.blend
            && frame >= b.end_frame()
        {
            self.behind = b.new_behind;
            if b.rebase_on_end {
                self.base_behind = b.new_behind;
                self.lap = 0;
            } else if b.loop_id != 0 && b.loop_id == self.loop_id {
                self.lap = b.new_lap;
            }
            self.blend = None;
        }
    }

    /// True once the hand is off, the path rests, touch and release are over, and any touch fade-out ended.
    #[inline]
    fn rests(&self, path: &Path, own: &Bends) -> bool {
        !path.is_on() && path.is_resting() && own.is_empty() && self.fade_out.is_none()
    }

    /// Whether the deck can go on without the hand code. Only this code knows the volume of rule 64, so a deck that plays
    /// inside such a fall, or after an arrival in it, stays here until its volume is 1 or 0.
    #[inline]
    fn is_finished(&self, path: &Path, own: &Bends, frame: u64, rise: &[f32]) -> bool {
        self.rests(path, own) && (self.deck_line.speed == 0.0 || self.is_settled(frame, rise.len() as u64))
    }

    fn is_settled(&self, frame: u64, rise_frames: u64) -> bool {
        // A rise from silence is the same as after a start, so the deck can go on with it.
        let blends = self.arrival.is_some_and(|a| !a.old.is_silent() && frame.saturating_sub(a.at) < rise_frames);
        !blends && (self.part == 1.0 || self.in_hole)
    }

    /// Clamped track position belonging to `frame` for `Status::position` and `HistoryRing` (rules 32 and 63).
    pub fn position_at(&self, frame: u64, moved: Moved, file_rate: u32, card_rate: u32, len: Option<u64>) -> f64 {
        let raw = if let Some(b) = self.blend
            && frame < b.end_frame()
        {
            let new_pos = self.place_minus(b.new_behind, frame, moved, file_rate, card_rate);
            if b.guard_start.is_some_and(|start| new_pos < start as f64) {
                self.place_minus(b.old_behind, frame, moved, file_rate, card_rate)
            } else {
                new_pos
            }
        } else {
            self.place_minus(self.behind, frame, moved, file_rate, card_rate)
        };
        clamp_track_pos(raw, len)
    }
}

/// Clamps a raw track position to `[0, len]` (or `[0, MAX_FRAMES]` when length is unknown) per rule 63.
#[inline]
fn clamp_track_pos(raw: f64, len: Option<u64>) -> f64 {
    if !raw.is_finite() {
        return 0.0;
    }
    let hi = len.unwrap_or(MAX_FRAMES) as f64;
    raw.clamp(0.0, hi)
}

/// Where the sound falls before the part of a track that isn't decoded (rule 64).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Edge {
    /// Track frames for each output frame at normal speed.
    ratio: f64,
    /// `STOP_MS` in track frames, and in output frames.
    fade: f64,
    stop_frames: f64,
}

/// No filter of the engine needs more track frames after a place than this, times its step.
const EDGE_REACH: f64 = 78.0;

impl Edge {
    fn new(file_rate: u32, card_rate: u32) -> Edge {
        Edge {
            ratio: f64::from(file_rate) / f64::from(card_rate.max(1)),
            fade: frames_in(STOP_MS, file_rate) as f64,
            stop_frames: frames_in(STOP_MS, card_rate) as f64,
        }
    }

    /// How many track frames after a place the filter may need at `speed`. The filters themselves go in steps. This doesn't,
    /// so the volume never jumps when the speed changes.
    #[inline]
    fn reach(self, speed: f64) -> f64 {
        EDGE_REACH * at_least_one(speed.abs() * self.ratio) + 2.0
    }

    /// The volume at the place `lead`, and whether it is missing.
    #[inline]
    fn volume(self, lead: f64, speed: f64, snap: TrackSnap) -> (f32, bool) {
        if snap.len.is_some() || !lead.is_finite() || lead < 0.0 {
            return (1.0, false);
        }
        let limit = (snap.decoded as f64 - self.reach(speed)).max(0.0);
        if lead >= limit {
            return (0.0, lead < MAX_FRAMES as f64);
        }
        (soft((limit - lead) / (self.fade * at_least_one(speed.abs())).max(1.0)) as f32, false)
    }
}

/// The larger one of `x` and 1. Between 0.75 and 1.25 it goes over from one to the other without a corner, and is up to 4%
/// more.
#[inline]
fn at_least_one(x: f64) -> f64 {
    let t = (x - 0.75) * 2.0;
    if t <= 0.0 {
        1.0
    } else if t >= 1.0 {
        x
    } else {
        1.0 + 0.5 * t * t * t * t * (2.5 + t * (t - 3.0))
    }
}

impl Engine {
    /// Whether `Status::hand` is true (hand is on the wheel or track still follows it after release).
    pub(crate) fn is_hand_active(&self) -> bool {
        self.hand_mode.is_some_and(|hm| !hm.rests(&self.path, &self.own))
    }

    /// Current hand-mode position for `Engine::current_position` (rule 63).
    pub(crate) fn hand_position(&self) -> Option<f64> {
        let hm = self.hand_mode?;
        let loaded = self.track.as_ref()?;
        let moved = self.moved(self.path.peek());
        Some(hm.position_at(self.frame, moved, loaded.track.rate(), self.rate, self.known_len))
    }

    /// Current hand-mode speed for `Engine::current_speed`.
    pub(crate) fn hand_speed(&self) -> Option<f64> {
        let hm = self.hand_mode?;
        Some(hm.speed_at(self.frame, self.moved(self.path.peek())))
    }

    /// Adds the deck's own steps at `self.frame` to a place and speed of the path.
    #[inline]
    fn moved(&self, path: Step) -> Moved {
        let own = self.own.at(self.frame as f64);
        Moved { hand: path.place, own: own.place, speed: path.speed + own.speed }
    }

    /// Begins a step of the deck's own speed to `to` at `self.frame`: a touch or a release (rule 59).
    fn step_own_speed(&mut self, hm: &mut HandMode, to: f64, file_rate: u32) {
        if self.own.is_empty() {
            // During a move of the tempo, the speed reached counts.
            let reached = hm.deck_line.speed_at(self.frame);
            hm.deck_line.move_to(self.frame, reached, 0, file_rate, self.rate);
            hm.own_to = reached;
        }
        if to != hm.own_to {
            self.own.add(self.frame as f64, to - hm.own_to);
            hm.own_to = to;
        }
    }

    /// Puts the steps that are over at `self.frame` into the deck's line, and begins a move of the tempo that waited for
    /// the end of a release (rule 65).
    #[inline]
    fn settle_own(&mut self, file_rate: u32) {
        let now = self.frame;
        let Some(hm) = &mut self.hand_mode else {
            return;
        };
        while let Some((t, size)) = self.own.leave(now as f64) {
            // A step that is over has gone as far as if it had come at once, half its time later.
            let gone = ExactPos::from_f64(size)
                .mul(ExactPos::from_f64(now as f64 - t - 0.5 * self.own.span()))
                .mul(ExactPos::from_f64(f64::from(file_rate)))
                .div(ExactPos::from_f64(f64::from(self.rate.max(1))));
            let line = &mut hm.deck_line;
            line.anchor_pos = line.pos_exact_at(now, file_rate, self.rate).add(gone);
            line.anchor_frame = now;
            line.speed = if self.own.is_empty() { hm.own_to } else { line.speed + size };
        }
        let speed = 1.0 + self.tempo;
        if self.own.is_empty()
            && !hm.touch_on
            && !self.path.is_on()
            && matches!(self.state, State::Playing | State::Previewing)
            && hm.deck_line.target_speed() != speed
        {
            hm.deck_line.move_to(now, speed, self.tempo_frames, file_rate, self.rate);
        }
    }

    /// Applies due hand reports at `self.frame` and handles touch / release / exit transitions.
    pub(crate) fn sync_hand_at_frame(&mut self, snap: TrackSnap) {
        if self.hand_mode.is_none() && !self.path.next_report_at().is_some_and(|at| at <= self.frame) {
            return;
        }
        self.path.apply_due();
        self.follow_path(snap);
    }

    /// Rules 26 and 68: before the card changes, the reports still waiting up to `at` take effect now. `held` is the touch that
    /// was on before all of them.
    pub(crate) fn take_waiting_reports(&mut self, at: u64, held: Option<u64>, snap: TrackSnap) {
        self.path.take_waiting(at, held);
        self.follow_path(snap);
    }

    /// Begins, changes or ends `HandMode` after reports took effect.
    fn follow_path(&mut self, snap: TrackSnap) {
        if self.track.is_none() {
            // Without a track there is nothing to move; keep `path` drained.
            self.hand_mode = None;
            return;
        }

        if self.hand_mode.is_none() {
            if self.path.is_on() || !self.path.is_resting() {
                self.enter_hand_mode(snap);
            }
            return;
        }

        self.handle_hand_transitions(snap);
    }

    /// Enters `HandMode` at `self.frame` when a touch starts.
    ///
    /// Touch during something else (rules 59, 61, 64, 65, 69, 70):
    /// 1. During the 2 ms of a start: carry on from the sound's exact place at `frame`, keep the remaining
    ///    `rise_start` curve so the waveform never jumps, clear any pending start tempo, bring the speed to 0 (rule 59).
    /// 2. During the wait for the decoder (`StartWaiting`): enter at `start_pos` with speed 0; rule 64 handles undecoded audio.
    /// 3. During a fall (`self.falls` / `self.stretched_fall`): prior stop falls are untouched and keep adding to output.
    ///    An active underrun fall gives way to rule 64's position-based fade so pulling backward into decoded audio sounds.
    /// 4. During a blend of a loop (`head.blend`): keep `blend` running; both laps follow the hand until `b.end_frame()`.
    /// 5. During a move of the tempo (`head.line.ramp`): take the speed reached at `frame` and bring it to 0.
    /// 6. During a grain machine that gets ready (`self.preparing`): cancel and release the preparing slot immediately.
    /// 7. During a stretched voice or mode blend (`Stretched`, `ToStretched`, `ToDirect`, `ReenterNatural`, or `Natural`
    ///    when drifted from `head.line`): fade the outgoing voice to direct hand reading over `KEY_LOCK_BLEND_MS` (10 ms)
    ///    from the exact same place (rule 70).
    /// 8. During the way back of a late Exit: an Exit-return blend already in `head.blend` keeps going under the hand;
    ///    a queued `pending_exit` is dropped because no new blend starts under the hand (rule 69).
    /// 9. During the last release: already inside `HandMode`; the release goes on, and the step of the touch adds to it.
    fn enter_hand_mode(&mut self, snap: TrackSnap) {
        let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate()) else {
            return;
        };
        let now = self.frame;
        let path_origin = self.path.peek().place;
        self.ended_while_playing = None;

        // Case 6: discard any preparing grain machine before anything else.
        self.cancel_preparing();
        self.own.clear();
        // What the volume of rule 64 is now, with its change, for a sound that isn't at full volume or is silent.
        let mut old = None;

        let (
            deck_line,
            base_behind,
            lap,
            behind,
            loop_id,
            blend,
            rise_at,
            orig_start_at,
            orig_start_pos,
            start_heard_at,
            fade_out,
        ) = match self.state {
            State::Empty => return,
            State::Paused => {
                self.release_voice_slot();
                let line = Line {
                    start_at: now,
                    start_pos: self.position,
                    anchor_frame: now,
                    anchor_pos: ExactPos::from_f64(self.position),
                    speed: 0.0,
                    ramp: None,
                    exact_zero: false,
                };
                (line, 0, 0, 0, 0, None, None, None, self.position, 0, None)
            }
            State::Playing | State::Previewing => match self.playback {
                Playback::None => {
                    self.release_voice_slot();
                    let line = Line {
                        start_at: now,
                        start_pos: self.position,
                        anchor_frame: now,
                        anchor_pos: ExactPos::from_f64(self.position),
                        speed: 0.0,
                        ramp: None,
                        exact_zero: false,
                    };
                    (line, 0, 0, 0, 0, None, None, None, self.position, 0, None)
                }
                Playback::StartWaiting { start_pos } => {
                    // Case 2: waiting for decoder -> speed is 0 at `start_pos`.
                    self.release_voice_slot();
                    let line = Line {
                        start_at: now,
                        start_pos,
                        anchor_frame: now,
                        anchor_pos: ExactPos::from_f64(start_pos),
                        speed: 0.0,
                        ramp: None,
                        exact_zero: false,
                    };
                    old = Some((0.0, 0.0));
                    (line, 0, 0, 0, 0, None, None, Some(now), start_pos, now, None)
                }
                Playback::UnderrunSilent { mut head } => {
                    head.finish_blend_if_done(now);
                    self.release_voice_slot();
                    old = Some((0.0, 0.0));
                    let cur_pos = head.line.pos_exact_at(now, file_rate, self.rate);
                    let cur_speed = head.line.speed_at(now);
                    let line = Line {
                        start_at: now,
                        start_pos: cur_pos.to_f64(),
                        anchor_frame: now,
                        anchor_pos: cur_pos,
                        speed: cur_speed,
                        ramp: None,
                        exact_zero: false,
                    };
                    let active_blend = head.blend.filter(|b| now < b.end_frame());
                    let orig_at = (head.start_heard_at > 0).then_some(head.line.start_at);
                    (
                        line,
                        head.base_behind,
                        head.lap,
                        head.behind,
                        head.loop_id,
                        active_blend,
                        None,
                        orig_at,
                        head.line.start_pos,
                        head.start_heard_at,
                        None,
                    )
                }
                Playback::Sounding { mut head, rise_at, underrun_fall, underrun_line } => {
                    head.finish_blend_if_done(now);
                    old = Some(self.underrun_volume(underrun_fall));
                    let src_line = underrun_line.unwrap_or(head.line);
                    let cur_pos = src_line.pos_exact_at(now, file_rate, self.rate);
                    let cur_speed = src_line.speed_at(now);
                    let deck_line = Line {
                        start_at: now,
                        start_pos: cur_pos.to_f64(),
                        anchor_frame: now,
                        anchor_pos: cur_pos,
                        speed: cur_speed,
                        ramp: None,
                        exact_zero: false,
                    };

                    // Case 7: rule 70 10 ms fade from stretched/natural to direct on the same place. The voice that goes
                    // slows down along the same curve as the deck itself.
                    let mut line = deck_line;
                    line.bend_to(now, 0.0, self.touch_frames, file_rate, self.rate);
                    let voice = self.voice;
                    self.voice = VoiceMode::Direct;
                    let b_len = self.key_lock_blend_frames;
                    let fade_out = match voice {
                        VoiceMode::Direct => None,
                        VoiceMode::Natural { line: nat } if src_line.exact_zero && nat.exact_zero => None,
                        VoiceMode::Natural { line: nat } => (b_len > 0).then_some(HandFadeOut {
                            from: OutgoingVoice::Natural { line: nat },
                            line,
                            start_frame: now,
                            len: b_len,
                        }),
                        VoiceMode::Stretched { slot } => {
                            if b_len == 0 {
                                if let Some(pool) = &mut self.stretch_pool {
                                    pool.release(slot);
                                }
                                None
                            } else {
                                Some(HandFadeOut {
                                    from: OutgoingVoice::Stretched { slot },
                                    line,
                                    start_frame: now,
                                    len: b_len,
                                })
                            }
                        }
                        VoiceMode::ToStretched { from, slot, start_frame, len } => {
                            if b_len == 0 {
                                if let Some(pool) = &mut self.stretch_pool {
                                    pool.release(slot);
                                }
                                None
                            } else {
                                Some(HandFadeOut {
                                    from: OutgoingVoice::ToStretched { from, slot, start_frame, len },
                                    line,
                                    start_frame: now,
                                    len: b_len,
                                })
                            }
                        }
                        VoiceMode::ToDirect { from, start_frame, len } => {
                            if now >= start_frame.saturating_add(len as u64) {
                                if let Some(slot) = from.active_slot()
                                    && let Some(pool) = &mut self.stretch_pool
                                {
                                    pool.release(slot);
                                }
                                None
                            } else {
                                Some(HandFadeOut { from, line, start_frame, len })
                            }
                        }
                        VoiceMode::ReenterNatural { old_slot, natural_line, start_frame, len } => {
                            if b_len == 0 {
                                if let Some(pool) = &mut self.stretch_pool {
                                    pool.release(old_slot);
                                }
                                None
                            } else {
                                Some(HandFadeOut {
                                    from: OutgoingVoice::ReenterNatural { old_slot, natural_line, start_frame, len },
                                    line,
                                    start_frame: now,
                                    len: b_len,
                                })
                            }
                        }
                    };

                    // Case 1: keep `rise_at` only if we are still inside the 2 ms rise.
                    let kept_rise = (now < rise_at.saturating_add(self.start_frames)).then_some(rise_at);
                    // Cases 4 & 8: keep an already-running blend; drop any queued `pending_exit`.
                    let active_blend = head.blend.filter(|b| now < b.end_frame());
                    let orig_at = (head.start_heard_at > 0).then_some(head.line.start_at);
                    (
                        deck_line,
                        head.base_behind,
                        head.lap,
                        head.behind,
                        head.loop_id,
                        active_blend,
                        kept_rise,
                        orig_at,
                        head.line.start_pos,
                        head.start_heard_at,
                        fade_out,
                    )
                }
            },
        };

        let is_on = self.path.is_on();
        self.playback = Playback::None;
        let mut hm = HandMode {
            deck_line,
            own_to: deck_line.speed,
            path_origin,
            base_behind,
            lap,
            behind,
            loop_id,
            blend,
            rise_at,
            orig_start_at,
            orig_start_pos,
            start_heard_at,
            in_hole: false,
            seen: snap,
            arrival: None,
            part: 1.0,
            decoded: 1.0,
            loud: None,
            fade_out,
            touch_on: is_on,
            crossed_end_frame: None,
        };
        let moved = Moved { hand: path_origin, own: 0.0, speed: 0.0 };
        let edge = Edge::new(file_rate, self.rate);
        let part = edge.volume(hm.lead(now, moved, file_rate, self.rate), deck_line.speed_at(now), snap).0;
        hm.part = part;
        hm.in_hole = snap.len.is_none() && part == 0.0;
        if let Some((volume, change)) = old
            && volume as f32 != part
        {
            hm.arrival = Some(Arrival { at: now, old: Loudness::new(now, volume, change, edge.stop_frames) });
        }
        // If touch and release came at the very same frame, only the release counts.
        self.step_own_speed(&mut hm, self.speed_under_hand(is_on), file_rate);
        self.hand_mode = Some(hm);

        if !is_on {
            self.check_loop_at_hand_release(now, file_rate);
            if let Some(cur) = self.hand_mode
                && cur.is_finished(&self.path, &self.own, self.frame, &self.rise_start)
            {
                self.exit_hand_mode(snap);
            }
        }
    }

    /// The volume of a sound that may fall because the decoder is late (rule 24), and its change since the last frame.
    fn underrun_volume(&self, fall: Option<u64>) -> (f64, f64) {
        let Some(k) = fall.map(|since| usize::try_from(self.frame.saturating_sub(since)).unwrap_or(usize::MAX)) else {
            return (1.0, 0.0);
        };
        let volume = |k: usize| self.rise_stop.get(k).map_or(0.0, |gone| 1.0 - f64::from(*gone));
        let before = k.checked_sub(1).map_or(1.0, volume);
        (volume(k), volume(k) - before)
    }

    /// The speed that the deck itself goes to: 0 under a hand or paused, and else the tempo (rule 59).
    fn speed_under_hand(&self, is_on: bool) -> f64 {
        if !is_on && matches!(self.state, State::Playing | State::Previewing) { 1.0 + self.tempo } else { 0.0 }
    }

    /// Handles touch-release, retouch (case 9), fade-out end, and hand-mode exit at `self.frame`.
    fn handle_hand_transitions(&mut self, snap: TrackSnap) {
        let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate()) else {
            self.hand_mode = None;
            return;
        };
        let now = self.frame;
        self.settle_own(file_rate);
        let Some(mut hm) = self.hand_mode else {
            return;
        };

        hm.finish_blend_if_done(now);
        if let Some(fo) = hm.fade_out
            && now >= fo.start_frame.saturating_add(fo.len as u64)
        {
            if let Some(slot) = fo.from.active_slot()
                && let Some(pool) = &mut self.stretch_pool
            {
                pool.release(slot);
            }
            hm.fade_out = None;
        }

        self.hand_mode = Some(hm);
        self.follow_touch(file_rate);

        // Rule 69: no blend begins here. Once this is finished, the playing deck looks at its loop as always.
        if let Some(cur) = self.hand_mode
            && cur.is_finished(&self.path, &self.own, self.frame, &self.rise_start)
        {
            self.exit_hand_mode(snap);
        }
    }

    /// Begins a touch or a release if the hand came or went (rule 59).
    #[inline]
    fn follow_touch(&mut self, file_rate: u32) {
        let is_on = self.path.is_on();
        let Some(mut hm) = self.hand_mode else {
            return;
        };
        if hm.touch_on == is_on {
            return;
        }
        // Case 9 too: a touch during a release adds to it, so the speed never has a corner.
        hm.touch_on = is_on;
        self.step_own_speed(&mut hm, self.speed_under_hand(is_on), file_rate);
        self.hand_mode = Some(hm);
        if !is_on {
            self.check_loop_at_hand_release(self.frame, file_rate);
        }
    }

    /// Rule 69: checks the loop once at the release with the place where the hand let go, and resets laps to 0.
    fn check_loop_at_hand_release(&mut self, now: u64, file_rate: u32) {
        let Some(mut hm) = self.hand_mode else {
            return;
        };
        let moved = Moved { hand: self.path.hand_place(), ..self.moved(Step::default()) };
        let release_place = hm.place_minus(hm.target_behind(), now, moved, file_rate, self.rate);
        if let Some(lp) = self.looping {
            if release_place >= lp.end() {
                self.looping = None;
                self.mark = None;
                hm.loop_id = 0;
            } else {
                // Keep the loop and recount laps from 0 from the current voice.
                let target = hm.target_behind();
                hm.base_behind = target;
                hm.lap = 0;
                if hm.blend.is_none() {
                    hm.behind = target;
                }
                hm.loop_id = self.next_loop_id();
            }
        }
        self.hand_mode = Some(hm);
    }

    /// Leaves `HandMode` once the hand is off, the path rests, and the release is over (rules 63, 69, 70).
    fn exit_hand_mode(&mut self, snap: TrackSnap) {
        let Some(hm) = self.hand_mode.take() else {
            return;
        };
        if let Some(fo) = hm.fade_out
            && let Some(slot) = fo.from.active_slot()
            && let Some(pool) = &mut self.stretch_pool
        {
            pool.release(slot);
        }
        let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate()) else {
            self.state = State::Empty;
            self.playback = Playback::None;
            return;
        };
        let now = self.frame;
        let moved = self.moved(self.path.peek());
        let raw_exact = hm.raw_place_exact(now, moved, file_rate, self.rate);
        let target_behind = hm.target_behind();
        let voice_exact =
            if target_behind == 0 { raw_exact } else { raw_exact.sub(ExactPos::from_f64(target_behind as f64)) };
        let voice_pos = voice_exact.to_f64();

        match self.state {
            State::Empty => {
                self.playback = Playback::None;
            }
            State::Paused => {
                // Rule 63 & 37: before 0 goes to 0, past the end stands at the end (rule 19),
                // otherwise nearest whole frame inside, wrapped into any active loop.
                let paused_raw = hm.position_at(now, moved, file_rate, self.rate, None);
                let mut pos = if let Some(l) = snap.len
                    && paused_raw >= l as f64
                {
                    l
                } else {
                    round_pause_pos(paused_raw, snap.len)
                };
                if let Some(lp) = self.looping {
                    pos = wrap_paused_pos(pos, lp);
                }
                self.position = pos as f64;
                self.playback = Playback::None;
            }
            State::Playing | State::Previewing => {
                let line = Line {
                    start_at: hm.orig_start_at.unwrap_or_else(|| now.saturating_sub(self.start_frames)),
                    start_pos: if hm.orig_start_at.is_some() { hm.orig_start_pos } else { voice_pos },
                    anchor_frame: now,
                    anchor_pos: raw_exact,
                    speed: hm.deck_line.speed_at(now),
                    ramp: ramp_left(hm.deck_line, now, 1.0),
                    exact_zero: false,
                };
                let loop_id = if self.looping.is_some() {
                    if hm.loop_id != 0 { hm.loop_id } else { self.next_loop_id() }
                } else {
                    0
                };
                // `voice_since = now` keeps future rule 13 binary searches strictly after any non-monotonic hand movement.
                let head = Playhead {
                    line,
                    pending_start_tempo: None,
                    base_behind: hm.base_behind,
                    lap: hm.lap,
                    behind: hm.behind,
                    voice_since: now,
                    start_heard_at: hm.start_heard_at,
                    loop_id,
                    blend: hm.blend,
                    pending_exit: None,
                };
                let rise_at =
                    hm.arrival.map(|a| a.at).or(hm.rise_at).unwrap_or_else(|| now.saturating_sub(self.start_frames));

                // Rule 63, 29, 12 & 13: playing deck at or past the end finishes any active blend fall and pauses at `l`.
                if let Some(l) = snap.len
                    && self.looping.is_none()
                    && voice_pos >= l as f64
                {
                    if let Some(b) = hm.blend
                        && now < b.end_frame()
                    {
                        self.voice = VoiceMode::Direct;
                        if b.guard_start.is_none() {
                            self.begin_blend_fall(head, b.old_behind, b.start_frame, b.len, rise_at, None, None, l);
                        } else {
                            self.begin_chained_blend_fall(head, b, rise_at, None, None, l);
                        }
                    }
                    let was_previewing = self.state == State::Previewing;
                    let ended = (self.state == State::Playing)
                        .then_some(EndedInfo { end_frame: hm.crossed_end_frame.unwrap_or(now), head });
                    self.state = State::Paused;
                    self.position = l as f64;
                    self.playback = Playback::None;
                    self.cue_held_at_end = was_previewing;
                    self.ended_while_playing = ended;
                    return;
                }

                // Rule 24 & 64: if still in a hole of the decoder, hand off as silent so recovery waits and rises cleanly.
                let lead = hm.lead(now, moved, file_rate, self.rate);
                let volume = Edge::new(file_rate, self.rate).volume(lead, hm.speed_at(now, moved), snap).0;
                let still_in_hole = snap.len.is_none() && (hm.in_hole || volume == 0.0);
                if still_in_hole {
                    self.playback = Playback::UnderrunSilent { head };
                    self.voice = VoiceMode::Direct;
                    return;
                }

                // Hand off seamlessly to `Playback::Sounding` with exact `ExactPos` continuity (rule 58).
                self.playback = Playback::Sounding { head, rise_at, underrun_fall: None, underrun_line: None };

                // Rule 70: after release, read directly while a grain machine gets ready, then blend (rule 50).
                self.voice = VoiceMode::Direct;
                if self.key_lock && self.stretch_pool.is_some() {
                    if self.tempo == 0.0 && line.ramp.is_none() {
                        self.voice = VoiceMode::Natural { line: head.line };
                    } else {
                        self.start_preparing(self.looping, head.base_behind);
                    }
                }
            }
        }
    }

    /// Starts a 10 ms fall from the active hand sound at the exact place and speed it had (rules 5 and 68).
    pub(crate) fn begin_hand_fall(&mut self, snap: TrackSnap) {
        let Some(mut hm) = self.hand_mode.take() else {
            return;
        };
        let moved = self.moved(self.path.peek());
        self.own.clear();
        let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate()) else {
            if let Some(fo) = hm.fade_out
                && let Some(slot) = fo.from.active_slot()
                && let Some(pool) = &mut self.stretch_pool
            {
                pool.release(slot);
            }
            return;
        };
        let now = self.frame;
        let speed_now = hm.speed_at(now, moved);
        let raw_exact = hm.raw_place_exact(now, moved, file_rate, self.rate);
        let active_blend = hm.blend.filter(|b| now < b.end_frame());
        let behind = match active_blend {
            Some(b) => b.new_behind,
            None => hm.behind,
        };
        // Rule 64: a sound that is silent in an undecoded hole has 0 volume and must not start a fall.
        let lead = hm.lead(now, moved, file_rate, self.rate);
        let edge = Edge::new(file_rate, self.rate);
        let decoded = hm.decoded_volume(now, lead, speed_now, snap, edge, &self.rise_start).0;
        let vol_now = hand_volume(speed_now) * f64::from(decoded);
        // The volume goes on from here, with the change that it has now.
        let change = hm.loud.map_or(0.0, |last| vol_now - last);
        let gain = Loudness::new(now, vol_now, change, self.stop_frames as f64);
        let rise_at_u64 = hm.rise_at.unwrap_or_else(|| now.saturating_sub(self.start_frames));
        let stop_at_rise = hm.rise_at == Some(now);
        let fall_line = Line {
            start_at: rise_at_u64,
            start_pos: raw_exact.to_f64(),
            anchor_frame: now,
            anchor_pos: raw_exact,
            speed: speed_now,
            ramp: None,
            exact_zero: false,
        };

        let in_fade = hm.fade_out.filter(|fo| now < fo.start_frame.saturating_add(fo.len as u64));
        if let Some(fo) = hm.fade_out
            && in_fade.is_none()
            && let Some(slot) = fo.from.active_slot()
            && let Some(pool) = &mut self.stretch_pool
        {
            pool.release(slot);
        }

        if stop_at_rise {
            // The sound would only begin at this frame, so there is nothing that could fall.
            if let Some(slot) = in_fade.and_then(|fo| fo.from.active_slot())
                && let Some(pool) = &mut self.stretch_pool
            {
                pool.release(slot);
            }
            return;
        }

        // During the blend of a touch, all voices fall from the volume of the hand (rules 61 and 70).
        let direct = Fall {
            line: fall_line,
            behind,
            blend: active_blend,
            weight: None,
            fade: in_fade.map(|fo| BlendWeight::FadeIn { start: fo.start_frame, len: fo.len }),
            gain,
            hand: true,
            blend_fall: None,
            rise_at: hm.rise_at,
            underrun_fall: None,
            stop_at: Some(now),
            end: now.saturating_add(self.stop_frames as u64),
            leaving: false,
        };
        let mut falls = [Some(direct), None];
        if let Some(fo) = in_fade {
            let fade = Some(BlendWeight::FadeOut { start: fo.start_frame, len: fo.len });
            // The voice that goes can itself be a blend of two (rule 50): a direct one and a stretched one.
            let (other, stretched) = match fo.from {
                OutgoingVoice::Natural { line } => (Some((line, None)), None),
                OutgoingVoice::Stretched { slot } => (None, Some((slot, None))),
                OutgoingVoice::ToStretched { from, slot, start_frame: start, len } => {
                    let line = match from {
                        BaseVoice::Direct => fo.line,
                        BaseVoice::Natural { line } => line,
                    };
                    let goes = Some(BlendWeight::FadeOut { start, len });
                    (Some((line, goes)), Some((slot, Some(BlendWeight::FadeIn { start, len }))))
                }
                OutgoingVoice::ReenterNatural { old_slot, natural_line, start_frame: start, len } => {
                    let comes = Some(BlendWeight::FadeIn { start, len });
                    (Some((natural_line, comes)), Some((old_slot, Some(BlendWeight::FadeOut { start, len }))))
                }
            };
            if let Some((line, weight)) = other {
                // It goes on straight ahead, so it can come to the end of the track (rule 8).
                let last = active_blend.map_or(behind, |b| b.old_behind.max(b.new_behind));
                let frames = snap.len.map_or(self.stop_frames, |len| {
                    line.frames_until_end(last, now, self.start_frames, file_rate, self.rate, len, self.stop_frames)
                });
                let end = now.saturating_add(frames as u64);
                falls[1] = (frames > 0).then_some(Fall { line, weight, fade, hand: false, end, ..direct });
            }
            if let Some((slot, weight)) = stretched {
                let frames = self.stop_frames;
                self.push_stretched_fall(slot, fo.line, weight, None, Some(now), rise_at_u64, None, frames);
                if let Some(fall) = &mut self.stretched_fall {
                    fall.gain = gain;
                    fall.fade = fade;
                }
            }
        }
        if vol_now == 0.0 {
            return;
        }
        for fall in falls.into_iter().flatten() {
            let mut ctx = FallCtx {
                frame: now,
                rate: self.rate,
                start_frames: self.start_frames,
                rise_start: &self.rise_start,
                rise_stop: &self.rise_stop,
                track: self.track.as_ref(),
                sinc: &self.sinc,
                read_scratch: &mut self.read_scratch,
                blend_scratch: &mut self.blend_scratch,
            };
            self.falls.push(fall, &mut ctx);
        }
    }

    /// Forgets the hand on `Press::Load` (rule 68).
    pub(crate) fn forget_hand_on_load(&mut self, snap: TrackSnap, with_fall: bool) {
        if self.hand_mode.is_some() {
            if with_fall {
                self.begin_hand_fall(snap);
            } else if let Some(hm) = self.hand_mode.take()
                && let Some(fo) = hm.fade_out
                && let Some(slot) = fo.from.active_slot()
                && let Some(pool) = &mut self.stretch_pool
            {
                pool.release(slot);
            }
        }
        self.path.forget();
    }

    /// Handles presses while `self.hand_mode.is_some()` (rules 65 to 67, and presses during the post-release tail).
    /// Returns `true` if handled here, or `false` if the caller should run the standard `apply_press` path (e.g. `Load`).
    pub(crate) fn apply_press_in_hand_mode(
        &mut self,
        press: &Press,
        heard: u64,
        snap: TrackSnap,
        with_fall: bool,
    ) -> bool {
        if self.hand_mode.is_none() {
            return false;
        }
        if matches!(press, Press::Load(_) | Press::Quantize(_)) {
            return false;
        }

        let on = self.path.is_on();
        let heard_pos_raw = || -> f64 {
            if let Some(hm) = self.hand_mode
                && heard < hm.start_heard_at
            {
                return hm.orig_start_pos;
            }
            if heard == self.frame { self.hand_position().unwrap_or(0.0) } else { self.history.get(heard).pos }
        };

        // Rules 13 and 27: at the end of the track, Play and Loop in do nothing on a paused deck.
        let paused_at_end = self.state == State::Paused
            && self.looping.is_none()
            && snap.len.is_some_and(|len| self.hand_position().is_some_and(|place| place >= len as f64));

        match *press {
            Press::Play => {
                // Under the hand, what counts is where the deck is at the release.
                if heard < self.ignore_before || snap.len == Some(0) || (paused_at_end && !on) {
                    return true;
                }
                if on {
                    // Rule 65: changes only what happens at the release; Pause does not move position.
                    match self.state {
                        State::Playing => self.state = State::Paused,
                        State::Previewing => self.state = State::Playing,
                        State::Paused if !self.cue_held_at_end => self.state = State::Playing,
                        State::Paused | State::Empty => {}
                    }
                } else {
                    // Press arrived after the hand already released.
                    match self.state {
                        State::Playing => {
                            let new_pos = round_pause_pos(heard_pos_raw(), snap.len);
                            if with_fall {
                                self.begin_hand_fall(snap);
                            } else {
                                self.drop_hand_mode_silent();
                            }
                            self.path.forget();
                            let wrapped = match self.looping {
                                Some(lp) => crate::loops::wrap_paused_pos(new_pos, lp),
                                None => new_pos,
                            };
                            self.state = State::Paused;
                            self.position = wrapped as f64;
                            self.playback = Playback::None;
                            self.ended_while_playing = None;
                        }
                        State::Previewing => {
                            self.state = State::Playing;
                        }
                        State::Paused if !self.cue_held_at_end => {
                            self.state = State::Playing;
                            if let (Some(mut hm), Some(file_rate)) =
                                (self.hand_mode, self.track.as_ref().map(|l| l.track.rate()))
                            {
                                self.step_own_speed(&mut hm, 1.0 + self.tempo, file_rate);
                                self.hand_mode = Some(hm);
                            }
                        }
                        State::Paused | State::Empty => {}
                    }
                }
                true
            }
            Press::CueDown => {
                if heard < self.ignore_before {
                    return true;
                }
                if on {
                    if matches!(self.state, State::Empty | State::Previewing) {
                        return true;
                    }
                    // Rule 66: sets cue point at the place that was heard (rules 17 and 18); track stays under hand.
                    // Outside the track counts as the nearest frame inside, and then quantize looks for a beat.
                    let raw = heard_pos_raw();
                    let mut new_cue = round_pause_pos(raw, snap.len);
                    if self.quantize
                        && let Some(loaded) = &self.track
                        && let Some(beat) = loaded.beats.nearest(new_cue as f64, snap.len)
                    {
                        new_cue = beat.round().clamp(0.0, (MAX_FRAMES - 1) as f64) as u64;
                        if let Some(l) = snap.len
                            && l > 0
                        {
                            new_cue = new_cue.min(l - 1);
                        }
                    }
                    self.cue = new_cue;
                    self.cue_held_at_end = false;
                } else {
                    // After release: normal Cue behavior, falling from the active hand sound (rules 5, 19 and 63).
                    let cur_pos = self.hand_position().unwrap_or(0.0);
                    match self.state {
                        State::Playing => {
                            if with_fall {
                                self.begin_hand_fall(snap);
                            } else {
                                self.drop_hand_mode_silent();
                            }
                            self.path.forget();
                            self.state = State::Paused;
                            self.position = self.cue as f64;
                            self.playback = Playback::None;
                            self.ended_while_playing = None;
                            self.check_loop_at_cue();
                        }
                        State::Paused => {
                            if with_fall {
                                self.begin_hand_fall(snap);
                            } else {
                                self.drop_hand_mode_silent();
                            }
                            self.path.forget();
                            self.position = if let Some(l) = snap.len
                                && cur_pos >= l as f64
                            {
                                l as f64
                            } else {
                                round_pause_pos(cur_pos, snap.len) as f64
                            };
                            return false;
                        }
                        State::Empty | State::Previewing => {}
                    }
                }
                true
            }
            Press::CueUp => {
                if on {
                    // Rule 66: if Cue was already held when the hand came, its release makes the deck paused.
                    if self.state == State::Previewing {
                        self.state = State::Paused;
                    }
                    self.cue_held_at_end = false;
                } else if self.state == State::Previewing {
                    if with_fall {
                        self.begin_hand_fall(snap);
                    } else {
                        self.drop_hand_mode_silent();
                    }
                    self.path.forget();
                    self.state = State::Paused;
                    self.position = self.cue as f64;
                    self.playback = Playback::None;
                    self.ended_while_playing = None;
                    self.check_loop_at_cue();
                } else if self.cue_held_at_end {
                    if with_fall {
                        self.begin_hand_fall(snap);
                    } else {
                        self.drop_hand_mode_silent();
                    }
                    self.path.forget();
                    self.position = self.cue as f64;
                    self.cue_held_at_end = false;
                    self.check_loop_at_cue();
                }
                true
            }
            Press::LoopIn => {
                if heard < self.ignore_before || self.looping.is_some() || paused_at_end || snap.len == Some(0) {
                    return true;
                }
                let Some(loaded) = &self.track else {
                    return true;
                };
                // Rule 67: uses the place that was heard and never moves the track under the hand.
                let place = round_pause_pos(heard_pos_raw(), snap.len);
                let (start, exact) = if self.quantize
                    && let Some(beat) = loaded.beats.nearest(place as f64, snap.len)
                {
                    let mut whole = beat.round().clamp(0.0, (MAX_FRAMES - 1) as f64) as u64;
                    if let Some(l) = snap.len
                        && l > 0
                    {
                        whole = whole.min(l - 1);
                    }
                    (whole, beat)
                } else {
                    (place, place as f64)
                };
                self.mark = Some(Mark { start, exact });
                self.cue = start;
                true
            }
            Press::LoopOut => {
                if heard < self.ignore_before || self.looping.is_some() {
                    return true;
                }
                let (Some(mark), Some(loaded)) = (self.mark, &self.track) else {
                    return true;
                };
                let file_rate = loaded.track.rate();
                let place = round_pause_pos(heard_pos_raw(), snap.len) as f64;
                let end_exact = if self.quantize {
                    nearest_beat_inclusive(&loaded.beats, place, snap.len).unwrap_or(place)
                } else {
                    place
                };
                let mut length = end_exact - mark.exact;
                if self.quantize
                    && let Some(gap) = one_beat_gap(&loaded.beats, mark.exact, snap.len)
                {
                    length = length.max(gap);
                }
                let max_end = snap.len.unwrap_or(MAX_FRAMES) as f64;
                length = length.min(max_end - mark.start as f64);
                if !length.is_finite() || length < min_loop_frames(file_rate) {
                    return true;
                }
                // Rule 67 & 69: turn loop on without moving the track under the hand.
                self.looping = Some(Loop { start: mark.start, length });
                self.mark = None;
                if !on {
                    let id = self.next_loop_id();
                    if let Some(hm) = &mut self.hand_mode {
                        let target = hm.target_behind();
                        hm.base_behind = target;
                        hm.lap = 0;
                        if hm.blend.is_none() {
                            hm.behind = target;
                        }
                        hm.loop_id = id;
                    }
                }
                true
            }
            Press::LoopExit => {
                if heard < self.ignore_before {
                    return true;
                }
                // Rule 67: forgets loop and mark without moving the track under the hand.
                self.mark = None;
                self.looping = None;
                if let Some(hm) = &mut self.hand_mode {
                    hm.loop_id = 0;
                }
                true
            }
            Press::Tempo(raw) => {
                if raw.is_nan() {
                    return true;
                }
                let clamped = raw.clamp(-TEMPO_MAX, TEMPO_MAX);
                self.tempo = if clamped == 0.0 { 0.0 } else { clamped };
                // Rule 65: counts from the release, and `settle_own` begins it once the release is over. After that, each
                // press begins a new line, also one with the same tempo (rule 41).
                if let (Some(hm), Some(loaded)) = (&mut self.hand_mode, &self.track)
                    && !on
                    && !hm.touch_on
                    && self.own.is_empty()
                    && matches!(self.state, State::Playing | State::Previewing)
                {
                    let rate = loaded.track.rate();
                    hm.deck_line.move_to(self.frame, 1.0 + self.tempo, self.tempo_frames, rate, self.rate);
                }
                true
            }
            Press::KeyLock(kl) => {
                // Rule 65 & 70: key lock is off under the hand and counts from the release.
                self.key_lock = kl;
                true
            }
            Press::Load(_) | Press::Quantize(_) => false,
            // Step 5 fills these in (rules 71 to 94).
            Press::LoopBeats(_)
            | Press::LoopHalve
            | Press::LoopDouble
            | Press::Jump(_)
            | Press::Bend(_)
            | Press::Slip(_) => false,
        }
    }

    fn drop_hand_mode_silent(&mut self) {
        self.own.clear();
        if let Some(hm) = self.hand_mode.take()
            && let Some(fo) = hm.fade_out
            && let Some(slot) = fo.from.active_slot()
            && let Some(pool) = &mut self.stretch_pool
        {
            pool.release(slot);
        }
    }

    /// Converts `Path` and `HandMode` across a sound card rate change (rules 26 and 68).
    /// Returns `true` if the deck remains in `HandMode` (so `set_rate` must not call `begin_start`).
    pub(crate) fn set_rate_hand(&mut self, old_rate: u32, new_rate: u32, snap: TrackSnap) -> bool {
        self.path.set_rate(new_rate);

        let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate()) else {
            self.hand_mode = None;
            self.own = new_own(self.touch_frames);
            return false;
        };
        let now = self.frame;

        if let Some(mut hm) = self.hand_mode {
            // Convert `deck_line` to the new card rate around `now`, drop blends and fade-outs (rules 26 and 38).
            // Touch and release go on, each as far on its way as it was. Their time is a whole number of frames on both
            // cards, so what they have gone by now can differ a little. The line takes the difference: no jump.
            let track_frames = |own: &Bends, rate: u32| {
                ExactPos::from_f64(own.at(now as f64).place * f64::from(file_rate) / f64::from(rate))
            };
            let own_before = track_frames(&self.own, old_rate);
            self.own = self.own.with_span(
                now as f64,
                now as f64,
                self.touch_frames.max(1) as f64,
                own_room(self.touch_frames),
            );
            let pos_now = hm
                .deck_line
                .pos_exact_at(now, file_rate, old_rate)
                .add(own_before)
                .sub(track_frames(&self.own, new_rate));
            let speed_now = hm.deck_line.speed_at(now);
            let new_ramp = ramp_left(hm.deck_line, now, f64::from(new_rate) / f64::from(old_rate));
            hm.deck_line = Line {
                start_at: now.saturating_sub(self.start_frames),
                start_pos: pos_now.to_f64(),
                anchor_frame: now,
                anchor_pos: pos_now,
                speed: speed_now,
                ramp: new_ramp,
                exact_zero: false,
            };
            hm.behind = hm.target_behind();
            hm.base_behind = hm.behind;
            hm.lap = 0;
            hm.blend = None;
            hm.fade_out = None;
            hm.rise_at = None;
            hm.arrival = None;
            hm.loud = None;
            hm.orig_start_at = None;
            hm.start_heard_at = 0;
            self.hand_mode = Some(hm);
            self.handle_hand_transitions(snap);
            return self.hand_mode.is_some();
        }

        self.own = new_own(self.touch_frames);
        false
    }

    /// Whether a blend, a fade or the hand itself is over at `f`.
    #[inline]
    fn needs_transition(&self, f: u64) -> bool {
        self.hand_mode.is_none_or(|cur| {
            cur.blend.is_some_and(|b| f >= b.end_frame())
                || cur.fade_out.is_some_and(|fo| f >= fo.start_frame.saturating_add(fo.len as u64))
                || cur.is_finished(&self.path, &self.own, self.frame, &self.rise_start)
        })
    }

    /// The volume at the output frame `f`, without the rise of a start (rules 61 and 64). `lead` is the most forward place
    /// that sounds.
    #[inline]
    fn hand_loudness(&mut self, f: u64, lead: f64, speed: f64, snap: TrackSnap, edge: Edge) -> f32 {
        let Some(hm) = &mut self.hand_mode else {
            return 0.0;
        };
        let (decoded, missing) = hm.decoded_volume(f, lead, speed, snap, edge, &self.rise_start);
        if missing {
            self.missing = self.missing.saturating_add(1);
        }
        let loud = hand_volume(speed);
        hm.loud = Some(loud * f64::from(decoded));
        loud as f32 * decoded
    }

    /// Renders a press-free segment while `self.hand_mode.is_some()`.
    /// Stops early if `HandMode` finishes mid-segment so the caller renders the rest normally.
    pub(crate) fn render_hand_segment(&mut self, out: &mut [Frame], snap: TrackSnap) -> usize {
        let total = out.len();
        let mut done = 0usize;
        // Fixed upper bound: at most `total` frames plus state transitions.
        let max_iters = total.saturating_add(HAND_ROOM).saturating_add(8);
        for _ in 0..max_iters {
            if done >= total || self.hand_mode.is_none() {
                break;
            }
            let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate()) else {
                self.hand_mode = None;
                break;
            };
            let rem = (total - done).min(HAND_CHUNK);
            let chunk_start = self.frame;

            let Some(hm0) = self.hand_mode else {
                break;
            };
            let active_blend = hm0.blend;
            let active_fade = hm0.fade_out;
            let rate_ratio = f64::from(file_rate) / f64::from(self.rate.max(1));
            let edge = Edge::new(file_rate, self.rate);

            let mut pts_a = [ReadPoint { pos: -1.0, step: 0.0 }; HAND_CHUNK];
            let mut pts_b = [ReadPoint { pos: -1.0, step: 0.0 }; HAND_CHUNK];
            let mut gains = [0.0_f32; HAND_CHUNK];
            let mut count = 0usize;

            for i in 0..rem {
                let f = chunk_start.saturating_add(i as u64);
                // The end of a blend, of a fade or of the hand can't be read together with the frames before it. It comes
                // before a report at the same frame, as at the end of a block: so a new touch on the first frame of rest
                // finds the same deck at every block size.
                self.frame = f;
                self.settle_own(file_rate);
                if i > 0 && self.needs_transition(f) {
                    break;
                }
                // A touch or a release changes nothing for the frames before it.
                self.path.apply_due();
                self.follow_touch(file_rate);
                let need_transition = self.needs_transition(f);
                if need_transition {
                    if i > 0 {
                        // Flush frames `0..i` before mutating blend / fade / hand state.
                        break;
                    }
                    self.handle_hand_transitions(snap);
                    if self.hand_mode.is_none() {
                        break;
                    }
                    // If blend or fade changed at `i == 0`, restart the chunk with the updated snapshot.
                    let cur = self.hand_mode;
                    let blend_changed = cur.and_then(|c| c.blend).map(|b| (b.start_frame, b.len))
                        != active_blend.map(|b| (b.start_frame, b.len));
                    let fade_changed = cur.and_then(|c| c.fade_out).map(|fo| (fo.start_frame, fo.len))
                        != active_fade.map(|fo| (fo.start_frame, fo.len));
                    if blend_changed || fade_changed {
                        break;
                    }
                }

                let Some(cur) = self.hand_mode else {
                    break;
                };
                let step = self.path.next();
                let moved = self.moved(step);
                let speed = cur.speed_at(f, moved);
                let filter_step = speed.abs().min(HAND_FILTER) * rate_ratio;
                let heard_pos = cur.position_at(f, moved, file_rate, self.rate, snap.len);
                self.history.set(f, HeardFrame { pos: heard_pos, loop_id: 0, lap: 0 });
                if let Some(l) = snap.len
                    && let Some(hm_mut) = &mut self.hand_mode
                {
                    if heard_pos < l as f64 {
                        hm_mut.crossed_end_frame = None;
                    } else if hm_mut.crossed_end_frame.is_none() {
                        hm_mut.crossed_end_frame = Some(f);
                    }
                }

                // Compute per-voice read points and rule 63 / 64 gains.
                let mut frame_gain;
                if let Some(b) = active_blend {
                    let pos_a = cur.place_minus(b.old_behind, f, moved, file_rate, self.rate);
                    let pos_b = cur.place_minus(b.new_behind, f, moved, file_rate, self.rate);
                    let in_a = in_track_bounds(pos_a, snap.len);
                    let in_b = in_track_bounds(pos_b, snap.len);
                    let lead = pos_a.max(pos_b);
                    frame_gain = self.hand_loudness(f, lead, speed, snap, edge);
                    if frame_gain > 0.0 && speed.abs() < HAND_SILENT {
                        if let Some(pa) = pts_a.get_mut(i) {
                            *pa = if in_a {
                                ReadPoint { pos: pos_a, step: filter_step }
                            } else {
                                ReadPoint { pos: -1.0, step: 0.0 }
                            };
                        }
                        if let Some(pb) = pts_b.get_mut(i) {
                            *pb = if in_b {
                                ReadPoint { pos: pos_b, step: filter_step }
                            } else {
                                ReadPoint { pos: -1.0, step: 0.0 }
                            };
                        }
                    }
                } else {
                    let pos = cur.place_minus(cur.behind, f, moved, file_rate, self.rate);
                    let in_bounds = in_track_bounds(pos, snap.len);
                    frame_gain = self.hand_loudness(f, pos, speed, snap, edge);
                    if frame_gain > 0.0
                        && in_bounds
                        && speed.abs() < HAND_SILENT
                        && let Some(pa) = pts_a.get_mut(i)
                    {
                        *pa = ReadPoint { pos, step: filter_step };
                    }
                }

                // Keep any running 2 ms start rise.
                if let Some(r_at) = cur.rise_at {
                    let risen = usize::try_from(f.saturating_sub(r_at)).unwrap_or(usize::MAX);
                    if let Some(&r_gain) = self.rise_start.get(risen) {
                        frame_gain *= r_gain;
                    }
                }
                if let Some(g) = gains.get_mut(i)
                    && frame_gain >= LOWEST_GAIN
                {
                    *g = frame_gain;
                }
                count += 1;
            }

            // Restore `self.frame` to `chunk_start` for `add_falls` and fade-out rendering, then advance by `count`.
            self.frame = chunk_start;
            if count == 0 {
                continue;
            }

            if let (Some(dst), Some(pa), Some(g_slice)) =
                (out.get_mut(done..done + count), pts_a.get(..count), gains.get(..count))
            {
                if let Some(loaded) = &self.track {
                    if let Some(b) = active_blend {
                        self.sinc.read_hand(&loaded.track, pa, self.rate, dst, &mut self.read_scratch);
                        if let (Some(pb), Some(new_buf)) = (pts_b.get(..count), self.blend_scratch.get_mut(..count)) {
                            self.sinc.read_hand(&loaded.track, pb, self.rate, new_buf, &mut self.read_scratch);
                            let idx0 = usize::try_from(chunk_start.saturating_sub(b.start_frame)).unwrap_or(usize::MAX);
                            for (i, ((old, new), &g)) in
                                dst.iter_mut().zip(new_buf.iter()).zip(g_slice.iter()).enumerate()
                            {
                                let [g_old, g_new] = blend_at(idx0.saturating_add(i), b.len);
                                old[0] = (old[0] * g_old + new[0] * g_new) * g;
                                old[1] = (old[1] * g_old + new[1] * g_new) * g;
                            }
                        }
                    } else {
                        self.sinc.read_hand(&loaded.track, pa, self.rate, dst, &mut self.read_scratch);
                        for (sample, &g) in dst.iter_mut().zip(g_slice.iter()) {
                            sample[0] *= g;
                            sample[1] *= g;
                        }
                    }
                } else {
                    dst.fill(SILENCE);
                }

                // Rule 70: blend outgoing stretched/natural voice into direct hand reading over 10 ms.
                if let Some(fo) = active_fade {
                    let mut out_buf = [SILENCE; BLEND_CHUNK];
                    if let Some(fo_slice) = out_buf.get_mut(..count) {
                        let fake_head = Playhead {
                            line: fo.line,
                            pending_start_tempo: None,
                            base_behind: hm0.base_behind,
                            lap: hm0.lap,
                            behind: hm0.behind,
                            voice_since: chunk_start,
                            start_heard_at: 0,
                            loop_id: hm0.loop_id,
                            blend: active_blend,
                            pending_exit: None,
                        };
                        match fo.from {
                            OutgoingVoice::Natural { line } => {
                                self.render_direct_raw(fake_head, line, chunk_start, fo_slice);
                            }
                            OutgoingVoice::Stretched { slot } => {
                                self.render_slot_raw(slot, fo.line, chunk_start, fo_slice);
                            }
                            OutgoingVoice::ToStretched { from, slot, start_frame, len } => {
                                self.render_to_stretched_raw(
                                    fake_head,
                                    fo.line,
                                    from,
                                    slot,
                                    start_frame,
                                    len,
                                    chunk_start,
                                    fo_slice,
                                );
                            }
                            OutgoingVoice::ReenterNatural { old_slot, natural_line, start_frame, len } => {
                                self.render_reenter_natural_raw(
                                    fake_head,
                                    fo.line,
                                    old_slot,
                                    natural_line,
                                    start_frame,
                                    len,
                                    chunk_start,
                                    fo_slice,
                                );
                            }
                        }
                        let idx0 = usize::try_from(chunk_start.saturating_sub(fo.start_frame)).unwrap_or(usize::MAX);
                        // Both sounds are on the same place, so both have the volume of the hand there.
                        for (i, ((dir, old), &g)) in dst.iter_mut().zip(fo_slice.iter()).zip(g_slice).enumerate() {
                            let [g_old, g_new] = blend_at(idx0.saturating_add(i), fo.len);
                            dir[0] = old[0] * g_old * g + dir[0] * g_new;
                            dir[1] = old[1] * g_old * g + dir[1] * g_new;
                        }
                    }
                }

                self.add_falls(dst);
            }

            self.frame = chunk_start.saturating_add(count as u64);
            done += count;

            // Check end-of-chunk transitions immediately so `status()` is block-size invariant.
            self.handle_hand_transitions(snap);
        }
        done
    }
}

/// What is left at `now` of a move of the tempo, on a card with `scale` times as many frames.
fn ramp_left(line: Line, now: u64, scale: f64) -> Option<SpeedRamp> {
    let ramp = line.ramp?;
    let left = line.anchor_frame.saturating_add(ramp.len).saturating_sub(now);
    let len = (left as f64 * scale).round().max(1.0) as u64;
    (left > 0).then_some(SpeedRamp { target: ramp.target, len, soft: false })
}

/// The deck's own steps under a hand: none yet. All memory is reserved here.
pub(crate) fn new_own(touch_frames: u64) -> Bends {
    Bends::new(touch_frames.max(1) as f64, own_room(touch_frames))
}

/// Room for a touch or a release at each frame, and some presses of Play.
fn own_room(touch_frames: u64) -> usize {
    usize::try_from(touch_frames).unwrap_or(0).saturating_add(256)
}

#[inline]
fn in_track_bounds(pos: f64, len: Option<u64>) -> bool {
    if !pos.is_finite() || pos < 0.0 {
        return false;
    }
    match len {
        Some(l) => pos < l as f64,
        None => pos < MAX_FRAMES as f64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Beats, Deck, Hand, KEY_LOCK_BLEND_MS, KEY_LOCK_READY_MS, Loaded, Press, RELEASE_MS, Stamped, Stretch, TOUCH_MS,
        Track, Wheel, soft,
    };
    use std::f64::consts::TAU;
    use std::sync::Arc;

    fn loaded_frames(rate: u32, frames: &[Frame], beats: Beats) -> Loaded {
        Loaded { track: Track::from_frames(rate, frames), beats: Arc::new(beats) }
    }

    fn stamp(at: u64, heard: u64, press: Press) -> Stamped {
        Stamped { press, at, heard }
    }

    fn sine_track(rate: u32, secs: f64, freq: f64, amp: f32) -> Vec<Frame> {
        let len = (f64::from(rate) * secs).round() as usize;
        (0..len)
            .map(|i| {
                let v = amp * (TAU * freq * i as f64 / f64::from(rate)).sin() as f32;
                [v, v]
            })
            .collect()
    }

    fn low_notes_track(rate: u32, secs: f64) -> Vec<Frame> {
        let len = (f64::from(rate) * secs).round() as usize;
        (0..len)
            .map(|i| {
                let t = i as f64 / f64::from(rate);
                let v = (0.5 * (TAU * 110.0 * t).sin() + 0.5 * (TAU * 220.0 * t).sin()) as f32;
                [v, v]
            })
            .collect()
    }

    /// Minimal pass-through Stretch machine for testing key-lock hand transitions (rule 70).
    struct StubStretch;
    impl Stretch for StubStretch {
        fn hop(&self) -> usize {
            64
        }
        fn reach(&self) -> usize {
            128
        }
        fn behind(&self) -> usize {
            64
        }
        fn lead(&self) -> usize {
            2
        }
        fn begin(&mut self) {}
        fn grain(&mut self, input: &[Frame], _moved: usize, out: &mut [Frame]) {
            let mid = input.len() / 2;
            for (i, dst) in out.iter_mut().enumerate() {
                *dst = input.get(mid.saturating_sub(32) + i).copied().unwrap_or(SILENCE);
            }
        }
    }

    fn make_stub(_rate: u32) -> Box<dyn Stretch> {
        Box::new(StubStretch)
    }

    /// Linear-phase Kaiser-windowed high-pass FIR filter (transition 2200..3000 Hz, >120 dB stopband)
    /// for measuring clicks above 3 kHz on low-note tracks.
    fn highpass_peak_db(sound: &[Frame], rate: u32) -> f64 {
        let half = 128usize;
        let taps = 2 * half + 1;
        if sound.len() <= taps + 16 {
            return -200.0;
        }
        let fc = 2600.0 / f64::from(rate);
        let beta = 11.0_f64;
        let i0 = |x: f64| -> f64 {
            let mut sum = 1.0;
            let mut term = 1.0;
            let half_x = x * 0.5;
            for k in 1..=25 {
                term *= (half_x / f64::from(k)) * (half_x / f64::from(k));
                sum += term;
            }
            sum
        };
        let inv_i0 = 1.0 / i0(beta);
        let mut h = vec![0.0_f64; taps];
        let mut lp_sum = 0.0;
        for (i, slot) in h.iter_mut().enumerate() {
            let n = i as isize - half as isize;
            let r = n as f64 / half as f64;
            let win = i0(beta * (1.0 - r * r).max(0.0).sqrt()) * inv_i0;
            let lp = if n == 0 {
                2.0 * fc
            } else {
                let x = std::f64::consts::PI * n as f64;
                (2.0 * fc * x).sin() / x
            };
            *slot = lp * win;
            lp_sum += *slot;
        }
        // Spectral inversion: high-pass = delta - normalized low-pass.
        for slot in &mut h {
            *slot = -(*slot / lp_sum);
        }
        h[half] += 1.0;

        let mut peak = 0.0_f64;
        for i in half..(sound.len() - half) {
            let mut acc_l = 0.0_f64;
            let mut acc_r = 0.0_f64;
            for k in 0..taps {
                let f = sound[i + k - half];
                acc_l += f64::from(f[0]) * h[k];
                acc_r += f64::from(f[1]) * h[k];
            }
            peak = peak.max(acc_l.abs()).max(acc_r.abs());
        }
        if peak <= 1e-12 { -240.0 } else { 20.0 * peak.log10() }
    }

    /// Peak DFT magnitude below `max_hz` on a Hann-windowed slice, in dB relative to a full-scale sine (amp 1.0).
    fn peak_spectrum_below_db(sound: &[Frame], rate: u32, max_hz: f64) -> f64 {
        let n = sound.len();
        if n == 0 {
            return -240.0;
        }
        let max_bin = ((max_hz / f64::from(rate)) * n as f64).floor() as usize;
        let max_bin = max_bin.min(n / 2);
        let mut win = Vec::with_capacity(n);
        let mut win_sum = 0.0;
        for i in 0..n {
            let w = 0.5 * (1.0 - (TAU * i as f64 / n as f64).cos());
            win.push(w);
            win_sum += w;
        }
        let scale = 2.0 / win_sum;
        let mut peak = 0.0_f64;
        for k in 1..=max_bin {
            let mut re = 0.0;
            let mut im = 0.0;
            let step = TAU * k as f64 / n as f64;
            for (i, f) in sound.iter().enumerate() {
                let s = f64::from(f[0]) * win[i];
                let a = step * i as f64;
                re += s * a.cos();
                im -= s * a.sin();
            }
            let mag = (re * re + im * im).sqrt() * scale;
            peak = peak.max(mag);
        }
        if peak <= 1e-12 { -240.0 } else { 20.0 * peak.log10() }
    }

    #[test]
    fn without_a_hand_output_stays_bit_for_bit_exact() {
        let rate = 44_100;
        let data: Vec<Frame> = (0..2000).map(|i| [(i as f32 + 1.0) * 1e-4, -(i as f32 + 1.0) * 1e-4]).collect();
        let mut deck = Engine::new(rate);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        let s = frames_in(crate::START_MS, rate) as usize;
        let mut out = vec![SILENCE; s + 2000];
        deck.render(&mut out);
        for i in 0..2000 {
            assert_eq!(out[s + i][0].to_bits(), data[i][0].to_bits());
            assert_eq!(out[s + i][1].to_bits(), data[i][1].to_bits());
        }
        assert!(!deck.status().hand);
    }

    #[test]
    fn touch_without_movement_delays_track_by_exact_hold_duration() {
        let rate = 44_100u32;
        let data = low_notes_track(rate, 2.0);
        // Also shorter than touch and release take, down to both on the same frame.
        for hold in [4410u64, 441, 300, 1, 0] {
            let mut deck = Engine::new(rate);
            deck.set_wheel(Wheel::JOG);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();

            let touch_at = 5000u64;
            deck.hand(Hand { touch: 1, at: touch_at, gone: 0.0, on: true }).unwrap();
            deck.hand(Hand { touch: 1, at: touch_at + hold, gone: 0.0, on: false }).unwrap();

            let mut out = vec![SILENCE; 15_000];
            deck.render(&mut out);

            // Rule 59: TOUCH_MS == RELEASE_MS, so track is late by exact `hold` frames.
            let s = frames_in(crate::START_MS, rate);
            let expected_pos = (15_000 - s - hold) as f64;
            let got_pos = deck.status().position;
            assert!((got_pos - expected_pos).abs() < 1e-9, "hold {hold}: got={got_pos} expected={expected_pos}");
            assert!(!deck.status().hand);
            assert_eq!(deck.status().speed, 1.0);
        }
    }

    /// A deck that plays, with its status after each frame up to `frames`.
    fn speeds(presses: &[(u64, Press)], hands: &[(u64, u64, bool)], frames: usize) -> Vec<crate::Status> {
        let rate = 44_100u32;
        let data = low_notes_track(rate, 1.0);
        let mut deck = Engine::new(rate);
        deck.set_wheel(Wheel::JOG);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        for (at, press) in presses {
            let Press::Tempo(tempo) = press else { panic!("only the tempo here") };
            deck.press(stamp(*at, *at, Press::Tempo(*tempo))).unwrap();
        }
        for &(touch, at, on) in hands {
            deck.hand(Hand { touch, at, gone: 0.0, on }).unwrap();
        }
        let mut all = vec![deck.status()];
        for _ in 0..frames {
            deck.render(&mut [SILENCE]);
            all.push(deck.status());
        }
        all
    }

    #[test]
    fn touch_and_release_follow_the_curve_and_add_up() {
        let t = frames_in(TOUCH_MS, 44_100) as f64;
        let curve = |now: usize, at: u64| soft((now as f64 - at as f64) / t);
        // The second touch comes during the first release, and the second release during that touch.
        let hands = [(1, 1000, true), (1, 2000, false), (2, 2150, true), (2, 2400, false)];
        let all = speeds(&[], &hands, 4000);
        for (now, status) in all.iter().enumerate().skip(200) {
            let slow = 1.0 - curve(now, 1000) + curve(now, 2000) - curve(now, 2150) + curve(now, 2400);
            assert!((status.speed - slow).abs() < 1e-12, "frame {now}: {} != {slow}", status.speed);
            assert_eq!(status.hand, (1001..2841).contains(&now), "frame {now}");
        }
        // The place is the sum of the speeds. A sum of values in the middle of each frame is close enough to see it.
        for pair in all.windows(2).skip(200) {
            let gone = pair[1].position - pair[0].position;
            assert!((gone - 0.5 * (pair[0].speed + pair[1].speed)).abs() < 1e-5);
        }
    }

    #[test]
    fn a_move_of_the_tempo_during_a_release_waits_until_it_is_over() {
        let t = frames_in(TOUCH_MS, 44_100);
        let release = 2000;
        let over = release + t;
        let presses = [(release + 100, Press::Tempo(0.16)), (release + 200, Press::Tempo(-0.08))];
        let all = speeds(&presses, &[(1, 1000, true), (1, release, false)], 4000);
        for now in release..over {
            let slow = soft((now - release) as f64 / t as f64);
            assert!((all[now as usize].speed - slow).abs() < 1e-12, "frame {now}");
        }
        // Then the last one counts, in the straight line of rule 41. The track no longer follows the hand.
        for now in over..4000 {
            let line = 1.0 - 0.08 * ((now - over) as f64 / t as f64).min(1.0);
            assert!((all[now as usize].speed - line).abs() < 1e-12, "frame {now}: {}", all[now as usize].speed);
            assert!(!all[now as usize].hand, "frame {now}");
        }

        // A touch before the release is over: the move waits for the next release.
        let all = speeds(&presses, &[(1, 1000, true), (1, release, false), (2, 2300, true), (2, 3000, false)], 4000);
        assert_eq!(all[2900].speed, 0.0);
        assert!((all[4000].speed - 0.92).abs() < 1e-12);
    }

    #[test]
    fn three_hours_with_touch_every_second_stays_within_one_frame() {
        let rate = 44_100u32;
        let file_rate = 96_000u32;
        let touch_frames = frames_in(TOUCH_MS, rate);
        assert_eq!(touch_frames, frames_in(RELEASE_MS, rate));

        // 10,800 touches (one per second for 3 hours), moving +0.05 s then -0.05 s. One in three is a tap that is shorter
        // than touch and release take.
        let ratio = ExactPos::from_f64(f64::from(file_rate)).div(ExactPos::from_f64(f64::from(rate)));
        let one_sec = u64::from(rate);
        let mut deck = Engine::new(rate);
        let mut exact_pos = ExactPos::from_f64(0.0);
        let mut expected_deck_frames = 0_u64;

        for i in 0..10_800u64 {
            let hold = if i % 3 == 0 { 100 } else { one_sec / 10 };
            // Play freely before touching.
            let free = one_sec - hold - touch_frames;
            let line = |frame, pos: ExactPos| Line {
                start_at: 0,
                start_pos: pos.to_f64(),
                anchor_frame: frame,
                anchor_pos: pos,
                speed: 1.0,
                ramp: None,
                exact_zero: false,
            };
            exact_pos = line(deck.frame, exact_pos).pos_exact_at(deck.frame + free, file_rate, rate);
            deck.frame += free;

            let mut hm = HandMode {
                deck_line: line(deck.frame, exact_pos),
                own_to: 1.0,
                path_origin: 0.0,
                base_behind: 0,
                lap: 0,
                behind: 0,
                loop_id: 0,
                blend: None,
                rise_at: None,
                orig_start_at: None,
                orig_start_pos: 0.0,
                start_heard_at: 0,
                in_hole: false,
                seen: TrackSnap { len: None, decoded: 0 },
                part: 1.0,
                decoded: 1.0,
                arrival: None,
                loud: None,
                fade_out: None,
                touch_on: false,
                crossed_end_frame: None,
            };
            let touch = deck.frame;
            deck.step_own_speed(&mut hm, 0.0, file_rate);
            deck.hand_mode = Some(hm);
            for frame in touch + 1..=touch + hold + touch_frames {
                deck.frame = frame;
                deck.settle_own(file_rate);
                if frame == touch + hold {
                    let mut hm = deck.hand_mode.unwrap();
                    deck.step_own_speed(&mut hm, 1.0, file_rate);
                    deck.hand_mode = Some(hm);
                }
            }
            assert!(deck.own.is_empty());
            let hm = deck.hand_mode.unwrap();
            assert_eq!(hm.deck_line.speed, 1.0);
            let hand = if i % 2 == 0 { 0.05 } else { -0.05 };
            let moved = deck.moved(Step { place: hand, speed: 0.0 });
            exact_pos = hm.raw_place_exact(deck.frame, moved, file_rate, rate);
            // Rule 59: the track is late by the time that the hand was there.
            expected_deck_frames += free + touch_frames;
        }

        let expected = ExactPos::from_f64(expected_deck_frames as f64).mul(ratio).to_f64();
        let err = (exact_pos.to_f64() - expected).abs();
        assert!(err < 1e-4, "3-hour touch-every-second error {err} frames >= 1 frame");
    }

    #[test]
    fn edges_before_zero_and_past_end_keep_real_place_and_handle_release() {
        let rate = 44_100u32;
        let data = low_notes_track(rate, 0.5); // 22,050 frames
        let mut deck = Engine::new(rate);
        deck.set_wheel(Wheel::JOG);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();

        // Paused at 0: pull back 0.2 s (before frame 0), then push forward 0.3 s -> lands at 0.1 s = 4410 frames.
        deck.hand(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: 1, at: 1000, gone: -0.2, on: true }).unwrap();
        let mut out = vec![SILENCE; 2000];
        deck.render(&mut out);
        // Silent before frame 0, reported position clamped to 0.
        assert!(out.iter().all(|&f| f == SILENCE));
        assert_eq!(deck.status().position, 0.0);
        assert!(deck.status().hand);

        deck.hand(Hand { touch: 1, at: 2000, gone: 0.1, on: true }).unwrap();
        deck.hand(Hand { touch: 1, at: 2100, gone: 0.1, on: false }).unwrap();
        let mut out2 = vec![SILENCE; 2000];
        deck.render(&mut out2);
        assert!(!deck.status().hand);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 4410.0);

        // Playing deck pulled before 0 and released plays silence until frame 0, then sounds.
        deck.press(stamp(4000, 4000, Press::Play)).unwrap();
        deck.hand(Hand { touch: 2, at: 4000, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: 2, at: 5000, gone: -0.2, on: true }).unwrap();
        deck.hand(Hand { touch: 2, at: 5100, gone: -0.2, on: false }).unwrap();
        let mut out3 = vec![SILENCE; 15_000];
        deck.render(&mut out3);
        assert_eq!(deck.status().state, State::Playing);
        assert!(deck.status().position > 0.0);
        assert!(out3.iter().any(|&f| f[0].abs() > 0.1));

        // Playing deck pushed past the end and released pauses at `len` (rule 63 & 12).
        let now = deck.status().frame;
        deck.hand(Hand { touch: 3, at: now, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: 3, at: now + 500, gone: 1.0, on: false }).unwrap();
        let mut out4 = vec![SILENCE; 3000];
        deck.render(&mut out4);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, data.len() as f64);
    }

    /// Rules 41 and 65: the same tempo again during its own line begins a new line, also while the track still glides.
    #[test]
    fn the_same_tempo_again_during_a_glide_starts_from_the_speed_reached() {
        let data = low_notes_track(48_000, 1.0);
        let run = |presses: &[u64]| -> Vec<f64> {
            let mut deck = Engine::new(48_000);
            deck.set_wheel(Wheel::JOG);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(48_000, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            // The hand moves at normal speed when it lets go. The release is over at 10,480, and the glide at 11,032.
            for at in (9000..=10_000).step_by(50) {
                let gone = (at - 9000) as f64 / 48_000.0;
                deck.hand(Hand { touch: 1, at, gone, on: at < 10_000 }).unwrap();
            }
            for &at in presses {
                deck.press(stamp(at, at, Press::Tempo(0.1))).unwrap();
            }
            let mut speeds = vec![];
            for frame in 0..11_400 {
                assert!(deck.status().hand || !(10_000..11_000).contains(&frame));
                speeds.push(deck.status().speed);
                deck.render(&mut [SILENCE]);
            }
            speeds
        };
        let (still, moved) = (run(&[]), run(&[10_500, 10_740]));
        for frame in 10_500..11_400 {
            let wanted = match frame {
                ..10_740 => 0.1 * (frame - 10_500) as f64 / 480.0,
                _ => 0.05 + 0.05 * ((frame - 10_740) as f64 / 480.0).min(1.0),
            };
            let got = moved[frame] - still[frame];
            assert!((got - wanted).abs() < 1e-9, "{got} for {wanted} at {frame}");
        }
    }

    /// Rules 10, 66 and 67: what was heard before the end of the 2 ms of a start is the starting point, also when a hand
    /// came during them and has already moved the track.
    #[test]
    fn what_was_heard_in_the_2_ms_of_a_start_is_the_starting_point_under_a_hand_too() {
        let data = low_notes_track(48_000, 2.0);
        // The deck is let go at 5000 and starts there at output frame 10,000. The hand comes at 10,030.
        let started = |gone: f64| {
            let mut deck = Engine::new(48_000);
            deck.set_wheel(Wheel { gap: 1.0, smooth: 0.0 });
            deck.press(stamp(0, 0, Press::Load(loaded_frames(48_000, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::LoopIn)).unwrap();
            deck.hand(Hand { touch: 1, at: 0, gone: 5000.0 / 48_000.0, on: false }).unwrap();
            deck.press(stamp(10_000, 10_000, Press::Play)).unwrap();
            deck.hand(Hand { touch: 2, at: 10_030, gone: 0.0, on: true }).unwrap();
            deck.hand(Hand { touch: 2, at: 10_040, gone, on: true }).unwrap();
            deck
        };
        for gone in [0.0, 0.2, -0.05] {
            for heard in [10_000, 10_050, 10_095, 10_096, 10_150] {
                let mut deck = started(gone);
                deck.render(&mut vec![SILENCE; heard as usize]);
                let moved = deck.status().position;
                assert!(gone == 0.0 || heard < 10_090 || (moved - 5000.0).abs() > 200.0, "{moved}");
                let place = if heard < 10_096 { 5000 } else { round_pause_pos(moved, None) };
                let label = format!("the hand moves {gone}, heard at {heard}");

                for paused in [false, true] {
                    let run = |press: Press| {
                        let mut deck = started(gone);
                        if paused {
                            deck.press(stamp(10_160, 10_160, Press::Play)).unwrap();
                        }
                        deck.press(stamp(10_200, heard, press)).unwrap();
                        deck.render(&mut [SILENCE; 10_201]);
                        deck.status()
                    };
                    assert_eq!(run(Press::CueDown).cue, place, "{label}, paused {paused}");
                    assert_eq!(run(Press::LoopIn).mark, Some(place), "{label}, paused {paused}");
                    let end = run(Press::LoopOut).looping.map(|lp| lp.end());
                    assert_eq!(end, Some(place as f64), "{label}, paused {paused}");
                }
                // Pause after the release, while the track still follows the hand and later.
                for at in [10_210, 12_000] {
                    let mut deck = started(gone);
                    deck.hand(Hand { touch: 2, at: 10_200, gone, on: false }).unwrap();
                    deck.press(stamp(at, heard, Press::Play)).unwrap();
                    deck.render(&mut vec![SILENCE; at as usize + 1]);
                    let status = deck.status();
                    assert_eq!((status.state, status.position), (State::Paused, place as f64), "{label}, at {at}");
                }
            }
        }
    }

    #[test]
    fn buttons_under_hand_and_heard_history_follow_rules_65_to_68() {
        let rate = 44_100u32;
        let data = low_notes_track(rate, 2.0);
        let mut deck = Engine::new(rate);
        deck.set_wheel(Wheel::JOG);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();

        // Paused at 0: touch, scrub to 0.5 s (= 22,050 frames), press Cue -> sets cue at heard place, stays under hand.
        deck.hand(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: 1, at: 2000, gone: 0.5, on: true }).unwrap();
        let mut buf = vec![SILENCE; 3000];
        deck.render(&mut buf);
        assert_eq!(deck.status().position, 22_050.0);

        // Press CueDown (rule 66), LoopIn (rule 67), and Play (rule 65) while hand is on.
        deck.press(stamp(3000, 2950, Press::CueDown)).unwrap();
        deck.press(stamp(3010, 2950, Press::LoopIn)).unwrap();
        deck.press(stamp(3020, 3020, Press::Play)).unwrap();
        let mut buf2 = vec![SILENCE; 1000];
        deck.render(&mut buf2);
        assert_eq!(deck.status().cue, 22_050);
        assert_eq!(deck.status().mark, Some(22_050));
        // Still under hand, deck stays at 22,050 until release!
        assert_eq!(deck.status().state, State::Playing);
        assert_eq!(deck.status().position, 22_050.0);
        assert!(deck.status().hand);

        // Release: deck climbs from 0 to 1.0 and plays from 22,050.
        deck.hand(Hand { touch: 1, at: 4000, gone: 0.5, on: false }).unwrap();
        let mut buf3 = vec![SILENCE; 3000];
        deck.render(&mut buf3);
        assert!(!deck.status().hand);
        assert!(deck.status().position > 24_000.0);

        // Pause after release with `heard` pointing back into the hand period uses the hand history.
        let now = deck.status().frame;
        deck.press(stamp(now, 3900, Press::Play)).unwrap();
        let mut buf4 = vec![SILENCE; 64];
        deck.render(&mut buf4);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 22_050.0);

        // Load under the hand forgets the hand until the next touch (rule 68).
        let now = deck.status().frame;
        deck.hand(Hand { touch: 2, at: now, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: 2, at: now + 100, gone: 0.3, on: true }).unwrap();
        deck.press(stamp(now + 200, now + 200, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.hand(Hand { touch: 2, at: now + 300, gone: 0.6, on: true }).unwrap();
        let mut buf5 = vec![SILENCE; 1000];
        deck.render(&mut buf5);
        assert!(!deck.status().hand);
        assert_eq!(deck.status().position, 0.0);
    }

    /// The key lock voice that goes away at a touch stays on the place of the deck itself, frame by frame.
    #[test]
    fn the_key_lock_voice_slows_down_with_the_deck_at_a_touch() {
        for (rate, file_rate, tempo) in [(44_100, 44_100, 0.06), (44_100, 48_000, -0.08), (192_000, 44_100, 0.16)] {
            let ms = |t: f64| frames_in(t, rate);
            let mut deck = Engine::with_key_lock(rate, Some(make_stub));
            deck.set_wheel(Wheel::JOG);
            let track = loaded_frames(file_rate, &low_notes_track(file_rate, 1.0), Beats::default());
            for press in [Press::Load(track), Press::KeyLock(true), Press::Tempo(tempo), Press::Play] {
                deck.press(stamp(0, 0, press)).unwrap();
            }
            let touch_at = ms(200.0);
            deck.hand(Hand { touch: 1, at: touch_at, gone: 0.0, on: true }).unwrap();
            let mut out = vec![SILENCE; touch_at as usize];
            deck.render(&mut out);
            assert!(matches!(deck.voice, VoiceMode::Stretched { .. }), "{rate}");
            let mut compared = 0;
            for _ in 0..ms(TOUCH_MS) {
                deck.render(&mut [SILENCE]);
                let hm = deck.hand_mode.unwrap();
                let Some(fade) = hm.fade_out else { continue };
                let moved = deck.moved(deck.path.peek());
                let own = hm.raw_place_exact(deck.frame, moved, file_rate, rate).to_f64();
                let key_lock = fade.line.pos_exact_at(deck.frame, file_rate, rate).to_f64();
                assert!((own - key_lock).abs() < 1e-7, "{rate}: {own} and {key_lock}");
                let speed = fade.line.speed_at(deck.frame);
                assert!((hm.speed_at(deck.frame, moved) - speed).abs() < 1e-9, "{rate}: speed {speed}");
                compared += 1;
            }
            assert!(compared + 1 >= ms(TOUCH_MS), "{rate}: only {compared} frames");
        }
    }

    /// Rules 61 and 70: on a track that is the same everywhere, only the volume of the hand is left to hear.
    #[test]
    fn both_voices_have_the_volume_of_the_hand_during_the_blend_of_a_touch() {
        let rate = 44_100;
        let mut deck = Engine::with_key_lock(rate, Some(make_stub));
        let track = loaded_frames(rate, &[[0.5, 0.5]; 44_100], Beats::default());
        for press in [Press::Load(track), Press::KeyLock(true), Press::Tempo(0.06), Press::Play] {
            deck.press(stamp(0, 0, press)).unwrap();
        }
        deck.hand(Hand { touch: 1, at: 10_000, gone: 0.0, on: true }).unwrap();
        deck.render(&mut vec![SILENCE; 10_000]);
        assert!(matches!(deck.voice, VoiceMode::Stretched { .. }));
        let mut quietest = 1.0_f32;
        for frame in 0..frames_in(crate::KEY_LOCK_BLEND_MS, rate) {
            let volume = crate::hand_volume(deck.status().speed) as f32;
            let mut out = [SILENCE];
            deck.render(&mut out);
            assert!((out[0][0] - 0.5 * volume).abs() < 1e-3, "frame {frame}: {} at volume {volume}", out[0][0]);
            quietest = quietest.min(volume);
        }
        assert!(quietest < 0.95, "the volume only fell to {quietest}");
    }

    #[test]
    fn a_hand_that_hardly_moves_is_silent_and_not_a_tiny_number() {
        let rate = 44_100;
        for way in [1e-12, 1e-15, 1e-16, 3e-17, 1e-17, 1e-18] {
            let mut deck = Engine::new(rate);
            deck.set_wheel(Wheel::JOG);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &[[0.5, 0.5]; 5000], Beats::default())))).unwrap();
            deck.hand(Hand { touch: 1, at: 100, gone: 0.0, on: true }).unwrap();
            deck.hand(Hand { touch: 1, at: 144, gone: way, on: true }).unwrap();
            let mut out = vec![SILENCE; 1000];
            deck.render(&mut out);
            assert!(out.iter().flatten().all(|side| !side.is_subnormal()), "a way of {way}");
        }
    }

    #[test]
    fn a_paused_deck_past_the_end_stands_at_the_end() {
        let rate = 44_100;
        let mut deck = Engine::new(rate);
        deck.set_wheel(Wheel::JOG);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &[[0.5, 0.5]; 5000], Beats::default())))).unwrap();
        for (touch, gone, place) in [(1, 0.5, 5000.0), (2, -0.01, 4559.0), (3, -1.0, 0.0)] {
            let at = deck.status().frame;
            deck.hand(Hand { touch, at, gone: 0.0, on: true }).unwrap();
            deck.hand(Hand { touch, at: at + 1000, gone, on: true }).unwrap();
            deck.hand(Hand { touch, at: at + 1100, gone, on: false }).unwrap();
            deck.render(&mut vec![SILENCE; 3000]);
            let status = deck.status();
            assert_eq!((status.state, status.hand, status.position), (State::Paused, false, place), "touch {touch}");
        }
    }

    #[test]
    fn loop_under_hand_checked_once_at_release_and_key_lock_blends_rule_69_70() {
        let rate = 44_100u32;
        let data = low_notes_track(rate, 4.0);
        let mut deck = Engine::with_key_lock(rate, Some(make_stub));
        deck.set_wheel(Wheel::JOG);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Tempo(0.06))).unwrap();
        deck.press(stamp(0, 0, Press::KeyLock(true))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();

        // Set a loop [20_000, 40_000] after key lock has become stretched (> 70 ms = 3100 frames).
        let mut buf = vec![SILENCE; 20_500];
        deck.render(&mut buf);
        let now = deck.status().frame;
        deck.press(stamp(now, now, Press::LoopIn)).unwrap();
        let mut buf2 = vec![SILENCE; 10_000];
        deck.render(&mut buf2);
        let now = deck.status().frame;
        deck.press(stamp(now, now, Press::LoopOut)).unwrap();
        let mut buf3 = vec![SILENCE; 200];
        deck.render(&mut buf3);
        let lp = deck.status().looping.expect("loop should be active");

        // Touch, pull back BEFORE loop start, and release: loop stays ON and track plays back into it (rule 69).
        let now = deck.status().frame;
        deck.hand(Hand { touch: 1, at: now, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: 1, at: now + 2000, gone: -0.6, on: true }).unwrap();
        deck.hand(Hand { touch: 1, at: now + 2100, gone: -0.6, on: false }).unwrap();
        let mut buf4 = vec![SILENCE; 5000];
        deck.render(&mut buf4);
        assert_eq!(deck.status().looping, Some(lp));
        assert!(!deck.status().hand);

        // Wait for key lock to return (rule 70: ready 60 ms + blend 10 ms).
        let kl_wait = (frames_in(KEY_LOCK_READY_MS + KEY_LOCK_BLEND_MS + 10.0, rate)) as usize;
        let mut buf5 = vec![SILENCE; kl_wait];
        deck.render(&mut buf5);
        assert!(deck.status().key_lock);

        // Now touch, push PAST loop end, and release: loop turns OFF (rule 69).
        let now = deck.status().frame;
        deck.hand(Hand { touch: 2, at: now, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: 2, at: now + 2000, gone: 1.5, on: false }).unwrap();
        let mut buf6 = vec![SILENCE; 5000];
        deck.render(&mut buf6);
        assert_eq!(deck.status().looping, None);
        assert_eq!(deck.status().mark, None);
    }

    #[test]
    fn touch_during_start_rise_tempo_ramp_prior_fall_and_last_release() {
        let rate = 44_100u32;
        let data = low_notes_track(rate, 2.0);

        // 1. Touch during 2 ms start rise + retouch during release (starts from speed reached).
        let mut deck = Engine::new(rate);
        deck.set_wheel(Wheel::JOG);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        // Touch 1 ms into the 2 ms rise (`start_frames = 88`, touch at frame 44).
        deck.hand(Hand { touch: 1, at: 44, gone: 0.0, on: true }).unwrap();
        // Release after 30 ms, then retouch halfway through `RELEASE_MS`.
        deck.hand(Hand { touch: 1, at: 44 + 1323, gone: 0.0, on: false }).unwrap();
        let retouch_at = 44 + 1323 + frames_in(RELEASE_MS / 2.0, rate);
        deck.hand(Hand { touch: 2, at: retouch_at, gone: 0.0, on: true }).unwrap();
        let mut buf = vec![SILENCE; retouch_at as usize];
        deck.render(&mut buf);
        // Right at `retouch_at`, speed has climbed to ~0.5.
        let spd = deck.status().speed;
        assert!((spd - 0.5).abs() < 0.05, "expected ~0.5 at retouch, got {spd}");
        let mut buf2 = vec![SILENCE; 2000];
        deck.render(&mut buf2);
        // Once both are over, the speed is 0.
        assert_eq!(deck.status().speed, 0.0);

        // 2. Touch during a tempo move takes the speed reached and applies the new tempo on release.
        let mut d2 = Engine::new(rate);
        d2.set_wheel(Wheel::JOG);
        d2.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        d2.press(stamp(0, 0, Press::Play)).unwrap();
        d2.press(stamp(1000, 1000, Press::Tempo(0.16))).unwrap();
        d2.hand(Hand { touch: 1, at: 1220, gone: 0.0, on: true }).unwrap();
        d2.hand(Hand { touch: 1, at: 2500, gone: 0.0, on: false }).unwrap();
        let mut b2 = vec![SILENCE; 5000];
        d2.render(&mut b2);
        assert!((d2.status().speed - 1.16).abs() < 1e-12);
        assert!(!d2.status().hand);
    }

    #[test]
    fn touch_during_late_exit_blend_fall_and_chained_fall_keeps_falls_sounding() {
        let rate = 44_100u32;
        let data = low_notes_track(rate, 1.0); // 44,100 frames
        let mut deck = Engine::new(rate);
        deck.set_wheel(Wheel::JOG);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();

        // 1. Late Exit past the end of the track (rule 29 blend_fall):
        // Loop [34_000, 43_500] (9,500 frames). Play to `s + 45_500` (past the 40 ms loop blend ending at `s + 45_264`)
        // so lap 1 plays cleanly while lap 0's straight place is 45,500 > 44,100.
        let s = frames_in(crate::START_MS, rate);
        deck.press(stamp(s + 34_000, s + 34_000, Press::LoopIn)).unwrap();
        deck.press(stamp(s + 43_500, s + 43_500, Press::LoopOut)).unwrap();
        let mut init = vec![SILENCE; (s + 45_500) as usize];
        deck.render(&mut init);
        assert_eq!(deck.status().state, State::Playing);

        // Late Exit whose `heard` was on lap 0: way back lands at 45,500 > 44,100 -> triggers rule 29 blend_fall and pauses at len.
        let exit_at = deck.status().frame;
        deck.press(stamp(exit_at, s + 42_000, Press::LoopExit)).unwrap();
        let mut after_exit = vec![SILENCE; 64];
        deck.render(&mut after_exit);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, data.len() as f64);
        // The blend_fall is actively sounding.
        assert!(after_exit.iter().any(|f| f[0].abs() > 0.05));

        // Touch during that blend_fall, pull backward into the track, press Play, and release.
        let t_touch = deck.status().frame;
        deck.hand(Hand { touch: 1, at: t_touch, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: 1, at: t_touch + 400, gone: -0.2, on: true }).unwrap();
        deck.press(stamp(t_touch + 450, t_touch + 450, Press::Play)).unwrap();
        deck.hand(Hand { touch: 1, at: t_touch + 600, gone: -0.2, on: false }).unwrap();
        let mut rec = vec![SILENCE; 4000];
        deck.render(&mut rec);
        assert_eq!(deck.status().state, State::Playing);
        assert!(!deck.status().hand);
        assert!(deck.status().position < data.len() as f64);
        assert!(rec[..500].iter().any(|f| f[0].abs() > 0.05));

        // 2. Touch mid-blend when rule 37 cuts the loop and sets `rebase_on_end`: blend finishes under the hand and rebases cleanly.
        let (mut writer2, track2) = Track::new(rate, Some(100_000));
        let audio2 = low_notes_track(rate, 49_152.0 / f64::from(rate)); // 49,152 frames = 3 chunks
        writer2.push(&audio2).unwrap();
        assert_eq!(track2.decoded(), 49_152);
        let beats_list: Vec<f64> = (0..=6u64).map(|b| 10_000.0 + b as f64 * 6_650.0).collect(); // beat 6 = 49,900
        let mut d2 = Engine::new(rate);
        d2.set_wheel(Wheel::JOG);
        d2.press(stamp(0, 0, Press::Load(Loaded { track: track2.another(), beats: Arc::new(Beats::new(beats_list)) })))
            .unwrap();
        d2.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        d2.press(stamp(0, 0, Press::Play)).unwrap();
        d2.press(stamp(s + 10_000, s + 10_000, Press::LoopIn)).unwrap();
        // Press LoopOut at 47_500 -> nearest beat is 49_900 (> 49_152), 40 ms blend starts at 48_136 (< 49_152).
        d2.press(stamp(s + 47_500, s + 47_500, Press::LoopOut)).unwrap();
        let mut w1 = vec![SILENCE; (s + 48_500) as usize];
        d2.render(&mut w1);
        assert_eq!(d2.status().looping, Some(Loop { start: 10_000, length: 39_900.0 }));
        // Touch mid-blend, then finish track at 49_152 so rule 37 cuts the loop and sets `hm.blend.rebase_on_end = true`.
        let t2 = d2.status().frame;
        d2.hand(Hand { touch: 1, at: t2, gone: 0.0, on: true }).unwrap();
        let mut w1b = vec![SILENCE; 100];
        d2.render(&mut w1b);
        assert!(d2.status().hand);
        writer2.finish();
        d2.hand(Hand { touch: 1, at: t2 + 2500, gone: -0.05, on: false }).unwrap();
        let mut w2 = vec![SILENCE; 6000];
        d2.render(&mut w2);
        assert_eq!(d2.status().state, State::Playing);
        assert!(!d2.status().hand);
        assert_eq!(d2.status().looping, Some(Loop { start: 10_000, length: 39_152.0 }));

        // 3. Touch during a chained blend fall (rule 29 Exit mid-blend after rule 37 shortens the loop past `real_len`).
        let (mut writer3, track3) = Track::new(rate, Some(100_000));
        let real_len = 49_500usize; // 3 chunks (49,152) published + 348 buffered until finish()
        let audio3 = low_notes_track(rate, real_len as f64 / f64::from(rate));
        assert_eq!(audio3.len(), real_len);
        writer3.push(&audio3).unwrap();
        let beats3 = Beats::new(vec![10_000.0, 50_000.0]);
        let mut d3 = Engine::new(rate);
        d3.set_wheel(Wheel::JOG);
        d3.press(stamp(0, 0, Press::Load(Loaded { track: track3.another(), beats: Arc::new(beats3) }))).unwrap();
        d3.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        d3.press(stamp(0, 0, Press::Play)).unwrap();
        d3.press(stamp(s + 10_000, s + 10_000, Press::LoopIn)).unwrap();
        d3.press(stamp(s + 35_000, s + 35_000, Press::LoopOut)).unwrap();
        // Advance to s + 48_500: inside the 40 ms loop blend [48_236, 50_000), before any underrun (49_152 - 441).
        let mut w3 = vec![SILENCE; (s + 48_500) as usize];
        d3.render(&mut w3);
        // Real length turns out to be 49_500 (< 50_000), and Exit arrives mid-blend.
        writer3.finish();
        d3.press(stamp(s + 48_550, s + 48_000, Press::LoopExit)).unwrap();
        // At s + 49_500 old_pos reaches 49_500 while `b` still runs to 50_000 -> triggers `begin_chained_blend_fall` and pauses at 49_500.
        let mut w3b = vec![SILENCE; 1_050];
        d3.render(&mut w3b);
        assert_eq!(d3.status().state, State::Paused);
        assert_eq!(d3.status().position, real_len as f64);
        assert!(w3b[1_000..].iter().any(|f| f[0].abs() > 0.05));
        // Touch during the chained blend fall, pull back, press Play, and release.
        let t3 = d3.status().frame;
        d3.hand(Hand { touch: 1, at: t3, gone: 0.0, on: true }).unwrap();
        d3.hand(Hand { touch: 1, at: t3 + 200, gone: -0.2, on: true }).unwrap();
        d3.press(stamp(t3 + 250, t3 + 250, Press::Play)).unwrap();
        d3.hand(Hand { touch: 1, at: t3 + 400, gone: -0.2, on: false }).unwrap();
        let mut w3c = vec![SILENCE; 4000];
        d3.render(&mut w3c);
        assert_eq!(d3.status().state, State::Playing);
        assert!(!d3.status().hand);
        assert!(d3.status().position < real_len as f64);
        assert!(w3c[..400].iter().any(|f| f[0].abs() > 0.05));
    }

    #[test]
    fn hand_on_paused_deck_inside_loop_cut_by_real_end_rules_37_and_63() {
        let rate = 44_100u32;
        let (mut writer, track) = Track::new(rate, Some(100_000));
        // Publish 2 chunks = 32,768 frames, real length still unknown.
        let audio = low_notes_track(rate, 0.743); // 32,766 frames
        writer.push(&audio).unwrap();
        assert!(track.len().is_none());

        let mut deck = Engine::new(rate);
        deck.set_wheel(Wheel::JOG);
        deck.press(stamp(0, 0, Press::Load(Loaded { track: track.another(), beats: Arc::new(Beats::default()) })))
            .unwrap();

        // Scrub paused deck to 10,000, mark LoopIn, scrub to 40,000, mark LoopOut -> loop [10_000, 40_000].
        deck.hand(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: 1, at: 500, gone: 10_000.0 / f64::from(rate), on: true }).unwrap();
        let mut b = vec![SILENCE; 1200];
        deck.render(&mut b);
        let now = deck.status().frame;
        deck.press(stamp(now, now, Press::LoopIn)).unwrap();
        deck.hand(Hand { touch: 1, at: now + 100, gone: 40_000.0 / f64::from(rate), on: true }).unwrap();
        let mut b2 = vec![SILENCE; 1000];
        deck.render(&mut b2);
        let now = deck.status().frame;
        deck.press(stamp(now, now, Press::LoopOut)).unwrap();
        let mut b3 = vec![SILENCE; 256];
        deck.render(&mut b3);
        assert_eq!(deck.status().looping, Some(Loop { start: 10_000, length: 30_000.0 }));

        // Finish decoding at 32,766 frames while hand is STILL ON at 40,000 (past real end).
        writer.finish();
        let mut b4 = vec![SILENCE; 256];
        deck.render(&mut b4);
        // Rule 37 cuts the loop to end at 32,766; rule 63 clamps Status::position to 32,766 but keeps real place 40,000.
        assert_eq!(deck.status().looping, Some(Loop { start: 10_000, length: 22_766.0 }));
        assert_eq!(deck.status().position, 32_766.0);
        assert!(deck.status().hand);

        // Pull back to 25,000 (< 32,766) and release: shortened loop stays on and paused position is 25,000.
        let now = deck.status().frame;
        deck.hand(Hand { touch: 1, at: now, gone: 25_000.0 / f64::from(rate), on: true }).unwrap();
        deck.hand(Hand { touch: 1, at: now + 100, gone: 25_000.0 / f64::from(rate), on: false }).unwrap();
        let mut b5 = vec![SILENCE; 1500];
        deck.render(&mut b5);
        assert!(!deck.status().hand);
        assert_eq!(deck.status().looping, Some(Loop { start: 10_000, length: 22_766.0 }));
        assert_eq!(deck.status().position, 25_000.0);

        // Now touch, push past 32,766, and release while paused: rule 69 turns loop off, rule 63 stands at end.
        let now = deck.status().frame;
        deck.hand(Hand { touch: 2, at: now, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: 2, at: now + 200, gone: 10_000.0 / f64::from(rate), on: false }).unwrap();
        let mut b6 = vec![SILENCE; 1500];
        deck.render(&mut b6);
        assert!(!deck.status().hand);
        assert_eq!(deck.status().looping, None);
        assert_eq!(deck.status().position, 32_766.0);
        // Rule 19 & 63: Cue at the end returns to the cue point (10,000).
        let now = deck.status().frame;
        deck.press(stamp(now, now, Press::CueDown)).unwrap();
        let mut b7 = vec![SILENCE; 64];
        deck.render(&mut b7);
        assert_eq!(deck.status().position, 10_000.0);
        assert_eq!(deck.status().cue, 10_000);
    }

    #[test]
    fn hand_button_repairs_rules_5_10_18_19_63_64_66() {
        let rate = 48_000u32;
        let data = low_notes_track(rate, 2.0);

        // 1. Cue after release on a paused deck while the hand's movement still sounds falls smoothly (rule 5 & 66).
        let mut d1 = Engine::new(rate);
        d1.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        // Move forward at 1x speed, release, and press CueDown while the path is still moving.
        for k in (0..=4800u64).step_by(480) {
            d1.hand(Hand { touch: 1, at: 1000 + k, gone: k as f64 / f64::from(rate), on: true }).unwrap();
        }
        d1.hand(Hand { touch: 1, at: 5810, gone: 4800.0 / f64::from(rate), on: false }).unwrap();
        d1.press(stamp(6000, 6000, Press::CueDown)).unwrap();
        let mut rec1 = vec![SILENCE; 8000];
        d1.render(&mut rec1);
        let click_db = highpass_peak_db(&rec1[5000..7500], rate);
        assert!(click_db < -80.0, "Cue after release clicked at {click_db:.1} dB");

        // 2. Cue after release past the end returns to the cue point (rules 19, 63 & 66).
        let mut d2 = Engine::new(rate);
        d2.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data[..48_000], Beats::default())))).unwrap();
        d2.hand(Hand { touch: 1, at: 100, gone: 0.0, on: true }).unwrap();
        d2.hand(Hand { touch: 1, at: 1000, gone: 1.2, on: true }).unwrap();
        d2.hand(Hand { touch: 1, at: 2000, gone: 1.2, on: false }).unwrap();
        d2.press(stamp(2100, 2100, Press::CueDown)).unwrap();
        let mut rec2 = vec![SILENCE; 2200];
        d2.render(&mut rec2);
        assert_eq!(d2.status().state, State::Paused);
        assert_eq!(d2.status().position, 0.0);
        assert_eq!(d2.status().cue, 0);

        // 3. Pause right after a short tap goes to what was heard before the tap (rules 10 & 59).
        let mut d3 = Engine::new(rate);
        d3.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        d3.press(stamp(0, 0, Press::Play)).unwrap();
        d3.hand(Hand { touch: 1, at: 10_000, gone: 0.0, on: true }).unwrap();
        d3.hand(Hand { touch: 1, at: 10_480, gone: 0.0, on: false }).unwrap();
        d3.press(stamp(11_200, 9_760, Press::Play)).unwrap();
        let mut rec3 = vec![SILENCE; 11_300];
        d3.render(&mut rec3);
        assert_eq!(d3.status().state, State::Paused);
        assert_eq!(d3.status().position, 9_664.0);

        // 4. Quantize + Cue under hand before frame 0 with older heard finds the first beat (rules 18 & 66).
        let mut d4 = Engine::new(rate);
        let beats = Beats::new([100.0, 1100.0, 2100.0]);
        d4.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, beats)))).unwrap();
        d4.press(stamp(0, 0, Press::Quantize(true))).unwrap();
        d4.press(stamp(0, 0, Press::Play)).unwrap();
        d4.hand(Hand { touch: 1, at: 2000, gone: 0.0, on: true }).unwrap();
        d4.hand(Hand { touch: 1, at: 2500, gone: -0.25, on: true }).unwrap();
        d4.hand(Hand { touch: 1, at: 3000, gone: -0.25, on: false }).unwrap();
        d4.hand(Hand { touch: 2, at: 5000, gone: 0.0, on: true }).unwrap();
        d4.press(stamp(5500, 4500, Press::CueDown)).unwrap();
        let mut rec4 = vec![SILENCE; 5600];
        d4.render(&mut rec4);
        assert_eq!(d4.status().cue, 100);

        // 5. Rule 64: when track arrives under a moving hand, sound rises smoothly over 2 ms (no click).
        let (mut writer, track) = Track::new(rate, Some(48_000));
        let mut d5 = Engine::new(rate);
        d5.press(stamp(0, 0, Press::Load(Loaded { track: track.another(), beats: Arc::new(Beats::default()) })))
            .unwrap();
        for k in (0..=4800u64).step_by(480) {
            d5.hand(Hand { touch: 1, at: 100 + k, gone: k as f64 / f64::from(rate), on: true }).unwrap();
        }
        let mut part1 = vec![SILENCE; 2000];
        d5.render(&mut part1);
        assert!(part1.iter().all(|&f| f == SILENCE));
        writer.push(&data[..48_000]).unwrap();
        writer.finish();
        let mut part2 = vec![SILENCE; 2000];
        d5.render(&mut part2);
        // First frame after arrival starts near zero (`rise_start[0]` ~= 2e-6), then reaches full amplitude cleanly.
        assert!(part2[0][0].abs() < 1e-5 && part2[0][1].abs() < 1e-5);
        assert!(part2[120..500].iter().any(|f| f[0].abs() > 0.2));
        let rise_click = highpass_peak_db(&part2[..1000], rate);
        assert!(rise_click < -80.0, "Rule 64 arrival under hand clicked at {rise_click:.1} dB");
    }

    #[test]
    fn hand_updates_voice_since_and_preserves_rule_13_late_pause() {
        let rate = 44_100u32;
        // Part A: playing deck pushed past end by hand auto-pauses at `len`, and rule 13 late pause works
        // for `heard` before crossing `len` while ignoring `heard` after crossing `len`.
        let data = low_notes_track(rate, 0.5); // 22,050 frames
        let mut deck = Engine::new(rate);
        deck.set_wheel(Wheel::JOG);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        let mut p1 = vec![SILENCE; 10_000];
        deck.render(&mut p1);

        let t0 = deck.status().frame;
        deck.hand(Hand { touch: 1, at: t0, gone: 0.0, on: true }).unwrap();
        // Smoothly scrub from ~10,000 to ~30,000 over 1,000 frames, then release.
        for i in 1..=25u64 {
            let at = t0 + i * 40;
            let gone = (i as f64 / 25.0) * (20_000.0 / f64::from(rate));
            deck.hand(Hand { touch: 1, at, gone, on: i < 25 }).unwrap();
        }
        let mut p2 = vec![SILENCE; 3000];
        deck.render(&mut p2);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 22_050.0);

        // Late Play with `heard` after crossing `len` (when already silent) stays at 22,050.
        let now = deck.status().frame;
        deck.press(stamp(now, now - 100, Press::Play)).unwrap();
        let mut p3 = vec![SILENCE; 64];
        deck.render(&mut p3);
        assert_eq!(deck.status().state, State::Paused);
        assert_eq!(deck.status().position, 22_050.0);

        // Late Play with `heard` while still inside track (t0 + 200) pauses at what was heard (rule 13).
        let now = deck.status().frame;
        deck.press(stamp(now, t0 + 200, Press::Play)).unwrap();
        let mut p4 = vec![SILENCE; 64];
        deck.render(&mut p4);
        assert_eq!(deck.status().state, State::Paused);
        assert!(deck.status().position > 9_000.0 && deck.status().position < 22_050.0);

        // Part B: non-monotonic hand excursion past real length before returning does not corrupt `voice_since`
        // when real length becomes known later during normal playback.
        let (mut writer, track) = Track::new(rate, Some(100_000));
        let audio = low_notes_track(rate, 0.743); // 32,766 frames
        writer.push(&audio).unwrap();
        let mut d2 = Engine::new(rate);
        d2.set_wheel(Wheel::JOG);
        d2.press(stamp(0, 0, Press::Load(Loaded { track: track.another(), beats: Arc::new(Beats::default()) })))
            .unwrap();
        d2.press(stamp(0, 0, Press::Play)).unwrap();
        let mut a1 = vec![SILENCE; 2000];
        d2.render(&mut a1);

        // Scrub past 32,766 to 40,000, then pull back to 28,000 and release.
        let h0 = d2.status().frame;
        d2.hand(Hand { touch: 1, at: h0, gone: 0.0, on: true }).unwrap();
        d2.hand(Hand { touch: 1, at: h0 + 500, gone: 38_000.0 / f64::from(rate), on: true }).unwrap();
        let mut a2 = vec![SILENCE; 1200];
        d2.render(&mut a2);
        let h1 = d2.status().frame;
        d2.hand(Hand { touch: 1, at: h1, gone: 26_000.0 / f64::from(rate), on: true }).unwrap();
        d2.hand(Hand { touch: 1, at: h1 + 100, gone: 26_000.0 / f64::from(rate), on: false }).unwrap();
        // Let hand exit cleanly, then play forward past 32,766 while length is still unknown.
        let mut a3 = vec![SILENCE; 7000];
        d2.render(&mut a3);
        assert!(!d2.status().hand);
        let post_hand_heard = d2.status().frame - 4000; // while playing forward around ~31,000 (< 32,766)

        // Real length becomes known after playing past 32,766 -> auto-pauses at 32,766 with accurate post-hand `end_frame`.
        writer.finish();
        let mut a4 = vec![SILENCE; 64];
        d2.render(&mut a4);
        assert_eq!(d2.status().state, State::Paused);
        assert_eq!(d2.status().position, 32_766.0);

        // Rule 13 late pause at `post_hand_heard` succeeds because `voice_since` was set at hand exit.
        let now = d2.status().frame;
        d2.press(stamp(now, post_hand_heard, Press::Play)).unwrap();
        let mut a5 = vec![SILENCE; 64];
        d2.render(&mut a5);
        assert!(d2.status().position < 32_766.0 && d2.status().position > 27_000.0);
    }

    #[test]
    fn undecoded_under_hand_fades_over_10ms_and_counts_missing_rule_64() {
        let rate = 44_100u32;
        let (mut writer, track) = Track::new(rate, Some(100_000));
        let chunk = low_notes_track(rate, 0.5); // 22,050 frames -> 1 CHUNK (16,384) published
        writer.push(&chunk).unwrap();
        let decoded = track.decoded();
        assert!(decoded >= 16_384 && track.len().is_none());

        let mut deck = Engine::new(rate);
        deck.set_wheel(Wheel::JOG);
        deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }))).unwrap();

        // Scrub past `decoded` (to 0.6 s = 26,460 frames): becomes silent and increments `missing`.
        deck.hand(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: 1, at: 4000, gone: 0.6, on: true }).unwrap();
        let mut out = vec![SILENCE; 5000];
        deck.render(&mut out);
        assert!(deck.status().missing > 0);
        // Final frames (well past `decoded`) are exact silence.
        assert!(out[4600..].iter().all(|&f| f == SILENCE));
    }

    /// Rule 64: where the volume is not 0, no filter may need a frame that isn't there yet.
    #[test]
    fn the_filter_never_needs_more_than_the_reach_of_the_edge() {
        for (file_rate, card_rate) in [
            (44_100, 44_100),
            (44_100, 48_000),
            (48_000, 44_100),
            (96_000, 44_100),
            (192_000, 44_100),
            (192_000, 192_000),
        ] {
            let sinc = crate::sinc::SincTable::new(card_rate);
            let mut scratch = crate::sinc::SincScratch::new();
            let edge = Edge::new(file_rate, card_rate);
            // Silence up to `decoded`, and then full volume: whoever needs those frames isn't silent.
            let decoded = 30_000;
            let track = Track::from_frames(file_rate, &[vec![SILENCE; decoded], vec![[1.0; 2]; 20_000]].concat());
            for i in 0..=1000 {
                let speed = f64::from(i) * 0.016;
                let pos = decoded as f64 - edge.reach(speed);
                let step = speed.min(HAND_FILTER) * f64::from(file_rate) / f64::from(card_rate);
                let mut out = [SILENCE; 1];
                sinc.read_hand(&track, &[ReadPoint { pos, step }], card_rate, &mut out, &mut scratch);
                assert_eq!(out, [SILENCE], "{file_rate} on {card_rate} at {speed}");
            }
        }
    }

    #[test]
    fn at_least_one_is_never_less_and_has_no_corner() {
        let all: Vec<f64> = (0..=3000).map(|i| at_least_one(f64::from(i) * 0.001)).collect();
        for (i, y) in all.iter().enumerate() {
            let most = (i as f64 * 0.001).max(1.0);
            assert!(*y >= most - 1e-12 && *y <= 1.04 * most, "{y} at {i}");
        }
        assert!(all.windows(3).all(|w| (w[0] - 2.0 * w[1] + w[2]).abs() < 4e-6));
    }

    /// Rule 64: a hand that lets go inside the fall leaves the volume on its way to 0, and the deck has no hand by then.
    #[test]
    fn a_release_inside_the_fall_before_the_edge_goes_on_falling() {
        let rate = 44_100;
        let (mut writer, track) = Track::new(rate, Some(100_000));
        writer.push(&vec![[0.5; 2]; crate::CHUNK]).unwrap();
        for (touch, arrives) in [(15_600, false), (15_700, false), (15_900, false), (15_700, true)] {
            let mut deck = Engine::new(rate);
            let loaded = Loaded { track: track.another(), beats: Arc::new(Beats::default()) };
            deck.press(stamp(0, 0, Press::Load(loaded))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            deck.hand(Hand { touch: 1, at: touch, gone: 0.0, on: true }).unwrap();
            deck.hand(Hand { touch: 1, at: touch + 100, gone: 0.0, on: false }).unwrap();
            let mut sound = vec![SILENCE; 20_000];
            let mut free = false;
            for (i, part) in sound.chunks_mut(8).enumerate() {
                if arrives && i == 16_300 / 8 {
                    writer.push(&vec![[0.5; 2]; crate::CHUNK]).unwrap();
                }
                deck.render(part);
                free |= !deck.status().hand && (0.05..0.45).contains(&part[7][0]) && i > 100;
            }
            // Between full and silent the volume needs 10 ms, or 2 ms when the decoder is there again.
            let most = if arrives { 0.02 } else { 0.004 };
            let jump = sound[1000..].windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
            assert!(jump < most, "{jump} for a touch at {touch}");
            assert!(free || touch != 15_700, "the hand should be gone before the volume is 0");
            assert_eq!(sound[16_600..16_700].iter().any(|f| *f != SILENCE), arrives);
        }
    }

    /// Rule 64: wherever in the fall the track arrives, also a second time during the rise, the volume has no corner.
    #[test]
    fn the_track_arrives_in_the_middle_of_the_fall_without_a_click() {
        let rate = 48_000;
        let low = low_notes_track(rate, 2.0);
        // The hand pushes at normal speed. It is `left` milliseconds before the edge when more arrives, and then once more.
        for (left, again) in [(9.0, 0), (8.0, 0), (6.5, 0), (5.0, 0), (5.0, 40), (3.5, 0), (3.5, 60), (2.0, 0)] {
            let (mut writer, track) = Track::new(rate, Some(low.len() as u64));
            writer.push(&low[..2 * crate::CHUNK]).unwrap();
            let mut deck = Engine::new(rate);
            deck.set_wheel(Wheel::JOG);
            deck.press(stamp(0, 0, Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }))).unwrap();
            deck.hand(Hand { touch: 1, at: 0, gone: 0.5, on: true }).unwrap();
            for ms in 10..800_u32 {
                let gone = 0.5 + f64::from(ms) / 1000.0;
                deck.hand(Hand { touch: 1, at: u64::from(ms) * 48, gone, on: true }).unwrap();
            }
            let stop = 2.0 * crate::CHUNK as f64 - 80.0 - left * 48.0;
            let mut sound = vec![];
            let mut one = [SILENCE; 1];
            while deck.status().position < stop {
                deck.render(&mut one);
                sound.push(one[0]);
            }
            let at = sound.len();
            // The rest of the track comes in one piece or in two.
            let rest = &low[2 * crate::CHUNK..];
            writer.push(&rest[..crate::CHUNK]).unwrap();
            let mut writer = Some(writer);
            for i in 0..1000 {
                if i == again
                    && let Some(mut writer) = writer.take()
                {
                    writer.push(&rest[crate::CHUNK..]).unwrap();
                    writer.finish();
                }
                deck.render(&mut one);
                sound.push(one[0]);
            }
            let click = highpass_peak_db(&sound[at - 1000..], rate);
            assert!(click < -80.0, "{click:.1} dB, {left} ms before the edge, again after {again} frames");
        }
    }

    /// Rule 55: when the card changes, a press comes before a report at the same frame, and after an earlier one.
    #[test]
    fn a_new_card_takes_what_waits_in_order() {
        for (cue_at, cue) in [(1_000, true), (1_001, false)] {
            let mut deck = Engine::new(44_100);
            let track = loaded_frames(44_100, &vec![[0.5; 2]; 50_000], Beats::default());
            deck.press(stamp(0, 0, Press::Load(track))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            deck.hand(Hand { touch: 1, at: 500, gone: 0.0, on: true }).unwrap();
            deck.render(&mut [SILENCE; 900]);
            deck.hand(Hand { touch: 1, at: 1_000, gone: 0.0, on: false }).unwrap();
            deck.press(stamp(cue_at, cue_at, Press::CueDown)).unwrap();
            deck.set_rate(48_000);
            // Under the hand, Cue sets the cue point. After the release it goes there.
            assert_eq!(deck.status().cue > 0, cue);
            assert_eq!(deck.status().state, if cue { State::Playing } else { State::Paused });
        }
    }

    #[test]
    fn block_size_independence_and_set_rate_under_hand() {
        let rate = 44_100u32;
        let data = low_notes_track(rate, 2.0);
        let run_with_block = |block: usize| -> Vec<Frame> {
            let mut deck = Engine::new(rate);
            deck.set_wheel(Wheel::JOG);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            deck.hand(Hand { touch: 1, at: 1000, gone: 0.0, on: true }).unwrap();
            for i in 1..=40u64 {
                let t = 1000 + i * 44;
                let gone = 0.05 * (TAU * 4.0 * (i as f64 * 0.001)).sin();
                deck.hand(Hand { touch: 1, at: t, gone, on: i < 40 }).unwrap();
            }
            let total = 5000usize;
            let mut out = vec![SILENCE; total];
            let mut pos = 0;
            while pos < total {
                let n = block.min(total - pos);
                deck.render(&mut out[pos..pos + n]);
                pos += n;
            }
            out
        };

        let ref_out = run_with_block(1);
        for &b in &[64usize, 127, 256, 512] {
            let got = run_with_block(b);
            assert_eq!(got, ref_out, "block size {b} differed from block size 1");
        }

        // `set_rate` while hand is on keeps hand on and applies waiting reports (rule 68).
        let mut deck = Engine::new(44_100);
        deck.set_wheel(Wheel::JOG);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(44_100, &data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        deck.hand(Hand { touch: 1, at: 500, gone: 0.0, on: true }).unwrap();
        deck.hand(Hand { touch: 1, at: 1200, gone: 0.1, on: true }).unwrap();
        let mut out = vec![SILENCE; 1000];
        deck.render(&mut out);
        assert!(deck.status().hand);
        let pos_before = deck.status().position;
        deck.set_rate(48_000);
        assert!(deck.status().hand);
        assert!((deck.status().position - pos_before).abs() < 1e-6);
        let mut out2 = vec![SILENCE; 2000];
        deck.render(&mut out2);
        assert!(deck.status().hand);

        // In the middle of a touch and of a release too: no jump, and the rest of both goes on.
        for (new_rate, release_at) in [(48_000, 700), (96_000, 9_000), (8_000, 700)] {
            let mut deck = Engine::new(44_100);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(44_100, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            deck.hand(Hand { touch: 1, at: 600, gone: 0.0, on: true }).unwrap();
            deck.render(&mut vec![SILENCE; 650]);
            deck.hand(Hand { touch: 1, at: release_at, gone: 0.0, on: release_at > 1000 }).unwrap();
            deck.render(&mut vec![SILENCE; 150]);
            let before = deck.status();
            assert!(before.speed > 0.0 && before.speed < 1.0);
            deck.set_rate(new_rate);
            let after = deck.status();
            assert!((after.position - before.position).abs() < 1e-6, "{new_rate}: {before:?} {after:?}");
            assert!((after.speed - before.speed).abs() < 1e-9, "{new_rate}: {before:?} {after:?}");
            deck.render(&mut vec![SILENCE; frames_in(TOUCH_MS + 28.0, new_rate) as usize]);
            assert_eq!(deck.status().speed, if release_at > 1000 { 0.0 } else { 1.0 });
        }
    }

    #[test]
    fn a_touch_and_a_release_at_each_frame_are_exact_at_every_block_size() {
        let rate = 192_000u32;
        let data = low_notes_track(rate, 0.5);
        let run = |block: usize| -> (Vec<Frame>, Vec<u64>) {
            let mut deck = Engine::new(rate);
            deck.set_wheel(Wheel::JOG);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &data, Beats::default())))).unwrap();
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            let mut next = 1000u64;
            let mut out = vec![SILENCE; 12_288];
            let mut positions = Vec::new();
            for (i, chunk) in out.chunks_mut(256).enumerate() {
                while next < (i as u64 + 1) * 256 && next < 6000 {
                    let on = next.is_multiple_of(2);
                    deck.hand(Hand { touch: next / 2, at: next, gone: (next % 3) as f64 * 1e-5, on }).unwrap();
                    next += 1;
                }
                for part in chunk.chunks_mut(block) {
                    deck.render(part);
                }
                positions.push(deck.status().position.to_bits());
            }
            assert!(!deck.status().hand);
            assert_eq!(deck.status().speed, 1.0);
            (out, positions)
        };
        let one = run(1);
        for block in [64, 127, 256] {
            assert!(run(block) == one, "block size {block}");
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods, clippy::disallowed_macros)]
    fn measure_false_notes_clicks_and_worst_case_block_time() {
        let rate = 44_100u32;

        // 1. False notes: 15 kHz sine at 2x, 4x, 8x forwards and backwards (target < -60 dB).
        for &(file_rate, label) in &[(44_100u32, "44.1->44.1"), (96_000u32, "96->44.1")] {
            let tone15k = sine_track(file_rate, 4.0, 15_000.0, 1.0);
            for &speed in &[2.0_f64, -2.0, 4.0, -4.0, 8.0, -8.0] {
                let mut deck = Engine::new(rate);
                deck.set_wheel(Wheel::JOG);
                deck.press(stamp(0, 0, Press::Load(loaded_frames(file_rate, &tone15k, Beats::default())))).unwrap();
                deck.hand(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
                deck.hand(Hand { touch: 1, at: 44, gone: 2.0, on: true }).unwrap();
                let mut settle = vec![SILENCE; 1500];
                deck.render(&mut settle);
                let t0 = deck.status().frame;
                for i in 1..=200u64 {
                    let at = t0 + i * 44;
                    let gone = 2.0 + speed * (i as f64 * 44.0 / f64::from(rate));
                    deck.hand(Hand { touch: 1, at, gone, on: true }).unwrap();
                }
                let mut rec = vec![SILENCE; 8192];
                deck.render(&mut rec);
                let alias_db = peak_spectrum_below_db(&rec[2048..6144], rate, 20_000.0);
                eprintln!("false notes 15 kHz @ {speed:+.0}x ({label}): {alias_db:.1} dB");
                assert!(alias_db < -60.0, "false note at {speed}x ({label}) was {alias_db:.1} dB >= -60 dB");
            }
        }

        // 2. Clicks above 3 kHz on low notes.
        let low = low_notes_track(rate, 4.0);
        let measure_click_scenario = |name: &str, run: &dyn Fn(&mut Engine) -> Vec<Frame>| -> f64 {
            let mut deck = Engine::new(rate);
            deck.set_wheel(Wheel::JOG);
            deck.press(stamp(0, 0, Press::Load(loaded_frames(rate, &low, Beats::default())))).unwrap();
            let rec = run(&mut deck);
            let db = highpass_peak_db(&rec, rate);
            eprintln!("click >3 kHz [{name}]: {db:.1} dB");
            db
        };

        // 2a. Touch while playing.
        let db = measure_click_scenario("touch", &|deck| {
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            let mut pre = vec![SILENCE; 4000];
            deck.render(&mut pre);
            deck.hand(Hand { touch: 1, at: 6000, gone: 0.0, on: true }).unwrap();
            let mut rec = vec![SILENCE; 6000];
            deck.render(&mut rec);
            rec
        });
        assert!(db < -80.0, "{db:.1} dB");

        // 2b. Release returning to playing.
        let db = measure_click_scenario("release", &|deck| {
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            deck.hand(Hand { touch: 1, at: 2000, gone: 0.0, on: true }).unwrap();
            let mut pre = vec![SILENCE; 6000];
            deck.render(&mut pre);
            deck.hand(Hand { touch: 1, at: 8000, gone: 0.0, on: false }).unwrap();
            let mut rec = vec![SILENCE; 6000];
            deck.render(&mut rec);
            rec
        });
        assert!(db < -80.0, "{db:.1} dB");

        // 2c. Hand turning 8 times a second (4 Hz back and forth, 60 ms each way, starting smoothly from speed 0).
        let db = measure_click_scenario("8 turns/sec (JOG)", &|deck| {
            deck.hand(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
            deck.hand(Hand { touch: 1, at: 44, gone: 1.0, on: true }).unwrap();
            let mut pre = vec![SILENCE; 2000];
            deck.render(&mut pre);
            let t0 = deck.status().frame;
            for i in 1..=400u64 {
                let at = t0 + i * 44;
                let t = i as f64 * 44.0 / f64::from(rate);
                // `1 - cos` starts smoothly from velocity 0 instead of an unphysical speed jump at `t = 0`.
                let gone = 1.0 + 0.03 * (1.0 - (TAU * 4.0 * t).cos());
                deck.hand(Hand { touch: 1, at, gone, on: true }).unwrap();
            }
            let mut rec = vec![SILENCE; 16_000];
            deck.render(&mut rec);
            rec
        });
        assert!(db < -80.0, "{db:.1} dB");
        let db = measure_click_scenario("8 turns/sec (+/-60ms, JOG)", &|deck| {
            deck.hand(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
            deck.hand(Hand { touch: 1, at: 44, gone: 1.0, on: true }).unwrap();
            let mut pre = vec![SILENCE; 2000];
            deck.render(&mut pre);
            let t0 = deck.status().frame;
            for i in 1..=400u64 {
                let at = t0 + i * 44;
                let t = i as f64 * 44.0 / f64::from(rate);
                let gone = 1.0 + 0.06 * (1.0 - (TAU * 4.0 * t).cos());
                deck.hand(Hand { touch: 1, at, gone, on: true }).unwrap();
            }
            let mut rec = vec![SILENCE; 16_000];
            deck.render(&mut rec);
            rec
        });
        assert!(db < -80.0, "{db:.1} dB");

        // 2d. Two turns within 10 ms.
        let _ = measure_click_scenario("two turns in 10 ms", &|deck| {
            deck.hand(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
            deck.hand(Hand { touch: 1, at: 44, gone: 1.0, on: true }).unwrap();
            let mut pre = vec![SILENCE; 2000];
            deck.render(&mut pre);
            let t0 = deck.status().frame;
            // Forward 4 ms, backward 4 ms, forward 4 ms (two turns in 8 ms).
            for i in 1..=60u64 {
                let at = t0 + i * 44;
                let gone = if i <= 20 {
                    1.0 + i as f64 * 0.001
                } else if i <= 24 {
                    1.020 - (i - 20) as f64 * 0.001
                } else if i <= 28 {
                    1.016 + (i - 24) as f64 * 0.001
                } else {
                    1.020 + (i - 28) as f64 * 0.001
                };
                deck.hand(Hand { touch: 1, at, gone, on: true }).unwrap();
            }
            let mut rec = vec![SILENCE; 4000];
            deck.render(&mut rec);
            rec
        });

        // 2e. Hand trembling around a standstill (0.1 mm steps on 200 mm platter ~= 0.2865 ms of music).
        let _ = measure_click_scenario("tremble 0.1 mm", &|deck| {
            deck.hand(Hand { touch: 1, at: 0, gone: 0.0, on: true }).unwrap();
            deck.hand(Hand { touch: 1, at: 44, gone: 1.0, on: true }).unwrap();
            let mut pre = vec![SILENCE; 2000];
            deck.render(&mut pre);
            let t0 = deck.status().frame;
            let step_sec = 0.0002865;
            for i in 1..=200u64 {
                let at = t0 + i * 44;
                let gone = if i % 4 < 2 { 1.0 + step_sec } else { 1.0 };
                deck.hand(Hand { touch: 1, at, gone, on: true }).unwrap();
            }
            let mut rec = vec![SILENCE; 8000];
            deck.render(&mut rec);
            rec
        });

        // 2f. Touch in the middle of a 40 ms loop blend.
        let _ = measure_click_scenario("touch in loop blend", &|deck| {
            deck.press(stamp(0, 0, Press::Play)).unwrap();
            let mut p1 = vec![SILENCE; 10_000];
            deck.render(&mut p1);
            deck.press(stamp(10_000, 10_000, Press::LoopIn)).unwrap();
            let mut p2 = vec![SILENCE; 10_000];
            deck.render(&mut p2);
            deck.press(stamp(20_000, 20_000, Press::LoopOut)).unwrap();
            // Loop [10_000, 20_000]: next jump blend is around 29_000..30_000 (40 ms = 1764 frames).
            let mut p3 = vec![SILENCE; 8_000];
            deck.render(&mut p3);
            deck.hand(Hand { touch: 1, at: 29_500, gone: 0.0, on: true }).unwrap();
            let mut rec = vec![SILENCE; 5_000];
            deck.render(&mut rec);
            rec
        });

        // 3. Worst-case 256-frame block time: 8x speed, 96 kHz file on 44.1 kHz card, during a loop blend,
        //    with 1,000 reports/second AND with a flood of 1,000 reports in one block.
        let hi_data = low_notes_track(96_000, 6.0);
        let mut deck = Engine::new(44_100);
        deck.set_wheel(Wheel::JOG);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(96_000, &hi_data, Beats::default())))).unwrap();
        deck.press(stamp(0, 0, Press::Play)).unwrap();
        let mut init = vec![SILENCE; 20_000];
        deck.render(&mut init);
        let now = deck.status().frame;
        deck.press(stamp(now, now, Press::LoopIn)).unwrap();
        let mut init2 = vec![SILENCE; 10_000];
        deck.render(&mut init2);
        let now = deck.status().frame;
        deck.press(stamp(now, now, Press::LoopOut)).unwrap();
        // Advance right into the 40 ms loop blend (1,764 frames = ~7 blocks of 256).
        let mut init3 = vec![SILENCE; 8_500];
        deck.render(&mut init3);

        // Touch right at the start of the loop blend and move continuously at 8x speed (1,000 reports/sec).
        let mut out = [SILENCE; 256];
        let mut next_rep = deck.status().frame;
        let t_base = next_rep;
        deck.hand(Hand { touch: 1, at: next_rep, gone: 0.0, on: true }).unwrap();
        next_rep += 44;
        // Ramp into steady 8x speed (over ~10 ms = 2 blocks), then measure every block inside the loop blend.
        let mut slowest_us = 0.0_f64;
        let mut sum_us = 0.0_f64;
        let blocks = 20usize;
        for _ in 0..blocks {
            let end = deck.status().frame + 256;
            while next_rep < end {
                let dt = (next_rep - t_base) as f64 / 44_100.0;
                // Smooth 8x forward travel inside the 6-second 96 kHz track (no teleport wraps).
                let gone = 8.0 * dt;
                deck.hand(Hand { touch: 1, at: next_rep, gone, on: true }).unwrap();
                next_rep += 44;
            }
            let start = std::time::Instant::now();
            deck.render(&mut out);
            let us = start.elapsed().as_secs_f64() * 1e6;
            slowest_us = slowest_us.max(us);
            sum_us += us;
        }
        eprintln!(
            "worst-case 256-frame block (8x, 96->44.1 kHz, loop blend, 1k reports/s): mean={:.1} us, max={:.1} us (deadline 5800 us, 10% = 580 us)",
            sum_us / blocks as f64,
            slowest_us
        );

        // Flood of 1,000 reports in one block of 256 during a loop blend at 8x on 96->44.1 kHz.
        let mut flood_deck = Engine::new(44_100);
        flood_deck.set_wheel(Wheel::JOG);
        flood_deck.press(stamp(0, 0, Press::Load(loaded_frames(96_000, &hi_data, Beats::default())))).unwrap();
        flood_deck.press(stamp(0, 0, Press::Play)).unwrap();
        let mut warm = vec![SILENCE; 20_000];
        flood_deck.render(&mut warm);
        let now = flood_deck.status().frame;
        flood_deck.press(stamp(now, now, Press::LoopIn)).unwrap();
        let mut warm2 = vec![SILENCE; 10_000];
        flood_deck.render(&mut warm2);
        let now = flood_deck.status().frame;
        flood_deck.press(stamp(now, now, Press::LoopOut)).unwrap();
        let mut warm3 = vec![SILENCE; 8_500];
        flood_deck.render(&mut warm3);
        // Bring speed up to 8x first, then flood 1,000 reports into a single 256-frame block during the blend.
        let f_pre = flood_deck.status().frame;
        for i in 0..10u64 {
            let at = f_pre + i * 44;
            let gone = 8.0 * (i as f64 * 44.0 / 44_100.0);
            flood_deck.hand(Hand { touch: 1, at, gone, on: true }).unwrap();
        }
        let mut warm4 = vec![SILENCE; 440];
        flood_deck.render(&mut warm4);
        let f0 = flood_deck.status().frame;
        let g0 = 8.0 * (440.0 / 44_100.0);
        for i in 0..HAND_ROOM as u64 {
            let at = f0 + (i * 256) / HAND_ROOM as u64;
            let gone = g0 + 8.0 * ((at - f0) as f64 / 44_100.0);
            flood_deck.hand(Hand { touch: 1, at, gone, on: true }).unwrap();
        }
        let start = std::time::Instant::now();
        flood_deck.render(&mut out);
        let flood_us = start.elapsed().as_secs_f64() * 1e6;
        eprintln!("flood 1,000 reports in one 256-frame block (8x, 96->44.1 kHz, loop blend): {flood_us:.1} us");
    }
}
