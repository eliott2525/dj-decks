//! Songs that somebody calculates, so that a set needs no music of anybody.

use crate::dice::Dice;
use crate::plan::Song;
use deck_core::Track;
use std::sync::Arc;

/// Frames per second of this song. A stick has both kinds.
pub fn rate(song: &Song) -> u32 {
    if Dice::of(song.seed, "rate").chance(0.7) { 44_100 } else { 48_000 }
}

/// How many frames it has.
pub fn frames(song: &Song) -> u64 {
    (song.seconds * f64::from(rate(song))).round().max(0.0) as u64
}

/// Calculates the song from start to end, a beat at a time: left and right, 16 bits each.
pub fn calculate(song: &Song, mut each: impl FnMut(&[[i16; 2]])) {
    let mut left = frames(song);
    while left > 0 {
        let count = left.min(4096);
        each(&vec![[0; 2]; count as usize]);
        left -= count;
    }
}

/// The song as the deck has it in memory, with the same numbers as when it had read them from the stick.
pub fn track(song: &Song) -> Arc<Track> {
    let (mut writer, track) = Track::new(rate(song), Some(frames(song)));
    let mut sound = Vec::new();
    calculate(song, |part| {
        sound.clear();
        sound.extend(part.iter().map(|frame| frame.map(|x| f32::from(x) * (1.0 / 32_768.0))));
        // Only a song of many hours would be too long.
        let _ = writer.push(&sound);
    });
    writer.finish();
    track
}
