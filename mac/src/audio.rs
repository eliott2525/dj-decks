// Feed Web Audio the same frames, on the same timeline, that the library analysed.
// Only the catalog can resolve an id to a file. Never accept a path from the page.
use base64::prelude::*;
use deck_decode::Decoding;
use serde_json::{Value, json};
use std::ops::RangeInclusive;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

// Include the file identity and change time on either side of verification and
// opening, so a replacement in the worker queue never plays under the old grid.
#[derive(PartialEq, Debug)]
pub struct Source {
    pub path: PathBuf,
    stamp: (u64, u64, u64, i64, i64),
    /// When something was last written into it. A new tag in the Finder changes the stamp, and not this.
    written: (i64, i64),
}

impl Source {
    pub fn snapshot(path: &Path) -> Option<Self> {
        let m = path.metadata().ok()?;
        m.is_file().then(|| Self {
            path: path.into(),
            stamp: (m.dev(), m.ino(), m.len(), m.ctime(), m.ctime_nsec()),
            written: (m.mtime(), m.mtime_nsec()),
        })
    }

    /// Whether this same file has other content now. One that was deleted, or replaced by another file, is still read to
    /// its end.
    pub fn rewritten(&self) -> bool {
        let (dev, ino, len, ..) = self.stamp;
        Self::snapshot(&self.path).is_some_and(|now| {
            (now.stamp.0, now.stamp.1) == (dev, ino) && (now.stamp.2, now.written) != (len, self.written)
        })
    }

    fn check(&self) -> Result<(), String> {
        if Self::snapshot(&self.path).as_ref() == Some(self) {
            Ok(())
        } else {
            Err("This track changed. Rescan its folder before playing.".into())
        }
    }
}

/// Opens the file that the library has checked. It must still be the same one afterwards.
pub fn open(source: &Source, rates: RangeInclusive<u32>) -> Result<Decoding, String> {
    source.check()?;
    let audio = deck_decode::open(&source.path).map_err(|why| why.to_string())?;
    source.check()?;
    if !rates.contains(&audio.track.rate()) {
        let (low, high) = (rates.start() / 1000, rates.end() / 1000);
        return Err(format!("Only sample rates from {low} to {high} kHz can be played."));
    }
    // The decoder keeps the track in memory. Don't retain a multi-hour set.
    if audio.track.expected_len().is_some_and(|frames| frames > 1 << 27) {
        return Err("This file is too long to hold in memory.".into());
    }
    Ok(audio)
}

#[derive(Default)]
pub struct Preview {
    stream: Option<(u64, Decoding)>,
}

impl Preview {
    pub fn close(&mut self) {
        self.stream = None;
    }

    pub fn open(&mut self, token: u64, source: &Source) -> Result<Value, String> {
        self.close();
        let audio = open(source, 8000..=96000)?;
        let rate = audio.track.rate();
        self.stream = Some((token, audio));
        Ok(json!({"rate": rate}))
    }

    pub fn read(&self, token: u64, active: &AtomicU64, args: &Value) -> Result<Value, String> {
        let (_, audio) = self.stream.as_ref().filter(|(id, _)| *id == token).ok_or("Preview stopped.")?;
        let first = args["first"].as_u64().filter(|n| *n < 1 << 30).ok_or("Invalid preview position.")?;
        let count = args["count"].as_u64().filter(|n| (1..=96000).contains(n)).ok_or("Invalid preview length.")?;
        let track = &audio.track;
        let asked = Instant::now();
        while track.decoded() < first + count && track.len().is_none() {
            if active.load(Ordering::Acquire) != token {
                return Err("Preview stopped.".into());
            }
            // The page asks again, if this is still the place that it wants.
            if asked.elapsed() > Duration::from_millis(50) {
                return Ok(json!({"later": true}));
            }
            std::thread::park_timeout(Duration::from_millis(6));
        }
        let end = track.len().unwrap_or(first + count).min(first + count);
        let mut frames = vec![[0.0, 0.0]; end.saturating_sub(first) as usize];
        track.read(first as i64, &mut frames);
        let bytes: Vec<u8> = frames.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
        Ok(json!({"data": BASE64_STANDARD.encode(bytes), "last": track.len() == Some(end)}))
    }
}

#[cfg(test)]
#[path = "audio_tests.rs"]
mod tests;
