//! General percussive attack preservation around the phase vocoder.
//!
//! Follows the transient-tonal separation idea from Driedger, Mueller and Ewert (2014):
//! sharp broadband or high-frequency onsets are smoothly ducked out of the stretcher's input
//! with `(1 - a)` (preventing STFT pre-ringing) and added back at 1.0x speed as `a * raw`
//! anchored at the exact output frame where the onset belongs. At 0% speed `(1 - a) + a = 1`.

use deck_core::{Frame, QUIETEST, SILENCE, rise};

const MAX_ATTACKS: usize = 8;
/// Tiny offset added to squared energy followers so they never decay into slow subnormal floats.
const ANTI_DENORMAL: f32 = 1e-24;

#[inline]
fn flush_tiny(x: f32) -> f32 {
    if x.abs() >= QUIETEST { x } else { 0.0 }
}

#[derive(Clone, Copy)]
struct Attack {
    /// Material frame index where the attack onset was detected.
    mat_pos: i64,
    /// Output frame index where `mat_pos` belongs, locked once the grain cursor crosses `mat_pos`.
    out_pos: Option<i64>,
    active: bool,
}

impl Attack {
    const EMPTY: Self = Self { mat_pos: 0, out_pos: None, active: false };
}

pub(crate) struct AttackGuard {
    /// Smooth rise frames before `mat_pos` (also the lookahead past `input_latency`).
    pre_rise: usize,
    /// Full-strength attack hold frames starting at `mat_pos`.
    hold: usize,
    /// Smooth fall frames back to the stretched stream after `hold`.
    decay: usize,
    /// Extra frames after an attack during which energy-ratio tracking stays frozen.
    energy_holdoff: usize,
    /// Minimum frames between detected attacks so one transient never retriggers itself.
    lockout: usize,

    rise_curve: Box<[f32]>,
    fall_curve: Box<[f32]>,

    // One-pole detector filter coefficients.
    hp_coeff: f32,
    fast_coeff: f32,
    slow_coeff: f32,

    // Detector state.
    prev_in: Frame,
    prev_hp: Frame,
    fast_hf: f32,
    slow_hf: f32,
    fast_bb: f32,
    slow_bb: f32,
    last_detect_mat: i64,
    has_detected: bool,
    /// Most recent detected attack used to compute the causal input duck mask `(1 - a)`.
    active_duck_mat: Option<i64>,

    // Fixed-size queue of attacks waiting to be anchored and mixed into the output.
    attacks: [Attack; MAX_ATTACKS],
}

impl AttackGuard {
    pub(crate) fn new(rate: u32) -> Self {
        let r = rate.clamp(8_000, 384_000) as f64;
        let pre_rise = ((r * 0.0015).round() as usize).max(4);
        let hold = ((r * 0.006).round() as usize).max(8);
        let decay = ((r * 0.014).round() as usize).max(16);
        let energy_holdoff = ((r * 0.050).round() as usize).max(hold + decay);
        let lockout = (pre_rise + hold + decay).max((r * 0.065).round() as usize);

        let rise_curve = rise(pre_rise);
        let fall_raw = rise(decay);
        let fall_curve: Box<[f32]> = fall_raw.iter().map(|&v| 1.0 - v).collect();

        // First-order HPF at ~1500 Hz isolates percussive clicks while ignoring bass and low chords.
        let hp_coeff = (-2.0 * core::f64::consts::PI * 1500.0 / r).exp() as f32;
        // 2.0 ms fast window rejects random white-noise spikes while catching sharp percussive attacks.
        let fast_coeff = (1.0 - (-1.0 / (r * 0.0020)).exp()) as f32;
        // 30 ms slow baseline tracks steady music, chords, filter sweeps and sidechain pumps.
        let slow_coeff = (1.0 - (-1.0 / (r * 0.030)).exp()) as f32;

        Self {
            pre_rise,
            hold,
            decay,
            energy_holdoff,
            lockout,
            rise_curve,
            fall_curve,
            hp_coeff,
            fast_coeff,
            slow_coeff,
            prev_in: SILENCE,
            prev_hp: SILENCE,
            fast_hf: 0.0,
            slow_hf: 0.0,
            fast_bb: 0.0,
            slow_bb: 0.0,
            last_detect_mat: i64::MIN / 2,
            has_detected: false,
            active_duck_mat: None,
            attacks: [Attack::EMPTY; MAX_ATTACKS],
        }
    }

    pub(crate) fn pre_rise(&self) -> usize {
        self.pre_rise
    }

    pub(crate) fn reset(&mut self) {
        self.prev_in = SILENCE;
        self.prev_hp = SILENCE;
        self.fast_hf = 0.0;
        self.slow_hf = 0.0;
        self.fast_bb = 0.0;
        self.slow_bb = 0.0;
        self.last_detect_mat = i64::MIN / 2;
        self.has_detected = false;
        self.active_duck_mat = None;
        self.attacks = [Attack::EMPTY; MAX_ATTACKS];
    }

    /// Flushes subnormal detector states once per grain so silence never slows down the CPU.
    pub(crate) fn flush_state(&mut self) {
        self.prev_hp = [flush_tiny(self.prev_hp[0]), flush_tiny(self.prev_hp[1])];
        self.fast_hf = flush_tiny(self.fast_hf);
        self.slow_hf = flush_tiny(self.slow_hf);
        self.fast_bb = flush_tiny(self.fast_bb);
        self.slow_bb = flush_tiny(self.slow_bb);
    }

    /// Evaluates the smooth attack envelope `a(dt)` for `dt = frame_index - attack_onset`.
    #[inline]
    pub(crate) fn envelope(&self, dt: i64) -> f32 {
        let pre = self.pre_rise as i64;
        if dt < -pre {
            return 0.0;
        }
        if dt < 0 {
            let idx = (dt + pre) as usize;
            return self.rise_curve.get(idx).copied().unwrap_or(1.0);
        }
        let hold = self.hold as i64;
        if dt < hold {
            return 1.0;
        }
        let decay = self.decay as i64;
        if dt < hold + decay {
            let idx = (dt - hold) as usize;
            return self.fall_curve.get(idx).copied().unwrap_or(0.0);
        }
        0.0
    }

    /// Returns true if `mat_idx` lies within an attack or its post-attack energy holdoff.
    #[inline]
    pub(crate) fn near_attack(&self, mat_idx: i64) -> bool {
        let pre = self.pre_rise as i64;
        let post = self.energy_holdoff as i64;
        for a in &self.attacks {
            if a.active {
                let dt = mat_idx - a.mat_pos;
                if dt >= -pre && dt < post {
                    return true;
                }
            }
        }
        if let Some(atk_mat) = self.active_duck_mat {
            let dt = mat_idx - atk_mat;
            if dt >= -pre && dt < post {
                return true;
            }
        }
        false
    }

    /// Feeds one encoded stereo frame at material index `mat_idx` into the onset detector.
    pub(crate) fn observe(&mut self, mat_idx: i64, frame: Frame) -> Option<i64> {
        let hp0 = self.hp_coeff * (self.prev_hp[0] + frame[0] - self.prev_in[0]);
        let hp1 = self.hp_coeff * (self.prev_hp[1] + frame[1] - self.prev_in[1]);
        self.prev_in = frame;
        self.prev_hp = [hp0, hp1];

        let hf_e = hp0 * hp0 + hp1 * hp1 + ANTI_DENORMAL;
        let bb_e = frame[0] * frame[0] + frame[1] * frame[1] + ANTI_DENORMAL;

        let prev_slow_hf = self.slow_hf;
        let prev_slow_bb = self.slow_bb;

        self.fast_hf += self.fast_coeff * (hf_e - self.fast_hf);
        self.slow_hf += self.slow_coeff * (hf_e - self.slow_hf);
        self.fast_bb += self.fast_coeff * (bb_e - self.fast_bb);
        self.slow_bb += self.slow_coeff * (bb_e - self.slow_bb);

        let ready = !self.has_detected || mat_idx.saturating_sub(self.last_detect_mat) >= self.lockout as i64;
        if !ready {
            return None;
        }

        // High-frequency onset (+7.8 dB over 30 ms baseline above 1.5 kHz, with floor above -35 dB
        // to avoid tail retriggers) catches kicks both solo and inside full music without false triggers.
        let hf_hit = self.fast_hf > 3e-4 && self.fast_hf > 6.0 * prev_slow_hf + 3e-4;
        let bb_hit = self.fast_bb > 5e-4 && self.fast_bb > 14.0 * prev_slow_bb + 5e-4;

        if hf_hit || bb_hit {
            self.last_detect_mat = mat_idx;
            self.has_detected = true;
            self.active_duck_mat = Some(mat_idx);
            self.push_attack(mat_idx);
            return Some(mat_idx);
        }
        None
    }

    fn push_attack(&mut self, mat_pos: i64) {
        if let Some(slot) = self.attacks.iter_mut().find(|a| !a.active) {
            *slot = Attack { mat_pos, out_pos: None, active: true };
            return;
        }
        let mut oldest = 0;
        let mut oldest_mat = i64::MAX;
        for (i, a) in self.attacks.iter().enumerate() {
            if a.mat_pos < oldest_mat {
                oldest_mat = a.mat_pos;
                oldest = i;
            }
        }
        if let Some(slot) = self.attacks.get_mut(oldest) {
            *slot = Attack { mat_pos, out_pos: None, active: true };
        }
    }

    /// Returns the duck factor `a(mat_idx)` in `[0, 1]` for a material frame about to enter Signalsmith.
    #[inline]
    pub(crate) fn duck_amount(&self, mat_idx: i64) -> f32 {
        let Some(atk_mat) = self.active_duck_mat else {
            return 0.0;
        };
        let dt = mat_idx - atk_mat;
        let pre = self.pre_rise as i64;
        let post = (self.hold + self.decay) as i64;
        if dt >= -pre && dt < post {
            return self.envelope(dt);
        }
        // Only scan older slots when `mat_idx` is before the latest attack (grain 0 initial fill).
        if dt < -pre {
            let mut best = 0.0_f32;
            for a in &self.attacks {
                if a.active {
                    best = best.max(self.envelope(mat_idx - a.mat_pos));
                }
            }
            return best;
        }
        0.0
    }

    /// Locks the exact output frame for any detected attack crossed between `(prev_n, prev_m)` and `(cur_n, cur_m)`.
    pub(crate) fn anchor_crossed(&mut self, prev_n: i64, prev_m: i64, cur_n: i64, cur_m: i64) {
        let dm = cur_m - prev_m;
        let dn = cur_n - prev_n;
        if dm <= 0 || dn <= 0 {
            return;
        }
        let scale = dn as f64 / dm as f64;
        for a in &mut self.attacks {
            if a.active && a.out_pos.is_none() && a.mat_pos <= cur_m {
                let offset = ((a.mat_pos - prev_m) as f64 * scale).round() as i64;
                a.out_pos = Some(prev_n + offset);
            }
        }
    }

    /// Adds anchored attack audio from `raw_ring` onto `out_slice` and retires finished attacks.
    pub(crate) fn mix_into_output(
        &mut self,
        out_start: i64,
        out_slice: &mut [Frame],
        raw_ring: &[Frame],
        ring_mask: usize,
    ) {
        let out_end = out_start + out_slice.len() as i64;
        let pre = self.pre_rise as i64;
        let post = (self.hold + self.decay) as i64;

        for i in 0..MAX_ATTACKS {
            let Some(atk) = self.attacks.get(i).copied() else {
                continue;
            };
            if !atk.active {
                continue;
            }
            let Some(out_pos) = atk.out_pos else {
                continue;
            };
            let win_start = out_pos - pre;
            let win_end = out_pos + post;
            if out_start >= win_end {
                if let Some(slot) = self.attacks.get_mut(i) {
                    slot.active = false;
                }
                continue;
            }
            if out_end <= win_start {
                continue;
            }

            let lo = out_start.max(win_start);
            let hi = out_end.min(win_end);
            for n in lo..hi {
                let dt = n - out_pos;
                let a = self.envelope(dt);
                if a > 0.0 {
                    let raw_idx = ((atk.mat_pos + dt) as usize) & ring_mask;
                    let out_idx = (n - out_start) as usize;
                    if let (Some(&raw), Some(dst)) = (raw_ring.get(raw_idx), out_slice.get_mut(out_idx)) {
                        dst[0] += a * raw[0];
                        dst[1] += a * raw[1];
                    }
                }
            }
        }
    }
}
