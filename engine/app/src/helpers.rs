//! Platform-independent helpers for the test window, tested on Linux and macOS.

use crate::beats_file::{BeatsFile, MAX_FIRST_SECONDS, parse_number};
use crate::buttons::{Buttons, Key};
use deck_core::{Frame, Press, START_MS, Track};
use deck_decode::{Outcome, Problem};
use deck_live::{Nanos, Report};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Target block size requested from the sound card, in frames.
pub const TARGET_BLOCK_FRAMES: u32 = 128;

/// Maximum accepted age for an OS event timestamp (1 second, matching `HEARD_MAX`).
pub const MAX_EVENT_AGE_NS: u64 = 1_000_000_000;

/// Formats seconds as `mm:ss.mmm`. Non-finite or negative values format as `00:00.000`.
pub fn format_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "00:00.000".into();
    }
    let total_ms = (seconds * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_secs = total_ms / 1000;
    let secs = total_secs % 60;
    let mins = total_secs / 60;
    format!("{mins:02}:{secs:02}.{ms:03}")
}

/// Picks 128 frames if the card supports it, otherwise the smallest size above 128, or the largest below if 128 is above max.
pub fn choose_buffer_size(min: u32, max: u32) -> u32 {
    let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
    if TARGET_BLOCK_FRAMES < lo {
        lo
    } else if TARGET_BLOCK_FRAMES > hi {
        hi
    } else {
        TARGET_BLOCK_FRAMES
    }
}

/// Writes stereo frames into an interleaved output buffer of `channels` channels.
/// One channel receives the average; two or more channels receive left and right on the first two and silence on the rest.
pub fn mix_to_output(frames: &[Frame], out: &mut [f32], channels: usize) {
    if channels == 0 {
        return;
    }
    let count = frames.len().min(out.len() / channels);
    match channels {
        1 => {
            for (dst, frame) in out.iter_mut().take(count).zip(frames.iter()) {
                *dst = 0.5 * (frame[0] + frame[1]);
            }
        }
        2 => {
            for (dst, frame) in out.as_chunks_mut::<2>().0.iter_mut().take(count).zip(frames.iter()) {
                *dst = *frame;
            }
        }
        n => {
            for (dst, frame) in out.chunks_exact_mut(n).take(count).zip(frames.iter()) {
                dst[0] = frame[0];
                dst[1] = frame[1];
                for extra in &mut dst[2..] {
                    *extra = 0.0;
                }
            }
        }
    }
}

/// Converts a frame count at `rate` Hz to nanoseconds, rounded to the nearest nanosecond.
pub fn frames_to_nanos(frames: u64, rate: u32) -> u64 {
    if rate == 0 {
        return 0;
    }
    let rate = u128::from(rate);
    let nanos = (u128::from(frames) * 1_000_000_000 + rate / 2) / rate;
    nanos.min(u128::from(u64::MAX)) as u64
}

/// Computes when frame 0 leaves the speaker from CoreAudio's AUHAL `inTimeStamp->mHostTime` (`callback_ns`) plus the
/// extra hardware latency (`kAudioDevicePropertyLatency + kAudioStreamPropertyLatency`) in nanoseconds.
///
/// On macOS CoreAudio AUHAL, `callback_ns` already includes the I/O buffer and safety offset, so adding the block size
/// again (as `cpal`'s `playback` does) would double-count one block.
pub fn speaker_time(callback_ns: u64, hw_latency_ns: u64) -> Option<u64> {
    if callback_ns == 0 {
        return None;
    }
    Some(callback_ns.saturating_add(hw_latency_ns))
}

/// Validates an OS event timestamp against `fallback_now`.
/// Keeps timestamps up to 1 second old. Returns `(timestamp, was_too_old)`.
pub fn clamp_event_timestamp(event_ns: Nanos, fallback_now: Nanos) -> (Nanos, bool) {
    if event_ns == 0 || event_ns > fallback_now {
        return (fallback_now, false);
    }
    if fallback_now.saturating_sub(event_ns) <= MAX_EVENT_AGE_NS { (event_ns, false) } else { (fallback_now, true) }
}

/// Median of a non-empty slice of finite numbers.
pub fn median_f64(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    if values.len() % 2 == 1 { Some(values[mid]) } else { Some(0.5 * (values[mid - 1] + values[mid])) }
}

/// Result of measuring CoreAudio callback timestamps at one requested block size.
#[derive(Debug, Clone, PartialEq)]
pub enum BlockProbe {
    Measured { requested: u32, actual: u32, samples: usize, callback_minus_now_ms: f64, playback_minus_now_ms: f64 },
    Refused { requested: u32, reason: String },
}

/// Summary of the CoreAudio timestamp probe at 128 and 512 frames.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClockProbe {
    pub card_name: String,
    pub rate: u32,
    pub device_latency_frames: u32,
    pub stream_latency_frames: u32,
    pub safety_offset_frames: u32,
    pub block_128: Option<BlockProbe>,
    pub block_512: Option<BlockProbe>,
}

/// Compact representation of the 128 and 512 CoreAudio clock probe for the diagnostic line.
pub fn format_clock_probe_inline(probe: &ClockProbe) -> String {
    let mut parts = Vec::new();
    for entry in [&probe.block_128, &probe.block_512].into_iter().flatten() {
        parts.push(match entry {
            BlockProbe::Measured { requested, actual, callback_minus_now_ms, playback_minus_now_ms, .. } => {
                if requested == actual {
                    format!("clock {requested}: cb {callback_minus_now_ms:+.2} ms / pb {playback_minus_now_ms:+.2} ms")
                } else {
                    format!(
                        "clock {requested} (got {actual}): cb {callback_minus_now_ms:+.2} ms / pb {playback_minus_now_ms:+.2} ms"
                    )
                }
            }
            BlockProbe::Refused { requested, reason } => format!("clock {requested}: refused ({reason})"),
        });
    }
    parts.join(" | ")
}

/// Multi-line plain-English report for `--clock-check` and `numbers.txt`.
pub fn format_clock_probe_lines(probe: &ClockProbe) -> String {
    let rate = f64::from(probe.rate.max(1));
    let dev_ms = f64::from(probe.device_latency_frames) * 1000.0 / rate;
    let strm_ms = f64::from(probe.stream_latency_frames) * 1000.0 / rate;
    let safe_ms = f64::from(probe.safety_offset_frames) * 1000.0 / rate;

    let mut lines = Vec::new();
    lines.push(format!(
        "clock probe: card={} rate={} Hz hal_device={}f ({dev_ms:.2} ms) hal_stream={}f ({strm_ms:.2} ms) hal_safety={}f ({safe_ms:.2} ms)",
        probe.card_name, probe.rate, probe.device_latency_frames, probe.stream_latency_frames, probe.safety_offset_frames
    ));
    for entry in [&probe.block_128, &probe.block_512].into_iter().flatten() {
        match entry {
            BlockProbe::Measured { requested, actual, samples, callback_minus_now_ms, playback_minus_now_ms } => {
                let block_ms = f64::from(*actual) * 1000.0 / rate;
                lines.push(format!(
                    "clock block {requested} (got {actual} frames = {block_ms:.2} ms, {samples} callbacks): median(callback - now) = {callback_minus_now_ms:+.2} ms, median(playback - now) = {playback_minus_now_ms:+.2} ms"
                ));
            }
            BlockProbe::Refused { requested, reason } => {
                lines.push(format!("clock block {requested}: refused ({reason})"));
            }
        }
    }
    lines.join("\n")
}

/// Numbers shown in the bottom diagnostic bar and copied to the clipboard.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagInfo {
    pub late_blocks: u64,
    pub late_presses: u64,
    pub missing_frames: u64,
    pub slowest_ratio: f64,
    pub delay_seconds: f64,
    pub old_key_events: u64,
    pub card_name: String,
    pub card_rate: u32,
    pub card_block: u32,
    pub mac_kind: String,
    pub version: String,
    pub clock_probe: Option<ClockProbe>,
}

impl DiagInfo {
    /// Builds a diagnostic summary from a live engine report and device details.
    /// Includes the 2 ms start rise (`START_MS`) in press-to-sound delay per `engine/SPEC.md`.
    pub fn from_report(
        report: &Report,
        card_name: String,
        card_rate: u32,
        card_block: u32,
        mac_kind: String,
        version: String,
    ) -> Self {
        let delay_seconds =
            if report.delay.is_finite() && report.delay > 0.0 { report.delay + START_MS / 1000.0 } else { 0.0 };
        Self {
            late_blocks: report.late_blocks,
            late_presses: report.late_presses,
            missing_frames: report.status.missing,
            slowest_ratio: report.slowest,
            delay_seconds,
            old_key_events: 0,
            card_name,
            card_rate,
            card_block,
            mac_kind,
            version,
            clock_probe: None,
        }
    }
}

/// Plain-English error shown in the window when a file cannot be opened.
pub fn describe_open_problem(path: &Path, problem: &Problem) -> String {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("the file");
    match problem {
        Problem::Unreadable(msg) => format!("Could not open {name}: {msg}"),
        Problem::Unknown(Some(kind)) => format!("Cannot play {name}: {kind} files are not supported."),
        Problem::Unknown(None) => {
            format!("Cannot play {name}: not a supported audio file (MP3, AAC, ALAC, FLAC, WAV, AIFF).")
        }
        Problem::Empty => format!("Cannot play {name}: the file has no audio in it."),
    }
}

/// Plain-English notice shown in the window if background decoding found damaged frames or ended early.
pub fn describe_decode_outcome(outcome: &Outcome) -> Option<String> {
    match (outcome.damaged > 0, outcome.cut) {
        (true, true) => Some(format!(
            "Part of the file was damaged ({} frames replaced with silence) and the file ended early.",
            outcome.damaged
        )),
        (true, false) => {
            Some(format!("Part of the file was damaged ({} frames replaced with silence).", outcome.damaged))
        }
        (false, true) => Some("The file ended earlier than expected; what was read is ready.".into()),
        (false, false) => None,
    }
}

/// Single-line plain English summary that the owner can copy and paste back to us.
pub fn format_diagnostics(info: &DiagInfo) -> String {
    let slowest_pct = if info.slowest_ratio.is_finite() { info.slowest_ratio * 100.0 } else { 0.0 };
    let delay_ms = if info.delay_seconds.is_finite() { info.delay_seconds * 1000.0 } else { 0.0 };
    let mut line = format!(
        "late blocks: {} | late presses: {} | old keys: {} | sound missing: {} | slowest block: {:.1}% | press to sound: {:.1} ms | card: {} ({} Hz, {} frames) | Mac: {} | version: {}",
        info.late_blocks,
        info.late_presses,
        info.old_key_events,
        info.missing_frames,
        slowest_pct,
        delay_ms,
        info.card_name,
        info.card_rate,
        info.card_block,
        info.mac_kind,
        info.version,
    );
    if let Some(probe) = &info.clock_probe {
        let extra = format_clock_probe_inline(probe);
        if !extra.is_empty() {
            line.push_str(" | ");
            line.push_str(&extra);
        }
    }
    line
}

/// Validates the two beat text fields from the window.
pub fn parse_beats_inputs(bpm_text: &str, first_text: &str) -> Result<BeatsFile, String> {
    let bpm = parse_number(bpm_text)
        .ok_or_else(|| "BPM must be a number between 1 and 1000, for example 124.5.".to_string())?;
    if !(1.0..=1000.0).contains(&bpm) {
        return Err("BPM must be between 1 and 1000, for example 124.5.".into());
    }
    let first = parse_number(first_text)
        .ok_or_else(|| "First beat must be a number in seconds (0 to 86400), for example 0.35.".to_string())?;
    if first < 0.0 {
        return Err("First beat cannot be below 0 seconds.".into());
    }
    if first > MAX_FIRST_SECONDS {
        return Err("First beat is too large (must be at most 86400 seconds).".into());
    }
    Ok(BeatsFile { bpm, first: if first == 0.0 { 0.0 } else { first } })
}

/// Tracks physical keys whose press was accepted so their release is never lost even if modifiers or layout change.
#[derive(Debug)]
pub struct PhysicalKeyTracker<P> {
    buttons: Buttons,
    held: Vec<(P, Key)>,
}

impl<P: Copy + Eq> Default for PhysicalKeyTracker<P> {
    fn default() -> Self {
        Self::new()
    }
}

impl<P: Copy + Eq> PhysicalKeyTracker<P> {
    pub fn new() -> Self {
        Self { buttons: Buttons::new(), held: Vec::with_capacity(4) }
    }

    /// Processes a physical key event.
    /// Returns `(consumed, Option<Press>)`:
    /// - A key-down is accepted only when `allow_press` is true and `mapped_key` is `Some`.
    /// - A key-up for a previously accepted physical key is ALWAYS consumed and released, even when `allow_press` is false
    ///   or `mapped_key` changed (e.g. Ctrl/Cmd/Alt pressed while holding Cue).
    pub fn handle(
        &mut self,
        physical: P,
        mapped_key: Option<Key>,
        is_down: bool,
        allow_press: bool,
    ) -> (bool, Option<Press>) {
        if is_down {
            if !allow_press {
                return (false, None);
            }
            let Some(key) = mapped_key else {
                return (false, None);
            };
            if !self.held.iter().any(|(p, _)| *p == physical) {
                self.held.push((physical, key));
            }
            return (true, self.buttons.down(key));
        }

        if let Some(pos) = self.held.iter().position(|(p, _)| *p == physical) {
            let (_, key) = self.held.swap_remove(pos);
            return (true, self.buttons.up(key));
        }

        (false, None)
    }

    /// Direct logical key injection (used by `--smoke` through the same `Buttons` path).
    pub fn handle_logical(&mut self, key: Key, is_down: bool) -> Option<Press> {
        if is_down { self.buttons.down(key) } else { self.buttons.up(key) }
    }

    /// Releases all held keys on focus loss or when entering a text field.
    pub fn focus_lost(&mut self) -> Option<Press> {
        self.held.clear();
        self.buttons.focus_lost()
    }

    pub fn toggle_quantize(&mut self) -> Press {
        self.buttons.toggle_quantize()
    }
}

/// Tracks the on-screen mouse Cue button so both hold and quick single-frame taps emit CueDown + CueUp in order.
#[derive(Debug, Default)]
pub struct MouseCueTracker {
    held: bool,
}

impl MouseCueTracker {
    /// Computes the ordered presses to emit for this UI frame.
    /// `pressed_ts` and `released_ts` are the left-mouse timestamps captured in winit during this frame, if any.
    pub fn update(
        &mut self,
        is_down_now: bool,
        clicked: bool,
        pressed_ts: Option<Nanos>,
        released_ts: Option<Nanos>,
        fallback_now: Nanos,
    ) -> Vec<(Press, Nanos)> {
        let mut out = Vec::new();
        let down_at = pressed_ts.unwrap_or(fallback_now);
        let up_at = released_ts.unwrap_or(fallback_now);

        match (self.held, is_down_now) {
            (false, true) => {
                self.held = true;
                out.push((Press::CueDown, down_at));
            }
            (true, false) => {
                self.held = false;
                out.push((Press::CueUp, up_at));
            }
            (false, false) if clicked => {
                // Press and release happened in the same UI frame: emit both in order.
                out.push((Press::CueDown, down_at));
                out.push((Press::CueUp, up_at.max(down_at)));
            }
            (true, true) => {
                // If released and pressed again within the same UI frame, reflect both edges.
                if let (Some(u), Some(d)) = (released_ts, pressed_ts)
                    && u <= d
                {
                    out.push((Press::CueUp, u));
                    out.push((Press::CueDown, d));
                }
            }
            _ => {}
        }
        out
    }

    /// Releases a held mouse Cue button when the window loses focus.
    pub fn focus_lost(&mut self, when: Nanos) -> Option<(Press, Nanos)> {
        if self.held {
            self.held = false;
            Some((Press::CueUp, when))
        } else {
            None
        }
    }
}

/// Calculates a 12-second 120 BPM test track with clear kicks on every beat and a soft stereo tone, for `--smoke`.
pub fn smoke_track(rate: u32) -> (Arc<Track>, BeatsFile) {
    let rate = rate.max(1);
    let beats = BeatsFile { bpm: 120.0, first: 0.5 };
    let total_frames = (rate as usize) * 12;
    let beat_gap = (rate as f64) * 60.0 / beats.bpm;
    let first_frame = (beats.first * rate as f64).round() as usize;
    let kick_len = (rate as f64 * 0.08) as usize;
    let mut frames = Vec::with_capacity(total_frames);

    for i in 0..total_frames {
        let t = i as f64 / rate as f64;
        // Soft steady tone so the waveform is visible everywhere.
        let base_l = 0.14 * (std::f64::consts::TAU * 220.0 * t).sin();
        let base_r = 0.14 * (std::f64::consts::TAU * 220.5 * t).sin();

        // Short kick pulse on each beat starting at first_frame.
        let mut kick = 0.0;
        if i >= first_frame {
            let since_first = (i - first_frame) as f64;
            let in_beat = since_first % beat_gap;
            if in_beat < kick_len as f64 {
                let env = (1.0 - in_beat / kick_len as f64).powi(2);
                let kt = in_beat / rate as f64;
                let freq = 55.0 + 95.0 * (-kt * 35.0).exp();
                kick = 0.68 * env * (std::f64::consts::TAU * freq * kt).sin();
            }
        }

        frames.push([(base_l + kick) as f32, (base_r + kick) as f32]);
    }

    (Track::from_frames(rate, &frames), beats)
}

/// Command-line arguments for the test window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StartupArgs {
    pub initial_track: Option<PathBuf>,
    pub smoke_dir: Option<PathBuf>,
    pub clock_check: bool,
}

/// Parses command-line arguments after the program name.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<StartupArgs, String> {
    let mut out = StartupArgs::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        // Ignore macOS Finder process serial number argument.
        if arg.starts_with("-psn_") {
            continue;
        }
        if arg == "--smoke" {
            let folder = iter.next().ok_or_else(|| "missing folder after --smoke".to_string())?;
            out.smoke_dir = Some(PathBuf::from(folder));
        } else if let Some(folder) = arg.strip_prefix("--smoke=") {
            if folder.is_empty() {
                return Err("missing folder after --smoke=".into());
            }
            out.smoke_dir = Some(PathBuf::from(folder));
        } else if arg == "--clock-check" {
            out.clock_check = true;
        } else if arg.starts_with('-') {
            return Err(format!("unknown option '{arg}'"));
        } else if out.initial_track.is_none() {
            out.initial_track = Some(PathBuf::from(arg));
        } else {
            return Err(format!("unexpected extra argument '{arg}'"));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_time_handles_normal_and_edge_cases() {
        assert_eq!(format_time(0.0), "00:00.000");
        assert_eq!(format_time(-1.5), "00:00.000");
        assert_eq!(format_time(f64::NAN), "00:00.000");
        assert_eq!(format_time(5.1234), "00:05.123");
        assert_eq!(format_time(65.9996), "01:06.000");
        assert_eq!(format_time(3661.005), "61:01.005");
    }

    #[test]
    fn choose_buffer_size_picks_128_or_nearest_above() {
        assert_eq!(choose_buffer_size(64, 512), 128);
        assert_eq!(choose_buffer_size(128, 1024), 128);
        assert_eq!(choose_buffer_size(256, 1024), 256);
        assert_eq!(choose_buffer_size(16, 64), 64);
        assert_eq!(choose_buffer_size(512, 64), 128);
    }

    #[test]
    fn mix_to_output_handles_mono_stereo_and_multichannel() {
        let frames = [[0.2_f32, 0.6], [-0.4, 0.4]];

        let mut mono = [9.0_f32; 2];
        mix_to_output(&frames, &mut mono, 1);
        assert_eq!(mono, [0.4, 0.0]);

        let mut stereo = [9.0_f32; 4];
        mix_to_output(&frames, &mut stereo, 2);
        assert_eq!(stereo, [0.2, 0.6, -0.4, 0.4]);

        let mut quad = [9.0_f32; 8];
        mix_to_output(&frames, &mut quad, 4);
        assert_eq!(quad, [0.2, 0.6, 0.0, 0.0, -0.4, 0.4, 0.0, 0.0]);
    }

    #[test]
    fn frames_to_nanos_and_speaker_time() {
        assert_eq!(frames_to_nanos(48_000, 48_000), 1_000_000_000);
        assert_eq!(frames_to_nanos(128, 48_000), 2_666_667);
        assert_eq!(frames_to_nanos(128, 0), 0);
        assert_eq!(speaker_time(0, 1000), None);
        assert_eq!(speaker_time(10_000_000, 500_000), Some(10_500_000));
    }

    #[test]
    fn clamp_event_timestamp_keeps_up_to_one_second_and_flags_older() {
        let now = 5_000_000_000;
        assert_eq!(clamp_event_timestamp(now - 500_000_000, now), (now - 500_000_000, false));
        assert_eq!(clamp_event_timestamp(now - 1_000_000_000, now), (now - 1_000_000_000, false));
        assert_eq!(clamp_event_timestamp(now - 1_000_000_001, now), (now, true));
        assert_eq!(clamp_event_timestamp(now + 10_000, now), (now, false));
        assert_eq!(clamp_event_timestamp(0, now), (now, false));
    }

    #[test]
    fn median_and_clock_probe_formatting() {
        assert_eq!(median_f64(&mut []), None);
        assert_eq!(median_f64(&mut [3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median_f64(&mut [4.0, 1.0, 3.0, 2.0]), Some(2.5));

        let probe = ClockProbe {
            card_name: "Built-in".into(),
            rate: 48_000,
            device_latency_frames: 24,
            stream_latency_frames: 12,
            safety_offset_frames: 16,
            block_128: Some(BlockProbe::Measured {
                requested: 128,
                actual: 128,
                samples: 16,
                callback_minus_now_ms: 2.67,
                playback_minus_now_ms: 5.34,
            }),
            block_512: Some(BlockProbe::Refused { requested: 512, reason: "unsupported".into() }),
        };
        let inline = format_clock_probe_inline(&probe);
        assert!(inline.contains("clock 128: cb +2.67 ms / pb +5.34 ms"), "{inline}");
        assert!(inline.contains("clock 512: refused (unsupported)"), "{inline}");

        let lines = format_clock_probe_lines(&probe);
        assert!(lines.contains("median(callback - now) = +2.67 ms"), "{lines}");
        assert!(lines.contains("clock block 512: refused (unsupported)"), "{lines}");
    }

    #[test]
    fn physical_key_tracker_releases_cue_even_with_modifiers_or_changed_logical_key() {
        let mut tracker = PhysicalKeyTracker::new();
        // Press C with physical id 8, no modifiers.
        let (consumed, press) = tracker.handle(8u32, Some(Key::C), true, true);
        assert!(consumed);
        assert!(matches!(press, Some(Press::CueDown)));

        // Release physical id 8 while Cmd/Ctrl/Alt is held (allow_press=false, logical key changed to None).
        let (consumed, press) = tracker.handle(8u32, None, false, false);
        assert!(consumed);
        assert!(matches!(press, Some(Press::CueUp)));

        // Pressing C while Cmd is held is ignored, and releasing it is also ignored.
        let (consumed, press) = tracker.handle(8u32, Some(Key::C), true, false);
        assert!(!consumed && press.is_none());
        let (consumed, press) = tracker.handle(8u32, Some(Key::C), false, false);
        assert!(!consumed && press.is_none());

        // Focus loss releases held Cue and clears the physical key.
        let (_, press) = tracker.handle(8u32, Some(Key::C), true, true);
        assert!(matches!(press, Some(Press::CueDown)));
        assert!(matches!(tracker.focus_lost(), Some(Press::CueUp)));
        let (consumed, press) = tracker.handle(8u32, Some(Key::C), false, true);
        assert!(!consumed && press.is_none());
    }

    #[test]
    fn mouse_cue_tracker_handles_quick_tap_in_same_frame() {
        let mut cue = MouseCueTracker::default();
        // Single-frame tap: down at 1000, up at 2000, both before frame draws at 3000.
        let events = cue.update(false, true, Some(1000), Some(2000), 3000);
        assert_eq!(events.len(), 2);
        assert!(matches!(events[0], (Press::CueDown, 1000)));
        assert!(matches!(events[1], (Press::CueUp, 2000)));

        // Hold across frames.
        let events = cue.update(true, false, Some(4000), None, 4500);
        assert_eq!(events.len(), 1);
        assert!(matches!(events[0], (Press::CueDown, 4000)));

        let events = cue.update(false, false, None, Some(5000), 5500);
        assert_eq!(events.len(), 1);
        assert!(matches!(events[0], (Press::CueUp, 5000)));

        // Focus loss releases held mouse Cue.
        let _ = cue.update(true, false, Some(6000), None, 6000);
        assert!(matches!(cue.focus_lost(7000), Some((Press::CueUp, 7000))));
        assert!(cue.focus_lost(7100).is_none());
    }

    #[test]
    fn format_diagnostics_contains_all_required_fields() {
        let line = format_diagnostics(&DiagInfo {
            late_blocks: 2,
            late_presses: 1,
            missing_frames: 64,
            slowest_ratio: 0.123,
            delay_seconds: 0.0084,
            old_key_events: 3,
            card_name: "Built-in Output".into(),
            card_rate: 48_000,
            card_block: 128,
            mac_kind: "Mac15,3 (aarch64)".into(),
            version: "try-1".into(),
            clock_probe: None,
        });
        assert!(line.contains("late blocks: 2"));
        assert!(line.contains("late presses: 1"));
        assert!(line.contains("old keys: 3"));
        assert!(line.contains("sound missing: 64"));
        assert!(line.contains("slowest block: 12.3%"));
        assert!(line.contains("press to sound: 8.4 ms"));
        assert!(line.contains("Built-in Output (48000 Hz, 128 frames)"));
        assert!(line.contains("Mac15,3 (aarch64)"));
        assert!(line.contains("version: try-1"));
        assert!(!line.to_ascii_lowercase().contains("underrun"));
    }

    #[test]
    fn parse_beats_inputs_accepts_comma_and_checks_bounds() {
        let bf = parse_beats_inputs(" 124,5 ", " 0,25 ").unwrap();
        assert_eq!(bf, BeatsFile { bpm: 124.5, first: 0.25 });
        assert!(parse_beats_inputs("0", "0").is_err());
        assert!(parse_beats_inputs("120", "-0.5").is_err());
        assert!(parse_beats_inputs("120", "1e308").is_err());
        assert!(parse_beats_inputs("abc", "0").is_err());
    }

    #[test]
    fn smoke_track_is_ready_and_in_bounds() {
        let (track, beats) = smoke_track(48_000);
        assert_eq!(track.rate(), 48_000);
        assert_eq!(track.len(), Some(48_000 * 12));
        assert_eq!(beats, BeatsFile { bpm: 120.0, first: 0.5 });

        let mut buf = [[0.0_f32; 2]; 256];
        let missing = track.read(24_000, &mut buf);
        assert_eq!(missing, 0);
        let peak = buf.iter().flat_map(|f| f.iter()).map(|s| s.abs()).fold(0.0_f32, f32::max);
        assert!(peak > 0.5 && peak <= 1.0, "unexpected peak {peak}");
    }

    #[test]
    fn parse_args_handles_track_smoke_and_clock_check() {
        assert_eq!(
            parse_args(["/tmp/song.mp3".into()]).unwrap(),
            StartupArgs { initial_track: Some(PathBuf::from("/tmp/song.mp3")), smoke_dir: None, clock_check: false }
        );
        assert_eq!(
            parse_args(["--smoke".into(), "/tmp/out".into()]).unwrap(),
            StartupArgs { initial_track: None, smoke_dir: Some(PathBuf::from("/tmp/out")), clock_check: false }
        );
        assert_eq!(
            parse_args(["--clock-check".into()]).unwrap(),
            StartupArgs { initial_track: None, smoke_dir: None, clock_check: true }
        );
        assert_eq!(
            parse_args(["-psn_0_12345".into(), "--smoke=/tmp/out".into()]).unwrap(),
            StartupArgs { initial_track: None, smoke_dir: Some(PathBuf::from("/tmp/out")), clock_check: false }
        );
        assert!(parse_args(["--smoke".into()]).is_err());
        assert!(parse_args(["--bogus".into()]).is_err());
    }

    #[test]
    fn describe_problems_and_outcomes_in_plain_english() {
        let p = Path::new("/music/track.ogg");
        assert!(describe_open_problem(p, &Problem::Unknown(Some("Ogg".into()))).contains("Ogg"));
        assert!(describe_open_problem(p, &Problem::Empty).contains("no audio"));
        assert!(describe_open_problem(p, &Problem::Unreadable("denied".into())).contains("denied"));

        assert!(describe_decode_outcome(&Outcome { damaged: 0, cut: false }).is_none());
        assert!(describe_decode_outcome(&Outcome { damaged: 12, cut: false }).unwrap().contains("12"));
        assert!(describe_decode_outcome(&Outcome { damaged: 0, cut: true }).unwrap().contains("earlier"));
    }

    #[test]
    fn diag_info_from_report_includes_start_ms() {
        let mut report = Report { late_blocks: 3, late_presses: 1, slowest: 0.25, delay: 0.009, ..Default::default() };
        report.status.missing = 42;
        let info = DiagInfo::from_report(&report, "Card".into(), 48_000, 128, "Mac".into(), "0.0.0".into());
        assert_eq!(info.late_blocks, 3);
        assert_eq!(info.late_presses, 1);
        assert_eq!(info.missing_frames, 42);
        assert!((info.delay_seconds - 0.011).abs() < 1e-9);

        let zero = Report::default();
        let info_zero = DiagInfo::from_report(&zero, "Card".into(), 48_000, 128, "Mac".into(), "0.0.0".into());
        assert_eq!(info_zero.delay_seconds, 0.0);
    }
}
