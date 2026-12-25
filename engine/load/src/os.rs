//! What Rust can't ask of the computer. The only unsafe code of the loader.

/// Memory that a song had goes back to the computer as soon as nobody holds the song any more. Call this first in `main`: once
/// the program has a second thread, it does nothing. Gives whether it was done.
///
/// The C library of Linux gives a large piece back at once. But each time that somebody frees one, it takes this size for
/// usual, and keeps pieces of this size from then on. A song consists of thousands of them, and each song is decoded on
/// another thread, which has its own store. So without this, up to three songs of the past stay in memory. Saying the
/// size once ends the guessing. A Mac gives them back by itself.
pub fn give_songs_back() -> bool {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        /// A little less than the pieces of a [`deck_core::Track`]. It is also what the library starts with.
        const LARGE: libc::c_int = 128 * 1024;
        let is_alone = std::fs::read_dir("/proc/self/task").is_ok_and(|threads| threads.count() == 1);
        // SAFETY: the C library reads this number without a lock whenever somebody asks for memory, so its manual only allows
        // this while no other thread does (`mallopt(3)`: "MT-Unsafe init"). This thread is the only one, so nobody can start
        // another one meanwhile either.
        is_alone && unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, LARGE) } == 1
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    true
}
