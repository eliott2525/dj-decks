//! A track that the tool makes up, and what the deck may know about the beats of any track.

use crate::grid::{Grid, Source};
use crate::hash::Hash;
use crate::script::{number, short};
use deck_bench::tracks;
use deck_core::{SILENCE, Track};
use std::ffi::OsStr;
use std::sync::Arc;

/// Not the rate of the card, so the deck has to calculate the numbers in between, as for most music.
const RATE: u32 = 44_100;
/// Longer than any track, and 3.8 GB.
const LONGEST: f64 = 10_800.0;

/// The track with this name, if it is the name of one that the tool makes up. `None` for the name of a file.
pub fn made_up(name: &OsStr) -> Result<Option<Arc<Track>>, String> {
    Ok(made_up_seconds(name)?.map(make_up))
}

/// Four letters for the sound of a track, to notice another one.
pub fn sound_mark(track: &Track) -> String {
    let mut sound = vec![SILENCE; track.decoded() as usize];
    track.read(0, &mut sound);
    let mut hash = Hash::default();
    hash.sound(&sound);
    hash.mark()
}

/// The beats from `--bpm` and `--first`, together with what somebody else knows about the track. `None` when nobody knows
/// enough.
pub fn grid_of((bpm, first): (Option<f64>, Option<f64>), known: Option<Grid>) -> Option<Grid> {
    match (bpm, first, known) {
        (None, None, known) => known,
        (None, Some(_), None) => None,
        (bpm, first, known) => {
            // What isn't in the options keeps its doubts. A place that the owner gives now is right for this decoder.
            let mut doubts = known.as_ref().map_or(Vec::new(), |grid| grid.doubts.clone());
            doubts.retain(|doubt| first.is_none() || !matches!(*doubt, "bar" | "decoder"));
            let (old_bpm, old_first) = known.as_ref().map_or((0.0, 0.0), |grid| (grid.bpm, grid.first));
            Some(Grid {
                bpm: bpm.unwrap_or(old_bpm),
                first: first.unwrap_or(old_first),
                // `--first` can be any beat.
                bar: first.is_none() && known.is_some_and(|grid| grid.bar),
                from: Source::Options,
                doubts,
            })
        }
    }
}

/// Four letters for the beats, to notice other ones.
pub fn beats_mark(grid: Option<&Grid>) -> String {
    let mut hash = Hash::default();
    if let Some(grid) = grid {
        hash.bits(grid.bpm.to_bits());
        hash.bits(grid.first.to_bits());
    }
    hash.mark()
}

/// The length of `made-up` or `made-up:SECONDS`. `None` for the name of a file.
fn made_up_seconds(name: &OsStr) -> Result<Option<f64>, String> {
    match name.to_str().and_then(|name| name.strip_prefix("made-up")) {
        Some("") => Ok(Some(60.0)),
        Some(rest) if rest.starts_with(':') => {
            number(&rest[1..]).filter(|seconds| (0.001..=LONGEST).contains(seconds)).map(Some).ok_or_else(|| {
                format!("'made-up:' needs its length, from 0.001 to {LONGEST} seconds, not '{}'", short(&rest[1..]))
            })
        }
        _ => Ok(None),
    }
}

/// A kick on each beat of 120 BPM, notes that change on each beat, and noise. Always the same.
fn make_up(seconds: f64) -> Arc<Track> {
    /// Half a second.
    const BEAT: usize = RATE as usize / 2;
    const NOTES: [f64; 8] = [220.0, 329.63, 261.63, 392.0, 220.0, 293.66, 349.23, 440.0];

    let kick = tracks::kicks(RATE, BEAT, &[0.0]);
    let beats: Vec<Vec<[f32; 2]>> = NOTES
        .iter()
        .map(|hz| {
            let (low, high) = (tracks::note(RATE, BEAT, hz / 4.0, 0.18), tracks::note(RATE, BEAT, *hz, 0.12));
            let fifth = tracks::note(RATE, BEAT, hz * 1.5, 0.08);
            (0..BEAT)
                .map(|i| {
                    // The notes come and go in 5 ms.
                    let edge = (i.min(BEAT - 1 - i) as f32 / (RATE as f32 * 0.005)).min(1.0);
                    let side = |s: usize| 0.6 * kick[i][s] + edge * (low[i][s] + high[i][s] + fifth[i][s]);
                    [side(0), side(1)]
                })
                .collect()
        })
        .collect();

    let frames = ((seconds * f64::from(RATE)).round() as usize).max(1);
    let (mut writer, track) = Track::new(RATE, Some(frames as u64));
    let mut random = 0x9E37_79B9_7F4A_7C15_u64;
    let mut left = frames;
    for beat in beats.iter().cycle() {
        if left == 0 {
            break;
        }
        let mut beat = beat.clone();
        for (i, sample) in beat.as_flattened_mut().iter_mut().enumerate() {
            // Always a little, and more for a moment between two kicks, like a hi-hat.
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            let since = (i / 2) as i64 - (BEAT / 2) as i64;
            let hat = if since >= 0 { 0.1 * (1.0 - since as f32 / (BEAT / 8) as f32).max(0.0) } else { 0.0 };
            *sample += (0.01 + hat) * ((random >> 40) as f32 / (1 << 23) as f32 - 1.0);
        }
        let now = left.min(BEAT);
        // Too long is impossible: the longest one is far below the limit of a track.
        let _ = writer.push(&beat[..now]);
        left -= now;
    }
    writer.finish();
    track
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_made_up_track_is_always_the_same_and_never_too_loud() {
        let read = |track: &Track| {
            let mut out = vec![[0.0; 2]; track.len().unwrap() as usize];
            assert_eq!(track.read(0, &mut out), 0);
            out
        };
        let (long, short) = (read(&make_up(5.0)), read(&make_up(0.7)));
        assert_eq!((long.len(), short.len()), (220_500, 30_870));
        assert_eq!(long[..short.len()], short);
        let loudest = long.as_flattened().iter().fold(0.0_f32, |most, x| most.max(x.abs()));
        assert!((0.5..1.0).contains(&loudest), "{loudest}");
        assert_eq!(make_up(0.000_001).len(), Some(1));
    }

    #[test]
    fn marks_tell_tracks_and_beats_apart() {
        let marks = |name: &str, given| {
            let track = made_up(OsStr::new(name)).unwrap().unwrap();
            (sound_mark(&track), beats_mark(grid_of(given, Some(Grid::made_up())).as_ref()))
        };
        let (track, beats) = marks("made-up:3", (None, None));
        assert_eq!(marks("made-up:3", (Some(120.0), Some(0.0))), (track.clone(), beats.clone()));
        assert_ne!(marks("made-up:3.1", (None, None)).0, track);
        for other in [(Some(121.0), None), (Some(120.0), Some(0.1))] {
            let (same, others) = marks("made-up:3", other);
            assert!(same == track && others != beats, "{other:?}");
        }
    }

    #[test]
    fn names_of_made_up_tracks() {
        let read = |name: &str| made_up_seconds(OsStr::new(name));
        assert_eq!(read("made-up"), Ok(Some(60.0)));
        assert_eq!(read("made-up:0.5"), Ok(Some(0.5)));
        assert_eq!(read("made-up.mp3"), Ok(None));
        for wrong in ["made-up:", "made-up:0", "made-up:-1", "made-up:nan", "made-up:1e9"] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }
}
