//! Measures any deck against the targets of `engine/SPEC.md`.

pub mod baseline;
pub mod jumps;
pub mod loops;
pub mod rates;
pub mod real;
#[cfg(test)]
mod reference;
pub mod tempo;
pub mod wheel;

use crate::measure;
use crate::pretend::{Fault, Pretend};
use crate::run::{Blocks, Script, run, slowest};
use crate::tracks;
use deck_core::{Deck, Frame, Loaded, Stamped, State, Status, Track};
use std::f64::consts::{PI, TAU};
use std::sync::{Arc, OnceLock};

pub use baseline::{Baseline, Comparison, cpu_name};
pub use jumps::NOT_BUILT;
pub use loops::LOOP_HOLD_LIMIT_DB;
pub use rates::{FALSE_NOTES_LIMIT_DB, HIGH_NOTES_LIMIT_DB};
pub use real::{
    MEMORY_LIMIT_MB, OPEN_READY_LIMIT_SECS, PRESS_SPREAD_LIMIT_MS, PRESS_TARGET_TOL_MS, RealMeasurement,
    SPEED_LIMIT_PCT, measure_open_file, measure_real_deck,
};
pub use tempo::{KEY_LOCK_BEAT_LIMIT_MS, KEY_LOCK_STRETCH};
pub use wheel::{
    WHEEL_FALSE_LIMIT_DB, WHEEL_JOG_LIMIT_MS, WHEEL_PAD_LIMIT_MS, WHEEL_SCRATCH_LIMIT_MS, WHEEL_SPREAD_LIMIT_MS,
};

pub const RATE: u32 = 44_100;
const BLOCK: usize = 256;
const TIMING_RUNS: usize = 5;
/// The spec asks that a loop hasn't drifted after this many repeats.
const LAPS: u64 = 100;

/// Target limits from `engine/SPEC.md`.
pub const CLICK_LIMIT_DB: f64 = -80.0;
pub const BEAT_LIMIT_MS: f64 = 0.1;
pub const LEVEL_LIMIT_DB: f64 = 0.1;
/// What is left of a kick when the right kick is taken away from it.
pub const SHAPE_LIMIT_DB: f64 = -60.0;
/// For a deck that keeps the pitch while the speed changes.
pub const PITCH_LIMIT_CENTS: f64 = 1.0;
/// 0.001% of speed, in cents. Without that pitch keeping, a wrong speed is a wrong pitch, so the report uses this one.
pub const SPEED_LIMIT_CENTS: f64 = 0.0173;
pub const NOISE_LIMIT_DB: f64 = -90.0;
pub const POSITION_LIMIT_FRAMES: f64 = 1.0;
pub const SLOW_LIMIT_SHARE: f64 = 0.10;

/// One measurement of a deck.
#[derive(Debug, Clone)]
pub struct Measurement {
    pub name: &'static str,
    pub value: Option<f64>,
    pub unit: &'static str,
    pub limit: &'static str,
    pub ok: bool,
    pub info: bool,
}

/// One row of the built-in self-check table.
#[derive(Debug, Clone)]
pub struct Row {
    pub name: &'static str,
    pub measurements: Vec<Measurement>,
    pub expected_failures: &'static [&'static str],
}

impl Row {
    /// Whether the deck failed every measure it was meant to fail, and passed all the others. A measure that is missing
    /// caught nothing.
    pub fn matches_expectation(&self) -> bool {
        let failed = |name: &str| self.measurements.iter().any(|m| m.name == name && !m.info && !m.ok);
        self.expected_failures.iter().all(|name| failed(name))
            && self.measurements.iter().all(|m| m.info || m.ok || self.expected_failures.contains(&m.name))
    }
}

struct Fixtures {
    places_frames: Vec<Frame>,
    places_track: Arc<Track>,
    places_jumps: Vec<(u64, u64)>,
    places_script: Script,

    low_track: Arc<Track>,
    low_jumps: Vec<(u64, u64)>,
    low_script: Script,

    kick_track: Arc<Track>,
    kick_jumps: Vec<(u64, u64)>,
    kick_script: Script,
    kick_expected: Vec<f64>,

    note_track: Arc<Track>,
    note_script: Script,
    note_jumps: Vec<(u64, u64)>,
    note_jump_script: Script,

    time_track: Arc<Track>,
    time_jumps: Vec<(u64, u64)>,
    time_script: Script,
}

fn fixtures() -> &'static Fixtures {
    static FIXTURES: OnceLock<Fixtures> = OnceLock::new();
    FIXTURES.get_or_init(Fixtures::build)
}

/// Fades the start of a track from 0 to 1 over `fade_len` frames with a `sin^6` cumulative curve,
/// whose first five derivatives vanish at both ends so there is no edge at frame 0 or at `fade_len`.
pub(crate) fn soft_start(frames: &mut [Frame], fade_len: usize) {
    let len = fade_len.min(frames.len());
    if len == 0 {
        return;
    }
    let steps = len + 1;
    let mut weights = Vec::with_capacity(steps);
    let mut total = 0.0_f64;
    for k in 0..steps {
        let t = (k as f64 + 0.5) / steps as f64;
        let s = (PI * t).sin();
        let s2 = s * s;
        let w = s2 * s2 * s2;
        weights.push(w);
        total += w;
    }
    let mut acc = 0.0_f64;
    for (frame, &w) in frames.iter_mut().take(len).zip(&weights) {
        acc += w;
        let gain = acc / total;
        frame[0] = (f64::from(frame[0]) * gain) as f32;
        frame[1] = (f64::from(frame[1]) * gain) as f32;
    }
}

impl Fixtures {
    fn build() -> Fixtures {
        let r = u64::from(RATE);

        let places_frames = tracks::places(0, (r * 2) as usize);
        let places_track = Track::from_frames(RATE, &places_frames);
        // A loop of 60 ms, with a length that no block size fits into.
        let lap = 2_647;
        let places_jumps: Vec<(u64, u64)> = (0..LAPS).map(|n| (r / 2 + n * lap, r / 4)).collect();
        let places_script = Script::new(r + LAPS * lap);

        // Soft 100 ms start removes the file edge at frame 0 so the whole recording counts for clicks.
        let mut low_frames = tracks::low_notes(RATE, (r * 3) as usize);
        soft_start(&mut low_frames, (r / 10) as usize);
        let low_track = Track::from_frames(RATE, &low_frames);
        // Non-harmonic jump distances avoid landing in phase with integer-Hz low notes on a hard cut.
        let low_jumps = vec![(r, r - 16_393), (r * 2, r * 2 - 52_781)];
        let low_script = Script::new(r * 3);

        // Kicks every 0.5 s (120 BPM) through 3.0 s. Jump halfway between kicks (2.25 s -> 0.75 s) so the 10 ms blend
        // lands in silence between kicks and the post-jump kicks continue the exact 0.5 s grid through 4.5 s.
        let kick_at: Vec<f64> = (1..=6).map(|i| i as f64 * 0.5 * f64::from(RATE)).collect();
        let kick_frames = tracks::kicks(RATE, (r * 5) as usize, &kick_at);
        let kick_track = Track::from_frames(RATE, &kick_frames);
        let kick_jumps = vec![(r * 9 / 4, r * 3 / 4)];
        let kick_script = Script::new(r * 5);
        let kick_expected: Vec<f64> = (1..=9).map(|i| i as f64 * 0.5 * f64::from(RATE)).collect();

        // Longer than note_script so a faster pitch fault never runs past the end of the track.
        let note_frames = tracks::note(RATE, (r * 3) as usize, 440.0, 1.0);
        let note_track = Track::from_frames(RATE, &note_frames);
        let note_script = Script::new(r * 2);
        // A loop of exactly 44 turns of the note, and 66 for the first jump. A right jump changes nothing at all in the sound.
        let note_lap = r / 10;
        let note_jumps: Vec<(u64, u64)> = (0..LAPS).map(|n| (r + n * note_lap, r - 3 * r / 20)).collect();
        let note_jump_script = Script::new(2 * r + LAPS * note_lap);

        let time_track = low_track.clone();
        let time_jumps = low_jumps.clone();
        let time_frames = (r * 3 / BLOCK as u64) * BLOCK as u64;
        let time_script = Script::new(time_frames);

        Fixtures {
            places_frames,
            places_track,
            places_jumps,
            places_script,
            low_track,
            low_jumps,
            low_script,
            kick_track,
            kick_jumps,
            kick_script,
            kick_expected,
            note_track,
            note_script,
            note_jumps,
            note_jump_script,
            time_track,
            time_jumps,
            time_script,
        }
    }
}

fn count_wrong_frames(sound: &[Frame], track: &[Frame], jumps: &[(u64, u64)], rate: u32) -> u64 {
    let blend = ((f64::from(rate) * 0.010).round() as usize).max(1);
    let mut wrong = 0_u64;
    let mut out_from = 0usize;
    let mut track_from = 0usize;

    for &(jump_out, jump_to) in jumps {
        let jump_out = jump_out as usize;
        let exact_end = jump_out.saturating_sub(blend).min(sound.len());
        for i in out_from..exact_end {
            let expected = track[track_from + (i - out_from)];
            if sound[i][0].to_bits() != expected[0].to_bits() || sound[i][1].to_bits() != expected[1].to_bits() {
                wrong += 1;
            }
        }
        out_from = jump_out;
        track_from = jump_to as usize;
    }

    for i in out_from..sound.len() {
        let expected = track[track_from + (i - out_from)];
        if sound[i][0].to_bits() != expected[0].to_bits() || sound[i][1].to_bits() != expected[1].to_bits() {
            wrong += 1;
        }
    }
    wrong
}

/// How far the status was from what was heard, in frames. The bench counts the output frames itself, from 0: a deck that
/// is wrong about its own clock can't use it to look right about its position. During a blend two places sound at once, so
/// those frames say nothing about the position.
fn max_position_error(rec: &crate::run::Recording, jumps: &[(u64, u64)], rate: u32) -> Option<f64> {
    let blend = (f64::from(rate) * 0.010).round() as u64;
    let mut made = 0;
    let mut clock_err = 0;
    for block in &rec.blocks {
        made += block.frames as u64;
        clock_err = clock_err.max(made.abs_diff(block.status.frame));
    }
    if clock_err > 0 {
        return Some(clock_err as f64);
    }

    let runs = measure::runs(&rec.sound);
    let mut run_index = 0usize;
    let mut max_err: Option<f64> = None;

    for block in &rec.blocks {
        if !block.status.position.is_finite() {
            return Some(f64::INFINITY);
        }
        let sounds = matches!(block.status.state, State::Playing | State::Previewing);
        let now = block.status.frame;
        if jumps.iter().any(|&(at, _)| (at.saturating_sub(blend)..at).contains(&now)) {
            continue;
        }
        let end = now as usize;
        while run_index < runs.len() && runs[run_index].out + runs[run_index].frames <= end {
            run_index += 1;
        }
        if let Some(r) = runs.get(run_index)
            && end > r.out
            && end < r.out + r.frames
        {
            let heard = (r.place + (end - r.out) as u64) as f64;
            // Any place is wrong for a deck that says it is silent.
            let err = if sounds { (block.status.position - heard).abs() } else { f64::INFINITY };
            max_err = Some(max_err.map_or(err, |m| m.max(err)));
        }
    }
    max_err
}

/// Measures any deck made from `(track, rate, jumps)` against every target of `engine/SPEC.md`.
/// The deck must do what a right [`Pretend`] does: play from output frame 0, without a rise, and end each blend at the
/// jump. A deck that is started by a press, or blends after a jump that nobody could know in advance, needs a script and
/// limits of its own.
/// When `skip_time` is true, `Slow` and `First` are omitted.
pub fn measure_deck<F>(skip_time: bool, make: F) -> Vec<Measurement>
where
    F: Fn(Arc<Track>, u32, &[(u64, u64)]) -> Box<dyn Deck>,
{
    let f = fixtures();
    let blocks = Blocks::Same(BLOCK);

    let mut places_deck = make(f.places_track.clone(), RATE, &f.places_jumps);
    let places_rec = run(places_deck.as_mut(), &f.places_script, &blocks);
    // Once more without jumps: a deck can have another way of reading for that.
    let mut straight_deck = make(f.places_track.clone(), RATE, &[]);
    let straight_rec = run(straight_deck.as_mut(), &Script::new(u64::from(RATE)), &blocks);
    let wrong = count_wrong_frames(&places_rec.sound, &f.places_frames, &f.places_jumps, RATE)
        + count_wrong_frames(&straight_rec.sound, &f.places_frames, &[], RATE);
    let pos_err =
        match (max_position_error(&places_rec, &f.places_jumps, RATE), max_position_error(&straight_rec, &[], RATE)) {
            (Some(jumping), Some(straight)) => Some(jumping.max(straight)),
            _ => None,
        };

    let mut click_deck = make(f.low_track.clone(), RATE, &f.low_jumps);
    let click_rec = run(click_deck.as_mut(), &f.low_script, &blocks);
    let click_db = measure::click(&click_rec.sound, RATE).db;
    let click_ok = !click_db.is_nan() && click_db < CLICK_LIMIT_DB;

    let mut kick_deck = make(f.kick_track.clone(), RATE, &f.kick_jumps);
    let kick_rec = run(kick_deck.as_mut(), &f.kick_script, &blocks);
    let found_kicks = measure::kicks(&kick_rec.sound, RATE, 1.0);
    let (beat_ms, level_db, shape_db) = if found_kicks.len() == f.kick_expected.len() {
        let max_frames = found_kicks
            .iter()
            .zip(&f.kick_expected)
            .map(|(k, &expected)| (k.at - expected).abs() + k.apart / 2.0)
            .fold(0.0_f64, f64::max);
        let max_db = found_kicks.iter().map(|k| k.db.abs()).fold(0.0_f64, f64::max);
        let max_rest = found_kicks.iter().map(|k| k.rest).fold(f64::NEG_INFINITY, f64::max);
        (Some(max_frames / f64::from(RATE) * 1000.0), Some(max_db), Some(max_rest))
    } else {
        (None, None, None)
    };
    let beat_ok = beat_ms.is_some_and(|ms| ms <= BEAT_LIMIT_MS);
    let level_ok = level_db.is_some_and(|db| db <= LEVEL_LIMIT_DB);
    let shape_ok = shape_db.is_some_and(|db| db < SHAPE_LIMIT_DB);

    let mut note_deck = make(f.note_track.clone(), RATE, &[]);
    let note_rec = run(note_deck.as_mut(), &f.note_script, &blocks);
    let pitch_cents = measure::pitch(&note_rec.sound, RATE).map(|hz| measure::cents(hz, 440.0).abs());
    let pitch_ok = pitch_cents.is_some_and(|c| c < SPEED_LIMIT_CENTS);
    // The second time with jumps: a blend that loses or adds something is noise too, and nothing else would show it.
    let mut jump_deck = make(f.note_track.clone(), RATE, &f.note_jumps);
    let jump_rec = run(jump_deck.as_mut(), &f.note_jump_script, &blocks);
    let noise_db = match (measure::noise(&note_rec.sound, RATE), measure::noise(&jump_rec.sound, RATE)) {
        (Some(without), Some(with)) => Some(without.max(with)),
        _ => None,
    };
    let noise_ok = noise_db.is_some_and(|db| !db.is_nan() && db < NOISE_LIMIT_DB);

    let mut out = vec![
        Measurement { name: "Exact", value: Some(wrong as f64), unit: "", limit: "0", ok: wrong == 0, info: false },
        Measurement { name: "Click", value: Some(click_db), unit: "dB", limit: "<-80 dB", ok: click_ok, info: false },
        Measurement { name: "Beat", value: beat_ms, unit: "ms", limit: "<=0.1 ms", ok: beat_ok, info: false },
        Measurement { name: "Level", value: level_db, unit: "dB", limit: "<=0.1 dB", ok: level_ok, info: false },
        Measurement { name: "Shape", value: shape_db, unit: "dB", limit: "<-60 dB", ok: shape_ok, info: false },
        Measurement { name: "Pitch", value: pitch_cents, unit: "c", limit: "<.017c", ok: pitch_ok, info: false },
        Measurement { name: "Noise", value: noise_db, unit: "dB", limit: "<-90 dB", ok: noise_ok, info: false },
        Measurement {
            name: "Pos",
            value: pos_err,
            unit: "fr",
            limit: "<1 fr",
            ok: pos_err.is_some_and(|e| e < POSITION_LIMIT_FRAMES),
            info: false,
        },
    ];

    if !skip_time {
        let make_time = || make(f.time_track.clone(), RATE, &f.time_jumps);
        let slow = slowest(&make_time, &f.time_script, BLOCK, RATE, TIMING_RUNS);
        out.push(Measurement {
            name: "Slow",
            value: Some(slow.share * 100.0),
            unit: "%",
            limit: "<10%",
            ok: slow.share < SLOW_LIMIT_SHARE,
            info: false,
        });
        out.push(Measurement {
            name: "First",
            value: Some(slow.first * 100.0),
            unit: "%",
            limit: "info",
            ok: true,
            info: true,
        });
    }

    out
}

/// Wraps a right [`Pretend`] deck with one extra sound or position fault for the built-in self-check.
struct Wrapped {
    inner: Pretend,
    transform: fn(u64, Frame) -> Frame,
    ahead: f64,
}

impl Deck for Wrapped {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        self.inner.press(press)
    }

    fn render(&mut self, out: &mut [Frame]) {
        let from = self.inner.status().frame;
        self.inner.render(out);
        for (i, frame) in out.iter_mut().enumerate() {
            *frame = (self.transform)(from + i as u64, *frame);
        }
    }

    fn status(&self) -> Status {
        let s = self.inner.status();
        Status { position: s.position + self.ahead, state: State::Playing, ..s }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.inner.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        self.inner.set_rate(rate);
    }
}

fn identity(_: u64, f: Frame) -> Frame {
    f
}

fn swap_sides(_: u64, [l, r]: Frame) -> Frame {
    [r, l]
}

fn silence_right(_: u64, [l, _]: Frame) -> Frame {
    [l, 0.0]
}

fn add_hum(i: u64, f: Frame) -> Frame {
    let hum = 0.001 * (TAU * 50.0 * i as f64 / f64::from(RATE)).sin();
    f.map(|n| (f64::from(n) + hum) as f32)
}

type DeckMaker = fn(Arc<Track>, u32, &[(u64, u64)]) -> Box<dyn Deck>;

struct Case {
    name: &'static str,
    expected_failures: &'static [&'static str],
    make: DeckMaker,
}

fn make_none(t: Arc<Track>, r: u32, j: &[(u64, u64)]) -> Box<dyn Deck> {
    Box::new(Pretend::new(t, r, j, Fault::None))
}

fn make_click(t: Arc<Track>, r: u32, j: &[(u64, u64)]) -> Box<dyn Deck> {
    Box::new(Pretend::new(t, r, j, Fault::Click))
}

fn make_late(t: Arc<Track>, r: u32, j: &[(u64, u64)]) -> Box<dyn Deck> {
    Box::new(Pretend::new(t, r, j, Fault::Late(0.5)))
}

fn make_pitch(t: Arc<Track>, r: u32, j: &[(u64, u64)]) -> Box<dyn Deck> {
    Box::new(Pretend::new(t, r, j, Fault::Pitch(3.0)))
}

fn make_slow(t: Arc<Track>, r: u32, j: &[(u64, u64)]) -> Box<dyn Deck> {
    Box::new(Pretend::new(t, r, j, Fault::Slow(0.30)))
}

fn make_swapped(t: Arc<Track>, r: u32, j: &[(u64, u64)]) -> Box<dyn Deck> {
    Box::new(Wrapped { inner: Pretend::new(t, r, j, Fault::None), transform: swap_sides, ahead: 0.0 })
}

fn make_one_side(t: Arc<Track>, r: u32, j: &[(u64, u64)]) -> Box<dyn Deck> {
    Box::new(Wrapped { inner: Pretend::new(t, r, j, Fault::None), transform: silence_right, ahead: 0.0 })
}

fn make_hum(t: Arc<Track>, r: u32, j: &[(u64, u64)]) -> Box<dyn Deck> {
    Box::new(Wrapped { inner: Pretend::new(t, r, j, Fault::None), transform: add_hum, ahead: 0.0 })
}

fn make_pos(t: Arc<Track>, r: u32, j: &[(u64, u64)]) -> Box<dyn Deck> {
    Box::new(Wrapped { inner: Pretend::new(t, r, j, Fault::None), transform: identity, ahead: 0.075 * f64::from(r) })
}

/// Runs the built-in self-check decks: the right deck plus each known fault.
pub fn run_self_check(skip_time: bool) -> Vec<Row> {
    let cases = [
        Case { name: "right", expected_failures: &[], make: make_none },
        Case { name: "click", expected_failures: &["Click"], make: make_click },
        Case { name: "0.5ms late", expected_failures: &["Exact", "Beat", "Noise"], make: make_late },
        Case {
            name: "3 cents",
            expected_failures: &["Exact", "Beat", "Shape", "Pitch", "Noise", "Pos"],
            make: make_pitch,
        },
        Case { name: "slow", expected_failures: &["Slow"], make: make_slow },
        Case { name: "swapped", expected_failures: &["Exact", "Beat", "Level", "Shape", "Pos"], make: make_swapped },
        Case { name: "one side", expected_failures: &["Exact", "Level", "Pos"], make: make_one_side },
        Case { name: "hum -60dB", expected_failures: &["Exact", "Shape", "Noise", "Pos"], make: make_hum },
        Case { name: "pos +75ms", expected_failures: &["Pos"], make: make_pos },
    ];

    cases
        .into_iter()
        .map(|case| {
            let measurements = measure_deck(skip_time, case.make);
            let expected_failures = if skip_time && case.name == "slow" { &[] } else { case.expected_failures };
            Row { name: case.name, measurements, expected_failures }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_check_passes_without_time() {
        let rows = run_self_check(true);
        for row in &rows {
            assert!(
                row.matches_expectation(),
                "deck '{}' mismatch: expected {:?}, got {:?}",
                row.name,
                row.expected_failures,
                row.measurements.iter().filter(|m| !m.ok).map(|m| (m.name, m.value)).collect::<Vec<_>>(),
            );
        }
    }

    #[test]
    fn click_at_frame_200_fails_click_measure() {
        let results = measure_deck(true, |track, rate, jumps| {
            let inner = Pretend::new(track, rate, jumps, Fault::None);
            Box::new(Wrapped { inner, transform: |i, [l, r]| if i == 200 { [l + 0.1, r] } else { [l, r] }, ahead: 0.0 })
        });
        let click = results.iter().find(|m| m.name == "Click").unwrap();
        assert!(!click.ok, "click at frame 200 was missed: {click:?}");
    }
}
