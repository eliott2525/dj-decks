use crate::laps::Laps;
use crate::loops::{BLEND_CHUNK, blend_frames};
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
    /// How the laps of that loop count, seen from lap 0. Without a loop, the material goes straight on from there.
    pub laps: Laps,
    /// The longest blend at a jump of that loop, in milliseconds (rule 31).
    pub blend_ms: f64,
    /// The last lap that was in the grains when the setting changed, and the length that it and the ones before it keep.
    pub begun: (u64, f64),
    /// The deck doesn't make the jump to this lap any more, but the grains have it. So the machine leaves there.
    pub cancelled: Option<u64>,
}

/// Without a loop there is no rest to look at: the material goes straight on.
fn laps_of(looping: Option<Loop>, laps: Laps) -> Laps {
    if looping.is_some() { laps } else { Laps::straight(laps.base) }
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
    run_up: u64,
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
        let run_up = machine.run_up().min(lead) as u64;
        StretchSlot {
            machine,
            hop,
            reach,
            behind,
            lead,
            run_up,
            mat_buf: vec![SILENCE; reach.saturating_mul(2)].into_boxed_slice(),
            win_start: 0,
            valid_end: 0,
            grain_out: vec![SILENCE; hop].into_boxed_slice(),
            busy: false,
            session: GrainSession::default(),
        }
    }

    /// Starts a fresh preparation session at `prep_at`, finishing at `prep_at + ready_frames`.
    pub fn start_session(&mut self, prep_at: u64, ready_frames: u64, looping: Option<Loop>, laps: Laps, blend_ms: f64) {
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
            laps: laps_of(looping, laps),
            blend_ms,
            begun: (0, blend_ms),
            cancelled: None,
        };
    }

    /// This machine gets ready, and a jump changed that its grains already contain. So it begins again. The grains come as
    /// close together as while it plays, if that is what it takes to be ready when it would have been.
    pub fn restart(&mut self, now: u64, ready_frames: u64, looping: Option<Loop>, laps: Laps, blend_ms: f64) {
        let shortest = (self.lead as u64).saturating_mul(self.hop as u64).min(ready_frames);
        let ready_at = self.session.ready_at.max(now.saturating_add(shortest));
        self.start_session(now, ready_at.saturating_sub(now), looping, laps, blend_ms);
    }

    /// Whether the material of this machine has the laps of `looping` in it and no other jump, counted as `laps`.
    pub fn plays(&self, looping: Option<Loop>, laps: Laps) -> bool {
        self.goes_round(looping, laps) && self.session.cancelled.is_none()
    }

    /// The same, also when the deck has cancelled a jump that is in the material.
    pub fn goes_round(&self, looping: Option<Loop>, laps: Laps) -> bool {
        self.session.looping == looping && self.session.laps == laps_of(looping, laps)
    }

    /// Whether a grain has already read material frame `mat` or a later one.
    pub fn has_read(&self, mat: i64) -> bool {
        self.session.grains_done > 0 && self.session.last_center.saturating_add(self.reach as i64) > mat
    }

    /// Changes the loop of the material that no grain has read yet, from `from_mat` on.
    pub fn set_loop(&mut self, looping: Option<Loop>, laps: Laps, blend_ms: f64, from_mat: i64) {
        self.session =
            GrainSession { looping, laps: laps_of(looping, laps), blend_ms, begun: (0, blend_ms), ..self.session };
        self.invalidate_from(from_mat);
    }

    /// Changes the length of the blends that no grain has read yet (rule 52).
    pub fn set_blend(&mut self, ms: f64, file_rate: u32, card_rate: u32) {
        let (Some(lp), laps) = (self.session.looping, self.session.laps) else {
            return;
        };
        let longest = blend_frames(self.session.blend_ms.max(ms), lp, file_rate, card_rate) as i64;
        let read = if self.session.grains_done == 0 {
            0
        } else {
            let end = self.session.last_center.saturating_add(self.reach as i64).saturating_add(longest);
            laps.last_begun(&lp, straight_at_mat(end, laps.base, file_rate, card_rate))
        };
        let next = laps.start_of(&lp, read.saturating_add(1));
        let from_mat = first_mat_for_straight(next, laps.base, file_rate, card_rate).saturating_sub(longest);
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
        // belongs at `ready_at + behind + (g - lead) * hop`, which can be before the start itself. The grains of the run-up
        // lie two hops apart before the first one that comes after them.
        let first = self.session.grains_done.max(self.run_up);
        let before = (first - self.session.grains_done).saturating_mul(2 * self.hop as u64) as i64;
        let n_g_128 = i128::from(self.session.ready_at)
            + i128::from(self.behind as u64)
            + (i128::from(first) - i128::from(self.lead as u64)) * i128::from(self.hop as u64);
        let n_g = n_g_128.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;

        let raw_track = line.pos_exact_at_signed(n_g, file_rate, card_rate);
        let u_g = if file_rate == card_rate {
            raw_track.to_f64()
        } else {
            raw_track.mul(ExactPos::ratio(card_rate.max(1), file_rate)).to_f64()
        };
        let target_m = if u_g.is_finite() { u_g.round().clamp(-1e15, 1e15) as i64 - before } else { 0 };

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

/// The deck's two grain machines. A third is never needed: one plays or is on its way out, and one gets ready.
///
/// Getting ready takes `KEY_LOCK_READY_MS` (60 ms), and it begins once the machine that played is over. All ways out are
/// shorter than that: a stop, key lock that goes off, and the blend of a jump. Only a way back at the end of the track can
/// be longer, and then its fall is calculated early ([`crate::falls::Falls::free_machines`]).
#[derive(Debug)]
pub(crate) struct StretchPool {
    pub slots: [StretchSlot; 2],
}

impl StretchPool {
    pub fn new(rate: u32, make: MakeStretch) -> StretchPool {
        StretchPool { slots: [StretchSlot::new(make(rate)), StretchSlot::new(make(rate))] }
    }

    /// Picks a free slot (`0` or `1`).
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
pub(crate) fn straight_at_mat(m: i64, base_behind: i64, file_rate: u32, card_rate: u32) -> f64 {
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
pub(crate) fn first_mat_for_straight(target_straight: f64, base_behind: i64, file_rate: u32, card_rate: u32) -> i64 {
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
    let laps = session.laps;
    let base_behind = laps.base;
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
        let k = laps.last_begun(&lp, s_cur);
        let next_lap = k.saturating_add(1);
        let target_next = laps.start_of(&lp, next_lap);
        let j_next = first_mat_for_straight(target_next, base_behind, file_rate, card_rate);
        let b_mat = blend_frames(session.blend_ms_of(next_lap), lp, file_rate, card_rate) as i64;
        let blend_start = j_next.saturating_sub(b_mat);

        if cur < blend_start {
            let seg_end = end.min(blend_start).max(cur.saturating_add(1));
            let seg_len = usize::try_from(seg_end - cur).unwrap_or(1).min(total - done);
            let behind_k = laps.behind_at(lp.length, k);
            if let Some(out_slice) = dst.get_mut(done..done + seg_len) {
                sinc.read_material(track, behind_k, cur, card_rate, out_slice, read_scratch);
            }
            cur = cur.saturating_add(seg_len as i64);
            done += seg_len;
        } else {
            let seg_end = end.min(j_next).max(cur.saturating_add(1));
            let seg_len = usize::try_from(seg_end - cur).unwrap_or(1).min(total - done);
            let old_behind = laps.behind_at(lp.length, k);
            let new_behind = laps.behind_at(lp.length, next_lap);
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
