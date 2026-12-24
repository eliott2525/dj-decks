//! What winit doesn't say on a Mac: the moment of an event, and the turns of the display.
#![allow(unsafe_code)]

use crate::{
    clock::{self, MS, Nanos, SECOND},
    drawing::Pace,
};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEvent};
use std::{
    ffi::c_void,
    ptr::null_mut,
    sync::{Arc, Condvar, Mutex, PoisonError},
    time::Duration,
};
use winit::{platform::macos::MonitorHandleExtMacOS, window::Window};

/// When the hand did what the window hears now. The Mac says it on the same clock as ours, so a press counts from there,
/// however late the window hears of it. One that is older than a second is not believed.
pub fn event_time(now: Nanos) -> Nanos {
    let event = MainThreadMarker::new().and_then(|main| NSApplication::sharedApplication(main).currentEvent());
    let at = event.map_or(0.0, |event| event.timestamp() * SECOND as f64);
    if at.is_finite() && at > 0.0 && at as Nanos <= now && now - at as Nanos <= SECOND { at as Nanos } else { now }
}

/// The Mac leaves out moves of the mouse when a program is busy. For a hand on the wheel, each of them counts.
pub fn hear_every_move() {
    NSEvent::setMouseCoalescingEnabled(false);
}

/// The number of the display that the window is on.
pub fn display_of(window: &Window) -> u32 {
    window.current_monitor().map_or(0, |display| display.native_id())
}

/// The turns of the display so far, and the moment of the last one.
#[derive(Default)]
struct Turns {
    last: Mutex<(u64, Nanos)>,
    came: Condvar,
}

/// The first numbers of what CoreVideo says about a moment. The rest isn't used, and never copied.
#[repr(C)]
struct Moment {
    version: u32,
    scale: i32,
    video: i64,
    host: u64,
}

type Callback = unsafe extern "C" fn(*mut c_void, *const Moment, *const Moment, u64, *mut u64, *mut c_void) -> i32;

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    fn CVDisplayLinkCreateWithCGDisplay(display: u32, link: *mut *mut c_void) -> i32;
    fn CVDisplayLinkSetCurrentCGDisplay(link: *mut c_void, display: u32) -> i32;
    fn CVDisplayLinkSetOutputCallback(link: *mut c_void, call: Callback, with: *mut c_void) -> i32;
    fn CVDisplayLinkStart(link: *mut c_void) -> i32;
    fn CVDisplayLinkStop(link: *mut c_void) -> i32;
    fn CVDisplayLinkRelease(link: *mut c_void);
}

/// Follows the display that the window is on. It stops when this is dropped.
pub struct Link {
    link: *mut c_void,
    display: u32,
    /// What the callback writes to. It must live longer than the link.
    _turns: Arc<Turns>,
}

unsafe extern "C" fn turn(
    _: *mut c_void,
    _: *const Moment,
    _: *const Moment,
    _: u64,
    _: *mut u64,
    turns: *mut c_void,
) -> i32 {
    // SAFETY: `turns` comes from `Link::start`, and the link stops before it goes.
    let turns = unsafe { &*turns.cast::<Turns>() };
    let mut last = turns.last.lock().unwrap_or_else(PoisonError::into_inner);
    *last = (last.0 + 1, clock::now());
    turns.came.notify_one();
    0
}

impl Link {
    pub fn start(display: u32) -> Option<(Link, FollowTurns)> {
        let turns = Arc::new(Turns::default());
        let mut link = null_mut();
        // SAFETY: the link is made first, and each call gets it only when that worked. `turns` lives as long as the link.
        unsafe {
            if CVDisplayLinkCreateWithCGDisplay(display, &mut link) != 0 || link.is_null() {
                return None;
            }
            // From here on, dropping it lets go of it.
            let link = Link { link, display, _turns: turns.clone() };
            let with = Arc::as_ptr(&turns).cast_mut().cast();
            if CVDisplayLinkSetOutputCallback(link.link, turn, with) != 0 || CVDisplayLinkStart(link.link) != 0 {
                return None;
            }
            Some((link, FollowTurns { turns, seen: 0 }))
        }
    }

    /// The window is on this display now.
    pub fn go_to(&mut self, display: u32) {
        if display != 0 && display != self.display {
            self.display = display;
            // SAFETY: the link is alive.
            unsafe { CVDisplayLinkSetCurrentCGDisplay(self.link, display) };
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // SAFETY: the link is alive until here. After the stop, its callback doesn't come any more.
        unsafe {
            CVDisplayLinkStop(self.link);
            CVDisplayLinkRelease(self.link);
        }
    }
}

/// A picture for each turn of the display.
pub struct FollowTurns {
    turns: Arc<Turns>,
    seen: u64,
}

impl Pace for FollowTurns {
    fn next(&mut self) -> Nanos {
        let last = self.turns.last.lock().unwrap_or_else(PoisonError::into_inner);
        // A display that sleeps doesn't turn. What was ordered must still be done.
        let long = Duration::from_nanos(50 * MS);
        let waited = self.turns.came.wait_timeout_while(last, long, |last| last.0 == self.seen);
        let (last, over) = waited.unwrap_or_else(PoisonError::into_inner);
        self.seen = last.0;
        if over.timed_out() { clock::now() } else { last.1 }
    }
}
