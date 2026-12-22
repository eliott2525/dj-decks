//! Monotonic clock (`mach_absolute_time`), macOS `NSEvent` timestamps, Mac model name, and clipboard copy.

use deck_app::helpers::clamp_event_timestamp;
use deck_live::Nanos;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEventType};
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// Cached `(numer, denom)` for converting `mach_absolute_time` ticks to nanoseconds.
static TIMEBASE: OnceLock<(u64, u64)> = OnceLock::new();

/// Number of OS input events whose timestamp was more than 1 second old and had to be replaced by now.
static OLD_KEY_EVENTS: AtomicU64 = AtomicU64::new(0);

/// Reads and caches `mach_timebase_info` once, so the audio callback never makes a system call for it.
pub fn timebase() -> (u64, u64) {
    *TIMEBASE.get_or_init(|| {
        let mut info = mach2::mach_time::mach_timebase_info::default();
        // SAFETY: `info` is a valid mutable pointer to `mach_timebase_info`.
        let status = unsafe { mach2::mach_time::mach_timebase_info(&mut info) };
        if status == 0 && info.denom > 0 { (u64::from(info.numer), u64::from(info.denom)) } else { (1, 1) }
    })
}

/// Converts raw `mach_absolute_time` ticks to nanoseconds using a pre-fetched `(numer, denom)`.
#[inline]
pub fn ticks_to_nanos(ticks: u64, numer: u64, denom: u64) -> Nanos {
    (u128::from(ticks) * u128::from(numer) / u128::from(denom.max(1))) as u64
}

/// Current time on the `mach_absolute_time` clock, in nanoseconds since boot.
/// Matches `cpal`'s CoreAudio `StreamInstant` and `NSEvent.timestamp`.
#[inline]
pub fn now_nanos() -> Nanos {
    let (numer, denom) = timebase();
    // SAFETY: `mach_absolute_time` is always safe to call and never fails.
    let ticks = unsafe { mach2::mach_time::mach_absolute_time() };
    ticks_to_nanos(ticks, numer, denom)
}

/// Count of key or mouse events whose OS timestamp was more than 1 second older than the handler clock.
pub fn old_key_events() -> u64 {
    OLD_KEY_EVENTS.load(Ordering::Relaxed)
}

/// Reads the current AppKit key event's timestamp (`NSEvent.timestamp`, seconds since boot on `mach_absolute_time`),
/// keeping timestamps up to 1 second old and counting older ones.
pub fn key_event_nanos(is_down: bool, fallback_now: Nanos) -> Nanos {
    let expected = if is_down { NSEventType::KeyDown } else { NSEventType::KeyUp };
    current_event_nanos(expected, fallback_now)
}

/// Reads the current AppKit left-mouse event's timestamp, keeping timestamps up to 1 second old.
pub fn mouse_event_nanos(is_down: bool, fallback_now: Nanos) -> Nanos {
    let expected = if is_down { NSEventType::LeftMouseDown } else { NSEventType::LeftMouseUp };
    current_event_nanos(expected, fallback_now)
}

fn current_event_nanos(expected: NSEventType, fallback_now: Nanos) -> Nanos {
    let Some(mtm) = MainThreadMarker::new() else {
        return fallback_now;
    };
    let app = NSApplication::sharedApplication(mtm);
    let Some(event) = app.currentEvent() else {
        return fallback_now;
    };
    if event.r#type() != expected {
        return fallback_now;
    }
    let secs = event.timestamp();
    if !secs.is_finite() || secs <= 0.0 {
        return fallback_now;
    }
    let event_ns = (secs * 1_000_000_000.0).round() as u64;
    let (chosen, too_old) = clamp_event_timestamp(event_ns, fallback_now);
    if too_old {
        OLD_KEY_EVENTS.fetch_add(1, Ordering::Relaxed);
    }
    chosen
}

/// Returns the Mac hardware model and CPU architecture, e.g. `Mac15,3 (aarch64)`.
pub fn mac_kind() -> String {
    let arch = std::env::consts::ARCH;
    let model = Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.model"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    match model {
        Some(model) => format!("{model} ({arch})"),
        None => format!("Mac ({arch})"),
    }
}

/// Copies `text` to the macOS clipboard via `/usr/bin/pbcopy`.
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let mut child = Command::new("/usr/bin/pbcopy")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|err| format!("Could not run pbcopy: {err}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes()).map_err(|err| format!("Could not write to clipboard: {err}"))?;
    }
    let status = child.wait().map_err(|err| format!("Could not finish pbcopy: {err}"))?;
    if status.success() { Ok(()) } else { Err("Could not copy to the Mac clipboard.".into()) }
}
