use crate::loops::{BLEND_CHUNK, blend_frames, lap_at_place};
use crate::place::{ExactPos, Line};
use crate::sinc::{SincScratch, SincTable};
use crate::{Frame, Loop, MakeStretch, SILENCE, Stretch, TEMPO_MAX, Track, blend_at};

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

    /// This machine gets ready, and a jump changed that its grains already contain. So it begins again. The grains come as
    /// close together as while it plays, if that is what it takes to be ready when it would have been.
    pub fn restart(&mut self, now: u64, ready_frames: u64, looping: Option<Loop>, base_behind: u64, blend_ms: f64) {
        let shortest = (self.lead as u64).saturating_mul(self.hop as u64).min(ready_frames);
        let ready_at = self.session.ready_at.max(now.saturating_add(shortest));
        self.start_session(now, ready_at.saturating_sub(now), looping, base_behind, blend_ms);
    }

    /// Whether the material of this machine has the laps of `looping` in it and no other jump, counted from `base_behind`.
    pub fn plays(&self, looping: Option<Loop>, base_behind: u64) -> bool {
        self.session.looping == looping && self.session.base_behind == base_behind && self.session.cancelled.is_none()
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

/// Holds the deck's two grain machines.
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
}

impl StretchPool {
    pub fn new(rate: u32, make: MakeStretch) -> StretchPool {
        StretchPool { slots: [StretchSlot::new(make(rate)), StretchSlot::new(make(rate))] }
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
