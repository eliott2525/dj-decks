//! The waveform of a track that is still being read. The finished one comes from `decks_wave::draw`, as on the Mac.

use deck_core::{Frame, SILENCE, Track};
use decks_wave::{Column, PER_SECOND, Wave, draw};

/// A new piece has at least this many seconds of music, and at most so many.
const LEAST: u64 = 2;
const MOST: u64 = 60;
/// What comes less than this after a column can still change it: the filters of the drawing look so far ahead. In parts
/// of a second.
const AHEAD: f64 = 0.06;

/// The columns of whole seconds from the start.
#[derive(Default)]
pub struct Drawing {
    columns: Vec<Column>,
}

impl Drawing {
    /// Draws what came since the last time, when that is enough.
    pub fn more(&mut self, track: &Track) -> Option<Wave> {
        let rate = u64::from(track.rate());
        let done = self.columns.len() as u64 / u64::from(PER_SECOND);
        let ahead = (AHEAD * rate as f64).ceil() as u64;
        let ready = track.decoded().saturating_sub(ahead) / rate;
        if ready < done + LEAST {
            return None;
        }
        let to = ready.min(done + MOST);
        // The filters need a moment before the first new column. After whole seconds, a column begins on a whole frame.
        let from = done.saturating_sub(1);
        let mut frames: Vec<Frame> = vec![SILENCE; ((to - from) * rate + ahead) as usize];
        track.read((from * rate) as i64, &mut frames);
        let piece = draw(&Track::from_frames(track.rate(), &frames));
        let per_second = PER_SECOND as usize;
        let new = (done - from) as usize * per_second..(to - from) as usize * per_second;
        self.columns.extend(piece.columns.get(new)?);
        Some(Wave { rate: track.rate(), frames: to * rate, columns: self.columns.clone() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_are_the_same_as_the_whole() {
        for rate in [22_050, 32_000, 44_100, 48_000, 96_000] {
            let mut noise = 1_u32;
            let sound = (0..rate * 30).map(|n| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let time = n as f32 / rate as f32;
                let kick = (-(time % 0.47) * 20.0).exp() * (time * 340.0).sin();
                [0.7 * kick, 0.6 * kick + (noise >> 18) as f32 / 65_536.0]
            });
            let sound: Vec<Frame> = sound.collect();
            let (mut writer, track) = Track::new(rate, None);
            let (mut drawing, mut pieces) = (Drawing::default(), Vec::new());
            // Pieces of any size, as they come from a file.
            for (n, part) in sound.chunks(rate as usize * 3 / 4 + 77).enumerate() {
                writer.push(part).unwrap();
                pieces.extend(drawing.more(&track).map(|wave| (n, wave)));
            }
            writer.finish();
            let whole = draw(&track);
            assert!(pieces.len() > 8, "{} at {rate}", pieces.len());
            for (_, piece) in &pieces {
                assert_eq!(piece.columns, whole.columns[..piece.columns.len()], "at {rate}");
                assert_eq!(piece.frames, piece.columns.len() as u64 / 150 * u64::from(rate));
            }
            assert!(pieces.last().unwrap().1.columns.len() >= 27 * 150);
        }
    }
}
