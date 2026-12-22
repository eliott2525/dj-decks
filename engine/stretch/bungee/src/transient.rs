//! General percussive attack separation and pre-echo control for `BungeeStretch`.
//!
//! Idea from Driedger & Müller (2016), "A Review of Time-Scale Modification of Music Signals"
//! (transient-residual separation): sharp percussive attacks are carved out of the signal fed to
//! the phase vocoder and re-inserted at 1:1 speed at their exact output frame, while a causal
//! backward-looking envelope cap suppresses residual pre-ringing immediately before each onset.

use deck_core::{Frame, SILENCE};

/// Maximum detected onsets kept in history (16 * 40 ms = 640 ms >> 85 ms grain window).
const MAX_ONSETS: usize = 16;

/// Maximum simultaneous 1:1 attack playback voices.
const MAX_VOICES: usize = 4;

/// Attack window shape in milliseconds:
/// - `RISE_MS` sits immediately before the onset `T`, so `A(T) == 1.0` at sample 0 of the click.
/// - `HOLD_MS` holds `A == 1.0` across the click and initial 5 ms punch.
/// - `FALL_MS` fades smoothly back into the stretched steady stream before 1:1 vs stretched drift grows.
const RISE_MS: f64 = 0.5;
const HOLD_MS: f64 = 6.0;
const FALL_MS: f64 = 8.0;

/// Block-based onset detector parameters.
/// Comparing a ~0.7 ms block against the *maximum* block over the previous 30 ms rejects
/// periodic waveforms (sawtooths, filter sweeps, chords, voices), 10 ms loop crossfades,
/// sidechain ramps, and steady white noise (all <= 1.5x), while triggering cleanly on drum attacks.
const BLOCK_MS: f64 = 0.7;
const PREV_HIST_MS: f64 = 32.0;
const MAX_HIST_BLOCKS: usize = 64;
const REFRACTORY_MS: f64 = 40.0;
const BACK_RMS_MS: f64 = 20.0;
const INST_RMS_MS: f64 = 2.0;

const FULL_MAX_RATIO: f64 = 8.0;
const HI_MAX_RATIO: f64 = 10.0;
const FULL_ABS_FLOOR: f64 = 1e-4;
const HI_ABS_FLOOR: f64 = 1e-5;

/// Flush subnormal floats so fade-outs cost no more than music.
const DENORMAL_FLOOR: f32 = 1e-15;

#[inline]
fn clean_f32(x: f32) -> f32 {
    if !x.is_finite() || x.abs() < DENORMAL_FLOOR { 0.0 } else { x }
}

/// Pre-allocated circular buffer for O(1) running boxcar sums.
struct Boxcar {
    buf: Box<[f64]>,
    idx: usize,
    sum: f64,
    inv_len: f64,
}

impl Boxcar {
    fn new(len: usize) -> Self {
        let len = len.max(1);
        Self { buf: vec![0.0; len].into_boxed_slice(), idx: 0, sum: 0.0, inv_len: 1.0 / len as f64 }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
        self.sum = 0.0;
    }

    #[inline]
    fn push(&mut self, value: f64) -> f64 {
        let len = self.buf.len();
        if let Some(slot) = self.buf.get_mut(self.idx) {
            self.sum = (self.sum - *slot + value).max(0.0);
            *slot = value;
        }
        self.idx += 1;
        if self.idx >= len {
            self.idx = 0;
        }
        self.sum * self.inv_len
    }
}

/// One active 1:1 attack clip playing directly into the output.
struct AttackVoice {
    active: bool,
    clip: Box<[Frame]>,
    len: usize,
    cursor: f64,
    start_in_hop: usize,
}

impl AttackVoice {
    fn new(max_len: usize) -> Self {
        Self { active: false, clip: vec![SILENCE; max_len].into_boxed_slice(), len: 0, cursor: 0.0, start_in_hop: 0 }
    }

    fn reset(&mut self) {
        self.active = false;
        self.len = 0;
        self.cursor = 0.0;
        self.start_in_hop = 0;
    }

    /// Reads one frame at fractional position `pos` using 4-point Catmull-Rom interpolation.
    #[inline]
    fn sample_at(&self, pos: f64) -> Frame {
        if pos < 0.0 || pos >= self.len as f64 {
            return SILENCE;
        }
        let i1 = pos.floor() as usize;
        let t = (pos - i1 as f64) as f32;
        if t < 1e-6 {
            return self.clip.get(i1).copied().unwrap_or(SILENCE);
        }
        let get = |idx: isize| -> Frame {
            if idx < 0 || idx as usize >= self.len {
                SILENCE
            } else {
                self.clip.get(idx as usize).copied().unwrap_or(SILENCE)
            }
        };
        let p0 = get(i1 as isize - 1);
        let p1 = get(i1 as isize);
        let p2 = get(i1 as isize + 1);
        let p3 = get(i1 as isize + 2);
        let t2 = t * t;
        let t3 = t2 * t;
        let interp = |y0: f32, y1: f32, y2: f32, y3: f32| -> f32 {
            0.5 * ((2.0 * y1)
                + (-y0 + y2) * t
                + (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3) * t2
                + (-y0 + 3.0 * y1 - 3.0 * y2 + y3) * t3)
        };
        [interp(p0[0], p1[0], p2[0], p3[0]), interp(p0[1], p1[1], p2[1], p3[1])]
    }
}

/// Manages onset detection, steady-signal carving, 1:1 attack playback, and pre-echo capping.
pub(crate) struct TransientGuard {
    rise: usize,
    hold: usize,
    fall: usize,
    block_len: usize,
    hist_len: usize,
    refractory: i64,
    back_win: usize,
    inst_win: usize,
    slow_alpha: f64,

    rise_curve: Box<[f32]>,
    fall_curve: Box<[f32]>,

    // Causal block-based onset scanner state.
    has_scanned: bool,
    scanned_to: i64,
    prev_x1: Frame,
    prev_x2: Frame,
    hist_full: [f64; MAX_HIST_BLOCKS],
    hist_hi: [f64; MAX_HIST_BLOCKS],
    hist_idx: usize,
    hist_filled: usize,
    slow_energy: f64,
    last_onset: i64,

    // Fixed ring of detected onset track coordinates.
    onsets: [i64; MAX_ONSETS],
    onset_count: usize,
    onset_write: usize,

    // Prefix sums of carved `steady` signal power (only built before an upcoming onset).
    steady_prefix: Box<[f64]>,

    // Output envelope state for pre-echo cap.
    out_rms_buf: Boxcar,
    cap_gain: f32,

    // Fixed pool of 1:1 attack playback voices.
    voices: [AttackVoice; MAX_VOICES],
    voice_next: usize,

    last_spawned_onset: i64,
}

fn frames_ms(rate: u32, ms: f64) -> usize {
    ((rate as f64 * ms / 1000.0).round() as usize).max(1)
}

impl TransientGuard {
    pub(crate) fn new(rate: u32, reach: usize) -> Self {
        let rise = frames_ms(rate, RISE_MS);
        let hold = frames_ms(rate, HOLD_MS);
        let fall = frames_ms(rate, FALL_MS);
        let block_len = frames_ms(rate, BLOCK_MS).max(8);
        let hist_len = ((PREV_HIST_MS / BLOCK_MS).round() as usize).clamp(4, MAX_HIST_BLOCKS);
        let refractory = frames_ms(rate, REFRACTORY_MS) as i64;
        let back_win = frames_ms(rate, BACK_RMS_MS);
        let inst_win = frames_ms(rate, INST_RMS_MS);
        let slow_alpha = 1.0 - (-(block_len as f64) / (rate as f64 * 0.25)).exp();

        let rise_curve: Box<[f32]> = (0..rise)
            .map(|i| {
                let phase = std::f64::consts::PI * (i as f64 + 0.5) / rise as f64;
                (0.5 * (1.0 - phase.cos())) as f32
            })
            .collect();
        let fall_curve: Box<[f32]> = (0..fall)
            .map(|i| {
                let phase = std::f64::consts::PI * (i as f64 + 0.5) / fall as f64;
                (0.5 * (1.0 + phase.cos())) as f32
            })
            .collect();

        let clip_len = rise + hold + fall + 4;
        let stride = 2 * reach;

        Self {
            rise,
            hold,
            fall,
            block_len,
            hist_len,
            refractory,
            back_win,
            inst_win,
            slow_alpha,
            rise_curve,
            fall_curve,
            has_scanned: false,
            scanned_to: 0,
            prev_x1: SILENCE,
            prev_x2: SILENCE,
            hist_full: [0.0; MAX_HIST_BLOCKS],
            hist_hi: [0.0; MAX_HIST_BLOCKS],
            hist_idx: 0,
            hist_filled: 0,
            slow_energy: 0.0,
            last_onset: i64::MIN / 2,
            onsets: [i64::MIN / 2; MAX_ONSETS],
            onset_count: 0,
            onset_write: 0,
            steady_prefix: vec![0.0; stride + 1].into_boxed_slice(),
            out_rms_buf: Boxcar::new(inst_win),
            cap_gain: 1.0,
            voices: [
                AttackVoice::new(clip_len),
                AttackVoice::new(clip_len),
                AttackVoice::new(clip_len),
                AttackVoice::new(clip_len),
            ],
            voice_next: 0,
            last_spawned_onset: i64::MIN / 2,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.has_scanned = false;
        self.scanned_to = 0;
        self.prev_x1 = SILENCE;
        self.prev_x2 = SILENCE;
        self.hist_full.fill(0.0);
        self.hist_hi.fill(0.0);
        self.hist_idx = 0;
        self.hist_filled = 0;
        self.slow_energy = 0.0;
        self.last_onset = i64::MIN / 2;
        self.onsets.fill(i64::MIN / 2);
        self.onset_count = 0;
        self.onset_write = 0;
        self.out_rms_buf.reset();
        self.cap_gain = 1.0;
        for v in &mut self.voices {
            v.reset();
        }
        self.voice_next = 0;
        self.last_spawned_onset = i64::MIN / 2;
    }

    #[inline]
    pub(crate) fn any_voice_active(&self) -> bool {
        self.voices.iter().any(|v| v.active)
    }

    #[inline]
    pub(crate) fn cap_gain_active(&self) -> bool {
        self.cap_gain < 0.999_99
    }

    /// Evaluates the attack mask `A(x) in [0, 1]` at track coordinate `x` from all recorded onsets.
    #[inline]
    pub(crate) fn attack_mask(&self, x: i64) -> f32 {
        let mut mask = 0.0f32;
        let rise_i = self.rise as i64;
        let hold_i = self.hold as i64;
        let fall_i = self.fall as i64;
        let count = self.onset_count.min(MAX_ONSETS);
        for i in 0..count {
            let Some(&onset) = self.onsets.get(i) else {
                continue;
            };
            let rel = x - onset;
            if rel < -rise_i || rel >= hold_i + fall_i {
                continue;
            }
            let a = if rel < 0 {
                self.rise_curve.get((rel + rise_i) as usize).copied().unwrap_or(0.0)
            } else if rel < hold_i {
                1.0
            } else {
                self.fall_curve.get((rel - hold_i) as usize).copied().unwrap_or(0.0)
            };
            if a > mask {
                mask = a;
            }
        }
        mask
    }

    /// Returns true if any recorded onset's attack window overlaps `[start, end)`.
    #[inline]
    pub(crate) fn has_onset_in(&self, start: i64, end: i64) -> bool {
        let rise_i = self.rise as i64;
        let tail_i = (self.hold + self.fall) as i64;
        let count = self.onset_count.min(MAX_ONSETS);
        for i in 0..count {
            if let Some(&onset) = self.onsets.get(i)
                && onset + tail_i > start
                && onset - rise_i < end
            {
                return true;
            }
        }
        false
    }

    /// Returns true if any recorded onset falls in the pre-echo window `(out_start, out_end + lookahead]`.
    #[inline]
    pub(crate) fn has_upcoming_onset(&self, out_start: i64, out_end: i64, lookahead: i64) -> bool {
        let count = self.onset_count.min(MAX_ONSETS);
        for i in 0..count {
            if let Some(&onset) = self.onsets.get(i)
                && onset > out_start
                && onset <= out_end + lookahead
            {
                return true;
            }
        }
        false
    }

    fn record_onset(&mut self, onset: i64) {
        if let Some(slot) = self.onsets.get_mut(self.onset_write) {
            *slot = onset;
        }
        self.onset_write = (self.onset_write + 1) % MAX_ONSETS;
        if self.onset_count < MAX_ONSETS {
            self.onset_count += 1;
        }
        self.last_onset = onset;
    }

    /// Scans newly revealed ~0.7 ms blocks at the lookahead edge of `material`.
    pub(crate) fn scan_material(&mut self, material: &[Frame], mat_start: i64) {
        let len = material.len();
        let blk = self.block_len;
        if len < blk + 2 {
            return;
        }
        let mat_end = mat_start + len as i64;

        let scan_from = if !self.has_scanned {
            self.has_scanned = true;
            mat_start
        } else {
            self.scanned_to.max(mat_start)
        };

        let mut pos = scan_from;
        let inv_blk = 1.0 / blk as f64;
        let read_clean = |idx: usize| -> Frame {
            let f = material.get(idx).copied().unwrap_or(SILENCE);
            [clean_f32(f[0]), clean_f32(f[1])]
        };

        let first_idx = (pos - mat_start) as usize;
        let mut x1 = if first_idx >= 1 { read_clean(first_idx - 1) } else { self.prev_x1 };
        let mut x2 = if first_idx >= 2 {
            read_clean(first_idx - 2)
        } else if first_idx == 1 {
            self.prev_x1
        } else {
            self.prev_x2
        };

        while pos + blk as i64 <= mat_end {
            let b_start = (pos - mat_start) as usize;
            let mut sum_full = 0.0f64;
            let mut sum_hi = 0.0f64;
            for k in 0..blk {
                let f = read_clean(b_start + k);
                let l = f[0] as f64;
                let r = f[1] as f64;
                sum_full += 0.5 * (l * l + r * r);
                let ddl = l - 2.0 * x1[0] as f64 + x2[0] as f64;
                let ddr = r - 2.0 * x1[1] as f64 + x2[1] as f64;
                sum_hi += 0.5 * (ddl * ddl + ddr * ddr);
                x2 = x1;
                x1 = f;
            }
            let e_full = sum_full * inv_blk;
            let e_hi = sum_hi * inv_blk;

            // Only evaluate after priming at least 2 blocks (~1.4 ms) so the start of a steady note
            // already playing before frame 0 doesn't false-trigger against an empty history buffer.
            if self.hist_filled >= 2 && pos >= self.last_onset + self.refractory {
                let mut max_prev_full = 0.0f64;
                let mut max_prev_hi = 0.0f64;
                let filled = self.hist_filled.min(self.hist_len);
                for k in 0..filled {
                    if let Some(&v) = self.hist_full.get(k)
                        && v > max_prev_full
                    {
                        max_prev_full = v;
                    }
                    if let Some(&v) = self.hist_hi.get(k)
                        && v > max_prev_hi
                    {
                        max_prev_hi = v;
                    }
                }

                let track_ref = max_prev_full.max(self.slow_energy);
                let full_hit = e_full > FULL_MAX_RATIO * max_prev_full
                    && e_full > FULL_ABS_FLOOR
                    && e_full > 0.05 * self.slow_energy;
                let hi_hit = e_hi > HI_MAX_RATIO * max_prev_hi && e_hi > HI_ABS_FLOOR && e_hi > 0.004 * track_ref;

                if full_hit || hi_hit {
                    // Search 1 block behind and 2 blocks ahead so an attack that started just
                    // before the block boundary lands on its exact first rising sample.
                    let use_full = full_hit && !hi_hit;
                    let bg = if use_full { max_prev_full } else { max_prev_hi };
                    let search_start = b_start.saturating_sub(blk);
                    let refine_win = (3 * blk).min(len - search_start);
                    let refined_idx = refine_onset(material, search_start, refine_win, use_full, bg);
                    let onset_t = mat_start + refined_idx as i64;
                    if onset_t >= self.last_onset + self.refractory {
                        self.record_onset(onset_t);
                    }
                }
            }

            if let Some(slot) = self.hist_full.get_mut(self.hist_idx) {
                *slot = e_full;
            }
            if let Some(slot) = self.hist_hi.get_mut(self.hist_idx) {
                *slot = e_hi;
            }
            self.hist_idx = (self.hist_idx + 1) % self.hist_len;
            if self.hist_filled < self.hist_len {
                self.hist_filled += 1;
            }
            self.slow_energy += self.slow_alpha * (e_full - self.slow_energy);
            if self.slow_energy < 1e-24 {
                self.slow_energy = 0.0;
            }

            pos += blk as i64;
        }

        self.prev_x1 = x1;
        self.prev_x2 = x2;
        self.scanned_to = pos;
    }

    /// Computes prefix sums of the carved `steady` signal power for O(1) window queries.
    pub(crate) fn build_steady_prefix(&mut self, left: &[f32], right: &[f32]) {
        let len = left.len().min(right.len()).min(self.steady_prefix.len().saturating_sub(1));
        let mut acc = 0.0f64;
        if let Some(first) = self.steady_prefix.get_mut(0) {
            *first = 0.0;
        }
        for i in 0..len {
            let l = left.get(i).copied().unwrap_or(0.0) as f64;
            let r = right.get(i).copied().unwrap_or(0.0) as f64;
            acc += 0.5 * (l * l + r * r);
            if let Some(ps) = self.steady_prefix.get_mut(i + 1) {
                *ps = acc;
            }
        }
    }

    #[inline]
    fn steady_mean_power(&self, lo: isize, hi: isize, len: usize) -> f64 {
        let a = lo.clamp(0, len as isize) as usize;
        let b = hi.clamp(a as isize, len as isize) as usize;
        if b <= a {
            return 0.0;
        }
        let s_a = self.steady_prefix.get(a).copied().unwrap_or(0.0);
        let s_b = self.steady_prefix.get(b).copied().unwrap_or(s_a);
        (s_b - s_a).max(0.0) / (b - a) as f64
    }

    #[inline]
    fn in_pre_echo_zone(&self, p: i64, lookahead: i64) -> bool {
        let rise_i = self.rise as i64;
        let count = self.onset_count.min(MAX_ONSETS);
        for i in 0..count {
            if let Some(&onset) = self.onsets.get(i)
                && p >= onset - lookahead
                && p < onset - rise_i
            {
                return true;
            }
        }
        false
    }

    /// Caps pre-ringing on `out_hop` strictly inside `[T - lookahead, T - rise)` before a detected
    /// onset `T`. Leaves all other audio untouched.
    pub(crate) fn cap_pre_echo(
        &mut self,
        out_hop: &mut [Frame],
        mat_start: i64,
        mat_len: usize,
        out_track_start: i64,
        out_track_end: i64,
        lookahead: i64,
    ) {
        let hop = out_hop.len();
        if hop == 0 {
            return;
        }
        let span = (out_track_end - out_track_start) as f64;
        let inv_hop = 1.0 / hop as f64;
        let back_w = self.back_win as isize;
        let inst_w = (self.inst_win / 2).max(1) as isize;

        for (u, frame) in out_hop.iter_mut().enumerate() {
            let l = clean_f32(frame[0]);
            let r = clean_f32(frame[1]);
            let p_out = 0.5 * ((l as f64).powi(2) + (r as f64).powi(2));
            let e_out = self.out_rms_buf.push(p_out);

            let track_p = (out_track_start as f64 + (u as f64) * inv_hop * span).round() as i64;
            let target_gain = if self.in_pre_echo_zone(track_p, lookahead) {
                let rel = (track_p - mat_start) as isize;
                let e_back = self.steady_mean_power(rel - back_w, rel + 1, mat_len);
                let e_inst = self.steady_mean_power(rel - inst_w, rel + inst_w + 1, mat_len);
                let e_cap = 4.0 * e_back.max(e_inst);

                if e_out <= e_cap || e_out <= 1e-18 {
                    1.0f32
                } else if e_cap <= 1e-18 {
                    0.0f32
                } else {
                    (e_cap / e_out).sqrt() as f32
                }
            } else {
                1.0f32
            };

            if target_gain < self.cap_gain {
                self.cap_gain = target_gain;
            } else {
                self.cap_gain += 0.15 * (target_gain - self.cap_gain);
                if (1.0 - self.cap_gain) < 1e-5 {
                    self.cap_gain = 1.0;
                }
            }
            if self.cap_gain < 1e-12 {
                self.cap_gain = 0.0;
            }

            frame[0] = l * self.cap_gain;
            frame[1] = r * self.cap_gain;
        }
    }

    /// Spawns 1:1 attack voices for detected onsets whose start falls in this output hop
    /// and mixes all active voices into `out_hop`.
    pub(crate) fn mix_attacks(
        &mut self,
        out_hop: &mut [Frame],
        material: &[Frame],
        mat_start: i64,
        out_track_start: i64,
        out_track_end: i64,
    ) {
        let hop = out_hop.len();
        if hop == 0 {
            return;
        }
        let span = out_track_end - out_track_start;

        let mut to_spawn = [0i64; MAX_VOICES];
        let mut spawn_count = 0usize;
        let rise_i = self.rise as i64;
        let clip_total_i = (self.rise + self.hold + self.fall) as i64;
        let count = self.onset_count.min(MAX_ONSETS);
        for i in 0..count {
            let Some(&onset) = self.onsets.get(i) else {
                continue;
            };
            if onset <= self.last_spawned_onset {
                continue;
            }
            let clip_start = onset - rise_i;
            let clip_end = clip_start + clip_total_i;
            let starts_here = clip_start >= out_track_start && clip_start < out_track_end;
            let active_at_start = clip_start < out_track_start && clip_end > out_track_start;
            if (starts_here || active_at_start)
                && spawn_count < MAX_VOICES
                && let Some(slot) = to_spawn.get_mut(spawn_count)
            {
                *slot = onset;
                spawn_count += 1;
            }
        }
        if let Some(slice) = to_spawn.get_mut(..spawn_count) {
            slice.sort_unstable();
        }

        let clip_total = self.rise + self.hold + self.fall;
        for &onset in to_spawn.iter().take(spawn_count) {
            let u_onset = if span > 0 { (onset - out_track_start) as f64 * (hop as f64) / (span as f64) } else { 0.0 };
            let u_start = u_onset - self.rise as f64;
            if u_start >= hop as f64 {
                continue;
            }

            self.last_spawned_onset = onset;
            let clip_start_track = onset - rise_i;
            let (start_in_hop, init_cursor) = if u_start >= 0.0 {
                let start_u = u_start.ceil() as usize;
                let cursor = start_u as f64 - u_start;
                (start_u.min(hop), cursor)
            } else {
                (0, -u_start)
            };

            let voice_idx = self.voice_next;
            self.voice_next = (self.voice_next + 1) % MAX_VOICES;

            if let Some(voice) = self.voices.get_mut(voice_idx) {
                let len = clip_total.min(voice.clip.len());
                for k in 0..len {
                    let track_x = clip_start_track + k as i64;
                    let rel = track_x - mat_start;
                    let raw = if rel >= 0 && (rel as usize) < material.len() {
                        let f = material.get(rel as usize).copied().unwrap_or(SILENCE);
                        [clean_f32(f[0]), clean_f32(f[1])]
                    } else {
                        SILENCE
                    };
                    let w = if k < self.rise {
                        self.rise_curve.get(k).copied().unwrap_or(0.0)
                    } else if k < self.rise + self.hold {
                        1.0
                    } else {
                        self.fall_curve.get(k - self.rise - self.hold).copied().unwrap_or(0.0)
                    };
                    if let Some(dst) = voice.clip.get_mut(k) {
                        *dst = [raw[0] * w, raw[1] * w];
                    }
                }
                voice.len = len;
                voice.cursor = init_cursor;
                voice.start_in_hop = start_in_hop;
                voice.active = true;
            }
        }

        for voice in &mut self.voices {
            if !voice.active {
                continue;
            }
            let start = voice.start_in_hop;
            voice.start_in_hop = 0;
            for frame in out_hop.iter_mut().skip(start) {
                if voice.cursor >= voice.len as f64 {
                    voice.active = false;
                    break;
                }
                let s = voice.sample_at(voice.cursor);
                frame[0] += s[0];
                frame[1] += s[1];
                voice.cursor += 1.0;
            }
            if voice.cursor >= voice.len as f64 {
                voice.active = false;
            }
        }
    }
}

/// Pinpoints the first rising sample of a detected attack above local background `bg`.
fn refine_onset(material: &[Frame], start: usize, win: usize, use_full: bool, bg: f64) -> usize {
    let end = (start + win).min(material.len());
    if end <= start + 2 {
        return start;
    }

    let power_at = |idx: usize| -> f64 {
        let f = material.get(idx).copied().unwrap_or(SILENCE);
        let l = clean_f32(f[0]) as f64;
        let r = clean_f32(f[1]) as f64;
        if use_full {
            0.5 * (l * l + r * r)
        } else {
            let p1 = material.get(idx.saturating_sub(1)).copied().unwrap_or(SILENCE);
            let p2 = material.get(idx.saturating_sub(2)).copied().unwrap_or(SILENCE);
            let ddl = l - 2.0 * clean_f32(p1[0]) as f64 + clean_f32(p2[0]) as f64;
            let ddr = r - 2.0 * clean_f32(p1[1]) as f64 + clean_f32(p2[1]) as f64;
            0.5 * (ddl * ddl + ddr * ddr)
        }
    };

    let mut peak = 0.0f64;
    let mut peak_idx = start;
    for idx in start..end {
        let p = power_at(idx);
        if p > peak {
            peak = p;
            peak_idx = idx;
        }
    }
    let thresh = bg * 4.0 + 0.002 * (peak - bg).max(0.0);
    // Walk backward using a tiny 12-sample (~0.25 ms) local max so a single waveform zero-crossing
    // inside a 1..4 kHz click never stops the walk early.
    let mut onset = peak_idx;
    let mut idx = peak_idx;
    while idx > start {
        let win_lo = idx.saturating_sub(12).max(start);
        let mut local_max = 0.0f64;
        for k in win_lo..=idx {
            let p = power_at(k);
            if p > local_max {
                local_max = p;
            }
        }
        if local_max < thresh {
            break;
        }
        if power_at(idx) >= thresh {
            onset = idx;
        }
        idx -= 1;
    }
    onset
}
