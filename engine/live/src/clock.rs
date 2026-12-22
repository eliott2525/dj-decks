use crate::Nanos;

/// Half a second in nanoseconds. A `leaves` time further ahead than this is never believed.
pub(crate) const MAX_CARD_DELAY_NS: u64 = 500_000_000;

/// Forward steps longer than this are treated as a computer sleep rather than skipped audio blocks.
pub(crate) const SLEEP_THRESHOLD_NS: f64 = 2_000_000_000.0;

/// Bandwidth of the delay-locked loop that smooths block timestamps and tracks clock drift, in Hz.
const DLL_BANDWIDTH_HZ: f64 = 1.0;

/// Maximum clock rate offset the loop will follow (1% around the nominal sample rate).
const MAX_RATE_DRIFT: f64 = 0.01;

/// Re-anchor `origin_ns` once relative times exceed this (~1.15 days) to keep `f64` precision sub-nanosecond.
const REANCHOR_NS: f64 = 1e14;

/// Maximum number of confirmed clock segments kept so delayed presses made before a jump use the old clock.
const MAX_SEGMENTS: usize = 16;

/// Upper bound on consecutive uncertain blocks that may hold presses back (prevents starvation on a broken clock).
const MAX_HOLD_BLOCKS: u8 = 16;

/// What one block's timing update produced.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClockStep {
    /// Estimated `leaves` of this block's first frame, on the caller's clock.
    pub leaves_start: Nanos,
    /// Estimated `leaves` of the frame right after this block, on the caller's clock.
    pub leaves_end: Nanos,
    /// Smoothed card delay (`t_est - now`), in nanoseconds.
    pub est_delay_ns: f64,
    /// Raw card delay (`raw_leaves - now`) when this block's `leaves` was accepted.
    pub raw_delay_ns: Option<f64>,
    /// Whether this block produced a trusted delay reading (not a rejected timestamp).
    pub trusted_reading: bool,
    /// Whether `leaves_start` is a trusted deadline from the card (used to detect blocks ready too late).
    pub has_deadline: bool,
    /// Moment when a newly accepted timeline shift began, or `now` for normal blocks.
    pub off_start_now: Nanos,
    /// Whether presses should wait until the clock jump/wake is confirmed.
    pub hold_presses: bool,
    /// Blocks skipped by a confirmed forward jump of the card (already deduplicated against a prior late block).
    pub skipped_blocks: u64,
}

/// One continuous clock segment between jumps.
#[derive(Debug, Clone, Copy)]
struct Segment {
    /// Wall-clock time of the first block of this segment.
    start_now: Nanos,
    /// Exclusive end output frame of this segment.
    end_frame: u64,
    /// Origin used for `end_leaves_rel` in this segment.
    origin_ns: Nanos,
    /// Estimated `leaves` of `end_frame` relative to `origin_ns`.
    end_leaves_rel: f64,
    /// Estimated nanoseconds per output frame in this segment.
    ns_per_frame: f64,
    /// Estimated card delay in this segment, in nanoseconds.
    card_delay_ns: f64,
}

impl Segment {
    const EMPTY: Self =
        Self { start_now: 0, end_frame: 0, origin_ns: 0, end_leaves_rel: 0.0, ns_per_frame: 1.0, card_delay_ns: 0.0 };

    fn raw_frame_at(&self, when: Nanos) -> f64 {
        let when_rel = (i128::from(when) - i128::from(self.origin_ns)) as f64;
        self.end_frame as f64 + (when_rel - self.end_leaves_rel) / self.ns_per_frame
    }

    fn render_time_of_frame(&self, frame: u64) -> Nanos {
        let delta_frames = (i128::from(frame) - i128::from(self.end_frame)) as f64;
        let rel = self.end_leaves_rel - self.card_delay_ns + delta_frames * self.ns_per_frame;
        let total = i128::from(self.origin_ns) + rel.round() as i128;
        total.clamp(0, i128::from(u64::MAX)) as u64
    }
}

/// Mapping of a press's `when` timestamp onto the clock segment that was valid then.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FrameMapping {
    /// Output frame leaving the speaker at `when`, bounded above by the segment's end or `cur`.
    pub raw_frame: f64,
    /// The chosen segment, used to compute the wall-clock render moment of `at`.
    segment: Segment,
}

impl FrameMapping {
    pub(crate) fn render_time_of_frame(&self, frame: u64) -> Nanos {
        self.segment.render_time_of_frame(frame)
    }
}

#[derive(Debug, Clone, Copy)]
struct Candidate {
    /// Running smoothed estimate of the candidate timeline's latest `leaves`, relative to `origin_ns`.
    est_t: f64,
    /// Length of the block that produced `est_t`.
    last_len: u64,
    /// Consecutive blocks agreeing with this candidate timeline (1..=3; 4 switches).
    streak: u8,
    /// `now` of the first block in this candidate streak.
    first_now: Nanos,
    /// Block size of the first block in this candidate streak.
    first_len: u64,
    /// Snapshot of the previous segment right before the streak began, in case the candidate confirms.
    prev_segment: Segment,
    /// True when `now` jumped or the old clock is impossible at `now`, so presses wait for confirmation.
    hold_presses: bool,
    /// Forward skip in nanoseconds shared by both `leaves` and `now` (0 for pure latency changes or backward jumps).
    skipped_ns: f64,
    /// True if the block immediately before this jump was already counted as late (prevents double-counting one hole).
    prev_block_late: bool,
}

/// Tracks the relationship between output frames and the computer's clock.
///
/// Uses a second-order delay-locked loop so microsecond jitter moves frames by much less than one frame
/// while a slow drift (0.01%) is tracked with zero steady-state error. Rejects timestamps outside
/// `[now, now + 0.5s]` or more than 10% of the previous block away from prediction until 4 blocks in a row agree.
/// Keeps recent confirmed clock segments so delayed presses made before a jump use the clock that was valid then.
#[derive(Debug)]
pub(crate) struct ClockModel {
    rate: u32,
    nominal_ns_per_frame: f64,
    ns_per_frame: f64,
    initialized: bool,
    origin_ns: Nanos,
    prev_t_est: f64,
    prev_now_rel: f64,
    prev_len: u64,
    candidate: Option<Candidate>,
    hold_blocks: u8,
    segments: [Segment; MAX_SEGMENTS],
    seg_count: usize,
}

impl ClockModel {
    pub(crate) fn new(rate: u32) -> Self {
        let rate = rate.max(1);
        let nominal = 1e9 / f64::from(rate);
        Self {
            rate,
            nominal_ns_per_frame: nominal,
            ns_per_frame: nominal,
            initialized: false,
            origin_ns: 0,
            prev_t_est: 0.0,
            prev_now_rel: 0.0,
            prev_len: 0,
            candidate: None,
            hold_blocks: 0,
            segments: [Segment::EMPTY; MAX_SEGMENTS],
            seg_count: 0,
        }
    }

    pub(crate) fn is_initialized(&self) -> bool {
        self.initialized
    }

    pub(crate) fn is_holding_presses(&self) -> bool {
        self.candidate.is_some_and(|c| c.hold_presses) && self.hold_blocks <= MAX_HOLD_BLOCKS
    }

    /// Maps `when` to the clock segment that was valid at that moment.
    pub(crate) fn map_when(&self, when: Nanos, cur_frame: u64) -> FrameMapping {
        if self.seg_count == 0 {
            let block_ns = self.nominal_ns_per_frame;
            let seg = Segment {
                start_now: self.origin_ns,
                end_frame: cur_frame,
                origin_ns: self.origin_ns,
                end_leaves_rel: self.prev_t_est,
                ns_per_frame: block_ns,
                card_delay_ns: self.prev_t_est.max(0.0),
            };
            let raw = seg.raw_frame_at(when).min(cur_frame as f64);
            return FrameMapping { raw_frame: raw, segment: seg };
        }

        // Walk from newest segment to oldest; the newest segment with `start_now <= when` was active at `when`.
        let mut chosen_idx = 0usize;
        for idx in (0..self.seg_count).rev() {
            if let Some(seg) = self.segments.get(idx)
                && seg.start_now <= when
            {
                chosen_idx = idx;
                break;
            }
        }
        let seg = self.segments.get(chosen_idx).copied().unwrap_or(Segment::EMPTY);
        let is_current = chosen_idx + 1 == self.seg_count;
        // Historical segments cannot project past their end frame; the current segment cannot exceed frames not yet made.
        let ceiling = if is_current { cur_frame as f64 } else { seg.end_frame as f64 };
        let raw_frame = seg.raw_frame_at(when).min(ceiling);
        FrameMapping { raw_frame, segment: seg }
    }

    pub(crate) fn update(
        &mut self,
        now: Nanos,
        leaves: Option<Nanos>,
        cur_frame: u64,
        block_len: u64,
        prev_block_late: bool,
    ) -> ClockStep {
        let block_ns = block_len as f64 * self.nominal_ns_per_frame;

        if !self.initialized {
            self.origin_ns = now;
            self.prev_now_rel = 0.0;
            match leaves {
                Some(t) if is_sane(t, now) => {
                    let t_rel = self.rel(t);
                    self.initialized = true;
                    self.prev_t_est = t_rel;
                    self.prev_len = block_len;
                    self.push_segment(Segment {
                        start_now: now,
                        end_frame: cur_frame.saturating_add(block_len),
                        origin_ns: self.origin_ns,
                        end_leaves_rel: t_rel + block_len as f64 * self.ns_per_frame,
                        ns_per_frame: self.ns_per_frame,
                        card_delay_ns: t_rel.max(0.0),
                    });
                    return self.make_step(t_rel, block_len, now, Some(t_rel), true, true, now, false, 0);
                }
                Some(_) => {
                    // Impossible timestamp on the first block: fall back without locking the model to it.
                    let t_rel = block_ns;
                    self.prev_t_est = t_rel;
                    return self.make_step(t_rel, block_len, now, None, false, false, now, false, 0);
                }
                None => {
                    let t_rel = block_ns;
                    self.initialized = true;
                    self.prev_t_est = t_rel;
                    self.prev_len = block_len;
                    self.push_segment(Segment {
                        start_now: now,
                        end_frame: cur_frame.saturating_add(block_len),
                        origin_ns: self.origin_ns,
                        end_leaves_rel: t_rel + block_len as f64 * self.ns_per_frame,
                        ns_per_frame: self.ns_per_frame,
                        card_delay_ns: t_rel.max(0.0),
                    });
                    return self.make_step(t_rel, block_len, now, Some(t_rel), true, false, now, false, 0);
                }
            }
        }

        self.reanchor_if_far(now);
        let now_rel = self.rel(now);
        let t_pred = self.prev_t_est + self.prev_len as f64 * self.ns_per_frame;
        let now_pred = self.prev_now_rel + self.prev_len as f64 * self.ns_per_frame;
        let tol = 0.10 * self.prev_len as f64 * self.nominal_ns_per_frame;
        let now_step = now_rel - now_pred;
        let now_jumped = now_step.abs() > tol;

        match leaves {
            None => {
                self.candidate = None;
                self.hold_blocks = 0;
                let raw_t = now_rel + block_ns;
                let err = raw_t - t_pred;
                let t_est =
                    if block_len == self.prev_len && err.abs() <= tol { self.step_dll(t_pred, err) } else { raw_t };
                self.prev_t_est = t_est;
                self.prev_now_rel = now_rel;
                self.prev_len = block_len;
                let end_leaves = t_est + block_len as f64 * self.ns_per_frame;
                if now_jumped {
                    self.push_segment(Segment {
                        start_now: now,
                        end_frame: cur_frame.saturating_add(block_len),
                        origin_ns: self.origin_ns,
                        end_leaves_rel: end_leaves,
                        ns_per_frame: self.ns_per_frame,
                        card_delay_ns: block_ns,
                    });
                } else {
                    self.extend_current_segment(cur_frame.saturating_add(block_len), end_leaves, block_ns);
                }
                self.make_step(t_est, block_len, now, Some(block_ns), true, false, now, false, 0)
            }
            Some(t) if !is_sane(t, now) => {
                // Impossible timestamps never build a candidate streak; the old timeline continues.
                // If `t < now` still matches our trusted prediction, the thread woke past its real deadline.
                let missed_real_deadline = t < now && (self.rel(t) - t_pred).abs() <= tol;
                self.candidate = None;
                self.hold_blocks = 0;
                self.prev_t_est = t_pred;
                self.prev_now_rel = now_rel;
                self.prev_len = block_len;
                let end_leaves = t_pred + block_len as f64 * self.ns_per_frame;
                let card_delay = (t_pred - now_rel).clamp(0.0, MAX_CARD_DELAY_NS as f64);
                self.extend_current_segment(cur_frame.saturating_add(block_len), end_leaves, card_delay);
                self.make_step(t_pred, block_len, now, None, false, missed_real_deadline, now, false, 0)
            }
            Some(t) => {
                let t_meas = self.rel(t);
                let err = t_meas - t_pred;
                if err.abs() <= tol {
                    self.candidate = None;
                    self.hold_blocks = 0;
                    let t_est = self.step_dll(t_pred, err);
                    self.prev_t_est = t_est;
                    self.prev_now_rel = now_rel;
                    self.prev_len = block_len;
                    let end_leaves = t_est + block_len as f64 * self.ns_per_frame;
                    let est_delay = (t_est - now_rel).max(0.0);
                    self.extend_current_segment(cur_frame.saturating_add(block_len), end_leaves, est_delay);
                    self.make_step(t_est, block_len, now, Some(t_meas - now_rel), true, true, now, false, 0)
                } else {
                    self.handle_outlier(
                        now,
                        now_rel,
                        now_pred,
                        now_step,
                        t_meas,
                        t_pred,
                        cur_frame,
                        block_len,
                        now_jumped,
                        prev_block_late,
                    )
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_outlier(
        &mut self,
        now: Nanos,
        now_rel: f64,
        now_pred: f64,
        now_step: f64,
        t_meas: f64,
        t_pred: f64,
        cur_frame: u64,
        block_len: u64,
        now_jumped: bool,
        prev_block_late: bool,
    ) -> ClockStep {
        let old_insane = t_pred < now_rel || (t_pred - now_rel) > MAX_CARD_DELAY_NS as f64;
        let prev_seg_snapshot = self.current_segment_snapshot();
        let leaves_step = t_meas - t_pred;
        // A pure latency change (e.g. switching headphones) shifts `leaves` without stalling `now`,
        // so only the forward jump present in both `leaves` and `now` counts as skipped audio.
        let skipped_ns = if leaves_step > 0.0 && now_step > 0.0 { leaves_step.min(now_step) } else { 0.0 };

        if let Some(mut cand) = self.candidate {
            let cand_pred = cand.est_t + cand.last_len as f64 * self.ns_per_frame;
            let cand_tol = 0.10 * cand.last_len as f64 * self.nominal_ns_per_frame;
            let cand_err = t_meas - cand_pred;
            if cand_err.abs() <= cand_tol {
                cand.streak += 1;
                cand.est_t = cand_pred + cand_err / f64::from(cand.streak);
                cand.last_len = block_len;
                if cand.streak >= 4 {
                    self.candidate = None;
                    self.hold_blocks = 0;
                    let t_est = cand.est_t;
                    self.prev_t_est = t_est;
                    self.prev_now_rel = now_rel;
                    self.prev_len = block_len;
                    // Close the old segment at the exact frame before the jump, then open the new segment.
                    self.replace_current_segment(cand.prev_segment);
                    let end_leaves = t_est + block_len as f64 * self.ns_per_frame;
                    let est_delay = (t_est - now_rel).max(0.0);
                    self.push_segment(Segment {
                        start_now: cand.first_now,
                        end_frame: cur_frame.saturating_add(block_len),
                        origin_ns: self.origin_ns,
                        end_leaves_rel: end_leaves,
                        ns_per_frame: self.ns_per_frame,
                        card_delay_ns: est_delay,
                    });
                    let skipped_blocks =
                        self.count_skipped_blocks(cand.skipped_ns, cand.first_len, cand.prev_block_late);
                    return self.make_step(
                        t_est,
                        block_len,
                        now,
                        Some(t_meas - now_rel),
                        true,
                        true,
                        cand.first_now,
                        false,
                        skipped_blocks,
                    );
                }
                cand.hold_presses = cand.hold_presses || old_insane;
                self.candidate = Some(cand);
            } else {
                // Keep `prev_block_late` from the start of the disturbance so one slow block isn't double-counted.
                self.candidate = Some(Candidate {
                    est_t: t_meas,
                    last_len: block_len,
                    streak: 1,
                    first_now: now,
                    first_len: block_len,
                    prev_segment: prev_seg_snapshot,
                    hold_presses: old_insane || now_jumped,
                    skipped_ns,
                    prev_block_late: cand.prev_block_late || prev_block_late,
                });
            }
        } else {
            self.candidate = Some(Candidate {
                est_t: t_meas,
                last_len: block_len,
                streak: 1,
                first_now: now,
                first_len: block_len,
                prev_segment: prev_seg_snapshot,
                hold_presses: old_insane || now_jumped,
                skipped_ns,
                prev_block_late,
            });
        }

        let hold = if self.candidate.is_some_and(|c| c.hold_presses) {
            self.hold_blocks = self.hold_blocks.saturating_add(1);
            self.hold_blocks <= MAX_HOLD_BLOCKS
        } else {
            self.hold_blocks = 0;
            false
        };

        // Old timeline goes on until 4 blocks agree; keep `prev_now_rel` on the old clock so a second skip adds cleanly.
        self.prev_t_est = t_pred;
        self.prev_now_rel = now_pred;
        self.prev_len = block_len;
        let end_leaves = t_pred + block_len as f64 * self.ns_per_frame;
        let card_delay = (t_pred - now_rel).clamp(0.0, MAX_CARD_DELAY_NS as f64);
        self.extend_current_segment(cur_frame.saturating_add(block_len), end_leaves, card_delay);
        self.make_step(t_pred, block_len, now, None, false, false, now, hold, 0)
    }

    fn count_skipped_blocks(&self, skipped_ns: f64, block_len: u64, prev_block_late: bool) -> u64 {
        if skipped_ns <= 0.0 || skipped_ns > SLEEP_THRESHOLD_NS || block_len == 0 {
            return 0;
        }
        let unit_ns = block_len as f64 * self.nominal_ns_per_frame;
        let blocks = (skipped_ns / unit_ns).round() as u64;
        if prev_block_late { blocks.saturating_sub(1) } else { blocks }
    }

    fn current_segment_snapshot(&self) -> Segment {
        self.seg_count.checked_sub(1).and_then(|i| self.segments.get(i).copied()).unwrap_or(Segment::EMPTY)
    }

    fn replace_current_segment(&mut self, seg: Segment) {
        if let Some(last) = self.seg_count.checked_sub(1).and_then(|i| self.segments.get_mut(i)) {
            *last = seg;
        }
    }

    fn extend_current_segment(&mut self, end_frame: u64, end_leaves_rel: f64, card_delay_ns: f64) {
        if let Some(last) = self.seg_count.checked_sub(1).and_then(|i| self.segments.get_mut(i)) {
            last.end_frame = end_frame;
            last.origin_ns = self.origin_ns;
            last.end_leaves_rel = end_leaves_rel;
            last.ns_per_frame = self.ns_per_frame;
            last.card_delay_ns = card_delay_ns;
        }
    }

    fn push_segment(&mut self, seg: Segment) {
        if self.seg_count < MAX_SEGMENTS {
            if let Some(slot) = self.segments.get_mut(self.seg_count) {
                *slot = seg;
                self.seg_count += 1;
            }
        } else {
            self.segments.copy_within(1.., 0);
            if let Some(slot) = self.segments.get_mut(MAX_SEGMENTS - 1) {
                *slot = seg;
            }
        }
    }

    fn step_dll(&mut self, t_pred: f64, err: f64) -> f64 {
        let dt = self.prev_len as f64 / f64::from(self.rate);
        let w = (2.0 * std::f64::consts::PI * DLL_BANDWIDTH_HZ * dt).min(0.5);
        let b = std::f64::consts::SQRT_2 * w;
        let c = w * w;
        let t_est = t_pred + b * err;
        if self.prev_len > 0 {
            let df = (c * err) / self.prev_len as f64;
            let min_step = self.nominal_ns_per_frame * (1.0 - MAX_RATE_DRIFT);
            let max_step = self.nominal_ns_per_frame * (1.0 + MAX_RATE_DRIFT);
            self.ns_per_frame = (self.ns_per_frame + df).clamp(min_step, max_step);
        }
        t_est
    }

    #[allow(clippy::too_many_arguments)]
    fn make_step(
        &self,
        t_est_rel: f64,
        block_len: u64,
        now: Nanos,
        raw_delay_ns: Option<f64>,
        trusted_reading: bool,
        has_deadline: bool,
        off_start_now: Nanos,
        hold_presses: bool,
        skipped_blocks: u64,
    ) -> ClockStep {
        let leaves_start = self.to_nanos(t_est_rel);
        let leaves_end = self.to_nanos(t_est_rel + block_len as f64 * self.ns_per_frame);
        let est_delay_ns = (t_est_rel - self.rel(now)).max(0.0);
        ClockStep {
            leaves_start,
            leaves_end,
            est_delay_ns,
            raw_delay_ns,
            trusted_reading,
            has_deadline,
            off_start_now,
            hold_presses,
            skipped_blocks,
        }
    }

    fn rel(&self, t: Nanos) -> f64 {
        (i128::from(t) - i128::from(self.origin_ns)) as f64
    }

    fn to_nanos(&self, rel: f64) -> Nanos {
        let total = i128::from(self.origin_ns) + rel.round() as i128;
        total.clamp(0, i128::from(u64::MAX)) as u64
    }

    fn reanchor_if_far(&mut self, now: Nanos) {
        let rel_now = self.rel(now);
        if rel_now.abs() > REANCHOR_NS {
            self.origin_ns = now;
            self.prev_t_est -= rel_now;
            self.prev_now_rel -= rel_now;
            if let Some(cand) = &mut self.candidate {
                cand.est_t -= rel_now;
            }
        }
    }
}

fn is_sane(leaves: Nanos, now: Nanos) -> bool {
    leaves >= now && leaves.saturating_sub(now) <= MAX_CARD_DELAY_NS
}
