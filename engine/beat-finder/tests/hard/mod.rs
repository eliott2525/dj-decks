//! Harder made-up tracks, written by someone who hasn't read how the finder works.
//!
//! Each track is a whole piece of dance music: sections, drums, bass, chords, tunes, a voice, effects and a loud master.
//! We calculate all of it, so we know where each beat is.
//!
//! - [`plan`] says what is in a track, before any sound is there.
//! - [`play`] puts each sound at its place and writes down the beats.
//! - [`edit`] cuts the finished sound, or changes its speed.
//! - [`tools`] and [`mix`] are for both worlds.
//! - [`tuning`] and [`held_out`] are the two worlds. Their first lines say how they differ.
#![allow(dead_code)]

pub mod edit;
pub mod held_out;
pub mod mix;
pub mod plan;
pub mod play;
pub mod tools;
pub mod tuning;

use crate::truth::Truth;
use deck_core::Track;
use plan::{Edit, Plan};
use std::sync::Arc;

/// What makes a track hard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Nothing. Clear dance music, so that we see when a repair costs good answers.
    Easy,
    /// A plucked bass or stab between the kicks, as loud as the kicks or louder.
    PluckedBass,
    /// A part is cut out or repeated, so that the beats after it are moved. Or the cut is whole beats, but not whole bars.
    /// Or the tempo changes on the way.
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
    let world = plan::world(split);
    let plan = Plan::new(world, kind, split, seed);
    let rate = plan.rate;
    let (buses, mut truth) = play::play(&plan, world, split as u64);
    let dice = &mut tools::Dice::new(&[seed, split as u64, kind as u64, 99]);
    let mut frames = (world.master)(buses, rate, dice);

    // The places of the edits in the finished sound. The later ones first, so that they don't move each other.
    let beats = truth.beats.clone();
    let place = |beat: f64| {
        let whole = (beat as usize).min(beats.len() - 2);
        (beats[whole] + (beat - whole as f64) * (beats[whole + 1] - beats[whole])) * rate
    };
    let mut moved = plan.change.is_some();
    for edit in plan.edits.iter().rev() {
        let (Edit::Remove(from, to) | Edit::Repeat(from, to)) = *edit;
        moved |= ((to - from) - (to - from).round()).abs() > 1e-9;
        let edit = match edit {
            Edit::Remove(..) => Edit::Remove(place(from), place(to)),
            Edit::Repeat(..) => Edit::Repeat(place(from), place(to)),
        };
        edit::cut(&mut frames, &mut truth, edit, rate);
    }
    if plan.trim > 0.0 {
        edit::cut(&mut frames, &mut truth, Edit::Remove(0.0, place(plan.trim)), rate);
    }
    if let Some(drift) = plan.drift {
        frames = edit::drift(&frames, &mut truth, drift, rate);
        moved = true;
    }
    if moved {
        truth.steady = None;
    }
    let about = format!("{:?} at {}{}", plan.genre, plan.bpm, plan.about);
    Hard { track: Track::from_frames(rate as u32, &frames), truth, about }
}
