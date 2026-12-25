//! Reads the cover out of a music file, as square pictures of the sizes that are asked for.
//!
//! Nobody can trust the file: anyone can make one that claims anything. So only a cover of up to [`MOST_BYTES`] and
//! [`MOST_PIXELS`] on a side is unpacked, only JPEG and PNG, and never with more than about 200 MB of memory. Everything
//! else, and everything that is broken, is no cover. Nothing here ends the program or writes anything.
//!
//! ```no_run
//! let file = "Song.flac".as_ref();
//! // Two squares, for a page and for a row of a list.
//! if let Some(squares) = decks_cover::read(file, &[640, 96]) {
//!     let (page, row) = (&squares[0], &squares[1]);
//!     assert_eq!(page.rgba.len(), 4 * page.side * page.side);
//!     assert!(row.side <= 96);
//! }
//! ```
#![forbid(unsafe_code)]

mod find;
mod shrink;
mod unpack;

pub use find::packed;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

/// A packed cover is never larger than this.
pub const MOST_BYTES: usize = 16 << 20;
/// Nor is a side of it, in pixels.
pub const MOST_PIXELS: usize = 6000;

/// A square picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Square {
    pub side: usize,
    /// Red, green, blue and how much covers what is behind it, for each pixel, row after row.
    pub rgba: Vec<u8>,
}

/// The cover of a music file: MP3, AAC, FLAC, WAV, AIFF or M4A. One square for each of `sides`, in the same order, with at
/// most that many pixels on a side. A picture that isn't square is cut to its middle. A smaller one keeps its size.
///
/// The front cover counts. When there is none, the first picture.
///
/// `None`: no cover, or none that can be shown, or the file can't be read.
pub fn read(file: &Path, sides: &[usize]) -> Option<Vec<Square>> {
    squares(&packed(file)?, sides)
}

/// The same from the bytes of a JPEG or PNG.
pub fn squares(picture: &[u8], sides: &[usize]) -> Option<Vec<Square>> {
    // A mistake in the code that unpacks must cost no more than the cover.
    catch_unwind(AssertUnwindSafe(|| unpack::squares(picture, sides))).ok()?
}
