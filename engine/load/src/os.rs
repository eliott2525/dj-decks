//! What Rust can't ask of the computer. The only unsafe code of the loader.

/// Memory that a song had goes back to the computer as soon as nobody holds the song any more.
///
/// The C library of Linux gives a large piece back at once. But each time that somebody frees one, it takes this size for
/// usual, and keeps pieces of this size from then on. A song consists of thousands of them, and each song is decoded on
/// another thread, which has its own store. So without this, up to three songs of the past stay in memory. Saying the
/// size once ends the guessing. A Mac gives them back by itself.
pub fn give_songs_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        /// A little less than the pieces of a [`deck_core::Track`]. It is also what the library starts with.
        const LARGE: libc::c_int = 128 * 1024;
        // SAFETY: it only sets a number, and it may be called at any time and from any thread.
        unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, LARGE) };
    }
}
