use crate::{Frame, SILENCE};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// Frames in one piece of a track. Pieces become readable one at a time.
pub const CHUNK: usize = 1 << 14;

/// The longest track we accept: more than 6 hours at 44.1 kHz.
pub const MAX_FRAMES: u64 = 1 << 30;

/// A number in a track is never larger than this. Full volume is 1.0, and some files go a little over.
pub const LOUDEST: f32 = 8.0;

/// A track in memory. One [`TrackWriter`] fills it from start to end while the deck reads it.
///
/// Reading never waits and never reserves memory.
#[derive(Debug)]
pub struct Track {
    rate: u32,
    expected: Option<u64>,
    chunks: Box<[OnceLock<Arc<[Frame]>>]>,
    decoded: AtomicU64,
    len: OnceLock<u64>,
}

impl Track {
    /// An empty track, and the writer that fills it. `rate` is the file's sample rate, at least 1.
    /// `expected` is the length the file announces, in frames. It is only for the screen, because files can lie.
    pub fn new(rate: u32, expected: Option<u64>) -> (TrackWriter, Arc<Track>) {
        let track = Arc::new(Track {
            rate: rate.max(1),
            expected,
            chunks: (0..MAX_FRAMES as usize / CHUNK).map(|_| OnceLock::new()).collect(),
            decoded: AtomicU64::new(0),
            len: OnceLock::new(),
        });
        (TrackWriter { track: track.clone(), partial: Vec::with_capacity(CHUNK) }, track)
    }

    /// A track that is ready from the start. Anything past [`MAX_FRAMES`] is cut.
    pub fn from_frames(rate: u32, frames: &[Frame]) -> Arc<Track> {
        let (mut writer, track) = Track::new(rate, Some(frames.len() as u64));
        // Too long is the only possible error, and cutting is what we promise.
        let _ = writer.push(frames);
        writer.finish();
        track
    }

    /// A long track that repeats the same piece `times` times, and holds that piece in memory only once.
    /// `piece` is cut to a whole number of [`CHUNK`]s, and the track to [`MAX_FRAMES`]. For tests.
    pub fn repeating(rate: u32, piece: &[Frame], times: usize) -> Arc<Track> {
        let (writer, track) = Track::new(rate, None);
        let shared: Vec<Arc<[Frame]>> = piece.as_chunks::<CHUNK>().0.iter().map(|c| clean(c)).collect();
        let mut decoded = 0;
        let times = if shared.is_empty() { 0 } else { times };
        for (slot, chunk) in track.chunks.iter().zip((0..times).flat_map(|_| &shared)) {
            let _ = slot.set(chunk.clone());
            decoded += CHUNK as u64;
        }
        track.decoded.store(decoded, Ordering::Release);
        writer.finish();
        track
    }

    /// The file's sample rate.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// How many frames can be read so far.
    pub fn decoded(&self) -> u64 {
        self.decoded.load(Ordering::Acquire)
    }

    /// The length in frames. `None` while the file is still being decoded, because the end isn't known yet.
    pub fn len(&self) -> Option<u64> {
        self.len.get().copied()
    }

    /// Whether the track is finished and has no sound at all.
    pub fn is_empty(&self) -> bool {
        self.len() == Some(0)
    }

    /// The length to draw on the screen: the real one, or the one the file announced.
    pub fn expected_len(&self) -> Option<u64> {
        self.len().or(self.expected)
    }

    /// Copies the frames `first`, `first + 1`, ... into `out`, and returns how many were **missing**:
    /// inside the track, but not decoded yet. Missing frames are silent. Frames before the start and after the end
    /// are silent too, and are not missing.
    pub fn read(&self, first: i64, out: &mut [Frame]) -> usize {
        // The length first: if the track finishes in between, we call a frame missing at worst, never the opposite.
        let len = self.len();
        let mut missing = 0;
        let mut place = first;
        let mut rest = out;
        while !rest.is_empty() {
            let (now, later) = if place < 0 {
                let silent = usize::try_from(place.unsigned_abs()).unwrap_or(usize::MAX).min(rest.len());
                let (now, later) = rest.split_at_mut(silent);
                now.fill(SILENCE);
                (now.len(), later)
            } else {
                let offset = place as usize % CHUNK;
                let (now, later) = rest.split_at_mut((CHUNK - offset).min(rest.len()));
                let chunk = self.chunks.get(place as usize / CHUNK).and_then(OnceLock::get);
                let ready = chunk.and_then(|c| c.get(offset..)).unwrap_or(&[]);
                let copied = ready.len().min(now.len());
                for (to, from) in now.iter_mut().zip(ready) {
                    *to = *from;
                }
                for (i, to) in now.iter_mut().enumerate().skip(copied) {
                    *to = SILENCE;
                    let at = (place as u64).saturating_add(i as u64);
                    missing += usize::from(at < len.unwrap_or(MAX_FRAMES));
                }
                (now.len(), later)
            };
            place = place.saturating_add(now as i64);
            rest = later;
        }
        missing
    }
}

/// Fills a [`Track`] from start to end, on the decoder's thread. Dropping it finishes the track.
#[derive(Debug)]
pub struct TrackWriter {
    track: Arc<Track>,
    partial: Vec<Frame>,
}

/// The file is longer than [`MAX_FRAMES`]. What fitted is in the track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLong;

impl std::fmt::Display for TooLong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the track is longer than {MAX_FRAMES} frames")
    }
}

impl std::error::Error for TooLong {}

impl TrackWriter {
    /// Adds frames at the end. They become readable one [`CHUNK`] at a time.
    /// Numbers that aren't finite become 0, and numbers over [`LOUDEST`] are limited. Everything else is kept bit for bit.
    pub fn push(&mut self, mut frames: &[Frame]) -> Result<(), TooLong> {
        while !frames.is_empty() {
            if self.track.decoded() + self.partial.len() as u64 >= MAX_FRAMES {
                return Err(TooLong);
            }
            let (now, later) = frames.split_at((CHUNK - self.partial.len()).min(frames.len()));
            self.partial.extend_from_slice(now);
            frames = later;
            if self.partial.len() == CHUNK {
                self.publish();
            }
        }
        Ok(())
    }

    /// Whether someone still holds the track. When nobody does, the decoder can stop.
    pub fn wanted(&self) -> bool {
        Arc::strong_count(&self.track) > 1
    }

    /// Makes the last frames readable and fixes the length.
    pub fn finish(self) {}

    fn publish(&mut self) {
        let at = self.track.decoded();
        if let Some(slot) = self.track.chunks.get(at as usize / CHUNK) {
            let _ = slot.set(clean(&self.partial));
            self.track.decoded.store(at + self.partial.len() as u64, Ordering::Release);
        }
        self.partial.clear();
    }
}

impl Drop for TrackWriter {
    fn drop(&mut self) {
        if !self.partial.is_empty() {
            self.publish();
        }
        let _ = self.track.len.set(self.track.decoded());
    }
}

/// Bad numbers stop here, so the code that makes sound never meets one.
fn clean(frames: &[Frame]) -> Arc<[Frame]> {
    frames.iter().map(|f| f.map(|n| if n.is_finite() { n.clamp(-LOUDEST, LOUDEST) } else { 0.0 })).collect()
}
