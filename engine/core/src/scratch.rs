use crate::engine::{Engine, Playback, TrackSnap, frames_in, take_speed};
use crate::falls::{Curve, Fall, Loudness};
use crate::history::HeardFrame;
use crate::loops::{ActiveBlend, BLEND_CHUNK, Fade, wrap_paused_pos};
use crate::path::{Bends, Path, Step};
use crate::place::{ExactPos, Line, Playhead, Push, SpeedRamp, round_pause_pos};
use crate::sinc::{HAND_FILTER, ReadPoint};
use crate::sizes::SizedLoop;
use crate::voice::{BlendWeight, Reader, Source, Voice};
use crate::{Frame, HAND_ROOM, HAND_SILENT, MAX_FRAMES, Press, SILENCE, STOP_MS, State, hand_volume, soft};

/// Chunk size matching `sinc::SUB_BLOCK` for stack-allocated read-point buffers.
const HAND_CHUNK: usize = 256;

/// A volume below this is 0 (-240 dB). Otherwise a sound times such a volume can be too small for a normal `f32`, and a
/// processor calculates those very slowly.
const LOWEST_GAIN: f32 = 1e-12;

/// Where the sound under a hand is read in each frame of a chunk, and how loud it is.
struct Aims {
    /// The place that plays, or the one that a jump leaves.
    old: [ReadPoint; HAND_CHUNK],
    /// The one that a jump goes to.
    new: [ReadPoint; HAND_CHUNK],
    gains: [f32; HAND_CHUNK],
}

impl Aims {
    /// A place before the track is silent.
    const NOWHERE: Aims = Aims {
        old: [ReadPoint { pos: -1.0, step: 0.0 }; HAND_CHUNK],
        new: [ReadPoint { pos: -1.0, step: 0.0 }; HAND_CHUNK],
        gains: [0.0; HAND_CHUNK],
    };
}

/// What sounded before a touch (`Engine::voice`) goes over to direct reading under the hand over `KEY_LOCK_BLEND_MS`
/// (rule 70). After a return of slip there can be no such sound: the old one falls by itself, along the path of its own hand,
/// and the new one only comes in (rule 91).
#[derive(Debug, Clone, Copy)]
pub(crate) struct HandFadeOut {
    /// The line of the deck, without what the hand does.
    pub line: Line,
    pub fade: Fade,
    /// Nothing of `Engine::voice` goes away in it: after a return, the deck only comes in (rule 91).
    pub alone: bool,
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
    /// What the steps in `Engine::own` add to the line of `HandMode::head`, in output frames.
    pub own: f64,
    /// Speed of the path and of those steps together.
    pub speed: f64,
}

impl Moved {
    #[inline]
    pub fn by(path: Step, own: &OwnSpeed, frame: u64) -> Moved {
        let own = own.at(frame as f64);
        Moved { hand: path.place, own: own.place, speed: path.speed + own.speed }
    }
}

/// Active hand-on-the-wheel state while a hand is touching or finishing its post-release tail (rules 55 to 70).
#[derive(Debug, Clone, Copy)]
pub(crate) struct HandMode {
    /// Where the deck itself is, with its loop and a jump that had begun before the touch (rule 69). Its line leaves out the
    /// steps of touch and release that are still in `Engine::own` (rule 59). It is anchored with `ExactPos`, so 3 hours
    /// with a touch every second stay within 1 frame of the exact sum (rule 58).
    ///
    /// `start_heard_at` is 2 ms after the last start: before it, the starting point is what was heard (rule 10). That holds
    /// also when the hand came earlier, and when the deck was paused under it. It is 0 without such a start.
    pub head: Playhead,
    /// Speed of the deck itself once all steps in `Engine::own` are over.
    pub own_to: f64,
    /// `path.peek().place` when `HandMode` started, so `(path_place - path_origin) * file_rate` is the hand delta.
    pub path_origin: f64,
    /// Preserves an already-running 2 ms start rise.
    pub rise_at: Option<u64>,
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
    pub fade_out: Option<HandFadeOut>,
    /// Tracks `path.is_on()` at the previous frame to detect exact touch and release frames.
    pub touch_on: bool,
    /// How many releases of the path are in `Engine::own`.
    pub releases: u64,
    /// First frame of the current excursion at or past `snap.len`, for rule 13 if release pauses at the end.
    pub crossed_end_frame: Option<u64>,
}

impl HandMode {
    /// Exact raw straight track position (before subtracting `behind`) as one sum (rule 58).
    #[inline]
    pub fn raw_place_exact(&self, frame: u64, moved: Moved, file_rate: u32, card_rate: u32) -> ExactPos {
        let own = moved.own * f64::from(file_rate) / f64::from(card_rate.max(1));
        let deck = self.head.line.pos_exact_at(frame, file_rate, card_rate).add(ExactPos::from_f64(own));
        let delta_sec = ExactPos::from_f64(moved.hand).sub(ExactPos::from_f64(self.path_origin));
        let hand_frames = delta_sec.mul(ExactPos::from_f64(f64::from(file_rate)));
        deck.add(hand_frames)
    }

    #[inline]
    pub fn place_minus(&self, behind: i64, frame: u64, moved: Moved, file_rate: u32, card_rate: u32) -> f64 {
        let raw = self.raw_place_exact(frame, moved, file_rate, card_rate);
        if behind == 0 { raw.to_f64() } else { raw.sub(ExactPos::from_f64(behind as f64)).to_f64() }
    }

    #[inline]
    pub fn speed_at(&self, frame: u64, moved: Moved) -> f64 {
        self.head.line.speed_at(frame) + moved.speed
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
        let behind = match self.blend_at(frame) {
            Some(b) => b.old_behind.min(b.new_behind),
            None => self.head.sound,
        };
        self.place_minus(behind, frame, moved, file_rate, card_rate)
    }

    /// The volume of rule 64 at `frame`, when nothing sounded here before.
    pub fn look_at_decoded(&mut self, frame: u64, moved: Moved, file_rate: u32, card_rate: u32) -> f32 {
        let (lead, speed) = (self.lead(frame, moved, file_rate, card_rate), self.speed_at(frame, moved));
        let part = Edge::new(file_rate, card_rate).volume(lead, speed, self.seen).0;
        (self.part, self.in_hole) = (part, self.seen.len.is_none() && part == 0.0);
        part
    }

    /// A jump that nobody could foresee waits, and nothing is in its way any more (rule 72).
    #[inline]
    fn jump_begins(&self) -> bool {
        self.head.blend.is_none() && self.fade_out.is_none() && self.head.sound != self.head.behind()
    }

    /// Puts the steps in `own` that are over at `now` into the line. After the last one, the deck goes to the speed `to`, if it
    /// plays without a hand (rule 65).
    pub fn settle(
        &mut self,
        own: &mut OwnSpeed,
        now: u64,
        to: Option<f64>,
        tempo_frames: u64,
        file_rate: u32,
        card_rate: u32,
    ) {
        while let Some((size, way, speed)) = own.leave(now as f64) {
            let gone = ExactPos::from_f64(size)
                .mul(ExactPos::from_f64(way))
                .mul(ExactPos::from_f64(f64::from(file_rate)))
                .div(ExactPos::from_f64(f64::from(card_rate.max(1))));
            let line = &mut self.head.line;
            line.anchor_pos = line.pos_exact_at(now, file_rate, card_rate).add(gone);
            line.anchor_frame = now;
            line.speed = if own.is_empty() { self.own_to } else { line.speed + speed };
        }
        if let Some(speed) = to.filter(|speed| own.is_empty() && self.head.line.target_speed() != *speed) {
            self.head.line.move_to(now, speed, tempo_frames, file_rate, card_rate);
        }
    }

    /// The deck goes on without the hand, from its exact place on the line and at its speed (rule 58).
    pub fn free_head(&self, now: u64, raw_exact: ExactPos, start_frames: u64) -> Playhead {
        let head = self.head;
        let started = head.start_heard_at > 0;
        let behind = ExactPos::from_f64(head.behind() as f64);
        let line = Line {
            start_at: if started { head.start_at() } else { now.saturating_sub(start_frames) },
            start_pos: if started { head.point } else { raw_exact.sub(behind).to_f64() },
            anchor_frame: now,
            anchor_pos: raw_exact,
            speed: head.line.speed_at(now),
            ramp: ramp_left(head.line, now, 1.0),
            push: Push::default(),
            exact_zero: false,
        };
        // Rule 13 looks for the end of the track only from here on, because a hand moves back and forth.
        Playhead { line, voice_since: now, ..head }
    }

    /// The jump that had begun before the touch, when it still goes on at `frame`.
    #[inline]
    fn blend_at(&self, frame: u64) -> Option<ActiveBlend> {
        self.head.blend.filter(|b| frame < b.end_frame())
    }

    /// True once the hand is off, the path rests, touch and release are over, and any touch fade-out ended. A deck that only
    /// comes in goes on doing that without the hand code, so `Status::hand` is false in time (rule 91).
    #[inline]
    pub fn rests(&self, path: &Path, own: &OwnSpeed) -> bool {
        let faded = self.fade_out.is_none_or(|fade_out| fade_out.alone && self.head.blend.is_none());
        !path.is_on() && path.is_resting() && own.is_empty() && faded
    }

    /// Whether the deck can go on without the hand code. Only this code knows the volume of rule 64, so a deck that plays
    /// inside such a fall, or after an arrival in it, stays here until its volume is 1 or 0.
    #[inline]
    fn is_finished(&self, path: &Path, own: &OwnSpeed, frame: u64, rise: &[f32]) -> bool {
        self.rests(path, own) && (self.head.line.speed == 0.0 || self.is_settled(frame, rise.len() as u64))
    }

    fn is_settled(&self, frame: u64, rise_frames: u64) -> bool {
        // A rise from silence is the same as after a start, so the deck can go on with it.
        let blends = self.arrival.is_some_and(|a| !a.old.is_silent() && frame.saturating_sub(a.at) < rise_frames);
        !blends && (self.part == 1.0 || self.in_hole)
    }

    /// Clamped track position belonging to `frame` for `Status::position` and `HistoryRing` (rules 32 and 63).
    pub fn position_at(&self, frame: u64, moved: Moved, file_rate: u32, card_rate: u32, len: Option<u64>) -> f64 {
        clamp_track_pos(self.real_position_at(frame, moved, file_rate, card_rate), len)
    }

    /// The same place, not cut to the track.
    fn real_position_at(&self, frame: u64, moved: Moved, file_rate: u32, card_rate: u32) -> f64 {
        // Play in slip can start on the glide of a hand (rules 11 and 90).
        if frame < self.head.still_until {
            return self.head.point;
        }
        let place = |behind: i64| self.place_minus(behind, frame, moved, file_rate, card_rate);
        let new = place(self.head.behind());
        match (self.blend_at(frame), self.head.before) {
            (Some(_), Some(before)) if new < before.start as f64 => place(before.behind),
            _ => new,
        }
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

    /// The place under the hand for `Deck::real_position`, not cut to the track.
    pub(crate) fn real_hand_position(&self) -> Option<f64> {
        let hm = self.hand_mode?;
        let loaded = self.track.as_ref()?;
        Some(hm.real_position_at(self.frame, self.moved(self.path.peek()), loaded.track.rate(), self.rate))
    }

    /// Current hand-mode speed for `Engine::current_speed`.
    pub(crate) fn hand_speed(&self) -> Option<f64> {
        let hm = self.hand_mode?;
        Some(hm.speed_at(self.frame, self.moved(self.path.peek())))
    }

    /// Adds the deck's own steps at `self.frame` to a place and speed of the path.
    #[inline]
    pub(crate) fn moved(&self, path: Step) -> Moved {
        Moved::by(path, &self.own, self.frame)
    }

    /// After a release at `self.frame`: as much of the deck's own speed as the hand still has. It comes back while the
    /// hand's speed goes (rule 59).
    fn later_part(&self, is_on: bool) -> Later {
        let to = self.speed_under_hand(is_on);
        if to == 0.0 {
            return Later::default();
        }
        let (speed, from, over) = self.path.last_release();
        Later { size: speed.abs().min(to), from, over, touch: None }
    }

    /// Begins a step of the deck's own speed to `to` at `self.frame`. The part `later` of it waits.
    fn step_own_speed(&mut self, hm: &mut HandMode, to: f64, later: Later, file_rate: u32) {
        if self.own.is_empty() {
            // During a move of the tempo, the speed reached counts.
            let reached = hm.head.line.speed_at(self.frame);
            hm.head.line.move_to(self.frame, reached, 0, file_rate, self.rate);
            hm.own_to = reached;
        }
        self.own.step(self.frame as f64, to - hm.own_to, later);
        hm.own_to = to;
    }

    /// Puts the steps that are over at `self.frame` into the deck's line, and begins a move of the tempo that waited for
    /// the end of a release (rule 65).
    #[inline]
    fn settle_own(&mut self, file_rate: u32) {
        let (now, speed) = (self.frame, self.wanted_speed());
        let Some(hm) = &mut self.hand_mode else {
            return;
        };
        let plays = matches!(self.state, State::Playing | State::Previewing);
        let to = (plays && !hm.touch_on && !self.path.is_on()).then_some(speed);
        hm.settle(&mut self.own, now, to, self.tempo_frames, file_rate, self.rate);
    }

    /// Applies due hand reports at `self.frame` and handles touch / release / exit transitions.
    pub(crate) fn sync_hand_at_frame(&mut self, snap: TrackSnap) {
        if self.hand_mode.is_none() && !self.path.next_report_at().is_some_and(|at| at <= self.frame) {
            return;
        }
        if self.path.next_report_at().is_some_and(|at| at <= self.frame) {
            self.keep_glide();
        }
        self.path.apply_due();
        self.follow_path(snap);
    }

    /// Rules 26 and 68: before the card changes, the reports still waiting up to `at` take effect now. `held` is the touch that
    /// was on before all of them.
    pub(crate) fn take_waiting_reports(&mut self, at: u64, held: Option<u64>, snap: TrackSnap) {
        self.keep_glide();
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
    /// 3. During a fall (`self.falls`): prior stop falls are untouched and keep adding to output.
    ///    An active underrun fall gives way to rule 64's position-based fade so pulling backward into decoded audio sounds.
    /// 4. During a blend of a loop (`head.blend`): it goes on, and both laps follow the hand until its end. Without its old
    ///    lap (rule 37), it is over at once.
    /// 5. During a move of the tempo (`head.line.ramp`): take the speed reached at `frame` and bring it to 0.
    /// 6. During a grain machine that gets ready (`self.preparing`): cancel and release the preparing slot immediately.
    /// 7. During any sound that isn't direct reading of the same laps: a grain machine, a natural sound, or a blend with
    ///    them. All of `self.voice` goes over to direct reading under the hand in 10 ms (rule 70).
    /// 8. During the way back of a late Exit: it goes on under the hand. One that still waits for another blend doesn't
    ///    begin, because no blend begins under the hand (rule 69). The track stays on the lap that the hand took, and what
    ///    was heard counts as it was.
    /// 9. During the last release: already inside `HandMode`; the release goes on, and the step of the touch adds to it.
    fn enter_hand_mode(&mut self, snap: TrackSnap) {
        let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate()) else {
            return;
        };
        let now = self.frame;
        // Rule 87: with slip on, the track goes on in secret from here.
        self.begin_action();
        self.leave_ghost();
        let path_origin = self.path.peek().place;
        self.ended_while_playing = None;

        // Case 6: discard any preparing grain machine before anything else.
        self.cancel_preparing();
        self.own.clear();
        // What the volume of rule 64 is now, with its change, for a sound that isn't at full volume or is silent.
        let mut old = None;

        let mut rise_at = None;
        let mut fade_out = None;
        let mut head = match (self.state, self.playback) {
            (State::Empty, _) => return,
            (State::Paused, _) | (_, Playback::None) => Playhead::standing(now, self.position),
            // Case 2: the speed is 0 at the starting point, which is what was heard until now.
            (_, Playback::StartWaiting { start_pos }) => {
                old = Some((0.0, 0.0));
                Playhead { start_heard_at: now, ..Playhead::standing(now, start_pos) }
            }
            (_, Playback::UnderrunSilent { mut head }) => {
                old = Some((0.0, 0.0));
                self.settle_laps_for_hand(&mut head);
                head.line = line_under_hand(head.line, head.line, now, file_rate, self.rate);
                head
            }
            (_, Playback::Sounding { head, rise_at: rose_at, underrun_fall, underrun_line }) => {
                old = Some(self.underrun_volume(underrun_fall));
                // Case 1: only a start that still rises counts.
                rise_at = (now < rose_at.saturating_add(self.start_frames)).then_some(rose_at);
                self.touch_a_sound(head, underrun_line, &mut fade_out, file_rate)
            }
        };
        head.pending_start_tempo = None;
        head.free_at = head.free_at.min(now);
        head.move_from(now);
        if fade_out.is_none() {
            self.clear_voice();
        }

        let is_on = self.path.is_on();
        self.playback = Playback::None;
        let mut hm = HandMode {
            head,
            own_to: head.line.speed,
            path_origin,
            rise_at,
            in_hole: false,
            seen: snap,
            arrival: None,
            part: 1.0,
            decoded: 1.0,
            loud: None,
            fade_out,
            touch_on: is_on,
            releases: self.path.releases(),
            crossed_end_frame: None,
        };
        let moved = Moved { hand: path_origin, own: 0.0, speed: 0.0 };
        let part = hm.look_at_decoded(now, moved, file_rate, self.rate);
        if let Some((volume, change)) = old
            && volume as f32 != part
        {
            hm.arrival = Some(Arrival { at: now, old: Loudness::new(now, volume, change, self.stop_frames as f64) });
        }
        // If touch and release came at the very same frame, only the release counts. A return of slip leaves the hand behind, and
        // no part of the deck's speed comes back to it (rule 91).
        let returns = !is_on && self.hand_returns();
        let (to, later) =
            if returns { (0.0, Later::default()) } else { (self.speed_under_hand(is_on), self.later_part(is_on)) };
        self.step_own_speed(&mut hm, to, later, file_rate);
        self.hand_mode = Some(hm);

        if returns {
            self.return_from_hand(snap, file_rate);
        } else if !is_on {
            self.check_loop_at_hand_release(now, file_rate);
            if let Some(cur) = self.hand_mode
                && cur.is_finished(&self.path, &self.own, self.frame, &self.rise_start)
            {
                self.exit_hand_mode(snap);
            }
        }
    }

    /// The laps when a hand comes (cases 4 and 8). Gives whether a way back begins at this very frame.
    fn settle_laps_for_hand(&mut self, head: &mut Playhead) -> bool {
        head.finish_blend_if_done(self.frame);
        let waiting = head.pending_exit.take();
        let begins = head.blend.is_none() && waiting.is_some();
        match waiting {
            Some(exit) if begins => head.begin_way_back(self.frame, exit),
            Some(_) => {
                self.history.drop_last_shift();
                head.end_loop();
            }
            None => {}
        }
        head.finish_blend_if_alone(self.frame);
        begins
    }

    /// A hand comes while the deck sounds (cases 4, 5, 7 and 8). Gives where the deck is from now on, and sets `fade_out`
    /// when something else than direct reading sounded.
    fn touch_a_sound(
        &mut self,
        mut head: Playhead,
        underrun_line: Option<Line>,
        fade_out: &mut Option<HandFadeOut>,
        file_rate: u32,
    ) -> Playhead {
        let now = self.frame;
        let source = underrun_line.unwrap_or(head.line);
        self.tidy_voice();
        let alone = head.blend.filter(|b| b.alone && self.voice.is_rising_direct(b.fade)).map(|b| b.fade);
        if let Some(fade) = head.enters.or(alone) {
            // Just after a return, the hand takes the new sound, which still comes in (rule 91).
            self.settle_laps_for_hand(&mut head);
            head.be_there();
            head.line = line_under_hand(head.line, source, now, file_rate, self.rate);
            self.clear_voice();
            *fade_out = Some(HandFadeOut { line: head.line, fade, alone: true });
            return head;
        }
        if self.settle_laps_for_hand(&mut head) {
            self.follow_jump(head, file_rate);
            self.cancel_preparing();
        } else if let (Some(lp), None) = (self.loop_on(), head.blend) {
            // There are no laps under a hand, so the machine that goes away must not jump either.
            self.on_no_loop_key_lock(lp, head, head.laps.lap, head.behind(), file_rate);
        }
        head.line = line_under_hand(head.line, source, now, file_rate, self.rate);
        if source.exact_zero {
            self.voice.rename(|behind| Source::Direct { behind });
        }
        let (behind, jump) = laps(&head, now);
        if self.key_lock_blend_frames > 0 && !self.voice.is_same_as_direct(behind, jump) {
            // What goes away slows down along the same curve as the deck itself.
            let mut line = head.line;
            line.bend_to(now, 0.0, self.touch_frames, file_rate, self.rate);
            *fade_out = Some(HandFadeOut { line, fade: self.key_lock_fade(), alone: false });
        }
        head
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
        if !is_on && matches!(self.state, State::Playing | State::Previewing) { self.wanted_speed() } else { 0.0 }
    }

    /// Handles touch-release, retouch (case 9), fade-out end, and hand-mode exit at `self.frame`.
    fn handle_hand_transitions(&mut self, snap: TrackSnap) {
        let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate()) else {
            self.hand_mode = None;
            return;
        };
        self.settle_own(file_rate);
        self.end_hand_blends();
        if self.follow_touch(snap, file_rate) {
            return;
        }
        if let Some(hm) = self.hand_mode.filter(|hm| hm.jump_begins()) {
            self.jump_in_glide(hm, snap, file_rate);
        }

        // Rule 69: no blend of a loop begins here. Once this is finished, the playing deck looks at its loop as always.
        if let Some(cur) = self.hand_mode
            && cur.is_finished(&self.path, &self.own, self.frame, &self.rise_start)
        {
            self.exit_hand_mode(snap);
        }
    }

    /// The sound begins to follow a deck that jumped in the glide `hm` after a release (rule 72).
    fn jump_in_glide(&mut self, mut hm: HandMode, snap: TrackSnap, file_rate: u32) {
        let fade = Fade::new(self.frame, self.jump_blend(file_rate));
        let moved = self.moved(self.path.peek());
        let place = hm.place_minus(hm.head.behind(), self.frame, moved, file_rate, self.rate);
        let edge = Edge::new(file_rate, self.rate);
        if edge.volume(place, hm.speed_at(self.frame, moved), snap).0 == 1.0 || self.slip.away.is_some() {
            hm.head.blend_to_deck(fade, false);
            self.hand_mode = Some(hm);
            return;
        }
        // The new place isn't decoded far enough. Both sounds of a blend have the volume of rule 64, so the old one would stop at
        // once. It falls by itself instead (rule 81), as after a return. Without a ghost of its own, slip has room for the path.
        self.slip.path.move_like(&self.path);
        self.slip.own.copy(&self.own);
        self.let_old_hand_fall(fade, snap, file_rate);
        self.slip.left_until = fade.end_frame();
        hm.head.be_there();
        self.path.move_like(&self.slip.path);
        self.own.copy(&self.slip.own);
        self.glide_like_ghost(hm, Some(fade), snap, file_rate);
    }

    /// Drops the blends that are over.
    fn end_hand_blends(&mut self) {
        let Some(hm) = &mut self.hand_mode else {
            return;
        };
        hm.head.finish_blend_if_done(self.frame);
        if hm.fade_out.is_some_and(|fo| self.frame >= fo.fade.end_frame()) {
            hm.fade_out = None;
            self.clear_voice();
        }
    }

    /// Begins a touch or a release if the hand came or went (rule 59). Case 9 too: a touch during a release adds to it, so
    /// the speed never has a corner. Gives whether the deck went back to the ghost.
    #[inline]
    fn follow_touch(&mut self, snap: TrackSnap, file_rate: u32) -> bool {
        let (is_on, releases) = (self.path.is_on(), self.path.releases());
        let Some(mut hm) = self.hand_mode else {
            return false;
        };
        if hm.touch_on == is_on && hm.releases == releases {
            return false;
        }
        let was_on = hm.touch_on;
        let tapped = !is_on && self.was_tapped();
        if (is_on && !was_on) || tapped {
            self.begin_action();
            self.leave_ghost();
        }
        let returns = self.hand_returns();
        // With a touch at the same frame, before it or after it, a release counts only when it has a second part. In slip it
        // never has one: it is a return, or the last report counts, which is the touch (rule 55).
        let released = hm.releases != releases && !returns;
        hm.releases = releases;
        if !is_on && returns {
            if tapped {
                self.step_own_speed(&mut hm, 0.0, Later::default(), file_rate);
            }
            self.hand_mode = Some(hm);
            self.return_from_hand(snap, file_rate);
            return true;
        }
        hm.touch_on = is_on;
        if is_on {
            hm.head.move_from(self.frame);
        }
        let lets_go = was_on && !is_on;
        let later = if released { self.later_part(false) } else { Later::default() };
        let has_later = released && (later.size != 0.0 || self.own.waits());
        if lets_go || has_later {
            self.step_own_speed(&mut hm, self.speed_under_hand(false), later, file_rate);
        }
        if is_on && (!was_on || has_later) {
            self.step_own_speed(&mut hm, 0.0, Later::default(), file_rate);
        }
        self.hand_mode = Some(hm);
        if lets_go {
            self.check_loop_at_hand_release(self.frame, file_rate);
        }
        false
    }

    /// Rule 69: checks the loop once at the release with the place where the hand let go, and resets laps to 0.
    fn check_loop_at_hand_release(&mut self, now: u64, file_rate: u32) {
        // Rule 91: with a ghost, the loop stays on.
        let Some(mut hm) = self.hand_mode.filter(|_| self.slip.ghost.is_none()) else {
            return;
        };
        let moved = Moved { hand: self.path.hand_place(), ..self.moved(Step::default()) };
        let release_place = hm.place_minus(hm.head.behind(), now, moved, file_rate, self.rate);
        if let Some(lp) = self.loop_on() {
            if release_place >= lp.end() {
                self.looping = None;
                self.mark = None;
                hm.head.end_loop();
            } else {
                // The loop stays on, and its laps count from 0 again.
                hm.head.start_loop(self.next_loop_id(), lp);
            }
        }
        self.hand_mode = Some(hm);
    }

    /// Leaves `HandMode` once the hand is off, the path rests, and the release is over (rules 63, 69, 70).
    fn exit_hand_mode(&mut self, snap: TrackSnap) {
        let Some(hm) = self.hand_mode.take() else {
            return;
        };
        self.clear_voice();
        let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate()) else {
            self.state = State::Empty;
            self.playback = Playback::None;
            return;
        };
        let now = self.frame;
        let moved = self.moved(self.path.peek());
        let raw_exact = hm.raw_place_exact(now, moved, file_rate, self.rate);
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
                // Rule 91: with a ghost, it stands where the hand left it.
                if let Some(lp) = self.loop_on()
                    && self.slip.ghost.is_none()
                {
                    pos = wrap_paused_pos(pos, lp, snap.len);
                }
                self.position = pos as f64;
                self.playback = Playback::None;
            }
            State::Playing | State::Previewing => {
                let mut head = hm.free_head(now, raw_exact, self.start_frames);
                match self.loop_on() {
                    Some(lp) if head.loop_id == 0 => head.start_loop(self.next_loop_id(), lp),
                    Some(_) => {}
                    None => head.end_loop(),
                }
                let comes_in =
                    hm.fade_out.filter(|fade_out| now < fade_out.fade.end_frame()).map(|fade_out| fade_out.fade);
                let rise_at =
                    hm.arrival.map(|a| a.at).or(hm.rise_at).unwrap_or_else(|| now.saturating_sub(self.start_frames));

                // Rule 24 & 64: if still in a hole of the decoder, hand off as silent so recovery waits and rises cleanly.
                let lead = hm.lead(now, moved, file_rate, self.rate);
                let volume = Edge::new(file_rate, self.rate).volume(lead, hm.speed_at(now, moved), snap).0;
                if snap.len.is_none() && (hm.in_hole || volume == 0.0) {
                    self.playback = Playback::UnderrunSilent { head };
                    return;
                }

                // Hand off seamlessly to `Playback::Sounding` with exact `ExactPos` continuity (rule 58).
                // After a return the deck can still be coming in (rule 91). It goes on with that, or waits for it.
                if let Some(fade) = comes_in {
                    if now < fade.start_frame {
                        head.enters = Some(fade);
                    } else {
                        head.come_in(fade);
                    }
                }
                self.playback = Playback::Sounding { head, rise_at, underrun_fall: None, underrun_line: None };
                let (behind, jump) = laps(&head, now);
                self.voice = match comes_in {
                    None => Voice::direct(behind, jump),
                    Some(fade) if now >= fade.start_frame => Voice::rising(Source::Direct { behind }, Some(fade)),
                    Some(_) => Voice::default(),
                };

                // Rules 12 and 63: at the end or past it, the deck pauses. The other lap of a blend still falls (rule 29).
                if let Some(l) = snap.len
                    && self.looping.is_none()
                    && head.place_at(now, self.start_frames, file_rate, self.rate) >= l as f64
                {
                    self.finish_at_end(l, true, Some(hm.crossed_end_frame.unwrap_or(now)));
                    return;
                }

                // Rule 70: after release, read directly while a grain machine gets ready, then blend (rule 50).
                if self.key_lock && self.stretch_pool.is_some() {
                    if self.wanted_speed() == 1.0 && head.line.ramp.is_none() {
                        self.voice.rename(|behind| Source::Natural { line: head.line, behind });
                    } else {
                        self.start_preparing(now, self.loop_on(), head.future_laps());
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
        self.stop_old_hand();
        let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate()) else {
            self.clear_voice();
            return;
        };
        let now = self.frame;
        let speed_now = hm.speed_at(now, moved);
        let raw_exact = hm.raw_place_exact(now, moved, file_rate, self.rate);
        // Rule 64: a sound that is silent in an undecoded hole has 0 volume and must not start a fall.
        let lead = hm.lead(now, moved, file_rate, self.rate);
        let edge = Edge::new(file_rate, self.rate);
        let decoded = hm.decoded_volume(now, lead, speed_now, snap, edge, &self.rise_start).0;
        let vol_now = hand_volume(speed_now) * f64::from(decoded);
        // The volume goes on from here, with the change that it has now.
        let change = hm.loud.map_or(0.0, |last| vol_now - last);
        let gain = Loudness::new(now, vol_now, change, self.stop_frames as f64);
        // The sound can also be about to begin at this very frame.
        if vol_now == 0.0 || hm.rise_at == Some(now) {
            self.clear_voice();
            return;
        }
        let line = Line {
            start_at: hm.rise_at.unwrap_or_else(|| now.saturating_sub(self.start_frames)),
            start_pos: raw_exact.to_f64(),
            anchor_frame: now,
            anchor_pos: raw_exact,
            speed: speed_now,
            ramp: None,
            push: Push::default(),
            exact_zero: false,
        };
        // During the blend of a touch, all sounds fall from the volume of the hand (rules 61 and 70).
        let in_fade = hm.fade_out.filter(|fo| now < fo.fade.end_frame());
        let (behind, jump) = laps(&hm.head, now);
        let fall = Fall {
            voice: Voice::of_hand(behind, jump),
            line,
            fade: in_fade.map(|fo| BlendWeight::New(fo.fade)),
            gain,
            rise_at: hm.rise_at,
            underrun_fall: None,
            curve: Curve::Stop(now),
            end: now.saturating_add(self.stop_frames as u64),
            leaving: false,
        };
        self.add_fall(fall);
        let Some(fo) = in_fade else {
            self.clear_voice();
            return;
        };
        // What goes away reads straight ahead, so it can come to the end of the track (rule 8).
        let voice = std::mem::take(&mut self.voice);
        let left = self.frames_left_in_track(&voice, &fo.line, file_rate, snap.len, self.stop_frames);
        let (fade, end) = (Some(BlendWeight::Old(fo.fade)), now.saturating_add(left as u64));
        self.add_fall(Fall { voice, line: fo.line, fade, end, ..fall });
    }

    /// Forgets the hand on `Press::Load` (rule 68).
    pub(crate) fn forget_hand_on_load(&mut self, snap: TrackSnap, with_fall: bool) {
        if self.hand_mode.is_some() {
            if with_fall {
                self.begin_hand_fall(snap);
            } else {
                self.drop_hand_mode_silent();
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
        if matches!(press, Press::Load(_) | Press::Beats(_) | Press::Quantize(_)) {
            return false;
        }

        let on = self.path.is_on();
        let heard_pos_raw = || -> f64 {
            if let Some(hm) = self.hand_mode
                && heard < hm.head.start_heard_at
            {
                let start = hm.head.start_heard_at.saturating_sub(self.start_frames);
                return self.history.starting_point(start, heard, hm.head.point);
            }
            if heard == self.frame { self.hand_position().unwrap_or(0.0) } else { self.history.get(heard).pos }
        };

        // Rules 13 and 27: at the end of the track, Play and Loop in do nothing on a paused deck.
        let paused_at_end = self.state == State::Paused
            && self.looping.is_none()
            && snap.len.is_some_and(|len| self.hand_position().is_some_and(|place| place >= len as f64));

        match *press {
            Press::Play => {
                if heard < self.ignore_before {
                    return true;
                }
                if !on && self.state == State::Paused && self.slip.ghost.is_some() {
                    self.play_returns(snap, with_fall);
                    return true;
                }
                // Under the hand, what counts is where the deck is at the release.
                if snap.len == Some(0) || (paused_at_end && !on) {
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
                            self.begin_action();
                            self.leave_ghost();
                            if with_fall {
                                self.begin_hand_fall(snap);
                            } else {
                                self.drop_hand_mode_silent();
                            }
                            self.path.forget();
                            let wrapped = match self.loop_on() {
                                Some(lp) => wrap_paused_pos(new_pos, lp, snap.len),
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
                                self.step_own_speed(&mut hm, self.wanted_speed(), Later::default(), file_rate);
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
                    // Rule 93.
                    self.slip.forget_ghost();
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
                            self.slip.forget_ghost();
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
                // Rule 67: uses the place that was heard and never moves the track under the hand.
                self.mark_loop_start(round_pause_pos(heard_pos_raw(), snap.len), snap);
                true
            }
            Press::LoopOut => {
                if heard < self.ignore_before || self.looping.is_some() {
                    return true;
                }
                let Some(on) = self.loop_until(round_pause_pos(heard_pos_raw(), snap.len) as f64, snap) else {
                    return true;
                };
                self.turn_loop_on_in_hand_mode(on);
                true
            }
            Press::LoopExit => {
                if heard < self.ignore_before {
                    return true;
                }
                // Rule 67: forgets loop and mark without moving the track under the hand.
                self.mark = None;
                let old = self.looping.take();
                // Rule 90: during a glide the deck can return.
                let back = old.and_then(|on| self.ghost_leaves_loop(on.lp, heard));
                let now = self.frame;
                if let Some(hm) = &mut self.hand_mode {
                    match back {
                        Some(to) => hm.head.leave_loop_to(now, to),
                        None => hm.head.end_loop(),
                    }
                }
                if back.is_some()
                    && let (Some(mut hm), Some(loaded)) = (self.hand_mode, &self.track)
                    && now < hm.head.still_until
                {
                    // The starting point goes along (rule 80).
                    hm.head.point = self.starting_point_in_glide(hm, hm.head.still_until, loaded.track.rate());
                    self.hand_mode = Some(hm);
                }
                true
            }
            Press::Tempo(_) | Press::Bend(_) => {
                if !take_speed(press, &mut self.tempo, &mut self.bend) {
                    return true;
                }
                let speed = self.wanted_speed();
                self.ghost_takes_speed(speed);
                // Rule 65: counts from the release, and `settle_own` begins it once the release is over. After that, each
                // press begins a new line, also one with the same tempo (rule 41).
                if let (Some(hm), Some(loaded)) = (&mut self.hand_mode, &self.track)
                    && !on
                    && !hm.touch_on
                    && self.own.is_empty()
                    && matches!(self.state, State::Playing | State::Previewing)
                {
                    let rate = loaded.track.rate();
                    hm.head.line.move_to(self.frame, speed, self.tempo_frames, rate, self.rate);
                }
                true
            }
            Press::KeyLock(kl) => {
                // Rule 65 & 70: key lock is off under the hand and counts from the release.
                self.key_lock = kl;
                true
            }
            Press::Load(_) | Press::Beats(_) | Press::Quantize(_) => false,
            // "Under a hand" ends with the release, so in the glide after it these count (rules 76 and 80).
            Press::LoopHalve | Press::LoopDouble | Press::Jump(_) => on,
            Press::LoopBeats(_) if !on && self.looping.is_some() => false,
            Press::LoopBeats(count) => {
                // Rule 94: as Loop out under a hand. Another size does nothing there (rule 76).
                let refused = heard < self.ignore_before || self.looping.is_some() || paused_at_end;
                if !refused && let Some(new) = self.automatic(round_pause_pos(heard_pos_raw(), snap.len), count, snap) {
                    self.turn_loop_on_in_hand_mode(new);
                }
                true
            }
            Press::Slip(_) => false,
        }
    }

    /// Rules 67 and 69: the loop is on, and the track stays where the hand has it.
    fn turn_loop_on_in_hand_mode(&mut self, on: SizedLoop) {
        self.begin_action();
        self.ghost_takes_loop(on.lp);
        self.looping = Some(on);
        self.mark = None;
        if !self.path.is_on() {
            let id = self.next_loop_id();
            if let Some(hm) = &mut self.hand_mode {
                hm.head.start_loop(id, on.lp);
            }
        }
    }

    pub(crate) fn drop_hand_mode_silent(&mut self) {
        self.own.clear();
        self.hand_mode = None;
        self.clear_voice();
    }

    /// Converts `Path` and `HandMode` across a sound card rate change (rules 26 and 68).
    /// Returns `true` if the deck remains in `HandMode` (so `set_rate` must not call `begin_start`).
    pub(crate) fn set_rate_hand(&mut self, old_rate: u32, new_rate: u32, snap: TrackSnap) -> bool {
        self.path.set_rate(new_rate);

        let Some(file_rate) = self.track.as_ref().map(|l| l.track.rate()) else {
            self.hand_mode = None;
            self.own = OwnSpeed::new(self.touch_frames);
            return false;
        };
        let now = self.frame;

        if let Some(mut hm) = self.hand_mode {
            // Convert the line of the deck to the new card rate around `now`, drop blends and fade-outs (rules 26 and 38).
            // Touch and release go on, each as far on its way as it was. Their time is a whole number of frames on both
            // cards, so what they have gone by now can differ a little. The line takes the difference: no jump.
            let track_frames = |own: &OwnSpeed, rate: u32| {
                ExactPos::from_f64(own.at(now as f64).place * f64::from(file_rate) / f64::from(rate))
            };
            let own_before = track_frames(&self.own, old_rate);
            self.own = self.own.on_card(now as f64, self.touch_frames, f64::from(new_rate) / f64::from(old_rate));
            let pos_now = hm
                .head
                .line
                .pos_exact_at(now, file_rate, old_rate)
                .add(own_before)
                .sub(track_frames(&self.own, new_rate));
            let speed_now = hm.head.line.speed_at(now);
            let new_ramp = ramp_left(hm.head.line, now, f64::from(new_rate) / f64::from(old_rate));
            let line = Line {
                start_at: now.saturating_sub(self.start_frames),
                start_pos: pos_now.to_f64(),
                anchor_frame: now,
                anchor_pos: pos_now,
                speed: speed_now,
                ramp: new_ramp,
                push: Push::default(),
                exact_zero: false,
            };
            // `start_heard_at` is 0: no start counts any more.
            hm.head = Playhead {
                line,
                start_heard_at: 0,
                still_until: 0,
                blend: None,
                pending_exit: None,
                before: None,
                ..hm.head
            };
            let (id, lp) = (hm.head.loop_id, hm.head.loop_spec);
            hm.head.start_loop(id, lp);
            hm.head.sound = hm.head.behind();
            hm.fade_out = None;
            hm.rise_at = None;
            hm.arrival = None;
            hm.loud = None;
            self.hand_mode = Some(hm);
            self.handle_hand_transitions(snap);
            return self.hand_mode.is_some();
        }

        self.own = OwnSpeed::new(self.touch_frames);
        false
    }

    /// Whether a blend, a fade or the hand itself is over at `f`.
    #[inline]
    fn needs_transition(&self, f: u64) -> bool {
        self.hand_mode.is_none_or(|cur| {
            cur.head.blend.is_some_and(|b| f >= b.end_frame())
                || cur.fade_out.is_some_and(|fo| f >= fo.fade.end_frame())
                || cur.jump_begins()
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

    /// Where the deck reads at `self.frame`, frame `i` of a chunk, and how loud (rules 63 and 64).
    #[inline]
    fn aim(&mut self, aims: &mut Aims, i: usize, moved: Moved, file_rate: u32, snap: TrackSnap, edge: Edge) {
        let (Some(cur), f) = (self.hand_mode, self.frame) else {
            return;
        };
        let speed = cur.speed_at(f, moved);
        let step = speed.abs().min(HAND_FILTER) * edge.ratio;
        let place = |behind: i64| cur.place_minus(behind, f, moved, file_rate, self.rate);
        let old = place(cur.head.blend.map_or(cur.head.sound, |b| b.old_behind));
        let new = cur.head.blend.map(|b| place(b.new_behind));
        let mut gain = self.hand_loudness(f, new.map_or(old, |new| old.max(new)), speed, snap, edge);
        if gain > 0.0 && speed.abs() < HAND_SILENT {
            for (points, place) in [(&mut aims.old, Some(old)), (&mut aims.new, new)] {
                if let (Some(point), Some(pos)) = (points.get_mut(i), place)
                    && in_track_bounds(pos, snap.len)
                {
                    *point = ReadPoint { pos, step };
                }
            }
        }
        // A start that still rises goes on.
        if let Some(rise_at) = cur.rise_at {
            let risen = usize::try_from(f.saturating_sub(rise_at)).unwrap_or(usize::MAX);
            if let Some(rise) = self.rise_start.get(risen) {
                gain *= rise;
            }
        }
        if let Some(g) = aims.gains.get_mut(i)
            && gain >= LOWEST_GAIN
        {
            *g = gain;
        }
    }

    /// Makes the sound under the hand from `self.frame` on, without the falls. `blend` and `fade_out` are those of
    /// `HandMode`, and none of them ends in here.
    fn make_hand_sound(
        &mut self,
        aims: &Aims,
        blend: Option<ActiveBlend>,
        fade_out: Option<HandFadeOut>,
        dst: &mut [Frame],
    ) {
        let (from, count) = (self.frame, dst.len());
        let (Some(loaded), Some(old), Some(gains)) = (&self.track, aims.old.get(..count), aims.gains.get(..count))
        else {
            dst.fill(SILENCE);
            return;
        };
        self.sinc.read_hand(&loaded.track, old, self.rate, dst, &mut self.read_scratch);
        if let (Some(b), Some(new), Some(buf)) = (blend, aims.new.get(..count), self.blend_scratch.get_mut(..count)) {
            self.sinc.read_hand(&loaded.track, new, self.rate, buf, &mut self.read_scratch);
            for (i, ((old, new), &g)) in dst.iter_mut().zip(buf.iter()).zip(gains).enumerate() {
                let [g_old, g_new] = b.fade.weights_at(from.saturating_add(i as u64));
                old[0] = (old[0] * g_old + new[0] * g_new) * g;
                old[1] = (old[1] * g_old + new[1] * g_new) * g;
            }
        } else {
            for (sample, &g) in dst.iter_mut().zip(gains) {
                sample[0] *= g;
                sample[1] *= g;
            }
        }
        // Rule 70: what sounded before the touch goes over into direct reading under the hand.
        let mut buf = [SILENCE; BLEND_CHUNK];
        if let (Some(fo), Some(before)) = (fade_out, buf.get_mut(..count)) {
            let mut reader = Reader {
                rate: self.rate,
                start_frames: self.start_frames,
                sinc: &self.sinc,
                read_scratch: &mut self.read_scratch,
                blend_scratch: &mut self.blend_scratch,
                pool: self.stretch_pool.as_mut(),
            };
            reader.read(&loaded.track, &self.voice, &fo.line, from, before);
            // Both sounds are on the same place, so both have the volume of the hand there.
            for (i, ((dir, old), &g)) in dst.iter_mut().zip(before.iter()).zip(gains).enumerate() {
                let [g_old, g_new] = fo.fade.weights_at(from.saturating_add(i as u64));
                dir[0] = old[0] * g_old * g + dir[0] * g_new;
                dir[1] = old[1] * g_old * g + dir[1] * g_new;
            }
        }
    }

    /// The blend in which the sound of a hand comes in, just after a return of slip.
    pub(crate) fn hand_comes_in(&self) -> Option<Fade> {
        // A sound that goes away is in the voice.
        self.hand_mode?.fade_out.filter(|_| self.voice.is_empty()).map(|fo| fo.fade)
    }

    /// When the sound under the hand is on one place again. A return of slip waits for that (rule 72).
    pub(crate) fn hand_is_on_one_place_at(&self) -> u64 {
        let blend = self.hand_mode.and_then(|hm| hm.head.blend);
        let ends = [blend.map(|b| b.end_frame()), self.hand_comes_in().map(|fade| fade.end_frame())];
        ends.into_iter().flatten().fold(self.frame, u64::max)
    }

    /// The hand has left, and the deck goes back. The old sound falls in `fade`, along the path of its own hand (rule 91). It is
    /// calculated here to its end, so nothing that happens to the deck can move it. Then the deck has no hand and no sound.
    pub(crate) fn let_old_hand_fall(&mut self, fade: Fade, snap: TrackSnap, file_rate: u32) {
        let (now, missing) = (self.frame, self.missing);
        let edge = Edge::new(file_rate, self.rate);
        if let Some(hm) = &mut self.hand_mode {
            // Its own speed stays at 0.
            hm.touch_on = true;
        }
        for _ in 0..self.max_fall_frames {
            self.end_hand_blends();
            let Some(hm) = self.hand_mode else {
                break;
            };
            let from = self.frame;
            let ends = [hm.head.blend.map(|b| b.end_frame()), hm.fade_out.map(|fo| fo.fade.end_frame())];
            let end = ends.into_iter().flatten().fold(fade.end_frame(), u64::min);
            let count = usize::try_from(end.saturating_sub(from)).unwrap_or(HAND_CHUNK).min(HAND_CHUNK);
            if count == 0 {
                break;
            }
            let mut aims = Aims::NOWHERE;
            for i in 0..count {
                self.frame = from.saturating_add(i as u64);
                self.settle_own(file_rate);
                let step = self.path.next_alone();
                self.aim(&mut aims, i, self.moved(step), file_rate, snap, edge);
            }
            self.frame = from;
            let mut buf = [SILENCE; HAND_CHUNK];
            if let Some(made) = buf.get_mut(..count) {
                self.make_hand_sound(&aims, hm.head.blend, hm.fade_out, made);
                for (i, sample) in made.iter_mut().enumerate() {
                    let gain = fade.weights_at(from.saturating_add(i as u64))[0];
                    *sample = sample.map(|side| side * gain);
                }
                self.falls.add_made(usize::try_from(from.saturating_sub(now)).unwrap_or(usize::MAX), made);
            }
            self.frame = from.saturating_add(count as u64);
        }
        (self.frame, self.missing) = (now, missing);
        self.path.stop_at(now);
        self.drop_hand_mode_silent();
    }

    /// The deck goes on in the glide `hm` of the ghost (rule 88). It comes in during `fade`, or rises from now on.
    pub(crate) fn glide_like_ghost(&mut self, hm: HandMode, fade: Option<Fade>, snap: TrackSnap, file_rate: u32) {
        let now = self.frame;
        let rise_at = fade.is_none().then_some(now);
        let fade_out = fade.map(|fade| HandFadeOut { line: hm.head.line, fade, alone: true });
        let mut hm = HandMode {
            rise_at,
            fade_out,
            seen: snap,
            arrival: None,
            loud: None,
            touch_on: false,
            releases: self.path.releases(),
            crossed_end_frame: None,
            ..hm
        };
        self.playback = Playback::None;
        hm.decoded = hm.look_at_decoded(now, self.moved(self.path.peek()), file_rate, self.rate);
        self.hand_mode = Some(hm);
    }

    /// Where the glide `hm` after a release, on the path of the deck, will be at the output frame `until`, with the tempo of now:
    /// the starting point of a start that is over then (rule 90). Slip has room for the path, because its ghost isn't alone.
    pub(crate) fn starting_point_in_glide(&mut self, mut hm: HandMode, until: u64, file_rate: u32) -> f64 {
        self.slip.path.move_like(&self.path);
        self.slip.own.copy(&self.own);
        let speed = Some(self.wanted_speed());
        for n in self.frame..until {
            hm.settle(&mut self.slip.own, n, speed, self.tempo_frames, file_rate, self.rate);
            self.slip.path.next_alone();
        }
        hm.settle(&mut self.slip.own, until, speed, self.tempo_frames, file_rate, self.rate);
        let moved = Moved::by(self.slip.path.peek(), &self.slip.own, until);
        // The laps count again as soon as the glide is over (rule 69).
        if let Some(lp) = self.loop_on().filter(|_| hm.rests(&self.slip.path, &self.slip.own)) {
            hm.head.laps.turn(hm.place_minus(0, until, moved, file_rate, self.rate), &lp);
        }
        hm.place_minus(hm.head.behind(), until, moved, file_rate, self.rate)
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
            let (blend, fade_out) = (hm0.head.blend, hm0.fade_out);
            let edge = Edge::new(file_rate, self.rate);
            let mut aims = Aims::NOWHERE;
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
                // A touch or a release changes nothing for the frames before it. With slip on, either can move the whole deck, so
                // it comes at the start of a chunk.
                if self.slip.on && self.path.next_report_at().is_some_and(|at| at <= f) {
                    if i > 0 {
                        break;
                    }
                    self.keep_glide();
                }
                self.path.apply_due();
                if self.follow_touch(snap, file_rate) {
                    break;
                }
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
                    let blend_of = |hm: &HandMode| hm.head.blend.map(|b| b.fade);
                    let fade_of = |hm: &HandMode| hm.fade_out.map(|fo| fo.fade);
                    let same = |hm: &HandMode| blend_of(hm) == blend_of(&hm0) && fade_of(hm) == fade_of(&hm0);
                    if !self.hand_mode.as_ref().is_some_and(same) {
                        break;
                    }
                }

                let Some(cur) = self.hand_mode else {
                    break;
                };
                let step = self.path.next();
                let moved = self.moved(step);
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

                self.record_shared_ghost(f, cur.place_minus(0, f, moved, file_rate, self.rate));
                self.aim(&mut aims, i, moved, file_rate, snap, edge);
                count += 1;
            }

            // Restore `self.frame` to `chunk_start` for `add_falls` and fade-out rendering, then advance by `count`.
            self.frame = chunk_start;
            if count == 0 {
                continue;
            }

            if let Some(dst) = out.get_mut(done..done + count) {
                self.make_hand_sound(&aims, blend, fade_out, dst);
                self.add_falls(dst);
            }

            self.go_on(count);
            done += count;

            // Check end-of-chunk transitions immediately so `status()` is block-size invariant.
            self.handle_hand_transitions(snap);
        }
        done
    }
}

/// The lap that sounds at `now`, and with a jump that goes on, its blend and the lap that it goes to.
fn laps(head: &Playhead, now: u64) -> (i64, Option<(Fade, i64)>) {
    match head.blend.filter(|b| now < b.end_frame()) {
        Some(b) => (b.old_behind, Some((b.fade, b.new_behind))),
        None => (head.sound, None),
    }
}

/// The line of the deck from `now` on, when a hand comes: from the place and speed that `sounds` has. The start stays the
/// one of `deck`, because a press can still mean it (rule 10).
fn line_under_hand(deck: Line, sounds: Line, now: u64, file_rate: u32, card_rate: u32) -> Line {
    Line {
        start_at: deck.start_at,
        start_pos: deck.start_pos,
        anchor_frame: now,
        anchor_pos: sounds.pos_exact_at(now, file_rate, card_rate),
        // As long as the track follows a hand, a nudge counts for nothing (rule 85).
        speed: sounds.own_speed_at(now),
        ramp: None,
        push: Push::default(),
        exact_zero: false,
    }
}

/// What is left at `now` of a move of the tempo, on a card with `scale` times as many frames.
fn ramp_left(line: Line, now: u64, scale: f64) -> Option<SpeedRamp> {
    let ramp = line.ramp?;
    let left = line.anchor_frame.saturating_add(ramp.len).saturating_sub(now);
    let len = (left as f64 * scale).round().max(1.0) as u64;
    (left > 0).then_some(SpeedRamp { target: ramp.target, len, soft: false })
}

/// How the deck's own speed changes under a hand (rule 59). Places are in output frames, for a speed of 1.
#[derive(Debug)]
pub(crate) struct OwnSpeed {
    /// The touches, and what comes back at once after a release.
    steps: Bends,
    /// What comes back later, oldest first. Only the last one can be without a touch.
    later: Vec<Later>,
}

/// The part of the deck's own speed that comes back while the speed of a hand that let go goes away (rule 59).
#[derive(Debug, Clone, Copy, Default)]
struct Later {
    size: f64,
    /// Output frame. Between two frames is possible.
    from: f64,
    /// How long it takes, in output frames.
    over: f64,
    /// When a hand came back before it was there. The touch takes it away again.
    touch: Option<f64>,
}

/// How many [`Later`] there can be. Each one before the last goes away within `TOUCH_MS`, so a wheel that reports every
/// 1 ms can't have more.
const LATER_ROOM: usize = 8;

impl OwnSpeed {
    /// All memory is reserved here.
    pub fn new(touch_frames: u64) -> OwnSpeed {
        OwnSpeed {
            steps: Bends::new(touch_frames.max(1) as f64, own_room(touch_frames)),
            later: Vec::with_capacity(LATER_ROOM),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.later.is_empty()
    }

    pub fn clear(&mut self) {
        self.steps.clear();
        self.later.clear();
    }

    /// Takes over all changes of `other`. Both have the same room, so this reserves nothing.
    pub fn copy(&mut self, other: &OwnSpeed) {
        self.steps.copy(&other.steps);
        self.later.clear();
        self.later.extend(other.later.iter().take(self.later.capacity()));
    }

    /// Whether a part of the last release still comes.
    fn waits(&self) -> bool {
        self.later.last().is_some_and(|last| last.touch.is_none())
    }

    /// The speed changes by `size` from `now` on: a touch or a release. The part `later` of a release waits.
    fn step(&mut self, now: f64, size: f64, later: Later) {
        let mut at_once = size;
        if let Some(last) = self.later.last_mut().filter(|last| last.touch.is_none()) {
            last.touch = Some(now);
            at_once += last.size;
            // The hand is back before any of it came.
            if now + self.steps.span() <= last.from {
                self.later.pop();
            }
        }
        // Without room, all comes back at once: too fast for a moment, but without a click.
        if later.size != 0.0 && self.later.len() < LATER_ROOM {
            at_once -= later.size;
            self.later.push(later);
        }
        if at_once != 0.0 {
            self.steps.add(now, at_once);
        }
    }

    /// Takes out a change that is over at `now`. It has gone as far as the first number times the second one, and from
    /// here on the third one stays as a speed.
    fn leave(&mut self, now: f64) -> Option<(f64, f64, f64)> {
        let span = self.steps.span();
        if let Some((t, size)) = self.steps.leave(now) {
            // As far as if it had come at once, half its time later.
            return Some((size, now - t - 0.5 * span, size));
        }
        let over = |part: &Later| now >= part.touch.map_or(part.from + part.over, |touch| touch + span);
        let part = self.later.iter().position(over).map(|i| self.later.remove(i))?;
        Some((part.size, part.way(now, span), if part.touch.is_none() { part.size } else { 0.0 }))
    }

    /// What all changes add at `now` to a speed and to a place. Those that are over must have left.
    #[inline]
    fn at(&self, now: f64) -> Step {
        let mut sum = self.steps.at(now);
        for part in &self.later {
            sum.place += part.size * part.way(now, self.steps.span());
            sum.speed += part.size * part.part(now, self.steps.span());
        }
        sum
    }

    /// The same changes for a sound card with `scale` times as many frames: each one is as far on its way at `now` as it
    /// was. Reserves memory.
    fn on_card(&self, now: f64, touch_frames: u64, scale: f64) -> OwnSpeed {
        let mut new = OwnSpeed::new(touch_frames);
        new.steps = self.steps.with_span(now, now, new.steps.span(), own_room(touch_frames));
        let touch_scale = new.steps.span() / self.steps.span();
        new.later.extend(self.later.iter().map(|part| Later {
            from: now + (part.from - now) * scale,
            over: part.over * scale,
            touch: part.touch.map(|touch| now + (touch - now) * touch_scale),
            ..*part
        }));
        new
    }
}

/// The places and weights of the Gauss-Legendre rule with six points, for the way from -1 to 1. It is exact for the product
/// of two `soft`, a polynomial of degree 10.
const GAUSS: [(f64, f64); 3] = [
    (0.238_619_186_083_196_9, 0.467_913_934_572_691_04),
    (0.661_209_386_466_264_5, 0.360_761_573_048_138_6),
    (0.932_469_514_203_152, 0.171_324_492_379_170_35),
];

impl Later {
    /// How much of it is there at `now`, from 0 to 1. A touch takes `touch_span`.
    #[inline]
    fn part(&self, now: f64, touch_span: f64) -> f64 {
        // `over` is 0 on a wheel without `smooth`, when only the place of the hand counts.
        let back = if now >= self.from + self.over { 1.0 } else { soft((now - self.from) / self.over) };
        self.touch.map_or(back, |touch| back * (1.0 - soft((now - touch) / touch_span)))
    }

    /// The sum of [`Later::part`] over time until `now`.
    #[inline]
    fn way(&self, now: f64, touch_span: f64) -> f64 {
        if now <= self.from {
            return 0.0;
        }
        // Without the touch, from the integral of `soft`.
        let alone = |now: f64| {
            let x = ((now - self.from) / self.over).clamp(0.0, 1.0);
            self.over * x * x * x * x * (2.5 + x * (x - 3.0)) + (now - self.from - self.over).max(0.0)
        };
        let Some(touch) = self.touch else {
            return alone(now);
        };
        let sum = |from: f64, to: f64| {
            let (middle, half) = (0.5 * (from + to), 0.5 * (to - from));
            let both = |x: f64| self.part(middle - half * x, touch_span) + self.part(middle + half * x, touch_span);
            if half > 0.0 { half * GAUSS.iter().map(|&(x, weight)| weight * both(x)).sum::<f64>() } else { 0.0 }
        };
        // Each of the two pieces is one polynomial.
        let (from, to) = (touch.max(self.from), now.min(touch + touch_span));
        let there = (self.from + self.over).clamp(from, to.max(from));
        alone(touch) + sum(from, there) + sum(there, to)
    }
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
        Beats, Deck, Hand, KEY_LOCK_BLEND_MS, KEY_LOCK_READY_MS, LOOP_LONG_MS, Loaded, Loop, Press, RELEASE_MS,
        Stamped, Stretch, TOUCH_MS, Track, Wheel, soft,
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
                push: Push::default(),
                exact_zero: false,
            };
            exact_pos = line(deck.frame, exact_pos).pos_exact_at(deck.frame + free, file_rate, rate);
            deck.frame += free;

            let mut hm = HandMode {
                head: Playhead { line: line(deck.frame, exact_pos), ..Playhead::standing(deck.frame, 0.0) },
                own_to: 1.0,
                path_origin: 0.0,
                rise_at: None,
                in_hole: false,
                seen: TrackSnap { len: None, decoded: 0 },
                part: 1.0,
                decoded: 1.0,
                arrival: None,
                loud: None,
                fade_out: None,
                touch_on: false,
                releases: 0,
                crossed_end_frame: None,
            };
            let touch = deck.frame;
            deck.step_own_speed(&mut hm, 0.0, Later::default(), file_rate);
            deck.hand_mode = Some(hm);
            for frame in touch + 1..=touch + hold + touch_frames {
                deck.frame = frame;
                deck.settle_own(file_rate);
                if frame == touch + hold {
                    let mut hm = deck.hand_mode.unwrap();
                    deck.step_own_speed(&mut hm, 1.0, Later::default(), file_rate);
                    deck.hand_mode = Some(hm);
                }
            }
            assert!(deck.own.is_empty());
            let hm = deck.hand_mode.unwrap();
            assert_eq!(hm.head.line.speed, 1.0);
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
            // The hand moves at normal speed when it lets go of a paused deck, and the glide is over at 11,032. The deck
            // starts at 10,010 and has its speed at 10,490.
            deck.press(stamp(10_010, 10_010, Press::Play)).unwrap();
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

    /// When the hand of [`push_along`] lets go, on a card with 48,000 frames per second.
    const LET_GO: u64 = 64_000;

    /// A deck with a hand that comes at 60,000, moves at `speed` and lets go at [`LET_GO`].
    fn push_along(wheel: Wheel, speed: f64, stretch: Option<crate::MakeStretch>, presses: &[(u64, Press)]) -> Engine {
        let data = low_notes_track(48_000, 4.0);
        let mut deck = Engine::with_key_lock(48_000, stretch);
        deck.set_wheel(wheel);
        deck.press(stamp(0, 0, Press::Load(loaded_frames(48_000, &data, Beats::default())))).unwrap();
        for (at, press) in presses {
            deck.press(stamp(*at, *at, press.clone())).unwrap();
        }
        for at in (60_000..=LET_GO).step_by(50) {
            let gone = speed * (at - 60_000) as f64 / 48_000.0;
            deck.hand(Hand { touch: 1, at, gone, on: at < LET_GO }).unwrap();
        }
        deck
    }

    /// The status at each frame from [`LET_GO`] on, `frames` of them.
    fn after_letting_go(deck: &mut Engine, frames: usize) -> Vec<crate::Status> {
        deck.render(&mut vec![SILENCE; LET_GO as usize]);
        let next = |_| {
            let status = deck.status();
            deck.render(&mut [SILENCE]);
            status
        };
        (0..frames).map(next).collect()
    }

    /// Rule 59, "A hand that still moves", written down once more: the speed `n` frames after [`LET_GO`]. `hands` are the
    /// frames of the next touch, the next release and so on, also counted from there. Those hands don't move.
    fn speed_after(n: f64, wheel: Wheel, speed: f64, tempo: f64, hands: &[f64]) -> f64 {
        let gap = wheel.gap * 48.0;
        let hand = |n: f64| speed * (1.0 - soft((n - gap) / 960.0));
        let deck = |&[release, touch]: &[f64; 2]| {
            let w = (hand(release + gap) / tempo).abs().min(1.0);
            let touched = soft((n - touch) / 480.0);
            let at_once = (1.0 - w) * (soft((n - release) / 480.0) - touched);
            tempo * (at_once + w * soft((n - release - gap) / 960.0) * (1.0 - touched))
        };
        let times: Vec<f64> = [0.0].iter().chain(hands).chain(&[1e9]).copied().collect();
        hand(n) + times.as_chunks::<2>().0.iter().map(deck).sum::<f64>()
    }

    /// The speeds are the ones of [`speed_after`], and the place is their sum.
    fn check_speeds(all: &[crate::Status], wheel: Wheel, speed: f64, tempo: f64, hands: &[f64]) {
        let label = format!("{wheel:?}, a hand at {speed}, the deck at {tempo}, then {hands:?}");
        let mut place = all[0].position;
        for (n, status) in all.iter().enumerate() {
            let wanted = speed_after(n as f64, wheel, speed, tempo, hands);
            assert!((status.speed - wanted).abs() < 1e-9, "{label}: {} for {wanted} at {n}", status.speed);
            assert!((status.position - place).abs() < 2e-3, "{label}: {} for {place} at {n}", status.position);
            // In the middle of a curve, this sum is off by up to a twelfth of the slope.
            if let Some(next) = all.get(n + 1) {
                place += 0.5 * (status.speed + next.speed);
            }
        }
        assert!((all[all.len() - 1].position - place).abs() < 1e-6, "{label}: the place at the end");
    }

    #[test]
    fn a_hand_that_moves_when_it_lets_go_gives_its_speed_over_to_the_deck() {
        for wheel in [Wheel::TRACKPAD, Wheel::JOG] {
            for (speed, tempo) in
                [(1.0, 1.0), (0.5, 1.0), (-0.5, 1.0), (3.0, 1.0), (-6.0, 1.0), (1.0, 1.08), (1.0, 0.9)]
            {
                let mut deck = push_along(wheel, speed, None, &[(0, Press::Tempo(tempo - 1.0)), (0, Press::Play)]);
                let all = after_letting_go(&mut deck, 2200);
                check_speeds(&all, wheel, speed, 1.0 + (tempo - 1.0), &[]);
                let (low, high) = (speed.min(0.0), speed.max(tempo));
                for (n, status) in all.iter().enumerate() {
                    assert!((low - 1e-9..=high + 1e-9).contains(&status.speed), "{speed}: {} at {n}", status.speed);
                    // The hand and the deck are ready at the same frame.
                    assert_eq!(status.hand, n < (wheel.gap * 48.0) as usize + 960, "{speed} at {n}");
                }
                assert_eq!(all[all.len() - 1].speed, 1.0 + (tempo - 1.0));
            }
        }
    }

    #[test]
    fn a_hand_that_comes_back_takes_both_parts_of_the_deck_away() {
        for wheel in [Wheel::TRACKPAD, Wheel::JOG] {
            let gap = (wheel.gap * 48.0) as u64;
            for speed in [1.0, 0.5, -0.5, 3.0] {
                // At the frame of the release, twice before the second part begins, and then early and late in it.
                for touch in [0, 20, gap / 2, gap + 300, gap + 700] {
                    let hands = [touch, touch + gap + 84, touch + gap + 334, touch + gap + 3000];
                    let mut deck = push_along(wheel, speed, None, &[(0, Press::Play)]);
                    for (i, at) in hands.iter().enumerate() {
                        let hand = Hand { touch: 2 + i as u64 / 2, at: LET_GO + at, gone: 0.0, on: i % 2 == 0 };
                        deck.hand(hand).unwrap();
                    }
                    let all = after_letting_go(&mut deck, 6000);
                    check_speeds(&all, wheel, speed, 1.0, &hands.map(|at| at as f64));
                    assert_eq!(all[all.len() - 1].speed, 1.0);
                }
            }
        }
    }

    /// Rule 59: when the hand has no glide, the second part takes `smooth`, like the averaged path.
    #[test]
    fn without_a_glide_the_second_part_takes_smooth() {
        let data = low_notes_track(48_000, 1.0);
        // The hand goes along and stops 72 frames before the release, which is just a `gap`. Its average still moves. Or
        // it is still or not there, and only the release of a second touch arrives: 36 frames further in a `gap`.
        let cases =
            [(288.0, false, false), (288.0, true, false), (0.0, true, false), (288.0, true, true), (0.0, true, true)];
        for (smooth, only_place, no_touch) in cases {
            let mut deck = Engine::new(48_000);
            deck.set_wheel(Wheel { gap: 1.5, smooth: smooth / 48.0 });
            for press in [Press::Load(loaded_frames(48_000, &data, Beats::default())), Press::Play] {
                deck.press(stamp(0, 0, press)).unwrap();
            }
            // Without a touch before it, the deck is at its speed. It gives the part away and gets it back.
            for at in (9000..=9928).step_by(58).take(if no_touch { 0 } else { 99 }) {
                let gone = if only_place { 0.0 } else { (at - 9000) as f64 / 48_000.0 };
                deck.hand(Hand { touch: 1, at, gone, on: true }).unwrap();
            }
            let (touch, further) = if only_place { (2, 36.0) } else { (1, 928.0) };
            deck.hand(Hand { touch, at: 10_000, gone: further / 48_000.0, on: false }).unwrap();
            deck.render(&mut vec![SILENCE; 10_001]);

            let way = |n: f64| if n >= smooth { 1.0 } else { soft(n / smooth) };
            let hand = |n: f64| if only_place { 0.5 * (way(n) - way(n - 72.0)) } else { 1.0 - way(n) };
            // Without `smooth`, the speed just before counts.
            let w = if smooth == 0.0 { 0.5 } else { hand(72.0) };
            for n in 1..1000 {
                let (got, n) = (deck.status().speed, f64::from(n));
                let first = if no_touch { 1.0 - w * soft(n / 480.0) } else { (1.0 - w) * soft(n / 480.0) };
                let wanted = hand(n) + first + w * way(n - 72.0);
                assert!((got - wanted).abs() < 1e-9, "{smooth}, {only_place}: {got} for {wanted} at {n}");
                deck.render(&mut [SILENCE]);
            }
        }
    }

    /// More touches in 10 ms than there is room for, from a contact that bounces.
    #[test]
    fn a_contact_that_bounces_after_a_push_makes_no_jump() {
        let mut deck = push_along(Wheel::JOG, 1.0, None, &[(0, Press::Play)]);
        for i in 0..40 {
            let at = LET_GO + 80 + 12 * i;
            deck.hand(Hand { touch: 2 + i / 2, at, gone: 0.0, on: i % 2 == 0 }).unwrap();
        }
        let all = after_letting_go(&mut deck, 4000);
        for pair in all.windows(2) {
            assert!((pair[1].speed - pair[0].speed).abs() < 0.03, "{} to {}", pair[0].speed, pair[1].speed);
        }
        assert_eq!(all[all.len() - 1].speed, 1.0);
        assert!(!all[all.len() - 1].hand);
    }

    /// Rule 59: a still hand and a paused deck have no second part. So all is as it was before that rule.
    #[test]
    fn nothing_of_the_deck_waits_after_a_still_hand_or_on_a_paused_deck() {
        for wheel in [Wheel::TRACKPAD, Wheel::JOG] {
            for (speed, presses) in [(0.0, vec![(0, Press::Play)]), (1.0, vec![]), (-6.0, vec![])] {
                let mut deck = push_along(wheel, speed, None, &presses);
                deck.render(&mut vec![SILENCE; LET_GO as usize]);
                for _ in 0..2000 {
                    deck.render(&mut [SILENCE]);
                    assert!(deck.own.later.is_empty(), "{wheel:?}, a hand at {speed}");
                }
            }
        }
    }

    #[test]
    fn presses_just_after_a_moving_hand_let_go() {
        for wheel in [Wheel::TRACKPAD, Wheel::JOG] {
            let rest = (wheel.gap * 48.0) as u64 + 960;
            // Rule 65: a move of the tempo waits until both parts are there, and then goes straight.
            for at in [10, 500, rest - 1] {
                let presses = [(0, Press::Play), (LET_GO + 1, Press::Tempo(-0.1)), (LET_GO + at, Press::Tempo(0.1))];
                let all = after_letting_go(&mut push_along(wheel, 1.0, None, &presses), 3000);
                for (n, status) in all.iter().enumerate() {
                    let wanted = 1.0 + 0.1 * (n.saturating_sub(rest as usize) as f64 / 480.0).min(1.0);
                    assert!((status.speed - wanted).abs() < 1e-9, "{wheel:?}, {at}: {} at {n}", status.speed);
                }
            }
            // Rule 5: Pause stops the deck, with nothing left for the next start.
            for at in [10, 500, rest - 1] {
                let presses = [(0, Press::Play), (LET_GO + at, Press::Play), (LET_GO + 3000, Press::Play)];
                let mut deck = push_along(wheel, 1.0, None, &presses);
                let all = after_letting_go(&mut deck, 4000);
                let paused = &all[at as usize + 1..3000];
                assert!(paused.iter().all(|s| s.speed == 0.0 && s.position == paused[0].position && !s.hand));
                assert!(all[3001..].iter().all(|s| s.speed == 1.0 && !s.hand), "{wheel:?}, {at}");
                assert!(deck.own.is_empty());
            }
            // Play on a deck that was paused at the release begins a whole step of its own.
            let play = 100;
            let all = after_letting_go(&mut push_along(wheel, 0.5, None, &[(LET_GO + play, Press::Play)]), 3000);
            for (n, status) in all.iter().enumerate() {
                let deck = soft((n as f64 - play as f64) / 480.0);
                let hand = 0.5 * (1.0 - soft((n as f64 - wheel.gap * 48.0) / 960.0));
                assert!((status.speed - deck - hand).abs() < 1e-9, "{wheel:?}: {} at {n}", status.speed);
            }
        }
    }

    /// Rules 69 and 70: no blend and no grain machine until the later one of both parts is over.
    #[test]
    fn a_loop_and_key_lock_wait_for_the_second_part() {
        for wheel in [Wheel::TRACKPAD, Wheel::JOG] {
            let rest = (wheel.gap * 48.0) as usize + 960;
            // The hand comes at about 63,600 of the track, and the end of the loop is 200 frames after its release.
            let presses = [
                (0, Press::Tempo(0.06)),
                (0, Press::KeyLock(true)),
                (0, Press::Play),
                (50_000, Press::LoopIn),
                (59_900, Press::LoopOut),
            ];
            let mut deck = push_along(wheel, 1.06, Some(make_stub), &presses);
            deck.render(&mut vec![SILENCE; LET_GO as usize]);
            let looping = deck.status().looping.expect("a loop");
            for n in 0..rest {
                assert!(deck.status().hand && deck.preparing.is_none(), "{wheel:?} at {n}");
                assert!((deck.status().speed - 1.06).abs() < 1e-9, "{wheel:?} at {n}");
                assert!(deck.hand_mode.is_some_and(|hm| hm.head.blend.is_none()), "{wheel:?} at {n}");
                deck.render(&mut [SILENCE]);
            }
            assert!(!deck.status().hand && deck.preparing.is_some(), "{wheel:?}");
            deck.render(&mut vec![SILENCE; 48_000]);
            assert!(deck.voice.main_slot().is_some(), "{wheel:?}: key lock is back");
            assert_eq!(deck.status().looping, Some(looping));
            assert!(deck.status().position < looping.end() + 1.0);
        }
    }

    #[test]
    fn a_new_card_in_the_middle_of_the_second_part_changes_nothing() {
        for wheel in [Wheel::TRACKPAD, Wheel::JOG] {
            for rate in [44_100, 96_000] {
                // Before it, in it, and in the touch that takes it away.
                for (at, touch) in [(50, None), (1000, None), (1100, Some(1000))] {
                    let mut deck = push_along(wheel, 0.5, None, &[(0, Press::Play)]);
                    if let Some(touch) = touch {
                        deck.hand(Hand { touch: 2, at: LET_GO + touch, gone: 0.0, on: true }).unwrap();
                    }
                    deck.render(&mut vec![SILENCE; (LET_GO + at) as usize]);
                    let before = deck.status();
                    deck.set_rate(rate);
                    let after = deck.status();
                    assert!((before.speed - after.speed).abs() < 1e-9, "{} to {}", before.speed, after.speed);
                    assert!((before.position - after.position).abs() < 1e-6);
                    let ms = |frames: u64| (frames * u64::from(rate) / 48_000) as usize;
                    deck.render(&mut vec![SILENCE; ms(200)]);
                    let n = at as f64 + 200.0;
                    let wanted = speed_after(n, wheel, 0.5, 1.0, &touch.map_or(vec![], |touch| vec![touch as f64]));
                    let got = deck.status().speed;
                    // The touch takes a whole number of frames on both cards, and 200 frames aren't whole on this one.
                    assert!((got - wanted).abs() < 5e-3, "{wheel:?} {rate} {at}: {got} for {wanted}");
                    deck.render(&mut vec![SILENCE; ms(4000)]);
                    assert_eq!(deck.status().speed, if touch.is_some() { 0.0 } else { 1.0 });
                }
            }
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
            assert!(deck.voice.main_slot().is_some(), "{rate}");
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
        assert!(deck.voice.main_slot().is_some());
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
        deck.set_loop_blend(LOOP_LONG_MS);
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
        d2.set_loop_blend(LOOP_LONG_MS);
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
        // Touch mid-blend, then finish track at 49_152 so rule 37 cuts the loop and sets `rebase_on_end`.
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
        d3.set_loop_blend(LOOP_LONG_MS);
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
