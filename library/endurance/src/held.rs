//! Counts the memory that the Rust parts of the program hold: the deck, the decoder, the library and this test. What Linux
//! says about the whole program goes up and down by 50 MB, because memory that is free isn't always given back at once.
//! Here a leak of a few bytes for each song can be seen.
//!
//! SQLite is written in C and takes its memory elsewhere, so [`crate::look::memory_mb`] still has to watch it.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;

#[global_allocator]
static MEMORY: Counting = Counting;

static HELD: AtomicUsize = AtomicUsize::new(0);

/// In MB, at this moment.
pub fn mb() -> f64 {
    HELD.load(Ordering::Relaxed) as f64 / f64::from(1 << 20)
}

// SAFETY: Each call goes to `System` as it came. The only thing beside it is a number that is never used to find memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: The caller keeps the rules of `alloc`, and they are the same here.
        let place = unsafe { System.alloc(layout) };
        if !place.is_null() {
            HELD.fetch_add(layout.size(), Ordering::Relaxed);
        }
        place
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: As in `alloc`.
        let place = unsafe { System.alloc_zeroed(layout) };
        if !place.is_null() {
            HELD.fetch_add(layout.size(), Ordering::Relaxed);
        }
        place
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        // SAFETY: `place` came from `System` with this layout, because all memory does.
        unsafe { System.dealloc(place, layout) };
        HELD.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, place: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: As in `dealloc`, and the caller keeps the rules for `size`.
        let new = unsafe { System.realloc(place, layout, size) };
        if !new.is_null() {
            HELD.fetch_add(size, Ordering::Relaxed);
            HELD.fetch_sub(layout.size(), Ordering::Relaxed);
        }
        new
    }
}
