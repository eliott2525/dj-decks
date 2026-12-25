//! What two players say to each other when one of them has the stick.
//!
//! The one with the stick is the [`Host`]. The other one is the [`Guest`]: it asks, and the host answers, one question
//! after the other. Every question is about reading. There is none that writes, renames or deletes, so a guest can't
//! change a stick, whatever it sends.
//!
//! The two are joined by a *line*: a pair of sockets that somebody hands to them. Nobody listens on a port here, and
//! nobody looks for another player. Whoever makes the line can be a test, or one day a real cable.
//!
//! A line can go in two ways, and both are normal:
//!
//! - It is **closed**. Both sides hear so at once.
//! - It goes **silent**. That is what a cable does when it is pulled out: nothing comes any more, and nobody says why.
//!   The guest waits for [`PATIENCE`] and then gives the line up.
//!
//! After that, a guest needs a new line ([`Guest::plug`]). It never goes on with an old one, because nobody knows which
//! half of an answer is still in it.
#![forbid(unsafe_code)]

mod guest;
mod host;
mod words;

pub use guest::{Guest, PATIENCE, Problem, WHOLE};
pub use host::{Host, Shelf};
pub use words::{Answer, Ask, Here, MOST_FILES, No, PIECE, VERSION, What, Which, is_plain};
