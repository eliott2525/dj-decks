//! The volumes of [`deck_core::blend`] for any length, for a deck that may not reserve memory while it plays.
//!
//! A blend lasts half the loop when the loop is short (rule 31), so its length isn't known before the press. Another
//! thread calculates the table, and the deck waits for it. The real deck can't do that, but this one may be slow.

use deck_core::blend;
use std::collections::HashMap;
use std::sync::{Condvar, LazyLock, Mutex};

type Table = &'static [[f32; 2]];

#[derive(Default)]
struct Shelf {
    /// Kept for ever: there are only a few thousand lengths.
    made: HashMap<usize, Table>,
    wanted: Option<usize>,
}

static SHELF: LazyLock<(Mutex<Shelf>, Condvar)> = LazyLock::new(|| {
    std::thread::spawn(make);
    Default::default()
});

fn make() {
    let (shelf, changed) = &*SHELF;
    let mut open = shelf.lock().unwrap();
    loop {
        if let Some(frames) = open.wanted.take() {
            open.made.insert(frames, Box::leak(blend(frames)));
            changed.notify_all();
        }
        open = changed.wait(open).unwrap();
    }
}

/// Starts the other thread. Call it before the deck plays.
pub fn prepare() {
    LazyLock::force(&SHELF);
}

/// The volumes of the old and the new lap, for each frame of a blend.
pub fn volumes(frames: usize) -> Table {
    let (shelf, changed) = &*SHELF;
    let mut open = shelf.lock().unwrap();
    loop {
        if let Some(table) = open.made.get(&frames) {
            return table;
        }
        // Another deck may have taken the place of this wish, so it is made again each time.
        open.wanted = Some(frames);
        changed.notify_all();
        open = changed.wait(open).unwrap();
    }
}
