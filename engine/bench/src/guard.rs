//! Counts memory. Every program and test that uses the bench gets this counter in place of the usual one.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::OsStr;
use std::sync::atomic::{AtomicU8, Ordering};

struct Counter;

#[global_allocator]
static ALLOC: Counter = Counter;

/// Cached value of `DECK_ABORT=1`: 0 = unread, 1 = disabled, 2 = enabled.
static ABORT_ENV: AtomicU8 = AtomicU8::new(0);

#[derive(Clone, Copy)]
struct ThreadState {
    paused: u32,
    forbid_depth: u32,
    abort_on_forbid: bool,
    total_allocs: u64,
    total_frees: u64,
    live: i64,
    peak_live: i64,
}

impl ThreadState {
    const ZERO: ThreadState = ThreadState {
        paused: 0,
        forbid_depth: 0,
        abort_on_forbid: false,
        total_allocs: 0,
        total_frees: 0,
        live: 0,
        peak_live: 0,
    };
}

// `const` initialisation guarantees touching this thread-local never reserves memory.
thread_local! {
    static STATE: Cell<ThreadState> = const { Cell::new(ThreadState::ZERO) };
}

fn record_alloc(size: usize, succeeded: bool) {
    let _ = STATE.try_with(|cell| {
        let mut s = cell.get();
        if s.paused > 0 {
            return;
        }
        s.total_allocs = s.total_allocs.saturating_add(1);
        if succeeded {
            s.live = s.live.saturating_add(size as i64);
            if s.live > s.peak_live {
                s.peak_live = s.live;
            }
        }
        let should_abort = s.forbid_depth > 0 && s.abort_on_forbid;
        cell.set(s);
        if should_abort {
            std::process::abort();
        }
    });
}

fn record_dealloc(size: usize) {
    let _ = STATE.try_with(|cell| {
        let mut s = cell.get();
        if s.paused > 0 {
            return;
        }
        s.total_frees = s.total_frees.saturating_add(1);
        s.live = s.live.saturating_sub(size as i64);
        let should_abort = s.forbid_depth > 0 && s.abort_on_forbid;
        cell.set(s);
        if should_abort {
            std::process::abort();
        }
    });
}

fn record_realloc(old_size: usize, new_size: usize, succeeded: bool) {
    let _ = STATE.try_with(|cell| {
        let mut s = cell.get();
        if s.paused > 0 {
            return;
        }
        s.total_allocs = s.total_allocs.saturating_add(1);
        s.total_frees = s.total_frees.saturating_add(1);
        if succeeded {
            s.live = s.live.saturating_sub(old_size as i64).saturating_add(new_size as i64);
            if s.live > s.peak_live {
                s.peak_live = s.live;
            }
        }
        let should_abort = s.forbid_depth > 0 && s.abort_on_forbid;
        cell.set(s);
        if should_abort {
            std::process::abort();
        }
    });
}

// SAFETY: Every method delegates directly to `std::alloc::System` with the same layout and pointer invariants,
// and only touches a `const`-initialised thread-local cell without allocating or panicking.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: `layout` satisfies the `GlobalAlloc::alloc` preconditions from the caller.
        let ptr = unsafe { System.alloc(layout) };
        record_alloc(layout.size(), !ptr.is_null());
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: `layout` satisfies the `GlobalAlloc::alloc_zeroed` preconditions from the caller.
        let ptr = unsafe { System.alloc_zeroed(layout) };
        record_alloc(layout.size(), !ptr.is_null());
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record_dealloc(layout.size());
        // SAFETY: `ptr` and `layout` come from an earlier allocation on `System` via this allocator.
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: `ptr`, `layout` and `new_size` satisfy the `GlobalAlloc::realloc` preconditions.
        let out = unsafe { System.realloc(ptr, layout, new_size) };
        record_realloc(layout.size(), new_size, !out.is_null());
        out
    }
}

struct PauseGuard;

impl Drop for PauseGuard {
    fn drop(&mut self) {
        let _ = STATE.try_with(|cell| {
            let mut s = cell.get();
            s.paused -= 1;
            cell.set(s);
        });
    }
}

/// Suspends counting on this thread so reading the environment never distorts `forbid` or `peak`.
fn paused<T>(work: impl FnOnce() -> T) -> T {
    STATE.with(|cell| {
        let mut s = cell.get();
        s.paused += 1;
        cell.set(s);
    });
    let _guard = PauseGuard;
    work()
}

fn abort_enabled() -> bool {
    match ABORT_ENV.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let enabled = paused(|| std::env::var_os("DECK_ABORT").as_deref() == Some(OsStr::new("1")));
            ABORT_ENV.store(if enabled { 2 } else { 1 }, Ordering::Relaxed);
            enabled
        }
    }
}

struct ForbidGuard;

impl Drop for ForbidGuard {
    fn drop(&mut self) {
        let _ = STATE.try_with(|cell| {
            let mut s = cell.get();
            s.forbid_depth -= 1;
            cell.set(s);
        });
    }
}

/// Runs `work` and panics if it reserved or freed memory **on this thread**, with how many times it did.
/// Other threads may do as they like. It can be used inside itself.
///
/// It counts while `work` runs and panics afterwards, because panicking inside the memory allocator isn't allowed.
/// With the environment variable `DECK_ABORT=1`, the program stops at the exact place instead, for a debugger.
pub fn forbid<T>(work: impl FnOnce() -> T) -> T {
    let abort = abort_enabled();
    let (start_allocs, start_frees) = STATE.with(|cell| {
        let mut s = cell.get();
        let counts = (s.total_allocs, s.total_frees);
        s.forbid_depth += 1;
        if s.forbid_depth == 1 {
            s.abort_on_forbid = abort;
        }
        cell.set(s);
        counts
    });
    let guard = ForbidGuard;
    let result = work();
    drop(guard);
    let (end_allocs, end_frees) = STATE.with(|cell| {
        let s = cell.get();
        (s.total_allocs, s.total_frees)
    });
    let allocs = end_allocs - start_allocs;
    let frees = end_frees - start_frees;
    if allocs > 0 || frees > 0 {
        panic!("memory used inside guard::forbid: {allocs} allocation(s), {frees} deallocation(s)");
    }
    result
}

struct PeakGuard {
    saved_peak: i64,
}

impl Drop for PeakGuard {
    fn drop(&mut self) {
        let _ = STATE.try_with(|cell| {
            let mut s = cell.get();
            s.peak_live = self.saved_peak.max(s.peak_live);
            cell.set(s);
        });
    }
}

/// Runs `work` and returns the most memory this thread held at once because of it, in bytes, on top of what it held
/// before. Memory that `work` returns or keeps counts.
pub fn peak<T>(work: impl FnOnce() -> T) -> (T, usize) {
    let (start_live, saved_peak) = STATE.with(|cell| {
        let mut s = cell.get();
        let prev = (s.live, s.peak_live);
        s.peak_live = s.live;
        cell.set(s);
        prev
    });
    let guard = PeakGuard { saved_peak };
    let result = work();
    let max_live = STATE.with(|cell| cell.get().peak_live);
    drop(guard);
    let peak_bytes = max_live.saturating_sub(start_live).max(0) as usize;
    (result, peak_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::thread;

    #[test]
    fn forbid_allows_clean_work_and_nesting() {
        let value = forbid(|| forbid(|| 21 + 21));
        assert_eq!(value, 42);
    }

    #[test]
    fn forbid_catches_allocation() {
        let err = catch_unwind(|| {
            forbid(|| {
                let v = vec![1u8; 64];
                std::hint::black_box(&v);
            });
        })
        .unwrap_err();
        let msg = err.downcast_ref::<String>().expect("panic message");
        assert!(msg.contains("1 allocation(s)"), "got: {msg}");
        assert!(msg.contains("1 deallocation(s)"), "got: {msg}");
    }

    #[test]
    fn forbid_catches_free_only() {
        let v = vec![1u8; 64];
        let err = catch_unwind(AssertUnwindSafe(|| {
            forbid(|| {
                drop(v);
            });
        }))
        .unwrap_err();
        let msg = err.downcast_ref::<String>().expect("panic message");
        assert!(msg.contains("0 allocation(s)"), "got: {msg}");
        assert!(msg.contains("1 deallocation(s)"), "got: {msg}");
    }

    #[test]
    fn forbid_counts_realloc_as_both() {
        let mut v: Vec<u8> = Vec::with_capacity(16);
        let err = catch_unwind(AssertUnwindSafe(|| {
            forbid(|| {
                v.reserve_exact(4096);
            });
        }))
        .unwrap_err();
        drop(v);
        let msg = err.downcast_ref::<String>().expect("panic message");
        assert!(msg.contains("1 allocation(s)"), "got: {msg}");
        assert!(msg.contains("1 deallocation(s)"), "got: {msg}");
    }

    #[test]
    fn forbid_restores_state_after_panic() {
        let _ = catch_unwind(|| {
            forbid(|| {
                panic!("expected panic");
            });
        });
        assert_eq!(forbid(|| 7), 7);
    }

    #[test]
    fn forbid_ignores_other_threads() {
        let go = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let go_bg = go.clone();
        let done_bg = done.clone();
        let handle = thread::spawn(move || {
            while !go_bg.load(Ordering::Acquire) {
                std::hint::spin_loop();
            }
            for _ in 0..32 {
                let v = vec![0u8; 1024];
                std::hint::black_box(&v);
            }
            done_bg.store(true, Ordering::Release);
        });
        forbid(|| {
            go.store(true, Ordering::Release);
            while !done.load(Ordering::Acquire) {
                std::hint::spin_loop();
            }
        });
        handle.join().unwrap();
    }

    #[test]
    fn peak_tracks_high_water_and_returned_memory() {
        let (kept, bytes) = peak(|| {
            let temp = vec![0u8; 8192];
            let kept = vec![0u8; 2048];
            std::hint::black_box(&temp);
            drop(temp);
            kept
        });
        assert_eq!(bytes, 8192 + 2048);
        assert_eq!(kept.len(), 2048);

        let (kept2, bytes2) = peak(|| vec![0u8; 4096]);
        assert_eq!(bytes2, 4096);
        drop(kept2);
    }

    #[test]
    fn peak_handles_nesting_and_panics() {
        let ((_, inner), outer) = peak(|| {
            let a = vec![0u8; 1000];
            let res = peak(|| {
                let b = vec![0u8; 500];
                std::hint::black_box(&b);
            });
            std::hint::black_box(&a);
            res
        });
        assert_eq!(inner, 500);
        assert_eq!(outer, 1500);

        let _ = catch_unwind(|| {
            peak(|| {
                let a = vec![0u8; 4096];
                std::hint::black_box(&a);
                panic!("boom");
            });
        });
        let ((), after) = peak(|| {});
        assert_eq!(after, 0);
    }

    #[test]
    fn forbid_inside_peak_does_not_add_bytes() {
        let ((), bytes) = peak(|| {
            forbid(|| {});
        });
        assert_eq!(bytes, 0);
    }

    #[test]
    fn nested_forbid_catches_caught_inner_panic() {
        let err = catch_unwind(|| {
            forbid(|| {
                let _ = catch_unwind(|| {
                    forbid(|| {
                        let v = vec![1u8; 32];
                        std::hint::black_box(&v);
                    });
                });
            });
        });
        assert!(err.is_err());
    }

    #[test]
    fn peak_handles_freeing_prior_memory() {
        let prior = vec![0u8; 4096];
        let ((), bytes) = peak(|| {
            drop(prior);
            let small = vec![0u8; 1024];
            std::hint::black_box(&small);
        });
        assert_eq!(bytes, 0);

        let prior2 = vec![0u8; 1024];
        let ((), bytes2) = peak(|| {
            drop(prior2);
            let bigger = vec![0u8; 3072];
            std::hint::black_box(&bigger);
        });
        assert_eq!(bytes2, 2048);
    }

    #[test]
    fn deck_abort_stops_process_on_allocation() {
        if std::env::var_os("DECK_ABORT_TEST_CHILD").is_some() {
            forbid(|| {
                let v = vec![1u8; 64];
                std::hint::black_box(&v);
            });
            return;
        }
        let exe = std::env::current_exe().expect("current test binary");
        let output = std::process::Command::new(exe)
            .args(["--exact", "guard::tests::deck_abort_stops_process_on_allocation"])
            .env("DECK_ABORT", "1")
            .env("DECK_ABORT_TEST_CHILD", "1")
            .output()
            .expect("spawn child test");
        assert!(!output.status.success(), "child should have aborted");
        // An aborted process exits by signal, not with exit code 0 or 101 (normal panic).
        assert_ne!(output.status.code(), Some(101), "child panicked instead of aborting");
    }
}
