//! Small step-1 reference deck and fault-injection wrappers used only in tests to verify the real-deck report.

use super::loops::{
    measure_loop_bass, measure_loop_beat, measure_loop_clicks_and_thump, measure_loop_hold, measure_loop_laps,
    measure_loop_position, measure_loop_smooth,
};
use super::rates::measure_false_and_high_notes;
use super::real::{
    evaluate_silence_vs_music, measure_beat, measure_clicks, measure_exact, measure_memory, measure_pitch_speed_noise,
    measure_position, measure_press_to_sound, measure_slowest_block_passes,
};
use super::tempo::{
    KEY_LOCK_STRETCH, kl_slowest_plan, make_simple_stretch, measure_key_lock, measure_key_lock_slowest,
    measure_tempo_1k_moves, measure_tempo_clicks, measure_tempo_false_and_high_notes, measure_tempo_loop,
    measure_tempo_noise_and_speed,
};
use super::wheel::{
    measure_wheel_100_touches, measure_wheel_clicks, measure_wheel_delay, measure_wheel_false_notes,
    measure_wheel_place, measure_wheel_scratch, measure_wheel_slowest,
};
use super::{Baseline, RealMeasurement, measure_open_file, measure_real_deck};
use deck_core::{
    Beats, Deck, Engine, Frame, HEARD_MAX, Hand, LOOP_LONG_MS, LOOP_MS, LOOP_SHORT_MS, Loaded, Loop, Press, ROOM,
    SILENCE, START_MS, STOP_MS, Stamped, State, Status, Stretch, TEMPO_MAX, TEMPO_MS, Track, Wheel, blend_at,
    frames_in, hand_volume, rise,
};
use std::f64::consts::{PI, TAU};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const PHASES: usize = 128;
const MAX_FALLS: usize = 16;
const MAX_SLOTS: usize = 24;
const RETURN_CAP: usize = 64;
const REF_FILE_RATES: [u32; 7] = [22_050, 32_000, 44_100, 48_000, 88_200, 96_000, 192_000];
const REF_CARD_RATES: [u32; 3] = [44_100, 48_000, 96_000];

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let half = 0.5 * x;
    for k in 1..=40 {
        term *= half / f64::from(k);
        let sq = term * term;
        sum += sq;
        if sq < sum * 1e-18 {
            break;
        }
    }
    sum
}

struct PolyTable {
    file_rate: u32,
    card_rate: u32,
    radius: usize,
    taps: usize,
    /// `(PHASES + 1)` rows of `taps` weights for linear interpolation across fractional phase.
    weights: Box<[f32]>,
}

impl PolyTable {
    fn new(file_rate: u32, card_rate: u32) -> Self {
        let ratio = f64::from(file_rate) / f64::from(card_rate);
        let scale_len = ratio.max(1.0);
        let radius = (68.0 * scale_len).ceil() as usize;
        let taps = radius * 2;
        let cutoff = 0.475 / scale_len;
        let beta = 10.0;
        let inv_i0 = 1.0 / bessel_i0(beta);

        let mut weights = vec![0.0_f32; (PHASES + 1) * taps];
        let half = (radius - 1) as i32;
        let mut tmp = vec![0.0_f64; taps];

        for p in 0..=PHASES {
            let frac = p as f64 / PHASES as f64;
            let row = &mut weights[p * taps..(p + 1) * taps];
            let mut sum = 0.0_f64;
            for (j, slot) in tmp.iter_mut().enumerate() {
                let k = j as i32 - half;
                let d = frac - f64::from(k);
                let x = 2.0 * cutoff * d;
                let sinc = if x.abs() < 1e-12 { 1.0 } else { (PI * x).sin() / (PI * x) };
                let u = d / radius as f64;
                let win = if u.abs() >= 1.0 { 0.0 } else { bessel_i0(beta * (1.0 - u * u).sqrt()) * inv_i0 };
                *slot = sinc * win;
                sum += *slot;
            }
            let scale = if sum.abs() > 1e-12 { 1.0 / sum } else { 1.0 };
            for (dst, &v) in row.iter_mut().zip(&tmp) {
                *dst = (v * scale) as f32;
            }
        }
        Self { file_rate, card_rate, radius, taps, weights: weights.into_boxed_slice() }
    }

    fn read(&self, track: &Track, int_pos: i64, frac: f64, scratch: &mut [Frame]) -> Frame {
        let buf = &mut scratch[..self.taps];
        let start = int_pos - (self.radius - 1) as i64;
        track.read(start, buf);
        let p_f = frac.clamp(0.0, 1.0) * PHASES as f64;
        let p0 = (p_f.floor() as usize).min(PHASES - 1);
        let alpha = (p_f - p0 as f64) as f32;
        let r0 = &self.weights[p0 * self.taps..(p0 + 1) * self.taps];
        let r1 = &self.weights[(p0 + 1) * self.taps..(p0 + 2) * self.taps];
        let mut l = [0.0_f32; 4];
        let mut r = [0.0_f32; 4];
        let (b_chunks, b_rem) = buf.as_chunks::<4>();
        let (w0_chunks, w0_rem) = r0.as_chunks::<4>();
        let (w1_chunks, w1_rem) = r1.as_chunks::<4>();
        for ((bc, w0c), w1c) in b_chunks.iter().zip(w0_chunks).zip(w1_chunks) {
            for lane in 0..4 {
                let w = w0c[lane] + alpha * (w1c[lane] - w0c[lane]);
                l[lane] += w * bc[lane][0];
                r[lane] += w * bc[lane][1];
            }
        }
        let mut l_sum = (l[0] + l[1]) + (l[2] + l[3]);
        let mut r_sum = (r[0] + r[1]) + (r[2] + r[3]);
        for ((&frame, &w0), &w1) in b_rem.iter().zip(w0_rem).zip(w1_rem) {
            let w = w0 + alpha * (w1 - w0);
            l_sum += w * frame[0];
            r_sum += w * frame[1];
        }
        [l_sum, r_sum]
    }
}

/// Shared read-only tables keep unit test runtime low without changing any audio math.
fn cached_tables(card_rate: u32) -> Box<[Arc<PolyTable>]> {
    static ALL: OnceLock<Vec<Arc<PolyTable>>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let mut pairs = Vec::new();
        for cr in REF_CARD_RATES {
            for fr in REF_FILE_RATES {
                if fr != cr {
                    pairs.push((fr, cr));
                }
            }
        }
        std::thread::scope(|s| {
            let handles: Vec<_> =
                pairs.into_iter().map(|(fr, cr)| s.spawn(move || Arc::new(PolyTable::new(fr, cr)))).collect();
            handles.into_iter().map(|h| h.join().expect("table init panicked")).collect()
        })
    });
    all.iter().filter(|t| t.card_rate == card_rate).cloned().collect()
}

const HIST_CAP: usize = 256;
const SEG_CAP: usize = 1024;
const KAISER_STEPS: usize = 1024;
const KAISER_BETA_VAR: f64 = 10.5;
const BEAT_SAME: f64 = 1e-3;

fn cached_kaiser_half() -> &'static [f64] {
    static TABLE: OnceLock<Box<[f64]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let inv_i0 = 1.0 / bessel_i0(KAISER_BETA_VAR);
        (0..=KAISER_STEPS)
            .map(|i| {
                let u = i as f64 / KAISER_STEPS as f64;
                if u >= 1.0 { 0.0 } else { bessel_i0(KAISER_BETA_VAR * (1.0 - u * u).sqrt()) * inv_i0 }
            })
            .collect()
    })
}

fn kaiser_win(abs_u: f64) -> f64 {
    if abs_u >= 1.0 {
        return 0.0;
    }
    let table = cached_kaiser_half();
    let idx_f = abs_u * KAISER_STEPS as f64;
    let i0 = (idx_f.floor() as usize).min(KAISER_STEPS - 1);
    let a = idx_f - i0 as f64;
    table[i0] + a * (table[i0 + 1] - table[i0])
}

#[derive(Clone, Copy)]
struct TempoSeg {
    seg_frame: i64,
    seg_pos: f64,
    a: f64,
    b: f64,
    ramp_len: u64,
}

impl TempoSeg {
    fn speed_at(&self, out_frame: u64) -> f64 {
        let dt = out_frame as i128 - self.seg_frame as i128;
        if dt <= 0 || self.ramp_len == 0 {
            return self.a;
        }
        let k = dt as u64;
        if k >= self.ramp_len { self.b } else { self.a + (self.b - self.a) * (k as f64 / self.ramp_len as f64) }
    }

    fn pos_at(&self, out_frame: u64, file_rate: u32, card_rate: u32) -> f64 {
        let ratio = f64::from(file_rate) / f64::from(card_rate);
        let dt = out_frame as i128 - self.seg_frame as i128;
        if dt <= 0 || self.ramp_len == 0 {
            return self.seg_pos + (dt as f64) * self.a * ratio;
        }
        let k = dt as u64;
        if k <= self.ramp_len {
            let kf = k as f64;
            let rf = self.ramp_len as f64;
            self.seg_pos + (self.a * kf + (self.b - self.a) * kf * kf / (2.0 * rf)) * ratio
        } else {
            let rf = self.ramp_len as f64;
            let end_pos = self.seg_pos + 0.5 * (self.a + self.b) * rf * ratio;
            end_pos + (k - self.ramp_len) as f64 * self.b * ratio
        }
    }

    fn frame_for_pos(&self, target_pos: f64, file_rate: u32, card_rate: u32) -> f64 {
        let ratio = f64::from(file_rate) / f64::from(card_rate);
        let dp = (target_pos - self.seg_pos) / ratio;
        if dp <= 0.0 || self.ramp_len == 0 {
            return self.seg_frame as f64 + dp / self.a;
        }
        let r = self.ramp_len as f64;
        let ramp_dp = 0.5 * (self.a + self.b) * r;
        if dp >= ramp_dp {
            return (self.seg_frame as f64 + r) + (dp - ramp_dp) / self.b;
        }
        let diff = self.b - self.a;
        if diff.abs() < 1e-12 {
            self.seg_frame as f64 + dp / self.a
        } else {
            let disc = (self.a * self.a + 2.0 * diff * dp / r).max(0.0);
            let k = (-self.a + disc.sqrt()) * r / diff;
            self.seg_frame as f64 + k
        }
    }
}

struct SegHistory {
    entries: Box<[TempoSeg]>,
    head: usize,
    len: usize,
}

impl SegHistory {
    fn new() -> Self {
        let zero = TempoSeg { seg_frame: 0, seg_pos: 0.0, a: 1.0, b: 1.0, ramp_len: 0 };
        Self { entries: vec![zero; SEG_CAP].into_boxed_slice(), head: 0, len: 0 }
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    fn push(&mut self, seg: TempoSeg) {
        if self.len > 0 {
            let last_idx = (self.head + self.len - 1) % SEG_CAP;
            if self.entries[last_idx].seg_frame == seg.seg_frame {
                self.entries[last_idx] = seg;
                return;
            }
        }
        if self.len == SEG_CAP {
            self.entries[self.head] = seg;
            self.head = (self.head + 1) % SEG_CAP;
        } else {
            let idx = (self.head + self.len) % SEG_CAP;
            self.entries[idx] = seg;
            self.len += 1;
        }
    }

    fn pos_at(&self, out_frame: u64, file_rate: u32, card_rate: u32) -> f64 {
        let target = out_frame as i64;
        for rev in 0..self.len {
            let idx = (self.head + self.len - 1 - rev) % SEG_CAP;
            let seg = self.entries[idx];
            if seg.seg_frame <= target {
                return seg.pos_at(out_frame, file_rate, card_rate);
            }
        }
        if self.len > 0 { self.entries[self.head].pos_at(out_frame, file_rate, card_rate) } else { 0.0 }
    }
}

fn div_ceil_i128(a: i128, b: i128) -> i128 {
    let q = a.div_euclid(b);
    let r = a.rem_euclid(b);
    if r == 0 { q } else { q + 1 }
}

fn round_pause_pos(raw: f64, len: Option<u64>) -> u64 {
    let whole = if raw.is_finite() && raw >= 0.0 { (raw + 0.5).floor() as u64 } else { 0 };
    match len {
        Some(0) => 0,
        Some(l) => whole.min(l - 1),
        None => whole,
    }
}

fn wrap_paused_pos(pos: u64, lp: Loop) -> u64 {
    if pos < lp.start {
        return pos;
    }
    let delta = pos - lp.start;
    if delta < lp.behind(1) {
        return pos;
    }
    let mut k = (delta as f64 / lp.length).floor().max(1.0) as u64;
    while k > 0 && lp.behind(k) > delta {
        k -= 1;
    }
    while lp.behind(k + 1) <= delta {
        k += 1;
    }
    pos - lp.behind(k)
}

fn blend_frames(lp: Loop, blend_ms: f64, file_rate: u32, card_rate: u32) -> u64 {
    let full = blend_ms * f64::from(card_rate) / 1000.0;
    let half_loop = 0.5 * lp.length * f64::from(card_rate) / f64::from(file_rate.max(1));
    full.min(half_loop).floor().max(1.0) as u64
}

fn short_blend_min(card_rate: u32) -> u64 {
    (LOOP_SHORT_MS * f64::from(card_rate) / 1000.0).floor().max(1.0) as u64
}

/// Nearest beat for Loop out (rule 28): like `Beats::nearest`, except a beat on the very end counts too.
fn nearest_loop_end(beats: &Beats, place: f64, len: Option<u64>) -> Option<f64> {
    let all = beats.places();
    let count = all.partition_point(|b| len.is_none_or(|l| *b <= l as f64 + BEAT_SAME));
    let valid = all.get(..count)?;
    if valid.len() < 2 {
        return None;
    }
    let after = valid.partition_point(|b| *b < place);
    let chosen = match (after.checked_sub(1).and_then(|i| valid.get(i).copied()), valid.get(after).copied()) {
        (Some(prev), Some(next)) => Some(if (place - prev) - (next - place) <= BEAT_SAME { prev } else { next }),
        (Some(last), None) => {
            let gap = last - valid[after - 2];
            (place - last <= gap / 2.0 + BEAT_SAME).then_some(last)
        }
        (None, Some(first)) => {
            let gap = valid[1] - first;
            (first - place <= gap / 2.0 + BEAT_SAME).then_some(first)
        }
        (None, None) => None,
    }?;
    Some(len.map_or(chosen, |l| chosen.min(l as f64)))
}

/// Minimum 1-beat length around `start_exact` when quantize is on (rule 28).
fn min_beat_gap(beats: &Beats, start_exact: f64, len: Option<u64>) -> Option<f64> {
    let all = beats.places();
    let count = all.partition_point(|b| len.is_none_or(|l| *b <= l as f64 + BEAT_SAME));
    let valid = all.get(..count)?;
    if valid.len() < 2 {
        return None;
    }
    let idx = valid.partition_point(|b| *b <= start_exact + BEAT_SAME);
    if idx == 0 {
        Some(valid[1] - valid[0])
    } else if idx < valid.len() {
        Some(valid[idx] - valid[idx - 1])
    } else {
        Some(valid[valid.len() - 1] - valid[valid.len() - 2])
    }
}

#[derive(Clone, Copy)]
struct Blend {
    start: u64,
    len: u64,
    old_offset: u64,
    new_offset: u64,
    /// Rule 29 immediate way-back blend `(start2, len2)` multiplying the first blend.
    second: Option<(u64, u64)>,
}

impl Blend {
    fn new(start: u64, len: u64, old_offset: u64, new_offset: u64) -> Self {
        Self { start, len, old_offset, new_offset, second: None }
    }

    fn end(&self) -> u64 {
        match self.second {
            Some((s2, l2)) => (self.start + self.len).max(s2 + l2),
            None => self.start + self.len,
        }
    }

    fn final_offset(&self) -> u64 {
        if self.second.is_some() { self.old_offset } else { self.new_offset }
    }

    fn weights_at(&self, out_frame: u64) -> [f32; 2] {
        let k1 = out_frame.saturating_sub(self.start) as usize;
        let [_, n1] = blend_at(k1, self.len as usize);
        if let Some((s2, l2)) = self.second {
            let k2 = out_frame.saturating_sub(s2) as usize;
            let [_, n2] = blend_at(k2, l2 as usize);
            let new_w = n1 * (1.0 - n2);
            [1.0 - new_w, new_w]
        } else {
            [1.0 - n1, n1]
        }
    }
}

#[derive(Clone, Copy)]
struct OffsetHistory {
    entries: [(u64, u64); HIST_CAP],
    head: usize,
    len: usize,
}

impl OffsetHistory {
    fn new() -> Self {
        Self { entries: [(0, 0); HIST_CAP], head: 0, len: 0 }
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    fn push(&mut self, from_out: u64, offset: u64) {
        if self.len > 0 {
            let last_idx = (self.head + self.len - 1) % HIST_CAP;
            if self.entries[last_idx].0 == from_out {
                self.entries[last_idx].1 = offset;
                return;
            }
        }
        if self.len == HIST_CAP {
            self.entries[self.head] = (from_out, offset);
            self.head = (self.head + 1) % HIST_CAP;
        } else {
            let idx = (self.head + self.len) % HIST_CAP;
            self.entries[idx] = (from_out, offset);
            self.len += 1;
        }
    }

    fn offset_at(&self, out_frame: u64) -> u64 {
        for rev in 0..self.len {
            let idx = (self.head + self.len - 1 - rev) % HIST_CAP;
            let (from, off) = self.entries[idx];
            if from <= out_frame {
                return off;
            }
        }
        0
    }
}

#[derive(Clone, Copy)]
struct Voice {
    slot: usize,
    file_rate: u32,
    start_pos: i64,
    origin: i64,
    seg: TempoSeg,
    pending_tempo: Option<f64>,
    used_tempo: bool,
    rise_start: u64,
    fall_start: Option<u64>,
    hole_fall: Option<u64>,
    in_hole: bool,
    offset: u64,
    loop_base: u64,
    lap: u64,
    blend: Option<Blend>,
    pending_exit: Option<(u64, u64)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum LoopFault {
    #[default]
    None,
    /// Rounds loop length to whole frames so 100 laps at 127 BPM drift by ~35 frames.
    RoundLength,
    /// Pauses at end of track instead of jumping when a loop ends on the last frame (breaks rule 36).
    PauseAtEnd,
    /// Ignores LoopIn / LoopOut / LoopExit completely.
    IgnoreLoops,
    /// Hard-cuts every loop jump instead of blending.
    HardCut,
    /// Hard-cuts only when `render` is called with 128-frame blocks.
    HardCut128Only,
    /// Equal-power blend (`cos`/`sin`), which raises in-phase bass instead of staying at 0 dB.
    EqualPowerBlend,
    /// Starts the blend at `J` instead of ending it at `J`, eating the return kick's attack.
    BlendAfterJump,
    /// On a late LoopOut, jumps back to `start` instead of keeping the beat in time.
    LateResetsToStart,
    /// Halves the volume on lap 1 only (first return), leaving laps 2+ untouched.
    QuietFirstReturn,
    /// Shifts laps 2+ by 20 track frames (~0.45 ms), leaving lap 1 untouched.
    ShiftLaterReturns,
    /// Reports new-lap position during `[J - B, J)` instead of old-lap (breaks rule 32).
    PosEarlySwitch,
    /// Reports old-lap position during a late blend `[at, at + B)` (breaks rule 32).
    PosLateOldLap,
    /// Halves nonzero stop falls after load #12 (for isolated 10-min stop-fall verification).
    HalfStopFallAfter12,
    /// Tempo speed is 0.01% too fast whenever tempo is non-zero.
    TempoSpeedOff,
    /// Position jumps by +1 track frame on every tempo move while playing.
    TempoPosJump,
    /// Sinc filter cutoff follows only `file_rate / card_rate`, ignoring playback `speed`.
    FixedRateFilter,
    /// Rounds away the fractional track position whenever a ramp settles back at 0% tempo.
    LoseFractionAtZero,
    /// Adds a -85 dB hum whenever tempo is non-zero.
    TempoNoiseHum,
    /// Attenuates audio by -0.45 dB whenever tempo is non-zero.
    TempoHighDrop,
    /// Hard-cuts loop blends whenever tempo is non-zero.
    TempoLoopClick,
    /// Dips smoothly to silence over 10 ms after every LoopExit (caught only by Loop hold).
    ExitDip,
    /// Dips smoothly by -0.2 dB over 10 ms after every LoopExit (proves Loop hold catches small dips).
    SubtleExitDip,
}

/// Independent step-3 reference deck (exact rules 1..47; reports `Status::key_lock`).
struct ReferenceDeck {
    rate: u32,
    blend_ms: f64,
    linear_resample: bool,
    loop_fault: LoopFault,
    in_128_block: bool,
    exit_dip_at: Option<u64>,
    frame: u64,
    state: State,
    track_count: u64,
    current_slot: Option<usize>,
    position: f64,
    cue: u64,
    quantize: bool,
    tempo: f64,
    key_lock: bool,
    mark: Option<(u64, f64)>,
    looping: Option<Loop>,
    missing: u64,
    active: Option<Voice>,
    history: OffsetHistory,
    seg_history: SegHistory,
    falls: [Option<Voice>; MAX_FALLS],
    slots: [Option<Loaded>; MAX_SLOTS],
    returned: [Option<Loaded>; RETURN_CAP],
    queue: [Option<Stamped>; ROOM],
    queue_head: usize,
    queue_len: usize,
    rise_s: Box<[f32]>,
    rise_f: Box<[f32]>,
    tables: Box<[Arc<PolyTable>]>,
    scratch: Box<[Frame]>,
    last_at: u64,
    ignore_before_heard: Option<u64>,
}

impl ReferenceDeck {
    fn new(rate: u32, linear_resample: bool) -> Self {
        Self::with_loop_fault(rate, linear_resample, LoopFault::None)
    }

    fn with_loop_fault(rate: u32, linear_resample: bool, loop_fault: LoopFault) -> Self {
        let rate = rate.max(1);
        let s = frames_in(START_MS, rate) as usize;
        let f = frames_in(STOP_MS, rate) as usize;
        let tables = cached_tables(rate);
        let _ = cached_kaiser_half();
        let max_taps = tables.iter().map(|t| t.taps).max().unwrap_or(2).max(512);
        let scratch = vec![SILENCE; max_taps].into_boxed_slice();
        Self {
            rate,
            blend_ms: LOOP_MS,
            linear_resample,
            loop_fault,
            in_128_block: false,
            exit_dip_at: None,
            frame: 0,
            state: State::Empty,
            track_count: 0,
            current_slot: None,
            position: 0.0,
            cue: 0,
            quantize: false,
            tempo: 0.0,
            key_lock: false,
            mark: None,
            looping: None,
            missing: 0,
            active: None,
            history: OffsetHistory::new(),
            seg_history: SegHistory::new(),
            falls: [None; MAX_FALLS],
            slots: std::array::from_fn(|_| None),
            returned: std::array::from_fn(|_| None),
            queue: std::array::from_fn(|_| None),
            queue_head: 0,
            queue_len: 0,
            rise_s: rise(s),
            rise_f: rise(f),
            tables,
            scratch,
            last_at: 0,
            ignore_before_heard: None,
        }
    }

    fn s_frames(&self) -> u64 {
        self.rise_s.len() as u64
    }

    fn f_frames(&self) -> u64 {
        self.rise_f.len() as u64
    }

    fn free_slot(&self) -> Option<usize> {
        self.slots.iter().position(Option::is_none)
    }

    fn return_slot_available(&self) -> bool {
        self.returned.iter().any(Option::is_none)
    }

    fn push_return(&mut self, loaded: Loaded) {
        if let Some(dst) = self.returned.iter_mut().find(|s| s.is_none()) {
            *dst = Some(loaded);
        }
    }

    fn gc_slots(&mut self) {
        for idx in 0..MAX_SLOTS {
            if self.slots[idx].is_none() || self.current_slot == Some(idx) {
                continue;
            }
            let used = self.active.is_some_and(|v| v.slot == idx) || self.falls.iter().flatten().any(|v| v.slot == idx);
            if !used
                && self.return_slot_available()
                && let Some(loaded) = self.slots[idx].take()
            {
                self.push_return(loaded);
            }
        }
    }

    fn track_len(&self, slot: usize) -> Option<u64> {
        self.slots[slot].as_ref().and_then(|l| l.track.len())
    }

    fn speed_for_tempo(&self, tempo: f64) -> f64 {
        let base = 1.0 + tempo;
        if self.loop_fault == LoopFault::TempoSpeedOff && tempo != 0.0 { base * 1.0001 } else { base }
    }

    fn raw_pos_at(&self, v: &Voice, out_frame: u64) -> f64 {
        v.seg.pos_at(out_frame, v.file_rate, self.rate)
    }

    fn jump_frame(&self, v: &Voice, lp: Loop, lap: u64) -> u64 {
        let target_raw = (lp.start + lp.behind(lap) + v.loop_base) as f64;
        if !v.used_tempo && v.seg.a == 1.0 && v.seg.b == 1.0 && v.seg.ramp_len == 0 {
            let delta = (lp.start + lp.behind(lap) + v.loop_base) as i128 - v.start_pos as i128;
            let dt = div_ceil_i128(delta * i128::from(self.rate), i128::from(v.file_rate));
            return (v.origin as i128 + dt).max(0) as u64;
        }
        let f = v.seg.frame_for_pos(target_raw, v.file_rate, self.rate);
        if !f.is_finite() || f <= 0.0 {
            return 0;
        }
        let mut out = f.ceil() as u64;
        while out > 0 && self.raw_pos_at(v, out - 1) >= target_raw {
            out -= 1;
        }
        while self.raw_pos_at(v, out) < target_raw {
            out += 1;
        }
        out
    }

    fn last_begun_lap(&self, v: &Voice, lp: Loop, out_frame: u64) -> u64 {
        let straight = self.raw_pos_at(v, out_frame) - v.loop_base as f64;
        if straight < lp.start as f64 {
            return 0;
        }
        let mut k = ((straight - lp.start as f64) / lp.length).floor().max(0.0) as u64;
        while k > 0 && self.jump_frame(v, lp, k) > out_frame {
            k -= 1;
        }
        while self.jump_frame(v, lp, k + 1) <= out_frame {
            k += 1;
        }
        k
    }

    fn heard_pos_at(&self, v: &Voice, heard: u64) -> f64 {
        if (heard as i64) < v.origin {
            v.start_pos as f64
        } else {
            let off = self.history.offset_at(heard);
            self.seg_history.pos_at(heard, v.file_rate, self.rate) - off as f64
        }
    }

    fn start_voice(&mut self, at: u64, state: State) {
        let Some(slot) = self.current_slot else {
            return;
        };
        let Some(loaded) = &self.slots[slot] else {
            return;
        };
        if let Some(l) = loaded.track.len()
            && self.position >= l as f64
        {
            return;
        }
        let start_pos = (self.position + 0.5).floor() as i64;
        let origin = (at + self.s_frames()) as i64;
        let spd = self.speed_for_tempo(self.tempo);
        let seg = TempoSeg { seg_frame: origin, seg_pos: start_pos as f64, a: spd, b: spd, ramp_len: 0 };
        self.active = Some(Voice {
            slot,
            file_rate: loaded.track.rate(),
            start_pos,
            origin,
            seg,
            pending_tempo: None,
            used_tempo: self.tempo != 0.0,
            rise_start: at,
            fall_start: None,
            hole_fall: None,
            in_hole: false,
            offset: 0,
            loop_base: 0,
            lap: 0,
            blend: None,
            pending_exit: None,
        });
        self.history.clear();
        self.history.push(0, 0);
        self.seg_history.clear();
        self.seg_history.push(seg);
        self.state = state;
    }

    fn apply_voice_tempo_move(&mut self, v: &mut Voice, at: u64, tempo: f64) {
        let mut p = v.seg.pos_at(at, v.file_rate, self.rate);
        if self.loop_fault == LoopFault::TempoPosJump {
            p += 1.0;
        }
        let a = v.seg.speed_at(at);
        let b = self.speed_for_tempo(tempo);
        let ramp_len = frames_in(TEMPO_MS, self.rate).max(1);
        v.seg = TempoSeg { seg_frame: at as i64, seg_pos: p, a, b, ramp_len };
        if tempo != 0.0 || (a - 1.0).abs() > 1e-12 {
            v.used_tempo = true;
        }
        self.seg_history.push(v.seg);
    }

    fn stop_active(&mut self, at: u64) {
        if let Some(mut v) = self.active.take()
            && at > v.rise_start
        {
            // Rule 35: an ongoing blend finishes during the stop, and no new blend starts.
            v.pending_exit = None;
            v.fall_start = Some(at);
            if let Some(dst) = self.falls.iter_mut().find(|f| f.is_none()) {
                *dst = Some(v);
            }
        }
    }

    fn check_cue_keeps_loop(&mut self) {
        if let Some(lp) = self.looping
            && self.cue as f64 >= lp.end()
        {
            self.looping = None;
            self.mark = None;
        }
    }

    fn clamp_loop_to_len(&mut self, len: u64, file_rate: u32) {
        if let Some((w, _)) = self.mark
            && w >= len
        {
            self.mark = None;
        }
        if let Some(mut lp) = self.looping {
            if lp.start >= len {
                self.looping = None;
                self.mark = None;
                return;
            }
            if lp.end() > len as f64 {
                lp.length = len as f64 - lp.start as f64;
                if lp.length < 0.010 * f64::from(file_rate) {
                    self.looping = None;
                    self.mark = None;
                } else {
                    self.looping = Some(lp);
                }
            }
        }
    }

    fn apply_press(&mut self, stamped: Stamped) {
        let at = self.frame;
        let max_lag = (HEARD_MAX * f64::from(self.rate)).round() as u64;
        let heard = stamped.heard.min(at).max(at.saturating_sub(max_lag));

        match stamped.press {
            Press::Load(loaded) => {
                let was_sounding = matches!(self.state, State::Playing | State::Previewing);
                if was_sounding && self.ignore_before_heard.is_none() {
                    self.ignore_before_heard = Some(at);
                }
                self.stop_active(at);
                if let Some(idx) = self.free_slot() {
                    self.slots[idx] = Some(loaded);
                    self.current_slot = Some(idx);
                    self.track_count += 1;
                    self.state = State::Paused;
                    self.position = 0.0;
                    self.cue = 0;
                    self.mark = None;
                    self.looping = None;
                } else {
                    self.push_return(loaded);
                }
                self.gc_slots();
            }
            Press::Beats(_) => panic!("the reference deck of the report has no new beats"),
            Press::Quantize(on) => self.quantize = on,
            Press::Tempo(t) => {
                if !t.is_finite() {
                    return;
                }
                let clamped = t.clamp(-TEMPO_MAX, TEMPO_MAX);
                self.tempo = clamped;
                if let Some(mut v) = self.active {
                    if (at as i64) < v.origin {
                        v.pending_tempo = Some(clamped);
                    } else {
                        self.apply_voice_tempo_move(&mut v, at, clamped);
                    }
                    self.active = Some(v);
                }
            }
            Press::KeyLock(on) => self.key_lock = on,
            // Step 5 fills these in (rules 71 to 94).
            Press::LoopBeats(_)
            | Press::LoopHalve
            | Press::LoopDouble
            | Press::Jump(_)
            | Press::Bend(_)
            | Press::Slip(_) => {}
            Press::Play | Press::CueDown | Press::CueUp | Press::LoopIn | Press::LoopOut | Press::LoopExit => {
                if !matches!(stamped.press, Press::CueUp)
                    && let Some(cut) = self.ignore_before_heard
                {
                    if heard < cut {
                        return;
                    }
                    self.ignore_before_heard = None;
                }
                match stamped.press {
                    Press::Play => self.handle_play(at, heard),
                    Press::CueDown => self.handle_cue_down(at),
                    Press::CueUp => self.handle_cue_up(at),
                    Press::LoopIn if self.loop_fault != LoopFault::IgnoreLoops => self.handle_loop_in(heard),
                    Press::LoopOut if self.loop_fault != LoopFault::IgnoreLoops => self.handle_loop_out(heard),
                    Press::LoopExit if self.loop_fault != LoopFault::IgnoreLoops => self.handle_loop_exit(at, heard),
                    _ => {}
                }
            }
        }
    }

    fn handle_play(&mut self, at: u64, heard: u64) {
        match self.state {
            State::Empty => {}
            State::Previewing => self.state = State::Playing,
            State::Playing => {
                let paused_u64 = if let Some(v) = self.active {
                    let raw = self.heard_pos_at(&v, heard);
                    round_pause_pos(raw, self.track_len(v.slot))
                } else {
                    round_pause_pos(self.position, self.current_slot.and_then(|s| self.track_len(s)))
                };
                let wrapped = self.looping.map_or(paused_u64, |lp| wrap_paused_pos(paused_u64, lp));
                self.stop_active(at);
                self.position = wrapped as f64;
                self.state = State::Paused;
            }
            State::Paused => self.start_voice(at, State::Playing),
        }
    }

    fn handle_cue_down(&mut self, at: u64) {
        let Some(slot) = self.current_slot else {
            return;
        };
        let len = self.track_len(slot);
        match self.state {
            State::Empty | State::Previewing => {}
            State::Playing => {
                self.stop_active(at);
                self.position = self.cue as f64;
                self.state = State::Paused;
                self.check_cue_keeps_loop();
            }
            State::Paused => {
                if len.is_some_and(|l| self.position >= l as f64) {
                    self.position = self.cue as f64;
                    self.check_cue_keeps_loop();
                } else if (self.position - self.cue as f64).abs() < 0.5 {
                    self.position = self.cue as f64;
                    self.start_voice(at, State::Previewing);
                } else {
                    let target = if self.quantize
                        && let Some(loaded) = &self.slots[slot]
                        && let Some(b) = loaded.beats.nearest(self.position, len)
                    {
                        round_pause_pos(b, len)
                    } else {
                        round_pause_pos(self.position, len)
                    };
                    self.cue = target;
                    self.position = target as f64;
                    self.check_cue_keeps_loop();
                }
            }
        }
    }

    fn handle_cue_up(&mut self, at: u64) {
        if self.state == State::Previewing {
            self.stop_active(at);
            self.position = self.cue as f64;
            self.state = State::Paused;
            self.check_cue_keeps_loop();
        }
    }

    fn handle_loop_in(&mut self, heard: u64) {
        let Some(slot) = self.current_slot else {
            return;
        };
        if self.looping.is_some() {
            return;
        }
        let len = self.track_len(slot);
        if self.state == State::Paused && len.is_some_and(|l| self.position >= l as f64) {
            return;
        }
        if len == Some(0) {
            return;
        }
        let place_whole = match self.state {
            State::Playing | State::Previewing => {
                if let Some(v) = self.active {
                    round_pause_pos(self.heard_pos_at(&v, heard), len)
                } else {
                    round_pause_pos(self.position, len)
                }
            }
            State::Paused => round_pause_pos(self.position, len),
            State::Empty => return,
        };
        let (mark_whole, mark_exact) = if self.quantize
            && let Some(loaded) = &self.slots[slot]
            && let Some(b) = loaded.beats.nearest(place_whole as f64, len)
        {
            (round_pause_pos(b, len), b)
        } else {
            (place_whole, place_whole as f64)
        };
        self.mark = Some((mark_whole, mark_exact));
        self.cue = mark_whole;
        if self.state == State::Paused {
            self.position = mark_whole as f64;
        }
    }

    fn handle_loop_out(&mut self, heard: u64) {
        let Some(slot) = self.current_slot else {
            return;
        };
        if self.looping.is_some() {
            return;
        }
        let Some((start_whole, start_exact)) = self.mark else {
            return;
        };
        let len = self.track_len(slot);
        let file_rate = self.slots[slot].as_ref().map_or(self.rate, |l| l.track.rate());
        let place = match self.state {
            State::Playing | State::Previewing => {
                if let Some(v) = self.active {
                    round_pause_pos(self.heard_pos_at(&v, heard), len) as f64
                } else {
                    self.position
                }
            }
            State::Paused => self.position,
            State::Empty => return,
        };
        let end_exact = if self.quantize
            && let Some(loaded) = &self.slots[slot]
            && let Some(b) = nearest_loop_end(&loaded.beats, place, len)
        {
            b
        } else {
            place
        };
        let mut length = end_exact - start_exact;
        if self.quantize
            && let Some(loaded) = &self.slots[slot]
            && let Some(gap) = min_beat_gap(&loaded.beats, start_exact, len)
            && length < gap
        {
            length = gap;
        }
        if let Some(l) = len
            && start_whole as f64 + length > l as f64
        {
            length = l as f64 - start_whole as f64;
        }
        if length < 0.010 * f64::from(file_rate) {
            return;
        }
        if self.loop_fault == LoopFault::RoundLength {
            length = length.round();
        }
        let lp = Loop { start: start_whole, length };
        self.looping = Some(lp);
        self.mark = None;
        if let Some(v) = &mut self.active {
            v.loop_base = v.blend.map_or(v.offset, |b| b.new_offset);
            v.lap = 0;
            v.pending_exit = None;
        } else if self.state == State::Paused {
            let pos_u64 = (self.position + 0.5).floor().max(0.0) as u64;
            self.position = wrap_paused_pos(pos_u64, lp) as f64;
        }
    }

    fn handle_loop_exit(&mut self, at: u64, heard: u64) {
        if matches!(self.loop_fault, LoopFault::ExitDip | LoopFault::SubtleExitDip) {
            self.exit_dip_at = Some(at);
        }
        self.mark = None;
        let Some(lp) = self.looping.take() else {
            return;
        };
        let Some(v) = &mut self.active else {
            return;
        };
        let target_offset = v.blend.map_or(v.offset, |b| b.final_offset());
        let heard_offset = if (heard as i64) < v.origin { 0 } else { self.history.offset_at(heard) };
        if heard_offset < target_offset {
            let blen = blend_frames(lp, self.blend_ms, v.file_rate, self.rate);
            if let Some(mut b) = v.blend {
                // Rule 29: if the active blend is leaving the heard lap, start a second blend immediately.
                if b.second.is_none() && b.old_offset == heard_offset {
                    let short_min = short_blend_min(self.rate);
                    let rem = (b.start + b.len).saturating_sub(at).max(short_min);
                    b.second = Some((at, rem));
                    v.blend = Some(b);
                    self.history.push(at, heard_offset);
                } else {
                    v.pending_exit = Some((heard_offset, blen));
                }
            } else {
                v.blend = Some(Blend::new(at, blen, v.offset, heard_offset));
                self.history.push(at, heard_offset);
            }
        }
    }

    fn update_active_loop(&mut self, v: &mut Voice, out_frame: u64) {
        if let Some(b) = v.blend
            && out_frame >= b.end()
        {
            v.offset = b.final_offset();
            v.blend = None;
        }
        if v.blend.is_none() {
            if let Some((target_offset, blen)) = v.pending_exit.take() {
                v.blend = Some(Blend::new(out_frame, blen, v.offset, target_offset));
                self.history.push(out_frame, target_offset);
            } else if let Some(lp) = self.looping {
                let blen = blend_frames(lp, self.blend_ms, v.file_rate, self.rate);
                let next_j = self.jump_frame(v, lp, v.lap + 1);
                let trigger =
                    if self.loop_fault == LoopFault::BlendAfterJump { next_j } else { next_j.saturating_sub(blen) };
                if out_frame >= trigger {
                    let begun = self.last_begun_lap(v, lp, out_frame);
                    let new_lap = begun.max(v.lap + 1);
                    let mut new_offset = v.loop_base + lp.behind(new_lap);
                    if self.loop_fault == LoopFault::LateResetsToStart && out_frame > next_j {
                        // Wrong: jump back to `lp.start` at `out_frame` instead of keeping beat phase.
                        let raw_now = self.raw_pos_at(v, out_frame).round() as i64;
                        new_offset = (raw_now - lp.start as i64).max(0) as u64;
                        v.loop_base = new_offset.saturating_sub(lp.behind(new_lap));
                    } else if self.loop_fault == LoopFault::ShiftLaterReturns && new_lap >= 2 {
                        new_offset = new_offset.saturating_add(20);
                    }
                    let short_min = short_blend_min(self.rate);
                    // Rule 31: before `J`, the blend ends at `J`, but lasts at least `LOOP_SHORT_MS`.
                    let actual_len = if self.loop_fault == LoopFault::HardCut
                        || (self.loop_fault == LoopFault::HardCut128Only && self.in_128_block)
                        || (self.loop_fault == LoopFault::TempoLoopClick && self.tempo != 0.0)
                    {
                        0
                    } else if self.loop_fault == LoopFault::BlendAfterJump {
                        blen
                    } else if out_frame < next_j {
                        (next_j - out_frame).max(short_min).min(blen)
                    } else {
                        blen
                    };
                    if actual_len == 0 {
                        v.offset = new_offset;
                    } else {
                        v.blend = Some(Blend::new(out_frame, actual_len, v.offset, new_offset));
                    }
                    v.lap = new_lap;
                    let switch_at = self.jump_frame(v, lp, new_lap).max(out_frame);
                    self.history.push(switch_at, new_offset);
                }
            }
        }
    }

    fn voice_display_pos(&self, v: &Voice, next_frame: u64) -> f64 {
        if (next_frame as i64) < v.origin {
            return v.start_pos as f64;
        }
        let offset = if let Some(b) = v.blend {
            if next_frame >= b.end() {
                if let Some((target_offset, _)) = v.pending_exit { target_offset } else { b.final_offset() }
            } else if b.second.is_some() {
                b.old_offset
            } else {
                let new_pos = self.raw_pos_at(v, next_frame) - b.new_offset as f64;
                if self.loop_fault == LoopFault::PosEarlySwitch {
                    b.new_offset
                } else if self.loop_fault == LoopFault::PosLateOldLap
                    || self.looping.is_some_and(|lp| new_pos < lp.start as f64)
                {
                    b.old_offset
                } else {
                    b.new_offset
                }
            }
        } else {
            v.offset
        };
        self.raw_pos_at(v, next_frame) - offset as f64
    }

    fn sample_raw(&mut self, v: &Voice, offset: u64, out_frame: u64) -> Frame {
        let Some(loaded) = &self.slots[v.slot] else {
            return SILENCE;
        };
        let track = &loaded.track;

        if !v.used_tempo && v.seg.a == 1.0 && v.seg.b == 1.0 && v.seg.ramp_len == 0 {
            let dt = out_frame as i128 - v.origin as i128;
            if v.file_rate == self.rate {
                let idx = v.start_pos as i128 + dt - offset as i128;
                if idx < i64::MIN as i128 || idx > i64::MAX as i128 {
                    SILENCE
                } else {
                    let mut one = [SILENCE];
                    track.read(idx as i64, &mut one);
                    one[0]
                }
            } else {
                let num = dt * i128::from(v.file_rate);
                let den = i128::from(self.rate);
                let q = num.div_euclid(den);
                let r = num.rem_euclid(den);
                let int_pos = v.start_pos + q as i64 - offset as i64;
                let frac = r as f64 / den as f64;
                if self.linear_resample {
                    let mut pair = [SILENCE; 2];
                    track.read(int_pos, &mut pair);
                    let a = frac as f32;
                    [pair[0][0] + a * (pair[1][0] - pair[0][0]), pair[0][1] + a * (pair[1][1] - pair[0][1])]
                } else if let Some(table) = self.tables.iter().find(|t| t.file_rate == v.file_rate) {
                    table.read(track, int_pos, frac, &mut self.scratch)
                } else {
                    SILENCE
                }
            }
        } else {
            let pos = v.seg.pos_at(out_frame, v.file_rate, self.rate) - offset as f64;
            let int_pos = pos.floor() as i64;
            let frac = pos - int_pos as f64;
            if self.linear_resample {
                let mut pair = [SILENCE; 2];
                track.read(int_pos, &mut pair);
                let a = frac as f32;
                return [pair[0][0] + a * (pair[1][0] - pair[0][0]), pair[0][1] + a * (pair[1][1] - pair[0][1])];
            }
            let ratio = f64::from(v.file_rate) / f64::from(self.rate);
            let step = v.seg.speed_at(out_frame) * ratio;
            let scale = if self.loop_fault == LoopFault::FixedRateFilter { ratio.max(1.0) } else { step.max(1.0) };
            let radius = (68.0 * scale).ceil() as usize;
            let taps = (radius * 2).min(self.scratch.len());
            let half = (taps / 2 - 1) as i32;
            let cutoff = 0.475 / scale;
            let buf = &mut self.scratch[..taps];
            track.read(int_pos - i64::from(half), buf);

            let w = TAU * cutoff;
            let d0 = frac + f64::from(half);
            let mut sin_a = (w * d0).sin();
            let mut cos_a = (w * d0).cos();
            let step_sin = (-w).sin();
            let step_cos = (-w).cos();
            let inv_rad = 1.0 / (taps / 2) as f64;

            let mut l_sum = 0.0_f64;
            let mut r_sum = 0.0_f64;
            let mut w_sum = 0.0_f64;
            let mut d = d0;
            for &frame in buf.iter() {
                let sinc = if d.abs() < 1e-12 { 2.0 * cutoff } else { sin_a / (PI * d) };
                let wt = sinc * kaiser_win(d.abs() * inv_rad);
                l_sum += wt * f64::from(frame[0]);
                r_sum += wt * f64::from(frame[1]);
                w_sum += wt;
                let ns = sin_a * step_cos + cos_a * step_sin;
                let nc = cos_a * step_cos - sin_a * step_sin;
                sin_a = ns;
                cos_a = nc;
                d -= 1.0;
            }
            let inv = if w_sum.abs() > 1e-12 { 1.0 / w_sum } else { 1.0 };
            let mut out = [(l_sum * inv) as f32, (r_sum * inv) as f32];
            if self.loop_fault == LoopFault::TempoNoiseHum && self.tempo != 0.0 {
                let hum = (10.0_f64.powf(-85.0 / 20.0) * (TAU * 1000.0 * out_frame as f64 / f64::from(self.rate)).sin())
                    as f32;
                out[0] += hum;
            }
            if self.loop_fault == LoopFault::TempoHighDrop && self.tempo != 0.0 {
                out[0] *= 0.95;
                out[1] *= 0.95;
            }
            out
        }
    }

    fn sample_voice(&mut self, v: &mut Voice, out_frame: u64) -> Frame {
        if let Some(b) = v.blend
            && out_frame >= b.end()
        {
            v.offset = b.final_offset();
            v.blend = None;
        }
        let frame = if let Some(b) = v.blend {
            let old_s = self.sample_raw(v, b.old_offset, out_frame);
            let new_s = self.sample_raw(v, b.new_offset, out_frame);
            let w = if self.loop_fault == LoopFault::EqualPowerBlend {
                let t = (out_frame.saturating_sub(b.start) as f64 / b.len.max(1) as f64) * (PI * 0.5);
                [t.cos() as f32, t.sin() as f32]
            } else {
                b.weights_at(out_frame)
            };
            [old_s[0] * w[0] + new_s[0] * w[1], old_s[1] * w[0] + new_s[1] * w[1]]
        } else {
            self.sample_raw(v, v.offset, out_frame)
        };

        let rise_k = out_frame.saturating_sub(v.rise_start) as usize;
        let mut gain = if rise_k < self.rise_s.len() { self.rise_s[rise_k] } else { 1.0 };
        if let Some(dip_at) = self.exit_dip_at {
            let len = frames_in(10.0, self.rate).max(1);
            if (dip_at..dip_at + len).contains(&out_frame) {
                let t = (out_frame - dip_at) as f64 / len as f64;
                let depth = if self.loop_fault == LoopFault::SubtleExitDip { 0.023 } else { 1.0 };
                gain *= (1.0 - depth * (PI * t).sin().powi(4)) as f32;
            }
        }
        if self.loop_fault == LoopFault::QuietFirstReturn && v.lap == 1 && v.blend.is_none() {
            gain *= 0.5;
        }
        if let Some(fall_at) = v.fall_start {
            let fall_k = out_frame.saturating_sub(fall_at) as usize;
            if fall_k >= self.rise_f.len() {
                return SILENCE;
            }
            gain *= 1.0 - self.rise_f[fall_k];
            if self.loop_fault == LoopFault::HalfStopFallAfter12 && self.track_count >= 12 {
                gain *= 0.5;
            }
        }
        [frame[0] * gain, frame[1] * gain]
    }
}

impl Deck for ReferenceDeck {
    fn press(&mut self, mut press: Stamped) -> Result<(), Stamped> {
        if self.queue_len >= ROOM {
            return Err(press);
        }
        if matches!(press.press, Press::Load(_)) && (self.free_slot().is_none() || !self.return_slot_available()) {
            return Err(press);
        }
        if press.at < self.last_at {
            press.at = self.last_at;
        }
        self.last_at = press.at;
        let idx = (self.queue_head + self.queue_len) % ROOM;
        self.queue[idx] = Some(press);
        self.queue_len += 1;
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.in_128_block = out.len() == 128;
        for slot in out.iter_mut() {
            while self.queue_len > 0 {
                let due = self.queue[self.queue_head].as_ref().is_some_and(|p| p.at <= self.frame);
                if !due {
                    break;
                }
                if let Some(stamped) = self.queue[self.queue_head].take() {
                    self.queue_head = (self.queue_head + 1) % ROOM;
                    self.queue_len -= 1;
                    self.apply_press(stamped);
                }
            }

            let mut mix = SILENCE;
            let fall_len = self.f_frames();
            if let Some(mut v) = self.active {
                // Rule 42: tempo moves pressed during the 2 ms start rise take effect once the rise ends.
                if (self.frame as i64) >= v.origin
                    && let Some(pending) = v.pending_tempo.take()
                {
                    self.apply_voice_tempo_move(&mut v, self.frame, pending);
                }
                if self.loop_fault == LoopFault::LoseFractionAtZero
                    && v.seg.ramp_len > 0
                    && v.seg.b == 1.0
                    && self.frame as i64 >= v.seg.seg_frame + v.seg.ramp_len as i64
                {
                    let end_pos = v.seg.pos_at(self.frame, v.file_rate, self.rate).round();
                    v.seg = TempoSeg { seg_frame: self.frame as i64, seg_pos: end_pos, a: 1.0, b: 1.0, ramp_len: 0 };
                    self.seg_history.push(v.seg);
                }
                let (decoded, len) =
                    self.slots[v.slot].as_ref().map_or((0, Some(0)), |l| (l.track.decoded(), l.track.len()));
                if let Some(l) = len {
                    self.clamp_loop_to_len(l, v.file_rate);
                }
                self.update_active_loop(&mut v, self.frame);

                let radius = if !v.used_tempo && v.file_rate == self.rate {
                    0_i64
                } else {
                    let ratio = f64::from(v.file_rate) / f64::from(self.rate);
                    let scale = (v.seg.speed_at(self.frame) * ratio).max(1.0);
                    (68.0 * scale).ceil() as i64
                };
                let ahead_50 = frames_in(50.0, v.file_rate) as f64;
                let loop_limit = self.looping.map(|lp| lp.end());
                let can_resume = |pos: f64| {
                    len.is_some()
                        || loop_limit.is_some_and(|end| end + radius as f64 <= decoded as f64)
                        || pos + ahead_50 + radius as f64 <= decoded as f64
                };

                let pos_now = self.voice_display_pos(&v, self.frame);
                if v.in_hole {
                    if can_resume(pos_now) {
                        v.in_hole = false;
                        v.rise_start = self.frame;
                    } else {
                        self.missing += 1;
                    }
                } else if len.is_none() && v.hole_fall.is_none() {
                    let raw_end = self.raw_pos_at(&v, self.frame + fall_len) - v.offset as f64;
                    let capped_end = loop_limit.map_or(raw_end, |end| raw_end.min(end));
                    let end_pos = capped_end.ceil() as i64 + radius;
                    if end_pos >= decoded as i64 {
                        v.hole_fall = Some(self.frame);
                    }
                }

                if let Some(hf) = v.hole_fall
                    && self.frame >= hf + fall_len
                {
                    v.hole_fall = None;
                    if can_resume(pos_now) {
                        v.rise_start = self.frame;
                    } else {
                        v.in_hole = true;
                        self.missing += 1;
                    }
                }

                if !v.in_hole {
                    let mut s = self.sample_voice(&mut v, self.frame);
                    if let Some(hf) = v.hole_fall {
                        let g = 1.0 - self.rise_f[(self.frame - hf) as usize];
                        s[0] *= g;
                        s[1] *= g;
                    }
                    mix[0] += s[0];
                    mix[1] += s[1];
                }

                let next_pos = self.voice_display_pos(&v, self.frame + 1);
                // Rule 36: a loop ending on the last frame jumps instead of pausing at track end.
                let reached_end = if self.loop_fault == LoopFault::PauseAtEnd {
                    len.is_some_and(|l| self.raw_pos_at(&v, self.frame + 1) - v.offset as f64 >= l as f64)
                } else {
                    len.is_some_and(|l| {
                        next_pos >= l as f64
                            && !self.looping.is_some_and(|lp| self.jump_frame(&v, lp, v.lap + 1) <= self.frame + 1)
                    })
                };
                if reached_end {
                    self.active = None;
                    self.position = len.unwrap_or(0) as f64;
                    self.state = State::Paused;
                } else {
                    self.active = Some(v);
                    self.position = next_pos;
                }
            }
            for i in 0..MAX_FALLS {
                if let Some(mut v) = self.falls[i] {
                    if let Some(fall_at) = v.fall_start
                        && self.frame >= fall_at + fall_len
                    {
                        self.falls[i] = None;
                        continue;
                    }
                    let s = self.sample_voice(&mut v, self.frame);
                    self.falls[i] = Some(v);
                    mix[0] += s[0];
                    mix[1] += s[1];
                }
            }

            *slot = mix;
            self.frame += 1;
        }
        self.gc_slots();
    }

    fn status(&self) -> Status {
        let speed = match self.state {
            State::Playing | State::Previewing => self.active.map_or(0.0, |v| v.seg.speed_at(self.frame)),
            State::Empty | State::Paused => 0.0,
        };
        Status {
            frame: self.frame,
            state: self.state,
            track: self.track_count,
            position: self.position,
            cue: self.cue,
            quantize: self.quantize,
            tempo: self.tempo,
            speed,
            key_lock: self.key_lock,
            hand: false,
            mark: if self.looping.is_none() { self.mark.map(|(w, _)| w) } else { None },
            looping: self.looping,
            loop_beats: None,
            slip: false,
            ghost: None,
            missing: self.missing,
        }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        for slot in &mut self.returned {
            if let Some(loaded) = slot.take() {
                return Some(loaded);
            }
        }
        None
    }

    fn set_rate(&mut self, rate: u32) {
        let rate = rate.max(1);
        while self.queue_len > 0 {
            if let Some(stamped) = self.queue[self.queue_head].take() {
                self.queue_head = (self.queue_head + 1) % ROOM;
                self.queue_len -= 1;
                self.apply_press(stamped);
            }
        }
        self.falls = [None; MAX_FALLS];
        self.rate = rate;
        self.rise_s = rise(frames_in(START_MS, rate) as usize);
        self.rise_f = rise(frames_in(STOP_MS, rate) as usize);
        self.tables = cached_tables(rate);
        let max_taps = self.tables.iter().map(|t| t.taps).max().unwrap_or(2).max(512);
        self.scratch = vec![SILENCE; max_taps].into_boxed_slice();
        if matches!(self.state, State::Playing | State::Previewing) {
            let state = self.state;
            let len = self.current_slot.and_then(|s| self.track_len(s));
            let rounded = round_pause_pos(self.position, len);
            self.position = self.looping.map_or(rounded, |lp| wrap_paused_pos(rounded, lp)) as f64;
            self.start_voice(self.frame, state);
        }
        self.gc_slots();
    }

    fn set_loop_blend(&mut self, ms: f64) {
        if ms.is_finite() {
            self.blend_ms = ms.clamp(LOOP_SHORT_MS, LOOP_LONG_MS);
        }
    }
}

/// Fault wrapper around the real [`Engine`] so each fault-detection test runs fast and tests the real bench paths.
#[derive(Clone, Copy, Debug)]
enum EngineFault {
    /// Bundle 1: orthogonal faults that each break a distinct row.
    BundleA,
    /// Bundle 2: second set of orthogonal faults covering rises, cue attack, swaps, and cross-rate cuts.
    BundleB,
    /// Bundle 3: cross-rate late start and cross-rate position drift.
    BundleC,
    /// Isolated fault: only 22.05->44.1 passband attenuation (verifies High notes fails while False notes stays ok).
    QuietHigh22kOnly,
    /// Isolated fault: 25 ms right-channel delay on 96->48 (verifies Beat and Noise catch inter-channel skew).
    RightDelayed25msOn96To48,
    /// Isolated fault: inverted right channel on <44.1 kHz files (verifies High notes and Kick level catch polarity).
    InvertedLowRateOnly,
    /// Isolated fault: leaks finite previous buffer sound only on 64-frame blocks (verifies reused buffer check).
    LeakReusedBuffer64,
    /// Isolated fault: ignored `set_rate` while playing (verifies Pitch/Speed catch live card-rate switches).
    IgnoreSetRateOnly,
    /// Isolated fault: muted right side during reloaded Cue preview (verifies 10-min preview check).
    TenMinMutedReloadedPreview,
    /// Isolated fault: +0.0005 ticks on reloaded 96 kHz music (verifies 10-min cross-rate 0.0001 tolerance).
    TenMinCrossRateTicks,
    /// Isolated fault: jumps forward 64 frames on 44.1k->48k card change while keeping clock/pitch/position self-consistent.
    CardChangeJumpAheadOnly,
    /// Isolated fault: flips the sign of `out[64]` during a paused fall only in 128-frame blocks.
    BadFallIn128Only,
    /// Isolated fault: adds a small +2.5 frame position drift only after a decoding hole (`missing > 0`).
    DecodeHolePosDriftOnly,
    /// Isolated fault: delays audio by 4 frames after a decoding hole while keeping `status.position` right.
    DecodeHoleDelayedSoundOnly,
    /// 10-minute bundle: 12 ms first-use late block + silence/ticks after 10 s.
    TenMinStopAndLateFirst,
}

static FIRST_PLAY_DONE: AtomicBool = AtomicBool::new(false);

struct FaultyEngine {
    inner: Engine,
    card: u32,
    file: u32,
    fault: EngineFault,
    starts_seen: u64,
    cue_presses: u64,
    last_start_at: Option<u64>,
    right_delay: [f32; 1200],
    right_head: usize,
    frame_bias: u64,
    hole_delay: [Frame; 4],
    hole_head: usize,
    _ballast: Vec<u8>,
}

impl FaultyEngine {
    fn new(card: u32, fault: EngineFault) -> Self {
        let ballast = match fault {
            EngineFault::BundleA => vec![1u8; 22_000_000],
            _ => Vec::new(),
        };
        Self {
            inner: Engine::new(card),
            card,
            file: 0,
            fault,
            starts_seen: 0,
            cue_presses: 0,
            last_start_at: None,
            right_delay: [0.0; 1200],
            right_head: 0,
            frame_bias: 0,
            hole_delay: [SILENCE; 4],
            hole_head: 0,
            _ballast: ballast,
        }
    }
}

impl Deck for FaultyEngine {
    fn press(&mut self, mut press: Stamped) -> Result<(), Stamped> {
        if let Press::Load(loaded) = &press.press {
            self.file = loaded.track.rate();
        }
        let given = press.at;
        press.at += self.frame_bias;
        press.heard += self.frame_bias;
        let starting =
            self.inner.status().state == State::Paused && matches!(press.press, Press::Play | Press::CueDown);
        if starting {
            self.starts_seen += 1;
            self.last_start_at = Some(press.at);
        }
        if matches!(press.press, Press::CueDown) {
            self.cue_presses += 1;
        }
        match self.fault {
            EngineFault::BundleA => {
                // Shift only the 2nd start on same-rate playback by 1 frame (hits Exact) and snap plays on 96k (hits Press).
                if starting && self.card == 44_100 && self.file == 44_100 && self.starts_seen == 2 {
                    press.at += 1;
                }
                if starting && self.card == 96_000 {
                    press.at = press.at.div_ceil(256) * 256;
                }
            }
            EngineFault::BundleB => {
                // Start the 2 ms rise at the cue point (2 ms late) on 48->48 Cue starts (hits Cue attack).
                if starting && self.card == 48_000 && self.file == 48_000 && matches!(press.press, Press::CueDown) {
                    press.at += frames_in(START_MS, self.card);
                }
            }
            EngineFault::BundleC => {
                // Start 5 ms late on 48->44.1 (hits cross-rate Beat and Press to sound).
                if starting && self.file == 48_000 && self.card == 44_100 {
                    press.at += frames_in(5.0, self.card);
                }
            }
            _ => {}
        }
        self.inner.press(press).map_err(|back| Stamped { at: given, ..back })
    }

    fn render(&mut self, out: &mut [Frame]) {
        let leaked_old = if matches!(self.fault, EngineFault::LeakReusedBuffer64) && out.len() == 64 {
            out.first().map(|f| f[1]).filter(|v| v.is_finite())
        } else {
            None
        };

        let from = self.inner.status().frame;
        if matches!(self.fault, EngineFault::BundleA) && self.cue_presses >= 10 && self.card == 44_100 {
            for slot in out.chunks_mut(1) {
                self.inner.render(slot);
                if self.inner.status().state == State::Paused {
                    slot[0] = SILENCE;
                }
            }
        } else if matches!(self.fault, EngineFault::BundleB) && self.file == 44_100 && self.card == 48_000 {
            // Hard-cut stops on cross-rate 44.1->48 (hits Clicks).
            for slot in out.chunks_mut(1) {
                self.inner.render(slot);
                if self.inner.status().state == State::Paused {
                    slot[0] = SILENCE;
                }
            }
        } else {
            self.inner.render(out);
        }

        let status = self.inner.status();
        match self.fault {
            EngineFault::BundleA => {
                if self.file == 96_000 && self.card == 44_100 {
                    // -88 dB hum on left channel only (hits Noise).
                    for (i, frame) in out.iter_mut().enumerate() {
                        let hum = (10.0_f64.powf(-88.0 / 20.0)
                            * (TAU * 1000.0 * (from + i as u64) as f64 / f64::from(self.card)).sin())
                            as f32;
                        frame[0] += hum;
                    }
                }
                if self.file == 48_000 && self.card == 44_100 {
                    // Non-mirrored -80 dB false note at 7 kHz on right channel only (hits False notes).
                    for (i, frame) in out.iter_mut().enumerate() {
                        let spur = (10.0_f64.powf(-80.0 / 20.0)
                            * 0.9
                            * (TAU * 7000.0 * (from + i as u64) as f64 / f64::from(self.card)).sin())
                            as f32;
                        frame[1] += spur;
                    }
                }
                if self.file == 44_100 && self.card == 44_100 {
                    // One-sided 0.15 ms delay (~7 frames) on right channel only (hits Beat).
                    for frame in out.iter_mut() {
                        std::mem::swap(&mut frame[1], &mut self.right_delay[self.right_head]);
                        self.right_head = (self.right_head + 1) % 7;
                    }
                }
            }
            EngineFault::BundleB => {
                // Zero out the 2 ms rise on 44.1->44.1 (hits Exact + Clicks).
                if self.file == 44_100
                    && self.card == 44_100
                    && let Some(start_at) = self.last_start_at
                {
                    let rise_end = start_at + frames_in(START_MS, self.card);
                    for (i, frame) in out.iter_mut().enumerate() {
                        let at = from + i as u64;
                        if at >= start_at && at < rise_end {
                            *frame = SILENCE;
                        }
                    }
                }
                // Swap L and R on 48->44.1 (hits Noise).
                if self.file == 48_000 && self.card == 44_100 {
                    for frame in out.iter_mut() {
                        *frame = [frame[1], frame[0]];
                    }
                }
            }
            EngineFault::RightDelayed25msOn96To48 => {
                // Hold back right channel by 25 ms (1200 frames) on 96->48 (hits Beat + Noise).
                if self.file == 96_000 && self.card == 48_000 {
                    for frame in out.iter_mut() {
                        std::mem::swap(&mut frame[1], &mut self.right_delay[self.right_head]);
                        self.right_head = (self.right_head + 1) % self.right_delay.len();
                    }
                }
            }
            EngineFault::QuietHigh22kOnly => {
                if self.file == 22_050 && self.card == 44_100 {
                    for frame in out.iter_mut() {
                        frame[0] *= 0.95;
                        frame[1] *= 0.95;
                    }
                }
            }
            EngineFault::InvertedLowRateOnly => {
                if self.file > 0 && self.file < 44_100 {
                    for frame in out.iter_mut() {
                        frame[1] = -frame[1];
                    }
                }
            }
            EngineFault::TenMinStopAndLateFirst => {
                let sec = u64::from(self.card);
                for (i, frame) in out.iter_mut().enumerate() {
                    let at = from + i as u64;
                    if at >= 10 * sec {
                        *frame = if at.is_multiple_of(sec) { [1.0, 1.0] } else { SILENCE };
                    }
                }
                if status.state == State::Playing && !FIRST_PLAY_DONE.swap(true, Ordering::Relaxed) {
                    let start = Instant::now();
                    while start.elapsed() < Duration::from_millis(12) {
                        std::hint::spin_loop();
                    }
                }
            }
            EngineFault::TenMinMutedReloadedPreview => {
                if status.track >= 3 && status.state == State::Previewing {
                    for frame in out.iter_mut() {
                        frame[1] = 0.0;
                    }
                }
            }
            EngineFault::TenMinCrossRateTicks => {
                if status.track >= 3 && self.file > self.card && status.state == State::Playing {
                    for frame in out.iter_mut().step_by(32) {
                        if frame[1] != 0.0 {
                            frame[1] += 0.0005;
                        }
                    }
                }
            }
            EngineFault::BadFallIn128Only => {
                if out.len() == 128 && status.state == State::Paused && out[64] != SILENCE {
                    out[64] = [-out[64][0], -out[64][1]];
                }
            }
            EngineFault::DecodeHoleDelayedSoundOnly => {
                if status.missing > 0 {
                    for frame in out.iter_mut() {
                        std::mem::swap(frame, &mut self.hole_delay[self.hole_head]);
                        self.hole_head = (self.hole_head + 1) % self.hole_delay.len();
                    }
                }
            }
            EngineFault::BundleC
            | EngineFault::LeakReusedBuffer64
            | EngineFault::IgnoreSetRateOnly
            | EngineFault::CardChangeJumpAheadOnly
            | EngineFault::DecodeHolePosDriftOnly => {}
        }

        if let Some(old) = leaked_old {
            out[0][1] += old;
        }
    }

    fn status(&self) -> Status {
        let mut s = self.inner.status();
        s.frame = s.frame.saturating_sub(self.frame_bias);
        match self.fault {
            EngineFault::BundleA => {
                s.frame += 1;
                s.position += 1.0;
            }
            EngineFault::BundleB => {
                // Report a shifted position during the 2 ms start rise.
                if let Some(start_at) = self.last_start_at
                    && s.frame > start_at
                    && s.frame < start_at + frames_in(START_MS, self.card)
                {
                    s.position += 5.0;
                }
            }
            EngineFault::BundleC if self.file == 44_100 && self.card == 48_000 && s.state == State::Playing => {
                s.position += 50.0;
            }
            EngineFault::DecodeHolePosDriftOnly if s.missing > 0 => {
                s.position += 2.5;
            }
            _ => {}
        }
        s
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.inner.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        if matches!(self.fault, EngineFault::IgnoreSetRateOnly) {
            return;
        }
        self.card = rate;
        self.inner.set_rate(rate);
        if matches!(self.fault, EngineFault::CardChangeJumpAheadOnly)
            && rate == 48_000
            && self.inner.status().state == State::Playing
        {
            let mut skip = [SILENCE; 64];
            self.inner.render(&mut skip);
            self.frame_bias += 64;
        }
    }
}

fn find<'a>(rows: &'a [RealMeasurement], key: &str) -> &'a RealMeasurement {
    rows.iter().find(|m| m.key == key).unwrap_or_else(|| panic!("missing measure {key}"))
}

type Make<'a> = &'a (dyn Fn(u32) -> Box<dyn Deck> + Sync);
type Measure = fn(Make) -> Vec<RealMeasurement>;

/// Runs only the measures that a test looks at, side by side. The whole report takes many times longer.
fn measure_some(make: Make, measures: &[Measure]) -> Vec<RealMeasurement> {
    std::thread::scope(|scope| {
        let all: Vec<_> = measures.iter().map(|measure| scope.spawn(move || measure(make))).collect();
        all.into_iter().flat_map(|one| one.join().expect("a measure panicked")).collect()
    })
}

fn run_engine_fault(fault: EngineFault, measures: &[Measure]) -> Vec<RealMeasurement> {
    measure_some(&move |rate| Box::new(FaultyEngine::new(rate, fault)), measures)
}

const EXACT: Measure = |make| vec![measure_exact(make)];
const POSITION: Measure = |make| vec![measure_position(make)];
const CLICKS: Measure = |make| vec![measure_clicks(make)];
const BEAT: Measure = |make| measure_beat(make);
const NOISE: Measure = |make| measure_pitch_speed_noise(make);
const FALSE_AND_HIGH: Measure = measure_false_and_high_notes;
const PRESS: Measure = |make| vec![measure_press_to_sound(make)];
const MEMORY: Measure = |make| vec![measure_memory(make)];
/// All sound measures without key lock.
const WITHOUT_KEY_LOCK: [Measure; 19] = [
    EXACT,
    POSITION,
    CLICKS,
    BEAT,
    NOISE,
    FALSE_AND_HIGH,
    PRESS,
    MEMORY,
    |make| vec![measure_loop_laps(make)],
    |make| vec![measure_loop_position(make)],
    |make| vec![measure_loop_bass(make)],
    |make| vec![measure_loop_smooth(make)],
    |make| vec![measure_loop_hold(make)],
    |make| measure_loop_clicks_and_thump(make),
    |make| measure_loop_beat(make),
    |make| measure_tempo_noise_and_speed(make),
    |make| measure_tempo_false_and_high_notes(make),
    |make| vec![measure_tempo_clicks(make), measure_tempo_1k_moves(make)],
    |make| measure_tempo_loop(make),
];

#[test]
fn reference_deck_passes_every_real_measure() {
    let rows = measure_real_deck(false, &|rate| Box::new(ReferenceDeck::new(rate, false)));
    for m in &rows {
        eprintln!("{:<18} {:<12} {:>15}  ok={}  {}", m.name, m.target, m.display, m.ok, m.note);
        if m.key.starts_with("kl_") || m.key.starts_with("wheel_") || m.display == super::NOT_BUILT {
            // ReferenceDeck has no grain machine, wheel, jumps, slip or nudges; those rows are verified separately.
            continue;
        }
        if m.time_dependent {
            assert!(m.value.is_some(), "time row {} missing value", m.name);
        } else {
            assert!(m.ok, "reference deck failed {}: {} ({})", m.name, m.display, m.note);
        }
    }
    // Verify ReferenceDeck reports Status::key_lock accurately.
    let mut kl_ref = ReferenceDeck::new(44_100, false);
    assert!(!kl_ref.status().key_lock);
    kl_ref.press(Stamped { press: Press::KeyLock(true), at: 0, heard: 0 }).unwrap();
    kl_ref.render(&mut [SILENCE; 4]);
    assert!(kl_ref.status().key_lock);
    kl_ref.press(Stamped { press: Press::KeyLock(false), at: 4, heard: 4 }).unwrap();
    kl_ref.render(&mut [SILENCE; 4]);
    assert!(!kl_ref.status().key_lock);

    for key in [
        "slow_pct",
        "silence_ratio",
        "ten_min_wrong",
        "false_notes_db",
        "high_notes_db",
        "loop_laps_wrong",
        "loop_click_db",
        "loop_thump_db",
        "loop_hold_db",
        "loop_bass_db",
        "loop_smooth",
        "loop_first_beat_ms",
        "loop_first_level_db",
        "loop_first_shape_db",
        "loop_beat_ms",
        "loop_level_db",
        "loop_shape_db",
        "loop_pos_frames",
        "tempo_noise_db",
        "tempo_speed_pct",
        "tempo_false_db",
        "tempo_high_db",
        "tempo_click_db",
        "tempo_moves_ms",
        "tempo_loop_beat_ms",
        "tempo_loop_click_db",
        "kl_first_kick_db",
        "kl_beat_ms",
        "kl_switch_db",
        "kl_pitch_cents",
        "kl_loop_clk_db",
        "kl_loop_beat_ms",
        "kl_slow_pct",
        "wheel_pad_ms",
        "wheel_jog_ms",
        "wheel_scratch_ms",
        "wheel_place_wrong",
        "wheel_false_db",
        "wheel_click_db",
        "wheel_touches_ms",
        "wheel_slow_pct",
    ] {
        assert!(rows.iter().any(|m| m.key == key), "missing measure {key}");
    }
    assert!(rows.len() >= 52, "expected all step 1-4 measures, got {}", rows.len());
}

#[test]
fn panicking_deck_fails_each_measure_and_continues() {
    let all_panic = measure_real_deck(true, &|_| panic!("boom in new"));
    assert!(all_panic.len() >= 14);
    for m in &all_panic {
        assert!(!m.ok, "{} should have failed on panic", m.name);
        assert!(m.note.contains("panicked"), "{}: unexpected note '{}'", m.name, m.note);
    }

    let partial = measure_real_deck(true, &|rate| {
        if rate == 96_000 {
            panic!("boom at 96k");
        }
        Box::new(Engine::new(rate))
    });
    assert!(find(&partial, "exact_wrong").ok);
    assert!(find(&partial, "pos_frames").ok);
    assert!(!find(&partial, "beat_ms").ok);
    assert!(!find(&partial, "click_db").ok);
    assert!(!find(&partial, "noise_db").ok);
    assert!(!find(&partial, "false_notes_db").ok);
    assert!(!find(&partial, "press_max_ms").ok);
    assert!(!find(&partial, "memory_mb").ok);
}

#[test]
fn catches_core_faults_bundle_a() {
    // One run verifies 8 rows at once.
    let rows =
        run_engine_fault(EngineFault::BundleA, &[EXACT, POSITION, CLICKS, BEAT, NOISE, FALSE_AND_HIGH, PRESS, MEMORY]);
    assert!(!find(&rows, "exact_wrong").ok, "2nd middle start off by 1 frame was missed");
    assert!(!find(&rows, "pos_frames").ok, "clock + position off by 1 was missed");
    assert!(!find(&rows, "click_db").ok, "hard cut from 10th Cue press was missed");
    assert!(!find(&rows, "beat_ms").ok, "one-sided 0.15 ms right kick delay was missed");
    assert!(!find(&rows, "noise_db").ok, "one-sided -88 dB hum on 96k->44.1k was missed");
    assert!(!find(&rows, "false_notes_db").ok, "non-mirrored -80 dB spur at 7 kHz was missed");
    assert!(!find(&rows, "press_max_ms").ok, "block-snapped press delay was missed");
    assert!(!find(&rows, "memory_mb").ok, "22 MB engine allocation was missed");
}

#[test]
fn catches_blend_cue_attack_and_swap_bundle_b() {
    let rows = run_engine_fault(EngineFault::BundleB, &[EXACT, POSITION, CLICKS, BEAT, NOISE]);
    assert!(!find(&rows, "exact_wrong").ok, "silent 2 ms rise was missed");
    assert!(!find(&rows, "pos_frames").ok, "position shifting during 2 ms rise was missed");
    assert!(!find(&rows, "click_db").ok, "cross-rate hard-cut stop / silent rise was missed");
    assert!(!find(&rows, "cue_attack_db").ok, "fade starting at cue point was missed");
    assert!(!find(&rows, "noise_db").ok, "swapped L/R on 48k->44.1k was missed");
}

#[test]
fn catches_cross_rate_late_start_and_position_bundle_c() {
    let rows = run_engine_fault(EngineFault::BundleC, &[BEAT, PRESS, POSITION]);
    assert!(!find(&rows, "beat_ms").ok, "5 ms late 48->44.1 start was missed by Beat");
    assert!(!find(&rows, "press_max_ms").ok, "cross-rate 5 ms late start was missed by Press to sound");
    assert!(!find(&rows, "pos_frames").ok, "cross-rate +50 frame position error was missed by Position");
}

#[test]
fn catches_right_delayed_25ms_on_96_to_48() {
    let make = |rate| Box::new(FaultyEngine::new(rate, EngineFault::RightDelayed25msOn96To48)) as Box<dyn Deck>;
    let beat = measure_beat(&make);
    assert!(!find(&beat, "beat_ms").ok, "25 ms right delay on 96->48 was missed by Beat");
    let tone = measure_pitch_speed_noise(&make);
    assert!(!find(&tone, "noise_db").ok, "25 ms right delay on 96->48 was missed by Noise");
}

#[test]
fn catches_quiet_high_notes_on_22k() {
    let make = |rate| Box::new(FaultyEngine::new(rate, EngineFault::QuietHigh22kOnly)) as Box<dyn Deck>;
    let quiet = measure_false_and_high_notes(&make);
    assert!(!find(&quiet, "high_notes_db").ok, "-0.45 dB drop on 22.05->44.1k was missed");
    assert!(find(&quiet, "false_notes_db").ok, "pure scaling should not create false notes");
}

#[test]
fn catches_inverted_right_channel_on_low_rate() {
    let make = |rate| Box::new(FaultyEngine::new(rate, EngineFault::InvertedLowRateOnly)) as Box<dyn Deck>;
    let rates = measure_false_and_high_notes(&make);
    assert!(!find(&rates, "high_notes_db").ok, "inverted right channel on <44.1k missed by High notes");
    let beat = measure_beat(&make);
    assert!(!find(&beat, "level_db").ok, "inverted right channel on <44.1k missed by Kick level");
}

#[test]
fn catches_leaked_reused_output_buffer() {
    let make = |rate| Box::new(FaultyEngine::new(rate, EngineFault::LeakReusedBuffer64)) as Box<dyn Deck>;
    let exact = measure_exact(&make);
    assert!(!exact.ok, "finite residual leak on 64-frame reused buffer was missed");
}

#[test]
fn catches_linear_resampling_aliasing_and_rolloff() {
    let make = |rate| Box::new(ReferenceDeck::new(rate, true)) as Box<dyn Deck>;
    let linear = measure_false_and_high_notes(&make);
    assert!(!find(&linear, "false_notes_db").ok, "linear interpolation aliasing missed by False notes");
    assert!(!find(&linear, "high_notes_db").ok, "linear interpolation roll-off missed by High notes");
}

#[test]
fn catches_ignored_live_set_rate() {
    let make = |rate| Box::new(FaultyEngine::new(rate, EngineFault::IgnoreSetRateOnly)) as Box<dyn Deck>;
    let bad_rate = measure_pitch_speed_noise(&make);
    assert!(!find(&bad_rate, "pitch_cents").ok, "ignored set_rate while playing missed by Pitch");
}

#[test]
fn catches_ten_minute_stop_and_first_use_late_block() {
    FIRST_PLAY_DONE.store(false, Ordering::Relaxed);
    // Two runs: the second one is on time, and that must not hide the first.
    let combined =
        run_engine_fault(EngineFault::TenMinStopAndLateFirst, &[|make| measure_slowest_block_passes(make, 2)]);
    assert!(!find(&combined, "ten_min_wrong").ok, "silence/ticks after 10 s missed by 10-min sound");
    let slow = find(&combined, "slow_pct");
    assert!(!slow.ok, "12 ms first-use late block passed Slowest block");
    assert!(slow.value.is_some_and(|pct| pct > 100.0), "expected >100%, got {:?}", slow.value);
}

#[test]
fn catches_muted_reloaded_cue_preview() {
    let make = |rate| Box::new(FaultyEngine::new(rate, EngineFault::TenMinMutedReloadedPreview)) as Box<dyn Deck>;
    let muted = measure_slowest_block_passes(&make, 1);
    assert!(!find(&muted, "ten_min_wrong").ok, "muted right side during reloaded Cue preview was missed");
}

#[test]
fn catches_small_ticks_on_reloaded_cross_rate() {
    let make = |rate| Box::new(FaultyEngine::new(rate, EngineFault::TenMinCrossRateTicks)) as Box<dyn Deck>;
    let ticks = measure_slowest_block_passes(&make, 1);
    assert!(!find(&ticks, "ten_min_wrong").ok, "+0.0005 ticks on reloaded 96 kHz music were missed");
}

#[test]
fn catches_forward_jump_on_card_change() {
    let make = |rate| Box::new(FaultyEngine::new(rate, EngineFault::CardChangeJumpAheadOnly)) as Box<dyn Deck>;
    let pos = measure_position(&make);
    assert!(!pos.ok, "64-frame forward jump on 44.1k->48k card change was missed");
    assert!(pos.note.contains("card change"), "unexpected note: {}", pos.note);
}

#[test]
fn catches_distorted_stop_fall_after_twelve_loads() {
    let make =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::HalfStopFallAfter12)) as Box<dyn Deck>;
    let rows = measure_slowest_block_passes(&make, 1);
    let long = find(&rows, "ten_min_wrong");
    assert!(!long.ok, "half-amplitude stop fall after 12 loads was missed");
    assert!(long.note.contains("stop fall"), "unexpected note: {}", long.note);
}

#[test]
fn catches_loop_laps_drift_and_end_pause() {
    let make_round =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::RoundLength)) as Box<dyn Deck>;
    let r_round = measure_loop_laps(&make_round);
    assert!(!r_round.ok, "rounded fractional loop length passed Loop laps: {r_round:?}");

    let make_end = |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::PauseAtEnd)) as Box<dyn Deck>;
    let r_end = measure_loop_laps(&make_end);
    assert!(!r_end.ok, "pausing at end of track passed Loop laps: {r_end:?}");

    let make_none =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::IgnoreLoops)) as Box<dyn Deck>;
    let r_none = measure_loop_laps(&make_none);
    assert!(!r_none.ok, "ignoring loops passed Loop laps: {r_none:?}");
}

#[test]
fn catches_loop_clicks_thump_bass_and_smooth_faults() {
    let make_clean = |rate| Box::new(ReferenceDeck::new(rate, false)) as Box<dyn Deck>;
    let clean_ct = measure_loop_clicks_and_thump(&make_clean);
    let clean_click = find(&clean_ct, "loop_click_db");
    let clean_thump = find(&clean_ct, "loop_thump_db");
    assert!(clean_click.ok, "clean ReferenceDeck failed Loop clicks: {clean_click:?}");
    let clean_smooth = measure_loop_smooth(&make_clean);
    let clean_bass = measure_loop_bass(&make_clean);

    let make_cut = |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::HardCut)) as Box<dyn Deck>;
    let cut_ct = measure_loop_clicks_and_thump(&make_cut);
    let cut_click = find(&cut_ct, "loop_click_db");
    let cut_thump = find(&cut_ct, "loop_thump_db");
    assert!(!cut_click.ok, "hard-cut loop passed Loop clicks: {cut_click:?}");
    assert!(
        cut_thump.value.unwrap() > clean_thump.value.unwrap() + 15.0,
        "Loop thump did not distinguish hard cut ({:?}) from smooth blend ({:?})",
        cut_thump.value,
        clean_thump.value
    );

    let cut_smooth = measure_loop_smooth(&make_cut);
    assert!(
        cut_smooth.value.unwrap() > clean_smooth.value.unwrap() + 5.0,
        "Loop smooth did not distinguish hard cut ({:?}) from 40 ms blend ({:?})",
        cut_smooth.value,
        clean_smooth.value
    );

    let make_cut128 =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::HardCut128Only)) as Box<dyn Deck>;
    let cut128_rows = measure_loop_clicks_and_thump(&make_cut128);
    let cut128 = find(&cut128_rows, "loop_click_db");
    assert!(!cut128.ok, "128-frame-only hard-cut loop passed Loop clicks: {cut128:?}");

    let make_none =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::IgnoreLoops)) as Box<dyn Deck>;
    let no_loop_rows = measure_loop_clicks_and_thump(&make_none);
    let no_loop_click = find(&no_loop_rows, "loop_click_db");
    assert!(!no_loop_click.ok, "ignoring loops passed Loop clicks: {no_loop_click:?}");

    // Equal-power blend rises on in-phase bass instead of staying at 0.0 dB.
    let make_ep =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::EqualPowerBlend)) as Box<dyn Deck>;
    let ep_bass = measure_loop_bass(&make_ep);
    assert!(clean_bass.value.unwrap() < -2.0, "expected bass dip on 180 deg phase, got {:?}", clean_bass);
    assert!(
        ep_bass.display.starts_with("+2") || ep_bass.display.starts_with("+1") || ep_bass.display != clean_bass.display,
        "equal-power bass ({}) should differ from linear blend ({})",
        ep_bass.display,
        clean_bass.display
    );
}

#[test]
fn catches_loop_beat_first_and_later_faults_separately() {
    // Late Out resetting to start breaks beat timing on first and later returns.
    let make_late =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::LateResetsToStart)) as Box<dyn Deck>;
    let late_rows = measure_loop_beat(&make_late);
    assert!(!find(&late_rows, "loop_first_beat_ms").ok, "late Out reset to start passed Loop 1st beat");
    assert!(!find(&late_rows, "loop_beat_ms").ok, "late Out reset to start passed Loop beat");

    // Blending after J instead of before J eats the return kick's attack.
    let make_after =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::BlendAfterJump)) as Box<dyn Deck>;
    let after_rows = measure_loop_beat(&make_after);
    assert!(!find(&after_rows, "loop_first_shape_db").ok, "blend after J passed Loop 1st shape");
    assert!(!find(&after_rows, "loop_shape_db").ok, "blend after J passed Loop shape");
    assert!(!find(&after_rows, "loop_first_level_db").ok, "blend after J passed Loop 1st level");
    assert!(!find(&after_rows, "loop_level_db").ok, "blend after J passed Loop level");

    // Quiet lap 1 only: fails 1st return level & shape, while later returns stay green.
    let make_q1 =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::QuietFirstReturn)) as Box<dyn Deck>;
    let q1_rows = measure_loop_beat(&make_q1);
    assert!(!find(&q1_rows, "loop_first_level_db").ok, "quiet lap 1 passed Loop 1st level");
    assert!(!find(&q1_rows, "loop_first_shape_db").ok, "quiet lap 1 passed Loop 1st shape");
    assert!(find(&q1_rows, "loop_level_db").ok, "quiet lap 1 leaked into later returns Loop level");
    assert!(find(&q1_rows, "loop_shape_db").ok, "quiet lap 1 leaked into later returns Loop shape");

    // Shifted laps 2+ only: fails later beat timing, while 1st return timing stays green.
    let make_s2 =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::ShiftLaterReturns)) as Box<dyn Deck>;
    let s2_rows = measure_loop_beat(&make_s2);
    assert!(!find(&s2_rows, "loop_beat_ms").ok, "shifted laps 2+ passed Loop beat");
    assert!(find(&s2_rows, "loop_first_beat_ms").ok, "shifted laps 2+ leaked into Loop 1st beat");
}

#[test]
fn catches_loop_position_and_ten_min_loop_faults() {
    let make_early =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::PosEarlySwitch)) as Box<dyn Deck>;
    assert!(!measure_loop_position(&make_early).ok, "early position switch during [J-B, J) passed Loop position");

    let make_late =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::PosLateOldLap)) as Box<dyn Deck>;
    assert!(!measure_loop_position(&make_late).ok, "old-lap position during late blend passed Loop position");

    let make_no_loop =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::IgnoreLoops)) as Box<dyn Deck>;
    let no_loop_ten = measure_slowest_block_passes(&make_no_loop, 1);
    let long = find(&no_loop_ten, "ten_min_wrong");
    assert!(!long.ok, "ignoring loops in 10-minute script passed 10-min sound");
}

#[test]
fn catches_bad_fall_only_in_128_frame_blocks() {
    let make = |rate| Box::new(FaultyEngine::new(rate, EngineFault::BadFallIn128Only)) as Box<dyn Deck>;
    let clicks = measure_clicks(&make);
    assert!(!clicks.ok, "sign-flipped sample during 128-frame fall was missed by Clicks");
    assert!(clicks.note.contains("128"), "unexpected clicks note: {}", clicks.note);
    let exact = measure_exact(&make);
    assert!(!exact.ok, "sign-flipped sample during 128-frame fall was missed by Exact frames");
    assert!(exact.note.contains("128"), "unexpected exact note: {}", exact.note);
}

#[test]
fn catches_small_position_drift_and_wrong_sound_after_decode_hole() {
    let make_pos = |rate| Box::new(FaultyEngine::new(rate, EngineFault::DecodeHolePosDriftOnly)) as Box<dyn Deck>;
    let pos = measure_position(&make_pos);
    assert!(!pos.ok, "+2.5 frame position drift after decode hole was missed");
    assert!(pos.note.contains("decode hole"), "unexpected pos note: {}", pos.note);

    let make_snd = |rate| Box::new(FaultyEngine::new(rate, EngineFault::DecodeHoleDelayedSoundOnly)) as Box<dyn Deck>;
    let pos_snd = measure_position(&make_snd);
    assert!(!pos_snd.ok, "4-frame delayed audio after decode hole was missed by Position");
    assert!(pos_snd.note.contains("decode hole"), "unexpected pos note: {}", pos_snd.note);
    let exact_snd = measure_exact(&make_snd);
    assert!(!exact_snd.ok, "4-frame delayed audio after decode hole was missed by Exact frames");
    assert!(exact_snd.note.contains("decode hole"), "unexpected exact note: {}", exact_snd.note);
}

#[test]
fn silence_vs_music_judge_is_deterministic() {
    let ok = evaluate_silence_vs_music(
        vec![6_000; 100],
        vec![20_000; 100],
        vec![2_000; 100],
        vec![6_200; 100],
        vec![19_000; 100],
    );
    assert!(ok.0, "clean silence failed: {ok:?}");

    let slow_sil = evaluate_silence_vs_music(
        vec![6_000; 100],
        vec![20_000; 100],
        vec![40_000; 100],
        vec![6_000; 100],
        vec![20_000; 100],
    );
    assert!(!slow_sil.0, "slow paused silence passed: {slow_sil:?}");
}

#[test]
fn open_file_measures_real_audio_and_handles_errors() {
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../decode/tests/files/flac_48k.flac");
    let ok_rows = measure_open_file(&sample);
    assert_eq!(ok_rows.len(), 2);
    assert!(ok_rows[0].ok, "open_ready failed: {:?}", ok_rows[0]);
    assert!(ok_rows[1].info);

    let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("../decode/tests/files/does_not_exist.mp3");
    let err_rows = measure_open_file(&missing);
    assert!(!err_rows[0].ok);
    assert!(Baseline::load(&missing).is_ok());
}

/// Grain machine wrapper that delays stretched output by 2 ms (proves `KL beat` and `KL loop beat` catch 2 ms lateness).
struct LateStretch {
    inner: Box<dyn Stretch>,
    delay: Box<[Frame]>,
    head: usize,
}

impl LateStretch {
    fn make(rate: u32) -> Box<dyn Stretch> {
        let len = frames_in(2.0, rate.max(1)).max(1) as usize;
        Box::new(Self { inner: make_simple_stretch(rate), delay: vec![SILENCE; len].into_boxed_slice(), head: 0 })
    }
}

impl Stretch for LateStretch {
    fn hop(&self) -> usize {
        self.inner.hop()
    }
    fn reach(&self) -> usize {
        self.inner.reach()
    }
    fn behind(&self) -> usize {
        self.inner.behind()
    }
    fn lead(&self) -> usize {
        self.inner.lead()
    }
    fn begin(&mut self) {
        self.inner.begin();
        self.delay.fill(SILENCE);
        self.head = 0;
    }
    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        self.inner.grain(material, moved, out);
        for slot in out.iter_mut() {
            std::mem::swap(slot, &mut self.delay[self.head]);
            self.head = (self.head + 1) % self.delay.len();
        }
    }
}

/// Grain machine wrapper that burns ~0.9 ms per grain (proves `KL slowest` catches slow key-lock blocks).
struct SlowStretch {
    inner: Box<dyn Stretch>,
}

impl SlowStretch {
    fn make(rate: u32) -> Box<dyn Stretch> {
        Box::new(Self { inner: make_simple_stretch(rate) })
    }
}

impl Stretch for SlowStretch {
    fn hop(&self) -> usize {
        self.inner.hop()
    }
    fn reach(&self) -> usize {
        self.inner.reach()
    }
    fn behind(&self) -> usize {
        self.inner.behind()
    }
    fn lead(&self) -> usize {
        self.inner.lead()
    }
    fn begin(&mut self) {
        self.inner.begin();
    }
    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        self.inner.grain(material, moved, out);
        let start = Instant::now();
        while start.elapsed() < Duration::from_micros(900) {
            std::hint::spin_loop();
        }
    }
}

#[derive(Clone, Copy)]
enum KlFault {
    /// Distorts the first kick right after Play with key lock on (simulates immediate stretching).
    FirstKickStretched,
    /// Perturbs one sample at 0% key lock so output is no longer bit-for-bit identical to the file.
    BreakZeroExact,
    /// Injects a click when `Press::KeyLock` toggles while playing.
    SwitchClick,
    /// Injects a click during a key-locked loop.
    LoopClick,
    /// Ignores `Press::KeyLock` while playing (dead button during playback).
    DeadKeyLockButton,
}

struct KeyLockFaultDeck {
    inner: Engine,
    card: u32,
    fault: KlFault,
    play_at: Option<u64>,
    switch_click_at: Option<u64>,
    loop_clicked: bool,
}

impl KeyLockFaultDeck {
    fn new(card: u32, fault: KlFault) -> Self {
        let stretch = match fault {
            KlFault::DeadKeyLockButton => stretch_own::make,
            _ => KEY_LOCK_STRETCH,
        };
        Self {
            inner: Engine::with_key_lock(card, Some(stretch)),
            card,
            fault,
            play_at: None,
            switch_click_at: None,
            loop_clicked: false,
        }
    }
}

impl Deck for KeyLockFaultDeck {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        if matches!(self.fault, KlFault::DeadKeyLockButton)
            && self.inner.status().state == State::Playing
            && matches!(press.press, Press::KeyLock(_))
        {
            return Ok(());
        }
        if matches!(press.press, Press::Play) && self.play_at.is_none() {
            self.play_at = Some(press.at);
        }
        if matches!(press.press, Press::KeyLock(_)) && press.at > 0 {
            self.switch_click_at = Some(press.at);
        }
        self.inner.press(press)
    }

    fn render(&mut self, out: &mut [Frame]) {
        let from = self.inner.status().frame;
        self.inner.render(out);
        let st = self.inner.status();
        match self.fault {
            KlFault::FirstKickStretched => {
                if st.key_lock
                    && st.tempo != 0.0
                    && let Some(p) = self.play_at
                {
                    let origin = p + frames_in(START_MS, self.card);
                    for (i, frame) in out.iter_mut().enumerate() {
                        let at = from + i as u64;
                        if at >= origin && at < origin + frames_in(5.0, self.card) {
                            frame[0] *= 0.85;
                            frame[1] *= 0.85;
                        }
                    }
                }
            }
            KlFault::BreakZeroExact => {
                if st.key_lock
                    && st.tempo == 0.0
                    && let Some(p) = self.play_at
                {
                    let target = p + frames_in(START_MS, self.card) + 10;
                    if target >= from && target < from + out.len() as u64 {
                        out[(target - from) as usize][0] += 1e-5;
                    }
                }
            }
            KlFault::SwitchClick => {
                if let Some(at) = self.switch_click_at
                    && at >= from
                    && at < from + out.len() as u64
                {
                    let idx = (at - from) as usize;
                    out[idx][0] += 0.3;
                    out[idx][1] += 0.3;
                    self.switch_click_at = None;
                }
            }
            KlFault::LoopClick => {
                if !self.loop_clicked && st.key_lock && st.looping.is_some() && !out.is_empty() {
                    out[0][0] += 0.3;
                    out[0][1] += 0.3;
                    self.loop_clicked = true;
                }
            }
            KlFault::DeadKeyLockButton => {}
        }
    }

    fn status(&self) -> Status {
        self.inner.status()
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.inner.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        self.card = rate;
        self.inner.set_rate(rate);
    }
}

#[test]
fn catches_tempo_faults_on_every_tempo_row() {
    // 1. Tempo 0.01% off -> caught by Tempo speed (<=0.001%).
    let make_speed =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::TempoSpeedOff)) as Box<dyn Deck>;
    let r_speed = measure_tempo_noise_and_speed(&make_speed);
    let speed_row = find(&r_speed, "tempo_speed_pct");
    assert!(!speed_row.ok, "0.01% speed error passed Tempo speed: {speed_row:?}");
    eprintln!("FAULT TempoSpeedOff -> {} = {} ({})", speed_row.name, speed_row.display, speed_row.note);

    // 2. Position jumps by 1 frame at a move -> caught by Tempo 1k moves and Tempo clicks.
    let make_jump =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::TempoPosJump)) as Box<dyn Deck>;
    let r_jump_moves = measure_tempo_1k_moves(&make_jump);
    let r_jump_clk = measure_tempo_clicks(&make_jump);
    assert!(!r_jump_moves.ok, "1-frame jump per move passed Tempo 1k moves: {r_jump_moves:?}");
    assert!(!r_jump_clk.ok, "1-frame jump per move passed Tempo clicks: {r_jump_clk:?}");
    eprintln!(
        "FAULT TempoPosJump -> {} = {}, {} = {}",
        r_jump_moves.name, r_jump_moves.display, r_jump_clk.name, r_jump_clk.display
    );

    // 3. Filter doesn't follow speed -> caught by Tempo false (<-90 dB).
    let make_filt =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::FixedRateFilter)) as Box<dyn Deck>;
    let r_filt = measure_tempo_false_and_high_notes(&make_filt);
    let false_row = find(&r_filt, "tempo_false_db");
    assert!(!false_row.ok, "fixed-rate filter passed Tempo false: {false_row:?}");
    eprintln!("FAULT FixedRateFilter -> {} = {} ({})", false_row.name, false_row.display, false_row.note);

    // 4. Line loses its fraction at 0% -> caught by Tempo 1k moves and Tempo clicks.
    let make_frac =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::LoseFractionAtZero)) as Box<dyn Deck>;
    let r_frac_moves = measure_tempo_1k_moves(&make_frac);
    let r_frac_clk = measure_tempo_clicks(&make_frac);
    assert!(!r_frac_moves.ok, "losing fraction at 0% passed Tempo 1k moves: {r_frac_moves:?}");
    assert!(!r_frac_clk.ok, "losing fraction at 0% passed Tempo clicks: {r_frac_clk:?}");
    eprintln!(
        "FAULT LoseFractionAtZero -> {} = {}, {} = {}",
        r_frac_moves.name, r_frac_moves.display, r_frac_clk.name, r_frac_clk.display
    );

    // 5. Noise hum at non-zero tempo -> caught by Tempo noise.
    let make_hum =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::TempoNoiseHum)) as Box<dyn Deck>;
    let r_hum = measure_tempo_noise_and_speed(&make_hum);
    let noise_row = find(&r_hum, "tempo_noise_db");
    assert!(!noise_row.ok, "-85 dB tempo hum passed Tempo noise: {noise_row:?}");
    eprintln!("FAULT TempoNoiseHum -> {} = {} ({})", noise_row.name, noise_row.display, noise_row.note);

    // 6. High-note attenuation at non-zero tempo -> caught by Tempo high.
    let make_high =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::TempoHighDrop)) as Box<dyn Deck>;
    let r_high = measure_tempo_false_and_high_notes(&make_high);
    let high_row = find(&r_high, "tempo_high_db");
    assert!(!high_row.ok, "-0.45 dB drop at tempo passed Tempo high: {high_row:?}");
    eprintln!("FAULT TempoHighDrop -> {} = {} ({})", high_row.name, high_row.display, high_row.note);

    // 7. Loop while tempo moves: hard cut -> Tempo loop clk; shifted laps -> Tempo loop beat.
    let make_lclk =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::TempoLoopClick)) as Box<dyn Deck>;
    let r_lclk = measure_tempo_loop(&make_lclk);
    let lclk_row = find(&r_lclk, "tempo_loop_click_db");
    assert!(!lclk_row.ok, "hard cut in tempo loop passed Tempo loop clk: {lclk_row:?}");
    eprintln!("FAULT TempoLoopClick -> {} = {} ({})", lclk_row.name, lclk_row.display, lclk_row.note);

    let make_lbeat =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::ShiftLaterReturns)) as Box<dyn Deck>;
    let r_lbeat = measure_tempo_loop(&make_lbeat);
    let lbeat_row = find(&r_lbeat, "tempo_loop_beat_ms");
    assert!(!lbeat_row.ok, "shifted tempo loop laps passed Tempo loop beat: {lbeat_row:?}");
    eprintln!("FAULT ShiftLaterReturns -> {} = {} ({})", lbeat_row.name, lbeat_row.display, lbeat_row.note);
}

#[test]
fn catches_key_lock_faults_on_every_kl_row() {
    // 1. Stretched sound 2 ms late -> caught by KL beat and KL loop beat (<=1.0 ms).
    let make_late = |rate| Box::new(Engine::with_key_lock(rate, Some(LateStretch::make))) as Box<dyn Deck>;
    let r_late = measure_key_lock(&make_late);
    let kl_beat = find(&r_late, "kl_beat_ms");
    let kl_lbeat = find(&r_late, "kl_loop_beat_ms");
    assert!(!kl_beat.ok, "2 ms late stretch passed KL beat: {kl_beat:?}");
    assert!(!kl_lbeat.ok, "2 ms late stretch passed KL loop beat: {kl_lbeat:?}");
    eprintln!(
        "FAULT LateStretch(2ms) -> {} = {}, {} = {}",
        kl_beat.name, kl_beat.display, kl_lbeat.name, kl_lbeat.display
    );

    // 2. First kick stretched / 0% not bit-for-bit exact -> caught by KL 1st kick.
    let make_first = |rate| Box::new(KeyLockFaultDeck::new(rate, KlFault::FirstKickStretched)) as Box<dyn Deck>;
    let r_first = measure_key_lock(&make_first);
    let kl_first = find(&r_first, "kl_first_kick_db");
    assert!(!kl_first.ok, "distorted first kick passed KL 1st kick: {kl_first:?}");
    eprintln!("FAULT FirstKickStretched -> {} = {} ({})", kl_first.name, kl_first.display, kl_first.note);

    let make_zero = |rate| Box::new(KeyLockFaultDeck::new(rate, KlFault::BreakZeroExact)) as Box<dyn Deck>;
    let r_zero = measure_key_lock(&make_zero);
    let kl_zero = find(&r_zero, "kl_first_kick_db");
    assert!(!kl_zero.ok, "non-exact 0% KL passed KL 1st kick: {kl_zero:?}");
    eprintln!("FAULT BreakZeroExact -> {} = {} ({})", kl_zero.name, kl_zero.display, kl_zero.note);

    // 3. Click on KeyLock switch -> caught by KL switch clk.
    let make_sw = |rate| Box::new(KeyLockFaultDeck::new(rate, KlFault::SwitchClick)) as Box<dyn Deck>;
    let r_sw = measure_key_lock(&make_sw);
    let kl_sw = find(&r_sw, "kl_switch_db");
    assert!(!kl_sw.ok, "switch click passed KL switch clk: {kl_sw:?}");
    eprintln!("FAULT SwitchClick -> {} = {} ({})", kl_sw.name, kl_sw.display, kl_sw.note);

    // 4. Click in key-locked loop -> caught by KL loop clk.
    let make_lc = |rate| Box::new(KeyLockFaultDeck::new(rate, KlFault::LoopClick)) as Box<dyn Deck>;
    let r_lc = measure_key_lock(&make_lc);
    let kl_lc = find(&r_lc, "kl_loop_clk_db");
    assert!(!kl_lc.ok, "loop click passed KL loop clk: {kl_lc:?}");
    eprintln!("FAULT LoopClick -> {} = {} ({})", kl_lc.name, kl_lc.display, kl_lc.note);

    // 5. Dead KeyLock button while playing -> caught by KL switch pitch (<=1 cent).
    let make_dead = |rate| Box::new(KeyLockFaultDeck::new(rate, KlFault::DeadKeyLockButton)) as Box<dyn Deck>;
    let r_dead = measure_key_lock(&make_dead);
    let kl_pitch = find(&r_dead, "kl_pitch_cents");
    assert!(!kl_pitch.ok, "dead KeyLock button passed KL switch pitch: {kl_pitch:?}");
    eprintln!("FAULT DeadKeyLockButton -> {} = {} ({})", kl_pitch.name, kl_pitch.display, kl_pitch.note);

    // 6. Slow grain machine -> caught by KL slowest (<10%).
    let make_slow = |rate| Box::new(Engine::with_key_lock(rate, Some(SlowStretch::make))) as Box<dyn Deck>;
    let kl_slow = measure_key_lock_slowest(&make_slow);
    assert!(!kl_slow.ok, "slow stretch passed KL slowest: {kl_slow:?}");
    eprintln!("FAULT SlowStretch -> {} = {} ({})", kl_slow.name, kl_slow.display, kl_slow.note);
}

#[derive(Clone, Copy)]
enum WheelFault {
    /// Accumulates +0.5 ms of lag on every direction reversal under the hand.
    LagEachTurn,
    /// Adds speed-dependent delay (+1.5 ms per 1x of hand speed) to hand reports.
    SpeedDependentDelay,
    /// Clamps the tracked hand position at 0 instead of keeping negative positions (breaks rule 63).
    CutAtZero,
    /// Hard-mutes output whenever `|speed| < 0.35` under the hand instead of smooth `hand_volume`.
    VolumeJumpAtTurn,
    /// Drops hand release reports (`on == false`).
    LostRelease,
    /// Delays release timestamps by +3 ms so still touches delay the beat more than hold time.
    BadTouchDelay,
    /// Spins ~900 us per block when scratching at >= 7x speed.
    SlowHand,
    /// Only follows hand movement on touch 1, ignoring `gone` on every later touch.
    FirstTouchOnly,
}

struct WheelFaultDeck {
    inner: Engine,
    card: u32,
    fault: WheelFault,
    last_touch: u64,
    prev_at: Option<u64>,
    prev_gone: f64,
    prev_dir: i8,
    lag_s: f64,
    abs_pos: f64,
    touch_base: f64,
    max_sent_at: u64,
}

impl WheelFaultDeck {
    fn new(card: u32, fault: WheelFault) -> Self {
        Self {
            inner: Engine::with_key_lock(card, Some(KEY_LOCK_STRETCH)),
            card,
            fault,
            last_touch: 0,
            prev_at: None,
            prev_gone: 0.0,
            prev_dir: 0,
            lag_s: 0.0,
            abs_pos: 0.0,
            touch_base: 0.0,
            max_sent_at: 0,
        }
    }
}

impl Deck for WheelFaultDeck {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        if matches!(press.press, Press::Load(_)) {
            self.abs_pos = 0.0;
            self.touch_base = 0.0;
        }
        self.inner.press(press)
    }

    fn hand(&mut self, mut hand: Hand) -> Result<(), Hand> {
        let orig = hand;
        if hand.touch != self.last_touch {
            self.last_touch = hand.touch;
            self.prev_at = None;
            self.prev_gone = hand.gone;
            self.prev_dir = 0;
            self.touch_base = self.abs_pos;
        }
        match self.fault {
            WheelFault::LagEachTurn => {
                let d = hand.gone - self.prev_gone;
                let dir = if d > 1e-6 {
                    1
                } else if d < -1e-6 {
                    -1
                } else {
                    0
                };
                if dir != 0 && self.prev_dir != 0 && dir != self.prev_dir {
                    self.lag_s += 0.0005;
                }
                if dir != 0 {
                    self.prev_dir = dir;
                }
                self.prev_gone = hand.gone;
                hand.gone -= self.lag_s;
            }
            WheelFault::SpeedDependentDelay => {
                let speed = if let Some(pa) = self.prev_at
                    && hand.at > pa
                {
                    ((hand.gone - self.prev_gone) / ((hand.at - pa) as f64 / f64::from(self.card))).abs()
                } else {
                    0.0
                };
                self.prev_at = Some(hand.at);
                self.prev_gone = hand.gone;
                let extra = (speed.min(8.0) * 1.5 * f64::from(self.card) / 1000.0).round() as u64;
                let shifted = (hand.at + extra).max(self.max_sent_at);
                self.max_sent_at = shifted;
                hand.at = shifted;
            }
            WheelFault::CutAtZero => {
                let delta = hand.gone - self.prev_gone;
                self.prev_gone = hand.gone;
                self.abs_pos = (self.abs_pos + delta).max(0.0);
                hand.gone = self.abs_pos - self.touch_base;
            }
            WheelFault::LostRelease if !hand.on => {
                return Ok(());
            }
            WheelFault::BadTouchDelay if !hand.on => {
                hand.at += frames_in(3.0, self.card);
            }
            WheelFault::FirstTouchOnly if hand.touch > 1 => {
                hand.gone = 0.0;
            }
            _ => {}
        }
        self.inner.hand(hand).map_err(|_| orig)
    }

    fn set_wheel(&mut self, wheel: Wheel) {
        self.inner.set_wheel(wheel);
    }

    fn render(&mut self, out: &mut [Frame]) {
        match self.fault {
            WheelFault::VolumeJumpAtTurn => {
                // Render in 16-frame chunks under the hand so hard-muting below |speed| < 0.35 steps cleanly.
                if self.inner.status().hand {
                    for chunk in out.chunks_mut(16) {
                        self.inner.render(chunk);
                        let st = self.inner.status();
                        if st.hand && st.speed.abs() < 0.35 {
                            chunk.fill(SILENCE);
                        }
                    }
                } else {
                    self.inner.render(out);
                }
            }
            WheelFault::SlowHand => {
                self.inner.render(out);
                let st = self.inner.status();
                if st.hand && st.speed.abs() >= 7.0 {
                    let start = Instant::now();
                    while start.elapsed() < Duration::from_micros(900) {
                        std::hint::spin_loop();
                    }
                }
            }
            _ => self.inner.render(out),
        }
    }

    fn status(&self) -> Status {
        self.inner.status()
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.inner.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        self.card = rate;
        self.inner.set_rate(rate);
    }
}

/// Faulty scratch deck that uses linear interpolation (no anti-aliasing filter) under the hand at |speed| >= 1.5.
struct LinearScratchDeck {
    inner: Engine,
    track: Option<Arc<Track>>,
}

impl LinearScratchDeck {
    fn new(card: u32) -> Self {
        Self { inner: Engine::new(card), track: None }
    }
}

impl Deck for LinearScratchDeck {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        if let Press::Load(loaded) = &press.press {
            self.track = Some(loaded.track.clone());
        }
        self.inner.press(press)
    }

    fn hand(&mut self, hand: Hand) -> Result<(), Hand> {
        self.inner.hand(hand)
    }

    fn set_wheel(&mut self, wheel: Wheel) {
        self.inner.set_wheel(wheel);
    }

    fn render(&mut self, out: &mut [Frame]) {
        if !self.inner.status().hand {
            self.inner.render(out);
            return;
        }
        for slot in out.iter_mut() {
            let st = self.inner.status();
            self.inner.render(std::slice::from_mut(slot));
            if st.hand
                && st.speed.abs() >= 1.5
                && let Some(track) = &self.track
            {
                let int_pos = st.position.floor() as i64;
                let frac = (st.position - int_pos as f64) as f32;
                let mut pair = [SILENCE; 2];
                track.read(int_pos, &mut pair);
                let vol = hand_volume(st.speed) as f32;
                *slot = [
                    vol * (pair[0][0] + frac * (pair[1][0] - pair[0][0])),
                    vol * (pair[0][1] + frac * (pair[1][1] - pair[0][1])),
                ];
            }
        }
    }

    fn status(&self) -> Status {
        self.inner.status()
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.inner.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        self.inner.set_rate(rate);
    }
}

#[test]
fn catches_wheel_faults_on_every_wheel_row() {
    // 1. Hand that lags a little more each turn -> caught by Wheel scratch (<1 ms) and Wheel place (0 wrong).
    let make_lag = |rate| Box::new(WheelFaultDeck::new(rate, WheelFault::LagEachTurn)) as Box<dyn Deck>;
    let r_lag_scratch = measure_wheel_scratch(&make_lag);
    let r_lag_place = measure_wheel_place(&make_lag);
    assert!(!r_lag_scratch.ok, "lagging hand passed Wheel scratch: {r_lag_scratch:?}");
    assert!(!r_lag_place.ok, "lagging hand passed Wheel place: {r_lag_place:?}");
    eprintln!(
        "FAULT LagEachTurn -> {} = {} ({}), {} = {} ({})",
        r_lag_scratch.name,
        r_lag_scratch.display,
        r_lag_scratch.note,
        r_lag_place.name,
        r_lag_place.display,
        r_lag_place.note
    );

    // 2. Delay that depends on speed -> caught by Wheel pad delay and Wheel jog delay (spread <=1 ms).
    let make_spd = |rate| Box::new(WheelFaultDeck::new(rate, WheelFault::SpeedDependentDelay)) as Box<dyn Deck>;
    let r_spd = measure_wheel_delay(&make_spd);
    let pad = find(&r_spd, "wheel_pad_ms");
    let jog = find(&r_spd, "wheel_jog_ms");
    assert!(!pad.ok, "speed-dependent delay passed Wheel pad delay: {pad:?}");
    assert!(!jog.ok, "speed-dependent delay passed Wheel jog delay: {jog:?}");
    eprintln!(
        "FAULT SpeedDependentDelay -> {} = {} ({}), {} = {} ({})",
        pad.name, pad.display, pad.note, jog.name, jog.display, jog.note
    );

    // 3. Place cut at frame 0 -> caught by Wheel place (0 wrong).
    let make_zero = |rate| Box::new(WheelFaultDeck::new(rate, WheelFault::CutAtZero)) as Box<dyn Deck>;
    let r_zero = measure_wheel_place(&make_zero);
    assert!(!r_zero.ok, "place cut at frame 0 passed Wheel place: {r_zero:?}");
    eprintln!("FAULT CutAtZero -> {} = {} ({})", r_zero.name, r_zero.display, r_zero.note);

    // 4. Volume that jumps at a turn -> caught by Wheel clicks (<-80 dB), much louder than smooth corners.
    let make_vol = |rate| Box::new(WheelFaultDeck::new(rate, WheelFault::VolumeJumpAtTurn)) as Box<dyn Deck>;
    let r_vol = measure_wheel_clicks(&make_vol);
    assert!(!r_vol.ok, "volume jump at turn passed Wheel clicks: {r_vol:?}");
    assert!(r_vol.value.is_some_and(|db| db > -30.0), "expected loud jump click >-30 dB, got {r_vol:?}");
    eprintln!("FAULT VolumeJumpAtTurn -> {} = {} ({})", r_vol.name, r_vol.display, r_vol.note);

    // 5. Lost release -> caught by Wheel place (0 wrong) and Wheel 100 touch (<=0.1 ms).
    let make_rel = |rate| Box::new(WheelFaultDeck::new(rate, WheelFault::LostRelease)) as Box<dyn Deck>;
    let r_rel_place = measure_wheel_place(&make_rel);
    let r_rel_touch = measure_wheel_100_touches(&make_rel);
    assert!(!r_rel_place.ok, "lost release passed Wheel place: {r_rel_place:?}");
    assert!(!r_rel_touch.ok, "lost release passed Wheel 100 touch: {r_rel_touch:?}");
    eprintln!(
        "FAULT LostRelease -> {} = {} ({}), {} = {} ({})",
        r_rel_place.name,
        r_rel_place.display,
        r_rel_place.note,
        r_rel_touch.name,
        r_rel_touch.display,
        r_rel_touch.note
    );

    // 6. Extra touch delay -> caught by Wheel 100 touch (<=0.1 ms).
    let make_td = |rate| Box::new(WheelFaultDeck::new(rate, WheelFault::BadTouchDelay)) as Box<dyn Deck>;
    let r_td = measure_wheel_100_touches(&make_td);
    assert!(!r_td.ok, "extra touch delay passed Wheel 100 touch: {r_td:?}");
    eprintln!("FAULT BadTouchDelay -> {} = {} ({})", r_td.name, r_td.display, r_td.note);

    // 7. Linear interpolation under fast wheel -> caught by Wheel false (<-60 dB).
    let make_lin = |rate| Box::new(LinearScratchDeck::new(rate)) as Box<dyn Deck>;
    let r_lin = measure_wheel_false_notes(&make_lin);
    assert!(!r_lin.ok, "linear scratch passed Wheel false: {r_lin:?}");
    eprintln!("FAULT LinearScratch -> {} = {} ({})", r_lin.name, r_lin.display, r_lin.note);

    // 8. Slow wheel block at 8x -> caught by Wheel slowest (<10%).
    let make_slow = |rate| Box::new(WheelFaultDeck::new(rate, WheelFault::SlowHand)) as Box<dyn Deck>;
    let r_slow = measure_wheel_slowest(&make_slow);
    assert!(!r_slow.ok, "slow wheel block passed Wheel slowest: {r_slow:?}");
    eprintln!("FAULT SlowHand -> {} = {} ({})", r_slow.name, r_slow.display, r_slow.note);

    // 9. Wheel that only moves on the first touch -> caught by all multi-touch movement rows.
    let make_first = |rate| Box::new(WheelFaultDeck::new(rate, WheelFault::FirstTouchOnly)) as Box<dyn Deck>;
    let r_first_delay = measure_wheel_delay(&make_first);
    let first_pad = find(&r_first_delay, "wheel_pad_ms");
    let first_jog = find(&r_first_delay, "wheel_jog_ms");
    let first_scratch = measure_wheel_scratch(&make_first);
    let first_place = measure_wheel_place(&make_first);
    let first_touch = measure_wheel_100_touches(&make_first);
    assert!(!first_pad.ok, "first-touch-only passed Wheel pad delay: {first_pad:?}");
    assert!(!first_jog.ok, "first-touch-only passed Wheel jog delay: {first_jog:?}");
    assert!(!first_scratch.ok, "first-touch-only passed Wheel scratch: {first_scratch:?}");
    assert!(!first_place.ok, "first-touch-only passed Wheel place: {first_place:?}");
    assert!(!first_touch.ok, "first-touch-only passed Wheel 100 touch: {first_touch:?}");
    eprintln!(
        "FAULT FirstTouchOnly -> pad={} ({}), jog={} ({}), scratch={} ({}), place={} ({}), 100touch={} ({})",
        first_pad.display,
        first_pad.note,
        first_jog.display,
        first_jog.note,
        first_scratch.display,
        first_scratch.note,
        first_place.display,
        first_place.note,
        first_touch.display,
        first_touch.note,
    );
}

#[test]
fn catches_exit_dip_only_in_loop_hold() {
    let t0 = Instant::now();
    let real_hold = measure_loop_hold(&|rate| Box::new(Engine::new(rate)));
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "REAL Engine Loop hold = {} ({}) ok={} in {:.1} ms",
        real_hold.display, real_hold.note, real_hold.ok, elapsed_ms
    );

    // Smooth 10 ms dip to silence after LoopExit: Loop hold catches it, and no other row without key lock does.
    let make_dip = |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::ExitDip)) as Box<dyn Deck>;
    let rows = measure_some(&make_dip, &WITHOUT_KEY_LOCK);
    let failed = rows.iter().filter(|m| !m.info && !m.ok);
    let failed: Vec<_> = failed.map(|m| m.key).collect();
    let hold = find(&rows, "loop_hold_db");
    eprintln!("FAULT ExitDip -> {} = {} ({}), failed={failed:?}", hold.name, hold.display, hold.note);
    assert_eq!(failed, vec!["loop_hold_db"], "expected only loop_hold_db to fail on ExitDip, got {failed:?}");

    // Even a small -0.2 dB smooth dip after Exit fails Loop hold (<=0.01 dB).
    let make_subtle =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::SubtleExitDip)) as Box<dyn Deck>;
    let subtle = measure_loop_hold(&make_subtle);
    eprintln!("FAULT SubtleExitDip -> {} = {} ({})", subtle.name, subtle.display, subtle.note);
    assert!(!subtle.ok, "subtle -0.2 dB Exit dip passed Loop hold: {subtle:?}");

    // Equal-power blend (+3.01 dB swell at midpoint) also fails Loop hold.
    let make_ep =
        |rate| Box::new(ReferenceDeck::with_loop_fault(rate, false, LoopFault::EqualPowerBlend)) as Box<dyn Deck>;
    let ep = measure_loop_hold(&make_ep);
    eprintln!("FAULT EqualPowerBlend -> {} = {} ({})", ep.name, ep.display, ep.note);
    assert!(!ep.ok, "equal-power blend passed Loop hold: {ep:?}");
}

#[test]
fn kl_slowest_all_eight_stops_fall_inside_loop_blend() {
    let card_rate = 44_100_u32;
    let file_rate = 96_000_u32;
    let plan = kl_slowest_plan(card_rate);
    assert_eq!(plan.blen, frames_in(LOOP_MS, card_rate));
    assert!(plan.burst.is_multiple_of(256));
    assert!(plan.burst >= plan.blend_start && plan.burst + 256 <= plan.j2);
    for &st in &plan.stops {
        assert!(st >= plan.blend_start && st < plan.j2, "stop {st} outside [{}, {})", plan.blend_start, plan.j2);
    }

    // Two-level probe track: 0.2 in the loop body (old lap) and 0.8 before loop start (new lap).
    let speed = 1.0 + TEMPO_MAX;
    let ratio = f64::from(file_rate) / f64::from(card_rate);
    let lp_start_approx = ((plan.in_at - plan.origin) as f64 * speed * ratio).round() as usize;
    let mut frames = vec![[0.2_f32, 0.2_f32]; file_rate as usize * 2];
    frames[..lp_start_approx].fill([0.8_f32, 0.8_f32]);
    let track = Track::from_frames(file_rate, &frames);
    let mut deck = Engine::with_key_lock(card_rate, Some(stretch_own::make));
    for p in [
        Stamped { press: Press::Load(Loaded { track, beats: Arc::new(Beats::default()) }), at: 0, heard: 0 },
        Stamped { press: Press::KeyLock(true), at: 0, heard: 0 },
        Stamped { press: Press::Tempo(TEMPO_MAX), at: 0, heard: 0 },
        Stamped { press: Press::Play, at: plan.play_at, heard: plan.play_at },
        Stamped { press: Press::LoopIn, at: plan.in_at, heard: plan.in_at },
        Stamped { press: Press::LoopOut, at: plan.out_at, heard: plan.out_at },
    ] {
        deck.press(p).unwrap();
    }
    let mut buf = [SILENCE; 256];
    let burst_blocks = (plan.burst / 256) as usize;
    for _ in 0..burst_blocks {
        deck.render(&mut buf);
    }
    let lp = deck.status().looping.expect("loop must be active at burst block");
    let actual_j2 = plan.origin + ((lp.start as f64 + lp.behind(2) as f64) / (speed * ratio)).ceil() as u64;
    let actual_start = actual_j2 - plan.blen;
    for &st in &plan.stops {
        assert!(st >= actual_start && st < actual_j2, "stop {st} outside actual blend [{actual_start}, {actual_j2})");
    }
    // Render the burst block without stopping to verify audio rises through the blend from 0.2 toward 0.8.
    deck.render(&mut buf);
    assert!(
        buf.iter().any(|f| f[0] > 0.30 && f[0] < 0.70),
        "expected blended samples between 0.2 and 0.8 at burst, got {:.3}..{:.3}",
        buf[0][0],
        buf[255][0]
    );
}
