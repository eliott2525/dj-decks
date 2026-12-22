use deck_bench::guard;
use deck_bench::measure::{click, kicks};
use deck_bench::pretend::{Fault, Pretend};
use deck_bench::report::{Measurement, Row, measure_deck};
use deck_bench::run::{Blocks, Script, run, slowest};
use deck_bench::tracks;
use deck_core::{Beats, Deck, Frame, Loaded, Press, ROOM, SILENCE, Stamped, Status, Track};
use std::sync::Arc;
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;

#[derive(Clone, Copy)]
enum Bug {
    LastFrame,
    Nan,
    Balance,
}

struct Wrong {
    deck: Pretend,
    bug: Bug,
    quiet: usize,
    after_silence: bool,
}

impl Deck for Wrong {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        self.deck.press(press)
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.deck.render(out);
        if matches!(self.bug, Bug::Balance) {
            for frame in out {
                if *frame == SILENCE {
                    self.quiet += 1;
                } else {
                    if self.quiet > 1000 {
                        self.after_silence = true;
                    }
                    self.quiet = 0;
                    if self.after_silence {
                        frame[0] *= 0.8;
                        frame[1] *= 1.16;
                    }
                }
            }
        }
    }

    fn status(&self) -> Status {
        let mut s = self.deck.status();
        match self.bug {
            Bug::LastFrame if s.frame > 0 => {
                s.frame -= 1;
                s.position -= 1.0;
            }
            Bug::Nan if s.frame == 512 => s.position = f64::NAN,
            _ => {}
        }
        s
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.deck.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        self.deck.set_rate(rate);
    }
}

fn check_report(bug: Bug) {
    let report = measure_deck(true, |track, rate, jumps| {
        Box::new(Wrong { deck: Pretend::new(track, rate, jumps, Fault::None), bug, quiet: 0, after_silence: false })
    });
    assert!(report.iter().any(|m| !m.info && !m.ok), "all passed: {:?}", values(&report));
}

fn values(report: &[Measurement]) -> Vec<(&str, Option<f64>)> {
    report.iter().map(|m| (m.name, m.value)).collect()
}

/// Status must give the next frame and the matching position. Reporting
/// the last one for both breaks the spec's strict one-frame limit.
#[test]
fn the_clock_cannot_confirm_its_own_wrong_position() {
    check_report(Bug::LastFrame);
}

/// A NaN position at a single block boundary violates the Status range.
/// Good positions on either side cannot make that error zero.
#[test]
fn a_bad_position_between_good_ones_is_seen() {
    check_report(Bug::Nan);
}

/// The spec allows 0.1 dB of kick level error on each side. The first
/// sound after silence here is down 1.94 dB on left and up 1.29 dB on right.
#[test]
fn kick_levels_cannot_cancel_across_channels() {
    check_report(Bug::Balance);
}

/// Row::matches_expectation requires every expected failure to be observed.
#[test]
fn a_missing_measurement_does_not_count_as_a_caught_fault() {
    let row = Row {
        name: "wrong pitch",
        measurements: vec![Measurement {
            name: "Exact",
            value: Some(0.0),
            unit: "",
            limit: "0",
            ok: true,
            info: false,
        }],
        expected_failures: &["Pitch"],
    };
    assert!(!row.matches_expectation());
}

#[derive(Default)]
struct Probe {
    frame: u64,
    back: Option<Loaded>,
    saved: Option<Arc<Track>>,
    rate: u32,
}

impl Deck for Probe {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        if let Press::Load(loaded) = press.press {
            self.saved = Some(loaded.track.another());
            self.back = Some(loaded);
        }
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        if self.frame > 0 {
            self.saved = None;
        }
        if self.rate == 96_000 {
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(3) {
                std::hint::spin_loop();
            }
        }
        self.frame += out.len() as u64;
        out.fill(SILENCE);
    }

    fn status(&self) -> Status {
        Status { frame: self.frame, ..Status::default() }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.back.take()
    }

    fn set_rate(&mut self, rate: u32) {
        self.rate = rate;
    }
}

fn load(at: u64) -> Stamped {
    let loaded = Loaded { track: Track::from_frames(RATE, &[SILENCE]), beats: Arc::new(Beats::default()) };
    Stamped { press: Press::Load(loaded), at, heard: at }
}

/// The extra Track handle can really free the sound on the audio thread
/// after the caller has collected the returned Loaded.
#[test]
#[should_panic(expected = "memory used inside guard::forbid")]
fn the_saved_handle_frees_sound_in_a_real_callback() {
    let mut deck = Probe::default();
    deck.press(load(0)).unwrap();
    deck.render(&mut [SILENCE; 1]);
    drop(deck.take_back());
    guard::forbid(|| deck.render(&mut [SILENCE; 1]));
}

/// Deck::take_back forbids any way to reach the returned sound. Another
/// handle escapes a count of the outer Arcs, so making one is what stops.
#[test]
#[should_panic(expected = "memory used inside guard::forbid")]
fn the_bench_must_catch_the_same_saved_handle() {
    let script = Script::new(2).press(0, load(0).press);
    run(&mut Probe::default(), &script, &Blocks::Same(1));
}

/// Slowest::share compares each block against its own deadline. A 256-frame
/// block after the change lasts 2.67 ms, so 3 ms of work is late.
#[test]
fn the_deadline_changes_with_the_card_rate() {
    let script = Script::new(256).rate(0, 96_000);
    let slow = slowest(&|| Box::new(Probe::default()), &script, 256, RATE, 3);
    let expected = slow.nanos as f64 * 96_000.0 / (256.0 * 1e9);
    assert_eq!(slow.block, 0);
    assert!((slow.share - expected).abs() < 1e-9 && slow.first >= 1.0, "{slow:?}, wanted {expected}");
}

/// Deck::press promises at least ROOM pending presses. Two loads due
/// during the same block cannot rely on a take_back between presses.
#[test]
fn the_reference_deck_has_room_for_loads() {
    let mut deck = Pretend::new(Track::from_frames(RATE, &[SILENCE]), RATE, &[], Fault::None);
    for i in 0..ROOM {
        assert!(deck.press(load(i as u64)).is_ok(), "refused load {} of {ROOM}", i + 1);
    }
    deck.render(&mut [SILENCE; ROOM]);
    assert_eq!(std::iter::from_fn(|| deck.take_back()).count(), ROOM);
}

/// click allows at most 10 dB of loss on the first 3 frames. Cropping leaves
/// the damaged sample at frame zero and the clean samples after it.
#[test]
fn the_first_frame_cannot_hide_a_click() {
    let mut music = tracks::low_notes(RATE, 22_000);
    music[4800][0] += 0.00025;
    let whole = click(&music, RATE);
    let cut = click(&music[4800..], RATE);
    assert!(whole.db > -78.0 && cut.db >= whole.db - 10.0, "whole {whole:?}, cut {cut:?}");
}

/// click says cutting out a piece of a recording does not make a click,
/// at least 10 ms away from a start. This cut comes 10 ms after one.
#[test]
fn ending_just_after_a_smooth_start_does_not_make_a_click() {
    let mut sound = tracks::low_notes(RATE, 16_000);
    sound[..6000].fill(SILENCE);
    for (i, frame) in sound[6000..6096].iter_mut().enumerate() {
        // The integral of a sin^6 window joins both steady volumes smoothly.
        let tau = std::f64::consts::TAU;
        let a = tau * i as f64 / 96.0;
        let gain = (a - 1.5 * a.sin() + 0.3 * (2.0 * a).sin() - (3.0 * a).sin() / 30.0) / tau;
        *frame = frame.map(|v| v * gain as f32);
    }
    let whole = click(&sound, RATE);
    let cut = click(&sound[..6096 + 480], RATE);
    assert!(whole.db < -90.0 && cut.db < -80.0, "whole {whole:?}, cut {cut:?}");
}

/// click promises to work for notes up to 1 kHz. At five times speed
/// the highest low note on the wheel is still only 193 * 5 = 965 Hz.
#[test]
fn faster_low_notes_below_the_band_are_still_clean() {
    let music = tracks::low_notes(RATE / 5, 4800);
    let peak = click(&music, RATE);
    assert!(peak.db < -80.0, "{peak:?}");
}

/// Kick::db promises zero for a whole kick. Each 20 ms lap is the same
/// recording cut short, where only the count and the place are promised.
#[test]
fn playing_the_same_short_kick_again_does_not_change_its_place() {
    let lap = tracks::kicks(RATE, 960, &[0.0]);
    let once = kicks(&lap, RATE, 1.0);
    let repeated = kicks(&lap.repeat(5), RATE, 1.0);
    assert_eq!(once.len(), 1);
    assert_eq!(repeated.len(), 5);
    assert!(
        once[0].db.abs() <= 0.1 && repeated.iter().enumerate().all(|(i, k)| (k.at - 960.0 * i as f64).abs() <= 4.8),
        "alone {:?}, repeated {:?}",
        once[0],
        repeated[0]
    );
}

/// measure::kicks must catch doubles. Each side contains two identical
/// half-volume attacks with no clipping, exactly 10 ms apart. This close
/// together kicks may find too many, and never a single good one.
#[test]
fn two_hits_ten_ms_apart_are_not_one_hit() {
    let mut sound = tracks::kicks(RATE, 22_000, &[1000.0]);
    for (a, b) in sound.iter_mut().zip(tracks::kicks(RATE, 22_000, &[1480.0])) {
        *a = [a[0].midpoint(b[0]), a[1].midpoint(b[1])];
    }
    let found = kicks(&sound, RATE, 1.0);
    assert!(found.len() > 1, "{found:?}");
}

/// Kicks agreeing within 0.02 ms must merge. Both channels are from
/// the same unchanged kick starting 25 ms before the recording.
#[test]
fn a_fractional_start_before_the_recording_is_one_kick() {
    let sound = tracks::kicks(44_100, 14_700, &[-1102.5]);
    let found = kicks(&sound, 44_100, 1.0);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!((found[0].at + 1102.5).abs() <= 0.441, "{found:?}");
}

/// The spec's speed tolerance on a pure note is 0.001%. A deck can use
/// a different reading path for straight playback and run 0.0289% fast.
#[test]
fn the_pitch_limit_does_not_replace_the_speed_limit() {
    let report = measure_deck(true, |track, rate, jumps| {
        let fault = if jumps.is_empty() { Fault::Pitch(0.5) } else { Fault::None };
        Box::new(Pretend::new(track, rate, jumps, fault))
    });
    assert!(report.iter().any(|m| !m.info && !m.ok), "all passed: {:?}", values(&report));
}

struct Skew {
    left: Pretend,
    right: Pretend,
}

impl Deck for Skew {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        self.left.press(press)
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.left.render(out);
        let mut buf = [SILENCE; 256];
        for chunk in out.chunks_mut(buf.len()) {
            self.right.render(&mut buf[..chunk.len()]);
            for (f, r) in chunk.iter_mut().zip(&buf) {
                f[1] = r[1];
            }
        }
    }

    fn status(&self) -> Status {
        self.left.status()
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.left.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        self.left.set_rate(rate);
        self.right.set_rate(rate);
    }
}

/// The spec times each side to 0.1 ms. The two sides agree to within
/// the 0.02 ms merge tolerance, but right is still late after the jump.
#[test]
fn the_beat_column_uses_the_worse_side_of_a_merged_kick() {
    let report = measure_deck(true, |track, rate, jumps| {
        Box::new(Skew {
            left: Pretend::new(track.clone(), rate, jumps, Fault::Late(0.088)),
            right: Pretend::new(track, rate, jumps, Fault::Late(0.106)),
        })
    });
    let beat = report.iter().find(|m| m.name == "Beat").unwrap();
    assert!(!beat.ok, "{beat:?}");
}

/// A positive speed can approach zero as the wheel stops. Even the
/// 4 ms minimum attack cannot fit, so no kick can be measured.
#[test]
fn a_nearly_still_wheel_needs_no_kick_template() {
    let found = kicks(&[SILENCE; 256], RATE, f64::MIN_POSITIVE);
    assert!(found.is_empty());
}
