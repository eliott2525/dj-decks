//! Checks for real playback costs and faults the report may miss.

use deck_bench::report::{RealMeasurement, measure_real_deck};
use deck_bench::run::{Script, slowest};
use deck_bench::tracks;
use deck_core::{Beats, CHUNK, Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, State, Status, Track};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

static ALONE: Mutex<()> = Mutex::new(());

fn load(track: Arc<Track>) -> Press {
    Press::Load(Loaded { track, beats: Arc::new(Beats::default()) })
}

fn check_time(pairs: &[(u32, u32)], block: usize) {
    if std::env::var_os("CI").is_some() {
        return;
    }
    let _alone = ALONE.lock().unwrap_or_else(|broken| broken.into_inner());
    let mut bad = Vec::new();
    for &(file, card) in pairs {
        let track = Track::from_frames(file, &tracks::note(file, file as usize, 440.0, 0.9));
        let script = Script::new(50 * block as u64)
            .press(0, load(track))
            .press(0, Press::Play)
            .press(40 * block as u64 + 5, Press::Play);
        let worst = slowest(&|| Box::new(Engine::new(card)), &script, block, card, 9);

        let limit = if block == 256 { 0.10 } else { 1.0 };
        if worst.share >= limit {
            bad.push(format!(
                "{file} on {card}, block {} of {block} frames: {:.1} us, {:.1}% of the deadline",
                worst.block,
                worst.nanos as f64 / 1000.0,
                worst.share * 100.0
            ));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Rule 6 allows one stop on faster cards even without a table for the exact rates.
#[test]
fn one_pause_without_a_table_keeps_the_time_target() {
    check_time(
        &[
            (176_400, 192_000),
            (32_000, 96_000),
            (8_000, 96_000),
            (11_025, 192_000),
            (22_050, 192_000),
            (32_000, 192_000),
        ],
        256,
    );
}

/// A card can ask for 128 frames, the preferred size in the app. A single Pause must
/// finish before those frames have to play, even if the file has a much lower rate.
#[test]
fn one_pause_fits_the_card_deadline() {
    check_time(&[(11_025, 192_000), (22_050, 192_000), (32_000, 192_000)], 128);
}

/// Rules 6 and 24. After the decoder catches up the next pause must still fit
/// in 10% of the block, even if the new rise began between two file frames.
#[test]
fn one_pause_after_a_gap_keeps_the_time_target() {
    if std::env::var_os("CI").is_some() {
        return;
    }
    let _alone = ALONE.lock().unwrap_or_else(|broken| broken.into_inner());
    let file = 44_100;
    let card = 192_000;
    let sound = tracks::note(file, file as usize, 440.0, 0.9);
    let at = 283 * 256;
    let make = || -> Box<dyn Deck> {
        let (mut writer, track) = Track::new(file, None);
        writer.push(&sound[..CHUNK]).unwrap();
        let mut deck = Engine::new(card);
        for press in [load(track), Press::Play] {
            deck.press(Stamped { at: 0, heard: 0, press }).unwrap();
        }
        for _ in 0..at / 256 {
            deck.render(&mut [SILENCE; 256]);
        }
        assert!(deck.status().missing > 0);
        writer.push(&sound[CHUNK..]).unwrap();
        writer.finish();
        Box::new(deck)
    };
    let script = Script::new(12 * 256).press(at + 8 * 256, Press::Play);
    let usual = slowest(&make, &script, 256, card, 9);
    let small = slowest(&make, &script, 64, card, 9);
    assert!(usual.share < 0.10 && small.share < 1.0, "256 frames {usual:?}, 64 frames {small:?}");
}

#[derive(Default)]
struct Changed {
    delayed: AtomicUsize,
    inverted: AtomicUsize,
    muted: AtomicUsize,
    ticks: AtomicUsize,
}

struct Wrong {
    deck: Engine,
    card: u32,
    file: u32,
    right: [f32; 1200],
    head: usize,
    changed: Arc<Changed>,
    reuse: bool,
}

impl Wrong {
    fn new(card: u32, changed: &Arc<Changed>) -> Self {
        Self {
            deck: Engine::new(card),
            card,
            file: 0,
            right: [0.0; 1200],
            head: 0,
            changed: changed.clone(),
            reuse: false,
        }
    }
}

impl Deck for Wrong {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        if let Press::Load(loaded) = &press.press {
            self.file = loaded.track.rate();
        }
        self.deck.press(press)
    }

    fn render(&mut self, out: &mut [Frame]) {
        if self.reuse {
            // A 64-frame mixer leaves the first right sample in the output.
            // Treat a non-finite value as silence, as we do when reading a file.
            let old = out.first().map_or(0.0, |f| f[1]);
            self.deck.render(out);
            if out.len() == 64 && old.is_finite() {
                out[0][1] += old;
            }
            return;
        }
        self.deck.render(out);
        let status = self.deck.status();
        let mut count = 0;
        if self.card == 48_000 && self.file == 96_000 {
            // A buffer held back on the right. 25 ms is 11 turns of 440 Hz and 125 turns of 5 kHz.
            for frame in out {
                let old = frame[1];
                std::mem::swap(&mut frame[1], &mut self.right[self.head]);
                self.head = (self.head + 1) % self.right.len();
                count += usize::from(frame[1] != old);
            }
            self.changed.delayed.fetch_add(count, Ordering::Relaxed);
        } else if self.file < 44_100 {
            // Both sides still have the same level but a mono speaker loses the centre.
            for frame in out {
                frame[1] = -frame[1];
                count += usize::from(frame[1] != 0.0);
            }
            self.changed.inverted.fetch_add(count, Ordering::Relaxed);
        } else if status.track >= 3 && status.state == State::Previewing {
            for frame in out {
                count += usize::from(frame[1] != 0.0);
                frame[1] = 0.0;
            }
            self.changed.muted.fetch_add(count, Ordering::Relaxed);
        } else if status.track >= 3 && self.file > self.card && status.state == State::Playing {
            for frame in out.iter_mut().step_by(32) {
                if frame[1] != 0.0 {
                    frame[1] += 0.008;
                    count += 1;
                }
            }
            self.changed.ticks.fetch_add(count, Ordering::Relaxed);
        }
    }

    fn status(&self) -> Status {
        self.deck.status()
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.deck.take_back()
    }
    fn set_rate(&mut self, rate: u32) {
        self.card = rate;
        self.deck.set_rate(rate);
    }
}

// Keep the full report from one run. Only judge sound here, regardless of the machine's speed.
fn report() -> &'static (Arc<Changed>, Vec<RealMeasurement>) {
    static RUN: OnceLock<(Arc<Changed>, Vec<RealMeasurement>)> = OnceLock::new();
    RUN.get_or_init(|| {
        let _alone = ALONE.lock().unwrap_or_else(|broken| broken.into_inner());
        let changed = Arc::new(Changed::default());
        let rows = measure_real_deck(false, &|card| Box::new(Wrong::new(card, &changed)));
        for row in &rows {
            eprintln!("{} {} ok={}", row.name, row.display, row.ok);
        }
        (changed, rows)
    })
}

/// The beat target allows 0.1 ms per side. The right side of every 96 kHz file on a 48 kHz card is
/// 25 ms behind. Low rate files also have the wrong polarity on the right.
#[test]
fn the_report_checks_both_sides_of_the_converter() {
    let (changed, rows) = report();
    let delayed = changed.delayed.load(Ordering::Relaxed);
    let inverted = changed.inverted.load(Ordering::Relaxed);
    assert!(delayed > 0 && inverted > 0);
    assert!(
        rows.iter().any(|r| !r.time_dependent && !r.ok && r.key != "ten_min_wrong"),
        "{delayed} delayed and {inverted} inverted right samples all passed"
    );
}

/// The ten minute check runs the deck through repeated loads and previews. A muted right side during
/// Cue and a tick every 32 frames during music must count as wrong sound.
#[test]
fn the_report_hears_faults_after_reloading() {
    let (changed, rows) = report();
    let muted = changed.muted.load(Ordering::Relaxed);
    let ticks = changed.ticks.load(Ordering::Relaxed);
    assert!(muted > 0 && ticks > 0);
    let long = rows.iter().find(|r| r.key == "ten_min_wrong").unwrap();
    assert!(!long.ok, "{} wrong despite {muted} muted samples and {ticks} ticks across runs", long.display);
}

/// Deck::render must work with any old contents. The same 64-frame block that
/// is silent in the report has a full volume click if the buffer is reused.
#[test]
fn the_report_tries_a_used_output_buffer() {
    let _alone = ALONE.lock().unwrap_or_else(|broken| broken.into_inner());
    let make = |card| -> Box<dyn Deck> {
        let mut deck = Wrong::new(card, &Arc::new(Changed::default()));
        deck.reuse = true;
        Box::new(deck)
    };
    let mut deck = make(48_000);
    let mut out = [[0.0, 1.0]; 64];
    deck.render(&mut out);
    assert_eq!(out[0][1], 1.0);
    let rows = measure_real_deck(true, &make);
    assert!(rows.iter().any(|r| !r.ok), "all {} rows passed with a full volume click", rows.len());
}

/// The memory target includes tables built for an odd card rate and for a card change.
#[test]
fn converter_tables_fit_when_the_card_changes() {
    let _alone = ALONE.lock().unwrap_or_else(|broken| broken.into_inner());
    let (_, bytes) = deck_bench::guard::peak(|| {
        let mut deck = Engine::new(47_999);
        for card in [44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 47_999] {
            deck.set_rate(card);
        }
        deck
    });
    eprintln!("peak {bytes} bytes");
    assert!(bytes < 20_000_000);
}
