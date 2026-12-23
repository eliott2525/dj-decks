//! Libraries that we make up, for tests and measurements. Each name in them is invented.

use library_types::Library;

/// A library of this many songs. The same seed gives the same one.
pub fn library(seed: u64, songs: usize) -> Library {
    let _ = (seed, songs);
    unimplemented!()
}

/// The same library after a normal day of work: a few songs more, a few gone, new grids, corrections and a changed
/// playlist. `number` is one higher.
pub fn next_day(library: &Library, seed: u64) -> Library {
    let _ = (library, seed);
    unimplemented!()
}
