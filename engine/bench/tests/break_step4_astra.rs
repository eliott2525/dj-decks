use deck_bench::{measure, tracks};
use deck_core::{CHUNK, Deck, Engine, Frame, Hand, Loaded, Press, SILENCE, Stamped, Status, Track, Wheel};
use std::f64::consts::TAU;
use std::sync::Arc;

const RATE: u32 = 48_000;
const MS: usize = 48;

fn load(track: Arc<Track>) -> Stamped {
    let press = Press::Load(Loaded { track, beats: Default::default() });
    Stamped { press, at: 0, heard: 0 }
}

fn deck(track: Arc<Track>, wheel: Wheel) -> Engine {
    let mut d = Engine::new(RATE);
    d.set_wheel(wheel);
    d.press(load(track)).unwrap();
    d
}

fn report(d: &mut dyn Deck, ms: usize, gone: f64) {
    d.hand(Hand { touch: 1, at: (MS * ms) as u64, gone, on: true }).unwrap();
}

/// Rule 64 says the sound rises over 2 ms as decoded music arrives.
/// Music that was halfway through fading to silence must also come back without a click.
#[test]
fn decoder_catches_up_during_the_fall() {
    let (mut writer, track) = Track::new(RATE, None);
    let piece = tracks::low_notes(RATE, 2 * CHUNK);
    writer.push(&piece[..CHUNK]).unwrap();
    let mut d = deck(track, Wheel::JOG);
    for ms in 0..400 {
        report(&mut d, ms, ms as f64 / 1000.0);
    }
    let mut out = vec![SILENCE; 380 * MS];
    let (first, last) = out.split_at_mut(CHUNK);
    d.render(first);
    writer.push(&piece[CHUNK..]).unwrap();
    d.render(last);
    let c = measure::click(&out[CHUNK - 30 * MS..], RATE);
    assert!(c.db < -80.0, "{c:?} relative to 30 ms before more music arrived");
}

struct FirstOnly(Engine);

impl Deck for FirstOnly {
    fn press(&mut self, p: Stamped) -> Result<(), Stamped> {
        self.0.press(p)
    }
    fn hand(&mut self, h: Hand) -> Result<(), Hand> {
        let gone = if h.touch == 1 { h.gone } else { 0.0 };
        self.0.hand(Hand { gone, ..h }).map_err(|_| h)
    }
    fn set_wheel(&mut self, wheel: Wheel) {
        self.0.set_wheel(wheel)
    }
    fn render(&mut self, out: &mut [Frame]) {
        self.0.render(out)
    }
    fn status(&self) -> Status {
        self.0.status()
    }
    fn take_back(&mut self) -> Option<Loaded> {
        self.0.take_back()
    }
    fn set_rate(&mut self, rate: u32) {
        self.0.set_rate(rate)
    }
}

/// Rules 56 and 58 add the ways of all touches. A deck that ignores movement
/// on every touch after the first must fail a wheel row.
#[test]
fn report_catches_a_wheel_that_only_moves_once() {
    let mut broken = FirstOnly(deck(Track::from_frames(RATE, &vec![[1.0; 2]; 24_000]), Wheel::JOG));
    for touch in 1..=2 {
        for ms in 0..=80 {
            let at = ((touch - 1) * 100 + ms) * 48;
            let gone = ms.min(60) as f64 / 1000.0;
            broken.hand(Hand { touch, at, gone, on: ms < 80 }).unwrap();
        }
    }
    broken.render(&mut [SILENCE; 9600]);
    assert_eq!(broken.status().position, 2880.0, "only the first 60 ms registered");

    // The direct reader isolates wheel results from the key lock tests.
    let rows = deck_bench::report::measure_real_deck(true, &|rate| Box::new(FirstOnly(Engine::new(rate))));
    let wheel: Vec<_> = rows.iter().filter(|r| r.key.starts_with("wheel_")).collect();
    for row in &wheel {
        eprintln!("{} {} {}", row.name, row.display, row.ok);
    }
    assert!(
        wheel.iter().any(|r| matches!(r.key, "wheel_place_wrong" | "wheel_scratch_ms" | "wheel_touches_ms") && !r.ok)
    );
}

/// How much later than the hand the sound is (rule 57).
fn delay_ms(wheel: Wheel) -> f64 {
    wheel.gap + wheel.smooth / 2.0
}

/// Wheel place asks for 60 ms each way at 4 Hz, with less than 1 ms error.
/// Rule 57 includes trackpads reporting every 16 ms.
#[test]
fn slow_trackpad() {
    let track = Track::from_frames(RATE, &tracks::note(RATE, RATE as usize, 1.0, 0.9));
    let mut d = deck(track, Wheel::TRACKPAD);
    let path = |ms: f64| 0.25 + 0.030 * (1.0 - (TAU * 4.0 * ms / 1000.0).cos());
    for ms in (0..640).step_by(16) {
        report(&mut d, ms, path(ms as f64));
    }
    let mut sound = vec![SILENCE; 640 * MS];
    d.render(&mut sound);
    let mut worst = 0.0_f64;
    for (i, &[l, r]) in sound.iter().enumerate().skip(80 * MS) {
        if l.hypot(r) > 0.05 {
            let got = f64::from(l).atan2(-f64::from(r)) / TAU;
            worst = worst.max(1000.0 * (got - path(i as f64 / MS as f64 - delay_ms(Wheel::TRACKPAD))).abs());
        }
    }
    assert!(worst < 1.0, "{worst} ms of music");
}

fn play(d: &mut Engine, ms: usize) {
    let at = (ms * MS) as u64;
    d.press(Stamped { at, heard: at, press: Press::Play }).unwrap();
}

/// Rules 56 and 61. This is a steady push with a single lost report.
/// There is no physical turn or release.
#[test]
fn one_missing_report_on_a_steady_push() {
    let mut d = deck(Track::from_frames(RATE, &tracks::low_notes(RATE, RATE as usize)), Wheel::TRACKPAD);
    for ms in (0..256).step_by(16) {
        if ms != 128 {
            report(&mut d, ms, 2.0 * ms as f64 / 1000.0);
        }
    }
    let mut out = vec![SILENCE; 208 * MS];
    d.render(&mut out);
    let c = measure::click(&out[64 * MS..], RATE);
    // Row "Wheel, clicks" of SPEC.md: one lost report during a quick steady push.
    assert!(c.db < -70.0, "{c:?} relative to 64 ms");
}

/// Rules 59, 61 and 68. Loading a track midway through braking
/// should fade out without a click on the low notes.
#[test]
fn load_six_ms_after_touch() {
    let mut d = deck(Track::from_frames(RATE, &tracks::low_notes(RATE, RATE as usize)), Wheel::JOG);
    play(&mut d, 0);
    report(&mut d, 200, 0.0);
    let at = 206 * 48;
    d.press(Stamped { at, heard: at, ..load(Track::from_frames(RATE, &[SILENCE])) }).unwrap();
    let mut out = vec![SILENCE; 240 * MS];
    d.render(&mut out);
    let c = measure::click(&out[180 * MS..], RATE);
    assert!(c.db < -80.0, "{c:?} relative to 180 ms");
}

/// Rules 5 and 61. The sound should fall without a click when Cue is
/// pressed during the 20 ms glide from a 1x forward drag.
#[test]
fn cue_during_glide() {
    let mut d = deck(Track::from_frames(RATE, &tracks::low_notes(RATE, RATE as usize)), Wheel::JOG);
    for ms in 0..200 {
        report(&mut d, ms, ms as f64 / 1000.0);
    }
    d.hand(Hand { touch: 1, at: 200 * 48, gone: 0.2, on: false }).unwrap();
    let at = 214 * 48;
    d.press(Stamped { at, heard: at, press: Press::CueDown }).unwrap();
    let mut out = vec![SILENCE; 240 * MS];
    d.render(&mut out);
    let c = measure::click(&out[180 * MS..], RATE);
    assert!(c.db < -80.0, "{c:?} relative to 180 ms");
}

/// Wheel clicks. A 12 ms change of direction is allowed, and a
/// reversal in the middle of a stroke has no release exception.
#[test]
fn twelve_ms_turn() {
    // Turn near a peak of the low notes. A quiet part can hide the click.
    let low = tracks::low_notes(RATE, RATE as usize);
    let mut d = deck(Track::from_frames(RATE, &low[12_723..]), Wheel::JOG);
    for ms in 0..208 {
        let t = ms as f64;
        let k = (t - 112.0).clamp(0.0, 12.0);
        // At +2x until 112 ms, then a straight change of speed to -2x by 124 ms.
        let gone = 2.0 * (t - k * k / 12.0 - 2.0 * (t - 124.0).max(0.0)) / 1000.0;
        report(&mut d, ms, gone);
    }
    let mut out = vec![SILENCE; 208 * MS];
    d.render(&mut out);
    let c = measure::click(&out[64 * MS..], RATE);
    // Row "Wheel, clicks" of SPEC.md: a turn in 12 ms at twice the normal speed, in a loud place.
    assert!(c.db < -65.0, "{c:?} relative to 64 ms");
}

/// Rules 57 and 61. The kick should play in both directions
/// at normal speed. The 32 ms reversals happen away from the kick.
#[test]
fn transform_on_a_kick() {
    let source = tracks::kicks(RATE, RATE as usize, &[330.0 * 48.0]);
    let track = Track::from_frames(RATE, &source);
    for (wheel, cadence) in [(Wheel::JOG, 1), (Wheel::TRACKPAD, 8)] {
        let delay = (delay_ms(wheel) * MS as f64) as usize;
        let mut d = deck(track.clone(), wheel);
        for ms in (0..768).step_by(cadence) {
            let t = (ms % 192) as f64;
            let turn = (t - 160.0).max(0.0);
            let way = t - turn * turn / 32.0;
            let ms_in_track = if ms % 384 < 192 { 250.0 + way } else { 410.0 - way };
            report(&mut d, ms, ms_in_track / 1000.0);
        }
        let mut out = vec![SILENCE; 768 * MS];
        d.render(&mut out);
        for pass in 0..4 {
            let at = delay + (80 + pass * 192) * MS;
            for k in 0..20 * MS {
                let i = if pass % 2 == 0 { at + k } else { at - k };
                for ch in 0..2 {
                    let err = (out[i][ch] - source[330 * MS + k][ch]).abs();
                    assert!(err < 0.001, "{wheel:?} pass {pass} frame {k} error {err}");
                }
            }
        }
    }
}

/// Wheel clicks. A release after a fast pull backwards may be a little louder.
/// Here the hand reaches -3x in 32 ms, keeps that speed and lets go.
#[test]
fn trackpad_release_after_a_spin_back() {
    let low = tracks::low_notes(RATE, 3 * RATE as usize);
    let mut d = deck(Track::from_frames(RATE, &low), Wheel::TRACKPAD);
    play(&mut d, 0);
    for ms in (0usize..=160).step_by(16) {
        let k = ms.min(32) as f64;
        let gone = -3.0 * (k * k / 64.0 + ms.saturating_sub(32) as f64) / 1000.0;
        report(&mut d, 800 + ms, gone);
    }
    d.hand(Hand { touch: 1, at: 960 * 48, on: false, gone: -0.432 }).unwrap();
    let mut out = vec![SILENCE; 1040 * MS];
    d.render(&mut out);
    let c = measure::click(&out[920 * MS..], RATE);
    // Row "Wheel, clicks" of SPEC.md: a release while the hand moves backwards faster than normal speed.
    assert!(c.db < -70.0, "{c:?} relative to 920 ms");
}
