//! Second attack on scratching, step 4: the place that the screen shows under a hand.

use deck_core::{Beats, Deck, Engine, Loaded, Press, SILENCE, Track, Wheel};
use deck_live::connect;
use std::sync::Arc;

const RATE: u32 = 48_000;

fn ns(frame: u64) -> u64 {
    1_000_000_000 + frame * 1_000_000_000 / u64::from(RATE)
}

/// Rules 58 and 69. In a loop, a hand grabs the track and pulls it back at `speed`. The screen may show the track a little
/// further than at the touch, because it takes 10 ms to stop. Gives the furthest place, in ms after the touch.
fn furthest(wheel: Wheel, block: u64, speed: f64, touch: u64, looped: bool) -> f64 {
    let mut deck = Engine::new(RATE);
    let track = Track::from_frames(RATE, &vec![[0.1; 2]; 10 * RATE as usize]);
    let load = Loaded { track, beats: Arc::new(Beats::default()) };
    deck.set_wheel(wheel);
    let (mut window, mut card) = connect(deck, RATE);
    window.press(Press::Load(load), ns(0));
    let mut out = vec![SILENCE; block as usize];
    let mut buttons = vec![(9600, Press::Play)];
    if looped {
        // Two seconds long. The touch comes in the middle of it.
        buttons.extend([(48_000, Press::LoopIn), (144_000, Press::LoopOut)]);
    }
    buttons.reverse();
    let mut place = f64::MIN;
    let mut most = f64::MIN;
    let mut report = touch;
    for n in (0..touch + 24_000).step_by(block as usize) {
        while let Some((_, press)) = buttons.pop_if(|b| b.0 <= n) {
            window.press(press, ns(n));
        }
        while report <= n && report < touch + 9600 {
            window.hand(1, -speed * (report - touch) as f64 / f64::from(RATE), true, ns(report));
            report += 384;
        }
        card.fill(&mut out, Some(ns(n + block)), || ns(n));
        // The screen looks each ms.
        for t in (n..n + block).step_by(48).filter(|t| *t > touch) {
            let heard = window.report(ns(t)).heard;
            if place == f64::MIN {
                place = heard.position;
            }
            most = most.max((heard.position - place) / 48.0);
        }
    }
    most
}

/// The touch is heard after the delay of a press, up to two blocks and 1 ms. Until then the track plays on. After that, it
/// goes at most 5 ms further, and the screen must not show more.
#[test]
fn the_screen_never_runs_ahead_when_a_hand_pulls_back() {
    let mut bad = Vec::new();
    for wheel in [Wheel::JOG, Wheel::TRACKPAD] {
        for block in [128, 256, 512, 1024, 2048] {
            for speed in [1.0, 2.0, 4.0] {
                for looped in [false, true] {
                    let far = (0..16)
                        .map(|i| furthest(wheel, block, speed, 200_000 + i * block / 16, looped))
                        .fold(f64::MIN, f64::max);
                    // The delay, one block in which the report can wait, and what the hand needs to turn the track.
                    let allowed = 3.0 * block as f64 / 48.0 + 1.0 + 5.0 + wheel.gap + wheel.smooth;
                    if far > allowed {
                        bad.push(format!("{wheel:?}, blocks of {block}, speed -{speed}, loop {looped}: {far:.0} ms"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "the screen ran ahead\n{}", bad.join("\n"));
}

/// Rules 2, 55 and 56. The window sends the reports in bunches, with the right times, and the clock of
/// the card trembles by half a millisecond. A steady drag must still be heard at a steady speed: always the same time later.
#[test]
fn an_uneven_window_and_card_do_not_shake_the_track() {
    let mut bad = Vec::new();
    for (wheel, every) in [(Wheel::JOG, 48), (Wheel::TRACKPAD, 768)] {
        for block in [64_u64, 128, 256, 512] {
            let mut deck = Engine::new(RATE);
            // The two sides give the place in seconds, also when the volume changes.
            let sound: Vec<_> = (0..3 * RATE).map(|i| [i as f32 / (3 * RATE) as f32, 1.0]).collect();
            let load = Loaded { track: Track::from_frames(RATE, &sound), beats: Arc::new(Beats::default()) };
            deck.set_wheel(wheel);
            let (mut window, mut card) = connect(deck, RATE);
            window.press(Press::Load(load), ns(0));
            let (touch, mut report) = (48_000, 48_000);
            let mut out = vec![SILENCE; block as usize];
            let (mut least, mut most) = (f64::MAX, f64::MIN);
            let mut shake = 1_u64;
            for n in (0..touch + 72_000).step_by(block as usize) {
                shake = shake.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let late = (shake >> 33) % 500_000;
                while report <= n {
                    window.hand(1, (report - touch) as f64 / f64::from(RATE), true, ns(report));
                    report += every;
                }
                card.fill(&mut out, Some(ns(n + 4 * block) + (shake >> 40) % 40_000), || ns(n) + late);
                for (k, [left, right]) in out.iter().enumerate() {
                    let now = n + k as u64;
                    if now > touch + 9600 && now < touch + 60_000 {
                        let place = 3.0 * f64::from(left / right);
                        let delay = (now - touch) as f64 / 48.0 - place * 1000.0;
                        (least, most) = (least.min(delay), most.max(delay));
                    }
                }
            }
            assert_eq!(window.report(ns(200_000)).late_hands, 0);
            if most - least > 0.1 {
                bad.push(format!("{wheel:?}, blocks of {block}: {least:.2} to {most:.2} ms"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
