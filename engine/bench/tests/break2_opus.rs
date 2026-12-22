//! Round 2: bad decks and bad sounds that the fixed bench calls fine, and good ones that it calls bad.

mod sounds;

use deck_bench::guard;
use deck_bench::measure::{Kick, click, kicks};
use deck_bench::pretend::{Fault, Pretend};
use deck_bench::report::{self, LEVEL_LIMIT_DB, Measurement, SHAPE_LIMIT_DB};
use deck_bench::run::{Blocks, Script, run, slowest};
use deck_bench::tracks;
use deck_core::{Beats, Deck, Frame, Loaded, Press, SILENCE, Stamped, State, Status, Track};
use sounds::{CLICK, RATES, Random, db, level, ms, panic_of};
use std::f64::consts::TAU;
use std::sync::Arc;
use std::time::{Duration, Instant};

const RATE: u32 = 44_100;

/// A right deck, with one change to its sound and one to its status.
struct Changed<S, T> {
    inner: Pretend,
    sound: S,
    status: T,
}

impl<S: FnMut(u64, &mut [Frame]) + Send, T: Fn(Status) -> Status + Send> Deck for Changed<S, T> {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        self.inner.press(press)
    }
    fn render(&mut self, out: &mut [Frame]) {
        let from = self.inner.status().frame;
        self.inner.render(out);
        (self.sound)(from, out);
    }
    fn status(&self) -> Status {
        (self.status)(self.inner.status())
    }
    fn take_back(&mut self) -> Option<Loaded> {
        self.inner.take_back()
    }
    fn set_rate(&mut self, rate: u32) {
        self.inner.set_rate(rate);
    }
}

fn right(track: Arc<Track>, rate: u32, jumps: &[(u64, u64)]) -> Pretend {
    Pretend::new(track, rate, jumps, Fault::None)
}

fn failed(measured: &[Measurement]) -> Vec<(&'static str, Option<f64>)> {
    measured.iter().filter(|m| !m.ok).map(|m| (m.name, m.value)).collect()
}

/// From 0 to 1 in `frames` frames, so softly that it adds nothing above 3 kHz when it lasts 2 ms or more.
fn rise(frames: usize) -> Vec<f64> {
    let steps = frames + 1;
    let bell = |i: usize| {
        let t = TAU * (i as f64 + 0.5) / steps as f64;
        0.35875 - 0.48829 * t.cos() + 0.14128 * (2.0 * t).cos() - 0.01168 * (3.0 * t).cos()
    };
    let total: f64 = (0..steps).map(bell).sum();
    let mut sum = 0.0;
    (0..frames)
        .map(|i| {
            sum += bell(i);
            sum / total
        })
        .collect()
}

fn scale(frame: &mut Frame, by: f64) {
    *frame = frame.map(|n| (f64::from(n) * by) as f32);
}

// The report: bad decks that pass every measure.

/// The spec: "Blending both places for 10 ms". This deck goes down to silence and up again in those 10 ms, so each jump
/// has a hole. `Exact` doesn't look there, the kick track is silent there, and only the held note shows it.
#[test]
fn a_hole_at_each_jump_fails_a_measure() {
    a_hole_fails_a_measure(0);
}

/// The same, but the first jump is right.
#[test]
fn a_hole_from_the_second_jump_on_fails_a_measure() {
    a_hole_fails_a_measure(1);
}

fn a_hole_fails_a_measure(right_ones: usize) {
    let measured = report::measure_deck(true, |track, rate, jumps| {
        let half = ms(rate, 4.9);
        let up = rise(half);
        let holes: Vec<u64> = jumps.iter().skip(right_ones).map(|j| j.0 - 2 * half as u64).collect();
        let sound = move |from: u64, out: &mut [Frame]| {
            for (now, frame) in (from..).zip(out) {
                for place in holes.iter().filter_map(|&hole| now.checked_sub(hole)) {
                    let place = place as usize;
                    if place < 2 * half {
                        scale(frame, if place < half { up[half - 1 - place] } else { up[place - half] });
                    }
                }
            }
        };
        Box::new(Changed { inner: right(track, rate, jumps), sound, status: |s| s })
    });
    assert!(!failed(&measured).is_empty(), "a hole of 10 ms at each jump passed every measure");
}

/// `Status::frame`: "The next output frame to be made." The program places every press with it. A deck that tells the
/// status of one block ago is wrong by 256 frames, 5.8 ms, and nothing compares its count with the frames made.
#[test]
fn a_status_that_is_one_block_old_fails_a_measure() {
    let measured = report::measure_deck(true, |track, rate, jumps| {
        let old =
            |s: Status| Status { frame: s.frame.saturating_sub(256), position: (s.position - 256.0).max(0.0), ..s };
        Box::new(Changed { inner: right(track, rate, jumps), sound: |_, _: &mut [Frame]| {}, status: old })
    });
    assert!(!failed(&measured).is_empty(), "a status of one block ago passed every measure");
}

/// `State::Paused`: "Silent, waiting at a position." This deck says so while it plays.
#[test]
fn a_deck_that_says_paused_while_it_plays_fails_a_measure() {
    let measured = report::measure_deck(true, |track, rate, jumps| {
        let paused = |s: Status| Status { state: State::Paused, ..s };
        Box::new(Changed { inner: right(track, rate, jumps), sound: |_, _: &mut [Frame]| {}, status: paused })
    });
    assert!(!failed(&measured).is_empty(), "Paused while playing passed every measure");
}

/// `measure_deck` is for decks that play from frame 0 and end each blend at the jump. The rules of step 1 let a start
/// rise in 2 ms, and let the old sound fall for 10 ms after a jump that nobody could know in advance. A deck that does
/// that needs a script of its own, and here it fails nothing but what those two change.
#[test]
fn a_deck_that_follows_the_rules_of_step_1_differs_only_where_it_starts_and_jumps() {
    let measured = report::measure_deck(true, |track, rate, jumps| {
        let (start, stop) = (rise(ms(rate, 2.0)), rise(ms(rate, 10.0)));
        let jumps: Vec<(u64, u64)> = jumps.to_vec();
        let same = track.clone();
        let sound = move |from: u64, out: &mut [Frame]| {
            for (i, frame) in out.iter_mut().enumerate() {
                let now = from + i as u64;
                let (mut began, mut place, mut old) = (0, 0, None);
                for &(at, to) in jumps.iter().filter(|j| j.0 <= now) {
                    old = Some(place + (now - began));
                    (began, place) = (at, to);
                }
                let since = (now - began) as usize;
                let mut one = [SILENCE];
                same.read((place + since as u64) as i64, &mut one);
                scale(&mut one[0], start.get(since).copied().unwrap_or(1.0));
                *frame = one[0];
                if let (Some(old), true) = (old, since < stop.len()) {
                    same.read(old as i64, &mut one);
                    scale(&mut one[0], stop[stop.len() - 1 - since]);
                    *frame = [frame[0] + one[0][0], frame[1] + one[0][1]];
                }
            }
        };
        Box::new(Changed { inner: right(track, rate, &[]), sound, status: |s| s })
    });
    // The inner deck knows nothing of the jumps, so its position is wrong here.
    let wrong: Vec<_> = failed(&measured).into_iter().filter(|m| m.0 != "Pos").collect();
    assert_eq!(wrong.iter().map(|m| m.0).collect::<Vec<_>>(), ["Exact", "Noise"], "{wrong:?}");
    // Two runs that start, and 100 jumps.
    let frames = (2 * ms(RATE, 2.0) + 100 * ms(RATE, 10.0)) as f64;
    assert!(wrong[0].1.is_some_and(|exact| exact <= frames), "{wrong:?}");
}

// Playing a script.

/// Gives a track back but keeps a second handle to its sound, and lets go of it one block later.
struct Keeps {
    frame: u64,
    handle: Option<Arc<Track>>,
    back: Option<Loaded>,
    age: u32,
}

fn keeps() -> Keeps {
    Keeps { frame: 0, handle: None, back: None, age: 0 }
}

impl Deck for Keeps {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        if let Press::Load(loaded) = press.press {
            self.handle = Some(loaded.track.another());
            self.back = Some(loaded);
        }
        Ok(())
    }
    fn render(&mut self, out: &mut [Frame]) {
        out.fill(SILENCE);
        self.frame += out.len() as u64;
        self.age += 1;
        if self.age == 3 {
            self.handle = None;
        }
    }
    fn status(&self) -> Status {
        Status { frame: self.frame, ..Status::default() }
    }
    fn take_back(&mut self) -> Option<Loaded> {
        self.back.take()
    }
    fn set_rate(&mut self, _: u32) {}
}

fn load() -> Press {
    Press::Load(Loaded { track: Track::from_frames(RATE, &[[0.5; 2]; 1000]), beats: Arc::new(Beats::default()) })
}

/// The damage: in a program, this deck frees the whole track inside the sound card's deadline.
#[test]
fn a_kept_handle_frees_the_track_during_a_block() {
    let mut deck = keeps();
    let mut out = [SILENCE; 256];
    assert!(deck.press(Stamped { press: load(), at: 0, heard: 0 }).is_ok());
    guard::forbid(|| deck.render(&mut out));
    drop(deck.take_back());
    guard::forbid(|| deck.render(&mut out));
    assert!(panic_of(|| guard::forbid(|| deck.render(&mut out))).is_some());
}

/// `Deck::take_back`: "The deck keeps no other way to reach it or its beats." `run` counts the holders of the
/// `Arc`, and the only other way to reach the sound reserves memory, which `run` forbids.
#[test]
fn run_notices_a_deck_that_keeps_a_second_handle_to_a_track() {
    let script = Script::new(256 * 6).press(0, load());
    let panic = panic_of(|| run(&mut keeps(), &script, &Blocks::Same(256)));
    assert!(panic.is_some(), "the deck kept a way to reach the sound, and run said nothing");
}

/// `Slowest::share`: "`nanos` against the time the sound card gives for a block of that size." After a change to
/// 96 kHz a block of 256 has 2.7 ms and not 5.8 ms. A block that takes 3.5 ms is late there.
#[test]
fn a_late_block_after_a_rate_change_is_late() {
    struct Busy(u64);
    impl Deck for Busy {
        fn press(&mut self, _: Stamped) -> Result<(), Stamped> {
            Ok(())
        }
        fn render(&mut self, out: &mut [Frame]) {
            let start = Instant::now();
            out.fill(SILENCE);
            while self.0 >= 512 && start.elapsed() < Duration::from_micros(3500) {
                std::hint::spin_loop();
            }
            self.0 += out.len() as u64;
        }
        fn status(&self) -> Status {
            Status { frame: self.0, ..Status::default() }
        }
        fn take_back(&mut self) -> Option<Loaded> {
            None
        }
        fn set_rate(&mut self, _: u32) {}
    }
    let script = Script::new(1024).rate(512, 96_000);
    let slow = slowest(&|| Box::new(Busy(0)), &script, 256, RATE, 3);
    assert!(slow.share > 1.0, "3.5 ms of work in 2.7 ms has a share of {:.2}", slow.share);
}

// Kicks.

fn worst(found: &[Kick]) -> (f64, f64) {
    let level = found.iter().map(|k| k.db.abs()).fold(0.0, f64::max);
    (level, found.iter().map(|k| k.rest).fold(f64::NEG_INFINITY, f64::max))
}

/// The spec: "Where each one lands on each side, against where it should, and how loud it is", within 0.1 dB.
/// `Kick::db` is one number for both sides, so a side that is too loud hides one that is too quiet.
#[test]
fn a_wrong_balance_shows_in_the_level() {
    let mut sound = tracks::kicks(RATE, 44_100, &[5000.0]);
    for frame in &mut sound {
        *frame = [frame[0] * 1.3, frame[1] * 0.55];
    }
    let found = kicks(&sound, RATE, 1.0);
    let (level, rest) = worst(&found);
    assert!(
        found.len() != 1 || level > LEVEL_LIMIT_DB || rest > SHAPE_LIMIT_DB,
        "left +2.3 dB and right -5.2 dB, and the kick measures {level:.3} dB with a rest of {rest:.0} dB",
    );
}

/// `kicks`: "a kick that is missing, doubled or far too late can't hide." An echo of -24 dB is below what counts as a
/// kick, and it starts after the 80 ms in which `Kick::rest` looks.
#[test]
fn a_quiet_double_shows() {
    let quiet = level(-24.0) as f32;
    let mut hidden = Vec::new();
    for late in [30.0, 60.0, 90.0, 100.0, 120.0, 140.0] {
        let mut sound = tracks::kicks(RATE, 44_100, &[5000.0]);
        let echo = tracks::kicks(RATE, 44_100, &[5000.0 + late * 44.1]);
        for (frame, echo) in sound.iter_mut().zip(&echo) {
            *frame = [frame[0] + quiet * echo[0], frame[1] + quiet * echo[1]];
        }
        let found = kicks(&sound, RATE, 1.0);
        let (_, rest) = worst(&found);
        if found.len() == 1 && rest < SHAPE_LIMIT_DB {
            hidden.push(format!("{late} ms late: rest {rest:.0} dB"));
        }
    }
    assert!(hidden.is_empty(), "a second kick of -24 dB was not seen: {hidden:?}");
}

/// `kicks`: "A kick cut short by the next one, as in a very short loop, still has the right count and place." A right
/// deck loops a kick, and each lap ends before the kick does.
#[test]
fn a_right_short_loop_has_every_kick_in_its_place() {
    let track = Track::from_frames(RATE, &tracks::kicks(RATE, 44_100 * 2, &[22_050.0]));
    let mut bad = Vec::new();
    for length in [90.0, 125.0, 150.0, 187.5] {
        let lap = ms(RATE, length) as u64;
        let from = 22_050 - ms(RATE, 15.0) as u64;
        let jumps: Vec<(u64, u64)> = (1..=8).map(|n| (from + n * lap, from)).collect();
        let script = Script::new(from + 8 * lap + 22_050);
        let sound = run(&mut right(track.clone(), RATE, &jumps), &script, &Blocks::Same(256)).sound;
        let found = kicks(&sound, RATE, 1.0);
        assert_eq!(found.len(), 9, "laps of {length} ms");
        let places = (0..9).map(|n| 22_050.0 + (n * lap) as f64);
        let late = found.iter().zip(places).map(|(k, at)| (k.at - at).abs() / 44.1).fold(0.0, f64::max);
        if late > 0.1 {
            bad.push(format!("{length} ms: {late:.3} ms late"));
        }
    }
    assert!(bad.is_empty(), "right loops called bad: {bad:?}");
}

/// Kicks on top of each other, at random places. This is what held.
#[test]
fn overlapping_kicks_measure_right() {
    let mut random = Random(5);
    for rate in RATES {
        for _ in 0..12 {
            let mut at = vec![ms(rate, 40.0) as f64];
            while at.len() < 8 {
                let gap = 60.0 + 200.0 * random.number().abs();
                at.push(at[at.len() - 1] + gap * f64::from(rate) / 1000.0);
            }
            let end = at[7] as usize + ms(rate, 250.0);
            let found = kicks(&tracks::kicks(rate, end, &at), rate, 1.0);
            assert_eq!(found.len(), at.len(), "at {rate}");
            let late = found.iter().zip(&at).map(|(k, at)| (k.at - at).abs()).fold(0.0, f64::max);
            let (level, rest) = worst(&found);
            assert!(late < 0.01 * f64::from(rate) / 1000.0, "{late} frames late at {rate}");
            assert!(level < 0.05 && rest < SHAPE_LIMIT_DB, "level {level}, rest {rest} at {rate}");
        }
    }
}

// Clicks.

/// The loudest click in pieces cut at many places inside a rise of `length` ms, at one rate.
fn cut_in_a_rise(rate: u32, length: f64) -> f64 {
    let up = rise(ms(rate, length));
    let notes = tracks::low_notes(rate, ms(rate, 400.0));
    let mut loudest = f64::NEG_INFINITY;
    for start in [20.3, 101.5, 182.7].map(|at| ms(rate, at)) {
        let mut sound = notes[..start + ms(rate, 50.0)].to_vec();
        sound[..start].fill(SILENCE);
        for (frame, &by) in sound[start..].iter_mut().zip(&up) {
            scale(frame, by);
        }
        assert!(click(&sound, rate).db < CLICK, "the rise itself clicks");
        for cut in (0..up.len()).step_by((up.len() / 30).max(1)) {
            loudest = loudest.max(click(&sound[start + cut..], rate).db);
        }
    }
    loudest
}

/// `click`: "Cut at least 10 ms away from a jump, a start or a stop". The engine starts every sound with a rise of 2 ms.
#[test]
fn a_cut_10_ms_after_a_start_of_2_ms_is_no_click() {
    for rate in RATES {
        let up = rise(ms(rate, 2.0));
        let notes = tracks::low_notes(rate, ms(rate, 400.0));
        for start in [20.3, 101.5, 182.7].map(|at| ms(rate, at)) {
            let mut sound = notes[..start + ms(rate, 80.0)].to_vec();
            sound[..start].fill(SILENCE);
            for (frame, &by) in sound[start..].iter_mut().zip(&up) {
                scale(frame, by);
            }
            for cut in (0..ms(rate, 12.0)).step_by(37) {
                let after = click(&sound[start + ms(rate, 12.0) + cut..], rate).db;
                let before = click(&sound[..start + ms(rate, 12.0) + cut], rate).db;
                assert!(after < CLICK && before < CLICK, "{after:.1} and {before:.1} dB at {rate}, {cut} frames on");
            }
        }
    }
}

/// The same with the 5 and 10 ms of the other blends. This is what held.
#[test]
fn a_cut_inside_a_longer_blend_is_no_click() {
    for rate in RATES {
        for length in [5.0, 10.0] {
            let found = cut_in_a_rise(rate, length);
            assert!(found < -100.0, "{length} ms at {rate}: {found:.1} dB");
        }
    }
}

/// The loudest click in pieces of low notes played at `speed`, with nothing else in them.
fn fast_notes(speed: f64) -> f64 {
    let notes = [(41.0, 0.1), (55.0, 0.3), (82.5, 0.6), (110.0, 0.8), (165.0, 0.2)];
    let sound = sounds::sound(RATE, RATE as usize, |t| {
        let n: f64 = notes.iter().map(|(hz, turn)| 0.18 * (TAU * (hz * speed * t + turn)).sin()).sum();
        [n, n]
    });
    (0..30).map(|k| click(&sound[k * 777..][..8000], RATE).db).fold(f64::NEG_INFINITY, f64::max)
}

/// `click`: "keep the notes under 1 kHz (5 times normal speed)".
#[test]
fn low_notes_at_5_times_the_speed_are_no_click() {
    let found = [2.0, 3.5, 5.0].map(fast_notes);
    assert!(found.iter().all(|&db| db < CLICK), "2, 3.5 and 5 times the speed: {found:.1?} dB");
}

/// `click`: a click in the first or last 10 ms "can measure up to 10 dB too quiet". Here the sound falls to silence in
/// a straight line, and both corners are inside the recording.
#[test]
fn a_click_near_the_end_loses_at_most_10_db() {
    let mut worst = (0.0, String::new());
    for rate in RATES {
        let notes = tracks::low_notes(rate, 40_000);
        for place in 0..40 {
            let (from, len) = (8000 + 311 * place, ms(rate, 12.4));
            let fall = ms(rate, 3.4);
            let end = from + len - 6;
            let mut sound = notes.clone();
            for (i, frame) in sound[end - fall..].iter_mut().enumerate() {
                scale(frame, (1.0 - i as f64 / fall as f64).max(0.0));
            }
            let whole = click(&sound[from - 6000..from + len + 6000], rate).db;
            let piece = click(&sound[from..from + len], rate).db;
            if whole > CLICK && piece - whole < worst.0 {
                worst = (piece - whole, format!("at {rate}: {whole:.1} dB measures {piece:.1} dB"));
            }
        }
    }
    assert!(worst.0 >= -10.0, "{:.1} dB lost, {}", worst.0, worst.1);
}

/// One wrong number anywhere near an end, at every height from full volume to the limit. This is what held.
#[test]
fn one_wrong_number_near_an_end_is_heard() {
    let mut random = Random(9);
    for rate in RATES {
        let notes = tracks::low_notes(rate, 30_000);
        for _ in 0..40 {
            let from = random.below(10_000) as usize;
            let len = ms(rate, 6.0) + random.below(4000) as usize;
            let near = 1 + random.below(ms(rate, 5.0) as u64) as usize;
            let high = level(-60.0 * random.number().abs());
            let mut sound = notes[from..from + len].to_vec();
            let at = if random.below(2) == 0 { near } else { len - 1 - near };
            sound[at][1] += high as f32;
            let found = click(&sound, rate).db;
            assert!(found > db(high) - 4.0, "{:.1} dB at {at} of {len} measures {found:.1} dB", db(high));
        }
    }
}
