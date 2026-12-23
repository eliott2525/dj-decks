//! The track: a file, or one that the tool makes up. And where its beats are.

use crate::beats_file::{self, BeatsFile};
use crate::hash::Hash;
use crate::options::Options;
use crate::script::{number, short};
use deck_bench::tracks;
use deck_core::{Beats, Loaded, MAX_FRAMES, SILENCE, Track};
use deck_decode::Outcome;
use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

/// Not the rate of the card, so the deck has to calculate the numbers in between, as for most music.
const RATE: u32 = 44_100;
/// Longer than any track, and 3.8 GB.
const LONGEST: f64 = 10_800.0;

pub struct Music {
    pub track: Arc<Track>,
    pub made_up: bool,
    /// Milliseconds until the first sound could play. `None` for a made-up track.
    pub first_sound_ms: Option<f64>,
    /// Knows when the whole file was decoded, in milliseconds, and how that went.
    decoding: Option<JoinHandle<(f64, Outcome)>>,
}

impl Music {
    /// `whole` waits until all of it is decoded.
    pub fn open(name: &OsStr, whole: bool) -> Result<Music, String> {
        if let Some(seconds) = made_up_seconds(name)? {
            return Ok(Music { track: make_up(seconds), made_up: true, first_sound_ms: None, decoding: None });
        }
        let begun = Instant::now();
        let millis = move || begun.elapsed().as_secs_f64() * 1000.0;
        let decoding = deck_decode::open(Path::new(name))
            .map_err(|err| format!("can't play '{}': {err}", name.to_string_lossy()))?;
        let first_sound_ms = Some(millis());
        let track = Arc::clone(&decoding.track);
        // A thread of its own, so that the time is right also when nobody looks.
        let decoding = std::thread::spawn(move || {
            let (_, outcome) = decoding.wait();
            (millis(), outcome)
        });
        let music = Music { track, made_up: false, first_sound_ms, decoding: Some(decoding) };
        if whole {
            music.wait();
        }
        Ok(music)
    }

    /// Until the whole file is decoded.
    fn wait(&self) {
        while self.decoding.as_ref().is_some_and(|thread| !thread.is_finished()) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Four letters for the sound of the track and four for its beats, to notice another track or other beats. They need
    /// the whole track, so this waits for it.
    pub fn marks(&self, beats: &Beats) -> (String, String) {
        self.wait();
        let (mut sound, mut places) = (Hash::default(), Hash::default());
        let frames = self.track.decoded();
        let mut piece = vec![SILENCE; 1 << 16];
        for first in (0..frames).step_by(piece.len()) {
            let count = (frames - first).min(piece.len() as u64) as usize;
            self.track.read(first as i64, &mut piece[..count]);
            sound.sound(&piece[..count]);
        }
        // Steady beats go on after the end when they were made before anybody knew where it is.
        for place in beats.places().iter().filter(|place| **place < frames as f64) {
            places.bits(place.to_bits());
        }
        (sound.mark(), places.mark())
    }

    /// When the whole file was decoded, and how that went. `None` when it isn't yet, or for a made-up track.
    pub fn decoded(&mut self) -> Option<(f64, Outcome)> {
        self.decoding.take_if(|thread| thread.is_finished())?.join().ok()
    }

    /// With its beats: from the options, else from the file next to it. Also says when there are none.
    pub fn with_beats(&self, options: &Options) -> Result<(Loaded, bool), String> {
        let known = match (self.made_up, options.bpm, options.first) {
            (_, Some(bpm), Some(first)) => Some(BeatsFile::new(bpm, first)),
            (true, ..) => Some(BeatsFile::new(120.0, 0.0)),
            (false, ..) => beats_file::read(Path::new(&options.track))?,
        };
        let beats = match (options.bpm.or(known.map(|beats| beats.bpm)), options.first) {
            (Some(bpm), first) => {
                let first = first.or(known.map(|beats| beats.first)).unwrap_or(0.0);
                let frames = self.track.len().unwrap_or(MAX_FRAMES);
                Beats::steady(bpm, first, self.track.rate(), frames)
            }
            (None, Some(_)) => return Err("'--first' needs '--bpm' too, because this track has no known beats".into()),
            (None, None) => Beats::default(),
        };
        let none = beats.places().is_empty();
        Ok((Loaded { track: Arc::clone(&self.track), beats: Arc::new(beats) }, none))
    }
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
        let marks = |line: &str| {
            let options = Options::read(false, line.split(' ').map(Into::into)).unwrap();
            let music = Music::open(&options.track, true).unwrap();
            music.marks(&music.with_beats(&options).unwrap().0.beats)
        };
        let (track, beats) = marks("made-up:3");
        assert_eq!(marks("made-up:3 --bpm 120 --first 0"), (track.clone(), beats.clone()));
        assert_ne!(marks("made-up:3.1").0, track);
        for other in ["made-up:3 --bpm 121", "made-up:3 --bpm 120 --first 0.1"] {
            let (same, others) = marks(other);
            assert!(same == track && others != beats, "{other}");
        }
        // Beats that were made before the length was known.
        let music = Music::open(OsStr::new("made-up:3"), true).unwrap();
        assert_eq!(music.marks(&Beats::steady(120.0, 0.0, RATE, MAX_FRAMES)).1, beats);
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
