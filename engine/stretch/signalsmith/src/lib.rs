//! The Signalsmith Stretch library (MIT) as a grain machine. It competes with two others in step 3, and the bench picks one.

#![deny(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo)
)]

mod energy;
mod ffi;
mod transient;

use core::f32::consts::FRAC_1_SQRT_2;
use deck_core::{Frame, LOUDEST, QUIETEST, SILENCE, Stretch};
use energy::EnergyComp;
use ffi::Handle;
use transient::AttackGuard;

/// Slightly above Signalsmith Stretch's internal 1e-15 energy floor so our silence tracker never
/// underestimates its silence counter due to float summation order.
const SILENCE_ENERGY_FLOOR: f32 = 1e-14;

/// Fixed ring size for mapping past output frames back to material positions.
const MAP_CAP: usize = 32;

/// Configuration for one Signalsmith Stretch grain machine.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Sample rate in Hz (used by attack detection and energy band crossover).
    pub rate: u32,
    /// Analysis and synthesis window length, in frames.
    pub block_samples: usize,
    /// STFT interval between spectral frames, in frames.
    pub interval_samples: usize,
    /// Output frames completed per [`Stretch::grain`] call. Must divide `interval_samples` when `split_computation` is on,
    /// or equal `interval_samples` when off.
    pub hop_samples: usize,
    /// Spread one STFT computation across `interval_samples / hop_samples` grains.
    pub split_computation: bool,
    /// Encode stereo as Mid/Side through the stretcher so mono sum energy and identical L/R stay exact.
    pub mid_side: bool,
    /// Preserve sharp percussive attacks outside the long STFT window.
    pub preserve_attacks: bool,
    /// Restore incoherent overlap-add energy loss in two additive bands.
    pub restore_energy: bool,
}

impl Config {
    /// Builds a configuration for `rate` Hz from window length in milliseconds, overlap factor and split count.
    pub fn from_ms(rate: u32, block_ms: f64, overlap: usize, split_parts: usize) -> Self {
        let clamped_rate = rate.clamp(8_000, 384_000);
        let overlap = overlap.max(2);
        let split_parts = split_parts.max(1);
        let raw_block = (clamped_rate as f64 * block_ms * 0.001).floor() as usize;
        // Round interval down to a multiple of `2 * split_parts` so `block` is even and lead stays within budget.
        let step = 2 * split_parts;
        let raw_interval = (raw_block / overlap).max(step);
        let interval_samples = (raw_interval / step).max(1) * step;
        let block_samples = interval_samples * overlap;
        let hop_samples = interval_samples / split_parts;
        Self {
            rate: clamped_rate,
            block_samples,
            interval_samples,
            hop_samples,
            split_computation: split_parts > 1,
            mid_side: true,
            preserve_attacks: true,
            restore_energy: true,
        }
    }
}

/// Signalsmith Stretch wrapped behind the [`Stretch`] grain interface.
pub struct SignalsmithStretch {
    handle: Handle,
    hop: usize,
    reach: usize,
    behind: usize,
    lead: usize,
    block_samples: usize,
    interval_samples: usize,
    split_parts: usize,
    input_latency: usize,
    seek_length: usize,
    mid_side: bool,
    preserve_attacks: bool,
    restore_energy: bool,

    attack: AttackGuard,
    energy: EnergyComp,

    // Power-of-two ring buffers indexed by `(mat_idx as usize) & ring_mask`.
    raw_ring: Vec<Frame>,
    ducked_ring: Vec<Frame>,
    ring_mask: usize,

    // Recent `(out_frame, mat_frame)` grain centers for exact time-aligned energy comparison.
    pos_map: [(i64, i64); MAP_CAP],
    pos_len: usize,
    pos_head: usize,

    history: Vec<Frame>,
    scratch: Vec<Frame>,
    started: bool,
    silence_frames: usize,
    sub_grain: usize,
    interval_feed: usize,
    grain_count: usize,
    cur_n: i64,
    cur_m: i64,
}

impl SignalsmithStretch {
    /// Creates a grain machine with an explicit configuration. All memory is reserved here.
    pub fn with_config(config: Config) -> Self {
        let split_computation = config.split_computation;
        let interval = config.interval_samples.max(2);
        let block = config.block_samples.max(interval * 2);
        let hop = if split_computation {
            let h = config.hop_samples.clamp(1, interval);
            if interval.is_multiple_of(h) { h } else { interval }
        } else {
            interval
        };

        let Some(handle) = Handle::new(block, interval, split_computation) else {
            unreachable_fallback(block, interval, split_computation)
        };

        let actual_block = handle.block_samples();
        let actual_interval = handle.interval_samples();
        let split_parts = (actual_interval / hop).max(1);
        let input_latency = handle.input_latency();
        let output_latency = handle.output_latency();
        let seek_length = handle.seek_length();

        let attack = AttackGuard::new(config.rate);
        let pre_rise = if config.preserve_attacks { attack.pre_rise() } else { 0 };

        // `input_latency` frames after `material[reach]` feed Signalsmith; `pre_rise` extra frames let the
        // attack detector finalize the smooth duck ramp before frames enter Signalsmith's input buffer.
        let reach = (input_latency + pre_rise).max(actual_block.saturating_sub(input_latency)).max(hop);

        let behind = output_latency;

        // `stft.reset(0.1)` leaves residual 0.1 window products across `block - interval` output frames.
        // Past `block - interval`, `DynamicSTFT` divides `output.buffer / output.windowProducts` with zero
        // reset bias, giving exact reconstruction at 0% even with split computation enabled.
        let warmup_frames = actual_block.saturating_sub(actual_interval);
        let lead = warmup_frames.div_ceil(hop);

        // Ring buffer holds enough raw and ducked history to cover `2 * behind` at 2x speed plus attack tails.
        let min_ring = (4 * reach + 4 * behind + 4 * hop).max(1024);
        let ring_len = min_ring.next_power_of_two();
        let ring_mask = ring_len - 1;

        let scratch_len = seek_length.max(2 * hop);
        let energy = EnergyComp::new(config.rate, hop);

        Self {
            handle,
            hop,
            reach,
            behind,
            lead,
            block_samples: actual_block,
            interval_samples: actual_interval,
            split_parts,
            input_latency,
            seek_length,
            mid_side: config.mid_side,
            preserve_attacks: config.preserve_attacks,
            restore_energy: config.restore_energy,
            attack,
            energy,
            raw_ring: vec![SILENCE; ring_len],
            ducked_ring: vec![SILENCE; ring_len],
            ring_mask,
            pos_map: [(0, 0); MAP_CAP],
            pos_len: 0,
            pos_head: 0,
            history: vec![SILENCE; seek_length],
            scratch: vec![SILENCE; scratch_len],
            started: false,
            silence_frames: 0,
            sub_grain: 0,
            interval_feed: 0,
            grain_count: 0,
            cur_n: 0,
            cur_m: 0,
        }
    }

    fn record_pos(&mut self, n: i64, m: i64) {
        if let Some(slot) = self.pos_map.get_mut(self.pos_head) {
            *slot = (n, m);
        }
        self.pos_head = (self.pos_head + 1) % MAP_CAP;
        if self.pos_len < MAP_CAP {
            self.pos_len += 1;
        }
    }

    /// Maps an output frame `target_n` back to its material frame using recorded grain centers.
    fn map_out_to_mat(&self, target_n: i64) -> i64 {
        if self.pos_len == 0 {
            return 0;
        }
        let oldest = (self.pos_head + MAP_CAP - self.pos_len) % MAP_CAP;
        let first = self.pos_map.get(oldest).copied().unwrap_or((0, 0));
        if target_n <= first.0 || self.pos_len == 1 {
            return first.1 + (target_n - first.0);
        }
        let mut prev = first;
        for step in 1..self.pos_len {
            let idx = (oldest + step) % MAP_CAP;
            let cur = self.pos_map.get(idx).copied().unwrap_or(prev);
            if target_n <= cur.0 {
                let dn = cur.0 - prev.0;
                if dn <= 0 {
                    return cur.1;
                }
                let dm = cur.1 - prev.1;
                return prev.1 + ((target_n - prev.0) as f64 * (dm as f64 / dn as f64)).round() as i64;
            }
            prev = cur;
        }
        prev.1 + (target_n - prev.0)
    }

    fn fill_seek_history(&mut self, mat_end: i64) {
        let len = self.seek_length;
        let start = mat_end - len as i64;
        for (k, dst) in self.history.iter_mut().enumerate() {
            let m = start + k as i64;
            *dst = self.ducked_ring.get((m as usize) & self.ring_mask).copied().unwrap_or(SILENCE);
        }
    }

    #[inline]
    fn decode_frame(&self, frame: Frame) -> Frame {
        decode_frame(frame, self.mid_side)
    }
}

#[inline]
fn encode_frame(frame: Frame, mid_side: bool) -> Frame {
    let l = sanitize_sample(frame[0]);
    let r = sanitize_sample(frame[1]);
    if mid_side { [(l + r) * FRAC_1_SQRT_2, (l - r) * FRAC_1_SQRT_2] } else { [l, r] }
}

#[inline]
fn decode_frame(frame: Frame, mid_side: bool) -> Frame {
    let a = if frame[0].is_finite() { frame[0] } else { 0.0 };
    let b = if frame[1].is_finite() { frame[1] } else { 0.0 };
    if mid_side { [(a + b) * FRAC_1_SQRT_2, (a - b) * FRAC_1_SQRT_2] } else { [a, b] }
}

#[cold]
fn unreachable_fallback(_block: usize, _interval: usize, _split: bool) -> ! {
    // Only reached if the C++ allocator returns NULL during `make`, which runs outside the audio deadline.
    std::alloc::handle_alloc_error(std::alloc::Layout::new::<[u8; 64]>())
}

#[inline]
fn sanitize_sample(x: f32) -> f32 {
    if x.is_finite() && x.abs() >= QUIETEST { x.clamp(-LOUDEST, LOUDEST) } else { 0.0 }
}

impl Stretch for SignalsmithStretch {
    fn hop(&self) -> usize {
        self.hop
    }

    fn reach(&self) -> usize {
        self.reach
    }

    fn behind(&self) -> usize {
        self.behind
    }

    fn lead(&self) -> usize {
        self.lead
    }

    fn begin(&mut self) {
        self.handle.reset();
        self.attack.reset();
        self.energy.reset();
        self.raw_ring.fill(SILENCE);
        self.ducked_ring.fill(SILENCE);
        self.history.fill(SILENCE);
        self.pos_len = 0;
        self.pos_head = 0;
        self.started = false;
        self.silence_frames = 0;
        self.sub_grain = 0;
        self.interval_feed = 0;
        self.grain_count = 0;
        self.cur_n = 0;
        self.cur_m = 0;
    }

    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        let Some(out_slice) = out.get_mut(..self.hop) else {
            return;
        };
        let Some(mat_slice) = material.get(..self.reach * 2) else {
            out_slice.fill(SILENCE);
            return;
        };

        let mid_side = self.mid_side;
        let feed_end = self.reach + self.input_latency;
        let pre_rise = if self.preserve_attacks { self.attack.pre_rise() } else { 0 };
        let look_end = (feed_end + pre_rise).min(mat_slice.len());

        if !self.started {
            self.cur_n = 0;
            self.cur_m = 0;
            self.record_pos(0, 0);

            // Ingest the full initial window `[-reach .. look_end - reach)` into `raw_ring` and run onset detection.
            for (i, &s) in mat_slice.iter().enumerate().take(look_end) {
                let m = i as i64 - self.reach as i64;
                let enc = encode_frame(s, mid_side);
                if let Some(slot) = self.raw_ring.get_mut((m as usize) & self.ring_mask) {
                    *slot = enc;
                }
                if self.preserve_attacks {
                    self.attack.observe(m, enc);
                }
            }

            // Build the initial ducked `history` buffer ending at `feed_end` (material frame `+input_latency`).
            let copy_len = feed_end.min(self.seek_length);
            let mat_start = feed_end - copy_len;
            let hist_start = self.seek_length - copy_len;
            if let Some(pad) = self.history.get_mut(..hist_start) {
                pad.fill(SILENCE);
            }
            for k in 0..copy_len {
                let m = (mat_start + k) as i64 - self.reach as i64;
                let raw = self.raw_ring.get((m as usize) & self.ring_mask).copied().unwrap_or(SILENCE);
                let duck = if self.preserve_attacks { 1.0 - self.attack.duck_amount(m) } else { 1.0 };
                let ducked = [raw[0] * duck, raw[1] * duck];
                if let Some(slot) = self.ducked_ring.get_mut((m as usize) & self.ring_mask) {
                    *slot = ducked;
                }
                if let Some(h) = self.history.get_mut(hist_start + k) {
                    *h = ducked;
                }
            }

            // Pass 1.0 on the first grain so the result never depends on the arbitrary initial `moved`.
            self.handle.seek_and_process(&self.history, 1.0, out_slice);
            self.started = true;
            self.silence_frames = 0;
            self.interval_feed = 0;
            self.sub_grain = 1 % self.split_parts;
        } else {
            let prev_n = self.cur_n;
            let prev_m = self.cur_m;
            let feed = moved.min(self.hop * 2).min(feed_end);
            self.cur_n = prev_n + self.hop as i64;
            self.cur_m = prev_m + feed as i64;
            self.record_pos(self.cur_n, self.cur_m);

            // Ingest `feed` newly revealed lookahead frames into `raw_ring` and run onset detection.
            let look_start = look_end.saturating_sub(feed);
            for (i, &s) in mat_slice.iter().enumerate().take(look_end).skip(look_start) {
                let m = self.cur_m + (i as i64 - self.reach as i64);
                let enc = encode_frame(s, mid_side);
                if let Some(slot) = self.raw_ring.get_mut((m as usize) & self.ring_mask) {
                    *slot = enc;
                }
                if self.preserve_attacks {
                    self.attack.observe(m, enc);
                }
            }

            if self.preserve_attacks {
                self.attack.anchor_crossed(prev_n, prev_m, self.cur_n, self.cur_m);
            }

            // Prepare the `feed` newly ducked frames entering Signalsmith at `[feed_end - feed .. feed_end)`.
            let feed_start = feed_end - feed;
            let feed_mat_end = self.cur_m + (feed_end as i64 - self.reach as i64);
            let mut energy = 0.0_f32;
            if let Some(dst) = self.scratch.get_mut(..feed) {
                for (k, d) in dst.iter_mut().enumerate() {
                    let m = self.cur_m + ((feed_start + k) as i64 - self.reach as i64);
                    let raw = self.raw_ring.get((m as usize) & self.ring_mask).copied().unwrap_or(SILENCE);
                    let duck = if self.preserve_attacks { 1.0 - self.attack.duck_amount(m) } else { 1.0 };
                    let ducked = [raw[0] * duck, raw[1] * duck];
                    *d = ducked;
                    if let Some(slot) = self.ducked_ring.get_mut((m as usize) & self.ring_mask) {
                        *slot = ducked;
                    }
                    energy += ducked[0] * ducked[0] + ducked[1] * ducked[1];
                }

                let was_in_silence = self.silence_frames >= 2 * self.block_samples;
                if energy < SILENCE_ENERGY_FLOOR {
                    self.silence_frames = self.silence_frames.saturating_add(feed);
                    self.handle.feed_and_process(dst, out_slice);
                    if self.silence_frames >= 2 * self.block_samples {
                        self.sub_grain = 0;
                        self.interval_feed = 0;
                    } else if self.sub_grain == 0 {
                        self.interval_feed = 0;
                        self.sub_grain = 1 % self.split_parts;
                    } else {
                        self.interval_feed = self.interval_feed.saturating_add(feed);
                        self.sub_grain = (self.sub_grain + 1) % self.split_parts;
                    }
                } else if was_in_silence {
                    let rate = if feed > 0 { feed as f64 / self.hop as f64 } else { 1.0 };
                    self.fill_seek_history(feed_mat_end);
                    self.handle.seek_and_process(&self.history, rate, out_slice);
                    self.silence_frames = 0;
                    self.interval_feed = 0;
                    self.sub_grain = 1 % self.split_parts;
                } else {
                    self.silence_frames = 0;
                    let total_feed = self.interval_feed.saturating_add(feed);
                    // Signalsmith skips re-analysing `prevInput` when `|inputInterval - interval| == 1`, which
                    // causes pitch drift near +/-0.1% tempo. Re-seeding with `seek` forces exact re-analysis.
                    let needs_exact_reanalyse = self.sub_grain == 0 && total_feed.abs_diff(self.interval_samples) == 1;
                    if needs_exact_reanalyse {
                        let rate = total_feed as f64 / self.interval_samples as f64;
                        self.fill_seek_history(feed_mat_end);
                        self.handle.seek_and_process(&self.history, rate, out_slice);
                        self.interval_feed = 0;
                        self.sub_grain = 1 % self.split_parts;
                    } else {
                        self.handle.feed_and_process(dst, out_slice);
                        if self.sub_grain == 0 {
                            self.interval_feed = 0;
                            self.sub_grain = 1 % self.split_parts;
                        } else {
                            self.interval_feed = total_feed;
                            self.sub_grain = (self.sub_grain + 1) % self.split_parts;
                        }
                    }
                }
            } else {
                out_slice.fill(SILENCE);
            }
        }

        if self.preserve_attacks {
            self.attack.flush_state();
        }

        // Apply energy conservation to Signalsmith's steady output, then add back preserved attacks.
        let out_start = self.cur_n - self.behind as i64;
        let out_end = out_start + self.hop as i64;
        let warming_up = self.grain_count < self.lead;
        self.grain_count = self.grain_count.saturating_add(1);

        if self.preserve_attacks {
            let mat_start = self.map_out_to_mat(out_start);
            let mat_end = self.map_out_to_mat(out_end);
            if self.restore_energy {
                let near_atk = self.attack.near_attack(mat_start) || self.attack.near_attack(mat_end);
                self.energy.process(
                    &self.ducked_ring,
                    self.ring_mask,
                    mat_start,
                    mat_end,
                    warming_up || near_atk,
                    out_slice,
                );
            }
            self.attack.mix_into_output(out_start, out_slice, &self.raw_ring, self.ring_mask);
        } else if self.restore_energy {
            let mat_start = self.map_out_to_mat(out_start);
            let mat_end = self.map_out_to_mat(out_end);
            self.energy.process(&self.ducked_ring, self.ring_mask, mat_start, mat_end, warming_up, out_slice);
        }

        for frame in out_slice.iter_mut() {
            *frame = self.decode_frame(*frame);
        }
    }
}

/// Makes one for a sound card that runs at `rate`. Everything it will ever need is reserved here.
pub fn make(rate: u32) -> Box<dyn Stretch> {
    // 53.3 ms window at 6x overlap (2556/426 at 48 kHz, 2560-point FFT) keeps loop and tempo-move
    // clicks below -81 dB, reach at 28.1 ms, lead at 5 grains (44.4 ms <= 60 ms), and slowest grain under 4%.
    // Above 64 kHz, split each interval in two at 5x overlap so lead stays at 8 grains and per-grain cost stays low.
    let (overlap, split_parts) = if rate > 64_000 { (5, 2) } else { (6, 1) };
    Box::new(SignalsmithStretch::with_config(Config::from_ms(rate, 53.33, overlap, split_parts)))
}
