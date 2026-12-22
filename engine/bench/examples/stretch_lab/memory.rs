//! Counts what a grain machine reserves and frees, also inside a library written in C++. The counter of the bench only
//! sees Rust. On Linux this file takes the place of `malloc` and its family for the whole program. Elsewhere only the
//! counter of the bench is left, and [`SEES_ALL`] says so.

pub const SEES_ALL: bool = cfg!(all(target_os = "linux", target_env = "gnu"));

/// Says whether `work` reserved or freed memory: 0 if not. Only Rust is seen here, so there is no exact number.
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn count(work: impl FnOnce()) -> u64 {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    u64::from(catch_unwind(AssertUnwindSafe(|| deck_bench::guard::forbid(work))).is_err())
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub use family::count;

#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod family {
    use std::cell::Cell;
    use std::ffi::{c_int, c_void};

    thread_local! {
        static COUNT: Cell<u64> = const { Cell::new(0) };
    }

    /// How many times this thread reserved or freed memory during `work`.
    pub fn count(work: impl FnOnce()) -> u64 {
        let before = COUNT.with(Cell::get);
        work();
        COUNT.with(Cell::get) - before
    }

    unsafe extern "C" {
        fn __libc_malloc(size: usize) -> *mut c_void;
        fn __libc_calloc(count: usize, size: usize) -> *mut c_void;
        fn __libc_realloc(old: *mut c_void, size: usize) -> *mut c_void;
        fn __libc_memalign(align: usize, size: usize) -> *mut c_void;
        fn __libc_free(old: *mut c_void);
    }

    fn note() {
        let _ = COUNT.try_with(|count| count.set(count.get() + 1));
    }

    // SAFETY, for all of them: they pass everything on to the C library, which keeps the promises of these names. The
    // counter is a plain number in the memory of the thread, so counting reserves nothing.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
        note();
        unsafe { __libc_malloc(size) }
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn calloc(count: usize, size: usize) -> *mut c_void {
        note();
        unsafe { __libc_calloc(count, size) }
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn realloc(old: *mut c_void, size: usize) -> *mut c_void {
        note();
        unsafe { __libc_realloc(old, size) }
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn aligned_alloc(align: usize, size: usize) -> *mut c_void {
        note();
        unsafe { __libc_memalign(align, size) }
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn memalign(align: usize, size: usize) -> *mut c_void {
        note();
        unsafe { __libc_memalign(align, size) }
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn posix_memalign(out: *mut *mut c_void, align: usize, size: usize) -> c_int {
        const NO_MEMORY: c_int = 12;
        note();
        let made = unsafe { __libc_memalign(align, size) };
        if made.is_null() && size > 0 {
            return NO_MEMORY;
        }
        unsafe { *out = made };
        0
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn free(old: *mut c_void) {
        // Freeing nothing is allowed, and costs nothing.
        if !old.is_null() {
            note();
        }
        unsafe { __libc_free(old) }
    }
}
