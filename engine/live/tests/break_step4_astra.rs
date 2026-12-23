use deck_core::{Deck, Engine, Loaded, Press, SILENCE, Stamped, Track, Wheel};
use deck_live::{Player, Remote, connect};

const RATE: u32 = 48_000;
const CARD: usize = 480;

fn ns(t: usize) -> u64 {
    1_000_000_000 + (t as u64 * 1_000_000_000 + 24_000) / 48_000
}

fn setup(wheel: Wheel) -> (Remote, Player<Engine>) {
    let mut deck = Engine::new(RATE);
    let music: Vec<_> = (0..RATE).map(|i| [i as f32 / RATE as f32, 1.0]).collect();
    let load = Loaded { track: Track::from_frames(RATE, &music), beats: Default::default() };
    deck.press(Stamped { press: Press::Load(load), at: 0, heard: 0 }).unwrap();
    let (mut window, card) = connect(deck, RATE);
    window.set_wheel(wheel);
    (window, card)
}

// The ratio of the two channels gives the place in seconds even as the volume changes.
fn delay_range(wheel: Wheel, step: usize) -> (f64, f64) {
    let mut least = f64::INFINITY;
    let mut most = f64::NEG_INFINITY;
    for block in [64, 127, 256, 512, 1024, 2048] {
        let (mut window, mut card) = setup(wheel);
        let mut out = vec![SILENCE; 32_768];
        let start = 7507;
        let mut report = start;
        for (i, buf) in out.chunks_mut(block).enumerate() {
            let t = i * block;
            while report <= t {
                window.hand(1, (report - start) as f64 / 48_000.0, true, ns(report));
                report += step;
            }
            card.fill(buf, Some(ns(t + CARD)), || ns(t));
        }
        let base = start + CARD + block + 48;
        for (k, &[l, r]) in out.iter().enumerate().take(28_000).skip(base + 3072) {
            assert!(r > 0.05);
            let delay = (k + CARD - base) as f64 / 48.0 - f64::from(l / r) * 1000.0;
            least = least.min(delay);
            most = most.max(delay);
        }
        assert_eq!(window.report(ns(out.len())).late_hands, 0);
    }
    (least, most)
}

/// Rules 2 and 55. The wheel adds a fixed delay to the card, one block and 1 ms.
#[test]
fn delay_at_the_speaker() {
    for (wheel, step) in [(Wheel::JOG, 48), (Wheel::TRACKPAD, 384)] {
        let extra = wheel.gap + wheel.smooth / 2.0;
        let (lo, hi) = delay_range(wheel, step);
        assert!(lo > extra - 0.02 && hi < extra + 0.02, "{wheel:?} {lo}..{hi} ms");
    }
}

/// Rule 57 includes 16 ms reports on a trackpad. They add no delay to the one of
/// the wheel, and at most 1 ms of variation.
#[test]
fn steady_drag_at_sixteen_ms() {
    let (lo, hi) = delay_range(Wheel::TRACKPAD, 768);
    let extra = Wheel::TRACKPAD.gap + Wheel::TRACKPAD.smooth / 2.0;
    assert!(hi <= extra + 0.05 && hi - lo <= 1.0, "{lo}..{hi} ms");
}

/// Rules 2, 55 and 60. A late copy of a movement from a finished touch
/// cannot hold the old delay once the deck has let go.
#[test]
fn old_movement_does_not_freeze_the_press_delay() {
    let (mut window, mut card) = setup(Wheel::JOG);
    let mut t = 0;
    for i in 0..28 {
        let block = if i < 16 { 240 } else { 960 };
        match i {
            4 => window.hand(1, 0.0, true, ns(t)),
            5 => window.hand(1, 0.005, true, ns(t)),
            6 => window.hand(1, 0.005, false, ns(t)),
            14 => window.hand(1, 0.005, true, ns(5 * 240)),
            25 => window.press(Press::Play, ns(t - 900)),
            _ => (),
        }
        card.fill(&mut vec![SILENCE; block], Some(ns(t + CARD)), || ns(t));
        t += block;
    }
    let report = window.report(ns(t));
    assert!(!report.status.hand);
    assert_eq!((report.delay, report.late_presses), (0.031, 0));
}
