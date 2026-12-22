//! The Signalsmith Stretch library (MIT) as a grain machine. It competes with two others in step 3, and the bench picks one.

#![deny(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::todo)
)]

mod ffi;

use deck_core::{Frame, LOUDEST, QUIETEST, SILENCE, Stretch};
use ffi::Handle;

/// Slightly above Signalsmith Stretch's internal 1e-15 energy floor so our silence tracker never
/// underestimates its silence counter due to float summation order.
const SILENCE_ENERGY_FLOOR: f32 = 1e-14;

/// Configuration for one Signalsmith Stretch grain machine.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Analysis and synthesis window length, in frames.
    pub block_samples: usize,
    /// STFT interval between spectral frames, in frames.
    pub interval_samples: usize,
    /// Output frames completed per [`Stretch::grain`] call. Must divide `interval_samples` when `split_computation` is on,
    /// or equal `interval_samples` when off.
    pub hop_samples: usize,
    /// Spread one STFT computation across `interval_samples / hop_samples` grains.
    pub split_computation: bool,
}

impl Config {
    /// Builds a configuration for `rate` Hz from window length in milliseconds, overlap factor and split count.
    pub fn from_ms(rate: u32, block_ms: f64, overlap: usize, split_parts: usize) -> Self {
        let clamped_rate = rate.clamp(8_000, 384_000) as f64;
        let overlap = overlap.max(2);
        let split_parts = split_parts.max(1);
        let raw_block = (clamped_rate * block_ms * 0.001).round() as usize;
        // Round interval to a multiple of `2 * split_parts` so `block` is even and divides cleanly into hops.
        let step = 2 * split_parts;
        let raw_interval = (raw_block / overlap).max(step);
        let interval_samples = ((raw_interval + step / 2) / step).max(1) * step;
        let block_samples = interval_samples * overlap;
        let hop_samples = interval_samples / split_parts;
        Self { block_samples, interval_samples, hop_samples, split_computation: split_parts > 1 }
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
    scratch: Vec<Frame>,
    started: bool,
    silence_frames: usize,
    sub_grain: usize,
    interval_feed: usize,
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

        // `material[reach]` aligns with `input_pos - input_latency`. The earliest sample read by `seek` (which fills
        // `seek_length = block + interval` samples ending at `material[reach + input_latency]`) is at
        // `reach + input_latency - seek_length`, so `reach >= seek_length - input_latency`.
        let min_left = seek_length.saturating_sub(input_latency);
        let reach = min_left.max(input_latency);

        // Grain `g` places its analysis center at `output_latency` frames after the start of its own output.
        let behind = output_latency;

        // `stft.reset(0.1)` leaves residual 0.1 window products across `block - interval` output frames.
        // Without split computation, block 0 writes `[0, block)` and the first fully-overlapped interval without
        // reset bias starts at `block - interval`. With split computation, block 0 writes `[interval, interval + block)`
        // and the first fully-overlapped interval starts at `block`.
        let warmup_frames = if split_computation { actual_block } else { actual_block.saturating_sub(actual_interval) };
        let lead = warmup_frames.div_ceil(hop);

        let scratch_len = seek_length.max(2 * hop);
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
            scratch: vec![SILENCE; scratch_len],
            started: false,
            silence_frames: 0,
            sub_grain: 0,
            interval_feed: 0,
        }
    }

    fn seek_from_material(&mut self, mat_slice: &[Frame], end: usize, playback_rate: f64, out_slice: &mut [Frame]) {
        let seek_start = end.saturating_sub(self.seek_length);
        let seek_len = end - seek_start;
        if let (Some(src), Some(dst)) = (mat_slice.get(seek_start..end), self.scratch.get_mut(..seek_len)) {
            for (d, &s) in dst.iter_mut().zip(src.iter()) {
                *d = sanitize_frame(s);
            }
            self.handle.seek_and_process(dst, playback_rate, out_slice);
        } else {
            out_slice.fill(SILENCE);
        }
    }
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

#[inline]
fn sanitize_frame(frame: Frame) -> Frame {
    [sanitize_sample(frame[0]), sanitize_sample(frame[1])]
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
        self.started = false;
        self.silence_frames = 0;
        self.sub_grain = 0;
        self.interval_feed = 0;
    }

    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        let Some(out_slice) = out.get_mut(..self.hop) else {
            return;
        };
        let Some(mat_slice) = material.get(..self.reach * 2) else {
            out_slice.fill(SILENCE);
            return;
        };

        let end = self.reach + self.input_latency;

        if !self.started {
            // Pass 1.0 on the first grain so the result never depends on the arbitrary initial `moved`.
            self.seek_from_material(mat_slice, end, 1.0, out_slice);
            self.started = true;
            self.silence_frames = 0;
            self.interval_feed = 0;
            self.sub_grain = 1 % self.split_parts;
        } else {
            let feed = moved.min(self.hop * 2).min(end);
            let start = end - feed;
            if let (Some(src), Some(dst)) = (mat_slice.get(start..end), self.scratch.get_mut(..feed)) {
                let mut energy = 0.0_f32;
                for (d, &s) in dst.iter_mut().zip(src.iter()) {
                    let clean = sanitize_frame(s);
                    *d = clean;
                    energy += clean[0] * clean[0] + clean[1] * clean[1];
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
                    // Signalsmith's silence shortcut skips updating `prevInputOffset`. Re-seeding with `seek`
                    // restores exact input history and `timeFactor` without resetting the output overlap buffer.
                    let rate = if feed > 0 { feed as f64 / self.hop as f64 } else { 1.0 };
                    self.seek_from_material(mat_slice, end, rate, out_slice);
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
                        self.seek_from_material(mat_slice, end, rate, out_slice);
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

        for frame in out_slice.iter_mut() {
            frame[0] = if frame[0].is_finite() { frame[0] } else { 0.0 };
            frame[1] = if frame[1].is_finite() { frame[1] } else { 0.0 };
        }
    }
}

/// Makes one for a sound card that runs at `rate`. Everything it will ever need is reserved here.
pub fn make(rate: u32) -> Box<dyn Stretch> {
    // 26.7 ms window at 4x overlap (1280/320 at 48 kHz, 1176/294 at 44.1 kHz) keeps kicks sharp
    // and on time across -16%..+16%, bass steady, reach at 20 ms, lead at 3 grains, and per-grain
    // cost well below 0.2 ms. Above 64 kHz, split each interval in two to keep each grain fast.
    let split_parts = if rate > 64_000 { 2 } else { 1 };
    Box::new(SignalsmithStretch::with_config(Config::from_ms(rate, 80.0 / 3.0, 4, split_parts)))
}
