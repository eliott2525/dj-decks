//! What this program uses now, as Linux tells it. Other systems don't have `/proc`, and there nothing is checked.

use std::fs;
use std::time::{Duration, Instant};

/// The memory that is really used, in MB.
pub fn memory_mb() -> Option<f64> {
    let text = fs::read_to_string("/proc/self/status").ok()?;
    let line = text.lines().find_map(|line| line.strip_prefix("VmRSS:"))?;
    line.trim().split(' ').next()?.parse::<f64>().ok().map(|kb| kb / 1024.0)
}

/// Files that are open.
pub fn files() -> Option<usize> {
    fs::read_dir("/proc/self/fd").ok().map(Iterator::count)
}

/// Threads of the decoder.
pub fn decoders() -> Option<usize> {
    let threads = fs::read_dir("/proc/self/task").ok()?;
    let name = |thread: fs::DirEntry| fs::read_to_string(thread.path().join("comm")).ok();
    Some(threads.flatten().filter_map(name).filter(|name| name.trim() == "deck-decode").count())
}

/// Waits until this is true. `false` when it takes too long.
pub fn until(longest: Duration, mut done: impl FnMut() -> bool) -> bool {
    let begin = Instant::now();
    while !done() {
        if begin.elapsed() > longest {
            return false;
        }
        std::thread::sleep(Duration::from_micros(200));
    }
    true
}
