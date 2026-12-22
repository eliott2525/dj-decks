//! Thin, isolated FFI border to `cpp/shim.cpp`. All `unsafe` in this crate stays here.

use std::ffi::c_int;
use std::ptr::NonNull;

use deck_core::Frame;

#[repr(C)]
struct BungeeHandle {
    _opaque: [u8; 0],
}

unsafe extern "C" {
    fn bungee_shim_create(sample_rate: c_int, channels: c_int, log2_hop_adjust: c_int) -> *mut BungeeHandle;
    fn bungee_shim_destroy(handle: *mut BungeeHandle);
    fn bungee_shim_hop(handle: *const BungeeHandle) -> c_int;
    fn bungee_shim_reach(handle: *const BungeeHandle) -> c_int;
    fn bungee_shim_reset(handle: *mut BungeeHandle);
    fn bungee_shim_grain(
        handle: *mut BungeeHandle,
        input_planar: *const f32,
        input_stride: isize,
        position: f64,
        speed: f64,
        reset: c_int,
        out_interleaved: *mut f32,
        out_frames: c_int,
    ) -> c_int;
}

/// Owned handle to a C++ `BungeeHandle` (stereo `Bungee::Stretcher<Bungee::Basic>`).
pub(crate) struct RawStretcher {
    ptr: NonNull<BungeeHandle>,
    hop: usize,
    reach: usize,
}

// SAFETY: `BungeeHandle` owns all of its state exclusively with no thread-local or
// mutable global state, and every mutating operation requires `&mut self`.
unsafe impl Send for RawStretcher {}

impl RawStretcher {
    pub(crate) fn new(sample_rate: i32, log2_hop_adjust: i32) -> Option<Self> {
        // SAFETY: `bungee_shim_create` is `noexcept`, validates its arguments, and
        // returns either a valid heap-allocated handle or null.
        let raw = unsafe { bungee_shim_create(sample_rate, 2, log2_hop_adjust) };
        let ptr = NonNull::new(raw)?;

        // SAFETY: `ptr` is non-null and points to a live `BungeeHandle` created above.
        let hop = unsafe { bungee_shim_hop(ptr.as_ptr()) };
        // SAFETY: `ptr` is non-null and points to a live `BungeeHandle` created above.
        let reach = unsafe { bungee_shim_reach(ptr.as_ptr()) };

        if hop <= 0 || reach <= 0 {
            // SAFETY: `ptr` was returned by `bungee_shim_create` and has not been freed.
            unsafe { bungee_shim_destroy(ptr.as_ptr()) };
            return None;
        }

        Some(Self { ptr, hop: hop as usize, reach: reach as usize })
    }

    pub(crate) fn hop(&self) -> usize {
        self.hop
    }

    pub(crate) fn reach(&self) -> usize {
        self.reach
    }

    pub(crate) fn reset(&mut self) {
        // SAFETY: `self.ptr` is live and uniquely borrowed via `&mut self`;
        // `bungee_shim_reset` is `noexcept` and never allocates.
        unsafe { bungee_shim_reset(self.ptr.as_ptr()) };
    }

    /// Runs one stereo grain. `planar` must hold `2 * stride` floats with `stride >= 2 * reach`,
    /// and `out` must hold at least `hop` frames.
    pub(crate) fn grain(
        &mut self,
        planar: &[f32],
        stride: usize,
        position: f64,
        speed: f64,
        reset: bool,
        out: &mut [Frame],
    ) -> bool {
        let needed_in = stride.saturating_mul(2);
        if stride < 2 * self.reach || planar.len() < needed_in || out.len() < self.hop {
            return false;
        }
        let Ok(stride_isize) = isize::try_from(stride) else {
            return false;
        };
        let Ok(out_frames) = c_int::try_from(self.hop) else {
            return false;
        };

        // SAFETY: `self.ptr` is live and uniquely borrowed. `planar` has at least `2 * stride`
        // readable floats (`stride >= 2 * reach`). `Frame` is `[f32; 2]`, so `out.as_mut_ptr().cast::<f32>()`
        // points to `2 * out.len() >= 2 * hop` writable floats. `bungee_shim_grain` is `noexcept`.
        let ok = unsafe {
            bungee_shim_grain(
                self.ptr.as_ptr(),
                planar.as_ptr(),
                stride_isize,
                position,
                speed,
                c_int::from(reset),
                out.as_mut_ptr().cast::<f32>(),
                out_frames,
            )
        };
        ok != 0
    }
}

impl Drop for RawStretcher {
    fn drop(&mut self) {
        // SAFETY: `self.ptr` was allocated by `bungee_shim_create` and is freed exactly once here.
        unsafe { bungee_shim_destroy(self.ptr.as_ptr()) };
    }
}
