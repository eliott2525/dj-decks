//! Small decks that are right, or wrong in one known way. They test the bench, not the engine.

use deck_core::{Deck, Frame, Loaded, Press, ROOM, SILENCE, Stamped, State, Status, Track};
use std::collections::VecDeque;
use std::f64::consts::PI;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Half-width of the windowed-sinc filter used when reading between frames.
const SINC_RADIUS: usize = 16;
const SINC_TAPS: usize = SINC_RADIUS * 2;

/// What is wrong with a [`Pretend`] deck.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fault {
    /// It is right.
    None,
    /// Each jump is a cut, without a blend.
    Click,
    /// After the first jump, everything comes this many milliseconds too late.
    Late(f64),
    /// Every note is too high by this many cents. The track is also that much faster.
    Pitch(f64),
    /// Once, in the block that holds the middle of the first jump, it wastes this share of the block's deadline.
    Slow(f64),
}

#[derive(Debug, Clone, Copy)]
struct Segment {
    start_out: u64,
    start_track: u64,
    after_first_jump: bool,
}

/// Plays one track from output frame 0, and jumps where it is told to. It ignores every press, and gives every track
/// back at once.
///
/// It is written to be obviously right and not to be fast or complete: the real engine must not be built on it.
#[derive(Debug)]
pub struct Pretend {
    track: Arc<Track>,
    rate: u32,
    fault: Fault,
    segments: Vec<Segment>,
    blend: Vec<f64>,
    speed: f64,
    late_frames: f64,
    slow_frame: Option<u64>,
    slow_done: bool,
    cos_k: [f64; SINC_TAPS],
    sin_k: [f64; SINC_TAPS],
    frame: u64,
    seg_index: usize,
    missing: u64,
    /// Tracks to give back. It never grows past [`ROOM`], so it never reserves memory while playing.
    unwanted: VecDeque<Loaded>,
}

impl Pretend {
    /// `jumps` are pairs: at this output frame, go on from that track frame. They are in order and at least 50 ms apart.
    /// Panics if a jump target is less than 10 ms after the start of the track, because the blend would start before the
    /// file.
    /// A right deck blends the old place into the new one during the 10 ms that end at the jump, with a curve that
    /// adds nothing above 3 kHz. From the jump on, the sound is exactly the track.
    /// Output frame 0 is track frame 0. `rate` is the output rate, and the same as the track's.
    pub fn new(track: Arc<Track>, rate: u32, jumps: &[(u64, u64)], fault: Fault) -> Pretend {
        let rate = rate.max(1);
        let blend_len = ((f64::from(rate) * 0.010).round() as usize).max(1);
        for &(_, jump_target) in jumps {
            assert!(
                jump_target >= blend_len as u64,
                "jump target {jump_target} is less than 10 ms ({blend_len} frames) after the start of the track",
            );
        }
        let blend = build_blend_curve(blend_len);

        let mut segments = Vec::with_capacity(jumps.len() + 1);
        segments.push(Segment { start_out: 0, start_track: 0, after_first_jump: false });
        for &(jump_out, jump_target) in jumps {
            let seg = Segment { start_out: jump_out, start_track: jump_target, after_first_jump: true };
            if jump_out == 0 {
                segments[0] = seg;
            } else {
                segments.push(seg);
            }
        }

        let speed = match fault {
            Fault::Pitch(cents) if cents.is_finite() => 2.0_f64.powf(cents / 1200.0),
            _ => 1.0,
        };
        let late_frames = match fault {
            Fault::Late(ms) if ms.is_finite() => ms * f64::from(rate) / 1000.0,
            _ => 0.0,
        };
        let slow_frame = match fault {
            Fault::Slow(_) => jumps.first().map(|&(jump_out, _)| jump_out.saturating_sub((blend_len / 2) as u64)),
            _ => None,
        };

        let mut cos_k = [0.0; SINC_TAPS];
        let mut sin_k = [0.0; SINC_TAPS];
        let half_minus_one = (SINC_RADIUS - 1) as i32;
        for (j, (s, c)) in sin_k.iter_mut().zip(&mut cos_k).enumerate() {
            let k = j as i32 - half_minus_one;
            let angle = PI * f64::from(k) / SINC_RADIUS as f64;
            (*s, *c) = angle.sin_cos();
        }

        Pretend {
            track,
            rate,
            fault,
            segments,
            blend,
            speed,
            late_frames,
            slow_frame,
            slow_done: false,
            cos_k,
            sin_k,
            frame: 0,
            seg_index: 0,
            missing: 0,
            unwanted: VecDeque::with_capacity(ROOM),
        }
    }

    fn pos_in_segment(&self, seg: Segment, out_frame: u64) -> f64 {
        let offset = (out_frame as i128 - seg.start_out as i128) as f64;
        let delay = if seg.after_first_jump { self.late_frames } else { 0.0 };
        seg.start_track as f64 + offset * self.speed - delay
    }

    fn sample_at(&self, pos: f64) -> (Frame, bool) {
        if !pos.is_finite() || pos < -(SINC_TAPS as f64) {
            return (SILENCE, false);
        }
        if let Some(len) = self.track.len()
            && pos > len as f64 + SINC_TAPS as f64
        {
            return (SILENCE, false);
        }
        let nearest = pos.round();
        if (pos - nearest).abs() < 1e-12 {
            let mut single = [SILENCE; 1];
            let missing = self.track.read(nearest as i64, &mut single);
            return (single[0], missing > 0);
        }

        let base = pos.floor() as i64;
        let frac = pos - base as f64;
        let start = base.saturating_sub((SINC_RADIUS - 1) as i64);
        let mut buf = [SILENCE; SINC_TAPS];
        let missing = self.track.read(start, &mut buf);

        let sin_pi_frac = (PI * frac).sin();
        let (sin_f, cos_f) = (PI * frac / SINC_RADIUS as f64).sin_cos();
        let half_minus_one = (SINC_RADIUS - 1) as i32;

        let mut sum_l = 0.0f64;
        let mut sum_r = 0.0f64;
        let mut weight_sum = 0.0f64;

        for (j, &[left, right]) in buf.iter().enumerate() {
            let k = j as i32 - half_minus_one;
            let d = frac - f64::from(k);
            // sin(pi * (frac - k)) = (-1)^k * sin(pi * frac)
            let sin_pi_d = if k & 1 == 0 { sin_pi_frac } else { -sin_pi_frac };
            let sinc = sin_pi_d / (PI * d);

            // 4-term Blackman-Harris window evaluated via Chebyshev recurrences from cos(pi * d / R).
            let c1 = cos_f * self.cos_k[j] + sin_f * self.sin_k[j];
            let c2 = 2.0 * c1 * c1 - 1.0;
            let c3 = 4.0 * c1 * c1 * c1 - 3.0 * c1;
            let window = 0.35875 + 0.48829 * c1 + 0.14128 * c2 + 0.01168 * c3;
            let w = sinc * window;

            sum_l += w * f64::from(left);
            sum_r += w * f64::from(right);
            weight_sum += w;
        }

        if weight_sum == 0.0 {
            return (SILENCE, missing > 0);
        }
        ([(sum_l / weight_sum) as f32, (sum_r / weight_sum) as f32], missing > 0)
    }

    fn current_segment(&self, out_frame: u64) -> usize {
        let mut idx = self.seg_index;
        while idx + 1 < self.segments.len() && self.segments[idx + 1].start_out <= out_frame {
            idx += 1;
        }
        idx
    }
}

/// Cumulative sum of a `sin^6` window. Its first five derivatives vanish at both ends,
/// so a 10 ms blend adds nothing above 3 kHz on a full-volume low note.
fn build_blend_curve(len: usize) -> Vec<f64> {
    let steps = len + 1;
    let mut weights = Vec::with_capacity(steps);
    let mut total = 0.0f64;
    for k in 0..steps {
        let t = (k as f64 + 0.5) / steps as f64;
        let s = (PI * t).sin();
        let s2 = s * s;
        let w = s2 * s2 * s2;
        weights.push(w);
        total += w;
    }
    let mut curve = Vec::with_capacity(len);
    let mut acc = 0.0f64;
    for &w in weights.iter().take(len) {
        acc += w;
        curve.push(acc / total);
    }
    curve
}

impl Deck for Pretend {
    fn press(&mut self, stamped: Stamped) -> Result<(), Stamped> {
        if !matches!(stamped.press, Press::Load(_)) {
            return Ok(());
        }
        if self.unwanted.len() >= ROOM {
            return Err(stamped);
        }
        if let Press::Load(loaded) = stamped.press {
            self.unwanted.push_back(loaded);
        }
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        let start_time = Instant::now();
        let block_start = self.frame;
        let block_end = block_start + out.len() as u64;
        let blend_len = self.blend.len() as u64;

        for slot in out.iter_mut() {
            let n = self.frame;
            self.seg_index = self.current_segment(n);
            let seg = self.segments[self.seg_index];

            let (frame, had_missing) = if self.fault != Fault::Click
                && let Some(&next) = self.segments.get(self.seg_index + 1)
                && next.start_out > n
                && next.start_out - n <= blend_len
            {
                let blend_idx = (blend_len - (next.start_out - n)) as usize;
                let w = self.blend[blend_idx];
                let (old_s, old_miss) = self.sample_at(self.pos_in_segment(seg, n));
                let (new_s, new_miss) = self.sample_at(self.pos_in_segment(next, n));
                let mix = [
                    ((1.0 - w) * f64::from(old_s[0]) + w * f64::from(new_s[0])) as f32,
                    ((1.0 - w) * f64::from(old_s[1]) + w * f64::from(new_s[1])) as f32,
                ];
                (mix, old_miss || new_miss)
            } else {
                self.sample_at(self.pos_in_segment(seg, n))
            };

            *slot = frame;
            if had_missing {
                self.missing += 1;
            }
            self.frame += 1;
        }

        if let Fault::Slow(share) = self.fault
            && !self.slow_done
            && !out.is_empty()
            && let Some(target) = self.slow_frame
            && target >= block_start
            && target < block_end
        {
            self.slow_done = true;
            let secs = out.len() as f64 / f64::from(self.rate) * share;
            if let Ok(wait) = Duration::try_from_secs_f64(secs) {
                while start_time.elapsed() < wait {
                    std::hint::spin_loop();
                }
            }
        }
    }

    fn status(&self) -> Status {
        let seg = self.segments[self.current_segment(self.frame)];
        let raw_position = self.pos_in_segment(seg, self.frame);
        let (position, state) = match self.track.len() {
            Some(len) if raw_position >= len as f64 => (len as f64, State::Paused),
            _ => (raw_position.max(0.0), State::Playing),
        };
        Status { frame: self.frame, state, track: 0, position, cue: 0, quantize: false, missing: self.missing }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.unwanted.pop_front()
    }

    fn set_rate(&mut self, rate: u32) {
        assert_eq!(rate, self.rate, "pretend deck only supports its own rate ({}), got {rate}", self.rate);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::{Blocks, Script, run, slowest};

    fn sine_track(rate: u32, frames: usize, hz: f64) -> Arc<Track> {
        let data: Vec<Frame> = (0..frames)
            .map(|i| {
                let phase = 2.0 * PI * hz * i as f64 / f64::from(rate);
                [phase.sin() as f32, phase.cos() as f32]
            })
            .collect();
        Track::from_frames(rate, &data)
    }

    fn impulse_track(rate: u32, frames: usize, at: usize) -> Arc<Track> {
        let mut data = vec![SILENCE; frames];
        data[at] = [1.0, 1.0];
        Track::from_frames(rate, &data)
    }

    /// Peak DFT magnitude above `cutoff_hz` on a Hann-windowed slice, in dB relative to full scale.
    fn peak_above_hz_db(sound: &[Frame], rate: u32, cutoff_hz: f64) -> f64 {
        let n = sound.len();
        let mut hann = Vec::with_capacity(n);
        let mut hann_sum = 0.0;
        for i in 0..n {
            let w = 0.5 * (1.0 - (2.0 * PI * i as f64 / n as f64).cos());
            hann.push(w);
            hann_sum += w;
        }
        let start_bin = (cutoff_hz * n as f64 / f64::from(rate)).ceil() as usize;
        let end_bin = n / 2;
        let mut max_mag = 0.0f64;
        for bin in start_bin..=end_bin {
            let mut re_l = 0.0;
            let mut im_l = 0.0;
            let mut re_r = 0.0;
            let mut im_r = 0.0;
            let step = 2.0 * PI * bin as f64 / n as f64;
            for (i, &[l, r]) in sound.iter().enumerate() {
                let w = hann[i];
                let (s, c) = (step * i as f64).sin_cos();
                re_l += f64::from(l) * w * c;
                im_l -= f64::from(l) * w * s;
                re_r += f64::from(r) * w * c;
                im_r -= f64::from(r) * w * s;
            }
            let mag_l = 2.0 * re_l.hypot(im_l) / hann_sum;
            let mag_r = 2.0 * re_r.hypot(im_r) / hann_sum;
            max_mag = max_mag.max(mag_l).max(mag_r);
        }
        if max_mag == 0.0 { f64::NEG_INFINITY } else { 20.0 * max_mag.log10() }
    }

    #[test]
    fn right_deck_is_exact_after_jump_and_block_size_invariant() {
        let rate = 44_100;
        let frames: Vec<Frame> = (0..4000).map(|i| [i as f32 * 0.0001, -(i as f32) * 0.0001]).collect();
        let track = Track::from_frames(rate, &frames);
        let jumps = [(2000, 500)];
        let script = Script::new(3000);

        let mut d1 = Pretend::new(track.clone(), rate, &jumps, Fault::None);
        let mut d2 = Pretend::new(track.clone(), rate, &jumps, Fault::None);
        let r1 = run(&mut d1, &script, &Blocks::Same(256));
        let r2 = run(&mut d2, &script, &Blocks::Cycle(vec![1, 64, 127, 0, 512]));
        assert_eq!(r1.sound, r2.sound);

        // Before the 10 ms blend (441 frames), bit-for-bit exact.
        assert_eq!(&r1.sound[..1559], &frames[..1559]);
        // From the jump onward, bit-for-bit exact from track frame 500.
        assert_eq!(&r1.sound[2000..3000], &frames[500..1500]);
    }

    #[test]
    fn blend_adds_no_energy_above_3khz_while_click_fault_does() {
        let rate = 44_100;
        let track = sine_track(rate, 44_100, 180.0);
        // Jump to an opposite-phase point so a hard cut makes a big click.
        let jumps = [(20_000, 5_123)];
        let script = Script::new(24_000);

        let mut clean = Pretend::new(track.clone(), rate, &jumps, Fault::None);
        let mut click = Pretend::new(track, rate, &jumps, Fault::Click);
        let clean_rec = run(&mut clean, &script, &Blocks::Same(256));
        let click_rec = run(&mut click, &script, &Blocks::Same(256));

        // Check a 2048-frame window centered on the blend/cut around frame 19800..20000.
        let clean_db = peak_above_hz_db(&clean_rec.sound[18_800..20_848], rate, 3_000.0);
        let click_db = peak_above_hz_db(&click_rec.sound[18_800..20_848], rate, 3_000.0);
        println!("44.1 kHz 180 Hz jump >3 kHz: clean={clean_db:.1} dB, click={click_db:.1} dB");
        assert!(clean_db < -110.0, "blend leaked {clean_db:.1} dB above 3 kHz");
        assert!(click_db > -60.0, "click fault only reached {click_db:.1} dB");
    }

    #[test]
    fn late_fault_shifts_after_first_jump_by_exact_ms() {
        let rate = 48_000;
        // 0.5 ms at 48 kHz is exactly 24 frames.
        let track = impulse_track(rate, 10_000, 4_000);
        let jumps = [(5_000, 3_000)];
        let script = Script::new(8_000);

        let mut late = Pretend::new(track, rate, &jumps, Fault::Late(0.5));
        let rec = run(&mut late, &script, &Blocks::Same(256));

        // First impulse before jump lands at frame 4000 (on time).
        assert_eq!(rec.sound[4_000], [1.0, 1.0]);
        // After jump (5000 -> 3000), track frame 4000 would be at 6000, so 0.5 ms late is 6024.
        assert_eq!(rec.sound[6_024], [1.0, 1.0]);
        assert_eq!(rec.sound[6_000], SILENCE);
    }

    #[test]
    fn pitch_fault_shifts_frequency_accurately() {
        let rate = 44_100;
        let track = sine_track(rate, 44_100 * 3, 440.0);
        let script = Script::new(44_100 * 2);

        let mut pitched = Pretend::new(track, rate, &[], Fault::Pitch(3.0));
        let rec = run(&mut pitched, &script, &Blocks::Same(256));

        // Measure frequency via zero-crossing period over ~1 second.
        let mut crossings = Vec::new();
        for (offset, pair) in rec.sound[10_000..=54_100].windows(2).enumerate() {
            let a = f64::from(pair[0][0]);
            let b = f64::from(pair[1][0]);
            if a <= 0.0 && b > 0.0 {
                crossings.push((10_000 + offset) as f64 - a / (b - a));
            }
        }
        let cycles = (crossings.len() - 1) as f64;
        let span = crossings.last().unwrap() - crossings.first().unwrap();
        let hz = cycles * f64::from(rate) / span;
        let cents = 1200.0 * (hz / 440.0).log2();
        println!("pitch +3 cents measured: {hz:.4} Hz ({cents:.4} cents)");
        assert!((cents - 3.0).abs() < 0.01, "expected 3.00 cents, got {cents:.4}");
    }

    #[test]
    fn slow_fault_hits_target_share_once() {
        let rate = 44_100;
        let track = Track::from_frames(rate, &[SILENCE; 44_100]);
        let jumps = [(10_000, 1_000)];
        let script = Script::new(20_000);

        let result =
            slowest(&|| Box::new(Pretend::new(track.clone(), rate, &jumps, Fault::Slow(0.30))), &script, 256, rate, 2);
        // Middle of first jump is 10000 - 220 = 9780 -> block 9780 / 256 = 38.
        println!("slow(0.30) measured: block={}, nanos={}, share={:.4}", result.block, result.nanos, result.share);
        assert_eq!(result.block, 38);
        assert!(result.share >= 0.28, "expected ~0.30 share, got {:.3}", result.share);
    }

    #[test]
    fn blend_and_interpolator_stay_quiet_above_3khz_across_rates() {
        for rate in [44_100u32, 48_000, 96_000] {
            let track = sine_track(rate, rate as usize, 180.0);
            let jump_out = u64::from(rate) / 2;
            let jump_target = u64::from(rate) / 5 + 37;
            let jumps = [(jump_out, jump_target)];
            let script = Script::new(jump_out + 2048);

            let mut clean = Pretend::new(track.clone(), rate, &jumps, Fault::None);
            let mut late = Pretend::new(track.clone(), rate, &jumps, Fault::Late(0.5));
            let mut pitch = Pretend::new(track, rate, &jumps, Fault::Pitch(3.0));

            let clean_rec = run(&mut clean, &script, &Blocks::Same(256));
            let late_rec = run(&mut late, &script, &Blocks::Same(256));
            let pitch_rec = run(&mut pitch, &script, &Blocks::Same(256));

            let win_start = (jump_out as usize) - 1024;
            let win_end = win_start + 2048;
            let clean_db = peak_above_hz_db(&clean_rec.sound[win_start..win_end], rate, 3_000.0);
            let late_db = peak_above_hz_db(&late_rec.sound[win_start..win_end], rate, 3_000.0);
            let pitch_db = peak_above_hz_db(&pitch_rec.sound[win_start..win_end], rate, 3_000.0);
            println!("rate {rate}: clean={clean_db:.1} dB, late={late_db:.1} dB, pitch={pitch_db:.1} dB");

            assert!(clean_db < -110.0, "rate {rate}: clean blend leaked {clean_db:.1} dB");
            assert!(late_db < -105.0, "rate {rate}: late leaked {late_db:.1} dB");
            assert!(pitch_db < -105.0, "rate {rate}: pitch leaked {pitch_db:.1} dB");
        }
    }

    #[test]
    fn render_overwrites_dirty_buffer_and_counts_missing_frames() {
        let (mut writer, track) = Track::new(44_100, Some(100));
        writer.push(&[[0.5, -0.5]; 10]).unwrap();
        // Do not finish writer yet: chunks are not published until CHUNK frames or finish().
        let mut deck = Pretend::new(track, 44_100, &[], Fault::None);
        let mut out = [[99.0, -99.0]; 16];
        deck.render(&mut out);
        assert!(out.iter().all(|&f| f == SILENCE));
        assert_eq!(deck.status().missing, 16);
        assert_eq!(deck.status().frame, 16);

        // Empty render does not advance or fail.
        deck.render(&mut []);
        assert_eq!(deck.status().frame, 16);
        drop(writer);
    }
}
