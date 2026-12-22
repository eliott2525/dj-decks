//! The row "Jumps" of `engine/SPEC.md`: tracks of kicks, steady and drifting, and where each kick lands after a beat jump,
//! a halving, a doubling and a late automatic loop. At 44.1, 48 and 96 kHz, from -16% to +16%, also with the tempo
//! moving, with and without key lock.
//!
//! The targets are those of the row "Beat": 0.1 ms without key lock, a level within 0.1 dB and a rest below -60 dB; 1 ms
//! with key lock. The first kick after a jump must keep them, not only the later ones.
//!
//! Where a kick should land is worked out here from the rules, and not taken from the position that the deck reports.
//!
//! `DECK_KICKS=all` plays every combination, in about a minute. A normal run plays a part of them.

mod jump_reference;

use deck_bench::run::{Blocks, Script, run};
use deck_bench::{measure, tracks};
use deck_core::{Beats, Press, START_MS, TEMPO_MS, Track, frames_in};
use jump_reference::tools::*;
use std::fmt::Write;
use std::sync::Arc;

const CARDS: [u32; 3] = [44_100, 48_000, 96_000];

/// The tempo, and where it moves to just before the jump.
const TEMPOS: [(f64, f64); 8] =
    [(-0.16, -0.16), (-0.06, -0.06), (0.0, 0.0), (0.03, 0.03), (0.16, 0.16), (0.02, 0.06), (0.0, -0.08), (-0.16, 0.16)];

/// Seconds of music between two beats, and the seconds that a drummer is early or late.
const GAP: f64 = 0.484;
const LIVE: [f64; 8] = [0.0, 0.011, -0.006, 0.004, 0.013, -0.009, 0.007, -0.003];
const BEATS: usize = 14;

struct Song {
    rate: u32,
    beats: Vec<f64>,
    track: Arc<Track>,
}

impl Song {
    /// The first beat isn't on frame 0, and no beat is on a whole frame.
    fn new(rate: u32, live: bool) -> Song {
        let place = |i: usize| 0.0503 + GAP * i as f64 + if live { LIVE[i % LIVE.len()] } else { 0.0 };
        let beats: Vec<f64> = (0..BEATS).map(|i| place(i) * f64::from(rate)).collect();
        let frames = ((GAP * BEATS as f64 + 0.1) * f64::from(rate)) as usize;
        let track = Track::from_frames(rate, &tracks::kicks(rate, frames, &beats));
        Song { rate, beats, track }
    }

    fn load(&self) -> Press {
        load_track(self.track.clone(), Beats::new(self.beats.iter().copied()))
    }

    /// The place `part` of a beat after beat `i`.
    fn between(&self, i: usize, part: f64) -> f64 {
        self.beats[i] + (self.beats[i + 1] - self.beats[i]) * part
    }
}

/// Where the track would be without any jump: a steady tempo, and one move of it (rule 41).
#[derive(Clone, Copy)]
struct Road {
    start: f64,
    from: f64,
    to: f64,
    moves: f64,
    over: f64,
}

impl Road {
    fn new(rate: u32, (from, to): (f64, f64), moves: f64) -> Road {
        let [start, over] = [START_MS, TEMPO_MS].map(|ms| frames_in(ms, rate) as f64);
        Road { start, from: 1.0 + from, to: 1.0 + to, moves, over }
    }

    fn place(&self, n: f64) -> f64 {
        let k = n - self.moves;
        let on = k.clamp(0.0, self.over);
        let line = self.from * on + (self.to - self.from) * on * on / (2.0 * self.over);
        self.from * (n.min(self.moves) - self.start) + line + self.to * (k - self.over).max(0.0)
    }

    /// The output frame, with its fraction, at which a place sounds.
    fn when(&self, place: f64) -> f64 {
        let (mut low, mut high) = (0.0, 1e7);
        for _ in 0..80 {
            let middle = (low + high) / 2.0;
            if self.place(middle) < place { low = middle } else { high = middle }
        }
        high
    }
}

/// A stretch of output in which the deck lies `shift` frames from its road.
struct Part {
    from: f64,
    shift: f64,
}

/// Where each kick should land: the output frame of every beat that begins while the deck passes it.
fn wanted(song: &Song, road: &Road, parts: &[Part], frames: f64) -> Vec<f64> {
    let mut all = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let until = parts.get(i + 1).map_or(frames, |next| next.from);
        for beat in &song.beats {
            let n = road.when(beat - part.shift);
            // A lap begins on its first kick, to a rounded start, a rounded length and a slow tempo.
            if n >= part.from - 3.0 && n < until - 3.0 {
                all.push(n);
            }
        }
    }
    all
}

/// Adds the laps of a loop from the output frame of the last part on (rules 30, 32 and 77).
fn laps(road: &Road, parts: &mut Vec<Part>, start: f64, length: f64, until: f64) {
    let Some(last) = parts.last() else { return };
    let shift = last.shift;
    for k in 1.. {
        let back = (f64::from(k) * length + 0.5).floor();
        let begins = road.when(start.round() + back - shift);
        if begins >= until {
            return;
        }
        parts.push(Part { from: begins, shift: shift - back });
    }
}

struct Case {
    name: &'static str,
    script: Script,
    parts: Vec<Part>,
    /// The output frame of the jump. The kicks after it are the ones that count.
    jump: f64,
    /// The jump comes in the middle of a kick, whose end goes on in the new place.
    inside: bool,
}

/// Adds the presses of a case to a script, and says where the deck lies after them and when it jumps.
type Presses<'a> = &'a dyn Fn(Script, &Road) -> (Script, Vec<Part>, u64);

/// A press at the first output frame at which the deck has passed `place`.
fn passes(road: &Road, place: f64) -> u64 {
    road.when(place).ceil() as u64
}

fn cases(song: &Song, tempo: (f64, f64), lock: bool) -> Vec<Case> {
    let rate = song.rate;
    let ms = |ms: f64| ms * f64::from(rate) / 1000.0;
    let steady = Road::new(rate, tempo, f64::INFINITY);
    let whole = |place: f64| (place + 0.5).floor();
    let mut all = Vec::new();
    let mut add = |name, at: f64, what: Presses| {
        // The tempo starts to move 4 ms before the jump, so it still moves during the blend.
        let moves = steady_place(&steady, at) - ms(4.0);
        let road = Road::new(rate, tempo, moves.round());
        let script = Script::new((moves + ms(1500.0)) as u64)
            .press(0, song.load())
            .press(0, Press::KeyLock(lock))
            .press(0, Press::Quantize(true))
            .press(0, Press::Tempo(tempo.0))
            .press(0, Press::Play);
        let (script, parts, jump) = what(script, &road);
        let script =
            if tempo.0 == tempo.1 { script } else { script.press(moves.round() as u64, Press::Tempo(tempo.1)) };
        // The runner wants the presses in the order of their frames.
        let mut script = script;
        script.presses.sort_by_key(|press| press.at);
        all.push(Case {
            name,
            script,
            parts,
            jump: jump as f64,
            inside: name.contains("just after") || name.contains("late loop"),
        });
    };

    // Rule 78: q is the next beat, and just after a beat it is that beat.
    for (name, beat, part, by) in [
        ("4 beats on", 2, 0.6, 4),
        ("2 beats back", 4, 0.55, -2),
        ("1 beat on, 60 ms before a kick", 3, 0.876, 1),
        ("2 beats on, just after a kick", 2, 0.15, 2),
    ] {
        let at = song.between(beat, part);
        add(name, at, &|script, road| {
            let n = passes(road, at);
            let q = if part < 0.25 { beat } else { beat + 1 };
            let to = song.beats[(q as i64 + by) as usize];
            let shift = whole(to) - whole(song.beats[q]);
            let parts = vec![Part { from: 0.0, shift: 0.0 }, Part { from: n as f64, shift }];
            (script.press(n, Press::Jump(by as f64)), parts, n)
        });
    }

    // A loop of 4 beats from beat 1, halved at 2.6 beats: back by the length of 2 beats.
    let at = song.between(3, 0.6);
    add("halved in its second half", at, &|script, road| {
        let on = passes(road, song.beats[1]) + 200;
        let n = passes(road, at);
        let (start, length) = (song.beats[1], song.beats[3] - song.beats[1]);
        let mut parts = vec![Part { from: 0.0, shift: 0.0 }, Part { from: n as f64, shift: -whole(length) }];
        // The laps count on from the new place, with the rest of this one.
        let mut later = Vec::new();
        for k in 2.. {
            let back = whole(f64::from(k) * length);
            let begins = road.when(whole(start) + back);
            if begins > script.frames as f64 {
                break;
            }
            later.push(Part { from: begins, shift: -back });
        }
        parts.extend(later);
        (script.press(on, Press::LoopBeats(4.0)).press(n, Press::LoopHalve), parts, n)
    });

    // A loop of 1 beat from beat 1, doubled in its third lap: it ends 2 beats after the start of that lap.
    let at = song.between(3, 0.4);
    add("doubled in its third lap", at, &|script, road| {
        let on = passes(road, song.beats[1]) + 200;
        let (start, length) = (song.beats[1], song.beats[2] - song.beats[1]);
        let mut parts = vec![Part { from: 0.0, shift: 0.0 }];
        laps(road, &mut parts, start, length, road.when(start + 2.9 * length));
        // In the third lap, 40% after its start.
        let n = passes(road, start + 2.4 * length);
        let rest = 2.0 * length - whole(2.0 * length);
        let double = song.beats[3] - song.beats[1];
        for k in 1.. {
            let back = whole(2.0 * length) + whole(f64::from(k) * double + rest);
            let begins = road.when(whole(start) + back);
            if begins > script.frames as f64 {
                break;
            }
            parts.push(Part { from: begins, shift: -back });
        }
        (script.press(on, Press::LoopBeats(1.0)).press(n, Press::LoopDouble), parts, n)
    });

    // This one isn't a jump of rule 72, so with key lock its first sound is on the line where the blend ends (rule 51), and
    // not at the next kick (rule 82). That kick comes 150 ms later, when the sound is stretched and on its line again.
    // Heard just after beat 3, and it counts when half a beat is already over: back by half a beat at once.
    let at = song.between(3, 0.62);
    add("a late loop of half a beat", at, &|script, road| {
        let n = passes(road, at);
        let heard = passes(road, song.between(3, 0.05));
        let (start, length) = (song.beats[3], song.between(3, 0.5) - song.beats[3]);
        let mut parts = vec![Part { from: 0.0, shift: 0.0 }, Part { from: n as f64, shift: -whole(length) }];
        for k in 2.. {
            let back = whole(f64::from(k) * length);
            let begins = road.when(whole(start) + back);
            if begins > script.frames as f64 {
                break;
            }
            parts.push(Part { from: begins, shift: -back });
        }
        (script.press_heard(n, heard, Press::LoopBeats(0.5)), parts, n)
    });
    all
}

fn steady_place(road: &Road, place: f64) -> f64 {
    road.when(place)
}

/// Plays one song at one tempo, and writes down each kick that misses its target.
fn listen(
    make: Make,
    song: &Song,
    live: bool,
    tempo: (f64, f64),
    lock: bool,
    found: &mut String,
    worst: &mut [f64; 3],
) {
    let rate = song.rate;
    for case in cases(song, tempo, lock) {
        let frames = case.script.frames;
        let sound = run(&mut *make(rate), &case.script, &Blocks::Same(256)).sound;
        let road_from = case.parts.len();
        assert!(road_from > 1, "{}: nothing jumps", case.name);
        let moves = case.script.presses.iter().filter(|press| matches!(press.press, Press::Tempo(_))).nth(1);
        let road = Road::new(rate, tempo, moves.map_or(f64::INFINITY, |press| press.at as f64));
        // A kick that is cut by the end of the sound can't be measured.
        let end = frames as f64 - 0.25 * f64::from(rate);
        let right = wanted(song, &road, &case.parts, end);
        // Before the jump nothing is new, and the kick just before it is cut by the jump.
        let right: Vec<f64> = right.into_iter().filter(|n| *n > case.jump).collect();
        assert!(right.len() >= 2, "{}: only {} kicks after the jump", case.name, right.len());
        // The speed after the jump gives the pitch of a kick without key lock.
        let late = if case.inside { right[0] - 0.03 * f64::from(rate) } else { 0.0 };
        let from = (case.jump as usize + frames_in(6.0, rate) as usize).max(late as usize);
        let speed = if lock { 1.0 } else { 1.0 + tempo.1 };
        let kicks = measure::kicks(&sound[from..], rate, speed);
        let where_ = format!(
            "{} at {rate} Hz, tempo {tempo:?}, {}, {}",
            case.name,
            if live { "live drums" } else { "steady" },
            if lock { "key lock" } else { "no key lock" }
        );
        for (i, n) in right.iter().enumerate() {
            let near = |kick: &&measure::Kick| (kick.at + from as f64 - n).abs();
            let Some(kick) = kicks.iter().min_by(|a, b| near(a).total_cmp(&near(b))) else {
                let _ = writeln!(found, "{where_}: there is no kick at all");
                break;
            };
            let off = (kick.at + from as f64 - n) * 1000.0 / f64::from(rate);
            let far = off.abs() > if lock { 1.0 } else { 0.1 };
            // Level and rest have targets without key lock only.
            let bad = !lock && (kick.db.abs() > 0.1 || kick.rest > -60.0);
            if !lock && off.abs() < 5.0 {
                (worst[1], worst[2]) = (worst[1].max(kick.db.abs()), worst[2].max(kick.rest));
            }
            worst[0] = worst[0].max(off.abs());
            if far || bad {
                let _ = writeln!(
                    found,
                    "{where_}: kick {} after the jump is {off:.3} ms off, {:.2} dB, rest {:.1} dB",
                    i + 1,
                    kick.db,
                    kick.rest
                );
            }
        }
        // None is lost, and none sounds twice.
        let inside = kicks.iter().filter(|kick| kick.at + (from as f64) < end).count();
        if inside != right.len() {
            let _ = writeln!(found, "{where_}: {inside} kicks after the jump, and there should be {}", right.len());
        }
    }
}

fn all(make: Make, card: u32, lock: bool, tempos: &[(f64, f64)]) {
    let everything = std::env::var_os("DECK_KICKS").is_some();
    let tempos = if everything { &TEMPOS } else { tempos };
    let (mut found, mut worst) = (String::new(), [0.0, 0.0, f64::NEG_INFINITY]);
    for live in [false, true] {
        let song = Song::new(card, live);
        for tempo in tempos {
            listen(make, &song, live, *tempo, lock, &mut found, &mut worst);
        }
    }
    println!("{card} Hz, key lock {lock}: at most {:.3} ms, {:.3} dB, rest {:.1} dB", worst[0], worst[1], worst[2]);
    assert!(found.is_empty(), "\n{found}");
}

const SOME: [(f64, f64); 4] = [(0.02, 0.06), (-0.16, -0.16), (0.0, 0.0), (0.16, 0.16)];
const MOVING: [(f64, f64); 1] = [(-0.16, 0.16)];

/// The reference deck is slow, so it plays less. It shows that this file works out the right places.
#[test]
fn reference_deck() {
    for card in CARDS {
        all(reference, card, false, if card == 44_100 { &SOME[..1] } else { &[] });
    }
}

#[test]
fn real_deck_without_key_lock() {
    for card in CARDS {
        all(with_key_lock, card, false, if card == 44_100 { &SOME } else { &MOVING });
    }
}

#[test]
fn real_deck_with_key_lock() {
    for card in CARDS {
        all(with_key_lock, card, true, if card == 44_100 { &SOME } else { &MOVING });
    }
}

/// Rule 81's neighbour in the row "Beat jump": a kick that is only in the new place, right after the blend, is whole.
#[test]
fn a_kick_that_is_only_in_the_new_place() {
    for (name, make) in [("reference", reference as Make), ("real", with_key_lock as Make)] {
        for lock in [false, true] {
            if lock && name == "reference" {
                continue;
            }
            // Four beats of silence, and then one kick 8 ms after the place where the jump lands.
            let kick = 132_000.0 + 8.0 * 48.0;
            let track = Track::from_frames(R, &tracks::kicks(R, 240_000, &[kick]));
            let script = Script::new(80_000)
                .press(0, load_track(track, Beats::new(steady(BEAT as f64, 240_000))))
                .press(0, Press::KeyLock(lock))
                .press(0, Press::Play)
                .press(36_096, Press::Jump(4.0));
            let sound = run(&mut *make(R), &script, &Blocks::Same(256)).sound;
            let kicks = measure::kicks(&sound, R, 1.0);
            assert_eq!(kicks.len(), 1, "{name}, key lock {lock}");
            let off = (kicks[0].at - (36_096.0 + 384.0)) / 48.0;
            assert!(
                off.abs() < 0.1 && kicks[0].db.abs() < 0.1,
                "{name}, key lock {lock}: {off} ms off, {:?}",
                kicks[0]
            );
        }
    }
}
