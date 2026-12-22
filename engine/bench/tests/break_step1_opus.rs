//! Attacks on the time that a block of the real deck takes, and on the report that judges it: wrong decks that it calls
//! fine.
//!
//! The times are the fastest of several runs, so other work on the machine counts little.

use deck_bench::measure;
use deck_bench::report::{Baseline, RealMeasurement, measure_real_deck};
use deck_bench::run::{Blocks, Script, run, slowest};
use deck_bench::tracks;
use deck_core::{Beats, Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, State, Status, Track, frames_in};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// Only when the rates of the file and the card differ: every start is 20 ms late, every stop is cut without a fall, and
    /// the position is 100 ms too far.
    OtherRates,
    /// Two faults that don't touch each other. The first block that sounds in the whole program needs 30 ms, like a table
    /// calculated at its first use. And after 10 seconds there is only silence, with a full-volume tick every second.
    FirstUseAndLater,
}

/// The real deck, made wrong on purpose.
struct Wrong {
    deck: Engine,
    card: u32,
    fault: Fault,
    other: bool,
}

static USED: AtomicBool = AtomicBool::new(false);

impl Wrong {
    fn boxed(card: u32, fault: Fault) -> Box<dyn Deck> {
        Box::new(Wrong { deck: Engine::new(card), card, fault, other: false })
    }
}

impl Deck for Wrong {
    fn press(&mut self, mut press: Stamped) -> Result<(), Stamped> {
        if let Press::Load(loaded) = &press.press {
            self.other = loaded.track.rate() != self.card;
        }
        let late = self.fault == Fault::OtherRates && self.other && self.deck.status().state != State::Playing;
        let given = press.at;
        if late && matches!(press.press, Press::Play | Press::CueDown) {
            press.at += frames_in(20.0, self.card);
        }
        self.deck.press(press).map_err(|back| Stamped { at: given, ..back })
    }

    fn render(&mut self, out: &mut [Frame]) {
        match self.fault {
            Fault::OtherRates if self.other => {
                for frame in out.chunks_mut(1) {
                    self.deck.render(frame);
                    if self.deck.status().state == State::Paused {
                        frame[0] = SILENCE;
                    }
                }
            }
            Fault::OtherRates => self.deck.render(out),
            Fault::FirstUseAndLater => {
                let from = self.deck.status().frame;
                self.deck.render(out);
                let second = u64::from(self.card);
                for (frame, at) in out.iter_mut().zip(from..) {
                    if at >= 10 * second {
                        *frame = if at % second == 0 { [1.0; 2] } else { SILENCE };
                    }
                }
                if self.deck.status().state == State::Playing && !USED.swap(true, Ordering::Relaxed) {
                    let start = Instant::now();
                    while start.elapsed() < Duration::from_millis(30) {
                        std::hint::spin_loop();
                    }
                }
            }
        }
    }

    fn status(&self) -> Status {
        let mut status = self.deck.status();
        if self.fault == Fault::OtherRates && self.other && status.state == State::Playing {
            status.position += frames_in(100.0, self.card) as f64;
        }
        status
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.deck.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        self.card = rate;
        self.deck.set_rate(rate);
    }
}

fn load(rate: u32, sound: &[Frame]) -> Press {
    Press::Load(Loaded { track: Track::from_frames(rate, sound), beats: Arc::new(Beats::default()) })
}

/// The whole report on the second wrong deck, with the script of 10 minutes. It is made once for both tests.
fn whole_report() -> &'static [RealMeasurement] {
    static ROWS: OnceLock<Vec<RealMeasurement>> = OnceLock::new();
    ROWS.get_or_init(|| measure_real_deck(false, &|card| Wrong::boxed(card, Fault::FirstUseAndLater)))
}

/// "The bench measures all of these on every change": clicks, the beat, the position, and press to sound. The report
/// measures these four only with files at the rate of the card. With another rate it only listens to steady notes, after
/// one single start. 48 and 96 kHz files on a 44.1 kHz card are edge cases of the spec.
#[test]
fn a_deck_that_is_wrong_when_the_rates_differ_is_seen() {
    // First the proof that this deck is wrong: a 48 kHz file on a 44.1 kHz card.
    let kick = tracks::kicks(48_000, 48_000, &[24_000.0]);
    let script = Script::new(40_000).press(0, load(48_000, &kick)).press(0, Press::Play);
    let sound = run(&mut *Wrong::boxed(44_100, Fault::OtherRates), &script, &Blocks::Same(256)).sound;
    let late = (measure::kicks(&sound, 44_100, 1.0)[0].at - (22_050.0 + 88.0)) / 44.1;
    assert!(late > 19.0, "the kick is {late} ms late");

    let low = tracks::low_notes(48_000, 48_000);
    let script = Script::new(40_000).press(0, load(48_000, &low)).press(0, Press::Play).press(30_000, Press::Play);
    let sound = run(&mut *Wrong::boxed(44_100, Fault::OtherRates), &script, &Blocks::Same(256)).sound;
    let click = measure::click(&sound[20_000..], 44_100).db;
    assert!(click > -60.0, "the click is at {click} dB");

    let rows = measure_real_deck(true, &|card| Wrong::boxed(card, Fault::OtherRates));
    let seen = rows.iter().any(|row| !row.ok);
    assert!(seen, "the report calls it fine: kicks {late:.1} ms late, clicks at {click:.1} dB, position 100 ms off");
}

/// The longest sound that the report listens to lasts a few seconds. Its script of 10 minutes only looks at the clock and
/// throws the sound away, so a deck that is wrong later than that is called fine.
#[test]
fn a_deck_that_stops_working_after_ten_seconds_is_seen() {
    // The slowest block may be over its limit for reasons of its own. That says nothing about the sound.
    let seen = whole_report().iter().any(|row| !row.ok && row.key != "slow_pct");
    assert!(seen, "the report calls it fine: silence and full-volume ticks from the 10th second on");
}

/// "No table calculated at its first use: that block would be late once in each program." The report times its blocks after
/// everything else has already played, and keeps the fastest of its runs, so it can't see such a block.
/// `run::Slowest::first` is there for this, and only the pretend decks use it.
#[test]
fn a_block_that_is_late_once_in_the_program_is_seen() {
    let slowest = whole_report().iter().find(|row| row.key == "slow_pct").and_then(|row| row.value).unwrap();
    assert!(USED.load(Ordering::Relaxed), "the late block was made");
    assert!(
        slowest > 100.0,
        "a block took 30 ms, 5 times its deadline, and the slowest one is said to take {slowest:.1}%"
    );
}

/// Pairs of file and card, from the usual ones to a 192 kHz card.
const PAIRS: [(u32, u32); 6] =
    [(96_000, 44_100), (192_000, 48_000), (44_100, 96_000), (192_000, 96_000), (44_100, 192_000), (96_000, 192_000)];

/// Plays a file for 40 blocks of 256, and then presses Play at the given frames of the next one. No block may take 10% of
/// its deadline.
fn check_time(presses: &[u64], fastest_card: u32, sound: impl Fn(u32) -> Vec<Frame>) {
    // GitHub's machines are shared, so their times mean nothing.
    if std::env::var_os("CI").is_some() {
        return;
    }
    let mut bad = Vec::new();
    for (file, card) in PAIRS.into_iter().filter(|&(_, card)| card <= fastest_card) {
        let mut script = Script::new(50 * 256).press(0, load(file, &sound(file))).press(0, Press::Play);
        for after in presses {
            script = script.press(40 * 256 + after, Press::Play);
        }
        let worst = slowest(&|| Box::new(Engine::new(card)), &script, 256, card, 9);
        if worst.share >= 0.10 {
            bad.push(format!("{file} on {card}: {:.1}% of the deadline in block {}", worst.share * 100.0, worst.block));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

fn loud(rate: u32) -> Vec<Frame> {
    tracks::note(rate, rate as usize, 440.0, 0.9)
}

/// Numbers below 1.2e-38, which this kind of processor calculates in a slow way.
fn tiny(rate: u32) -> Vec<Frame> {
    (0..rate).map(|i| [1e-39 * (i % 7 + 1) as f32; 2]).collect()
}

/// Rule 6: "a block in which 8 of them start still keeps the time target, on a card of 44.1 or 48 kHz". The target is 10% of the deadline for a block
/// of 256. Every stop calculates its whole fall of 10 ms inside the block where it is pressed.
#[test]
fn eight_falls_in_one_block_keep_the_time_target() {
    let presses: Vec<u64> = (0..16).map(|i| i * 16).collect();
    check_time(&presses, 48_000, loud);
}

/// The time target is 10% of the deadline for a block of 256. On a 192 kHz card one single Pause is over it.
#[test]
fn one_pause_keeps_the_time_target_at_every_rate() {
    check_time(&[5], 192_000, loud);
}

/// The time target again, on a track that is nearly silent. The end of a long fade-out in a file of 32-bit floats is made
/// of such numbers, and `TrackWriter::push` keeps every finite number bit for bit.
#[test]
fn a_nearly_silent_track_keeps_the_time_target_while_it_plays() {
    check_time(&[], 192_000, tiny);
}

/// The same, with one Pause.
#[test]
fn one_pause_on_a_nearly_silent_track_keeps_the_time_target() {
    check_time(&[5], 192_000, tiny);
}

/// "The results of the last accepted version are kept in `engine/bench/baseline.json`. A change that makes a number worse
/// says so." The file is empty, so no number can be worse than anything.
#[test]
fn the_accepted_results_are_kept() {
    let kept = Baseline::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("baseline.json")).unwrap();
    for key in ["exact_wrong", "click_db", "beat_ms", "noise_db", "slow_pct", "memory_mb"] {
        assert!(kept.values.contains_key(key), "no accepted value for {key}");
    }
}

/// A decoder that gives a piece now and then, a file at another rate than the card, and
/// many presses at once. The random scripts in `play_random.rs` never mix these. Nothing may click, the position stays
/// in the track, and a hole is counted as missing.
#[test]
fn holes_with_other_rates_and_many_presses_make_no_click() {
    let mut dice = 7_u64;
    let mut below = move |end: u64| {
        dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (dice >> 33) % end
    };
    let mut holes = 0;
    for script in 0..40 {
        let file = [44_100, 48_000, 96_000, 192_000][below(4) as usize];
        let card = [44_100, 48_000, 96_000][below(3) as usize];
        let len = file as usize + below(u64::from(file)) as usize;
        let mut sound = tracks::low_notes(file, len);
        // Both ends are made soft, because a loud end clicks by itself (rule 8).
        let soft = file as usize / 5;
        for i in 0..soft {
            let volume = (0.5 - 0.5 * (std::f64::consts::PI * i as f64 / soft as f64).cos()).powi(2) as f32;
            for at in [i, len - 1 - i] {
                sound[at] = sound[at].map(|v| v * volume);
            }
        }
        let (writer, track) = Track::new(file, None);
        let (mut writer, mut given) = (Some(writer), 0);
        let mut deck = Engine::new(card);
        let first = Press::Load(Loaded { track, beats: Arc::new(Beats::default()) });
        assert!(deck.press(Stamped { press: first, at: 0, heard: 0 }).is_ok());
        assert!(deck.press(Stamped { press: Press::Play, at: 0, heard: 0 }).is_ok());

        let mut out = Vec::new();
        let slow = 1 + below(5);
        while out.len() < 3 * card as usize {
            if below(100 * slow) < 12
                && let Some(open) = &mut writer
            {
                let end = (given + 16_384).min(len);
                open.push(&sound[given..end]).unwrap();
                given = end;
                if given == len {
                    writer = None;
                }
            }
            let now = deck.status().frame;
            if below(40) == 0 {
                let mut at = now;
                for _ in 0..1 + below(6) {
                    at += below(400);
                    let press = [Press::Play, Press::Play, Press::CueDown, Press::CueUp][below(4) as usize].clone();
                    let heard = at.saturating_sub(below(2_000));
                    assert!(deck.press(Stamped { press, at, heard }).is_ok());
                }
            }
            let mut block = vec![[f32::NAN; 2]; 1 + below(700) as usize];
            deck.render(&mut block);
            out.extend(block);
            let place = deck.status().position;
            assert!(place >= 0.0 && (writer.is_some() || place <= len as f64), "script {script}: at {place}");
        }
        holes += deck.status().missing;
        let click = measure::click(&out, card);
        assert!(click.db < -80.0, "script {script}, {file} on {card}: {:.1} dB at {}", click.db, click.frame);
    }
    assert!(holes > 10_000, "only {holes} frames were missing, so this tests nothing");
}
