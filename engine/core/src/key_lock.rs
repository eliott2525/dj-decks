use crate::falls::{BlendWeight, Weights};
use crate::loops::{BLEND_CHUNK, Fade, blend_frames, lap_at_place};
use crate::place::{ExactPos, Line};
use crate::sinc::{SincScratch, SincTable};
use crate::{Frame, Loop, MakeStretch, SILENCE, Stretch, TEMPO_MAX, Track, blend_at};

/// Active reading mode for key lock (rules 49, 50 and 51).
#[derive(Debug, Clone, Copy)]
pub(crate) enum VoiceMode {
    /// Reads directly along `head.line` (pitch follows speed). Needs no grain machine.
    Direct,
    /// Reads at normal pitch (speed 1.0) along `line`. Needs no grain machine.
    Natural { line: Line },
    /// Reads from active grain machine `slot`.
    Stretched { slot: usize },
    /// 10 ms blend from Direct or Natural into a grain machine (rules 49 and 50).
    ToStretched(Entry),
    /// 10 ms blend from an outgoing key-lock voice to Direct (rule 50).
    ToDirect { from: OutgoingVoice, fade: Fade },
    /// Blend from a grain machine to a new natural sound, while the other machine gets ready (rule 51).
    Reenter(Reentry),
}

/// Non-stretched voice participating in a transition.
#[derive(Debug, Clone, Copy)]
pub(crate) enum BaseVoice {
    Direct,
    Natural { line: Line },
}

/// A grain machine that takes over from another way of reading.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Entry {
    pub from: BaseVoice,
    pub slot: usize,
    pub fade: Fade,
}

/// A natural sound that takes over from a grain machine, which goes on with what it knew.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reentry {
    pub slot: usize,
    /// The blend in which the machine was still coming in, if this one began during it. The sound that the machine was
    /// replacing falls on its own.
    pub entry: Option<Fade>,
    /// Where the natural sound reads.
    pub line: Line,
    /// The lap that the natural sound jumps to. `None` when there is no jump: then it plays the laps that the deck is on,
    /// with their blends.
    pub lap: Option<u64>,
    /// With a way back in it, the machine stays (rule 29).
    pub fade: Fade,
    /// Output frame where only one of the two is left.
    pub until: u64,
}

/// Voice fading out while blending into Direct reading (rule 50).
#[derive(Debug, Clone, Copy)]
pub(crate) enum OutgoingVoice {
    Natural { line: Line },
    Stretched { slot: usize },
    ToStretched(Entry),
    Reenter(Reentry),
}

/// Where one part of a voice comes from.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Source {
    /// The track along `line`, on the laps that the deck is on, with their blends.
    Deck { line: Line },
    /// The track along `line`, on one lap.
    Lap { line: Line, behind: u64 },
    /// A grain machine. `leaves` is the output frame where its weights end it, if they do.
    Machine { slot: usize, leaves: Option<u64> },
}

/// One of the sounds that are added to make a voice.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Part {
    pub source: Source,
    pub weights: Weights,
}

impl Entry {
    fn parts(&self, deck_line: Line, weights: Weights, leaves: Option<u64>) -> [Part; 2] {
        let line = match self.from {
            BaseVoice::Direct => deck_line,
            BaseVoice::Natural { line } => line,
        };
        [
            Part { source: Source::Deck { line }, weights: weights.with(BlendWeight::Old(self.fade)) },
            Part {
                source: Source::Machine { slot: self.slot, leaves },
                weights: weights.with(BlendWeight::New(self.fade)),
            },
        ]
    }
}

impl Reentry {
    /// Volumes `[machine, natural]` at output `frame`.
    #[inline]
    pub fn weights_at(&self, frame: u64) -> [f32; 2] {
        let [old, new] = self.fade.weights_at(frame);
        [self.entry.map_or(old, |entry| old * entry.weights_at(frame)[1]), new]
    }

    fn parts(&self, weights: Weights, leaves: Option<u64>) -> [Part; 2] {
        let source = match self.lap {
            Some(behind) => Source::Lap { line: self.line, behind },
            None => Source::Deck { line: self.line },
        };
        let leaves = if self.fade.back.is_some() {
            leaves
        } else {
            let end = self.fade.end_frame();
            Some(leaves.map_or(end, |other| other.min(end)))
        };
        let mut machine = weights.with(BlendWeight::Old(self.fade));
        if let Some(entry) = self.entry {
            machine = machine.with(BlendWeight::New(entry));
        }
        [
            Part { source, weights: weights.with(BlendWeight::New(self.fade)) },
            Part { source: Source::Machine { slot: self.slot, leaves }, weights: machine },
        ]
    }
}

impl VoiceMode {
    /// Grain machine slot currently producing heard sound in this mode, if any.
    pub fn active_slot(&self) -> Option<usize> {
        match *self {
            VoiceMode::Direct | VoiceMode::Natural { .. } => None,
            VoiceMode::Stretched { slot }
            | VoiceMode::ToStretched(Entry { slot, .. })
            | VoiceMode::Reenter(Reentry { slot, .. }) => Some(slot),
            VoiceMode::ToDirect { from, .. } => match from {
                OutgoingVoice::Natural { .. } => None,
                OutgoingVoice::Stretched { slot }
                | OutgoingVoice::ToStretched(Entry { slot, .. })
                | OutgoingVoice::Reenter(Reentry { slot, .. }) => Some(slot),
            },
        }
    }

    /// The grain machine that is the voice, or is about to be. One that is on its way out doesn't count.
    pub fn main_slot(&self) -> Option<usize> {
        match *self {
            VoiceMode::Stretched { slot } | VoiceMode::ToStretched(Entry { slot, .. }) => Some(slot),
            _ => None,
        }
    }

    /// Output frame where the current transition blend finishes, if any.
    pub fn blend_end_frame(&self) -> Option<u64> {
        match self {
            VoiceMode::ToStretched(entry) => Some(entry.fade.end_frame()),
            VoiceMode::ToDirect { fade, .. } => Some(fade.end_frame()),
            VoiceMode::Reenter(reentry) => Some(reentry.until),
            VoiceMode::Direct | VoiceMode::Natural { .. } | VoiceMode::Stretched { .. } => None,
        }
    }

    /// The sounds that this voice adds up, each with its weights. `deck_line` is where direct reading reads.
    pub fn parts(&self, deck_line: Line) -> [Option<Part>; 3] {
        let all = Weights::default();
        let deck = |line, weights| Part { source: Source::Deck { line }, weights };
        let machine = |slot, weights, leaves| Part { source: Source::Machine { slot, leaves }, weights };
        match self {
            VoiceMode::Direct => [Some(deck(deck_line, all)), None, None],
            VoiceMode::Natural { line } => [Some(deck(*line, all)), None, None],
            VoiceMode::Stretched { slot } => [Some(machine(*slot, all, None)), None, None],
            VoiceMode::ToStretched(entry) => {
                let [a, b] = entry.parts(deck_line, all, None);
                [Some(a), Some(b), None]
            }
            VoiceMode::Reenter(reentry) => {
                let [a, b] = reentry.parts(all, None);
                [Some(a), Some(b), None]
            }
            VoiceMode::ToDirect { from, fade } => {
                let new = Some(deck(deck_line, all.with(BlendWeight::New(*fade))));
                let old = all.with(BlendWeight::Old(*fade));
                let leaves = Some(fade.end_frame());
                match from {
                    OutgoingVoice::Natural { line } => [new, Some(deck(*line, old)), None],
                    OutgoingVoice::Stretched { slot } => [new, Some(machine(*slot, old, leaves)), None],
                    OutgoingVoice::ToStretched(entry) => {
                        let [a, b] = entry.parts(deck_line, old, leaves);
                        [new, Some(a), Some(b)]
                    }
                    OutgoingVoice::Reenter(reentry) => {
                        let [a, b] = reentry.parts(old, leaves);
                        [new, Some(a), Some(b)]
                    }
                }
            }
        }
    }
}

/// A stopped stretched sound still falling (rules 5, 29, 43 and 54).
/// At most one stretched fall is kept live; if a second overlaps an 80 ms chained fall, the older finishes early
/// into the fall ring so two grain machines are always enough.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StretchedFall {
    pub slot: usize,
    /// Trajectory frozen when the fall began (rule 43).
    pub line: Line,
    pub weights: Weights,
    pub rise_at: u64,
    pub underrun_fall: Option<u64>,
    /// Where the 10 ms of a stop began. `None` when the weights alone end the sound.
    pub stop_at: Option<u64>,
    pub end: u64,
    /// True if this fall reads from `falls.leaving` rather than the current track.
    pub leaving: bool,
}

/// Grain timing and loop context for one active or preparing grain machine session.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GrainSession {
    /// Output frame where preparation started (`F_prep`).
    pub prep_at: u64,
    /// Output frame where the first playable grain completes (`F_ready = F_prep + ready_frames`).
    pub ready_at: u64,
    /// Total grains executed since `begin` (`0..lead` are lead grains; `>= lead` are playable).
    pub grains_done: u64,
    /// Material frame center `M_{g-1}` of the most recently executed grain (valid when `grains_done > 0`).
    pub last_center: i64,
    /// First output frame covered by `grain_out` (valid when `grains_done > lead`).
    pub buf_start_frame: u64,
    /// Loop joined in the material stream of this session.
    pub looping: Option<Loop>,
    /// Straight-line `base_behind` offset of this session's material stream.
    pub base_behind: u64,
    /// The longest blend at a jump of that loop, in milliseconds (rule 31).
    pub blend_ms: f64,
    /// The last lap that was in the grains when the setting changed, and the length that it and the ones before it keep.
    pub begun: (u64, f64),
    /// The deck doesn't make the jump to this lap any more, but the grains have it. So the machine leaves there.
    pub cancelled: Option<u64>,
}

impl GrainSession {
    /// The longest blend at the jump to `lap`, in milliseconds.
    pub fn blend_ms_of(&self, lap: u64) -> f64 {
        if lap <= self.begun.0 { self.begun.1 } else { self.blend_ms }
    }
}

/// One grain machine with its preallocated material and output buffers.
pub(crate) struct StretchSlot {
    machine: Box<dyn Stretch>,
    /// Cached once in `with_key_lock` / `set_rate` so only `begin` and `grain` are called while playing.
    pub hop: usize,
    pub reach: usize,
    pub behind: usize,
    pub lead: usize,
    /// Contiguous material window `[win_start, win_start + 2 * reach)` passed to `Stretch::grain`.
    mat_buf: Box<[Frame]>,
    win_start: i64,
    /// End of valid cached frames inside `mat_buf` (`win_start <= valid_end <= win_start + 2 * reach`).
    valid_end: i64,
    /// Output frames completed by the most recent grain (`len == hop`).
    grain_out: Box<[Frame]>,
    pub busy: bool,
    pub session: GrainSession,
}

impl std::fmt::Debug for StretchSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StretchSlot")
            .field("hop", &self.hop)
            .field("reach", &self.reach)
            .field("behind", &self.behind)
            .field("lead", &self.lead)
            .field("busy", &self.busy)
            .field("session", &self.session)
            .finish()
    }
}

impl StretchSlot {
    fn new(machine: Box<dyn Stretch>) -> StretchSlot {
        let hop = machine.hop().max(1);
        let reach = machine.reach();
        let behind = machine.behind();
        let lead = machine.lead();
        StretchSlot {
            machine,
            hop,
            reach,
            behind,
            lead,
            mat_buf: vec![SILENCE; reach.saturating_mul(2)].into_boxed_slice(),
            win_start: 0,
            valid_end: 0,
            grain_out: vec![SILENCE; hop].into_boxed_slice(),
            busy: false,
            session: GrainSession::default(),
        }
    }

    /// Starts a fresh preparation session at `prep_at`, finishing at `prep_at + ready_frames`.
    pub fn start_session(
        &mut self,
        prep_at: u64,
        ready_frames: u64,
        looping: Option<Loop>,
        base_behind: u64,
        blend_ms: f64,
    ) {
        self.busy = true;
        self.win_start = 0;
        self.valid_end = 0;
        let ready_at = prep_at.saturating_add(ready_frames);
        self.session = GrainSession {
            prep_at,
            ready_at,
            grains_done: 0,
            last_center: 0,
            buf_start_frame: ready_at,
            looping,
            base_behind,
            blend_ms,
            begun: (0, blend_ms),
            cancelled: None,
        };
    }

    /// Whether the material of this machine has the laps of `looping` in it, counted from `base_behind`.
    pub fn has_loop(&self, looping: Option<Loop>, base_behind: u64) -> bool {
        looping.is_some()
            && self.session.looping == looping
            && self.session.base_behind == base_behind
            && self.session.cancelled.is_none()
    }

    /// Whether a grain has already read material frame `mat` or a later one.
    pub fn has_read(&self, mat: i64) -> bool {
        self.session.grains_done > 0 && self.session.last_center.saturating_add(self.reach as i64) > mat
    }

    /// Changes the loop of the material that no grain has read yet, from `from_mat` on.
    pub fn set_loop(&mut self, looping: Option<Loop>, base_behind: u64, blend_ms: f64, from_mat: i64) {
        self.session = GrainSession { looping, base_behind, blend_ms, begun: (0, blend_ms), ..self.session };
        self.invalidate_from(from_mat);
    }

    /// Changes the length of the blends that no grain has read yet (rule 52).
    pub fn set_blend(&mut self, ms: f64, file_rate: u32, card_rate: u32) {
        let (Some(lp), base) = (self.session.looping, self.session.base_behind) else {
            return;
        };
        let longest = blend_frames(self.session.blend_ms.max(ms), lp, file_rate, card_rate) as i64;
        let read = if self.session.grains_done == 0 {
            0
        } else {
            let end = self.session.last_center.saturating_add(self.reach as i64).saturating_add(longest);
            lap_at_place(lp, straight_at_mat(end, base, file_rate, card_rate))
        };
        let next = lp.start.saturating_add(lp.behind(read.saturating_add(1))) as f64;
        let from_mat = first_mat_for_straight(next, base, file_rate, card_rate).saturating_sub(longest);
        self.session.begun = (read, self.session.blend_ms_of(read));
        self.session.blend_ms = ms;
        self.invalidate_from(from_mat);
    }

    pub fn release(&mut self) {
        self.busy = false;
        self.win_start = 0;
        self.valid_end = 0;
    }

    /// Invalidates cached material from material frame `from_mat` onwards (used when a loop changes ahead).
    pub fn invalidate_from(&mut self, from_mat: i64) {
        if from_mat < self.valid_end {
            self.valid_end = from_mat.max(self.win_start);
        }
    }

    /// Output frame at which the next lead grain must execute, or `None` if all lead grains are done.
    /// Spreads `lead` grains evenly across `(prep_at, ready_at)` independent of block size (rule 52).
    pub fn next_lead_frame(&self) -> Option<u64> {
        let g = self.session.grains_done;
        if g >= self.lead as u64 {
            return None;
        }
        let span = self.session.ready_at.saturating_sub(self.session.prep_at);
        let offset = (u128::from(g + 1) * u128::from(span)) / u128::from(self.lead as u64 + 1);
        Some(self.session.prep_at.saturating_add(offset as u64))
    }

    /// Runs any lead grains scheduled at or before `frame`.
    #[allow(clippy::too_many_arguments)]
    pub fn step_prepare(
        &mut self,
        frame: u64,
        track: &Track,
        line: &Line,
        card_rate: u32,
        sinc: &SincTable,
        read_scratch: &mut SincScratch,
        blend_scratch: &mut [Frame],
    ) {
        // Bounded by `self.lead`.
        for _ in 0..self.lead {
            let Some(due) = self.next_lead_frame() else {
                break;
            };
            if due > frame {
                break;
            }
            self.run_next_grain(track, line, card_rate, sinc, read_scratch, blend_scratch);
        }
    }

    /// Executes the next grain (`session.grains_done`), reusing overlapping cached material in `mat_buf`.
    #[allow(clippy::too_many_arguments)]
    pub fn run_next_grain(
        &mut self,
        track: &Track,
        line: &Line,
        card_rate: u32,
        sinc: &SincTable,
        read_scratch: &mut SincScratch,
        blend_scratch: &mut [Frame],
    ) {
        if self.session.grains_done == 0 {
            self.machine.begin();
        }
        let file_rate = track.rate();
        // First complete frame after `begin` is `n_0 - behind + lead * hop = ready_at`, so grain `g`'s middle
        // belongs at `ready_at + behind + (g - lead) * hop`, which can be before the start itself.
        let n_g_128 = i128::from(self.session.ready_at)
            + i128::from(self.behind as u64)
            + (i128::from(self.session.grains_done) - i128::from(self.lead as u64)) * i128::from(self.hop as u64);
        let n_g = n_g_128.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;

        let raw_track = line.pos_exact_at_signed(n_g, file_rate, card_rate);
        let u_g = if file_rate == card_rate {
            raw_track.to_f64()
        } else {
            let inv_ratio =
                ExactPos::from_f64(f64::from(card_rate.max(1))).div(ExactPos::from_f64(f64::from(file_rate.max(1))));
            raw_track.mul(inv_ratio).to_f64()
        };
        let target_m = if u_g.is_finite() { u_g.round().clamp(-1e15, 1e15) as i64 } else { 0 };

        // Enforce the Stretch contract: `moved` is in `0..=2*hop` and always equals `m_center - last_center`.
        let (m_center, moved) = if self.session.grains_done == 0 {
            (target_m, self.hop)
        } else {
            let lo = self.session.last_center;
            let hi = self.session.last_center.saturating_add((2 * self.hop) as i64);
            let clamped = target_m.clamp(lo, hi);
            let delta = usize::try_from(clamped - lo).unwrap_or(self.hop);
            (clamped, delta)
        };

        // Update the rolling material window `[m_center - reach, m_center + reach)` keeping all still-valid frames.
        let win_len = self.mat_buf.len();
        if win_len > 0 {
            let new_start = m_center.saturating_sub(self.reach as i64);
            let new_end = new_start.saturating_add(win_len as i64);
            let keep_start = self.win_start.max(new_start);
            let keep_end = self.valid_end.min(new_end);

            if keep_start < keep_end {
                let src_off = usize::try_from(keep_start - self.win_start).unwrap_or(0);
                let dst_off = usize::try_from(keep_start - new_start).unwrap_or(0);
                let keep_len = usize::try_from(keep_end - keep_start).unwrap_or(0);
                if src_off + keep_len <= win_len && dst_off + keep_len <= win_len {
                    self.mat_buf.copy_within(src_off..src_off + keep_len, dst_off);
                }
                if dst_off > 0
                    && let Some(prefix) = self.mat_buf.get_mut(..dst_off)
                {
                    fill_material(
                        track,
                        &self.session,
                        new_start,
                        card_rate,
                        sinc,
                        read_scratch,
                        blend_scratch,
                        prefix,
                    );
                }
                let suffix_off = dst_off + keep_len;
                if suffix_off < win_len
                    && let Some(suffix) = self.mat_buf.get_mut(suffix_off..win_len)
                {
                    fill_material(track, &self.session, keep_end, card_rate, sinc, read_scratch, blend_scratch, suffix);
                }
            } else {
                fill_material(
                    track,
                    &self.session,
                    new_start,
                    card_rate,
                    sinc,
                    read_scratch,
                    blend_scratch,
                    &mut self.mat_buf,
                );
            }
            self.win_start = new_start;
            self.valid_end = new_end;
        }

        self.machine.grain(&self.mat_buf, moved, &mut self.grain_out);
        self.session.last_center = m_center;
        if self.session.grains_done >= self.lead as u64 {
            let q = self.session.grains_done - self.lead as u64;
            self.session.buf_start_frame = self.session.ready_at.saturating_add(q.saturating_mul(self.hop as u64));
        }
        self.session.grains_done = self.session.grains_done.saturating_add(1);
    }

    /// Reads `dst.len()` output frames starting at `frame0` (`>= session.ready_at`), firing new grains as needed.
    #[allow(clippy::too_many_arguments)]
    pub fn render_frames(
        &mut self,
        frame0: u64,
        track: &Track,
        line: &Line,
        card_rate: u32,
        sinc: &SincTable,
        read_scratch: &mut SincScratch,
        blend_scratch: &mut [Frame],
        dst: &mut [Frame],
    ) {
        if dst.is_empty() {
            return;
        }
        // Finish any remaining lead grains first (only needed if `ready_frames == 0`).
        for _ in 0..self.lead {
            if self.session.grains_done >= self.lead as u64 {
                break;
            }
            self.run_next_grain(track, line, card_rate, sinc, read_scratch, blend_scratch);
        }

        let mut done = 0usize;
        let total = dst.len();
        // Fixed upper bound: at most one grain per frame plus initial catch-up.
        let max_iters = total.saturating_add(4);
        for _ in 0..max_iters {
            if done >= total {
                break;
            }
            let f = frame0.saturating_add(done as u64);
            let need_grain = self.session.grains_done <= self.lead as u64
                || f >= self.session.buf_start_frame.saturating_add(self.hop as u64);
            if need_grain {
                self.run_next_grain(track, line, card_rate, sinc, read_scratch, blend_scratch);
                continue;
            }
            let off = usize::try_from(f.saturating_sub(self.session.buf_start_frame)).unwrap_or(self.hop);
            if off >= self.hop {
                self.run_next_grain(track, line, card_rate, sinc, read_scratch, blend_scratch);
                continue;
            }
            let take = (self.hop - off).min(total - done);
            if let (Some(src), Some(out)) = (self.grain_out.get(off..off + take), dst.get_mut(done..done + take)) {
                out.copy_from_slice(src);
            }
            done += take;
        }
    }
}

/// Holds the deck's two grain machines and the scratch buffer for a stretched fall.
///
/// Why two grain machines are always enough and a third can never be needed:
/// - Natural and direct reading need no grain machine.
/// - Preparing a grain machine takes `KEY_LOCK_READY_MS` (60 ms) before it can produce heard sound.
/// - Every transition that retires a playing machine ends sooner than 60 ms: a stop fall lasts `STOP_MS` (10 ms),
///   a switch to direct reading lasts `KEY_LOCK_BLEND_MS` (10 ms), and a late-loop or Exit re-entry blend lasts at
///   most `LOOP_LONG_MS` (40 ms), and only then the other machine begins to get ready. An Exit during a late loop's blend keeps the playing machine and discards the other.
/// - Stopping, switching key lock off, or loading during preparation discards the preparing machine immediately,
///   because it has produced no heard sound yet.
/// - Therefore at most one machine is ever playing or fading out, and at most one is ever preparing.
#[derive(Debug)]
pub(crate) struct StretchPool {
    pub slots: [StretchSlot; 2],
    /// Scratch buffer for rendering a stretched fall before multiplying by its stop curve.
    pub fall_scratch: Box<[Frame]>,
}

impl StretchPool {
    pub fn new(rate: u32, max_fall_frames: usize, make: MakeStretch) -> StretchPool {
        let s0 = StretchSlot::new(make(rate));
        let s1 = StretchSlot::new(make(rate));
        StretchPool { slots: [s0, s1], fall_scratch: vec![SILENCE; max_fall_frames.max(1)].into_boxed_slice() }
    }

    /// Rebuilds both grain machines for a new sound card rate (never called during a block).
    pub fn rebuild(&mut self, rate: u32, max_fall_frames: usize, make: MakeStretch) {
        // Release the scratch buffer first so peak memory stays low during reallocation.
        self.fall_scratch = Box::new([]);
        self.slots = [StretchSlot::new(make(rate)), StretchSlot::new(make(rate))];
        self.fall_scratch = vec![SILENCE; max_fall_frames.max(1)].into_boxed_slice();
    }

    /// Picks a free slot (`0` or `1`). Always succeeds because two machines are always enough.
    pub fn alloc_free(&self) -> Option<usize> {
        if !self.slots[0].busy {
            Some(0)
        } else if !self.slots[1].busy {
            Some(1)
        } else {
            None
        }
    }

    pub fn release(&mut self, slot: usize) {
        if let Some(s) = self.slots.get_mut(slot) {
            s.release();
        }
    }

    /// Extra track frames ahead of the current position that the grain machine reads (rule 53). It counts the fastest tempo,
    /// so it is one number for a machine and two rates.
    pub fn extra_lookahead_frames(&self, file_rate: u32, card_rate: u32) -> f64 {
        let ratio = f64::from(file_rate) / f64::from(card_rate.max(1));
        let s = &self.slots[0];
        let behind_track = s.behind as f64 * (1.0 + TEMPO_MAX) * ratio;
        let reach_track = s.reach as f64 * ratio;
        behind_track + reach_track + SincTable::reach(file_rate, card_rate) as f64
    }
}

/// Straight track position (relative to `base_behind`) of material frame `m` at normal pitch and `card_rate`.
pub(crate) fn straight_at_mat(m: i64, base_behind: u64, file_rate: u32, card_rate: u32) -> f64 {
    if file_rate == card_rate {
        (i128::from(m) - i128::from(base_behind)) as f64
    } else {
        let num = i128::from(m) * i128::from(file_rate);
        let den = i128::from(card_rate.max(1));
        let q = num.div_euclid(den) - i128::from(base_behind);
        let r = num.rem_euclid(den);
        q as f64 + (r as f64) / (den as f64)
    }
}

/// Smallest material frame `m` whose straight track position is at or after `target_straight`.
pub(crate) fn first_mat_for_straight(target_straight: f64, base_behind: u64, file_rate: u32, card_rate: u32) -> i64 {
    let raw_target = target_straight + base_behind as f64;
    if file_rate == card_rate {
        return raw_target.ceil().clamp(-1e15, 1e15) as i64;
    }
    let est = (raw_target * f64::from(card_rate.max(1)) / f64::from(file_rate.max(1))).ceil();
    let mut m = est.clamp(-1e15, 1e15) as i64;
    for _ in 0..8 {
        if straight_at_mat(m, base_behind, file_rate, card_rate) < target_straight {
            m = m.saturating_add(1);
        } else if straight_at_mat(m.saturating_sub(1), base_behind, file_rate, card_rate) >= target_straight {
            m = m.saturating_sub(1);
        } else {
            break;
        }
    }
    m
}

/// Fills `dst` with material frames `[m_start, m_start + dst.len())` at normal pitch and `card_rate`,
/// with loop laps already joined by exact `blend_at` curves (rule 51).
#[allow(clippy::too_many_arguments)]
fn fill_material(
    track: &Track,
    session: &GrainSession,
    m_start: i64,
    card_rate: u32,
    sinc: &SincTable,
    read_scratch: &mut SincScratch,
    blend_scratch: &mut [Frame],
    dst: &mut [Frame],
) {
    if dst.is_empty() {
        return;
    }
    let base_behind = session.base_behind;
    let Some(lp) = session.looping else {
        sinc.read_material(track, base_behind, m_start, card_rate, dst, read_scratch);
        return;
    };
    let file_rate = track.rate();
    let total = dst.len();
    let end = m_start.saturating_add(total as i64);
    let mut cur = m_start;
    let mut done = 0usize;

    // Bounded by `total` because each iteration advances `cur` by at least 1 frame.
    for _ in 0..total {
        if done >= total || cur >= end {
            break;
        }
        let s_cur = straight_at_mat(cur, base_behind, file_rate, card_rate);
        let k = lap_at_place(lp, s_cur);
        let next_lap = k.saturating_add(1);
        let target_next = lp.start.saturating_add(lp.behind(next_lap)) as f64;
        let j_next = first_mat_for_straight(target_next, base_behind, file_rate, card_rate);
        let b_mat = blend_frames(session.blend_ms_of(next_lap), lp, file_rate, card_rate) as i64;
        let blend_start = j_next.saturating_sub(b_mat);

        if cur < blend_start {
            let seg_end = end.min(blend_start).max(cur.saturating_add(1));
            let seg_len = usize::try_from(seg_end - cur).unwrap_or(1).min(total - done);
            let behind_k = base_behind.saturating_add(lp.behind(k));
            if let Some(out_slice) = dst.get_mut(done..done + seg_len) {
                sinc.read_material(track, behind_k, cur, card_rate, out_slice, read_scratch);
            }
            cur = cur.saturating_add(seg_len as i64);
            done += seg_len;
        } else {
            let seg_end = end.min(j_next).max(cur.saturating_add(1));
            let seg_len = usize::try_from(seg_end - cur).unwrap_or(1).min(total - done);
            let old_behind = base_behind.saturating_add(lp.behind(k));
            let new_behind = base_behind.saturating_add(lp.behind(next_lap));
            if b_mat <= 0 {
                if let Some(out_slice) = dst.get_mut(done..done + seg_len) {
                    sinc.read_material(track, new_behind, cur, card_rate, out_slice, read_scratch);
                }
            } else {
                let b_len = usize::try_from(b_mat).unwrap_or(1);
                let max_chunk = blend_scratch.len().clamp(1, BLEND_CHUNK);
                let mut b_done = 0usize;
                // Bounded by `seg_len`.
                while b_done < seg_len {
                    let chunk = (seg_len - b_done).min(max_chunk);
                    let m_chunk = cur.saturating_add(b_done as i64);
                    if let (Some(out_chunk), Some(new_buf)) =
                        (dst.get_mut(done + b_done..done + b_done + chunk), blend_scratch.get_mut(..chunk))
                    {
                        sinc.read_material(track, old_behind, m_chunk, card_rate, out_chunk, read_scratch);
                        sinc.read_material(track, new_behind, m_chunk, card_rate, new_buf, read_scratch);
                        let idx0 = usize::try_from(m_chunk.saturating_sub(blend_start)).unwrap_or(usize::MAX);
                        for (i, (old, new)) in out_chunk.iter_mut().zip(new_buf.iter()).enumerate() {
                            let [g_old, g_new] = blend_at(idx0.saturating_add(i), b_len);
                            old[0] = old[0] * g_old + new[0] * g_new;
                            old[1] = old[1] * g_old + new[1] * g_new;
                        }
                    }
                    b_done += chunk;
                }
            }
            cur = cur.saturating_add(seg_len as i64);
            done += seg_len;
        }
    }
}
