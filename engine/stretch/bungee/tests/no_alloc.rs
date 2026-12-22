//! Proves that `Stretch::begin`, `Stretch::grain`, and all metadata methods reserve zero memory,
//! both in Rust and in C++ (Bungee, Eigen, PFFFT).

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use deck_core::{Frame, SILENCE};
use stretch_bungee::make;

static COUNTING: AtomicBool = AtomicBool::new(false);
static RUST_ALLOCS: AtomicUsize = AtomicUsize::new(0);
static C_ALLOCS: AtomicUsize = AtomicUsize::new(0);

struct CountingAlloc;

// SAFETY: Delegates directly to `System` after recording the allocation when `COUNTING` is active.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            RUST_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: Caller upholds `GlobalAlloc::alloc` invariants.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if COUNTING.load(Ordering::Relaxed) {
            RUST_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: Caller upholds `GlobalAlloc::dealloc` invariants.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            RUST_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: Caller upholds `GlobalAlloc::alloc_zeroed` invariants.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            RUST_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: Caller upholds `GlobalAlloc::realloc` invariants.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

// On glibc Linux, interpose C allocation functions and forward to `__libc_*` so every C++
// `operator new`, Eigen aligned allocation, and PFFFT `malloc` is counted without recursion.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod c_hook {
    use super::{C_ALLOCS, COUNTING};
    use std::ffi::{c_int, c_void};
    use std::sync::atomic::Ordering;

    unsafe extern "C" {
        fn __libc_malloc(size: usize) -> *mut c_void;
        fn __libc_calloc(nmemb: usize, size: usize) -> *mut c_void;
        fn __libc_realloc(ptr: *mut c_void, size: usize) -> *mut c_void;
        fn __libc_free(ptr: *mut c_void);
        fn __libc_memalign(alignment: usize, size: usize) -> *mut c_void;
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
        if COUNTING.load(Ordering::Relaxed) {
            C_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: Calls glibc's underlying malloc directly.
        unsafe { __libc_malloc(size) }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn calloc(nmemb: usize, size: usize) -> *mut c_void {
        if COUNTING.load(Ordering::Relaxed) {
            C_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: Calls glibc's underlying calloc directly.
        unsafe { __libc_calloc(nmemb, size) }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn realloc(ptr: *mut c_void, size: usize) -> *mut c_void {
        if COUNTING.load(Ordering::Relaxed) {
            C_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: Calls glibc's underlying realloc directly.
        unsafe { __libc_realloc(ptr, size) }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn free(ptr: *mut c_void) {
        if !ptr.is_null() && COUNTING.load(Ordering::Relaxed) {
            C_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: Calls glibc's underlying free directly.
        unsafe { __libc_free(ptr) }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn aligned_alloc(alignment: usize, size: usize) -> *mut c_void {
        if COUNTING.load(Ordering::Relaxed) {
            C_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: Calls glibc's underlying memalign directly.
        unsafe { __libc_memalign(alignment, size) }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn posix_memalign(memptr: *mut *mut c_void, alignment: usize, size: usize) -> c_int {
        if COUNTING.load(Ordering::Relaxed) {
            C_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        if memptr.is_null() || !alignment.is_power_of_two() || alignment < size_of::<*mut c_void>() {
            return 22; // EINVAL
        }
        // SAFETY: Alignment was validated as a power of two >= pointer size.
        let p = unsafe { __libc_memalign(alignment, size) };
        if p.is_null() && size != 0 {
            return 12; // ENOMEM
        }
        // SAFETY: `memptr` was checked non-null.
        unsafe { *memptr = p };
        0
    }

    pub fn install() {}
}

// On macOS, libSystem exposes `malloc_logger`, which receives every malloc/calloc/realloc/free
// including C++ `operator new` and Eigen/PFFFT allocations.
#[cfg(target_os = "macos")]
mod c_hook {
    use super::{C_ALLOCS, COUNTING};
    use std::sync::atomic::Ordering;

    type MallocLoggerFn = unsafe extern "C" fn(u32, usize, usize, usize, usize, u32);

    unsafe extern "C" {
        static mut malloc_logger: Option<MallocLoggerFn>;
    }

    unsafe extern "C" fn logger(_kind: u32, _arg1: usize, _arg2: usize, _arg3: usize, _result: usize, _skip: u32) {
        if COUNTING.load(Ordering::Relaxed) {
            C_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn install() {
        // SAFETY: Single-threaded test setup installing a read-only atomic counter callback.
        unsafe {
            malloc_logger = Some(logger);
        }
    }
}

#[cfg(not(any(all(target_os = "linux", target_env = "gnu"), target_os = "macos")))]
mod c_hook {
    pub fn install() {}
}

fn reset_counts() {
    RUST_ALLOCS.store(0, Ordering::SeqCst);
    C_ALLOCS.store(0, Ordering::SeqCst);
}

#[test]
fn zero_allocations_while_playing() {
    c_hook::install();

    // First verify that our hooks actually see allocations during `make`.
    reset_counts();
    COUNTING.store(true, Ordering::SeqCst);
    let mut stretch = make(48_000);
    COUNTING.store(false, Ordering::SeqCst);

    let create_rust = RUST_ALLOCS.load(Ordering::SeqCst);
    let create_c = C_ALLOCS.load(Ordering::SeqCst);
    assert!(create_rust > 0, "Rust allocator hook did not observe `make()`");
    #[cfg(any(all(target_os = "linux", target_env = "gnu"), target_os = "macos"))]
    assert!(create_c > 0, "C/C++ malloc hook did not observe Bungee setup allocations");

    let hop = stretch.hop();
    let reach = stretch.reach();
    let mut material: Vec<Frame> = vec![SILENCE; 2 * reach];
    let mut out: Vec<Frame> = vec![SILENCE; hop];

    // Fill material with a non-trivial signal.
    for (i, frame) in material.iter_mut().enumerate() {
        let t = i as f32 / 48_000.0;
        let v = (2.0 * std::f32::consts::PI * 220.0 * t).sin() * 0.5;
        *frame = [v, v * 0.8];
    }

    // Now play across tempo changes, resets, extremes, and silence: zero allocations allowed.
    reset_counts();
    COUNTING.store(true, Ordering::SeqCst);

    let _ = stretch.hop();
    let _ = stretch.reach();
    let _ = stretch.behind();
    let _ = stretch.lead();

    stretch.begin();
    let tempos = [0.0, 0.84, 0.96, 1.0, 1.04, 1.16, 2.0];
    for &ratio in &tempos {
        let moved = (hop as f64 * ratio).round() as usize;
        for _ in 0..40 {
            stretch.grain(&material, moved, &mut out);
        }
    }

    // Second reset and silence pass.
    stretch.begin();
    material.fill(SILENCE);
    for _ in 0..20 {
        stretch.grain(&material, hop, &mut out);
    }

    COUNTING.store(false, Ordering::SeqCst);

    let play_rust = RUST_ALLOCS.load(Ordering::SeqCst);
    let play_c = C_ALLOCS.load(Ordering::SeqCst);
    assert_eq!(play_rust, 0, "Rust allocated {play_rust} times during begin()/grain()");
    assert_eq!(play_c, 0, "C/C++ allocated {play_c} times during begin()/grain()");
}
