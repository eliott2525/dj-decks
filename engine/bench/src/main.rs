//! `cargo run --release -p deck-bench` measures everything and prints it.

use deck_bench::measure;
use deck_bench::pretend::{Fault, Pretend};
use deck_bench::run::{Blocks, Script, run, slowest};
use deck_bench::tracks;
use deck_core::{Deck, Track};
use std::process::ExitCode;
use std::sync::Arc;

const RATE: u32 = 44_100;
const BLOCK: usize = 256;
const TIMING_RUNS: usize = 5;
/// Frames left out at the start of the click measure: 10 ms.
const EDGE: usize = 441;

const MAX_CLICK_DB: f64 = -80.0;
const MAX_CLICK_ABOVE_REF_DB: f64 = 6.0;
const MAX_BEAT_MS: f64 = 0.1;
const MAX_PITCH_CENTS: f64 = 1.0;
const MAX_TIME_SHARE: f64 = 0.10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Metric {
    Click,
    Beat,
    Pitch,
    Time,
}

struct DeckCase {
    name: &'static str,
    fault: Fault,
    expected_fail: Option<Metric>,
}

struct BenchResult {
    name: &'static str,
    click_db: f64,
    click_ok: bool,
    beat_ms: Option<f64>,
    beat_ok: bool,
    pitch_cents: Option<f64>,
    pitch_ok: bool,
    time_share: Option<f64>,
    time_ok: bool,
    expected_fail: Option<Metric>,
}

struct Fixtures {
    low_track: Arc<Track>,
    low_ref_db: f64,
    low_jumps: Vec<(u64, u64)>,
    low_script: Script,

    kick_track: Arc<Track>,
    kick_jumps: Vec<(u64, u64)>,
    kick_script: Script,
    kick_expected: Vec<f64>,

    note_track: Arc<Track>,
    note_script: Script,

    time_track: Arc<Track>,
    time_jumps: Vec<(u64, u64)>,
    time_script: Script,
}

impl Fixtures {
    fn build() -> Fixtures {
        let r = u64::from(RATE);

        // Longer than the script, so a deck that plays too fast doesn't run past the end.
        let low_frames = tracks::low_notes(RATE, (r * 4) as usize);
        let low_ref_db = measure::click(&low_frames, RATE).db;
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

        let time_track = low_track.clone();
        let time_jumps = low_jumps.clone();
        let time_frames = (r * 3 / BLOCK as u64) * BLOCK as u64;
        let time_script = Script::new(time_frames);

        Fixtures {
            low_track,
            low_ref_db,
            low_jumps,
            low_script,
            kick_track,
            kick_jumps,
            kick_script,
            kick_expected,
            note_track,
            note_script,
            time_track,
            time_jumps,
            time_script,
        }
    }
}

fn measure_deck<F>(
    name: &'static str,
    expected_fail: Option<Metric>,
    fixtures: &Fixtures,
    skip_time: bool,
    make: F,
) -> BenchResult
where
    F: Fn(Arc<Track>, u32, &[(u64, u64)]) -> Box<dyn Deck>,
{
    let blocks = Blocks::Same(BLOCK);

    let mut click_deck = make(fixtures.low_track.clone(), RATE, &fixtures.low_jumps);
    let click_rec = run(click_deck.as_mut(), &fixtures.low_script, &blocks);
    // The low notes begin at once, in the middle of a wave. A deck that reads between frames makes that edge of the file
    // audible, and it is the file's click and not the deck's. So this measure starts a little later.
    let click_db = measure::click(&click_rec.sound[EDGE..], RATE).db;
    let click_ok = click_db < MAX_CLICK_DB && click_db <= fixtures.low_ref_db + MAX_CLICK_ABOVE_REF_DB;

    let mut kick_deck = make(fixtures.kick_track.clone(), RATE, &fixtures.kick_jumps);
    let kick_rec = run(kick_deck.as_mut(), &fixtures.kick_script, &blocks);
    let found_kicks = measure::kicks(&kick_rec.sound, RATE, 1.0);
    let beat_ms = if found_kicks.len() == fixtures.kick_expected.len() {
        let max_frames = found_kicks
            .iter()
            .zip(&fixtures.kick_expected)
            .map(|(k, &expected)| (k.at - expected).abs())
            .fold(0.0_f64, f64::max);
        Some(max_frames / f64::from(RATE) * 1000.0)
    } else {
        None
    };
    let beat_ok = beat_ms.is_some_and(|ms| ms <= MAX_BEAT_MS);

    let mut note_deck = make(fixtures.note_track.clone(), RATE, &[]);
    let note_rec = run(note_deck.as_mut(), &fixtures.note_script, &blocks);
    let pitch_cents = measure::pitch(&note_rec.sound, RATE).map(|hz| measure::cents(hz, 440.0).abs());
    let pitch_ok = pitch_cents.is_some_and(|c| c <= MAX_PITCH_CENTS);

    let (time_share, time_ok) = if skip_time {
        (None, true)
    } else {
        let make_time = || make(fixtures.time_track.clone(), RATE, &fixtures.time_jumps);
        let slow = slowest(&make_time, &fixtures.time_script, BLOCK, RATE, TIMING_RUNS);
        (Some(slow.share), slow.share < MAX_TIME_SHARE)
    };

    BenchResult {
        name,
        click_db,
        click_ok,
        beat_ms,
        beat_ok,
        pitch_cents,
        pitch_ok,
        time_share,
        time_ok,
        expected_fail,
    }
}

fn check_result(r: &BenchResult, skip_time: bool) -> bool {
    match r.expected_fail {
        None => r.click_ok && r.beat_ok && r.pitch_ok && (skip_time || r.time_ok),
        Some(Metric::Click) => !r.click_ok,
        Some(Metric::Beat) => !r.beat_ok,
        Some(Metric::Pitch) => !r.pitch_ok,
        Some(Metric::Time) => skip_time || !r.time_ok,
    }
}

fn status_word(ok: bool) -> &'static str {
    if ok { "ok" } else { "FAIL" }
}

fn fmt_db(db: f64) -> String {
    if db.is_infinite() && db.is_sign_negative() { "-inf dB".to_string() } else { format!("{db:6.1} dB") }
}

fn fmt_ms(ms: Option<f64>) -> String {
    match ms {
        Some(v) => format!("{v:5.2} ms"),
        None => "  missed".to_string(),
    }
}

fn fmt_cents(cents: Option<f64>) -> String {
    match cents {
        Some(v) => format!("{v:5.2} c"),
        None => "   none".to_string(),
    }
}

fn fmt_pct(share: Option<f64>) -> String {
    match share {
        Some(v) => format!("{:5.1}%", v * 100.0),
        None => "     -".to_string(),
    }
}

fn print_table(results: &[BenchResult], skip_time: bool) {
    println!("OS: {}, CPU: {}", std::env::consts::OS, std::env::consts::ARCH);
    println!();
    if skip_time {
        println!("{:<16}  {:<18}  {:<16}  {:<15}", "Deck", "Click (< -80 dB)", "Beat (<= 0.1 ms)", "Pitch (<= 1 c)");
        println!(
            "{:<16}  {:<18}  {:<16}  {:<15}",
            "----------------", "------------------", "----------------", "---------------"
        );
    } else {
        println!(
            "{:<16}  {:<18}  {:<16}  {:<15}  {:<15}",
            "Deck", "Click (< -80 dB)", "Beat (<= 0.1 ms)", "Pitch (<= 1 c)", "Slowest (< 10%)"
        );
        println!(
            "{:<16}  {:<18}  {:<16}  {:<15}  {:<15}",
            "----------------", "------------------", "----------------", "---------------", "---------------"
        );
    }

    for r in results {
        let click = format!("{:>9}  {:>4}", fmt_db(r.click_db), status_word(r.click_ok));
        let beat = format!("{:>8}  {:>4}", fmt_ms(r.beat_ms), status_word(r.beat_ok));
        let pitch = format!("{:>7}  {:>4}", fmt_cents(r.pitch_cents), status_word(r.pitch_ok));
        if skip_time {
            println!("{:<16}  {:<18}  {:<16}  {:<15}", r.name, click, beat, pitch);
        } else {
            let time = format!("{:>6}  {:>4}", fmt_pct(r.time_share), status_word(r.time_ok));
            println!("{:<16}  {:<18}  {:<16}  {:<15}  {:<15}", r.name, click, beat, pitch, time);
        }
    }
}

fn parse_args() -> Result<bool, String> {
    let mut skip_time = false;
    for arg in std::env::args().skip(1) {
        if arg == "--skip-time" {
            skip_time = true;
        } else {
            return Err(format!("unknown argument: {arg}\nusage: deck-bench [--skip-time]"));
        }
    }
    Ok(skip_time)
}

fn main() -> ExitCode {
    let skip_time = match parse_args() {
        Ok(skip) => skip,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::FAILURE;
        }
    };

    let fixtures = Fixtures::build();
    let cases = [
        DeckCase { name: "pretend: none", fault: Fault::None, expected_fail: None },
        DeckCase { name: "pretend: click", fault: Fault::Click, expected_fail: Some(Metric::Click) },
        DeckCase { name: "pretend: late", fault: Fault::Late(0.5), expected_fail: Some(Metric::Beat) },
        DeckCase { name: "pretend: pitch", fault: Fault::Pitch(3.0), expected_fail: Some(Metric::Pitch) },
        DeckCase { name: "pretend: slow", fault: Fault::Slow(0.30), expected_fail: Some(Metric::Time) },
    ];

    let results: Vec<BenchResult> = cases
        .iter()
        .map(|case| {
            let fault = case.fault;
            measure_deck(case.name, case.expected_fail, &fixtures, skip_time, move |track, rate, jumps| {
                Box::new(Pretend::new(track, rate, jumps, fault))
            })
        })
        .collect();

    print_table(&results, skip_time);

    if results.iter().all(|r| check_result(r, skip_time)) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_result(expected_fail: Option<Metric>) -> BenchResult {
        BenchResult {
            name: "test",
            click_db: -120.0,
            click_ok: true,
            beat_ms: Some(0.0),
            beat_ok: true,
            pitch_cents: Some(0.0),
            pitch_ok: true,
            time_share: Some(0.01),
            time_ok: true,
            expected_fail,
        }
    }

    #[test]
    fn check_result_enforces_right_and_faulty_decks() {
        assert!(check_result(&sample_result(None), false));

        let mut broken_right = sample_result(None);
        broken_right.click_ok = false;
        assert!(!check_result(&broken_right, false));

        // Wrong deck not caught must fail.
        assert!(!check_result(&sample_result(Some(Metric::Click)), false));
        assert!(!check_result(&sample_result(Some(Metric::Beat)), false));
        assert!(!check_result(&sample_result(Some(Metric::Pitch)), false));
        assert!(!check_result(&sample_result(Some(Metric::Time)), false));

        // Wrong deck caught by its metric passes.
        let mut caught = sample_result(Some(Metric::Click));
        caught.click_ok = false;
        assert!(check_result(&caught, false));

        // Time failure is skipped under --skip-time.
        assert!(check_result(&sample_result(Some(Metric::Time)), true));
    }
}
