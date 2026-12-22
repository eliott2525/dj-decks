//! Thin `extern "C"` border to the Signalsmith Stretch C++ shim.
//!
//! All `unsafe` code in this crate lives in this module. Every handle owns a unique C++
//! `SignalsmithHandle` allocated by `signalsmith_create` and freed on `Drop`.

#![allow(unsafe_code)]

use std::ffi::{c_double, c_float, c_int};
use std::ptr::NonNull;

use deck_core::Frame;

#[repr(C)]
struct SignalsmithHandle {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn signalsmith_create(
        block_samples: c_int,
        interval_samples: c_int,
        split_computation: c_int,
    ) -> *mut SignalsmithHandle;
    fn signalsmith_destroy(handle: *mut SignalsmithHandle);
    fn signalsmith_block_samples(handle: *const SignalsmithHandle) -> c_int;
    fn signalsmith_interval_samples(handle: *const SignalsmithHandle) -> c_int;
    fn signalsmith_input_latency(handle: *const SignalsmithHandle) -> c_int;
    fn signalsmith_output_latency(handle: *const SignalsmithHandle) -> c_int;
    fn signalsmith_seek_length(handle: *const SignalsmithHandle) -> c_int;
    fn signalsmith_reset(handle: *mut SignalsmithHandle);
    fn signalsmith_seek_and_process(
        handle: *mut SignalsmithHandle,
        seek_frames: *const c_float,
        seek_count: c_int,
        playback_rate: c_double,
        out_frames: *mut c_float,
        out_count: c_int,
    );
    fn signalsmith_feed_and_process(
        handle: *mut SignalsmithHandle,
        in_frames: *const c_float,
        in_count: c_int,
        out_frames: *mut c_float,
        out_count: c_int,
    );
}

pub(crate) struct Handle {
    ptr: NonNull<SignalsmithHandle>,
}

// SAFETY: `SignalsmithHandle` holds no thread-local or global state; each instance is owned exclusively
// by one `Handle` and mutated only through `&mut self`.
unsafe impl Send for Handle {}

impl Handle {
    pub(crate) fn new(block_samples: usize, interval_samples: usize, split_computation: bool) -> Option<Self> {
        let block = c_int::try_from(block_samples).ok()?;
        let interval = c_int::try_from(interval_samples).ok()?;
        let split = c_int::from(split_computation);
        // SAFETY: `signalsmith_create` validates arguments, catches all C++ exceptions, and returns NULL on error.
        let raw = unsafe { signalsmith_create(block, interval, split) };
        NonNull::new(raw).map(|ptr| Self { ptr })
    }

    pub(crate) fn block_samples(&self) -> usize {
        // SAFETY: `self.ptr` is a live handle created by `signalsmith_create`.
        let v = unsafe { signalsmith_block_samples(self.ptr.as_ptr()) };
        usize::try_from(v).unwrap_or(0)
    }

    pub(crate) fn interval_samples(&self) -> usize {
        // SAFETY: `self.ptr` is a live handle created by `signalsmith_create`.
        let v = unsafe { signalsmith_interval_samples(self.ptr.as_ptr()) };
        usize::try_from(v).unwrap_or(0)
    }

    pub(crate) fn input_latency(&self) -> usize {
        // SAFETY: `self.ptr` is a live handle created by `signalsmith_create`.
        let v = unsafe { signalsmith_input_latency(self.ptr.as_ptr()) };
        usize::try_from(v).unwrap_or(0)
    }

    pub(crate) fn output_latency(&self) -> usize {
        // SAFETY: `self.ptr` is a live handle created by `signalsmith_create`.
        let v = unsafe { signalsmith_output_latency(self.ptr.as_ptr()) };
        usize::try_from(v).unwrap_or(0)
    }

    pub(crate) fn seek_length(&self) -> usize {
        // SAFETY: `self.ptr` is a live handle created by `signalsmith_create`.
        let v = unsafe { signalsmith_seek_length(self.ptr.as_ptr()) };
        usize::try_from(v).unwrap_or(0)
    }

    pub(crate) fn reset(&mut self) {
        // SAFETY: `self.ptr` is a live handle and `&mut self` guarantees exclusive access.
        unsafe { signalsmith_reset(self.ptr.as_ptr()) };
    }

    pub(crate) fn seek_and_process(&mut self, seek_frames: &[Frame], playback_rate: f64, out_frames: &mut [Frame]) {
        let Ok(seek_count) = c_int::try_from(seek_frames.len()) else {
            return;
        };
        let Ok(out_count) = c_int::try_from(out_frames.len()) else {
            return;
        };
        // SAFETY: `Frame` is `[f32; 2]`, so `seek_frames` has `2 * seek_count` contiguous `f32` values and
        // `out_frames` has `2 * out_count` writable `f32` values. Both slices are non-overlapping by Rust aliasing.
        unsafe {
            signalsmith_seek_and_process(
                self.ptr.as_ptr(),
                seek_frames.as_ptr().cast::<c_float>(),
                seek_count,
                playback_rate as c_double,
                out_frames.as_mut_ptr().cast::<c_float>(),
                out_count,
            );
        }
    }

    pub(crate) fn feed_and_process(&mut self, in_frames: &[Frame], out_frames: &mut [Frame]) {
        let Ok(in_count) = c_int::try_from(in_frames.len()) else {
            return;
        };
        let Ok(out_count) = c_int::try_from(out_frames.len()) else {
            return;
        };
        let in_ptr = if in_frames.is_empty() { std::ptr::null() } else { in_frames.as_ptr().cast::<c_float>() };
        // SAFETY: `Frame` is `[f32; 2]`, so `in_frames` has `2 * in_count` readable `f32` values (or is empty) and
        // `out_frames` has `2 * out_count` writable `f32` values. Both slices are non-overlapping by Rust aliasing.
        unsafe {
            signalsmith_feed_and_process(
                self.ptr.as_ptr(),
                in_ptr,
                in_count,
                out_frames.as_mut_ptr().cast::<c_float>(),
                out_count,
            );
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: `self.ptr` was allocated by `signalsmith_create` and is freed exactly once here.
        unsafe { signalsmith_destroy(self.ptr.as_ptr()) };
    }
}
