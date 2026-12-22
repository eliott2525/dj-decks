//! The second exam for key lock: what the first one doesn't hear. Drums that come close together, rolls, notes that change
//! under drums, a voice, what sits on one side, a loud master, and a tempo that moves. All of it is made from a seed.
//!
//! What each line means, and how the exam was checked: `engine/notes/03-key-lock-measures.md`.

pub mod ear;
pub mod faults;
mod lines;
pub mod song;
mod songs;

pub use lines::{Aim, LINES, Line, PARTS, Seen, Zone, line, score};

use super::exam::Dice;
use super::{Ride, distance, loudness};
use crate::measure::fft::Complex;
use deck_core::Frame;
use ear::{Edges, FAR, Kicked, Slow, Tone, attacks, fit, follow, high_power, highs, turned_back};
use song::{Note, Song, Taste};

/// The parts that are heard. The time and the memory of a machine are measured outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Close,
    Rolls,
    Notes,
    Voice,
    VoiceInMix,
    Sides,
    Loud,
    Moving,
    /// Kick, bass, wide chords and hats, pressed hard.
    Dense,
    /// The same songs with both sides the same.
    DenseMono,
    /// Chords with many overtones that are held for seconds, first alone and then over soft kicks.
    Pads,
    /// The same songs with both sides the same.
    PadsMono,
}

impl Part {
    pub const ALL: [Self; 12] = [
        Self::Close,
        Self::Rolls,
        Self::Notes,
        Self::Voice,
        Self::VoiceInMix,
        Self::Sides,
        Self::Loud,
        Self::Moving,
        Self::Dense,
        Self::DenseMono,
        Self::Pads,
        Self::PadsMono,
    ];
}

/// One song at one tempo on one sound card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Case {
    pub part: Part,
    pub seed: u64,
    /// Another number gives another song.
    pub which: u64,
    /// Nothing when the tempo moves.
    pub percent: Option<f64>,
    pub rate: u32,
}

/// All cases of an exam. A small one is for each change of the code, and has a few of them.
pub fn cases(seed: u64, small: bool) -> Vec<Case> {
    let mut dice = Dice::new(seed, 1000);
    // Most of them where DJs play, and each size once faster and once slower.
    let near = [(1.0, 2.6), (3.0, 5.0), (5.6, 8.0)];
    let far = [(9.0, 12.5), (13.0, 16.0)];
    let mut percents = Vec::new();
    for (low, high) in near.into_iter().chain(far) {
        for way in [-1.0, 1.0] {
            percents.push(way * (dice.from(low, high) * 10.0).round() / 10.0);
        }
    }
    let (mut all, mut first) = (Vec::new(), 0);
    for part in Part::ALL {
        // The mono songs are those of the part before it, so that a difference comes from the sides.
        let again = if matches!(part, Part::DenseMono | Part::PadsMono) { all.len() - first } else { 0 };
        first = all.len();
        let mut add = |percent: Option<f64>, rate: u32| {
            all.push(Case { part, seed, which: (all.len() - again) as u64, percent, rate });
        };
        if part == Part::Moving {
            let rates: &[u32] = if small { &[48_000] } else { &[44_100, 48_000, 44_100, 48_000] };
            rates.iter().for_each(|&rate| add(None, rate));
            continue;
        }
        // A song has few kicks, and it takes many to find the middle.
        let some: &[usize] = if matches!(part, Part::Dense | Part::DenseMono) { &[0, 2, 5, 7, 8] } else { &[2, 5, 8] };
        for (i, &percent) in percents.iter().enumerate() {
            if !small || some.contains(&i) {
                add(Some(percent), if (i / 2 + i).is_multiple_of(2) { 44_100 } else { 48_000 });
            }
        }
        // A machine may work in another way on a fast card.
        if !small && matches!(part, Part::Close | Part::Notes) {
            add(Some(percents[3]), 96_000);
            add(Some(percents[4]), 96_000);
            add(Some(percents[2]), 192_000);
        }
        if !small && matches!(part, Part::Pads | Part::PadsMono) {
            add(Some(percents[4]), 96_000);
            add(Some(percents[3]), 192_000);
        }
    }
    all
}

/// What a case sounds like, for how many seconds.
const SECONDS: f64 = 8.0;

/// A case with its sounds calculated. All players take it, one after the other.
pub struct Prepared {
    pub case: Case,
    pub song: Song,
    pub ride: Ride,
    /// The track, for the machines.
    pub track: Vec<Frame>,
    pub frames: usize,
    /// The right sound, with drums that keep their length and with drums that follow the tempo. The breath is another one.
    wanted: [Vec<Frame>; 2],
    edges: [Edges; 2],
    /// The right sound without its drums.
    still: Vec<Frame>,
    quiet: Edges,
    slow: Slow,
    drums: [Slow; 2],
    /// How loud each beat is in perfect sounds, the softest and the loudest of them. It depends on how the notes are
    /// turned against each other.
    beats: Vec<(f64, f64)>,
    /// The kicks of a dense mix in perfect sounds. Each perfect sound has one list.
    kicked: Vec<Vec<[Kicked; 3]>>,
}

/// Something that was found: on which line, how much, and what it was.
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub line: usize,
    pub zone: Zone,
    pub value: f64,
    pub what: String,
}

impl Case {
    pub fn zone(&self) -> Zone {
        if self.percent.is_some_and(|percent| percent.abs() > 8.0) { Zone::Far } else { Zone::Near }
    }

    fn ride(&self, frames: usize) -> Ride {
        let Some(percent) = self.percent else {
            let mut dice = Dice::new(self.seed, 2000 + self.which);
            let (middle, far) = (dice.from(-3.0, 3.0), dice.from(2.5, 5.0));
            let (every, start) = (dice.from(9.0, 14.0), dice.from(0.0, 1.0));
            return Ride::moving(0.0, self.rate, frames, |t| {
                middle + far * (std::f64::consts::TAU * (t / every + start)).sin()
            });
        };
        Ride::steady(0.0, percent)
    }

    pub fn prepare(self) -> Prepared {
        let song = songs::song(self);
        let frames = (SECONDS * f64::from(self.rate)) as usize;
        let ride = self.ride(frames);
        let track = song.track(self.rate, SECONDS * 1.17 + 1.0);
        let draw = |song: &Song, long_tails: bool| {
            song.draw(self.rate, &ride, frames, Taste { long_tails, turned: 0, noise: 1 + u64::from(long_tails) })
        };
        let wanted = [draw(&song, false), draw(&song, true)];
        let drums = song.only_drums();
        let still = draw(&song.without_drums(), false);
        let mut prepared = Prepared {
            edges: [0, 1].map(|i| Edges::new(&wanted[i], self.rate)),
            quiet: Edges::new(&still, self.rate),
            still,
            slow: Slow::new(&wanted[0], self.rate),
            drums: [false, true].map(|long| Slow::new(&draw(&drums, long), self.rate)),
            case: self,
            song,
            ride,
            track,
            frames,
            wanted,
            beats: Vec::new(),
            kicked: Vec::new(),
        };
        if self.part == Part::Loud {
            let mut all: Vec<Vec<f64>> = prepared.wanted.iter().map(|sound| prepared.loud_beats(sound)).collect();
            for turned in 21..25 {
                let taste = Taste { long_tails: turned % 2 == 0, turned, noise: turned };
                let sound = prepared.song.draw(self.rate, &prepared.ride, frames, taste);
                all.push(prepared.loud_beats(&sound));
            }
            prepared.beats = (0..all[0].len())
                .map(|i| {
                    let ends = (f64::INFINITY, f64::NEG_INFINITY);
                    all.iter().fold(ends, |(low, high), one| (low.min(one[i]), high.max(one[i])))
                })
                .collect();
        }
        if matches!(self.part, Part::Dense | Part::DenseMono) {
            prepared.kicked = (31..43)
                .map(|turned| {
                    let taste = Taste { long_tails: turned % 2 == 0, turned, noise: turned };
                    let sound = prepared.song.draw(self.rate, &prepared.ride, frames, taste);
                    ear::kicked(&sound, self.rate, &prepared.kicks())
                })
                .collect();
        }
        prepared
    }
}

impl Prepared {
    /// What a perfect key lock could give: other turns, another noise, and the tails of the drums as they like.
    pub fn perfect(&self, song: &Song, long_tails: bool) -> Vec<Frame> {
        let taste = Taste { long_tails, turned: 3 + u64::from(long_tails), noise: 3 };
        song.draw(self.case.rate, &self.ride, self.frames, taste)
    }

    fn moment(&self, at: f64) -> Option<f64> {
        let rate = f64::from(self.case.rate);
        self.ride.when(at * rate, self.frames).map(|n| n / rate)
    }

    /// How many turns a note has made at each frame. Without key lock it turns as the track does.
    fn turns(&self, note: &Note, record: bool) -> Option<(usize, Vec<f64>)> {
        let rate = f64::from(self.case.rate);
        let (first, mut turns) = note.turns(rate, &self.ride, self.frames)?;
        if record {
            for (i, turns) in turns.iter_mut().enumerate() {
                *turns = note.hz * (self.ride.place((first + i) as i64) / rate - note.at);
            }
        }
        Some((first, turns))
    }

    /// Measures what a player made. `record` says that it plays without key lock.
    pub fn listen(&self, heard: &[Frame], record: bool) -> Vec<Observation> {
        let mut found = Vec::new();
        let mut note = |name: &str, value: f64, what: String| {
            found.push(Observation { line: line(name), zone: self.case.zone(), value, what });
        };
        match self.case.part {
            Part::Close => self.attacks(heard, "close", &mut note),
            Part::Rolls => {
                self.attacks(heard, "roll", &mut note);
                self.under_roll(heard, &mut note);
            }
            Part::Notes => self.notes(heard, &mut note),
            Part::Voice => self.voice(heard, false, &mut note),
            Part::VoiceInMix => self.voice(heard, true, &mut note),
            Part::Sides => self.sides(heard, record, &mut note),
            Part::Loud => self.loud(heard, &mut note),
            Part::Dense => self.dense(heard, "dense mix", &mut note),
            Part::DenseMono => self.dense(heard, "dense mono mix", &mut note),
            Part::Pads => self.pads(heard, "pads", &mut note),
            Part::PadsMono => self.pads(heard, "mono pads", &mut note),
            Part::Moving => {
                self.attacks(heard, "moving", &mut note);
                self.under_roll(heard, &mut note);
            }
        }
        found
    }

    fn attacks(&self, heard: &[Frame], name: &str, note: &mut dyn FnMut(&str, f64, String)) {
        let drums: Vec<_> = self.song.drums.iter().filter_map(|drum| Some((drum, self.moment(drum.at)?))).collect();
        // Close to the end, the sound stops too early for a look.
        let last = self.frames as f64 / f64::from(self.case.rate) - 0.05;
        let at: Vec<f64> = drums.iter().map(|(_, moment)| *moment).take_while(|moment| *moment < last).collect();
        for attack in attacks(&Edges::new(heard, self.case.rate), &self.edges, &self.quiet, &at) {
            let i = attack.which;
            let gap = if i == 0 { f64::INFINITY } else { (drums[i].0.at - drums[i - 1].0.at) * 1000.0 };
            let what = || {
                let before = if i == 0 { "nothing".to_owned() } else { format!("{:?}", drums[i - 1].0.kind) };
                format!("{:?} at {:.3} s of the track, {gap:.1} ms after {before}", drums[i].0.kind, drums[i].0.at)
            };
            note(&format!("{name}: attacks lost"), f64::from(u8::from(attack.lost)), what());
            if !attack.lost {
                note(&format!("{name}: attacks off their time"), attack.late, what());
            }
            note(&format!("{name}: attacks louder or softer"), attack.louder, what());
        }
    }

    /// The pitch and level of one note between two moments, given in seconds after its start.
    fn tune(&self, heard: &Slow, which: usize, from: f64, to: f64) -> Option<ear::Found> {
        let note = &self.song.notes[which];
        let (start, end) = (self.moment(note.at)?, self.moment(note.at + note.length - note.release)?);
        let (from, to) = (start + from, (start + to).min(end));
        let rate = f64::from(self.case.rate);
        let volume = |note: &Note, at: f64| note.volume(self.ride.place((at * rate) as i64) / rate - note.at);
        let volumes: Vec<Box<dyn Fn(f64) -> f64>> = self
            .song
            .notes
            .iter()
            .map(|note| Box::new(move |at: f64| volume(note, at)) as Box<dyn Fn(f64) -> f64>)
            .collect();
        // A kick ends near 50 Hz, right on a bass. Under one, a bass is known by its overtones.
        let kicks = self.song.drums.iter().filter(|drum| drum.kind == song::Kind::Kick);
        let mut kicks = kicks.filter_map(|kick| self.moment(kick.at));
        let lowest = if kicks.any(|kick| kick < to && kick > from - 0.3) { 100.0 } else { 0.0 };
        let tone = |i: usize| {
            let note = &self.song.notes[i];
            Tone { hz: note.hz, overtones: &note.overtones, lowest, volume: &*volumes[i] }
        };
        let place = |at: f64| self.ride.place((at * rate) as i64) / rate;
        let others: Vec<Tone> = (0..volumes.len())
            .filter(|&i| i != which)
            .filter(|&i| {
                let other = &self.song.notes[i];
                other.at < place(to) && other.at + other.length > place(from)
            })
            .map(tone)
            .collect();
        fit(heard, &self.slow, &self.drums, &tone(which), &others, from, to)
    }

    fn describe(&self, note: &Note) -> String {
        let near = self.song.drums.iter().filter(|drum| (drum.at - note.at).abs() < 0.001);
        let with: Vec<String> = near.map(|drum| format!("{:?}", drum.kind)).collect();
        let with = if with.is_empty() { String::new() } else { format!(", starts with {}", with.join(" and ")) };
        format!("{:.1} Hz at {:.3} s of the track{with}", note.hz, note.at)
    }

    fn notes(&self, heard: &[Frame], note: &mut dyn FnMut(&str, f64, String)) {
        let heard = Slow::new(heard, self.case.rate);
        for (which, this) in self.song.notes.iter().enumerate() {
            let what = || self.describe(this);
            let long = this.length / 1.2;
            if self.moment(this.at + this.length).is_none() || this.at < 0.15 {
                continue;
            }
            if long > 0.24
                && let Some(found) = self.tune(&heard, which, 0.100, 0.420)
            {
                note("notes: out of tune after 100 ms", found.cents, what());
                note("notes: louder or softer", found.louder, what());
            }
            if let Some(found) = self.tune(&heard, which, 0.008, 0.108) {
                note("notes: out of tune in the first 100 ms", found.cents, what());
            }
            if this.hz > 100.0 || long < 0.24 {
                continue;
            }
            // The first moment from which on it stays in tune.
            let off = |i: i32| {
                let from = f64::from(i) * 0.015;
                self.tune(&heard, which, from, from + 0.060).map(|found| found.cents.abs() > 30.0)
            };
            let all: Vec<Option<bool>> = (0..=12).map(off).collect();
            if all.contains(&None) {
                continue;
            }
            let wrong = all.iter().rposition(|off| *off == Some(true));
            note("notes: in tune after", wrong.map_or(0.0, |i| (i + 1) as f64 * 15.0), what());
        }
    }

    /// Held notes under a roll or while the tempo moves, 0.3 s at a time.
    fn under_roll(&self, heard: &[Frame], note: &mut dyn FnMut(&str, f64, String)) {
        let heard = Slow::new(heard, self.case.rate);
        let name = if self.case.part == Part::Moving { "moving" } else { "roll" };
        for (which, this) in self.song.notes.iter().enumerate() {
            let mut from = 0.12;
            while from + 0.30 < this.length / 1.17 {
                if self.moment(this.at + 1.17 * (from + 0.31)).is_none() {
                    break;
                }
                if let Some(found) = self.tune(&heard, which, from, from + 0.30) {
                    let what = || format!("{}, {from:.2} s after its start", self.describe(this));
                    note(&format!("{name}: note out of tune"), found.cents, what());
                    note(&format!("{name}: note louder or softer"), found.louder, what());
                }
                from += 0.30;
            }
        }
    }

    fn voice(&self, heard: &[Frame], in_mix: bool, note: &mut dyn FnMut(&str, f64, String)) {
        let name = if in_mix { "voice in a mix" } else { "voice" };
        for this in self.song.notes.iter().filter(|note| note.mouth) {
            let Some((first, turns)) = self.turns(this, false) else { continue };
            for sung in follow(heard, &self.wanted[0], self.case.rate, first, &turns) {
                let what = || format!("{}, {:.2} s after its start", self.describe(this), sung.at);
                note(&format!("{name}: out of tune"), sung.cents, what());
                note(&format!("{name}: louder or softer"), sung.louder, what());
            }
        }
        if !in_mix {
            self.air(&Edges::new(heard, self.case.rate), note);
        }
    }

    /// Each S, 10 ms at a time from just before it until just after it, and the breath, 0.1 s at a time.
    fn air(&self, heard: &Edges, note: &mut dyn FnMut(&str, f64, String)) {
        for air in &self.song.airs {
            let (Some(from), Some(to)) = (self.moment(air.at), self.moment(air.at + air.length)) else { continue };
            let what = |at: f64| format!("{:.3} s after the one at {:.3} s of the track", at - from, air.at);
            let (name, bands, first, last, step) = if air.breath {
                ("voice: breath louder or softer", ear::HIGHEST, from + 0.05, to - 0.05, 0.1)
            } else {
                ("voice: S louder or softer", ear::HIGH, (from - 0.03).max(0.0), to, 0.01)
            };
            let loud = high_power(&self.edges[0], bands, from, to);
            let mut at = first;
            while at + step <= last {
                note(name, highs(heard, &self.edges, bands, loud, at, at + step), what(at));
                at += step;
            }
        }
    }

    fn sides(&self, heard: &[Frame], record: bool, note: &mut dyn FnMut(&str, f64, String)) {
        let rate = f64::from(self.case.rate);
        let size = (0.160 * rate) as usize;
        for this in &self.song.notes {
            let one = this.sides.iter().position(|&side| side == 0.0);
            if one.is_none() && this.wide == 0.0 {
                continue;
            }
            let (Some((first, turns)), Some((_, right))) = (self.turns(this, record), self.turns(this, false)) else {
                continue;
            };
            let edge = (0.020 * rate) as usize;
            for from in (edge..turns.len().saturating_sub(size + edge)).step_by(size / 2) {
                let part = first + from..first + from + size;
                let what = || format!("{}, {:.2} s after its start", self.describe(this), from as f64 / rate);
                for overtone in 1..=this.overtones.len() {
                    let now = turned_back(&heard[part.clone()], &turns[from..], overtone as f64);
                    let wanted = turned_back(&self.wanted[0][part.clone()], &right[from..], overtone as f64);
                    if let Some(empty) = one {
                        // Drums in the middle are on that side too, so what is right there doesn't count.
                        let there = (now[empty].norm_sq() - 2.0 * wanted[empty].norm_sq()).max(0.0);
                        let leak = 10.0 * (there / wanted[1 - empty].norm_sq() + 1e-6).log10();
                        note("sides: heard on the other side", leak, what());
                    } else {
                        // While a kick is loud at this pitch, it hides the sides of the note.
                        let still = turned_back(&self.still[part.clone()], &right[from..], overtone as f64);
                        let hidden =
                            (0..2).any(|side| wanted[side].sub(still[side]).norm_sq() > 0.003 * still[side].norm_sq());
                        if hidden {
                            continue;
                        }
                        let apart = |sides: [_; 2]| ear::between(sides[1], sides[0]);
                        let turned = apart(now) - apart(wanted);
                        note("sides: turned against each other", 360.0 * (turned - turned.round()), what());
                        let balance = |sides: [Complex; 2]| {
                            10.0 * ((sides[0].norm_sq() + 1e-15) / (sides[1].norm_sq() + 1e-15)).log10()
                        };
                        note("sides: one gets louder than the other", balance(now) - balance(wanted), what());
                    }
                }
            }
        }
        let edges = Edges::new(heard, self.case.rate);
        for drum in &self.song.drums {
            let Some(empty) = drum.sides.iter().position(|&side| side == 0.0) else { continue };
            let Some(at) = self.moment(drum.at) else { continue };
            let there = |edges: &Edges, side: usize| edges.side(3, side, at - 0.005, at + 0.020);
            let more = (there(&edges, empty) - 2.0 * there(&self.edges[0], empty)).max(0.0);
            let leak = 10.0 * (more / there(&self.edges[0], 1 - empty) + 1e-6).log10();
            note("sides: heard on the other side", leak, format!("{:?} at {:.3} s of the track", drum.kind, drum.at));
        }
    }

    /// How loud each beat is for the ear, in dB.
    fn loud_beats(&self, sound: &[Frame]) -> Vec<f64> {
        let rate = f64::from(self.case.rate);
        let beats: Vec<f64> = self.song.beats.iter().filter_map(|&beat| self.moment(beat)).collect();
        let part = |pair: &[f64]| (pair[0] * rate) as usize..(pair[1] * rate) as usize;
        beats.windows(2).map(|pair| loudness(&sound[part(pair)], self.case.rate)).collect()
    }

    fn loud(&self, heard: &[Frame], note: &mut dyn FnMut(&str, f64, String)) {
        let highest = |sound: &[Frame]| sound.iter().flatten().fold(0.0_f32, |most, side| most.max(side.abs()));
        let end = (self.ride.place(self.frames as i64) as usize).min(self.track.len());
        let peak = 20.0 * f64::from(highest(heard) / highest(&self.track[..end])).log10();
        note("loud mix: highest peak", peak, "the whole mix".into());
        for (i, (now, (low, high))) in self.loud_beats(heard).into_iter().zip(&self.beats).enumerate() {
            let what = format!("the beat at {:.3} s of the track", self.song.beats[i]);
            note("loud mix: a beat gets louder or softer", now - now.clamp(*low, *high), what);
        }
        let apart = |wanted: &Vec<Frame>| distance(heard, wanted, self.case.rate);
        let nearer = self.wanted.iter().map(apart).fold(f64::INFINITY, f64::min);
        note("loud mix: distance to perfect", nearer, "the whole mix".into());
    }

    /// When the kicks of a beat come, without the first one, which has nothing before it.
    fn kicks(&self) -> Vec<f64> {
        let last = self.frames as f64 / f64::from(self.case.rate) - 0.05;
        self.song.beats.iter().skip(1).filter_map(|&beat| self.moment(beat)).take_while(|&at| at < last).collect()
    }

    /// Each kick against perfect sounds: how far it rises above what is just before it, and how loud it is. Too much is as
    /// wrong as too little.
    fn dense(&self, heard: &[Frame], name: &str, note: &mut dyn FnMut(&str, f64, String)) {
        let now = ear::kicked(heard, self.case.rate, &self.kicks());
        for (i, now) in now.iter().enumerate() {
            for (band, (low, high)) in ear::KICK.iter().enumerate() {
                let what = || format!("{low} to {high} Hz, the kick at {:.3} s of the track", self.song.beats[i + 1]);
                let mut compare = |of: fn(&Kicked) -> f64, middle: Option<&str>, one: &str| {
                    let right = || self.kicked.iter().map(|sound| of(&sound[i][band]));
                    let now = of(&now[band]);
                    if let Some(middle) = middle {
                        let mean = right().sum::<f64>() / right().count() as f64;
                        note(&format!("{name}: {middle}"), now - mean, what());
                    }
                    // Notes swing against each other in many right ways, so one kick must be outside all of them.
                    let (least, most) =
                        (right().fold(f64::INFINITY, f64::min), right().fold(f64::NEG_INFINITY, f64::max));
                    note(&format!("{name}: {one}"), now - now.clamp(least, most), what());
                };
                // Below 60 Hz one wave takes longer than the time before the kick, so only the level says something.
                let rise = [None, Some("kicks rise, 60 to 120 Hz"), Some("kicks rise, 120 to 300 Hz")][band];
                if rise.is_some() {
                    compare(|kick| kick.rise, rise, "one kick rises less or more");
                }
                let level = (band == 0).then_some("level of kicks below 60 Hz");
                compare(|kick| kick.level, level, "one kick louder or softer");
            }
        }
    }

    /// Each partial of a held chord by itself, 0.3 s at a time: how far its pitch is off, and how far its level is from its
    /// own middle. A chord is only steady when all of them are.
    fn pads(&self, heard: &[Frame], name: &str, note: &mut dyn FnMut(&str, f64, String)) {
        const SIZE: f64 = 0.300;
        const STEP: f64 = 0.050;
        /// How many Hz a partial is looked for on each side of its place. The next one is at least twice as far away.
        const AROUND: f64 = 7.0;
        let heard = Slow::new(heard, self.case.rate);
        let end = self.frames as f64 / f64::from(self.case.rate);
        for this in &self.song.notes {
            let Some(start) = self.moment(this.at) else { continue };
            // Not its first moment: how a note starts is asked in another part.
            let (from, to) = (start + 0.15, self.moment(this.at + this.length).unwrap_or(end) - 0.05);
            let over = self.song.drums.first().is_some_and(|kick| kick.at <= this.at);
            let name = format!("{name}{}", if over { " over soft kicks" } else { "" });
            let moments: Vec<f64> =
                (0..).map(|i| from + f64::from(i) * STEP).take_while(|at| at + SIZE <= to).collect();
            for (n, level) in (1..).map(f64::from).zip(&this.overtones) {
                let hz = n * this.hz;
                // Two partials that are close swing against each other, also when all is right.
                let near = |other: &Note| {
                    (1..=other.overtones.len()).filter(|&n| (n as f64 * other.hz - hz).abs() < 2.0 * AROUND).count()
                };
                let chord = self.song.notes.iter().filter(|other| other.at == this.at);
                // One that is 25 dB softer than the note is not heard.
                if hz > 1150.0 || *level < 0.056 * this.overtones[0] || chord.map(near).sum::<usize>() > 1 {
                    continue;
                }
                let what = |i: usize| {
                    format!("{hz:.0} Hz of {}, {:.2} s after its start", self.describe(this), moments[i] - start)
                };
                let cents = |off: f64| 1200.0 * (1.0 + off / hz).log2();
                for side in 0..2 {
                    let wave = |i: usize, off: f64| ear::partial(&heard, side, hz + off, moments[i], SIZE);
                    // At each moment: how many Hz it is off, about, how large it is there, and whether there is any of it.
                    let found: Vec<Option<(f64, f64, bool)>> = (0..moments.len())
                        .map(|i| {
                            let power = |sound| ear::partial(sound, side, hz, moments[i], SIZE).norm_sq();
                            let right = power(&self.slow);
                            // Where a kick is heard at this pitch, it hides the note.
                            if self.drums.iter().any(|drums| power(drums) > 0.0025 * right) {
                                return None;
                            }
                            let mut best = (0.0, wave(i, 0.0).norm_sq());
                            if best.1 < 0.5 * right {
                                let around = (-7..=7).map(|off| f64::from(off) / 7.0 * AROUND);
                                let all = around.map(|off| (off, wave(i, off).norm_sq()));
                                best = all.fold(best, |best, now| if now.1 > best.1 { now } else { best });
                            }
                            Some((best.0, best.1.sqrt(), best.1 > 0.06 * right))
                        })
                        .collect();
                    let count = found.iter().flatten().count().max(1) as f64;
                    let middle = found.iter().flatten().map(|(_, size, _)| size).sum::<f64>() / count;
                    for (i, now) in found.iter().enumerate() {
                        let Some((_, size, _)) = now else { continue };
                        note(
                            &format!("{name}: level moves"),
                            20.0 * ((size + 1e-9) / (middle + 1e-9)).log10(),
                            what(i),
                        );
                    }
                    for (i, four) in found.windows(4).enumerate() {
                        let Some(four) = four.iter().copied().collect::<Option<Vec<_>>>() else { continue };
                        let off = if four.iter().any(|now| now.2) {
                            // How far it turns against the pitch where it was found says the rest.
                            let turned = |i| ear::between(wave(i + 1, four[0].0), wave(i, four[0].0));
                            four[0].0 + (i..i + 3).map(turned).sum::<f64>() / (3.0 * STEP)
                        } else {
                            // It is further away than anybody looked.
                            AROUND
                        };
                        note(&format!("{name}: out of tune"), cents(off), what(i));
                    }
                }
            }
        }
    }

    /// The range in which a pitch is looked for, so a table can say that a number is at its end.
    pub const FAR: f64 = FAR;
}
