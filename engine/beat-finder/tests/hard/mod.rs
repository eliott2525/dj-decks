//! Harder made-up tracks, written by someone who hasn't read how the finder works.
#![allow(dead_code)]

use crate::truth::Truth;
use deck_core::Track;
use std::sync::Arc;

/// What makes a track hard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Nothing. Clear dance music, so that we see when a repair costs good answers.
    Easy,
    /// A plucked bass or stab between the kicks, as loud as the kicks or louder.
    PluckedBass,
    /// A part is cut out or repeated, so that the beats after it are moved. Or the cut is whole beats, but not whole bars.
    Cut,
    /// Long parts without drums, or without anything.
    Missing,
    DrumAndBass,
    /// Few kicks on the beat, many between.
    Syncopated,
    /// Drums that come in late, get louder slowly, or lie under pads and voices.
    SoftIntro,
    /// The first beat of the bar is hard to tell: a pickup, an odd number of bars, a bass that starts on another beat.
    FirstBeat,
    /// Loud hats, claps or chords halfway between the beats.
    HalfBeat,
}

impl Kind {
    pub const ALL: [Kind; 9] = [
        Kind::Easy,
        Kind::PluckedBass,
        Kind::Cut,
        Kind::Missing,
        Kind::DrumAndBass,
        Kind::Syncopated,
        Kind::SoftIntro,
        Kind::FirstBeat,
        Kind::HalfBeat,
    ];
}

/// Two worlds of tracks. The held-out one has other sounds, patterns and mixes, and the builders never see its results
/// for one track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Split {
    Tuning,
    HeldOut,
}

pub struct Hard {
    pub track: Arc<Track>,
    pub truth: Truth,
    /// In a few words, what is special about it.
    pub about: String,
}

/// The same track each time for the same three.
pub fn make(kind: Kind, split: Split, seed: u64) -> Hard {
    let _ = (kind, split, seed);
    Hard { track: Track::from_frames(44_100, &[[0.0; 2]; 44_100]), truth: Truth::default(), about: String::new() }
}
