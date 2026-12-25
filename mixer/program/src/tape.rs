//! Keeps what came in and what went out in files, so that a test can look at every number. A thread of its own writes them.

use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};

/// How many entries may wait for the disk. More than ten seconds of blocks.
const WAITING: usize = 4096;

/// One file. Each entry is four whole numbers of 64 bits and then the sound, as floats of 32 bits.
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
        if self.to.try_send(entry).is_err() {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
}
