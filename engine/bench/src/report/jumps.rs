//! Measures step 5: jumps, slip and nudges (rules 71 to 94 of `engine/SPEC.md`). One row of the report for each of the
//! rows "Jumps", "Slip, hour", "Nudge" and "Nudge, clicks" of the table of measures.
//!
//! Where a sound or a ghost should be is worked out here from the rules. The place that the deck reports is only something
//! to check.
//!
//! A deck that ignores one of the presses that a row needs hasn't got that function yet. The row then says
//! [`NOT_BUILT`], and measures nothing.

use super::real::{RealMeasurement, catch, format_db, pair_label};
use super::wheel::decode_note_sec;
use super::{
    BEAT_LIMIT_MS, CLICK_LIMIT_DB, KEY_LOCK_BEAT_LIMIT_MS, LEVEL_LIMIT_DB, POSITION_LIMIT_FRAMES, RATE, SHAPE_LIMIT_DB,
    soft_start,
};
use crate::run::{Blocks, Recording, Script, run};
use crate::tracks::KICK_DURATION;
use crate::{measure, tracks};
use deck_core::{Beats, Deck, Frame, Loaded, Press, SILENCE, START_MS, TEMPO_MS, Track, Wheel, frames_in};
use std::f64::consts::TAU;
use std::sync::Arc;
use std::thread;

/// What a row says about a deck that hasn't got its functions yet.
pub const NOT_BUILT: &str = "not built yet";

const BLOCK: usize = 256;

/// Plays scripts one after the other on one new deck, for a card with this rate and in blocks of this size. It hands
/// over what came out of each script.
pub type Play<'a> = &'a (dyn Fn(u32, &[Script], usize, &mut dyn FnMut(Recording)) + Sync);

/// The four rows for a deck.
pub(super) fn measure_jump_rows(make: &(dyn Fn(u32) -> Box<dyn Deck> + Sync)) -> Vec<RealMeasurement> {
    let play = |rate: u32, scripts: &[Script], block: usize, done: &mut dyn FnMut(Recording)| {
        let mut deck = make(rate);
        for script in scripts {
            done(run(deck.as_mut(), script, &Blocks::Same(block)));
        }
    };
    let play: Play = &play;
    let rows: [(Row, &(dyn Fn() -> RealMeasurement + Sync)); 4] = [
        (JUMPS, &|| measure_jumps(play, &JUMP_PAIRS)),
        (SLIP, &|| measure_slip_hour(play, slip_seconds())),
        (NUDGE, &|| measure_nudge(play)),
        (NUDGE_CLICKS, &|| measure_nudge_clicks(play)),
    ];
    thread::scope(|scope| {
        let all = rows.map(|(row, work)| scope.spawn(move || catch(work).unwrap_or_else(|why| row.failed(why))));
        all.into_iter().filter_map(|one| one.join().ok()).collect()
    })
}

/// The names of a row.
#[derive(Clone, Copy)]
struct Row {
    key: &'static str,
    name: &'static str,
    target: &'static str,
}

const JUMPS: Row = Row { key: "jumps_ms", name: "Jumps", target: "<=0.1 ms" };
const SLIP: Row = Row { key: "slip_hour_frames", name: "Slip, hour", target: "<1 frame" };
const NUDGE: Row = Row { key: "nudge_frames", name: "Nudge", target: "<1 frame" };
const NUDGE_CLICKS: Row = Row { key: "nudge_click_db", name: "Nudge, clicks", target: "<-80/-70 dB" };

/// The limits of "Nudge, clicks" with key lock, on cards up to 48 kHz and on faster ones. The target shows only the last.
const NUDGE_CLICK_KEY_LOCK_DB: f64 = -75.0;
const NUDGE_CLICK_KEY_LOCK_FAST_DB: f64 = -70.0;

impl Row {
    fn says(self, value: f64, display: String, ok: bool, note: String) -> RealMeasurement {
        let known = value.is_finite();
        RealMeasurement {
            key: self.key,
            name: self.name,
            target: self.target,
            value: known.then_some(value),
            display,
            ok,
            info: false,
            time_dependent: false,
            note,
            baseline_values: if known { vec![(self.key, value)] } else { Vec::new() },
        }
    }

    fn failed(self, why: String) -> RealMeasurement {
        self.says(f64::NAN, "FAILED".to_string(), false, why)
    }

    fn not_built(self, what: &str) -> RealMeasurement {
        let note = format!("the deck ignores {what}");
        RealMeasurement { info: true, ..self.says(f64::NAN, NOT_BUILT.to_string(), false, note) }
    }
}

/// The worst value so far, and where it was.
#[derive(Debug, Clone)]
struct Worst {
    value: f64,
    place: String,
}

impl Worst {
    fn new() -> Worst {
        Worst { value: f64::NEG_INFINITY, place: String::new() }
    }

    fn see(&mut self, value: f64, place: impl FnOnce() -> String) {
        let value = if value.is_nan() { f64::INFINITY } else { value };
        if value > self.value {
            *self = Worst { value, place: place() };
        }
    }

    fn join(&mut self, other: Worst) {
        self.see(other.value, || other.place);
    }
}

fn play_one(play: Play, rate: u32, script: &Script, block: usize) -> Recording {
    let mut all = Recording::default();
    play(rate, std::slice::from_ref(script), block, &mut |recording| all = recording);
    all
}

fn load(file: u32, frames: &[Frame], beats: Beats) -> Press {
    Press::Load(Loaded { track: Track::from_frames(file, frames), beats: Arc::new(beats) })
}

/// The nearest whole frame, and the later one when it is exactly between two.
fn whole(place: f64) -> f64 {
    (place + 0.5).floor()
}

// ---- What the deck already knows ----

#[derive(Clone, Copy)]
enum Button {
    Jump,
    LoopBeats,
    Halve,
    Slip,
    Bend,
    Edge,
}

/// The first of these that changes nothing in what the deck says about itself.
fn missing(play: Play, needs: &[Button]) -> Option<&'static str> {
    let frames = RATE as usize * 3;
    let beats = Beats::steady(120.0, 0.0, RATE, frames as u64);
    let start = Script::new(12_000)
        .press(0, load(RATE, &vec![SILENCE; frames], beats))
        .press(0, Press::Quantize(true))
        .press(0, Press::Play);
    let looped = start.clone().press(100, Press::LoopIn).press(5_000, Press::LoopOut);
    let at = 10_000;
    needs.iter().find_map(|need| {
        let (name, before, after) = match need {
            Button::Jump => ("a beat jump", &start, start.clone().press(at, Press::Jump(2.0))),
            Button::LoopBeats => ("an automatic loop", &start, start.clone().press(at, Press::LoopBeats(1.0))),
            Button::Halve => ("Halve", &looped, looped.clone().press(at, Press::LoopHalve)),
            Button::Slip => ("Slip", &start, start.clone().press(at, Press::Slip(true))),
            Button::Bend => ("the nudge keys", &start, start.clone().press(at, Press::Bend(0.04))),
            Button::Edge => ("the edge", &start, start.clone().nudge(at, 0.0).nudge(at + 400, 0.002)),
        };
        let [one, two] = [before, &after].map(|script| play_one(play, RATE, script, BLOCK));
        let last = |recording: &Recording| recording.blocks.last().map(|block| block.status);
        (last(&one) == last(&two)).then_some(name)
    })
}

// ---- Where the track should be ----

/// Where the track is at each output frame, after a Play at output frame 0 from the start of the track (rules 4, 41
/// and 83).
struct Road {
    /// Track frames for each output frame at normal speed.
    step: f64,
    /// How long the speed takes to change.
    over: f64,
    lines: Vec<Line>,
}

/// From output frame `at` on, the speed goes from one value to another.
struct Line {
    at: f64,
    place: f64,
    from: f64,
    to: f64,
}

impl Road {
    fn new(file: u32, card: u32, speed: f64) -> Road {
        let start = Line { at: frames_in(START_MS, card) as f64, place: 0.0, from: speed, to: speed };
        Road { step: f64::from(file) / f64::from(card), over: frames_in(TEMPO_MS, card) as f64, lines: vec![start] }
    }

    fn line(&self, n: f64) -> &Line {
        let next = self.lines.partition_point(|line| line.at <= n);
        &self.lines[next.saturating_sub(1)]
    }

    fn place(&self, n: f64) -> f64 {
        let line = self.line(n);
        let k = n - line.at;
        let on = k.clamp(0.0, self.over);
        let bent = (line.to - line.from) * on * on / (2.0 * self.over);
        line.place + (line.from * k.min(self.over) + bent + line.to * (k - self.over).max(0.0)) * self.step
    }

    fn speed(&self, n: f64) -> f64 {
        let line = self.line(n);
        line.from + (line.to - line.from) * ((n - line.at) / self.over).clamp(0.0, 1.0)
    }

    /// The tempo or a nudge key goes to another value.
    fn goes(&mut self, at: u64, speed: f64) {
        let n = at as f64;
        self.lines.push(Line { at: n, place: self.place(n), from: self.speed(n), to: speed });
    }

    /// The track lies `by` frames further from here on. The speed must be steady.
    fn shifts(&mut self, at: u64, by: f64) {
        let n = at as f64;
        let speed = self.speed(n);
        self.lines.push(Line { at: n, place: self.place(n) + by, from: speed, to: speed });
    }

    /// The output frame, with its fraction, at which a place sounds. Only for a road without shifts.
    fn when(&self, place: f64) -> f64 {
        let (mut low, mut high) = (0.0, 1e8);
        for _ in 0..80 {
            let middle = (low + high) / 2.0;
            if self.place(middle) < place { low = middle } else { high = middle }
        }
        high
    }
}

// ---- Jumps ----

/// The rates of the file and of the card.
pub const JUMP_PAIRS: [(u32, u32); 5] =
    [(44_100, 44_100), (48_000, 48_000), (96_000, 96_000), (48_000, 44_100), (44_100, 48_000)];

/// The tempo, and where it goes just before the jump, so that it still moves while the two sounds blend.
const TEMPOS: [(f64, f64); 5] = [(-0.16, -0.16), (0.0, 0.0), (0.06, 0.06), (0.16, 0.16), (-0.02, 0.06)];
const OTHER_TEMPOS: [(f64, f64); 2] = [(0.08, 0.08), (-0.16, 0.16)];

/// Seconds of music between two beats, and how early or late a drummer is.
const GAP: f64 = 0.484;
const LIVE: [f64; 8] = [0.0, 0.011, -0.006, 0.004, 0.013, -0.009, 0.007, -0.003];

/// A track with a kick on every beat. No beat is on a whole frame.
struct Song {
    file: u32,
    card: u32,
    live: bool,
    beats: Vec<f64>,
    load: Press,
}

impl Song {
    fn new(file: u32, card: u32, live: bool) -> Song {
        let place = |(i, off): (usize, &f64)| 0.0503 + GAP * i as f64 + if live { *off } else { 0.0 };
        let beats: Vec<f64> = LIVE.iter().enumerate().map(|one| place(one) * f64::from(file)).collect();
        let frames = (GAP * (LIVE.len() as f64 + 0.5) * f64::from(file)) as usize;
        let load = load(file, &tracks::kicks(file, frames, &beats), Beats::new(beats.iter().copied()));
        Song { file, card, live, beats, load }
    }

    /// The place `part` of a beat after beat `i`.
    fn between(&self, i: usize, part: f64) -> f64 {
        self.beats[i] + (self.beats[i + 1] - self.beats[i]) * part
    }

    /// When the first kick after output frame `n` sounds, on a deck that lies `shift` frames ahead of the road.
    fn next_kick(&self, road: &Road, shift: f64, n: u64) -> f64 {
        let kicks = self.beats.iter().map(|beat| road.when(beat - shift));
        kicks.into_iter().find(|at| *at > n as f64).unwrap_or(f64::NAN)
    }
}

/// One jump, and the first kick after it.
struct Case {
    name: &'static str,
    script: Script,
    jump: u64,
    kick: f64,
}

/// Adds the presses of a jump at output frame `n`, and says when the next kick should come.
type Presses<'a> = &'a dyn Fn(Script, &Road, u64) -> (Script, f64);

fn cases(song: &Song, tempo: (f64, f64), lock: bool) -> Vec<Case> {
    let ms = |ms: f64| frames_in(ms, song.card);
    let mut all = Vec::new();
    // The jump comes at the first output frame at which the track has passed `place`.
    let mut add = |name, place: f64, presses: Presses| {
        let mut road = Road::new(song.file, song.card, 1.0 + tempo.0);
        let mut script = Script::new(0)
            .press(0, song.load.clone())
            .press(0, Press::KeyLock(lock))
            .press(0, Press::Quantize(true))
            .press(0, Press::Tempo(tempo.0))
            .press(0, Press::Play);
        if tempo.0 != tempo.1 {
            let moves = road.when(place) as u64 - ms(4.0);
            road.goes(moves, 1.0 + tempo.1);
            script = script.press(moves, Press::Tempo(tempo.1));
        }
        let jump = road.when(place).ceil() as u64;
        let (mut script, kick) = presses(script, &road, jump);
        script.presses.sort_by_key(|press| press.at);
        script.frames = kick as u64 + ms(260.0);
        all.push(Case { name, script, jump, kick });
    };

    // Rule 78: counted from the next beat, and just after a beat from that one.
    for (name, beat, part, by) in [
        ("4 beats on", 1, 0.6, 4),
        ("2 beats back", 3, 0.35, -2),
        ("1 beat on, late", 1, 0.876, 1),
        ("2 beats on, early", 2, 0.15, 2),
    ] {
        add(name, song.between(beat, part), &|script, road, n| {
            let from = if part < 0.25 { beat } else { beat + 1 };
            let to = from.saturating_add_signed(by);
            let shift = whole(song.beats[to]) - whole(song.beats[from]);
            (script.press(n, Press::Jump(by as f64)), song.next_kick(road, shift, n))
        });
    }

    // Rule 76: a loop of 4 beats, halved in its second half. The track goes back by the 2 beats that are left.
    add("halved", song.between(3, 0.6), &|script, road, n| {
        let on = road.when(song.beats[1]) as u64 + ms(5.0);
        let back = whole(song.beats[3] - song.beats[1]);
        let script = script.press(on, Press::LoopBeats(4.0)).press(n, Press::LoopHalve);
        (script, song.next_kick(road, -back, n))
    });

    // Rules 30 and 75: a loop of half a beat that counts when it is already over. The next kick is the start of lap 2.
    add("late loop", song.between(2, 0.66), &|script, road, n| {
        let heard = road.when(song.between(2, 0.05)) as u64;
        let length = song.between(2, 0.5) - song.beats[2];
        let kick = road.when(song.beats[2] + whole(2.0 * length));
        (script.press_heard(n, heard, Press::LoopBeats(0.5)), kick)
    });

    // Rule 90: the track comes back to where it would have been.
    let from = song.between(1, 0.4);
    let back = song.between(2, 0.6);
    let slip = |script: Script| script.press(0, Press::Slip(true)).on_wheel(Wheel::JOG);
    add("slip, Exit", back, &|script, road, n| {
        let on = road.when(from) as u64;
        let script = slip(script).press(on, Press::LoopBeats(1.0)).press(n, Press::LoopExit);
        (script, song.next_kick(road, 0.0, n))
    });
    add("slip, hand", back, &|script, road, n| {
        let on = road.when(from) as u64;
        (scratch(slip(script), song.card, 1, on, n), song.next_kick(road, 0.0, n))
    });
    add("slip, Play", back, &|script, road, n| {
        let on = road.when(from) as u64;
        (slip(script).press(on, Press::Play).press(n, Press::Play), song.next_kick(road, 0.0, n))
    });
    all
}

/// A hand that goes 40 ms of music back and forth, and lets go at `to`.
fn scratch(mut script: Script, card: u32, touch: u64, from: u64, to: u64) -> Script {
    let gone = |n: u64| 0.02 * ((TAU * 3.0 * (n - from) as f64 / f64::from(card)).cos() - 1.0);
    for n in (from..to).step_by(card as usize / 1000) {
        script = script.hand(n, touch, gone(n));
    }
    script.release(to, touch, gone(to))
}

/// The worst kick: when it came without and with key lock, how loud it was, and what is left without it.
struct Kicks {
    off_ms: Worst,
    locked_ms: Worst,
    level_db: Worst,
    rest_db: Worst,
}

impl Kicks {
    fn new() -> Kicks {
        Kicks { off_ms: Worst::new(), locked_ms: Worst::new(), level_db: Worst::new(), rest_db: Worst::new() }
    }

    fn join(&mut self, other: Kicks) {
        self.off_ms.join(other.off_ms);
        self.locked_ms.join(other.locked_ms);
        self.level_db.join(other.level_db);
        self.rest_db.join(other.rest_db);
    }

    /// Plays a jump and measures the first kick after it. A kick that is missing or sounds twice is infinitely far off.
    fn listen(&mut self, play: Play, card: u32, case: &Case, speed: f64, lock: bool, place: &dyn Fn() -> String) {
        let ms = |ms: f64| ms * f64::from(card) / 1000.0;
        let sound = play_one(play, card, &case.script, BLOCK).sound;
        // After the blend of the jump, and after the end of the kick before. Until the kick is over.
        let from = (case.jump as f64 + ms(6.0)).max(case.kick - ms(30.0)) as usize;
        let to = (case.kick + ms(1000.0 * KICK_DURATION) / speed) as usize;
        let found = measure::kicks(&sound[from..to.min(sound.len())], card, speed);
        let off = |kick: &measure::Kick| (kick.at + from as f64 - case.kick).abs() + kick.apart / 2.0;
        let off_ms = |kick: &measure::Kick| off(kick) * 1000.0 / f64::from(card);
        if lock {
            // Grains can leave a quiet second kick, or set the two sides a little apart. That is no second kick.
            let near = found.iter().map(off_ms).filter(|off| *off < 10.0).max_by(f64::total_cmp);
            let twice = found.iter().any(|kick| off_ms(kick) >= 10.0 && kick.db > -6.0);
            self.locked_ms.see(near.filter(|_| !twice).unwrap_or(f64::INFINITY), place);
        } else if let [kick] = found.as_slice() {
            self.off_ms.see(off_ms(kick), place);
            self.level_db.see(kick.db.abs(), place);
            self.rest_db.see(kick.rest, place);
        } else {
            self.off_ms.see(f64::INFINITY, place);
        }
    }
}

/// "Jumps": the first kick after a beat jump, a halving, a late automatic loop and a return of slip.
pub fn measure_jumps(play: Play, pairs: &[(u32, u32)]) -> RealMeasurement {
    if let Some(what) = missing(play, &[Button::Jump, Button::LoopBeats, Button::Halve, Button::Slip]) {
        return JUMPS.not_built(what);
    }
    let one_song = |file: u32, card: u32, live: bool| {
        let mut kicks = Kicks::new();
        let song = Song::new(file, card, live);
        let tempos: &[(f64, f64)] = if (file, card) == JUMP_PAIRS[0] { &TEMPOS } else { &OTHER_TEMPOS };
        for (tempo, lock) in tempos.iter().flat_map(|tempo| [(*tempo, false), (*tempo, true)]) {
            for case in cases(&song, tempo, lock) {
                let place = || {
                    let live = if song.live { " live" } else { "" };
                    format!("{} {:+.0}%{live}, {}", case.name, tempo.1 * 100.0, pair_label(file, card))
                };
                kicks.listen(play, card, &case, if lock { 1.0 } else { 1.0 + tempo.1 }, lock, &place);
            }
        }
        kicks
    };
    let mut all = Kicks::new();
    thread::scope(|scope| {
        let songs = pairs.iter().flat_map(|&(file, card)| [(file, card, false), (file, card, true)]);
        let songs: Vec<_> = songs.map(|(file, card, live)| scope.spawn(move || one_song(file, card, live))).collect();
        for song in songs {
            match song.join() {
                Ok(kicks) => all.join(kicks),
                Err(why) => std::panic::resume_unwind(why),
            }
        }
    });

    let Kicks { off_ms, locked_ms, level_db, rest_db } = all;
    let time = |ms: f64| if ms.is_finite() { format!("{ms:.3} ms") } else { "missed".to_string() };
    let (display, ok, note) = if off_ms.value > BEAT_LIMIT_MS {
        (time(off_ms.value), false, off_ms.place)
    } else if locked_ms.value > KEY_LOCK_BEAT_LIMIT_MS {
        (format!("KL {}", time(locked_ms.value)), false, locked_ms.place.clone())
    } else if level_db.value > LEVEL_LIMIT_DB {
        (format!("{:.2} dB off", level_db.value), false, level_db.place.clone())
    } else if rest_db.value >= SHAPE_LIMIT_DB {
        (format!("{:.0} dB left", rest_db.value), false, rest_db.place.clone())
    } else {
        let note = format!("KL {:.2}ms {:.3}dB {:.0}dB", locked_ms.value, level_db.value, rest_db.value);
        (time(off_ms.value), true, note)
    };
    let mut row = JUMPS.says(off_ms.value, display, ok, note);
    let more = [("jumps_kl_ms", locked_ms), ("jumps_level_db", level_db), ("jumps_shape_db", rest_db)];
    row.baseline_values.extend(more.into_iter().map(|(key, worst)| (key, worst.value)).filter(|one| one.1.is_finite()));
    row
}

// ---- Slip, hour ----

/// How long the report plays for the row "Slip, hour", in seconds. `DECK_SLIP_HOUR=1` plays the whole hour.
const SLIP_SECONDS: u64 = 60;

fn slip_seconds() -> u64 {
    if std::env::var_os("DECK_SLIP_HOUR").is_some_and(|value| value == "1") { 3600 } else { SLIP_SECONDS }
}

/// One round of loops, scratches and pauses takes this many milliseconds.
const ROUND_MS: u64 = 6_000;

/// A round, with the times at which the ghost must be there. Everywhere else the deck itself must be on the road.
struct Round {
    script: Script,
    ghosts: Vec<(u64, u64)>,
    /// While the edge turns, during a start and at the frame of a jump, the road says nothing.
    skip: Vec<(u64, u64)>,
}

/// Builds the rounds, and the road that the same tempo moves, nudges and beat jumps give without slip.
struct Rounds {
    file: u32,
    card: u32,
    road: Road,
    tempo: f64,
    bend: f64,
    /// How far the edge has gone in all, in seconds of music.
    edge: f64,
    touch: u64,
    all: Vec<Round>,
}

impl Rounds {
    fn new(file: u32, card: u32) -> Rounds {
        let road = Road::new(file, card, 1.0);
        Rounds { file, card, road, tempo: 0.0, bend: 0.0, edge: 0.0, touch: 0, all: Vec::new() }
    }

    /// Milliseconds as output frames, without a rounding that adds up.
    fn frame(&self, ms: u64) -> u64 {
        ms * u64::from(self.card) / 1000
    }

    fn speed_changes(&mut self, script: Script, ms: u64, tempo: Option<f64>, bend: Option<f64>) -> Script {
        let at = self.frame(ms);
        (self.tempo, self.bend) = (tempo.unwrap_or(self.tempo), bend.unwrap_or(self.bend));
        self.road.goes(at, 1.0 + self.tempo + self.bend);
        let script = if let Some(to) = tempo { script.press(at, Press::Tempo(to)) } else { script };
        if let Some(to) = bend { script.press(at, Press::Bend(to)) } else { script }
    }

    /// A turn of the edge by `way` seconds of music in 200 ms. 40 ms later the path is over, whatever the device.
    fn turn(&mut self, round: &mut Round, ms: u64, way: f64) {
        let [from, to, rests] = [ms, ms + 200, ms + 240].map(|ms| self.frame(ms));
        round.script = turn(std::mem::take(&mut round.script), self.card, 8, (from, to), (self.edge, self.edge + way));
        round.skip.push((from, rests - 1));
        self.edge += way;
        self.road.shifts(rests, way * f64::from(self.file));
    }

    /// One round. The numbers in it change from round to round.
    fn add(&mut self, number: u64) {
        const TEMPOS: [f64; 8] = [0.03, -0.08, 0.16, -0.16, 0.0, 0.06, -0.023, 0.11];
        const WAYS: [f64; 5] = [0.011, -0.007, 0.0031, -0.017, 0.0123];
        let start = number * ROUND_MS;
        let tempo = |i: u64| Some(TEMPOS[((number * 5 + i) % 8) as usize]);
        let way = |i: u64| WAYS[((number * 3 + i) % 5) as usize];
        let at = |ms: u64| (start + ms) * u64::from(self.card) / 1000;
        let (card, rise) = (self.card, frames_in(START_MS, self.card));
        let mut round = Round { script: Script::new(at(ROUND_MS) - at(0)), ghosts: Vec::new(), skip: Vec::new() };
        if number == 0 {
            round.skip.push((0, rise));
        }

        // The hands and the presses are handed over apart, so their order in here doesn't matter.
        let (loop_1, exit_1, hand, off, pause, play) = (at(1000), at(2400), at(2700), at(3500), at(3800), at(4700));
        // The second hand comes after a lap, so its place is no longer the one of the ghost.
        let (loop_2, hand_2, off_2, exit_2, jump) = (at(4850), at(5200), at(5450), at(5600), at(5800));
        round.ghosts = vec![(loop_1, exit_1), (hand, off), (pause, play), (loop_2, exit_2)];
        round.skip.push((play, play + rise));
        round.script = round
            .script
            .press(loop_1, Press::LoopBeats(1.0))
            .press(at(1500), Press::LoopHalve)
            .press(exit_1, Press::LoopExit)
            .press(pause, Press::Play)
            .press(play, Press::Play)
            .press(loop_2, Press::LoopBeats(0.5))
            .press(exit_2, Press::LoopExit);
        for (from, to) in [(hand, off), (hand_2, off_2)] {
            self.touch += 1;
            round.script = scratch(round.script, card, self.touch, from, to);
        }

        // The road is built in the order of time.
        round.script = self.speed_changes(round.script, start + 100, tempo(0), None);
        self.turn(&mut round, start + 400, way(0));
        round.script = self.speed_changes(round.script, start + 1300, tempo(1), None);
        round.script = self.speed_changes(round.script, start + 1700, None, Some(0.04));
        round.script = self.speed_changes(round.script, start + 1900, None, Some(0.0));
        self.turn(&mut round, start + 2000, way(1));
        round.script = self.speed_changes(round.script, start + 2900, tempo(2), None);
        self.turn(&mut round, start + 3000, way(2));
        round.script = self.speed_changes(round.script, start + 4000, tempo(3), Some(-0.02));
        self.turn(&mut round, start + 4100, way(3));
        round.script = self.speed_changes(round.script, start + 4500, None, Some(0.0));

        // Beat jumps back keep an hour of music inside a short track. All the beats are on whole frames.
        let beat = f64::from(self.file) / 2.0;
        let place = self.road.place(jump as f64);
        if place > 16.0 * beat {
            let beats = (place / beat - 8.0).floor();
            round.script = round.script.press(jump, Press::Jump(-beats));
            round.skip.push((jump, jump));
            self.road.shifts(jump, -beats * beat);
        }
        round.script.presses.sort_by_key(|press| press.at);
        self.all.push(round);
    }

    /// After the last round, a kick that comes 700 ms later at normal speed. Gives its output frame.
    fn finish(&mut self) -> f64 {
        let start = self.all.len() as u64 * ROUND_MS;
        let [from, to] = [start, start + 1000].map(|ms| self.frame(ms));
        let script = self.speed_changes(Script::new(to - from), start + 100, Some(0.0), None);
        self.all.push(Round { script, ghosts: Vec::new(), skip: Vec::new() });
        let kick = self.frame(start + 700) as f64;

        let frames = self.file as usize * 24;
        let sound = tracks::kicks(self.file, frames, &[self.road.place(kick)]);
        let first = &mut self.all[0].script;
        let begin = Script::new(first.frames)
            .on_wheel(Wheel::TRACKPAD)
            .press(0, load(self.file, &sound, Beats::steady(120.0, 0.0, self.file, frames as u64)))
            .press(0, Press::Slip(true))
            .press(0, Press::Play);
        first.wheel = begin.wheel;
        first.presses.splice(0..0, begin.presses);
        kick
    }
}

/// A steady turn of the edge between two output frames, with a report every `every` milliseconds.
fn turn(mut script: Script, card: u32, every: u32, (from, to): (u64, u64), (before, after): (f64, f64)) -> Script {
    let part = |n: u64| (n - from) as f64 / (to - from) as f64;
    for n in (from..to).step_by((card * every / 1000) as usize) {
        script = script.nudge(n, before + (after - before) * part(n));
    }
    script.nudge(to, after)
}

/// "Slip, hour": the ghost during loops, scratches and pauses, and the deck after each return, against the road that the
/// same tempo moves and nudges give. The value is in track frames for an hour, however long it plays. So a mistake that
/// comes back at each action counts as often as it would in an hour.
pub fn measure_slip_hour(play: Play, seconds: u64) -> RealMeasurement {
    let needs = [Button::Slip, Button::Jump, Button::LoopBeats, Button::Halve, Button::Bend, Button::Edge];
    if let Some(what) = missing(play, &needs) {
        return SLIP.not_built(what);
    }
    let mut worst = Worst::new();
    let mut kick_ms = Worst::new();
    let hour = 3600.0 / seconds as f64;
    for (file, card) in [(44_100, 44_100), (48_000, 44_100)] {
        let mut rounds = Rounds::new(file, card);
        (0..seconds * 1000 / ROUND_MS).for_each(|number| rounds.add(number));
        let kick = rounds.finish();
        let Rounds { road, all, .. } = rounds;
        let scripts: Vec<Script> = all.iter().map(|round| round.script.clone()).collect();
        let (mut number, mut begin) = (0, 0);
        play(card, &scripts, BLOCK, &mut |recording| {
            let round = &all[number];
            for status in recording.blocks.iter().map(|block| block.status) {
                let n = status.frame;
                if round.skip.iter().any(|(from, to)| (*from..=*to).contains(&n)) {
                    continue;
                }
                // The status of frame `n` comes before the presses of that frame.
                let ghost = round.ghosts.iter().any(|(from, to)| *from < n && n <= *to);
                let got = if ghost { status.ghost } else { status.ghost.is_none().then_some(status.position) };
                let off = got.map_or(f64::INFINITY, |got| (got - road.place(n as f64)).abs());
                let place = || {
                    let what = if ghost { "ghost" } else { "deck" };
                    let at = n as f64 / f64::from(card);
                    if off.is_finite() { format!("{what} @{at:.1}s") } else { format!("no {what} @{at:.1}s") }
                };
                worst.see(off * hour, || format!("{}, {}", place(), pair_label(file, card)));
            }
            // The road is one thing, and what one hears after the last return is another.
            if number + 1 == all.len() {
                let from = recording.sound.len() / 2;
                let wanted = kick - (begin + from as u64) as f64;
                let found = measure::kicks(&recording.sound[from..], card, 1.0);
                let off = if let [one] = found.as_slice() { (one.at - wanted).abs() } else { f64::INFINITY };
                kick_ms.see(off * 1000.0 / f64::from(card), || format!("the last kick, {}", pair_label(file, card)));
            }
            begin += recording.sound.len() as u64;
            number += 1;
        });
    }
    let kick_ok = kick_ms.value <= BEAT_LIMIT_MS;
    let ok = worst.value < POSITION_LIMIT_FRAMES && kick_ok;
    let display = if worst.value.is_infinite() {
        "lost".to_string()
    } else if worst.value < POSITION_LIMIT_FRAMES && !kick_ok {
        format!("{:.2} ms late", kick_ms.value)
    } else {
        format!("{:.3} fr", worst.value)
    };
    let note = if ok {
        format!("an hour, from {seconds} s")
    } else if worst.value < POSITION_LIMIT_FRAMES {
        kick_ms.place
    } else {
        worst.place
    };
    SLIP.says(worst.value, display, ok, note)
}

// ---- Nudge ----

/// Turns of the edge: how far, in seconds of music, and how long, in milliseconds. None asks for more than half the
/// normal speed, because what is more than that is lost.
const TURNS: [(f64, u64); 5] = [(0.010, 600), (-0.015, 60), (0.004, 20), (-0.020, 200), (0.012, 40)];

/// "Nudge": how far the track has moved after each turn of the edge, against the way that was asked. The place is taken
/// from the sound, and the one that the deck reports must be the same. During a turn, the place must not depend on the
/// blocks.
pub fn measure_nudge(play: Play) -> RealMeasurement {
    if let Some(what) = missing(play, &[Button::Edge]) {
        return NUDGE.not_built(what);
    }
    let mut worst = Worst::new();
    for (file, card, wheel, every, tempo) in [
        (44_100, 44_100, Wheel::JOG, 1, 0.0),
        (44_100, 44_100, Wheel::TRACKPAD, 8, 0.06),
        (48_000, 44_100, Wheel::JOG, 1, -0.08),
        (44_100, 48_000, Wheel::TRACKPAD, 8, 0.0),
    ] {
        let ms = |ms: u64| ms * u64::from(card) / 1000;
        // One turn of this note is a second, so each frame says where it is.
        let sound = tracks::note(file, file as usize * 4, 1.0, 0.9);
        let mut script = Script::new(0)
            .on_wheel(wheel)
            .press(0, load(file, &sound, Beats::default()))
            .press(0, Press::Tempo(tempo))
            .press(0, Press::Play);
        let mut road = Road::new(file, card, 1.0 + tempo);
        // From one output frame to another, what should be there after which turn.
        let mut rests = Vec::new();
        let (mut now, mut gone) = (50, 0.0);
        for (way, long) in TURNS {
            script = turn(script, card, every, (ms(now), ms(now + long)), (gone, gone + way));
            gone += way;
            let from = ms(now + long + 40);
            road.shifts(from, way * f64::from(file));
            now += long + 100;
            rests.push((from, ms(now), way, long));
        }
        script.frames = ms(now);

        let heard = |recording: &Recording, n: u64| {
            let near = road.place(n as f64) / f64::from(file);
            decode_note_sec(recording.sound[n as usize], near).map(|seconds| seconds * f64::from(file))
        };
        let single = play_one(play, card, &script, 1);
        for block in [1, 64, 127, 512] {
            let more = if block == 1 { None } else { Some(play_one(play, card, &script, block)) };
            let recording = more.as_ref().unwrap_or(&single);
            let place = |what: &str| format!("{what}, block {block}, {}", pair_label(file, card));
            for &(from, to, way, long) in &rests {
                let turned = || place(&format!("{:+.0}ms in {long}", way * 1000.0));
                for n in from..to {
                    let off = heard(recording, n).map_or(f64::NAN, |got| (got - road.place(n as f64)).abs());
                    worst.see(off, turned);
                }
                for status in recording.blocks.iter().map(|block| block.status) {
                    if (from..=to).contains(&status.frame) {
                        worst.see((status.position - road.place(status.frame as f64)).abs(), turned);
                    }
                }
            }
            for n in ms(10)..script.frames {
                let [one, two] = [&single, recording].map(|recording| heard(recording, n).unwrap_or(f64::NAN));
                worst.see((one - two).abs(), || place("while it turns"));
            }
        }
    }
    let ok = worst.value < POSITION_LIMIT_FRAMES;
    let display = if worst.value.is_finite() { format!("{:.3} fr", worst.value) } else { "lost".to_string() };
    NUDGE.says(worst.value, display, ok, worst.place)
}

/// The limit of "Nudge, clicks" for one recording.
fn nudge_click_limit(lock: bool, card: u32) -> f64 {
    match (lock, card) {
        (false, _) => CLICK_LIMIT_DB,
        (true, ..=48_000) => NUDGE_CLICK_KEY_LOCK_DB,
        (true, _) => NUDGE_CLICK_KEY_LOCK_FAST_DB,
    }
}

/// "Nudge, clicks": low notes under both nudge keys, and under slow and fast turns of the edge, with and without key
/// lock. It shows the recording that comes closest to its own limit, or that is the furthest above it. No nudge goes on
/// during a start here.
pub fn measure_nudge_clicks(play: Play) -> RealMeasurement {
    if let Some(what) = missing(play, &[Button::Bend, Button::Edge]) {
        return NUDGE_CLICKS.not_built(what);
    }
    // How far each recording is above its limit, and how loud the one is that comes out worst.
    let mut worst = Worst::new();
    let mut click_db = f64::NAN;
    for (file, card, wheel, every) in [
        (44_100, 44_100, Wheel::JOG, 1),
        (44_100, 44_100, Wheel::TRACKPAD, 8),
        (48_000, 44_100, Wheel::JOG, 1),
        (96_000, 96_000, Wheel::JOG, 1),
    ] {
        let seconds = |seconds: f64| (seconds * f64::from(card)) as u64;
        let mut notes = tracks::low_notes(file, file as usize * 6);
        soft_start(&mut notes, file as usize / 10);
        let load = load(file, &notes, Beats::default());
        for (lock, tempo) in [(false, 0.0), (false, 0.06), (true, 0.0), (true, 0.06)] {
            let mut script = Script::new(0)
                .on_wheel(wheel)
                .press(0, load.clone())
                .press(0, Press::KeyLock(lock))
                .press(0, Press::Tempo(tempo))
                .press(0, Press::Play);
            // Both keys: a little, more, as much as they can, and one straight after the other.
            for (i, bend) in [0.02, 0.0, -0.04, 0.0, 0.16, -0.16, 0.0].into_iter().enumerate() {
                script = script.press(seconds(0.3 + 0.15 * i as f64), Press::Bend(bend));
            }
            // There and back, so many seconds of music each way, so often in a second. The last one asks for more than
            // half the normal speed.
            let mut now = 1.4;
            for (wide, often, times) in [(0.02, 1.0, 1.0), (0.03, 2.0, 1.0), (0.01, 6.0, 2.0), (0.04, 5.0, 2.0)] {
                let steps = (1000.0 * times / often) as u32 / every;
                for step in 0..=steps {
                    let t = f64::from(step * every) / 1000.0;
                    let gone = wide * (1.0 - (TAU * often * t).cos()) / 2.0;
                    script = script.nudge(seconds(now + t), gone);
                }
                now += times / often + 0.1;
            }
            script.frames = seconds(now);

            let recording = play_one(play, card, &script, BLOCK);
            let device = if wheel == Wheel::JOG { "wheel" } else { "pad" };
            let click = measure::click(&recording.sound, card);
            let limit = nudge_click_limit(lock, card);
            let over = click.db - limit;
            if over.is_nan() || over > worst.value {
                click_db = click.db;
            }
            worst.see(over, || {
                let lock = if lock { "KL " } else { "" };
                format!("{lock}{device} @{:.2}s, {}", click.frame as f64 / f64::from(card), pair_label(file, card))
            });
        }
    }
    NUDGE_CLICKS.says(click_db, format_db(click_db), worst.value < 0.0, worst.place)
}
