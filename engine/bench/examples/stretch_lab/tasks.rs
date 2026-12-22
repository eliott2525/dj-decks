//! What is played, and which measure listens to it.

use crate::lines::find;
use crate::memory;
use crate::{Player, Way};
use deck_bench::measure::stretch::{
    Again, COMMON_HZ, Driver, Hit, Laps, Loop, Material, Model, Piece, Ride, Taste, beats, distance, grain_times, hits,
    hollow, leak, level_off, louder, louder_band, louder_highs, loudness, play, rest, sides_apart, without_key_lock,
};
use deck_bench::measure::{cents, click, noise, pitch};
use deck_core::{Frame, Stretch};
use std::any::Any;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const PERCENTS: [f64; 11] = [-16.0, -8.0, -4.0, -1.0, -0.1, 0.0, 0.1, 1.0, 4.0, 8.0, 16.0];
const FEW: [f64; 5] = [-16.0, -4.0, 0.0, 4.0, 16.0];
const RATES: [u32; 2] = [48_000, 44_100];
/// Pure notes, the lowest and the highest that music has. None fits a whole number of times into a grain.
const NOTES: [f64; 11] = [40.3, 55.0, 82.4, 110.0, 220.0, 440.0, 987.8, 2489.0, 5021.0, 9973.0, 15_013.0];
/// From almost pure to music. The names are short, for a table with a column for each.
const HELD: [(&str, Piece); 11] = [
    ("bass", Piece::Bass),
    ("fifth", Piece::Fifth),
    ("chord", Piece::Chord),
    ("filter", Piece::FilterBass),
    ("chord-20", Piece::BassAndChord(-20.0)),
    ("chord-40", Piece::BassAndChord(-40.0)),
    ("2 notes", Piece::TwoNotes),
    ("4 notes", Piece::FourNotes),
    ("vibrato", Piece::Vibrato),
    ("pad", Piece::Pad),
    ("sidechn", Piece::BassUnderKick),
];
const HELD_SECONDS: f64 = 4.0;
const BLOCK: usize = 256;

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    pub fast: bool,
    pub hour: bool,
}

/// One number.
pub struct Found {
    pub line: &'static str,
    pub player: &'static str,
    /// The tempo, for a line that is measured at each one.
    pub percent: Option<f64>,
    pub rate: u32,
    /// The held sound, for a line that is measured with several.
    pub piece: &'static str,
    pub value: f64,
}

/// The tracks, made once for each rate.
pub struct Tracks {
    pub rate: u32,
    pieces: HashMap<String, Vec<Frame>>,
}

impl Tracks {
    pub fn new(rate: u32) -> Self {
        let pieces =
            [Piece::Kicks, Piece::KicksInMusic, Piece::Noise, Piece::Wide, Piece::Voice, Piece::Mix, Piece::NoisyMix];
        let made: Vec<(String, Vec<Frame>)> = std::thread::scope(|scope| {
            let making: Vec<_> = pieces
                .into_iter()
                .chain(NOTES.map(Piece::Note))
                .chain(HELD.map(|(_, piece)| piece))
                .map(|piece| {
                    let held = HELD.iter().any(|(_, held)| *held == piece);
                    let seconds = if held || matches!(piece, Piece::Note(_)) { 6 } else { 10 };
                    scope.spawn(move || (format!("{piece:?}"), piece.material(rate, seconds * rate as usize)))
                })
                .collect();
            making.into_iter().map(|made| made.join().expect("a test sound can always be made")).collect()
        });
        Self { rate, pieces: made.into_iter().collect() }
    }

    pub fn of(&self, piece: Piece) -> &Vec<Frame> {
        &self.pieces[&format!("{piece:?}")]
    }
}

/// One player at one rate, and what it was found to do.
struct Turn<'a> {
    player: Player,
    tracks: &'a Tracks,
    rate: u32,
    machine: Option<Box<dyn Stretch>>,
    percent: Option<f64>,
    piece: &'static str,
    found: Vec<Found>,
}

/// What each held sound must be like: by rate, tempo in tenths of a percent, and number in [`HELD`].
type Models = HashMap<(u32, i64, usize), OnceLock<Model>>;

/// What a job plays: everything at one tempo, or the sounds that have their own way through the track.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Job {
    Kicks(f64),
    Notes(f64),
    /// One of [`HELD`], by its number. All players share one model, so it is made only once.
    Held(f64, usize),
    Music(f64),
    Sides(f64),
    Moving(usize),
    Loops(f64),
    First,
    Minutes(f64),
}

fn text(problem: &(dyn Any + Send)) -> String {
    let known = problem.downcast_ref::<String>().cloned();
    known.or_else(|| problem.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "it stopped".into())
}

/// Measures every player. The times come last, one after the other, when nothing else of this program runs.
pub fn run(players: &[Player], options: Options) -> (Vec<Found>, Vec<String>) {
    let begun = Instant::now();
    let rates = if options.fast { &RATES[..1] } else { &RATES[..] };
    let percents = if options.fast { &FEW[..] } else { &PERCENTS[..] };
    let tracks: Vec<Tracks> = rates.iter().map(|&rate| Tracks::new(rate)).collect();

    let mut jobs = Vec::new();
    // The long ones first, so no processor waits for them at the end.
    if options.hour {
        jobs.push(Job::Minutes(60.0));
    }
    jobs.extend([Job::Moving(2), Job::Minutes(3.0), Job::Moving(1), Job::Moving(0), Job::First]);
    jobs.extend([-16.0, -4.0, 4.0, 16.0].map(Job::Loops));
    for &percent in percents {
        jobs.extend([Job::Kicks(percent), Job::Notes(percent), Job::Music(percent), Job::Sides(percent)]);
    }
    for which in 0..HELD.len() {
        jobs.extend(percents.iter().map(|&percent| Job::Held(percent, which)));
    }
    // The held sounds take the longest, so the second rate gets fewer tempos.
    let left_out = |tracks: &Tracks, job: &Job| matches!(job, Job::Held(percent, _) if tracks.rate != RATES[0] && !FEW.contains(percent));
    let models: Models = jobs
        .iter()
        .filter_map(|job| if let Job::Held(percent, which) = job { Some((*percent, *which)) } else { None })
        .flat_map(|(percent, which)| rates.iter().map(move |&rate| (rate, (percent * 10.0) as i64, which)))
        .map(|key| (key, OnceLock::new()))
        .collect();
    let all: Vec<(Player, &Tracks, Job)> = jobs
        .iter()
        .flat_map(|&job| tracks.iter().map(move |t| (t, job)))
        .filter(|(tracks, job)| !left_out(tracks, job))
        .flat_map(|(tracks, job)| players.iter().map(move |&player| (player, tracks, job)))
        .collect();

    let next = AtomicUsize::new(0);
    let done = Mutex::new((Vec::new(), Vec::new()));
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).div_ceil(2).min(6);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(&(player, tracks, job)) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let result = catch_unwind(AssertUnwindSafe(|| {
                        let mut turn = Turn::new(player, tracks);
                        turn.listen(job, &models);
                        turn.found
                    }));
                    let mut done = done.lock().expect("no thread stops while it holds this");
                    match result {
                        Ok(found) => done.0.extend(found),
                        Err(problem) => {
                            done.1.push(format!("{} at {} Hz, {job:?}: {}", player.name, tracks.rate, text(&*problem)));
                        }
                    }
                }
            });
        }
    });
    let (mut found, mut problems) = done.into_inner().expect("no thread stops while it holds this");
    for player in players.iter().filter(|p| matches!(p.way, Way::Machine(_))) {
        for tracks in &tracks {
            let result = catch_unwind(AssertUnwindSafe(|| {
                let mut turn = Turn::new(*player, tracks);
                turn.time_and_memory();
                turn.found
            }));
            match result {
                Ok(times) => found.extend(times),
                Err(problem) => {
                    problems.push(format!("{} at {} Hz, times: {}", player.name, tracks.rate, text(&*problem)));
                }
            }
        }
    }
    if !memory::SEES_ALL {
        println!("On this system, memory that a C++ library reserves can't be seen.");
    }
    println!("{} numbers in {:.0} s, on {threads} threads.\n", found.len(), begun.elapsed().as_secs_f64());
    (found, problems)
}

impl<'a> Turn<'a> {
    fn new(player: Player, tracks: &'a Tracks) -> Self {
        let rate = tracks.rate;
        let machine = if let Way::Machine(make) = player.way { Some(make(rate)) } else { None };
        Self { player, tracks, rate, machine, percent: None, piece: "", found: Vec::new() }
    }

    fn note(&mut self, line: &'static str, value: f64) {
        let (percent, player, rate) = (self.percent, self.player.name, self.rate);
        // A name with a mistake in it stops here, and can't get lost.
        let line = find(line).name;
        self.found.push(Found { line, player, percent, rate, piece: self.piece, value });
    }

    fn frames(&self, seconds: f64) -> usize {
        (seconds * f64::from(self.rate)) as usize
    }

    /// Plays a piece. `turns` says how a loop runs, when `material` is a loop.
    fn sound(
        &mut self,
        piece: Piece,
        material: &dyn Material,
        ride: &Ride,
        frames: usize,
        turns: Option<Loop>,
    ) -> Vec<Frame> {
        match (&mut self.machine, self.player.way) {
            (Some(machine), _) => play(machine.as_mut(), material, ride, frames),
            (None, Way::Record) => without_key_lock(material, ride, frames),
            _ => piece.direct(self.rate, ride, frames, turns, Taste { whole_drums: true, turn: 0.15, apart: 1.7 }),
        }
    }

    fn listen(&mut self, job: Job, models: &Models) {
        match job {
            Job::Kicks(percent) => self.kicks(percent),
            Job::Notes(percent) => self.notes(percent),
            Job::Held(percent, which) => self.held(percent, which, models),
            Job::Music(percent) => self.music(percent),
            Job::Sides(percent) => self.sides(percent),
            Job::Moving(which) => self.moving(which),
            Job::Loops(percent) => self.loops(percent),
            Job::First => self.first(),
            Job::Minutes(minutes) => self.minutes(minutes),
        }
    }

    /// The names of the lines, in this order: lands, rises slower, first 5 ms, missing or twice.
    fn note_hits(&mut self, found: &[Hit], lines: [&'static str; 4]) {
        // A missing kick is the worst on every line. Leaving it out would make its player look better.
        for hit in found {
            self.note(lines[0], hit.late);
            self.note(lines[1], if hit.missing() { f64::NAN } else { hit.rise.max(0.0) });
            self.note(lines[2], hit.attack);
        }
        // Without one single kick there is nothing to be good at.
        let lost = if found.is_empty() { 1 } else { found.iter().filter(|h| h.missing() || h.twice()).count() };
        self.note(lines[3], lost as f64);
    }

    fn kicks(&mut self, percent: f64) {
        self.percent = Some(percent);
        let ride = Ride::steady(0.0, percent);
        let frames = self.frames(6.0);
        for (piece, alone) in [(Piece::Kicks, true), (Piece::KicksInMusic, false)] {
            let track = self.tracks.of(piece);
            let sound = self.sound(piece, track, &ride, frames, None);
            let wanted = piece.direct(self.rate, &ride, frames, None, Taste::default());
            // The last half second is left out: a kick must be there as a whole.
            let last = frames - self.rate as usize / 2;
            let at: Vec<f64> = beats(self.rate, track.len()).into_iter().filter_map(|b| ride.when(b, last)).collect();
            let found = hits(&sound, &wanted, self.rate, &at, alone);
            if alone {
                self.note_hits(
                    &found,
                    [
                        "kick: click lands",
                        "kick: click rises slower by",
                        "kick: first 5 ms louder by",
                        "kick: missing or heard twice",
                    ],
                );
                for hit in &found {
                    let heard = |value: f64| if hit.missing() { f64::NAN } else { value };
                    self.note("kick: body lands", hit.body_late);
                    for (line, before) in [
                        "kick: heard 1 to 5 ms before it",
                        "kick: heard 5 to 20 ms before it",
                        "kick: heard 20 to 40 ms before it",
                    ]
                    .into_iter()
                    .zip(hit.early)
                    {
                        self.note(line, heard(before));
                    }
                    self.note("kick: first 80 ms louder by", hit.level);
                    self.note("kick: loudest click elsewhere", heard(hit.echo));
                }
            } else {
                self.note_hits(
                    &found,
                    [
                        "in music: click lands",
                        "in music: click rises slower by",
                        "in music: click louder by",
                        "kick: missing or heard twice",
                    ],
                );
                for hit in &found {
                    self.note("in music: click just before it", if hit.missing() { f64::NAN } else { hit.before });
                }
            }
        }
    }

    /// The piece of the track that a ride goes through.
    fn part(&self, piece: Piece, ride: &Ride, frames: usize) -> &'a [Frame] {
        let track: &'a [Frame] = self.tracks.of(piece);
        &track[ride.place(0) as usize..ride.place(frames as i64) as usize]
    }

    fn notes(&mut self, percent: f64) {
        self.percent = Some(percent);
        // Not from the very start, so the track is there on both sides of the first grain.
        let ride = Ride::steady(0.25 * f64::from(self.rate), percent);
        let frames = self.frames(2.0);
        for hz in NOTES {
            let piece = Piece::Note(hz);
            let sound = self.sound(piece, self.tracks.of(piece), &ride, frames, None);
            self.note("pure note: out of tune by", pitch(&sound, self.rate).map_or(f64::NAN, |now| cents(now, hz)));
            self.note("pure note: added", noise(&sound, self.rate).unwrap_or(f64::NAN));
            let louder = louder(&sound, self.part(piece, &ride, frames));
            self.note("pure note: louder by", louder);
        }
    }

    fn held(&mut self, percent: f64, which: usize, models: &Models) {
        self.percent = Some(percent);
        let (name, piece) = HELD[which];
        let ride = Ride::steady(0.25 * f64::from(self.rate), percent);
        let frames = self.frames(HELD_SECONDS);
        let key = (self.rate, (percent * 10.0) as i64, which);
        let model = models[&key].get_or_init(|| Model::new(piece, self.rate, &ride, frames));
        let sound = self.sound(piece, self.tracks.of(piece), &ride, frames, None);
        let found = model.compare(&sound);
        self.piece = name;
        self.note("held sounds: level moves by", found.moves);
        self.note("held sounds: added between notes", found.added);
        // Without key lock, the notes beat faster or slower together with their pitch. That is no roughness.
        if !matches!(self.player.way, Way::Record) {
            self.note("held sounds: roughness", found.rough);
        }
        self.piece = "";
    }

    fn music(&mut self, percent: f64) {
        self.percent = Some(percent);
        let ride = Ride::steady(0.0, percent);
        let frames = self.frames(6.0);
        for (piece, line) in
            [(Piece::Mix, "full mix: distance to perfect"), (Piece::Voice, "voice alone: distance to perfect")]
        {
            let track = self.tracks.of(piece);
            let sound = self.sound(piece, track, &ride, frames, None);
            let wanted = piece.direct(self.rate, &ride, frames, None, Taste::default());
            let far = distance(&sound, &wanted, self.rate);
            self.note(line, far);
            if percent == 0.0 && piece == Piece::Mix && !matches!(self.player.way, Way::Perfect) {
                self.percent = None;
                self.note("0%: what differs from the track", rest(&sound, track));
                self.note("0%: distance to the track", far);
                self.percent = Some(percent);
            }
        }
    }

    fn sides(&mut self, percent: f64) {
        self.percent = Some(percent);
        let ride = Ride::steady(0.25 * f64::from(self.rate), percent);
        let frames = self.frames(4.0);
        for (piece, wide) in [(Piece::Noise, false), (Piece::Wide, true)] {
            let sound = self.sound(piece, self.tracks.of(piece), &ride, frames, None);
            let part = self.part(piece, &ride, frames);
            if wide {
                self.note("wide sound: mono sum louder by", hollow(&sound, part, self.rate));
            } else {
                self.note("noise: louder by", louder(&sound, part));
                self.note("noise: worst band louder by", louder_band(&sound, part, self.rate));
            }
        }
        let sound = self.sound(Piece::NoisyMix, self.tracks.of(Piece::NoisyMix), &ride, frames, None);
        let part = self.part(Piece::NoisyMix, &ride, frames);
        self.note("full mix: louder by", loudness(&sound, self.rate) - loudness(part, self.rate));
        self.note("full mix: highs louder by", louder_highs(&sound, part, self.rate));
        if matches!(self.player.way, Way::Perfect) {
            return;
        }
        let frames = self.frames(2.0);
        let mix = self.tracks.of(Piece::Mix);
        let same: Vec<Frame> = mix.iter().map(|frame| [frame[0], frame[0]]).collect();
        let sound = self.sound(Piece::Mix, &same, &ride, frames, None);
        self.note("same on both sides: apart", sides_apart(&sound));
        let left: Vec<Frame> = mix.iter().map(|frame| [frame[0], 0.0]).collect();
        let sound = self.sound(Piece::Mix, &left, &ride, frames, None);
        self.note("one side silent: heard there", leak(&sound));
    }

    fn moving(&mut self, which: usize) {
        let seconds = [6.0, 20.0, 60.0][which];
        let frames = self.frames(seconds);
        let percent = |now: f64| match which {
            // One move, in the middle of a beat.
            0 => {
                if now < 3.1 {
                    -16.0
                } else {
                    16.0
                }
            }
            1 => 32.0 * (now / seconds).min(1.0) - 16.0,
            // Back and forth, once in 4 seconds.
            _ => -16.0 * (std::f64::consts::TAU * now / 4.0).cos(),
        };
        let ride = Ride::moving(0.0, self.rate, frames, percent);
        let long = self.frames(seconds * 1.17 + 0.5);
        let track = Piece::Kicks.material(self.rate, long);
        let sound = self.sound(Piece::Kicks, &track, &ride, frames, None);
        let wanted = Piece::Kicks.direct(self.rate, &ride, frames, None, Taste::default());
        let last = frames - self.rate as usize / 2;
        let at: Vec<f64> = beats(self.rate, long).into_iter().filter_map(|b| ride.when(b, last)).collect();
        let mut found = Vec::new();
        // A few kicks at a time, so a long ride doesn't need a huge calculation.
        for kicks in at.chunks(12) {
            let from = kicks[0] as usize - self.rate as usize / 20;
            let to = (kicks[kicks.len() - 1] as usize + self.rate as usize * 9 / 20).min(frames);
            let near: Vec<f64> = kicks.iter().map(|kick| kick - from as f64).collect();
            found.extend(hits(&sound[from..to], &wanted[from..to], self.rate, &near, true));
        }
        self.note_hits(
            &found,
            [
                "tempo moves: click lands",
                "tempo moves: click rises slower by",
                "tempo moves: first 5 ms louder by",
                "tempo moves: missing or twice",
            ],
        );
        // The track begins with a cut, so this doesn't start at its first frame.
        let ride = Ride::moving(0.3 * f64::from(self.rate), self.rate, frames, percent);
        let track = Piece::Low.material(self.rate, long);
        let sound = self.sound(Piece::Low, &track, &ride, frames, None);
        self.note("tempo moves: clicks", click(&sound, self.rate).db);
    }

    fn loops(&mut self, percent: f64) {
        self.percent = Some(percent);
        let (rate, per_second) = (self.rate, f64::from(self.rate));
        let ride = Ride::steady(0.0, percent);
        let frames = self.frames(4.0);
        let track = self.tracks.of(Piece::Kicks);
        let first = beats(rate, track.len())[1];
        let beat = beats(rate, track.len())[2] - first;
        for length in [beat, beat / 2.0] {
            let shape = Loop { start: first.floor() as i64, length };
            let sound = self.sound(Piece::Kicks, &Laps::new(track, rate, shape), &ride, frames, Some(shape));
            let wanted = Piece::Kicks.direct(rate, &ride, frames, Some(shape), Taste::default());
            let last = frames - rate as usize / 2;
            let begun = std::iter::once(shape.start as f64).chain(shape.joins());
            let at: Vec<f64> = begun.map_while(|place| ride.when(place + first.fract(), last)).collect();
            let found = hits(&sound, &wanted, rate, &at, true);
            self.note_hits(
                &found,
                [
                    "loop: click lands",
                    "loop: click rises slower by",
                    "loop: first 5 ms louder by",
                    "loop: missing or twice",
                ],
            );
        }
        let start = self.frames(0.5) as i64;
        // The track begins with a cut, so these don't start at its first frame.
        let ride = Ride::steady(0.25 * per_second, percent);
        let low = Piece::Low.material(rate, self.frames(2.0));
        for length in [beat, beat / 2.0, 0.02 * per_second] {
            let shape = Loop { start, length };
            let sound = self.sound(Piece::Low, &Laps::new(&low, rate, shape), &ride, frames, Some(shape));
            self.note("loop: clicks at the join", click(&sound, rate).db);
        }
        // A whole number of waves, so a perfect loop is one endless note.
        for waves in [213.0, 106.0, 9.0] {
            let shape = Loop { start, length: waves / 440.0 * per_second };
            let piece = Piece::Note(440.0);
            let sound = self.sound(piece, &Laps::new(self.tracks.of(piece), rate, shape), &ride, frames, Some(shape));
            self.note("loop: added to a note", noise(&sound, rate).unwrap_or(f64::NAN));
        }
        for length in [beat, beat / 2.0] {
            // Here the notes don't fit, so the track itself gets quieter at the join. Only what is added to that counts.
            let shape = Loop { start, length };
            let laps = Laps::new(self.tracks.of(Piece::Bass), rate, shape);
            if self.machine.is_some() {
                let sound = self.sound(Piece::Bass, &laps, &ride, frames, Some(shape));
                let mut track = vec![[0.0; 2]; ride.place(frames as i64) as usize + 1];
                laps.read(0, &mut track);
                self.note("loop: level at the join off by", level_off(&sound, &track, rate, &ride));
            }
        }
    }

    fn first(&mut self) {
        let track = self.tracks.of(Piece::Kicks);
        let kick = beats(self.rate, track.len())[1];
        let frames = self.frames(0.4);
        for percent in [-16.0, -4.0, 0.0, 4.0, 16.0] {
            // The deck starts 2 ms before the cue point. The others are cue points set a bit early.
            for early in [2.0, 5.0, 12.0, 25.0] {
                let ride = Ride::steady(kick - early / 1000.0 * f64::from(self.rate), percent);
                let sound = self.sound(Piece::Kicks, track, &ride, frames, None);
                let wanted = Piece::Kicks.direct(self.rate, &ride, frames, None, Taste::default());
                let at: Vec<f64> = ride.when(kick, frames).into_iter().collect();
                let found = hits(&sound, &wanted, self.rate, &at, true);
                self.note_hits(
                    &found,
                    [
                        "first kick: click lands",
                        "first kick: click rises slower by",
                        "first kick: first 5 ms louder by",
                        "first kick: missing",
                    ],
                );
            }
        }
    }

    /// Plays one beat again and again, and looks at the last seconds. A machine that lets small errors add up is late by
    /// then.
    fn minutes(&mut self, minutes: f64) {
        let Some(machine) = &mut self.machine else { return };
        let rate = self.rate;
        // A whole number of frames, so the track can repeat.
        let beat = (beats(rate, rate as usize)[1] - beats(rate, rate as usize)[0]).round();
        let track = Again(&Piece::Kicks.material(rate, beat as usize));
        let ride = Ride::steady(0.0, 7.3);
        let mut driver = Driver::new(machine.as_mut(), &track, &ride);
        let (total, kept) = ((minutes * 60.0 * f64::from(rate)) as usize, 4 * rate as usize);
        let (mut made, mut sound) = (0, Vec::with_capacity(kept + 8192));
        while made < total {
            let part = driver.next(&mut |grain| grain());
            made += part.len();
            if made > total - kept {
                sound.extend_from_slice(part);
            }
        }
        let start = ride.place((made - sound.len()) as i64);
        // The same moment, counted from a beat that is near.
        let ride = Ride::steady(start.rem_euclid(beat), 7.3);
        let shape = Loop { start: 0, length: beat };
        let wanted = Piece::Kicks.direct(rate, &ride, sound.len(), Some(shape), Taste::default());
        let first = 0.25 * f64::from(rate);
        let last = sound.len() - rate as usize / 2;
        // The first one may have begun before the piece that was kept.
        let at: Vec<f64> = (1..).map_while(|lap| ride.when(first + f64::from(lap) * beat, last)).collect();
        for hit in hits(&sound, &wanted, rate, &at, true) {
            self.note("after minutes: click lands", hit.late);
        }
    }

    fn time_and_memory(&mut self) {
        const GRAINS: usize = 400;
        let mix = self.tracks.of(Piece::Mix);
        let rate = self.rate;
        let Some(machine) = &mut self.machine else { return };
        let machine = machine.as_mut();
        let hop = machine.hop();
        // Loud music that stops at once, and a fade-out whose last numbers are the smallest that exist.
        let stop: Vec<Frame> =
            mix.iter().take(rate as usize).copied().chain(vec![[0.0; 2]; 9 * rate as usize]).collect();
        let fade: Vec<Frame> = mix
            .iter()
            .enumerate()
            .map(|(i, frame)| {
                let volume = 10.0_f64.powf(-25.0 * i as f64 / f64::from(rate));
                frame.map(|side| (f64::from(side) * volume) as f32)
            })
            .collect();
        // A block of the sound card can need more than one grain.
        let block = BLOCK as f64 / f64::from(rate) * 1e9;
        let in_block = BLOCK.div_ceil(hop) as f64;
        let mut found = Vec::new();
        let mut slowest = 0;
        for (line, track, from) in [
            ("slowest grain, share of a block", mix, 0.5),
            ("the same in silence", &stop, 0.9),
            ("the same in a fade-out", &fade, 1.2),
        ] {
            for percent in [-16.0, -8.0, 0.0, 8.0, 16.0] {
                let ride = Ride::steady(from * f64::from(rate), percent);
                let times = grain_times(machine, track, &ride, GRAINS, 9);
                let worst = times.into_iter().max().unwrap_or(0);
                slowest = slowest.max(worst);
                found.push((line, 100.0 * in_block * worst as f64 / block));
            }
        }

        // Every kind of grain: steady, still, as fast as the interface allows, after a new begin, and in silence.
        let mut times = 0;
        for (track, percent) in [(mix, 8.0), (mix, -100.0), (mix, 100.0), (&stop, -5.0), (&fade, 3.0)] {
            let ride = Ride::steady(0.9 * f64::from(rate), percent);
            let mut driver = Driver::new(machine, track, &ride);
            for _ in 0..200 {
                driver.next(&mut |grain| times += memory::count(grain));
            }
            times += memory::count(|| machine.begin());
        }
        found.push(("memory reserved or freed, times", times as f64));

        let ms = |frames: usize| 1000.0 * frames as f64 / f64::from(rate);
        found.push(("reach, each side", ms(machine.reach())));
        found.push(("lead grains", machine.lead() as f64));
        found.push(("lead, in sound", ms(machine.lead() * hop)));
        found.push(("lead made at once, share of a block", 100.0 * (machine.lead() * slowest as usize) as f64 / block));
        for (line, value) in found {
            self.note(line, value);
        }
    }
}

// Every held sound is made of these, so a loop of the bass is only seamless when it is a multiple of them.
const _: () = assert!(COMMON_HZ == 27.5);
