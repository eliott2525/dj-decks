//! Platform-independent helpers for the test window, tested on Linux and macOS.

use crate::beats_file::{BeatsFile, parse_number};
use deck_core::{Frame, Track};
use deck_decode::{Outcome, Problem};
use deck_live::Report;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Target block size requested from the sound card, in frames.
pub const TARGET_BLOCK_FRAMES: u32 = 128;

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

/// Numbers shown in the bottom diagnostic bar and copied to the clipboard.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagInfo {
    pub late_blocks: u64,
    pub late_presses: u64,
    pub missing_frames: u64,
    pub slowest_ratio: f64,
    pub delay_seconds: f64,
    pub card_name: String,
    pub card_rate: u32,
    pub card_block: u32,
    pub mac_kind: String,
    pub version: String,
}

impl DiagInfo {
    /// Builds a diagnostic summary from a live engine report and device details.
    pub fn from_report(
        report: &Report,
        card_name: String,
        card_rate: u32,
        card_block: u32,
        mac_kind: String,
        version: String,
    ) -> Self {
        Self {
            late_blocks: report.late_blocks,
            late_presses: report.late_presses,
            missing_frames: report.status.missing,
            slowest_ratio: report.slowest,
            delay_seconds: report.delay,
            card_name,
            card_rate,
            card_block,
            mac_kind,
            version,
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
    format!(
        "late blocks: {} | late presses: {} | sound missing: {} | slowest block: {:.1}% | press to sound: {:.1} ms | card: {} ({} Hz, {} frames) | Mac: {} | version: {}",
        info.late_blocks,
        info.late_presses,
        info.missing_frames,
        slowest_pct,
        delay_ms,
        info.card_name,
        info.card_rate,
        info.card_block,
        info.mac_kind,
        info.version,
    )
}

/// Validates the two beat text fields from the window.
pub fn parse_beats_inputs(bpm_text: &str, first_text: &str) -> Result<BeatsFile, String> {
    let bpm = parse_number(bpm_text)
        .ok_or_else(|| "BPM must be a number between 1 and 1000, for example 124.5.".to_string())?;
    if !(1.0..=1000.0).contains(&bpm) {
        return Err("BPM must be between 1 and 1000, for example 124.5.".into());
    }
    let first = parse_number(first_text)
        .ok_or_else(|| "First beat must be a number in seconds (0 or more), for example 0.35.".to_string())?;
    if first < 0.0 {
        return Err("First beat cannot be below 0 seconds.".into());
    }
    Ok(BeatsFile { bpm, first: if first == 0.0 { 0.0 } else { first } })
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
    fn format_diagnostics_contains_all_required_fields() {
        let line = format_diagnostics(&DiagInfo {
            late_blocks: 2,
            late_presses: 1,
            missing_frames: 64,
            slowest_ratio: 0.123,
            delay_seconds: 0.0084,
            card_name: "Built-in Output".into(),
            card_rate: 48_000,
            card_block: 128,
            mac_kind: "Mac15,3 (aarch64)".into(),
            version: "try-1".into(),
        });
        assert!(line.contains("late blocks: 2"));
        assert!(line.contains("late presses: 1"));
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
    fn parse_args_handles_track_and_smoke() {
        assert_eq!(
            parse_args(["/tmp/song.mp3".into()]).unwrap(),
            StartupArgs { initial_track: Some(PathBuf::from("/tmp/song.mp3")), smoke_dir: None }
        );
        assert_eq!(
            parse_args(["--smoke".into(), "/tmp/out".into()]).unwrap(),
            StartupArgs { initial_track: None, smoke_dir: Some(PathBuf::from("/tmp/out")) }
        );
        assert_eq!(
            parse_args(["-psn_0_12345".into(), "--smoke=/tmp/out".into()]).unwrap(),
            StartupArgs { initial_track: None, smoke_dir: Some(PathBuf::from("/tmp/out")) }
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
    fn diag_info_from_report_maps_all_fields() {
        let mut report = Report { late_blocks: 3, late_presses: 1, slowest: 0.25, delay: 0.009, ..Default::default() };
        report.status.missing = 42;
        let info = DiagInfo::from_report(&report, "Card".into(), 48_000, 128, "Mac".into(), "0.0.0".into());
        assert_eq!(info.late_blocks, 3);
        assert_eq!(info.late_presses, 1);
        assert_eq!(info.missing_frames, 42);
    }
}
