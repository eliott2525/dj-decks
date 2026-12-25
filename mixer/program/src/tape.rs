//! Keeps what came in, what went out and what the mixer had noticed in files, so that a test can look at every number and
//! play the evening again. A thread of its own writes them.
//!
//! | File | Each entry |
//! |---|---|
//! | `a`, `b` | connection, number of the first frame, count, when it was there. Then the sound, left and right |
//! | `out` | number of the block, when the card got it, count, 1 when the mixer could be heard. Then four numbers a frame |
//! | `desk` | number of the block, when it was begun, 8, [`flags`]. Then [`Noticed`], 8 whole numbers |
//! | `turns` | number of the block, place in `Control::ALL`, 0, the bits of the value as a float of 32 bits. No more |
//!
//! All heads are four whole numbers of 64 bits, and the sound is made of floats of 32 bits. The smallest byte comes first.
//! In `desk` the count is the number of whole numbers that follow. The turns of a block are written before its `desk`.
//!
//! An entry of `a` or `b` with the count 0 is no piece. In place of the number of a frame it has [`ENDS`] when the connection
//! is over, [`LOST`] when the piece after it was thrown away because there was no room, or [`BEGINS`] and the rate of the
//! player when a connection begins. With them everything that the mixer has heard can be done again: `sets replay` does it.

use crate::desk::Made;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};

/// How many entries may wait for the disk. More than ten seconds of blocks.
const WAITING: usize = 4096;

/// How many whole numbers follow the head of a `desk`.
pub const NOTICED: usize = 8;

/// What the last look had found: of each player the frames that had arrived and the first one of its newest stream, then how
/// many frames each one has lost for want of room, and two zeros.
pub type Noticed = [u64; NOTICED];

/// In the flags of a block: the driver had said since the last open one that the card was gone.
pub const GONE: u64 = 8;

/// In `a` and `b`, with the count 0: the connection is over.
pub const ENDS: u64 = 0;
/// The reserve had no room for the next piece in the file, so the mixer never got it.
pub const LOST: u64 = 1;
/// A connection begins. The rate of the player is added.
pub const BEGINS: u64 = 1 << 32;

/// What happened in a block, as one number. [`GONE`] can be added.
pub fn flags(made: Made) -> u64 {
    u64::from(made.open) | u64::from(made.first) << 1 | u64::from(made.stale) << 2
}

/// The other way round.
pub fn made(flags: u64) -> Made {
    Made { open: flags & 1 != 0, first: flags & 2 != 0, stale: flags & 4 != 0 }
}

/// One file.
#[derive(Debug, Clone)]
pub struct Tape {
    to: SyncSender<Vec<u8>>,
    lost: Arc<AtomicU64>,
}

impl Tape {
    /// `lost` counts what isn't in the file.
    pub fn start(path: &Path, lost: Arc<AtomicU64>) -> std::io::Result<Tape> {
        let mut file = File::options().write(true).create_new(true).open(path)?;
        let (to, from) = sync_channel::<Vec<u8>>(WAITING);
        let failed = Arc::clone(&lost);
        std::thread::spawn(move || {
            // Entry by entry, so that everything until a crash is there.
            for entry in from {
                if file.write_all(&entry).is_err() {
                    failed.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
        Ok(Tape { to, lost })
    }

    /// Never waits for the disk.
    pub fn write<'a>(&self, head: [u64; 4], sound: impl IntoIterator<Item = &'a f32>) {
        let mut entry: Vec<u8> = head.iter().flat_map(|x| x.to_le_bytes()).collect();
        entry.extend(sound.into_iter().flat_map(|x| x.to_le_bytes()));
        self.send(entry);
    }

    /// The same for whole numbers.
    pub fn numbers(&self, head: [u64; 4], more: &[u64]) {
        self.send(head.iter().chain(more).flat_map(|x| x.to_le_bytes()).collect());
    }

    fn send(&self, entry: Vec<u8>) {
        if self.to.try_send(entry).is_err() {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
}
