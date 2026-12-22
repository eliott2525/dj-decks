//! The shape of a track, to draw it.

use deck_core::{Frame, SILENCE, Track};

/// Frames in one column of a [`Shape`].
pub const COLUMN: u64 = 256;

/// Branching factor of the summary pyramid for fast range queries over long tracks.
const GROUP: usize = 16;

/// The lowest and the highest number in each piece of [`COLUMN`] frames, over both sides. It grows while the track is
/// being decoded.
#[derive(Debug, Default)]
pub struct Shape {
    columns: Vec<[f32; 2]>,
    /// Higher summary levels: level `k` groups `GROUP^(k + 1)` columns per entry.
    levels: Vec<Vec<[f32; 2]>>,
    read_frames: u64,
    partial_len: u64,
    partial: [f32; 2],
    finished: bool,
}

impl Shape {
    pub fn new() -> Shape {
        Shape::default()
    }

    /// Reads what was decoded since the last call, at most `budget` frames, and returns how many it read. The window
    /// calls it each time it draws, so a long track never makes it wait.
    pub fn update(&mut self, track: &Track, budget: u64) -> u64 {
        let decoded = track.decoded();
        let available = decoded.saturating_sub(self.read_frames);
        let to_read = available.min(budget);

        let mut remaining = to_read;
        let mut buf = [SILENCE; 256];
        while remaining > 0 {
            let step = remaining.min(buf.len() as u64) as usize;
            let _ = track.read(self.read_frames as i64, &mut buf[..step]);
            for frame in &buf[..step] {
                self.push_frame(*frame);
            }
            self.read_frames += step as u64;
            remaining -= step as u64;
        }

        if let Some(total) = track.len()
            && self.read_frames >= total
            && !self.finished
        {
            if self.partial_len > 0 {
                let col = self.partial;
                self.partial_len = 0;
                self.push_column(col);
            }
            self.finished = true;
        }

        to_read
    }

    /// The finished columns, from the start of the track. The last one may be shorter, once the track is complete.
    pub fn columns(&self) -> &[[f32; 2]] {
        &self.columns
    }

    /// The lowest and the highest number between two places, in frames. `[0.0, 0.0]` where nothing was read yet.
    /// Whole columns are used, so it can take in up to [`COLUMN`] frames more on each side.
    /// It is fast enough to be called for each point of a wide window, also when the whole track is in view.
    pub fn between(&self, from: f64, to: f64) -> [f32; 2] {
        if self.columns.is_empty() || from.is_nan() || to.is_nan() || to <= from || to <= 0.0 {
            return [0.0, 0.0];
        }

        let valid_frames =
            if self.finished { self.read_frames } else { (self.columns.len() as u64).saturating_mul(COLUMN) } as f64;
        if from >= valid_frames {
            return [0.0, 0.0];
        }

        let start = from.max(0.0);
        let end = to.min(valid_frames);
        let lo = (start / COLUMN as f64).floor() as usize;
        let hi = ((end / COLUMN as f64).ceil() as usize).min(self.columns.len());
        if lo >= hi {
            return [0.0, 0.0];
        }

        self.query_columns(lo, hi)
    }

    fn push_frame(&mut self, frame: Frame) {
        let lo = frame[0].min(frame[1]);
        let hi = frame[0].max(frame[1]);
        if self.partial_len == 0 {
            self.partial = [lo, hi];
        } else {
            self.partial[0] = self.partial[0].min(lo);
            self.partial[1] = self.partial[1].max(hi);
        }
        self.partial_len += 1;
        if self.partial_len == COLUMN {
            let col = self.partial;
            self.partial_len = 0;
            self.push_column(col);
        }
    }

    fn push_column(&mut self, col: [f32; 2]) {
        let idx = self.columns.len();
        self.columns.push(col);

        let mut parent_idx = idx / GROUP;
        let mut level = 0;
        let mut child_count = self.columns.len();
        while child_count > GROUP {
            if level == self.levels.len() {
                // First time this level is needed: summarize the existing children before updating.
                let prev = if level == 0 { &self.columns } else { &self.levels[level - 1] };
                let mut summary = Vec::with_capacity(prev.len().div_ceil(GROUP));
                for chunk in prev.chunks(GROUP) {
                    let mut acc = chunk[0];
                    for &c in &chunk[1..] {
                        acc = merge(acc, c);
                    }
                    summary.push(acc);
                }
                self.levels.push(summary);
            } else {
                let target = &mut self.levels[level];
                if parent_idx == target.len() {
                    target.push(col);
                } else {
                    target[parent_idx] = merge(target[parent_idx], col);
                }
            }
            child_count = self.levels[level].len();
            parent_idx /= GROUP;
            level += 1;
        }
    }

    fn query_columns(&self, mut lo: usize, mut hi: usize) -> [f32; 2] {
        let mut acc = self.columns[lo];
        let mut level = 0usize;

        while lo < hi {
            let slice: &[[f32; 2]] = if level == 0 { &self.columns } else { &self.levels[level - 1] };
            if hi - lo <= GROUP * 2 || level >= self.levels.len() {
                for &c in &slice[lo..hi] {
                    acc = merge(acc, c);
                }
                break;
            }

            // Peel off the unaligned prefix at this level.
            let next_aligned = lo.div_ceil(GROUP) * GROUP;
            for &c in &slice[lo..next_aligned.min(hi)] {
                acc = merge(acc, c);
            }
            // Peel off the unaligned suffix at this level.
            let prev_aligned = (hi / GROUP) * GROUP;
            if prev_aligned > next_aligned {
                for &c in &slice[prev_aligned..hi] {
                    acc = merge(acc, c);
                }
                lo = next_aligned / GROUP;
                hi = prev_aligned / GROUP;
                level += 1;
            } else {
                for &c in &slice[next_aligned.min(hi)..hi] {
                    acc = merge(acc, c);
                }
                break;
            }
        }

        acc
    }
}

#[inline]
fn merge(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0].min(b[0]), a[1].max(b[1])]
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_core::CHUNK;

    #[test]
    fn incremental_update_and_short_last_column() {
        let (mut writer, track) = Track::new(48_000, None);
        let mut shape = Shape::new();
        assert_eq!(shape.update(&track, 1000), 0);
        assert!(shape.columns().is_empty());

        // Push one chunk plus 100 extra frames.
        let mut frames = vec![[0.0, 0.0]; CHUNK + 100];
        frames[0] = [0.2, 0.4];
        frames[10] = [-0.5, 0.9];
        frames[CHUNK + 50] = [-0.25, 0.75];
        writer.push(&frames).unwrap();

        // Only CHUNK frames are published so far; read with a small budget.
        assert_eq!(shape.update(&track, 300), 300);
        assert_eq!(shape.columns().len(), 1);
        assert_eq!(shape.columns()[0], [-0.5, 0.9]);

        // Read the rest of the first chunk.
        let remaining = CHUNK as u64 - 300;
        assert_eq!(shape.update(&track, 100_000), remaining);
        assert_eq!(shape.columns().len(), CHUNK / COLUMN as usize);

        // Finish the track so the 100-frame trailing column becomes visible.
        writer.finish();
        assert_eq!(shape.update(&track, 100_000), 100);
        assert_eq!(shape.columns().len(), CHUNK / COLUMN as usize + 1);
        assert_eq!(*shape.columns().last().unwrap(), [-0.25, 0.75]);
    }

    #[test]
    fn all_positive_column_keeps_true_min() {
        let frames = vec![[0.3_f32, 0.7_f32]; COLUMN as usize];
        let track = Track::from_frames(48_000, &frames);
        let mut shape = Shape::new();
        shape.update(&track, COLUMN);
        assert_eq!(shape.columns(), &[[0.3, 0.7]]);
        assert_eq!(shape.between(0.0, COLUMN as f64), [0.3, 0.7]);
    }

    #[test]
    fn between_matches_brute_force_across_pyramid_levels() {
        // 300 columns exercises 2 pyramid levels (16 and 256).
        let n_cols = 300usize;
        let mut frames = Vec::with_capacity(n_cols * COLUMN as usize);
        for c in 0..n_cols {
            let lo = -((c % 37) as f32) / 40.0;
            let hi = ((c % 29) as f32) / 30.0;
            for i in 0..COLUMN as usize {
                if i == 0 {
                    frames.push([lo, hi]);
                } else {
                    frames.push([0.0, 0.0]);
                }
            }
        }
        let track = Track::from_frames(48_000, &frames);
        let mut shape = Shape::new();
        shape.update(&track, frames.len() as u64);
        assert_eq!(shape.columns().len(), n_cols);

        let ranges = [
            (0.0, 256.0),
            (10.0, 20.0),
            (256.0, 512.0),
            (255.0, 513.0),
            (100.0, (n_cols * COLUMN as usize) as f64),
            (4000.0, 70_000.0),
            (10_000.0, 12_000.0),
            (-500.0, 1000.0),
            (50_000.0, 999_999.0),
        ];
        for (from, to) in ranges {
            let got = shape.between(from, to);
            let lo = (from.max(0.0) / COLUMN as f64).floor() as usize;
            let hi = ((to.min((n_cols * COLUMN as usize) as f64) / COLUMN as f64).ceil() as usize).min(n_cols);
            let mut expected = shape.columns()[lo];
            for &col in &shape.columns()[lo + 1..hi] {
                expected = merge(expected, col);
            }
            assert_eq!(got, expected, "range {from}..{to}");
        }

        // Edge cases returning silence.
        assert_eq!(shape.between(100.0, 100.0), [0.0, 0.0]);
        assert_eq!(shape.between(200.0, 100.0), [0.0, 0.0]);
        assert_eq!(shape.between(-100.0, -10.0), [0.0, 0.0]);
        assert_eq!(shape.between(999_999.0, 1_000_000.0), [0.0, 0.0]);
        assert_eq!(shape.between(f64::NAN, 100.0), [0.0, 0.0]);
        assert_eq!(shape.between(0.0, f64::NAN), [0.0, 0.0]);
    }

    #[test]
    fn between_is_fast_on_long_track_overview() {
        // 1-hour repeating track at 44.1 kHz (~620,000 columns, 5 pyramid levels).
        let mut piece = vec![[0.0_f32, 0.0]; CHUNK];
        piece[0] = [-0.6, 0.8];
        let track = Track::repeating(44_100, &piece, 9_688);
        let total = track.len().unwrap();

        let mut shape = Shape::new();
        let read = shape.update(&track, total);
        assert_eq!(read, total);
        assert!(shape.columns().len() > 600_000);

        let pixels = 2_000usize;
        let span = total as f64 / pixels as f64;
        for px in 0..pixels {
            let mm = shape.between(px as f64 * span, (px + 1) as f64 * span);
            assert_eq!(mm, [-0.6, 0.8]);
        }
    }
}
