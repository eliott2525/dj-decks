//! Faults that are planted in a perfect sound, to see that the exam finds each of them on the line where it belongs.

use super::song::{Drum, Kind, Note, Off, Song};
use super::{Part, Prepared};
use crate::measure::stretch::scatter;
use deck_core::Frame;

pub enum How {
    /// The song is drawn with something wrong in it.
    Song(fn(&mut Song)),
    /// The perfect sound is changed.
    Sound(fn(&mut [Frame], &Prepared)),
}

pub struct Fault {
    pub what: &'static str,
    pub part: Part,
    /// The line that must fail.
    pub line: &'static str,
    /// Lines that may fail too, because the same fault is heard there.
    pub also: &'static [&'static str],
    pub how: How,
}

/// Each `nth` drum is changed.
fn drums(song: &mut Song, nth: usize, change: impl Fn(&mut super::song::Drum)) {
    song.drums.iter_mut().skip(1).step_by(nth).for_each(change);
}

fn off(song: &mut Song, off: Off) {
    song.notes.iter_mut().for_each(|note| note.off = off);
}

/// A level that goes up by 3 dB and down by 5 dB.
fn wobble(song: &mut Song) {
    song.notes.iter_mut().for_each(|note| note.wobble = 0.45);
}

fn late(song: &mut Song) {
    drums(song, 5, |drum| drum.late = 0.0025);
}

fn soft(song: &mut Song) {
    drums(song, 6, |drum| drum.attack = 0.020);
}

fn gone(song: &mut Song) {
    drums(song, 12, |drum| drum.level = 0.0);
}

fn quiet(song: &mut Song) {
    drums(song, 4, |drum| drum.level *= 0.5);
}

fn kicks(song: &mut Song) -> impl Iterator<Item = &mut Drum> {
    song.drums.iter_mut().filter(|drum| drum.kind == Kind::Kick)
}

/// Each kick is also heard 12 ms too early, as with grains that repeat a piece.
fn twice(song: &mut Song) {
    let early: Vec<Drum> =
        kicks(song).map(|kick| Drum { at: kick.at - 0.012, level: 0.6 * kick.level, ..*kick }).collect();
    song.drums.extend(early);
}

/// The first `ms` of each `nth` kick at another volume. This comes after the master, which would even it out again.
fn kicks_at(sound: &mut [Frame], prepared: &Prepared, nth: usize, ms: f64, volume: f32) {
    let rate = f64::from(prepared.case.rate);
    for at in prepared.kicks().into_iter().skip(nth / 2).step_by(nth) {
        let from = (at * rate) as usize;
        let to = (from + (0.001 * ms * rate) as usize).min(sound.len());
        sound[from..to].iter_mut().for_each(|frame| *frame = frame.map(|side| volume * side));
    }
}

/// The notes of the chords that are held alone, or of those over soft kicks.
fn pads(song: &mut Song, over_kicks: bool) -> impl Iterator<Item = &mut Note> {
    let first = song.drums.first().map_or(f64::INFINITY, |kick| kick.at);
    song.notes.iter_mut().filter(move |note| (note.at >= first) == over_kicks)
}

/// The voice loses more than half of its vibrato.
fn flat(song: &mut Song) {
    song.notes.iter_mut().for_each(|note| note.trembles[1] *= 0.4);
}

fn late_s(song: &mut Song) {
    song.airs.iter_mut().filter(|air| !air.breath).for_each(|air| air.at += 0.020);
}

fn dull(song: &mut Song) {
    song.airs.iter_mut().filter(|air| air.breath).for_each(|air| air.level *= 0.6);
}

fn mixed(sound: &mut [Frame], _: &Prepared) {
    sound.iter_mut().for_each(|frame| *frame = [frame[0] + 0.15 * frame[1], frame[1] + 0.15 * frame[0]]);
}

fn turned(song: &mut Song) {
    song.notes.iter_mut().filter(|note| note.wide != 0.0).for_each(|note| note.wide += 0.12);
}

fn softer_right(sound: &mut [Frame], _: &Prepared) {
    sound.iter_mut().for_each(|frame| frame[1] *= 0.7);
}

/// One short part is 3 dB too loud.
fn high(sound: &mut [Frame], prepared: &Prepared) {
    let near = prepared.moment(prepared.song.beats[5]).expect("the song has more beats");
    let from = (near * f64::from(prepared.case.rate)) as usize;
    sound[from..from + 600].iter_mut().for_each(|frame| *frame = frame.map(|side| 1.41 * side));
}

fn soft_beats(sound: &mut [Frame], prepared: &Prepared) {
    let place = |beat: f64| prepared.moment(beat).map(|t| (t * f64::from(prepared.case.rate)) as usize);
    for pair in prepared.song.beats.windows(2).step_by(5) {
        if let [Some(from), Some(to)] = [pair[0], pair[1]].map(place) {
            sound[from..to].iter_mut().for_each(|frame| *frame = frame.map(|side| 0.75 * side));
        }
    }
}

/// Everything is heard again after 12 ms, as with grains that don't fit.
fn again(sound: &mut [Frame], prepared: &Prepared) {
    let late = (0.012 * f64::from(prepared.case.rate)) as usize;
    for i in (late..sound.len()).rev() {
        let old = sound[i - late];
        sound[i] = [0.6 * sound[i][0] + 0.5 * old[0], 0.6 * sound[i][1] + 0.5 * old[1]];
    }
}

const fn song(what: &'static str, part: Part, line: &'static str, how: fn(&mut Song)) -> Fault {
    Fault { what, part, line, also: &[], how: How::Song(how) }
}

const fn sound(what: &'static str, part: Part, line: &'static str, how: fn(&mut [Frame], &Prepared)) -> Fault {
    Fault { what, part, line, also: &[], how: How::Sound(how) }
}

impl Fault {
    const fn also(self, also: &'static [&'static str]) -> Self {
        Self { also, ..self }
    }
}

const LATE: &str = "1 attack of 5 is 2.5 ms late";
const SOFT: &str = "1 attack of 6 takes 20 ms";
const GONE: &str = "1 attack of 12 is not there";
const QUIET: &str = "1 attack of 4 is 6 dB softer";
const WOBBLE: &str = "the level goes up and down by 4 dB";

pub const FAULTS: &[Fault] = &[
    song(LATE, Part::Close, "close: attacks off their time", late).also(&["close: attacks lost"]),
    song(SOFT, Part::Close, "close: attacks lost", soft)
        .also(&["close: attacks louder or softer", "close: attacks off their time"]),
    song(GONE, Part::Close, "close: attacks lost", gone),
    song(QUIET, Part::Close, "close: attacks louder or softer", quiet).also(&["close: attacks lost"]),
    song(LATE, Part::Rolls, "roll: attacks off their time", late).also(&["roll: attacks lost"]),
    song(SOFT, Part::Rolls, "roll: attacks lost", soft)
        .also(&["roll: attacks louder or softer", "roll: attacks off their time"]),
    song(QUIET, Part::Rolls, "roll: attacks louder or softer", quiet).also(&["roll: attacks lost"]),
    song("notes are 12 cents off", Part::Rolls, "roll: note out of tune", |s| off(s, Off::From(12.0, 0.0))),
    song(WOBBLE, Part::Rolls, "roll: note louder or softer", wobble),
    song("12 cents off after 0.1 s", Part::Notes, "notes: out of tune after 100 ms", |s| off(s, Off::From(12.0, 0.1)))
        .also(&["notes: louder or softer"]),
    song("27 cents off for 0.085 s", Part::Notes, "notes: out of tune in the first 100 ms", |s| {
        off(s, Off::Until(-27.0, 0.085));
    })
    .also(&["notes: louder or softer"]),
    song("50 cents off for 0.13 s", Part::Notes, "notes: in tune after", |s| off(s, Off::Until(50.0, 0.13))).also(&[
        "notes: out of tune in the first 100 ms",
        "notes: out of tune after 100 ms",
        "notes: louder or softer",
    ]),
    song(WOBBLE, Part::Notes, "notes: louder or softer", wobble),
    song("the vibrato gets flat", Part::Voice, "voice: out of tune", flat),
    song(WOBBLE, Part::Voice, "voice: louder or softer", wobble),
    song("each S is 20 ms late", Part::Voice, "voice: S louder or softer", late_s),
    song("the breath is 4 dB softer", Part::Voice, "voice: breath louder or softer", dull),
    song("the vibrato gets flat", Part::VoiceInMix, "voice in a mix: out of tune", flat),
    song(WOBBLE, Part::VoiceInMix, "voice in a mix: louder or softer", wobble),
    sound("15% of each side is on the other", Part::Sides, "sides: heard on the other side", mixed)
        .also(&["sides: turned against each other", "sides: one gets louder than the other"]),
    song("wide notes are turned by 43 degrees", Part::Sides, "sides: turned against each other", turned)
        .also(&["sides: one gets louder than the other"]),
    sound("right is 3 dB softer", Part::Sides, "sides: one gets louder than the other", softer_right),
    sound("12 ms are 3 dB too loud", Part::Loud, "loud mix: highest peak", high),
    sound("1 beat of 5 is 2.5 dB softer", Part::Loud, "loud mix: a beat gets louder or softer", soft_beats)
        .also(&["loud mix: distance to perfect"]),
    sound("everything comes again after 12 ms", Part::Loud, "loud mix: distance to perfect", again)
        .also(&["loud mix: a beat gets louder or softer", "loud mix: highest peak"]),
    song(LATE, Part::Moving, "moving: attacks off their time", late).also(&["moving: attacks lost"]),
    song(SOFT, Part::Moving, "moving: attacks lost", soft).also(&["moving: attacks louder or softer"]),
    song(QUIET, Part::Moving, "moving: attacks louder or softer", quiet),
    song("notes are 12 cents off", Part::Moving, "moving: note out of tune", |s| off(s, Off::From(12.0, 0.0)))
        .also(&["moving: note louder or softer"]),
    song(WOBBLE, Part::Moving, "moving: note louder or softer", wobble),
    sound("kicks start 4 dB softer", Part::Dense, "dense mix: kicks rise, 60 to 120 Hz", |sound, prepared| {
        kicks_at(sound, prepared, 1, 40.0, 0.63);
    })
    .also(&[
        "dense mix: kicks rise, 120 to 300 Hz",
        "dense mix: level of kicks below 60 Hz",
        "dense mix: one kick rises less or more",
        "dense mix: one kick louder or softer",
    ]),
    song("kicks are heard twice", Part::Dense, "dense mix: kicks rise, 120 to 300 Hz", twice).also(&[
        "dense mix: kicks rise, 60 to 120 Hz",
        "dense mix: level of kicks below 60 Hz",
        "dense mix: one kick rises less or more",
        "dense mix: one kick louder or softer",
    ]),
    sound("kicks are 3 dB louder", Part::Dense, "dense mix: level of kicks below 60 Hz", |sound, prepared| {
        kicks_at(sound, prepared, 1, 90.0, 1.41);
    })
    .also(&[
        "dense mix: kicks rise, 60 to 120 Hz",
        "dense mix: kicks rise, 120 to 300 Hz",
        "dense mix: one kick rises less or more",
        "dense mix: one kick louder or softer",
    ]),
    sound(
        "1 kick of 8 starts 10 dB softer",
        Part::Dense,
        "dense mix: one kick rises less or more",
        |sound, prepared| {
            kicks_at(sound, prepared, 8, 40.0, 0.316);
        },
    )
    .also(&["dense mix: one kick louder or softer"]),
    sound("1 kick of 8 is 5 dB louder", Part::Dense, "dense mix: one kick louder or softer", |sound, prepared| {
        kicks_at(sound, prepared, 8, 90.0, 1.78);
    })
    .also(&["dense mix: one kick rises less or more"]),
    sound("kicks start 4 dB softer", Part::DenseMono, "dense mono mix: kicks rise, 60 to 120 Hz", |sound, prepared| {
        kicks_at(sound, prepared, 1, 40.0, 0.63);
    })
    .also(&[
        "dense mono mix: kicks rise, 120 to 300 Hz",
        "dense mono mix: level of kicks below 60 Hz",
        "dense mono mix: one kick rises less or more",
        "dense mono mix: one kick louder or softer",
    ]),
    song("kicks are heard twice", Part::DenseMono, "dense mono mix: kicks rise, 120 to 300 Hz", twice).also(&[
        "dense mono mix: kicks rise, 60 to 120 Hz",
        "dense mono mix: level of kicks below 60 Hz",
        "dense mono mix: one kick rises less or more",
        "dense mono mix: one kick louder or softer",
    ]),
    sound("kicks are 3 dB louder", Part::DenseMono, "dense mono mix: level of kicks below 60 Hz", |sound, prepared| {
        kicks_at(sound, prepared, 1, 90.0, 1.41);
    })
    .also(&[
        "dense mono mix: kicks rise, 60 to 120 Hz",
        "dense mono mix: kicks rise, 120 to 300 Hz",
        "dense mono mix: one kick rises less or more",
        "dense mono mix: one kick louder or softer",
    ]),
    sound(
        "1 kick of 8 starts 10 dB softer",
        Part::DenseMono,
        "dense mono mix: one kick rises less or more",
        |sound, prepared| {
            kicks_at(sound, prepared, 8, 40.0, 0.316);
        },
    )
    .also(&["dense mono mix: one kick louder or softer"]),
    sound(
        "1 kick of 8 is 5 dB louder",
        Part::DenseMono,
        "dense mono mix: one kick louder or softer",
        |sound, prepared| {
            kicks_at(sound, prepared, 8, 90.0, 1.78);
        },
    )
    .also(&["dense mono mix: one kick rises less or more"]),
    song("a chord is 12 cents off", Part::Pads, "pads: out of tune", |s| {
        pads(s, false).for_each(|note| note.off = Off::From(12.0, 0.0));
    }),
    song("1 note of 3 is 9 cents off", Part::Pads, "pads: out of tune", |s| {
        pads(s, false).step_by(3).for_each(|note| note.off = Off::From(-9.0, 0.0));
    }),
    song(WOBBLE, Part::Pads, "pads: level moves", |s| pads(s, false).for_each(|note| note.wobble = 0.45)),
    song("a chord is 12 cents off", Part::Pads, "pads over soft kicks: out of tune", |s| {
        pads(s, true).for_each(|note| note.off = Off::From(12.0, 0.0));
    }),
    song("1 note of 3 is 9 cents off", Part::Pads, "pads over soft kicks: out of tune", |s| {
        pads(s, true).step_by(3).for_each(|note| note.off = Off::From(-9.0, 0.0));
    }),
    song(WOBBLE, Part::Pads, "pads over soft kicks: level moves", |s| {
        pads(s, true).for_each(|note| note.wobble = 0.45)
    }),
    song("a chord is 12 cents off", Part::PadsMono, "mono pads: out of tune", |s| {
        pads(s, false).for_each(|note| note.off = Off::From(12.0, 0.0));
    }),
    song("1 note of 3 is 9 cents off", Part::PadsMono, "mono pads: out of tune", |s| {
        pads(s, false).step_by(3).for_each(|note| note.off = Off::From(-9.0, 0.0));
    }),
    song(WOBBLE, Part::PadsMono, "mono pads: level moves", |s| pads(s, false).for_each(|note| note.wobble = 0.45)),
    song("a chord is 12 cents off", Part::PadsMono, "mono pads over soft kicks: out of tune", |s| {
        pads(s, true).for_each(|note| note.off = Off::From(12.0, 0.0));
    }),
    song("1 note of 3 is 9 cents off", Part::PadsMono, "mono pads over soft kicks: out of tune", |s| {
        pads(s, true).step_by(3).for_each(|note| note.off = Off::From(-9.0, 0.0));
    }),
    song(WOBBLE, Part::PadsMono, "mono pads over soft kicks: level moves", |s| {
        pads(s, true).for_each(|note| note.wobble = 0.45)
    }),
];

impl How {
    /// The perfect sound of a case, with this change in it.
    pub fn plant(&self, prepared: &Prepared) -> Vec<Frame> {
        let mut song = prepared.song.clone();
        if let Self::Song(change) = self {
            change(&mut song);
        }
        let mut sound = prepared.perfect(&song, false);
        if let Self::Sound(change) = self {
            change(&mut sound, prepared);
        }
        sound
    }
}

/// Only pads have this many overtones.
fn tremble(song: &mut Song) {
    for note in song.notes.iter_mut().filter(|note| note.overtones.len() >= 10) {
        (note.trembles, note.wobble) = ([1.5, 2.0], 0.05);
    }
}

/// A noise far below the music.
fn hiss(sound: &mut [Frame], _: &Prepared) {
    let power = sound.iter().flatten().map(|side| f64::from(*side).powi(2)).sum::<f64>() / (2 * sound.len()) as f64;
    // Numbers between -1 and 1 have a third of the power of a full square wave.
    let level = (3.0 * power).sqrt() * 10.0_f64.powf(-45.0 / 20.0);
    for (i, frame) in sound.iter_mut().enumerate() {
        let i = 2 * i as u64;
        *frame = [frame[0] + (level * scatter(i)) as f32, frame[1] + (level * scatter(i + 1)) as f32];
    }
}

/// Changes that nobody hears. A perfect sound with one of them must pass every line too. If not, a line would ask for
/// the same numbers and not for the same sound.
pub const HARMLESS: &[(&str, How)] = &[
    ("all drums are 0.3 ms late", How::Song(|song| drums(song, 1, |drum| drum.late = 0.0003))),
    ("notes stay, and all kicks are 0.8 ms late", How::Song(|song| kicks(song).for_each(|kick| kick.late = 0.0008))),
    ("all kicks and snares are turned a bit", How::Song(|song| drums(song, 1, |drum| drum.turned = 0.08))),
    ("notes start 6 ms softer", How::Song(|song| song.notes.iter_mut().for_each(|note| note.attack += 0.006))),
    ("held chords tremble by 2 cents and 0.4 dB", How::Song(tremble)),
    ("a noise 45 dB below the music", How::Sound(hiss)),
    (
        "everything is 0.7 dB softer",
        How::Sound(|sound, _| {
            sound.iter_mut().for_each(|frame| *frame = frame.map(|side| 0.92 * side));
        }),
    ),
];
