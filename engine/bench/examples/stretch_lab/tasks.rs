//! What is played, and which measure listens to it.

use crate::lines::find;
use crate::memory;
use crate::{Player, Way};
use deck_bench::measure::stretch::exam::{self, Dice, Kind, Sound};
use deck_bench::measure::stretch::{
    Again, Driver, Hit, Laps, Loop, Material, Model, Piece, Ride, Taste, beside_stabs, distance, grain_times, hits,
    hollow, leak, level_off, louder, louder_band, louder_highs, loudness, play, rest, sides_apart, through_kicks,
    under_kicks, without_key_lock,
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
    /// Other sounds, chosen by this number.
    pub exam: Option<u64>,
}

/// Everything that is played. The fixed set is always the same, and an exam depends on its seed.
struct Set {
    exam: Option<u64>,
    percents: Vec<f64>,
    notes: Vec<f64>,
    /// The kicks, and whether there is nothing but kicks.
    kicks: Vec<(Piece, bool)>,
    /// The kick for loops and for a tempo that moves: one on every beat.
    house: Piece,
    held: Vec<(&'static str, Piece)>,
    mixes: Vec<(Piece, &'static str)>,
    noisy: Piece,
    noise: Piece,
    wide: Piece,
    low: Piece,
    under: Piece,
    through: Piece,
    stabs: Piece,
    /// A held bass and a pure note for loops.
    loop_bass: Piece,
    loop_hz: f64,
    /// How many waves of that note each loop has.
    waves: [f64; 3],
    /// Where a loop starts: before which kick, and how many ms before it. Loops of held sounds start at a second.
    loop_from: (usize, f64),
    loop_second: f64,
    /// The shortest loop, in seconds.
    short: f64,
    loop_percents: Vec<f64>,
    first_percents: Vec<f64>,
    moves: [Move; 3],
    minutes_percent: f64,
}

/// A tempo that moves, over some seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Path {
    /// From one to the other at once, at this second.
    AtOnce(f64),
    /// Slowly, from the start to the end.
    Slowly,
    /// Back and forth, once in so many seconds.
    Around(f64),
}

#[derive(Debug, Clone, Copy)]
struct Move {
    seconds: f64,
    from: f64,
    to: f64,
    way: Path,
}

impl Move {
    fn percent(self, now: f64) -> f64 {
        let part = match self.way {
            Path::AtOnce(moment) => f64::from(u8::from(now >= moment)),
            Path::Slowly => (now / self.seconds).min(1.0),
            Path::Around(every) => 0.5 - 0.5 * (std::f64::consts::TAU * now / every).cos(),
        };
        self.from + (self.to - self.from) * part
    }
}

const MIX: &str = "full mix: distance to perfect";
const VOICE: &str = "voice alone: distance to perfect";

impl Set {
    fn fixed(fast: bool) -> Self {
        let whole = |seconds, way| Move { seconds, from: -16.0, to: 16.0, way };
        Self {
            exam: None,
            percents: if fast { FEW.to_vec() } else { PERCENTS.to_vec() },
            notes: NOTES.to_vec(),
            kicks: vec![(Piece::Kicks, true), (Piece::KicksInMusic, false)],
            house: Piece::Kicks,
            held: HELD.to_vec(),
            mixes: vec![(Piece::Mix, MIX), (Piece::Voice, VOICE)],
            noisy: Piece::NoisyMix,
            noise: Piece::Noise,
            wide: Piece::Wide,
            low: Piece::Low,
            under: Piece::UnderKick,
            through: Piece::ThroughKicks,
            stabs: Piece::Stabs,
            loop_bass: Piece::Bass,
            loop_hz: 440.0,
            waves: [213.0, 106.0, 9.0],
            loop_from: (1, 0.0),
            loop_second: 0.5,
            short: 0.02,
            loop_percents: vec![-16.0, -4.0, 4.0, 16.0],
            first_percents: FEW.to_vec(),
            // One move in the middle of a beat, a slow one, and back and forth.
            moves: [whole(6.0, Path::AtOnce(3.1)), whole(20.0, Path::Slowly), whole(60.0, Path::Around(4.0))],
            minutes_percent: 7.3,
        }
    }

    fn exam(seed: u64) -> Self {
        let piece = |kind| Piece::Exam(Sound { kind, seed });
        let mut dice = Dice::new(seed, 2);
        let percents = exam::percents(seed);
        let some = |numbers: [usize; 4]| numbers.map(|i| percents[i]).to_vec();
        let loop_hz = dice.hz(250.0, 700.0);
        let near = |dice: &mut Dice, length: f64| (length * dice.from(0.8, 1.2) * loop_hz).round();
        let ways = [Path::AtOnce(dice.from(2.0, 4.5)), Path::Slowly, Path::Around(dice.from(2.5, 7.0))];
        let seconds = [6.0, 12.0, 20.0];
        let moves = [0, 1, 2].map(|i| {
            let (one, other) = (dice.from(-16.0, -6.0), dice.from(6.0, 16.0));
            let (from, to) = if dice.from(0.0, 1.0) < 0.5 { (one, other) } else { (other, one) };
            Move { seconds: seconds[i], from, to, way: ways[i] }
        });
        Self {
            exam: Some(seed),
            // Two notes in each part of what is heard, from 38 Hz to 15 kHz.
            notes: (0..9).map(|i| dice.hz(38.0 * 1.94_f64.powi(i), 38.0 * 1.94_f64.powi(i + 1))).collect(),
            kicks: vec![
                (piece(Kind::Kicks(0)), true),
                (piece(Kind::Kicks(1)), true),
                (piece(Kind::Kicks(2)), true),
                (piece(Kind::KicksInMusic(0)), false),
                (piece(Kind::KicksInMusic(2)), false),
                (piece(Kind::KicksWithBass), false),
            ],
            house: piece(Kind::House),
            held: exam::HELD.iter().zip(0..).map(|(name, i)| (*name, piece(Kind::Held(i)))).collect(),
            mixes: vec![
                (piece(Kind::Mix(0)), MIX),
                (piece(Kind::Mix(1)), MIX),
                (piece(Kind::Mix(2)), MIX),
                (piece(Kind::Voice), VOICE),
            ],
            noisy: piece(Kind::NoisyMix),
            noise: piece(Kind::Noise),
            wide: piece(Kind::Wide),
            low: piece(Kind::Low),
            under: piece(Kind::UnderKick),
            through: piece(Kind::ThroughKicks),
            stabs: piece(Kind::Stabs),
            loop_bass: piece(Kind::Held(7)),
            loop_hz,
            waves: [near(&mut dice, 0.5), near(&mut dice, 0.25), near(&mut dice, 0.022)],
            loop_from: (dice.pick(&[1, 2, 3]), dice.from(0.0, 20.0)),
            loop_second: dice.from(0.35, 0.9),
            short: dice.from(0.015, 0.035),
            // Numbers 1 to 12 are the tempos, from the smallest to the largest, each down and up.
            loop_percents: some([3, 6, 9, 12]),
            first_percents: some([2, 5, 10, 11]),
            moves,
            minutes_percent: percents[8],
            percents,
        }
    }

    fn pieces(&self) -> Vec<Piece> {
        let mut all: Vec<Piece> = self.notes.iter().map(|&hz| Piece::Note(hz)).collect();
        all.push(Piece::Note(self.loop_hz));
        all.extend(self.kicks.iter().map(|(piece, _)| *piece));
        all.extend(self.held.iter().map(|(_, piece)| *piece));
        all.extend(self.mixes.iter().map(|(piece, _)| *piece));
        all.extend([self.house, self.noisy, self.noise, self.wide, self.under, self.through, self.stabs]);
        let mut different: Vec<Piece> = Vec::new();
        all.into_iter().for_each(|piece| {
            if !different.contains(&piece) {
                different.push(piece);
            }
        });
        different
    }

    /// Whether a job is played at this rate.
    fn plays(&self, rate: u32, job: &Job) -> bool {
        let first = rate == RATES[0];
        if self.exam.is_none() {
            // The held sounds take the longest, so the second rate gets fewer tempos.
            return first || !matches!(job, Job::Held(percent, _) if !FEW.contains(percent));
        }
        // An exam takes each tempo at one rate only: up at one of them, and as far down at the other.
        let at = |percent: f64| {
            let number = self.percents.iter().position(|p| *p == percent).unwrap_or(0);
            first == ((number / 2 + number) % 2 == 0)
        };
        match *job {
            Job::Kicks(percent) | Job::Notes(percent) | Job::Held(percent, _) | Job::Music(percent) => at(percent),
            Job::Sides(percent) | Job::Loops(percent) => at(percent),
            Job::Moving(which) => first == (which != 1),
            Job::First | Job::Minutes(_) => first,
        }
    }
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
    pub fn new(rate: u32, pieces: &[Piece]) -> Self {
        let made: Vec<(String, Vec<Frame>)> = std::thread::scope(|scope| {
            let making: Vec<_> = pieces
                .iter()
                .map(|&piece| {
                    let seconds = if matches!(piece, Piece::Note(_)) { 6 } else { 9 };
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
    set: &'a Set,
    rate: u32,
    machine: Option<Box<dyn Stretch>>,
    percent: Option<f64>,
    piece: &'static str,
    found: Vec<Found>,
}

/// What each held sound must be like: by rate, tempo in tenths of a percent, and number.
type Models = HashMap<(u32, i64, usize), OnceLock<Model>>;

/// What a job plays: everything at one tempo, or the sounds that have their own way through the track.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Job {
    Kicks(f64),
    Notes(f64),
    /// One of the held sounds, by its number. All players share one model, so it is made only once.
    Held(f64, usize),
    Music(f64),
    Sides(f64),
    Moving(usize),
    Loops(f64),
    First,
    Minutes(f64),
}

fn tenths(percent: f64) -> i64 {
    (percent * 10.0).round() as i64
}

fn text(problem: &(dyn Any + Send)) -> String {
    let known = problem.downcast_ref::<String>().cloned();
    known.or_else(|| problem.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "it stopped".into())
}

/// Measures every player. The times come last, one after the other, when nothing else of this program runs.
pub fn run(players: &[Player], options: Options) -> (Vec<Found>, Vec<String>) {
    let begun = Instant::now();
    let rates = if options.fast { &RATES[..1] } else { &RATES[..] };
    let set = options.exam.map_or_else(|| Set::fixed(options.fast), Set::exam);
    let percents = &set.percents;
    let tracks: Vec<Tracks> = rates.iter().map(|&rate| Tracks::new(rate, &set.pieces())).collect();

    let mut jobs = Vec::new();
    // The long ones first, so no processor waits for them at the end.
    if options.hour {
        jobs.push(Job::Minutes(60.0));
    }
    jobs.extend([Job::Moving(2), Job::Minutes(3.0), Job::Moving(1), Job::Moving(0), Job::First]);
    jobs.extend(set.loop_percents.iter().map(|&percent| Job::Loops(percent)));
    for &percent in percents {
        jobs.extend([Job::Kicks(percent), Job::Notes(percent), Job::Music(percent), Job::Sides(percent)]);
    }
    for which in 0..set.held.len() {
        jobs.extend(percents.iter().map(|&percent| Job::Held(percent, which)));
    }

    let models: Models = jobs
        .iter()
        .filter_map(|job| if let Job::Held(percent, which) = job { Some((*percent, *which)) } else { None })
        .flat_map(|(percent, which)| rates.iter().map(move |&rate| (rate, tenths(percent), which)))
        .map(|key| (key, OnceLock::new()))
        .collect();
    let all: Vec<(Player, &Tracks, Job)> = jobs
        .iter()
        .flat_map(|&job| tracks.iter().map(move |t| (t, job)))
        .filter(|(tracks, job)| set.plays(tracks.rate, job))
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
                        let mut turn = Turn::new(player, tracks, &set);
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
        // The times hardly depend on the sounds, so an exam takes them at one rate.
        for tracks in tracks.iter().take(if set.exam.is_some() { 1 } else { rates.len() }) {
            let result = catch_unwind(AssertUnwindSafe(|| {
                let mut turn = Turn::new(*player, tracks, &set);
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
    fn new(player: Player, tracks: &'a Tracks, set: &'a Set) -> Self {
        let rate = tracks.rate;
        let machine = if let Way::Machine(make) = player.way { Some(make(rate)) } else { None };
        Self { player, tracks, set, rate, machine, percent: None, piece: "", found: Vec::new() }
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
            _ => piece.direct(
                self.rate,
                ride,
                frames,
                turns,
                Taste { whole_drums: true, turn: 0.15, apart: 1.7, noise: 3 },
            ),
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
        for &(piece, alone) in &self.set.kicks {
            let track = self.tracks.of(piece);
            let sound = self.sound(piece, track, &ride, frames, None);
            let wanted = piece.direct(self.rate, &ride, frames, None, Taste::default());
            // The last half second is left out: a kick must be there as a whole.
            let last = frames - self.rate as usize / 2;
            let at: Vec<f64> =
                piece.groove().starts(self.rate, track.len()).into_iter().filter_map(|b| ride.when(b, last)).collect();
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
        for &hz in &self.set.notes {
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
        let (name, piece) = self.set.held[which];
        let ride = Ride::steady(0.25 * f64::from(self.rate), percent);
        let frames = self.frames(HELD_SECONDS);
        let key = (self.rate, tenths(percent), which);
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

    /// What a mix is compared with. Drums may keep their length at another tempo or not, and both are right. An exam has
    /// many more drums than the fixed mix, so there the nearer one counts.
    fn right_ones(&self) -> &'static [Taste] {
        const BOTH: [Taste; 2] = [
            Taste { whole_drums: false, turn: 0.0, apart: 0.0, noise: 0 },
            Taste { whole_drums: true, turn: 0.0, apart: 0.0, noise: 0 },
        ];
        if self.set.exam.is_some() { &BOTH } else { &BOTH[..1] }
    }

    fn music(&mut self, percent: f64) {
        self.percent = Some(percent);
        let ride = Ride::steady(0.0, percent);
        let frames = self.frames(6.0);
        for &(piece, line) in &self.set.mixes {
            let track = self.tracks.of(piece);
            let sound = self.sound(piece, track, &ride, frames, None);
            let far = self
                .right_ones()
                .iter()
                .map(|&taste| distance(&sound, &piece.direct(self.rate, &ride, frames, None, taste), self.rate))
                .fold(f64::MAX, f64::min);
            self.note(line, far);
            if percent == 0.0 && piece == self.set.mixes[0].0 && !matches!(self.player.way, Way::Perfect) {
                self.percent = None;
                self.note("0%: what differs from the track", rest(&sound, track));
                self.note("0%: distance to the track", far);
                self.percent = Some(percent);
            }
        }
    }

    /// Notes beside and under other sounds: do they go on as they are?
    fn beside(&mut self, percent: f64) {
        let (rate, set) = (self.rate, self.set);
        let ride = Ride::steady(0.25 * f64::from(rate), percent);
        let frames = self.frames(5.0);
        // Without key lock the notes are other ones, and this says nothing.
        if !matches!(self.player.way, Way::Record) {
            let sound = self.sound(set.under, self.tracks.of(set.under), &ride, frames, None);
            let wanted = set.under.direct(rate, &ride, frames, None, Taste::default());
            let found = under_kicks(&sound, &wanted, rate, &set.under.followed());
            self.note("notes under a kick: level moves by", found.moves);
            self.note("notes under a kick: sides turn by", found.turns);

            let sound = self.sound(set.through, self.tracks.of(set.through), &ride, frames, None);
            let wanted = set.through.direct(rate, &ride, frames, None, Taste::default());
            let found = through_kicks(&sound, &wanted, rate, set.through, &ride);
            self.note("bass through kicks: level moves by", found.moves);
            self.note("bass through kicks: a kick turns it by", found.turns);
        }

        let ride = Ride::steady(0.0, percent);
        let sound = self.sound(set.stabs, self.tracks.of(set.stabs), &ride, frames, None);
        let [before, after] = beside_stabs(&sound, rate, set.stabs, &ride);
        self.note("short chords: heard before them", before);
        self.note("short chords: heard after them", after);
    }

    fn sides(&mut self, percent: f64) {
        self.percent = Some(percent);
        self.beside(percent);
        let ride = Ride::steady(0.25 * f64::from(self.rate), percent);
        let frames = self.frames(4.0);
        for (piece, wide) in [(self.set.noise, false), (self.set.wide, true)] {
            let sound = self.sound(piece, self.tracks.of(piece), &ride, frames, None);
            let part = self.part(piece, &ride, frames);
            if wide {
                self.note("wide sound: mono sum louder by", hollow(&sound, part, self.rate));
            } else {
                self.note("noise: louder by", louder(&sound, part));
                self.note("noise: worst band louder by", louder_band(&sound, part, self.rate));
            }
        }
        let noisy = self.set.noisy;
        let sound = self.sound(noisy, self.tracks.of(noisy), &ride, frames, None);
        let part = self.part(noisy, &ride, frames);
        let loud = |other: &[Frame]| {
            [loudness(&sound, self.rate) - loudness(other, self.rate), louder_highs(&sound, other, self.rate)]
        };
        let mut off = loud(part);
        for &taste in self.right_ones().iter().skip(1) {
            let other = loud(&noisy.direct(self.rate, &ride, frames, None, taste));
            off.iter_mut()
                .zip(other)
                .filter(|(off, other)| other.abs() < off.abs())
                .for_each(|(off, other)| *off = other);
        }
        self.note("full mix: louder by", off[0]);
        self.note("full mix: highs louder by", off[1]);
        if matches!(self.player.way, Way::Perfect) {
            return;
        }
        let frames = self.frames(2.0);
        let piece = self.set.mixes[0].0;
        let mix = self.tracks.of(piece);
        let same: Vec<Frame> = mix.iter().map(|frame| [frame[0], frame[0]]).collect();
        let sound = self.sound(piece, &same, &ride, frames, None);
        self.note("same on both sides: apart", sides_apart(&sound));
        let left: Vec<Frame> = mix.iter().map(|frame| [frame[0], 0.0]).collect();
        let sound = self.sound(piece, &left, &ride, frames, None);
        self.note("one side silent: heard there", leak(&sound));
    }

    fn moving(&mut self, which: usize) {
        let motion = self.set.moves[which];
        let seconds = motion.seconds;
        let frames = self.frames(seconds);
        let percent = |now: f64| motion.percent(now);
        let house = self.set.house;
        let ride = Ride::moving(0.0, self.rate, frames, percent);
        let long = self.frames(seconds * 1.17 + 0.5);
        let track = house.material(self.rate, long);
        let sound = self.sound(house, &track, &ride, frames, None);
        let wanted = house.direct(self.rate, &ride, frames, None, Taste::default());
        let last = frames - self.rate as usize / 2;
        let at: Vec<f64> =
            house.groove().starts(self.rate, long).into_iter().filter_map(|b| ride.when(b, last)).collect();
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
        let track = self.set.low.material(self.rate, long);
        let sound = self.sound(self.set.low, &track, &ride, frames, None);
        self.note("tempo moves: clicks", click(&sound, self.rate).db);
    }

    fn loops(&mut self, percent: f64) {
        self.percent = Some(percent);
        let (rate, per_second) = (self.rate, f64::from(self.rate));
        let ride = Ride::steady(0.0, percent);
        let frames = self.frames(4.0);
        let set = self.set;
        let house = set.house;
        let track = self.tracks.of(house);
        let kicks = house.groove().starts(rate, track.len());
        let (number, early) = set.loop_from;
        let first = kicks[number];
        let beat = kicks[2] - kicks[1];
        for length in [beat, beat / 2.0] {
            let shape = Loop { start: (first - early / 1000.0 * per_second).floor() as i64, length };
            let sound = self.sound(house, &Laps::new(track, rate, shape), &ride, frames, Some(shape));
            let wanted = house.direct(rate, &ride, frames, Some(shape), Taste::default());
            let last = frames - rate as usize / 2;
            let begun = std::iter::once(shape.start as f64).chain(shape.joins());
            let at: Vec<f64> = begun.map_while(|place| ride.when(place + first - shape.start as f64, last)).collect();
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
        let start = self.frames(set.loop_second) as i64;
        // The track begins with a cut, so these don't start at its first frame.
        let ride = Ride::steady(0.25 * per_second, percent);
        let low = set.low.material(rate, self.frames(2.0));
        for length in [beat, beat / 2.0, set.short * per_second] {
            let shape = Loop { start, length };
            let sound = self.sound(set.low, &Laps::new(&low, rate, shape), &ride, frames, Some(shape));
            self.note("loop: clicks at the join", click(&sound, rate).db);
        }
        // A whole number of waves, so a perfect loop is one endless note.
        for waves in set.waves {
            let shape = Loop { start, length: waves / set.loop_hz * per_second };
            let piece = Piece::Note(set.loop_hz);
            let sound = self.sound(piece, &Laps::new(self.tracks.of(piece), rate, shape), &ride, frames, Some(shape));
            self.note("loop: added to a note", noise(&sound, rate).unwrap_or(f64::NAN));
        }
        for length in [beat, beat / 2.0] {
            // Here the notes don't fit, so the track itself gets quieter at the join. Only what is added to that counts.
            let shape = Loop { start, length };
            let laps = Laps::new(self.tracks.of(set.loop_bass), rate, shape);
            if self.machine.is_some() {
                let sound = self.sound(set.loop_bass, &laps, &ride, frames, Some(shape));
                let mut track = vec![[0.0; 2]; ride.place(frames as i64) as usize + 1];
                laps.read(0, &mut track);
                self.note("loop: level at the join off by", level_off(&sound, &track, rate, &ride));
            }
        }
    }

    fn first(&mut self) {
        let house = self.set.house;
        let track = self.tracks.of(house);
        let kick = house.groove().starts(self.rate, track.len())[1];
        let frames = self.frames(0.4);
        for &percent in &self.set.first_percents {
            // The deck starts 2 ms before the cue point. The others are cue points set a bit early.
            for early in [2.0, 5.0, 12.0, 25.0] {
                let ride = Ride::steady(kick - early / 1000.0 * f64::from(self.rate), percent);
                let sound = self.sound(house, track, &ride, frames, None);
                let wanted = house.direct(self.rate, &ride, frames, None, Taste::default());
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
        let (house, percent) = (self.set.house, self.set.minutes_percent);
        let groove = house.groove();
        let beat = (groove.beat * f64::from(rate)).round();
        let track = Again(&house.material(rate, beat as usize));
        let ride = Ride::steady(0.0, percent);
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
        let ride = Ride::steady(start.rem_euclid(beat), percent);
        let shape = Loop { start: 0, length: beat };
        let wanted = house.direct(rate, &ride, sound.len(), Some(shape), Taste::default());
        let first = groove.first * f64::from(rate);
        let last = sound.len() - rate as usize / 2;
        // The first one may have begun before the piece that was kept.
        let at: Vec<f64> = (1..).map_while(|lap| ride.when(first + f64::from(lap) * beat, last)).collect();
        for hit in hits(&sound, &wanted, rate, &at, true) {
            self.note("after minutes: click lands", hit.late);
        }
    }

    fn time_and_memory(&mut self) {
        const GRAINS: usize = 400;
        let mix = self.tracks.of(self.set.mixes[0].0);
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
