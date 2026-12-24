//! Platform-independent helpers for the test window, tested on Linux and macOS.

use crate::beats_file::{BeatsFile, MAX_FIRST_SECONDS, parse_number};
use crate::buttons::{Buttons, Key, TEMPO_STEP_BIG, TEMPO_STEP_SMALL, WheelMode};
use deck_core::{Beats, Frame, Loaded, Loop, MAX_FRAMES, Press, START_MS, State, Status, TEMPO_MAX, Track};
use deck_decode::{Outcome, Problem};
use deck_live::{LateEvent, LateKind, Nanos, Report, Weight};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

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

/// Builds steady beats for `track`. Uses `track.len()` once decoding is complete, or `MAX_FRAMES` while decoding so an
/// underestimated header length (such as raw ADTS AAC) never leaves the end of the track without beats.
pub fn steady_beats_for_track(bf: BeatsFile, track: &Track) -> Arc<Beats> {
    let frames = track.len().unwrap_or(MAX_FRAMES);
    Arc::new(Beats::steady(bf.bpm, bf.first, track.rate(), frames))
}

/// Notices that the Mac has slept. One of its clocks stands still during sleep and the other goes on, so the distance
/// between them only grows by sleeping.
#[derive(Debug, Default)]
pub struct SleepWatch {
    /// The longest distance so far, in nanoseconds. `None` before the first look.
    apart: Option<u64>,
}

impl SleepWatch {
    /// Shorter than any sleep, longer than the time between reading the two clocks.
    const SLEPT: u64 = 100_000_000;

    /// True once after each sleep. Read `goes_on` before `stands_still`: a pause between the two makes the distance
    /// shorter, and that is never taken for a sleep.
    pub fn slept(&mut self, goes_on: Nanos, stands_still: Nanos) -> bool {
        let apart = goes_on.saturating_sub(stands_still);
        let before = *self.apart.get_or_insert(apart);
        self.apart = Some(before.max(apart));
        apart > before.saturating_add(Self::SLEPT)
    }
}

/// Preserves cumulative diagnostic counts when the window has to rebind to a fresh `Remote`/`Player` pair.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct CounterOffsets {
    pub slowest: f64,
    pub late_blocks: u64,
    pub late_presses: u64,
    pub late_hands: u64,
    pub missing_frames: u64,
}

impl CounterOffsets {
    /// Adds the last counts from a retiring engine before replacing it.
    pub fn carry_over(&mut self, report: &Report) {
        self.slowest = self.slowest.max(report.slowest);
        self.late_blocks = self.late_blocks.saturating_add(report.late_blocks);
        self.late_presses = self.late_presses.saturating_add(report.late_presses);
        self.late_hands = self.late_hands.saturating_add(report.late_hands);
        self.missing_frames = self.missing_frames.saturating_add(report.status.missing);
    }

    /// Returns a copy of `report` with prior counts added in.
    pub fn apply(&self, mut report: Report) -> Report {
        report.slowest = report.slowest.max(self.slowest);
        report.late_blocks = report.late_blocks.saturating_add(self.late_blocks);
        report.late_presses = report.late_presses.saturating_add(self.late_presses);
        report.late_hands = report.late_hands.saturating_add(self.late_hands);
        report.status.missing = report.status.missing.saturating_add(self.missing_frames);
        report
    }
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
    pub mac_overloads: u64,
    pub late_presses: u64,
    pub late_hands: u64,
    pub missing_frames: u64,
    pub slowest_ratio: f64,
    pub delay_seconds: f64,
    pub old_key_events: u64,
    /// The smallest step of the pointer in a drag, in points. `None` before the first one.
    pub drag_step: Option<f64>,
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
            mac_overloads: 0,
            late_presses: report.late_presses,
            late_hands: report.late_hands,
            missing_frames: report.status.missing,
            slowest_ratio: report.slowest,
            delay_seconds,
            old_key_events: 0,
            drag_step: None,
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
        Problem::Unknown(Some(kind)) => format!("Cannot play {name}: this kind of file is not supported ({kind})."),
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

/// Shows if the trackpad gives fractions of a point, for example "drag step 0.25 pt".
pub fn format_drag_step(step: Option<f64>) -> String {
    match step {
        Some(points) => {
            let number = format!("{points:.3}");
            format!("drag step {} pt", number.trim_end_matches('0').trim_end_matches('.'))
        }
        None => "drag step: no drag yet".into(),
    }
}

/// Single-line plain English summary that the owner can copy and paste back to us.
pub fn format_diagnostics(info: &DiagInfo) -> String {
    let slowest_pct = if info.slowest_ratio.is_finite() { info.slowest_ratio * 100.0 } else { 0.0 };
    let delay_ms = if info.delay_seconds.is_finite() { info.delay_seconds * 1000.0 } else { 0.0 };
    let mut line = format!(
        "late blocks: {} | Mac overloads: {} | late presses: {} | late hands: {} | {} | old keys: {} | sound missing: {} | slowest block: {:.1}% | press to sound: {:.1} ms | card: {} ({} Hz, {} frames) | Mac: {} | version: {}",
        info.late_blocks,
        info.mac_overloads,
        info.late_presses,
        info.late_hands,
        format_drag_step(info.drag_step),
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
        .ok_or_else(|| "Type the BPM (beats per minute) as a number from 1 to 1000, for example 124.5.".to_string())?;
    if !(1.0..=1000.0).contains(&bpm) {
        return Err("The BPM must be from 1 to 1000, for example 124.5.".into());
    }
    let first = parse_number(first_text)
        .ok_or_else(|| "Type the time of one beat in seconds next to \"First beat\", for example 0.35.".to_string())?;
    if first < 0.0 {
        return Err("The first beat can't be before the start of the track. Type 0 or more seconds.".into());
    }
    if first > MAX_FIRST_SECONDS {
        return Err("The first beat is too late. Type its time in seconds, at most 86400.".into());
    }
    Ok(BeatsFile::new(bpm, if first == 0.0 { 0.0 } else { first }))
}

/// Axis-aligned rectangle in logical window points, used for immediate mouse hit-testing in winit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect2 {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl Rect2 {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.min_x && x <= self.max_x && y >= self.min_y && y <= self.max_y
    }

    pub fn contains_f64(&self, x: f64, y: f64) -> bool {
        x >= f64::from(self.min_x)
            && x <= f64::from(self.max_x)
            && y >= f64::from(self.min_y)
            && y <= f64::from(self.max_y)
    }

    pub fn width_f64(&self) -> f64 {
        f64::from((self.max_x - self.min_x).max(1.0))
    }

    pub fn center(&self) -> (f32, f32) {
        (0.5 * (self.min_x + self.max_x), 0.5 * (self.min_y + self.max_y))
    }
}

/// Which kind of OS pointer event caused a cursor-move callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerMoveKind {
    /// A real pointer move or left-button drag (`MouseMoved` or `LeftMouseDragged`).
    DragOrMove,
    /// A left-button release (`LeftMouseUp`) that `winit` precedes with a synthetic `CursorMoved`.
    LeftRelease,
    /// Any other event (scroll, right click, gesture, etc.) that `winit` precedes with `CursorMoved`.
    Other,
}

/// Platform-independent pointer and focus events for [`WheelDrag::handle_event`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WheelPointerEvent {
    /// Left mouse button went down on the large waveform at `x` with waveform width `width` and `mode`.
    Down { x: f64, width: f64, mode: WheelMode, when: Nanos },
    /// Cursor moved to `x`, tagged with the OS event kind and that event's timestamp.
    Moved { x: f64, kind: PointerMoveKind, when: Nanos },
    /// Left mouse button went up (carrying the release's final `x`, if known) at its own event timestamp `when`.
    Up { x: Option<f64>, when: Nanos },
    /// Pointer left the window bounds while the button remained down.
    LeftWindow,
    /// Window lost focus at `when`.
    FocusLost { when: Nanos },
    /// Window is closing at `when`.
    WindowClosed { when: Nanos },
}

/// One hand-on-wheel report emitted by [`WheelDrag`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandSample {
    pub touch: u64,
    pub gone: f64,
    pub on: bool,
    /// Only in a release after the button came up: how fast the hand was. After any other release, nothing turns.
    pub push: Option<DragPush>,
}

/// The end of a drag, for the disc that goes on turning (rule 70a).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragPush {
    /// The speed over the last [`PUSH_NS`] of the drag, in normal speeds. Below 0 is backwards.
    pub speed: f64,
    /// When the hand was last reported.
    pub last_report: Nanos,
}

/// The speed of a push is measured over this time.
pub const PUSH_NS: Nanos = 40_000_000;

/// A hand that moves is reported at least this often. Between two reports that are further apart, the hand was still
/// until this long before the second one. The deck draws its path by the same rule (rule 56).
const REPORT_GAP_NS: Nanos = 17_000_000;

/// Without a report for this long before the button came up, the hand was still, so it pushed nothing. This is more than
/// [`REPORT_GAP_NS`], because the button comes up at any moment after the last report, and the system can be a little late.
const STILL_NS: Nanos = 25_000_000;

/// More reports than a trackpad or a fast mouse makes in [`PUSH_NS`].
const TRAIL_LEN: usize = 256;

#[derive(Debug, Clone, Copy)]
struct ActiveDrag {
    touch: u64,
    anchor_x: f64,
    secs_per_point: f64,
    last_gone: f64,
    last_x: f64,
}

/// Turns a left-mouse drag on the large waveform into hand reports (totals in seconds of music).
///
/// Dragging left (`dx < 0`) moves the track forward (`gone > 0`) so the waveform moves under the finger.
/// Preserves fractional points (`f64`). Stays active if the pointer leaves the window while the button is still down,
/// and releases cleanly once on mouse up, focus loss, or window close.
#[derive(Debug, Default)]
pub struct WheelDrag {
    next_touch: u64,
    active: Option<ActiveDrag>,
    /// The last reports of this touch: when, and the total way.
    trail: VecDeque<(Nanos, f64)>,
    smallest_step: Option<f64>,
}

impl WheelDrag {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// The number of a new touch. Two fingers on a paused deck are a hand too and take theirs here, because a touch counts
    /// only with a higher number than the one before it (rule 60).
    pub fn next_touch(&mut self) -> u64 {
        self.next_touch = self.next_touch.saturating_add(1);
        self.next_touch
    }

    /// Starts a new touch at horizontal coordinate `x`, locking `mode` and `waveform_width` for this touch so
    /// switching mode or resizing mid-drag cannot jump `gone`.
    pub fn start(&mut self, x: f64, waveform_width: f64, mode: WheelMode) -> HandSample {
        let touch = self.next_touch();
        let anchor_x = if x.is_finite() { x } else { 0.0 };
        let secs_per_point = mode.seconds_per_point(waveform_width);
        self.active = Some(ActiveDrag { touch, anchor_x, secs_per_point, last_gone: 0.0, last_x: anchor_x });
        self.trail.clear();
        HandSample { touch, gone: 0.0, on: true, push: None }
    }

    /// Updates the running total for the active touch from horizontal coordinate `x` (preserving fractional points).
    pub fn move_to(&mut self, x: f64) -> Option<HandSample> {
        let drag = self.active.as_mut()?;
        if !x.is_finite() {
            return None;
        }
        let dx = x - drag.anchor_x;
        let gone = -dx * drag.secs_per_point;
        drag.last_gone = gone;
        let step = (x - drag.last_x).abs();
        drag.last_x = x;
        // Less than this is only a rounding error of the screen's scale.
        if step > 0.001 {
            self.smallest_step = Some(self.smallest_step.map_or(step, |least| least.min(step)));
        }
        Some(HandSample { touch: drag.touch, gone, on: true, push: None })
    }

    /// Releases the active touch once, carrying its final total. Further calls return `None`.
    pub fn release(&mut self) -> Option<HandSample> {
        self.active.take().map(|drag| HandSample { touch: drag.touch, gone: drag.last_gone, on: false, push: None })
    }

    /// The smallest step of the pointer in all drags so far, in points.
    pub fn smallest_step(&self) -> Option<f64> {
        self.smallest_step
    }

    fn remember(&mut self, when: Nanos, gone: f64) {
        // In the order of time, also if the system mixes up two events.
        let when = self.trail.back().map_or(when, |&(last, _)| when.max(last));
        if self.trail.len() == TRAIL_LEN {
            self.trail.pop_front();
        }
        self.trail.push_back((when, gone));
    }

    /// The speed of the hand when the button came up at `when`.
    ///
    /// The time without a report before `when` doesn't count as standing still: that would make the same push weaker or
    /// harder by chance. But a finger that was slowing down has gone on with it, so it counts with what it has left. It
    /// never counts as faster than in the last 20 ms, and not at all if it would have turned round by then.
    fn push_at(&self, when: Nanos) -> Option<DragPush> {
        let &(last_report, gone) = self.trail.back()?;
        let rest = when.saturating_sub(last_report);
        let half = PUSH_NS / 2;
        let middle = self.gone_at(last_report.saturating_sub(half));
        let first = self.gone_at(last_report.saturating_sub(PUSH_NS));
        // The two halves of that time.
        let last = (gone - middle) / (half as f64 / 1e9);
        let before = (middle - first) / (half as f64 / 1e9);
        // `last` is the speed in the middle of its half. From there, the finger goes on slowing down until it leaves.
        let left = last + (last - before) * (0.5 + rest as f64 / half as f64);
        let turned = left * last <= 0.0;
        let speed = if rest > STILL_NS || turned { 0.0 } else { left.clamp(-last.abs(), last.abs()) };
        Some(DragPush { speed, last_report })
    }

    /// The total way at the moment `when`. Before the touch it is 0, so a tap that trembles is no push.
    fn gone_at(&self, when: Nanos) -> f64 {
        let after = self.trail.partition_point(|&(at, _)| at <= when);
        let before = after.checked_sub(1).and_then(|i| self.trail.get(i));
        match (before, self.trail.get(after)) {
            (Some(&(start, from)), Some(&(end, to))) => {
                let start = start.max(end.saturating_sub(REPORT_GAP_NS));
                let part = when.saturating_sub(start) as f64 / end.saturating_sub(start).max(1) as f64;
                from + (to - from) * part
            }
            (Some(&(_, gone)), None) => gone,
            (None, _) => 0.0,
        }
    }

    /// Platform-independent pointer and focus decision for the wheel drag:
    /// - Only real `DragOrMove` cursor events emit a movement report (with that event's timestamp).
    /// - Synthetic `CursorMoved` events from `LeftMouseUp`, scrolls, right clicks, or gestures never emit a movement.
    /// - `Up` updates the final position, says how fast the hand was, and releases with the release event's own timestamp.
    /// - `LeftWindow` keeps an active drag going until `Up`, `FocusLost`, or `WindowClosed`.
    pub fn handle_event(&mut self, event: WheelPointerEvent) -> Option<(HandSample, Nanos)> {
        match event {
            WheelPointerEvent::Down { x, width, mode, when } => {
                let sample = self.start(x, width, mode);
                self.remember(when, sample.gone);
                Some((sample, when))
            }
            WheelPointerEvent::Moved { x, kind: PointerMoveKind::DragOrMove, when } => {
                let sample = self.move_to(x)?;
                self.remember(when, sample.gone);
                Some((sample, when))
            }
            WheelPointerEvent::Moved { kind: PointerMoveKind::LeftRelease | PointerMoveKind::Other, .. } => None,
            WheelPointerEvent::Up { x, when } => {
                let before = self.active?.last_gone;
                if let Some(x) = x
                    && let Some(sample) = self.move_to(x)
                    && sample.gone != before
                {
                    self.remember(when, sample.gone);
                }
                let push = self.push_at(when);
                self.release().map(|sample| (HandSample { push, ..sample }, when))
            }
            WheelPointerEvent::LeftWindow => None,
            WheelPointerEvent::FocusLost { when } | WheelPointerEvent::WindowClosed { when } => {
                self.release().map(|sample| (sample, when))
            }
        }
    }
}

/// Computes how many beats a loop spans against `beats` (supporting steady grids and live-drum lists).
/// Returns `None` when there are fewer than two beats.
pub fn loop_length_beats(on: Loop, beats: &Beats) -> Option<f64> {
    let places = beats.places();
    if places.len() < 2 || !on.length.is_finite() || on.length <= 0.0 {
        return None;
    }
    let idx_at = |pos: f64| -> f64 {
        let n = places.len();
        if pos <= places[0] {
            let gap = places[1] - places[0];
            if gap > 0.0 { (pos - places[0]) / gap } else { 0.0 }
        } else if pos >= places[n - 1] {
            let gap = places[n - 1] - places[n - 2];
            if gap > 0.0 { (n - 1) as f64 + (pos - places[n - 1]) / gap } else { (n - 1) as f64 }
        } else {
            let hi = places.partition_point(|&b| b < pos).clamp(1, n - 1);
            let lo = hi - 1;
            let gap = places[hi] - places[lo];
            if gap > 0.0 { lo as f64 + (pos - places[lo]) / gap } else { lo as f64 }
        }
    };
    let span = idx_at(on.end()) - idx_at(on.start as f64);
    (span.is_finite() && span >= 0.0).then_some(span)
}

/// Formats the loop status line shown in the window: length in beats and in milliseconds when a loop is on,
/// marked start when waiting for Loop out, or "Loop: off".
///
/// `loop_beats` is what the deck says. It goes before the beats of the track: after a correction of those, the loop keeps
/// its number (rule 23a).
pub fn format_loop_info(
    mark: Option<u64>,
    looping: Option<Loop>,
    loop_beats: Option<f64>,
    rate: u32,
    beats: &Beats,
) -> String {
    let rate_f = f64::from(rate.max(1));
    if let Some(on) = looping {
        let ms = on.length * 1000.0 / rate_f;
        let beats_part = match loop_beats.or_else(|| loop_length_beats(on, beats)) {
            Some(b) if (b - b.round()).abs() < 0.005 => {
                let whole = b.round() as i64;
                if whole == 1 { "1 beat".to_string() } else { format!("{whole} beats") }
            }
            Some(b) => format!("{b:.2} beats"),
            None => "no beats".to_string(),
        };
        format!("Loop: {beats_part} ({ms:.1} ms)")
    } else if let Some(start) = mark {
        let start_secs = start as f64 / rate_f;
        format!("Loop in: {} (press O for Loop out)", format_time(start_secs))
    } else {
        "Loop: off".to_string()
    }
}

/// Formats a tempo fraction (`0.04` -> `+4.0%`, `0.0` -> `0.0%`) without `-0.0%` or float noise.
pub fn format_tempo_percent(tempo: f64) -> String {
    if !tempo.is_finite() {
        return "0.0%".into();
    }
    format_percent(tempo.clamp(-TEMPO_MAX, TEMPO_MAX))
}

fn format_percent(change: f64) -> String {
    let tenths = (change * 1000.0).round() as i32;
    if tenths == 0 {
        "0.0%".into()
    } else if tenths > 0 {
        format!("+{}.{}%", tenths / 10, tenths % 10)
    } else {
        let abs = tenths.unsigned_abs();
        format!("-{}.{}%", abs / 10, abs % 10)
    }
}

/// A number of beats as DJs write it: `1/8`, `1`, `16`. Other numbers keep up to two decimals.
pub fn format_size(beats: f64) -> String {
    let parts = 1.0 / beats;
    if beats < 1.0 && parts.fract() == 0.0 {
        format!("1/{parts}")
    } else {
        let text = format!("{beats:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// The size of the loop that is on: in beats, or in milliseconds when it has no number of beats. Without a loop, the size
/// that the next automatic loop gets.
pub fn format_loop_size(status: &Status, next: f64, rate: u32) -> String {
    match (status.looping, status.loop_beats) {
        (Some(on), None) => format!("{:.0} ms", on.length * 1000.0 / f64::from(rate.max(1))),
        (Some(_), Some(beats)) => format_size(beats),
        (None, _) => format_size(next),
    }
}

/// Whether slip is on, and whether it is in use: then the track runs on in secret.
pub fn slip_label(status: &Status) -> &'static str {
    match (status.slip, status.ghost) {
        (_, Some(_)) => "Slip: in use",
        (true, None) => "Slip: On",
        (false, None) => "Slip: Off",
    }
}

/// How much a nudge changes the speed now, apart from the tempo. Only while the owner nudges: after a step of the tempo,
/// the speed is on its way for a moment too.
///
/// `bend` is the nudge of the keys, and `edge` tells if two fingers turn the edge. In a pause and under a hand, both move
/// only the place where slip returns to (rules 85 and 88). The deck doesn't say how fast, so then the edge has no number.
pub fn format_nudge(status: &Status, bend: f64, edge: bool) -> String {
    let moves = matches!(status.state, State::Playing | State::Previewing) && !status.hand;
    if (bend == 0.0 && !edge) || !(moves || status.ghost.is_some()) {
        return "Nudge: 0.0%".into();
    }
    if !moves && edge {
        return "Nudge: moves slip".into();
    }
    if !moves {
        return format!("Nudge: {} (slip)", format_percent(bend));
    }
    let change = status.speed - 1.0 - status.tempo;
    format!("Nudge: {}", format_percent(if change.is_finite() { change } else { 0.0 }))
}

/// Whether slip was on in the old deck, after an error of the sound card. `track` is the number of the track that the window
/// waits for. Until the deck reports that one, nobody has heard from it: then `asked` counts, which says that the deck before
/// this one was asked for slip too. A new track of the owner switches slip off.
pub fn slip_was_on(old: &Status, track: u64, asked: bool) -> bool {
    if old.track == track { old.slip } else { asked }
}

/// The presses that give a new deck the settings and the track of the old one, after an error of the sound card. Slip
/// comes last, because a new track switches it off (rule 87). Its ghost is gone.
pub fn presses_for_new_deck(quantize: bool, tempo: f64, slip: bool, track: Option<Loaded>) -> Vec<Press> {
    let mut presses = Vec::new();
    presses.extend(quantize.then_some(Press::Quantize(true)));
    presses.extend((tempo != 0.0).then_some(Press::Tempo(tempo)));
    presses.extend(track.map(Press::Load));
    presses.extend(slip.then_some(Press::Slip(true)));
    presses
}

/// Computes the resulting BPM at `position` given the track rate, tempo, and beat list.
/// Returns `None` when the beat list is missing, too short, frozen (zero/invalid gap), or out of range.
pub fn effective_bpm_at(position: f64, rate: u32, tempo: f64, beats: &Beats) -> Option<f64> {
    if !position.is_finite() || rate == 0 || !tempo.is_finite() {
        return None;
    }
    let places = beats.places();
    if places.len() < 2 {
        return None;
    }
    let hi = places.partition_point(|&b| b <= position);
    let (b0, b1) = if hi == 0 {
        (places[0], places[1])
    } else if hi >= places.len() {
        (places[places.len() - 2], places[places.len() - 1])
    } else {
        (places[hi - 1], places[hi])
    };
    let gap = b1 - b0;
    if !gap.is_finite() || gap < 1.0 {
        return None;
    }
    let speed = 1.0 + tempo.clamp(-TEMPO_MAX, TEMPO_MAX);
    let bpm = (60.0 * f64::from(rate) / gap) * speed;
    (bpm.is_finite() && (0.5..=2000.0).contains(&bpm)).then_some(bpm)
}

/// Formats the tempo, resulting BPM at the playhead, and key-lock state for the window.
pub fn format_tempo_info(tempo: f64, key_lock: bool, bpm: Option<f64>) -> String {
    let pct = format_tempo_percent(tempo);
    let bpm_str = match bpm {
        Some(v) => format!("{v:.1}"),
        None => "--".into(),
    };
    let kl = if key_lock { "On" } else { "Off" };
    format!("Tempo: {pct} | BPM: {bpm_str} | Key lock: {kl}")
}

/// Minimum pixel distance between loop start and end lines for `IN` and `OUT` labels to sit inside the loop.
const LOOP_LABELS_MIN_GAP_PX: f32 = 48.0;

/// Returns true when a loop is too narrow on screen for `IN` and `OUT` to sit inside, so `IN` must go left of its
/// line and `OUT` right of its line.
pub fn loop_labels_outside(x_start: f32, x_end: f32) -> bool {
    (x_end - x_start) < LOOP_LABELS_MIN_GAP_PX
}

/// Capacity (in callback slots) reserved before `--probe-silence` starts so long runs do not drop late blocks.
pub fn silence_probe_capacity(secs: f64, rate: u32, block_frames: Option<u32>) -> usize {
    let secs = if secs.is_finite() && secs > 0.0 { secs } else { 1.0 };
    let rate = f64::from(rate.max(1));
    let block = f64::from(block_frames.unwrap_or(64).clamp(16, 128));
    let expected = (secs * rate / block * 2.0).ceil();
    let slots = if expected.is_finite() && expected >= 0.0 { expected as usize } else { 4096 };
    slots.saturating_add(4096).clamp(4096, 16_777_216)
}

/// On-screen transport buttons that act immediately on mouse press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseTarget {
    Play,
    Cue,
    Quantize,
    LoopIn,
    LoopOut,
    KeyLock,
    TempoDownBig,
    TempoDown,
    TempoReset,
    TempoUp,
    TempoUpBig,
    WheelMode,
    /// A button that does the same as this key.
    Key(Key),
    DiscWeight,
}

/// How many buttons of [`MouseTarget::Key`] the window has.
pub const KEY_BUTTONS: usize = 10;

/// Screen bounds of the transport buttons and large waveform from the last draw pass.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ButtonRects {
    pub play: Option<Rect2>,
    pub cue: Option<Rect2>,
    pub quantize: Option<Rect2>,
    pub loop_in: Option<Rect2>,
    pub loop_out: Option<Rect2>,
    pub key_lock: Option<Rect2>,
    pub tempo_down_big: Option<Rect2>,
    pub tempo_down: Option<Rect2>,
    pub tempo_reset: Option<Rect2>,
    pub tempo_up: Option<Rect2>,
    pub tempo_up_big: Option<Rect2>,
    pub wheel_mode: Option<Rect2>,
    pub disc_weight: Option<Rect2>,
    pub detail_waveform: Option<Rect2>,
    pub keys: [Option<(Key, Rect2)>; KEY_BUTTONS],
}

impl ButtonRects {
    /// Adds a button that does the same as `key`.
    pub fn add(&mut self, key: Key, rect: Rect2) {
        if let Some(free) = self.keys.iter_mut().find(|slot| slot.is_none()) {
            *free = Some((key, rect));
        }
    }

    /// Where the button of this key is.
    pub fn of_key(&self, key: Key) -> Option<Rect2> {
        self.keys.iter().flatten().find(|(of, _)| *of == key).map(|(_, rect)| *rect)
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<MouseTarget> {
        if self.play.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::Play)
        } else if self.cue.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::Cue)
        } else if self.quantize.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::Quantize)
        } else if self.loop_in.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::LoopIn)
        } else if self.loop_out.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::LoopOut)
        } else if self.key_lock.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::KeyLock)
        } else if self.tempo_down_big.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::TempoDownBig)
        } else if self.tempo_down.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::TempoDown)
        } else if self.tempo_reset.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::TempoReset)
        } else if self.tempo_up.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::TempoUp)
        } else if self.tempo_up_big.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::TempoUpBig)
        } else if self.wheel_mode.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::WheelMode)
        } else if self.disc_weight.is_some_and(|r| r.contains(x, y)) {
            Some(MouseTarget::DiscWeight)
        } else {
            self.keys.iter().flatten().find(|(_, r)| r.contains(x, y)).map(|(key, _)| MouseTarget::Key(*key))
        }
    }
}

/// Unified keyboard and mouse input state for the window.
///
/// - Keyboard repeats (`is_repeat = true`) never trigger a new press, even when focus returns while a key is held.
/// - Key releases are matched by physical key regardless of modifiers or layout changes.
/// - Mouse Play, Cue, and Quantize act immediately on mouse down with the event's own timestamp.
/// - Cue release (`Press::CueUp`) is emitted only when both the C key and the mouse Cue button are up.
/// - `let_go` lets go of Cue and of the nudge. The mouse button's own release that comes later does nothing. If it never comes, the
///   next mouse down still counts: the system only sends one for a new press.
#[derive(Debug)]
pub struct DeckInput<P> {
    keys: PhysicalKeyTracker<P>,
    key_cue_down: bool,
    mouse_cue_down: bool,
}

impl<P: Copy + Eq> Default for DeckInput<P> {
    fn default() -> Self {
        Self::new()
    }
}

impl<P: Copy + Eq> DeckInput<P> {
    pub fn new() -> Self {
        Self { keys: PhysicalKeyTracker::new(), key_cue_down: false, mouse_cue_down: false }
    }

    pub fn quantize(&self) -> bool {
        self.keys.quantize()
    }

    pub fn key_lock(&self) -> bool {
        self.keys.key_lock()
    }

    pub fn tempo(&self) -> f64 {
        self.keys.tempo()
    }

    pub fn tempo_tenths(&self) -> i32 {
        self.keys.tempo_tenths()
    }

    pub fn wheel_mode(&self) -> WheelMode {
        self.keys.wheel_mode()
    }

    /// See [`Buttons::disc_weight`].
    pub fn disc_weight(&self) -> Weight {
        self.keys.disc_weight()
    }

    /// See [`Buttons::loop_blend`].
    pub fn loop_blend(&self) -> u32 {
        self.keys.loop_blend()
    }

    /// The sizes, the nudge and all else that a button changes.
    pub fn buttons(&self) -> &Buttons {
        &self.keys.buttons
    }

    pub fn buttons_mut(&mut self) -> &mut Buttons {
        &mut self.keys.buttons
    }

    /// Processes a physical keyboard event immediately. Returns `(consumed, Option<Press>)`.
    pub fn handle_key(
        &mut self,
        physical: P,
        mapped: Option<Key>,
        is_down: bool,
        is_repeat: bool,
        allow_press: bool,
    ) -> (bool, Option<Press>) {
        self.handle_key_with_report(physical, mapped, is_down, is_repeat, allow_press, &Report::default())
    }

    /// Processes a physical keyboard event using `report` to resolve O into Loop out or Exit.
    pub fn handle_key_with_report(
        &mut self,
        physical: P,
        mapped: Option<Key>,
        is_down: bool,
        is_repeat: bool,
        allow_press: bool,
        report: &Report,
    ) -> (bool, Option<Press>) {
        let (consumed, raw) = self.keys.handle_with_report(physical, mapped, is_down, is_repeat, allow_press, report);
        (consumed, raw.and_then(|press| self.join_key_cue(press)))
    }

    /// Processes a logical key event (used by `--smoke` through the same state machine).
    pub fn handle_logical_key(&mut self, key: Key, is_down: bool) -> Option<Press> {
        self.handle_logical_key_with_report(key, is_down, &Report::default())
    }

    /// Processes a logical key event using `report` to resolve O into Loop out or Exit.
    pub fn handle_logical_key_with_report(&mut self, key: Key, is_down: bool, report: &Report) -> Option<Press> {
        let raw = self.keys.handle_logical_with_report(key, is_down, report);
        raw.and_then(|press| self.join_key_cue(press))
    }

    /// Drops the Cue presses of the keyboard that change nothing because the mouse holds Cue too.
    fn join_key_cue(&mut self, press: Press) -> Option<Press> {
        match press {
            Press::CueDown => self.key_cue_down = true,
            Press::CueUp => self.key_cue_down = false,
            other => return Some(other),
        }
        (!self.mouse_cue_down).then_some(press)
    }

    /// Processes an immediate left-mouse down or up event from winit.
    /// Returns the press to send right now, if any.
    pub fn handle_left_mouse(&mut self, is_down: bool, target: Option<MouseTarget>) -> Option<Press> {
        self.handle_left_mouse_with_report(is_down, target, &Report::default())
    }

    /// Processes an immediate left-mouse down or up event, using `report` for the Loop out / Exit button.
    pub fn handle_left_mouse_with_report(
        &mut self,
        is_down: bool,
        target: Option<MouseTarget>,
        report: &Report,
    ) -> Option<Press> {
        if is_down {
            match target {
                Some(MouseTarget::Play) => Some(Press::Play),
                Some(MouseTarget::Quantize) => Some(self.keys.toggle_quantize()),
                Some(MouseTarget::Cue) => {
                    let was_held = self.key_cue_down || self.mouse_cue_down;
                    self.mouse_cue_down = true;
                    if was_held { None } else { Some(Press::CueDown) }
                }
                Some(MouseTarget::LoopIn) => Some(Press::LoopIn),
                Some(MouseTarget::LoopOut) => Some(self.keys.loop_out_or_exit(report)),
                Some(MouseTarget::KeyLock) => Some(self.keys.toggle_key_lock()),
                Some(MouseTarget::TempoDownBig) => Some(self.keys.step_tempo(-TEMPO_STEP_BIG)),
                Some(MouseTarget::TempoDown) => Some(self.keys.step_tempo(-TEMPO_STEP_SMALL)),
                Some(MouseTarget::TempoReset) => Some(self.keys.reset_tempo()),
                Some(MouseTarget::TempoUp) => Some(self.keys.step_tempo(TEMPO_STEP_SMALL)),
                Some(MouseTarget::TempoUpBig) => Some(self.keys.step_tempo(TEMPO_STEP_BIG)),
                Some(MouseTarget::WheelMode) => {
                    let _ = self.keys.toggle_wheel_mode();
                    None
                }
                Some(MouseTarget::Key(key @ (Key::N | Key::M))) => self.buttons_mut().set_mouse_nudge(Some(key)),
                Some(MouseTarget::Key(key)) => self.buttons_mut().act(key, report),
                Some(MouseTarget::DiscWeight) => {
                    self.keys.change_disc_weight();
                    None
                }
                None => None,
            }
        } else {
            let was_held = std::mem::take(&mut self.mouse_cue_down);
            // One button of the mouse holds one button on the screen: Cue or a nudge.
            let nudge = self.buttons_mut().set_mouse_nudge(None);
            (was_held && !self.key_cue_down).then_some(Press::CueUp).or(nudge)
        }
    }

    /// The window lost the keyboard or closes: what has to be sent so that nothing stays held. The end of the nudge is
    /// always part of it.
    pub fn let_go(&mut self) -> Vec<Press> {
        let cue = self.focus_lost();
        cue.into_iter().chain([self.buttons_mut().stop_bend()]).collect()
    }

    /// The owner types in a text field: the keys don't belong to the deck any more, but the mouse does.
    pub fn let_go_keys(&mut self) -> Vec<Press> {
        let cue = self.keyboard_focus_lost();
        cue.into_iter().chain(self.buttons_mut().bend_change()).collect()
    }

    /// Releases any held keyboard or mouse Cue on focus loss.
    pub fn focus_lost(&mut self) -> Option<Press> {
        let was_held = self.key_cue_down || self.mouse_cue_down;
        let _ = self.keys.focus_lost();
        self.key_cue_down = false;
        self.mouse_cue_down = false;
        was_held.then_some(Press::CueUp)
    }

    /// Releases only keyboard keys when the owner clicks into a text field.
    pub fn keyboard_focus_lost(&mut self) -> Option<Press> {
        let _ = self.keys.focus_lost();
        let was_held = std::mem::take(&mut self.key_cue_down);
        (was_held && !self.mouse_cue_down).then_some(Press::CueUp)
    }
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

    pub fn quantize(&self) -> bool {
        self.buttons.quantize()
    }

    pub fn key_lock(&self) -> bool {
        self.buttons.key_lock()
    }

    pub fn tempo(&self) -> f64 {
        self.buttons.tempo()
    }

    pub fn tempo_tenths(&self) -> i32 {
        self.buttons.tempo_tenths()
    }

    pub fn toggle_key_lock(&mut self) -> Press {
        self.buttons.toggle_key_lock()
    }

    pub fn step_tempo(&mut self, delta_tenths: i32) -> Press {
        self.buttons.step_tempo(delta_tenths)
    }

    pub fn reset_tempo(&mut self) -> Press {
        self.buttons.reset_tempo()
    }

    pub fn wheel_mode(&self) -> WheelMode {
        self.buttons.wheel_mode()
    }

    pub fn toggle_wheel_mode(&mut self) -> WheelMode {
        self.buttons.toggle_wheel_mode()
    }

    pub fn disc_weight(&self) -> Weight {
        self.buttons.disc_weight()
    }

    pub fn change_disc_weight(&mut self) {
        self.buttons.change_disc_weight();
    }

    pub fn loop_blend(&self) -> u32 {
        self.buttons.loop_blend()
    }

    /// Processes a physical key event without OS repeat metadata (equivalent to `is_repeat = false`).
    pub fn handle(
        &mut self,
        physical: P,
        mapped_key: Option<Key>,
        is_down: bool,
        allow_press: bool,
    ) -> (bool, Option<Press>) {
        self.handle_with_repeat(physical, mapped_key, is_down, false, allow_press)
    }

    /// Processes a physical key event.
    /// - A repeat (`is_repeat = true`) is never a press, even if the key was held before focus returned.
    /// - A key-down is accepted only when `allow_press` is true and `mapped_key` is `Some`.
    /// - A key-up for a previously accepted physical key is always consumed and released, even when `allow_press` is
    ///   false or `mapped_key` changed (e.g. Ctrl/Cmd/Alt pressed while holding Cue).
    pub fn handle_with_repeat(
        &mut self,
        physical: P,
        mapped_key: Option<Key>,
        is_down: bool,
        is_repeat: bool,
        allow_press: bool,
    ) -> (bool, Option<Press>) {
        self.handle_with_report(physical, mapped_key, is_down, is_repeat, allow_press, &Report::default())
    }

    /// Same as [`Self::handle_with_repeat`], passing `report` so [`Key::O`] resolves to Loop out or Exit.
    pub fn handle_with_report(
        &mut self,
        physical: P,
        mapped_key: Option<Key>,
        is_down: bool,
        is_repeat: bool,
        allow_press: bool,
        report: &Report,
    ) -> (bool, Option<Press>) {
        if is_down {
            if is_repeat {
                // A key repeats only when it went down inside this window. It stays the key that it was then, also when
                // Shift goes down or comes up meanwhile.
                let held = self.held.iter().find(|(p, _)| *p == physical).map(|(_, key)| *key);
                if allow_press
                    && let Some(key) = held
                    && key.repeats()
                {
                    return (true, self.buttons.down_for(key, report));
                }
                return (held.is_some() || (allow_press && mapped_key.is_some()), None);
            }
            if !allow_press {
                return (false, None);
            }
            let Some(key) = mapped_key else {
                return (false, None);
            };
            if !self.held.iter().any(|(p, _)| *p == physical) {
                self.held.push((physical, key));
            }
            return (true, self.buttons.down_for(key, report));
        }

        if let Some(pos) = self.held.iter().position(|(p, _)| *p == physical) {
            let (_, key) = self.held.swap_remove(pos);
            return (true, self.buttons.up(key));
        }

        (false, None)
    }

    /// Direct logical key injection (used by `--smoke` through the same `Buttons` path).
    pub fn handle_logical(&mut self, key: Key, is_down: bool) -> Option<Press> {
        self.handle_logical_with_report(key, is_down, &Report::default())
    }

    /// Direct logical key injection using `report` to resolve [`Key::O`].
    pub fn handle_logical_with_report(&mut self, key: Key, is_down: bool, report: &Report) -> Option<Press> {
        if is_down { self.buttons.down_for(key, report) } else { self.buttons.up(key) }
    }

    /// Releases all held keys on focus loss or when entering a text field.
    pub fn focus_lost(&mut self) -> Option<Press> {
        self.held.clear();
        self.buttons.focus_lost()
    }

    pub fn toggle_quantize(&mut self) -> Press {
        self.buttons.toggle_quantize()
    }

    /// Resolves Loop out vs Exit for the on-screen button, sharing the same wait lock as key `O`.
    pub fn loop_out_or_exit(&mut self, report: &Report) -> Press {
        self.buttons.loop_out_or_exit_for(report)
    }
}

/// Calculates a 12-second 120 BPM test track with clear kicks on every beat and a soft stereo tone, for `--smoke`.
pub fn smoke_track(rate: u32) -> (Arc<Track>, BeatsFile) {
    let rate = rate.max(1);
    let beats = BeatsFile { bar: true, ..BeatsFile::new(120.0, 0.5) };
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

/// How far the sound may be from its right place in the smoke test, in seconds.
const SPEED_SLACK: f64 = 0.05;

/// One end of a measurement of the play speed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeedPoint {
    /// The computer's clock.
    pub now: Nanos,
    /// How many frames the sound card has asked for.
    pub frame: u64,
    /// How often the Mac has stopped its sound because it was too busy.
    pub overloads: u64,
    /// The place in the track that is heard, in seconds.
    pub place: f64,
}

impl SpeedPoint {
    /// Did the track move at `speed` from here to `end`? Also gives the numbers as text.
    ///
    /// The computer's clock decides. After an overload it can't, because the Mac asked for no sound for a while and the
    /// track rightly stood still. Then the sound that the card did ask for decides, at `card_rate` frames per second.
    pub fn speed_until(&self, end: &SpeedPoint, card_rate: u32, speed: f64) -> (bool, String) {
        let passed = end.now.saturating_sub(self.now) as f64 / 1e9;
        let asked = end.frame.saturating_sub(self.frame) as f64 / f64::from(card_rate.max(1));
        let overloads = end.overloads.saturating_sub(self.overloads);
        let by = if overloads == 0 { passed } else { asked };
        let moved = end.place - self.place;
        let diff = (moved - by * speed).abs();
        // With less than half of the sound, nothing is measured.
        let ok = diff <= SPEED_SLACK && asked >= passed / 2.0;
        let ms = |seconds: f64| seconds * 1000.0;
        let text = format!(
            "moved {:.1} ms vs expected {:.1} ms, diff {:.1} ms, by the {} ({:.1} ms passed, {:.1} ms of sound asked for, \
             {overloads} overloads)",
            ms(moved),
            ms(by * speed),
            ms(diff),
            if overloads == 0 { "clock" } else { "sound" },
            ms(passed),
            ms(asked),
        );
        (ok, text)
    }
}

/// Maximum overload timestamps kept for the startup timeline.
pub const OVERLOAD_LOG_CAP: usize = 256;

/// Lock-free record of macOS audio overload (`Xrun`) timestamps, safe to write from the audio error callback.
#[derive(Debug)]
pub struct OverloadLog {
    count: AtomicU64,
    times: [AtomicU64; OVERLOAD_LOG_CAP],
}

impl Default for OverloadLog {
    fn default() -> Self {
        Self::new()
    }
}

impl OverloadLog {
    pub fn new() -> Self {
        Self { count: AtomicU64::new(0), times: [const { AtomicU64::new(0) }; OVERLOAD_LOG_CAP] }
    }

    /// Records one overload at `when` without locking or allocating.
    pub fn record(&self, when: Nanos) {
        let idx = self.count.fetch_add(1, Ordering::Relaxed) as usize;
        if let Some(slot) = self.times.get(idx) {
            slot.store(when, Ordering::Release);
        }
    }

    pub fn count(&self) -> u64 {
        self.count.load(Ordering::Relaxed)
    }

    /// Reads the recorded overload timestamps on the main thread.
    pub fn timestamps(&self) -> Vec<Nanos> {
        let n = (self.count.load(Ordering::Acquire) as usize).min(OVERLOAD_LOG_CAP);
        let mut out = Vec::with_capacity(n);
        for slot in &self.times[..n] {
            let t = slot.load(Ordering::Acquire);
            if t > 0 {
                out.push(t);
            }
        }
        out
    }
}

/// Records program milestones and late-block events to compare them against Mac overloads.
#[derive(Debug, Clone)]
pub struct Timeline {
    origin: Nanos,
    marks: Vec<(Nanos, String)>,
    late_events: Vec<LateEvent>,
}

impl Timeline {
    pub fn new(origin: Nanos) -> Self {
        Self { origin, marks: vec![(origin, "program start".into())], late_events: Vec::new() }
    }

    pub fn mark(&mut self, when: Nanos, label: impl Into<String>) {
        self.marks.push((when, label.into()));
    }

    pub fn extend_late(&mut self, events: &[LateEvent]) {
        self.late_events.extend_from_slice(events);
    }

    /// Formats milestones, late blocks, and overloads in chronological order, in ms from `origin`.
    pub fn format(&self, overloads: &[Nanos]) -> String {
        let mut entries: Vec<(Nanos, u8, String)> = Vec::new();
        for (when, label) in &self.marks {
            entries.push((*when, 0, label.clone()));
        }
        for ev in &self.late_events {
            let kind = match ev.kind {
                LateKind::TookTooLong => "took-too-long",
                LateKind::ReadyTooLate => "ready-too-late",
                LateKind::LeftOut => "left-out",
            };
            let took_ms = ev.took_ns as f64 / 1_000_000.0;
            entries.push((
                ev.when,
                1,
                format!("LATE {kind} x{} (took {took_ms:.2} ms, {} frames)", ev.count, ev.frames),
            ));
        }
        for (idx, &when) in overloads.iter().enumerate() {
            entries.push((when, 2, format!("MAC OVERLOAD #{}", idx + 1)));
        }
        entries.sort_by_key(|(when, order, _)| (*when, *order));

        let mut lines = Vec::with_capacity(entries.len() + 1);
        lines.push("timeline (ms from program start):".to_string());
        for (when, _, text) in entries {
            let rel_ms = (i128::from(when) - i128::from(self.origin)) as f64 / 1_000_000.0;
            lines.push(format!("  {rel_ms:+8.1} ms  {text}"));
        }
        lines.join("\n")
    }
}

/// Command-line arguments for the test window.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StartupArgs {
    pub initial_track: Option<PathBuf>,
    pub smoke_dir: Option<PathBuf>,
    pub clock_check: bool,
    pub probe_silence_secs: Option<f64>,
    pub probe_audio_secs: Option<f64>,
    pub probe_mouse: bool,
    pub skip_clock_probe: bool,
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
        } else if arg == "--probe-silence" {
            let raw = iter.next().ok_or_else(|| "missing seconds after --probe-silence".to_string())?;
            let secs = parse_probe_secs(&raw, "--probe-silence")?;
            out.probe_silence_secs = Some(secs);
        } else if arg == "--probe-audio" {
            let raw = iter.next().ok_or_else(|| "missing seconds after --probe-audio".to_string())?;
            let secs = parse_probe_secs(&raw, "--probe-audio")?;
            out.probe_audio_secs = Some(secs);
        } else if arg == "--probe-mouse" {
            out.probe_mouse = true;
        } else if arg == "--skip-clock-probe" {
            out.skip_clock_probe = true;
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

fn parse_probe_secs(raw: &str, flag: &str) -> Result<f64, String> {
    let secs: f64 = raw.parse().map_err(|_| format!("invalid seconds '{raw}' after {flag}"))?;
    if !secs.is_finite() || secs <= 0.0 || secs > 600.0 {
        return Err(format!("seconds after {flag} must be between 0 and 600"));
    }
    Ok(secs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_core::{CHUNK, SILENCE};

    #[test]
    fn the_play_speed_is_measured_by_the_clock_and_after_an_overload_by_the_sound() {
        let start = SpeedPoint { now: 1_000_000_000, frame: 44_100, overloads: 3, place: 2.0 };
        let after = |frames: u64, overloads: u64, moved: f64| SpeedPoint {
            now: 6_000_000_000,
            frame: 44_100 + frames,
            overloads: 3 + overloads,
            place: 2.0 + moved,
        };
        let ok = |end: &SpeedPoint, speed| start.speed_until(end, 44_100, speed).0;
        assert!(ok(&after(220_500, 0, 5.0), 1.0));
        assert!(ok(&after(220_500, 0, 5.2), 1.04));
        assert!(!ok(&after(220_500, 0, 5.0), 1.04), "wrong speed");
        // Without an overload, a track that stands still for 0.3 s is a fault, whatever the card asked for.
        assert!(!ok(&after(207_270, 0, 4.7), 1.0));
        assert!(ok(&after(207_270, 9, 4.7), 1.0), "the Mac asked for 4.7 s of sound");
        assert!(!ok(&after(207_270, 9, 5.0), 1.04), "wrong speed, with overloads");
        assert!(!ok(&after(207_270, 9, 4.6), 1.0), "0.1 s lost by ourselves, with overloads");
        assert!(!ok(&after(44_100, 9, 1.0), 1.0), "too little sound to measure");
        let text = start.speed_until(&after(207_270, 9, 4.7), 44_100, 1.0).1;
        assert!(text.contains("by the sound") && text.contains("9 overloads"), "{text}");
    }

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
    fn steady_beats_cover_past_underestimated_header_length() {
        // Simulate raw AAC announcing 100,000 frames when real audio reaches 150,000 frames.
        let (mut writer, track) = Track::new(48_000, Some(100_000));
        writer.push(&vec![SILENCE; CHUNK]).unwrap();
        let beats = steady_beats_for_track(BeatsFile::new(120.0, 0.0), &track);
        // Must still have beats well past the 100,000-frame estimate.
        assert_eq!(beats.nearest(144_100.0, Some(150_000)), Some(144_000.0));
    }

    #[test]
    fn a_sleep_is_noticed_once_and_a_slow_reading_never() {
        let mut watch = SleepWatch::default();
        let s = 1_000_000_000;
        assert!(!watch.slept(10 * s, 7 * s), "it slept before we started");
        assert!(!watch.slept(11 * s, 8 * s + 900_000_000), "a pause between the two readings");
        assert!(!watch.slept(12 * s, 9 * s));
        assert!(watch.slept(43 * s, 10 * s));
        assert!(!watch.slept(44 * s, 11 * s));
    }

    #[test]
    fn counter_offsets_preserve_counts_across_rebind() {
        let mut offsets = CounterOffsets::default();
        let mut first = Report { late_blocks: 2, late_presses: 1, slowest: 0.4, ..Default::default() };
        first.status.missing = 128;
        offsets.carry_over(&first);

        let mut after = Report { late_blocks: 3, late_presses: 0, slowest: 0.1, ..Default::default() };
        after.status.missing = 64;
        let combined = offsets.apply(after);
        assert_eq!(combined.late_blocks, 5);
        assert_eq!(combined.slowest, 0.4);
        assert_eq!(combined.late_presses, 1);
        assert_eq!(combined.status.missing, 192);
    }

    #[test]
    fn deck_input_handles_repeats_modifiers_immediate_mouse_and_combined_cue() {
        let mut input = DeckInput::new();

        // Key repeat after focus returns is never a press.
        let (consumed, press) = input.handle_key(8u32, Some(Key::C), true, true, true);
        assert!(consumed && press.is_none());

        // Mouse Play acts immediately on mouse down, never on mouse up.
        assert!(matches!(input.handle_left_mouse(true, Some(MouseTarget::Play)), Some(Press::Play)));
        assert!(input.handle_left_mouse(false, Some(MouseTarget::Play)).is_none());

        // Holding C key and tapping mouse Cue does not release Cue until C comes up.
        let (_, p) = input.handle_key(8u32, Some(Key::C), true, false, true);
        assert!(matches!(p, Some(Press::CueDown)));
        assert!(input.handle_left_mouse(true, Some(MouseTarget::Cue)).is_none());
        assert!(input.handle_left_mouse(false, Some(MouseTarget::Cue)).is_none());
        // Release C even while modifier is held and logical key changed.
        let (consumed, p) = input.handle_key(8u32, None, false, false, false);
        assert!(consumed && matches!(p, Some(Press::CueUp)));

        // Reverse: holding mouse Cue and tapping C key does not release Cue until mouse comes up.
        assert!(matches!(input.handle_left_mouse(true, Some(MouseTarget::Cue)), Some(Press::CueDown)));
        assert!(input.handle_key(8u32, Some(Key::C), true, false, true).1.is_none());
        assert!(input.handle_key(8u32, Some(Key::C), false, false, true).1.is_none());
        assert!(matches!(input.handle_left_mouse(false, Some(MouseTarget::Cue)), Some(Press::CueUp)));

        // Focus loss while mouse Cue is held releases once. The button's own release does nothing more.
        assert!(matches!(input.handle_left_mouse(true, Some(MouseTarget::Cue)), Some(Press::CueDown)));
        assert!(matches!(input.focus_lost(), Some(Press::CueUp)));
        assert!(input.handle_left_mouse(false, Some(MouseTarget::Cue)).is_none());
        // The same, but the release never arrives: the next press still counts.
        assert!(matches!(input.handle_left_mouse(true, Some(MouseTarget::Cue)), Some(Press::CueDown)));
        assert!(matches!(input.focus_lost(), Some(Press::CueUp)));
        assert!(matches!(input.handle_left_mouse(true, Some(MouseTarget::Cue)), Some(Press::CueDown)));
    }

    #[test]
    fn button_rects_hit_test_and_center() {
        let rects = ButtonRects {
            play: Some(Rect2 { min_x: 10.0, min_y: 20.0, max_x: 110.0, max_y: 56.0 }),
            cue: Some(Rect2 { min_x: 120.0, min_y: 20.0, max_x: 220.0, max_y: 56.0 }),
            quantize: Some(Rect2 { min_x: 230.0, min_y: 20.0, max_x: 350.0, max_y: 56.0 }),
            loop_in: Some(Rect2 { min_x: 360.0, min_y: 20.0, max_x: 460.0, max_y: 56.0 }),
            loop_out: Some(Rect2 { min_x: 470.0, min_y: 20.0, max_x: 590.0, max_y: 56.0 }),
            key_lock: Some(Rect2 { min_x: 10.0, min_y: 70.0, max_x: 140.0, max_y: 106.0 }),
            tempo_down_big: Some(Rect2 { min_x: 150.0, min_y: 70.0, max_x: 200.0, max_y: 106.0 }),
            tempo_down: Some(Rect2 { min_x: 210.0, min_y: 70.0, max_x: 260.0, max_y: 106.0 }),
            tempo_reset: Some(Rect2 { min_x: 270.0, min_y: 70.0, max_x: 330.0, max_y: 106.0 }),
            tempo_up: Some(Rect2 { min_x: 340.0, min_y: 70.0, max_x: 390.0, max_y: 106.0 }),
            tempo_up_big: Some(Rect2 { min_x: 400.0, min_y: 70.0, max_x: 450.0, max_y: 106.0 }),
            wheel_mode: Some(Rect2 { min_x: 460.0, min_y: 70.0, max_x: 560.0, max_y: 106.0 }),
            disc_weight: Some(Rect2 { min_x: 600.0, min_y: 20.0, max_x: 730.0, max_y: 56.0 }),
            detail_waveform: Some(Rect2 { min_x: 10.0, min_y: 120.0, max_x: 810.0, max_y: 280.0 }),
            ..ButtonRects::default()
        };
        assert_eq!(rects.hit_test(60.0, 38.0), Some(MouseTarget::Play));
        assert_eq!(rects.hit_test(170.0, 38.0), Some(MouseTarget::Cue));
        assert_eq!(rects.hit_test(290.0, 38.0), Some(MouseTarget::Quantize));
        assert_eq!(rects.hit_test(410.0, 38.0), Some(MouseTarget::LoopIn));
        assert_eq!(rects.hit_test(530.0, 38.0), Some(MouseTarget::LoopOut));
        assert_eq!(rects.hit_test(75.0, 88.0), Some(MouseTarget::KeyLock));
        assert_eq!(rects.hit_test(175.0, 88.0), Some(MouseTarget::TempoDownBig));
        assert_eq!(rects.hit_test(235.0, 88.0), Some(MouseTarget::TempoDown));
        assert_eq!(rects.hit_test(300.0, 88.0), Some(MouseTarget::TempoReset));
        assert_eq!(rects.hit_test(365.0, 88.0), Some(MouseTarget::TempoUp));
        assert_eq!(rects.hit_test(425.0, 88.0), Some(MouseTarget::TempoUpBig));
        assert_eq!(rects.hit_test(665.0, 38.0), Some(MouseTarget::DiscWeight));
        assert_eq!(rects.hit_test(0.0, 0.0), None);
    }

    #[test]
    fn physical_key_tracker_releases_cue_even_with_modifiers_or_changed_logical_key() {
        let mut tracker = PhysicalKeyTracker::new();
        let (consumed, press) = tracker.handle(8u32, Some(Key::C), true, true);
        assert!(consumed);
        assert!(matches!(press, Some(Press::CueDown)));

        let (consumed, press) = tracker.handle(8u32, None, false, false);
        assert!(consumed);
        assert!(matches!(press, Some(Press::CueUp)));

        let (consumed, press) = tracker.handle(8u32, Some(Key::C), true, false);
        assert!(!consumed && press.is_none());
        let (consumed, press) = tracker.handle(8u32, Some(Key::C), false, false);
        assert!(!consumed && press.is_none());

        let (_, press) = tracker.handle(8u32, Some(Key::C), true, true);
        assert!(matches!(press, Some(Press::CueDown)));
        assert!(matches!(tracker.focus_lost(), Some(Press::CueUp)));
        let (consumed, press) = tracker.handle(8u32, Some(Key::C), false, true);
        assert!(!consumed && press.is_none());
    }

    #[test]
    fn the_drag_step_is_short_and_exact() {
        for (step, text) in [
            (Some(1.0), "drag step 1 pt"),
            (Some(0.5), "drag step 0.5 pt"),
            (Some(0.0625), "drag step 0.062 pt"),
            (Some(10.0), "drag step 10 pt"),
            (None, "drag step: no drag yet"),
        ] {
            assert_eq!(format_drag_step(step), text);
        }
    }

    #[test]
    fn format_diagnostics_contains_all_required_fields() {
        let line = format_diagnostics(&DiagInfo {
            late_blocks: 2,
            mac_overloads: 4,
            late_presses: 1,
            late_hands: 2,
            missing_frames: 64,
            slowest_ratio: 0.123,
            delay_seconds: 0.0084,
            old_key_events: 3,
            drag_step: Some(0.25),
            card_name: "Built-in Output".into(),
            card_rate: 48_000,
            card_block: 128,
            mac_kind: "Mac15,3 (aarch64)".into(),
            version: "try-1".into(),
            clock_probe: None,
        });
        assert!(line.contains("late blocks: 2 | Mac overloads: 4"));
        assert!(line.contains("late presses: 1"));
        assert!(line.contains("late hands: 2 | drag step 0.25 pt | old keys: 3"));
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
        assert_eq!(bf, BeatsFile::new(124.5, 0.25));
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
        assert_eq!(beats, BeatsFile { bar: true, ..BeatsFile::new(120.0, 0.5) });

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
            StartupArgs { initial_track: Some(PathBuf::from("/tmp/song.mp3")), ..StartupArgs::default() }
        );
        assert_eq!(
            parse_args(["--smoke".into(), "/tmp/out".into()]).unwrap(),
            StartupArgs { smoke_dir: Some(PathBuf::from("/tmp/out")), ..StartupArgs::default() }
        );
        assert_eq!(
            parse_args(["--clock-check".into()]).unwrap(),
            StartupArgs { clock_check: true, ..StartupArgs::default() }
        );
        assert_eq!(
            parse_args(["-psn_0_12345".into(), "--smoke=/tmp/out".into()]).unwrap(),
            StartupArgs { smoke_dir: Some(PathBuf::from("/tmp/out")), ..StartupArgs::default() }
        );
        assert_eq!(
            parse_args(["--smoke".into(), "/tmp/out".into(), "--skip-clock-probe".into()]).unwrap(),
            StartupArgs {
                smoke_dir: Some(PathBuf::from("/tmp/out")),
                skip_clock_probe: true,
                ..StartupArgs::default()
            }
        );
        assert_eq!(
            parse_args(["--probe-silence".into(), "5".into()]).unwrap(),
            StartupArgs { probe_silence_secs: Some(5.0), ..StartupArgs::default() }
        );
        assert_eq!(
            parse_args(["--probe-audio".into(), "5".into()]).unwrap(),
            StartupArgs { probe_audio_secs: Some(5.0), ..StartupArgs::default() }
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
        assert_eq!(info.mac_overloads, 0);
        assert_eq!(info.late_presses, 1);
        assert_eq!(info.missing_frames, 42);
        assert!((info.delay_seconds - 0.011).abs() < 1e-9);

        let zero = Report::default();
        let info_zero = DiagInfo::from_report(&zero, "Card".into(), 48_000, 128, "Mac".into(), "0.0.0".into());
        assert_eq!(info_zero.delay_seconds, 0.0);
    }
}
