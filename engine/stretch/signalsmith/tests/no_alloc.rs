//! Proves that `begin()` and `grain()` never allocate or free memory in either Rust or C++.
//!
//! Includes a positive control that verifies `make()` and `drop()` are actually caught by both
//! the Rust `GlobalAlloc` counter and the C++ `operator new`/`operator delete` overrides.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::c_void;

use deck_core::{Frame, SILENCE};

#[derive(Clone, Copy, Default)]
struct Counts {
    rust_allocs: u64,
    rust_frees: u64,
    cpp_allocs: u64,
    cpp_frees: u64,
}

thread_local! {
    static COUNTS: Cell<Counts> = const { Cell::new(Counts { rust_allocs: 0, rust_frees: 0, cpp_allocs: 0, cpp_frees: 0 }) };
}

fn bump(f: impl FnOnce(&mut Counts)) {
    let _ = COUNTS.try_with(|cell| {
        let mut c = cell.get();
        f(&mut c);
        cell.set(c);
    });
}

fn measure<T>(work: impl FnOnce() -> T) -> (T, Counts) {
    let before = COUNTS.with(Cell::get);
    let out = work();
    let after = COUNTS.with(Cell::get);
    (
        out,
        Counts {
            rust_allocs: after.rust_allocs - before.rust_allocs,
            rust_frees: after.rust_frees - before.rust_frees,
            cpp_allocs: after.cpp_allocs - before.cpp_allocs,
            cpp_frees: after.cpp_frees - before.cpp_frees,
        },
    )
}

struct RustCounter;

#[global_allocator]
static ALLOC: RustCounter = RustCounter;

// SAFETY: Delegates directly to `std::alloc::System` with identical preconditions and updates only a
// `const`-initialised thread-local counter without allocating.
unsafe impl GlobalAlloc for RustCounter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        bump(|c| c.rust_allocs += 1);
        // SAFETY: Forwarded with caller's layout preconditions.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        bump(|c| c.rust_allocs += 1);
        // SAFETY: Forwarded with caller's layout preconditions.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        bump(|c| c.rust_frees += 1);
        // SAFETY: Forwarded with caller's pointer and layout preconditions.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        bump(|c| {
            c.rust_allocs += 1;
            c.rust_frees += 1;
        });
        // SAFETY: Forwarded with caller's pointer, layout and size preconditions.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[cfg(unix)]
mod cpp_hooks {
    use super::*;

    unsafe extern "C" {
        fn malloc(size: usize) -> *mut c_void;
        fn free(ptr: *mut c_void);
    }

    fn alloc_cpp(size: usize) -> *mut c_void {
        bump(|c| c.cpp_allocs += 1);
        let req = size.max(1);
        // SAFETY: Standard C `malloc` accepts any nonzero byte size.
        unsafe { malloc(req) }
    }

    fn free_cpp(ptr: *mut c_void) {
        if !ptr.is_null() {
            bump(|c| c.cpp_frees += 1);
            // SAFETY: `ptr` was allocated by `alloc_cpp` via `malloc`.
            unsafe { free(ptr) };
        }
    }

    // Itanium C++ ABI replaceable allocation/deallocation functions (Linux and macOS).
    #[unsafe(no_mangle)]
    pub extern "C" fn _Znwm(size: usize) -> *mut c_void {
        alloc_cpp(size)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn _Znam(size: usize) -> *mut c_void {
        alloc_cpp(size)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn _ZnwmRKSt9nothrow_t(size: usize, _tag: *const c_void) -> *mut c_void {
        alloc_cpp(size)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn _ZnamRKSt9nothrow_t(size: usize, _tag: *const c_void) -> *mut c_void {
        alloc_cpp(size)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn _ZdlPv(ptr: *mut c_void) {
        free_cpp(ptr);
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn _ZdlPvm(ptr: *mut c_void, _size: usize) {
        free_cpp(ptr);
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn _ZdaPv(ptr: *mut c_void) {
        free_cpp(ptr);
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn _ZdaPvm(ptr: *mut c_void, _size: usize) {
        free_cpp(ptr);
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn _ZdlPvRKSt9nothrow_t(ptr: *mut c_void, _tag: *const c_void) {
        free_cpp(ptr);
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn _ZdaPvRKSt9nothrow_t(ptr: *mut c_void, _tag: *const c_void) {
        free_cpp(ptr);
    }
}

#[test]
fn no_alloc_in_rust_or_cpp_while_playing() {
    // Positive control: `make` must trigger observable C++ and Rust allocations.
    let (mut stretcher, create_counts) = measure(|| stretch_signalsmith::make(48_000));
    assert!(create_counts.rust_allocs > 0, "Rust allocator counter did not fire during make()");
    #[cfg(unix)]
    assert!(create_counts.cpp_allocs > 0, "C++ operator new counter did not fire during make()");

    let hop = stretcher.hop();
    let reach = stretcher.reach();
    let mut tone_mat: Vec<Frame> = (0..2 * reach)
        .map(|i| {
            let v = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin() * 0.5;
            [v, v]
        })
        .collect();
    let silent_mat = vec![SILENCE; 2 * reach];
    let mut bad_mat = vec![[f32::NAN, f32::INFINITY]; 2 * reach];
    bad_mat[0] = [1e-40, -1e-40];
    let mut out = vec![SILENCE; hop];

    // Everything from `begin()` through varied playback must do zero allocations and zero frees.
    let (_, play_counts) = measure(|| {
        stretcher.begin();

        // Normal speed, -16%, +16%, moving tempo, freeze (0), double speed (2*hop).
        let moved_seq = [
            hop,
            hop,
            hop,
            (hop as f64 * 0.84).round() as usize,
            (hop as f64 * 1.16).round() as usize,
            0,
            hop * 2,
            (hop as f64 * 0.92).round() as usize,
            (hop as f64 * 1.08).round() as usize,
        ];
        for _ in 0..10 {
            for &m in &moved_seq {
                stretcher.grain(&tone_mat, m, &mut out);
            }
        }

        // Long silence to enter and exit Signalsmith's silence shortcut.
        for _ in 0..80 {
            stretcher.grain(&silent_mat, hop, &mut out);
        }
        for _ in 0..20 {
            stretcher.grain(&tone_mat, (hop as f64 * 1.08).round() as usize, &mut out);
        }

        // Bad values (NaN, Inf, subnormal) and reset mid-stream.
        stretcher.grain(&bad_mat, usize::MAX, &mut out);
        stretcher.begin();
        for _ in 0..20 {
            tone_mat[0] = [0.25, -0.25];
            stretcher.grain(&tone_mat, hop, &mut out);
        }
    });

    assert_eq!(play_counts.rust_allocs, 0, "Rust allocated during play");
    assert_eq!(play_counts.rust_frees, 0, "Rust freed during play");
    assert_eq!(play_counts.cpp_allocs, 0, "C++ allocated during play");
    assert_eq!(play_counts.cpp_frees, 0, "C++ freed during play");

    // Positive control: `drop` must free both Rust and C++ memory.
    let (_, drop_counts) = measure(|| drop(stretcher));
    assert!(drop_counts.rust_frees > 0, "Rust deallocator counter did not fire during drop()");
    #[cfg(unix)]
    assert!(drop_counts.cpp_frees > 0, "C++ operator delete counter did not fire during drop()");
}
