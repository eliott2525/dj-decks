//! The last checks of the step 1 report and the cost of a track change.
use deck_bench::measure;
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

/// Rules 5, 6 and 21. Loading the next song stops the first one. Finishing the
/// whole old fall in the block of the load must leave enough time for the card.
#[test]
fn replacing_a_playing_track_finishes_on_time() {
    if std::env::var_os("CI").is_some() {
        return;
    }
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut bad = Vec::new();
    for (file, card) in [
        (22_050, 192_000),
        (11_025, 192_000),
        (384_000, 192_000),
        (384_000, 48_000),
        (384_000, 44_100),
        (192_000, 22_050),
    ] {
        let sound = Track::from_frames(file, &tracks::note(file, file as usize * 2, 440.0, 0.9));
        let next = Track::from_frames(card, &[[0.25; 2]; 512]);
        for block in [256, 64] {
            // A load near the end of the block leaves the most work for one callback.
            let at = (u64::from(card) / 8).div_ceil(block) * block - 1;
            let script = Script::new(at + 1 + block)
                .press(0, load(sound.clone()))
                .press(0, Press::Play)
                .press(at, load(next.clone()));
            let worst = slowest(&|| Box::new(Engine::new(card)), &script, block as usize, card, 9);
            eprintln!("{file} -> {card} {block}: {} us {:.1}%", worst.nanos / 1000, worst.share * 100.0);
            let limit = if block == 256 { 0.10 } else { 1.0 };
            if worst.share >= limit {
                bad.push(format!("{file} -> {card} {block}: {} us {:.1}%", worst.nanos / 1000, worst.share * 100.0));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Rule 24 and the click target apply when a low note runs out of decoded data.
/// A 10 ms fall should hide the change from real samples to zero padding.
#[test]
fn the_decoding_gap_does_not_click() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut bad = Vec::new();
    for file in [8_000, 11_025, 16_000, 44_100] {
        let card = 48_000;
        let sound = tracks::note(file, CHUNK * 2, 125.0, 0.99);
        for refill in [0, 128, 256, 512] {
            let (mut writer, track) = Track::new(file, None);
            writer.push(&sound[..CHUNK]).unwrap();
            let mut deck = Engine::new(card);
            for press in [load(track), Press::Play] {
                deck.press(Stamped { at: 0, heard: 0, press }).unwrap();
            }
            let end = 96 + (CHUNK * card as usize).div_ceil(file as usize);
            let mut out = vec![SILENCE; end + 4_800];
            let (before, after) = out.split_at_mut(end + 128 - refill);
            for block in before.chunks_mut(64) {
                deck.render(block);
            }
            writer.push(&sound[CHUNK..]).unwrap();
            writer.finish();
            for block in after.chunks_mut(64) {
                deck.render(block);
            }
            let click = measure::click(&out[end - 4_800..], card);

            if click.db >= -80.0 {
                bad.push(format!("{file} Hz, refill {} frames from the gap: {:.1} dB", 128 - refill as i64, click.db));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[derive(Default)]
struct Changes {
    resets: AtomicUsize,
    cut: AtomicUsize,
    repeats: AtomicUsize,
    gaps: AtomicUsize,
}

struct Wrong {
    deck: Engine,
    changes: Arc<Changes>,
    previous: Frame,
}

impl Wrong {
    fn new(rate: u32, changes: &Arc<Changes>) -> Self {
        Self { deck: Engine::new(rate), changes: changes.clone(), previous: SILENCE }
    }
}

impl Deck for Wrong {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        self.deck.press(press)
    }

    fn render(&mut self, out: &mut [Frame]) {
        let before = self.deck.status();
        self.deck.render(out);
        let after = self.deck.status();
        if after.state == State::Paused {
            // Eight loads have used all eight slots. No more falls can sound.
            if after.track > 8 && before.state == State::Paused {
                let lost = out.iter().filter(|&&f| f != SILENCE).count();
                if lost > 0 {
                    self.changes.cut.fetch_add(lost, Ordering::Relaxed);
                    out.fill(SILENCE);
                }
            } else if out.len() == 128 && before.state == State::Paused && out[0] != SILENCE {
                // The 128-frame path reuses the start of the previous block during a fall.
                out[0] = self.previous;
                self.changes.repeats.fetch_add(1, Ordering::Relaxed);
            }
        }
        if let Some(first) = out.first() {
            self.previous = *first;
        }
    }

    fn status(&self) -> Status {
        let mut status = self.deck.status();
        // A stopped playhead while the decoder is late.
        if status.missing > 0 {
            self.changes.gaps.fetch_add(1, Ordering::Relaxed);
            status.position = (status.position - status.missing as f64).max(0.0);
        }
        status
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.deck.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        self.deck.set_rate(rate);
        // Reopening the stream also rewinds to the cue.
        let s = self.deck.status();
        if s.state == State::Playing {
            for press in [Press::CueDown, Press::Play] {
                self.deck.press(Stamped { at: s.frame, heard: s.frame, press }).unwrap();
            }
            self.changes.resets.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn report() -> &'static (Vec<RealMeasurement>, Arc<Changes>) {
    static RUN: OnceLock<(Vec<RealMeasurement>, Arc<Changes>)> = OnceLock::new();
    RUN.get_or_init(|| {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let changes = Arc::new(Changes::default());
        let rows = measure_real_deck(false, &|card| Box::new(Wrong::new(card, &changes)));
        for row in &rows {
            eprintln!("{} {} ok={} {}", row.key, row.display, row.ok, row.note);
        }
        eprintln!(
            "{} resets, {} cut, {} repeats",
            changes.resets.load(Ordering::Relaxed),
            changes.cut.load(Ordering::Relaxed),
            changes.repeats.load(Ordering::Relaxed)
        );
        (rows, changes)
    })
}

/// Rule 26 and Position. A card change can keep the pitch right but
/// restart the track. The report must catch that jump.
#[test]
fn the_report_catches_a_rewind_on_card_change() {
    let (rows, changes) = report();
    let resets = changes.resets.load(Ordering::Relaxed);
    assert!(resets > 0);
    assert!(rows.iter().any(|r| r.key == "pos_frames" && !r.ok), "{resets} rewinds passed");
}

/// Rule 5. Even the ninth track needs the whole 10 ms stop.
#[test]
fn the_report_catches_falls_lost_after_eight_loads() {
    let (rows, changes) = report();
    let cut = changes.cut.load(Ordering::Relaxed);
    assert!(cut > 0);
    assert!(rows.iter().any(|r| r.key == "ten_min_wrong" && !r.ok), "{cut} nonzero frames cut across runs");
}

fn give(deck: &mut dyn Deck, press: Press) {
    let at = deck.status().frame;
    deck.press(Stamped { at, heard: at, press }).unwrap();
}

/// Rules 5 and 6. A fall that restarts on every 128-frame callback
/// produces a click at the app's preferred block size.
#[test]
fn the_report_checks_a_fall_in_blocks_of_128() {
    let (rows, changes) = report();
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut deck = Wrong::new(48_000, &Arc::new(Changes::default()));
    give(&mut deck, load(Track::from_frames(48_000, &[[0.8; 2]; 2048])));
    give(&mut deck, Press::Play);
    deck.render(&mut [SILENCE; 512]);
    give(&mut deck, Press::Play);
    let mut out = [SILENCE; 512];
    for block in out.chunks_mut(128) {
        deck.render(block);
    }
    let jump = out[384][0] - out[383][0];
    assert!(jump > 0.7);
    assert!(
        changes.repeats.load(Ordering::Relaxed) > 0
            && rows.iter().any(|r| matches!(r.key, "click_db" | "exact_wrong" | "press_max_ms") && !r.ok),
        "sample jump {jump} passed"
    );
}

/// Rule 24. A playhead frozen during a gap is behind even after the
/// sound comes back. The report must compare that place with the music.
#[test]
fn the_report_checks_position_after_the_decoder_catches_up() {
    let (rows, changes) = report();
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut deck = Wrong::new(48_000, &Arc::new(Changes::default()));
    let (mut writer, track) = Track::new(48_000, None);
    writer.push(&vec![[0.25; 2]; CHUNK]).unwrap();
    give(&mut deck, load(track));
    give(&mut deck, Press::Play);
    let mut block = [SILENCE; 128];
    for _ in 0..160 {
        deck.render(&mut block);
    }
    writer.push(&vec![[0.5; 2]; CHUNK]).unwrap();
    writer.finish();
    deck.render(&mut block);
    assert_eq!(block[127], [0.5; 2]);
    let behind = deck.status().frame as f64 - 96.0 - deck.status().position;
    assert_eq!(behind, 4000.0);
    assert!(
        changes.gaps.load(Ordering::Relaxed) > 0 && rows.iter().any(|r| r.key == "pos_frames" && !r.ok),
        "position {behind} frames behind passed"
    );
}
