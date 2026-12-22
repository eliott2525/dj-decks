use crate::Nanos;

/// Half a second in nanoseconds. A `leaves` time further ahead than this is never believed.
pub(crate) const MAX_CARD_DELAY_NS: u64 = 500_000_000;

/// Bandwidth of the delay-locked loop that smooths block timestamps and tracks clock drift, in Hz.
const DLL_BANDWIDTH_HZ: f64 = 1.0;

/// Maximum clock rate offset the loop will follow (1% around the nominal sample rate).
const MAX_RATE_DRIFT: f64 = 0.01;

/// Re-anchor `origin_ns` once relative times exceed this (~1.15 days) to keep `f64` precision sub-nanosecond.
const REANCHOR_NS: f64 = 1e14;

/// What one block's timing update produced.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClockStep {
    /// Estimated `leaves` of this block's first frame, relative to `origin_ns`.
    pub t_est_rel: f64,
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
    /// Moment when a newly accepted timeline shift began, or `now` for normal blocks.
    pub off_start_now: Nanos,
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
}

/// Tracks the relationship between output frames and the computer's clock.
///
/// Uses a second-order delay-locked loop so microsecond jitter moves frames by much less than one frame
/// while a slow drift (0.01%) is tracked with zero steady-state error. Rejects timestamps outside
/// `[now, now + 0.5s]` or more than 10% of the previous block away from prediction until 4 blocks in a row agree.
#[derive(Debug)]
pub(crate) struct ClockModel {
    rate: u32,
    nominal_ns_per_frame: f64,
    ns_per_frame: f64,
    initialized: bool,
    origin_ns: Nanos,
    prev_t_est: f64,
    prev_len: u64,
    candidate: Option<Candidate>,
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
            prev_len: 0,
            candidate: None,
        }
    }

    pub(crate) fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Predicted `leaves` relative to `origin_ns` for the next block when called with an empty slice.
    pub(crate) fn predicted_rel(&self) -> f64 {
        self.prev_t_est + self.prev_len as f64 * self.ns_per_frame
    }

    /// Converts a moment `when` to the signed output frame offset from `cur_frame`, given `cur_frame` leaves at `t_est_rel`.
    pub(crate) fn raw_frame_at(&self, when: Nanos, cur_frame: u64, t_est_rel: f64) -> f64 {
        let when_rel = self.rel(when);
        cur_frame as f64 + (when_rel - t_est_rel) / self.ns_per_frame
    }

    pub(crate) fn update(&mut self, now: Nanos, leaves: Option<Nanos>, block_len: u64) -> ClockStep {
        let block_ns = block_len as f64 * self.nominal_ns_per_frame;

        if !self.initialized {
            self.origin_ns = now;
            match leaves {
                Some(t) if is_sane(t, now) => {
                    let t_rel = self.rel(t);
                    self.initialized = true;
                    self.prev_t_est = t_rel;
                    self.prev_len = block_len;
                    return self.make_step(t_rel, block_len, now, Some(t_rel), true, now);
                }
                Some(_) => {
                    // Impossible timestamp on the first block: fall back without locking the model to it.
                    let t_rel = block_ns;
                    return self.make_step(t_rel, block_len, now, None, false, now);
                }
                None => {
                    let t_rel = block_ns;
                    self.initialized = true;
                    self.prev_t_est = t_rel;
                    self.prev_len = block_len;
                    return self.make_step(t_rel, block_len, now, Some(t_rel), true, now);
                }
            }
        }

        self.reanchor_if_far(now);
        let now_rel = self.rel(now);
        let t_pred = self.prev_t_est + self.prev_len as f64 * self.ns_per_frame;
        let tol = 0.10 * self.prev_len as f64 * self.nominal_ns_per_frame;

        match leaves {
            None => {
                self.candidate = None;
                let raw_t = now_rel + block_ns;
                let err = raw_t - t_pred;
                let t_est =
                    if block_len == self.prev_len && err.abs() <= tol { self.step_dll(t_pred, err) } else { raw_t };
                self.prev_t_est = t_est;
                self.prev_len = block_len;
                self.make_step(t_est, block_len, now, Some(block_ns), true, now)
            }
            Some(t) if !is_sane(t, now) => {
                // Impossible timestamps never build a candidate streak; the old timeline continues.
                self.candidate = None;
                self.prev_t_est = t_pred;
                self.prev_len = block_len;
                self.make_step(t_pred, block_len, now, None, false, now)
            }
            Some(t) => {
                let t_meas = self.rel(t);
                let err = t_meas - t_pred;
                if err.abs() <= tol {
                    self.candidate = None;
                    let t_est = self.step_dll(t_pred, err);
                    self.prev_t_est = t_est;
                    self.prev_len = block_len;
                    self.make_step(t_est, block_len, now, Some(t_meas - now_rel), true, now)
                } else {
                    self.handle_outlier(now, now_rel, t_meas, t_pred, block_len)
                }
            }
        }
    }

    fn handle_outlier(&mut self, now: Nanos, now_rel: f64, t_meas: f64, t_pred: f64, block_len: u64) -> ClockStep {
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
                    let t_est = cand.est_t;
                    self.prev_t_est = t_est;
                    self.prev_len = block_len;
                    return self.make_step(t_est, block_len, now, Some(t_meas - now_rel), true, cand.first_now);
                }
                self.candidate = Some(cand);
            } else {
                self.candidate = Some(Candidate { est_t: t_meas, last_len: block_len, streak: 1, first_now: now });
            }
        } else {
            self.candidate = Some(Candidate { est_t: t_meas, last_len: block_len, streak: 1, first_now: now });
        }

        // Old timeline goes on until 4 blocks agree.
        self.prev_t_est = t_pred;
        self.prev_len = block_len;
        self.make_step(t_pred, block_len, now, None, false, now)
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

    fn make_step(
        &self,
        t_est_rel: f64,
        block_len: u64,
        now: Nanos,
        raw_delay_ns: Option<f64>,
        trusted_reading: bool,
        off_start_now: Nanos,
    ) -> ClockStep {
        let leaves_start = self.to_nanos(t_est_rel);
        let leaves_end = self.to_nanos(t_est_rel + block_len as f64 * self.ns_per_frame);
        let est_delay_ns = (t_est_rel - self.rel(now)).max(0.0);
        ClockStep { t_est_rel, leaves_start, leaves_end, est_delay_ns, raw_delay_ns, trusted_reading, off_start_now }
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
            if let Some(cand) = &mut self.candidate {
                cand.est_t -= rel_now;
            }
        }
    }
}

fn is_sane(leaves: Nanos, now: Nanos) -> bool {
    leaves >= now && leaves.saturating_sub(now) <= MAX_CARD_DELAY_NS
}
