//! Monotonic clock (`mach_absolute_time`), macOS `NSEvent` timestamps, Mac model name, and clipboard copy.

use deck_app::fingers::{FingerEvent, FingerPhase, STEP_POINTS};
use deck_app::helpers::{PointerMoveKind, clamp_event_timestamp};
use deck_live::Nanos;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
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

/// Reads the time at which Shift or another such key went down or came up. The Mac tells it with an event of its own, or
/// with the next key.
pub fn modifier_event_nanos(fallback_now: Nanos) -> Nanos {
    current_event_nanos_any(&[NSEventType::FlagsChanged, NSEventType::KeyDown, NSEventType::KeyUp], fallback_now)
}

/// Reads the current AppKit scroll event: two fingers on the trackpad, or a mouse wheel.
pub fn finger_event(fallback_now: Nanos) -> Option<FingerEvent> {
    let event = NSApplication::sharedApplication(MainThreadMarker::new()?).currentEvent()?;
    if event.r#type() != NSEventType::ScrollWheel {
        return None;
    }
    let scale = if event.hasPreciseScrollingDeltas() { 1.0 } else { STEP_POINTS };
    // The Mac says which way the content goes. With natural scrolling that is the way of the fingers, else the other one.
    let sign = if event.isDirectionInvertedFromDevice() { 1.0 } else { -1.0 };
    Some(FingerEvent {
        phase: FingerPhase::from_mac(event.phase().0, event.momentumPhase().0),
        points: event.scrollingDeltaX() * scale * sign,
        up_down: event.scrollingDeltaY() * scale,
        when: event_timestamp_nanos(&event, fallback_now),
    })
}

/// Classifies the current AppKit event that triggered `CursorMoved` and reads its `NSEvent.timestamp` on
/// `mach_absolute_time` when it is a genuine drag/move (`LeftMouseDragged` or `MouseMoved`) or left-mouse release.
/// Scroll, right-click, gesture, and synthetic events return `PointerMoveKind::Other` so they never send a movement.
pub fn pointer_move_event(fallback_now: Nanos) -> (PointerMoveKind, Nanos) {
    let Some(mtm) = MainThreadMarker::new() else {
        return (PointerMoveKind::Other, fallback_now);
    };
    let app = NSApplication::sharedApplication(mtm);
    let Some(event) = app.currentEvent() else {
        return (PointerMoveKind::Other, fallback_now);
    };
    let kind = match event.r#type() {
        NSEventType::LeftMouseDragged | NSEventType::MouseMoved => PointerMoveKind::DragOrMove,
        NSEventType::LeftMouseUp => PointerMoveKind::LeftRelease,
        _ => PointerMoveKind::Other,
    };
    if kind == PointerMoveKind::Other {
        return (kind, fallback_now);
    }
    let when = event_timestamp_nanos(&event, fallback_now);
    (kind, when)
}

/// Disables macOS mouse coalescing so every drag sample reaches the hand on the wheel.
/// Returns `(was_enabled_before, is_enabled_after)`.
pub fn disable_mouse_coalescing() -> (bool, bool) {
    if MainThreadMarker::new().is_some() {
        let before = NSEvent::isMouseCoalescingEnabled();
        NSEvent::setMouseCoalescingEnabled(false);
        let after = NSEvent::isMouseCoalescingEnabled();
        (before, after)
    } else {
        (false, false)
    }
}

/// Sets macOS mouse coalescing explicitly (used only by `--probe-mouse` to compare on vs off).
pub fn set_mouse_coalescing(enabled: bool) -> bool {
    if MainThreadMarker::new().is_some() {
        NSEvent::setMouseCoalescingEnabled(enabled);
        NSEvent::isMouseCoalescingEnabled()
    } else {
        false
    }
}

/// Posts a burst of synthetic `LeftMouseDragged` `NSEvent`s into our own window's AppKit queue,
/// spaced by `step_ns` with fractional `dx` steps, to test AppKit coalescing, `NSEvent.timestamp`
/// preservation, and sub-point precision through winit.
pub fn post_synthetic_drag_burst(
    start_x: f64,
    y_window: f64,
    dx: f64,
    count: usize,
    base_ns: Nanos,
    step_ns: Nanos,
) -> Option<usize> {
    let mtm = MainThreadMarker::new()?;
    let app = NSApplication::sharedApplication(mtm);
    let win = app.keyWindow().or_else(|| app.mainWindow()).or_else(|| app.windows().firstObject())?;
    let window_number = win.windowNumber();
    let mut loc = win.frame().origin;
    let mut posted = 0usize;
    for i in 0..count {
        loc.x = start_x + (i as f64) * dx;
        loc.y = y_window;
        let ts = (base_ns.saturating_add(step_ns.saturating_mul(i as u64))) as f64 / 1_000_000_000.0;
        if let Some(ev) = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::LeftMouseDragged,
            loc,
            NSEventModifierFlags::empty(),
            ts,
            window_number,
            None,
            i as isize + 1,
            1,
            1.0,
        ) {
            app.postEvent_atStart(&ev, false);
            posted += 1;
        }
    }
    Some(posted)
}

fn current_event_nanos(expected: NSEventType, fallback_now: Nanos) -> Nanos {
    current_event_nanos_any(&[expected], fallback_now)
}

fn current_event_nanos_any(expected: &[NSEventType], fallback_now: Nanos) -> Nanos {
    let Some(mtm) = MainThreadMarker::new() else {
        return fallback_now;
    };
    let app = NSApplication::sharedApplication(mtm);
    let Some(event) = app.currentEvent() else {
        return fallback_now;
    };
    if !expected.contains(&event.r#type()) {
        return fallback_now;
    }
    event_timestamp_nanos(&event, fallback_now)
}

fn event_timestamp_nanos(event: &NSEvent, fallback_now: Nanos) -> Nanos {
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
