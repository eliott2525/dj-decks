//! A 48 kHz card asks for 240 frames every 5 ms. Only the card's clock advances.
use deck_core::{Beats, Deck, Engine, Loaded, Press, SILENCE, Stamped, Track};
use deck_live::connect;
use std::sync::Arc;

const MS: u64 = 1_000_000;
const START: u64 = 24_000;
const RISE: u64 = 96;

// Each unblended sample tells us exactly where we are in the file.
fn playing(length: f64, place: u64) -> Engine {
    let frames: Vec<_> = (0..96_000).map(|p| [p as f32 / 131_072.0; 2]).collect();
    let track = Track::from_frames(48_000, &frames);
    let beats = Arc::new(Beats::new([START as f64, START as f64 + length]));
    let mut deck = Engine::new(48_000);
    for (at, press) in [
        (0, Press::Load(Loaded { track, beats })),
        (0, Press::Quantize(true)),
        (0, Press::Play),
        (RISE + START, Press::LoopIn),
        (RISE + START, Press::LoopOut),
    ] {
        deck.press(Stamped { press, at, heard: at }).unwrap();
    }
    deck.render(&mut vec![SILENCE; (RISE + place) as usize]);
    deck
}

/// Heard allows a block plus 2 ms of error around a press. Exit after
/// the jump must never send the screen through the middle of the loop.
#[test]
fn a_late_exit_does_not_draw_places_neither_lap_played() {
    let mut deck = playing(24_000.0, 48_120);
    let at = deck.status().frame + 120;
    deck.press(Stamped { press: Press::LoopExit, at, heard: at - 480 }).unwrap();
    let (mut window, mut card) = connect(deck, 48_000);
    let mut out = [SILENCE; 240];
    card.fill(&mut out, Some(10 * MS), || 0);
    let actual = out[60][0] * 131_072.0;
    assert_eq!(actual, 24_180.0);
    let shown = window.report(11_250_000).heard.position;
    assert!((shown - f64::from(actual)).abs() <= 240.0 + 96.0, "shown {shown}, heard {actual}");
}

/// Rule 2 also applies without an explicit sleep notification. Keep playing
/// short laps while the card supplies four consistent readings after a gap.
#[test]
fn exit_held_back_by_the_clock_uses_the_lap_before_the_gap() {
    let (mut window, mut card) = connect(playing(480.0, START + 480), 48_000);
    let mut out = [SILENCE; 240];
    for t in [0, 5, 10, 15] {
        card.fill(&mut out, Some((t + 10) * MS), || t * MS);
    }
    window.press(Press::LoopExit, 19 * MS);
    for t in (45..=75).step_by(5) {
        card.fill(&mut out, Some((t + 10) * MS), || t * MS);
    }
    let report = window.report(75 * MS);
    assert_eq!(report.late_presses, 1);
    assert!(report.status.looping.is_none());
    // At 19 ms the speaker had advanced 9 ms from START, still on the original lap.
    assert_eq!(report.status.position, START as f64 + 11.0 * 240.0);
    assert_eq!(out[0][0] * 131_072.0, START as f32 + 10.0 * 240.0);
}

/// Alternate a mark and a new loop while the window reads. Each track
/// has unique bounds, so even one stale field identifies a torn report.
#[test]
fn the_mark_and_both_loop_bounds_belong_to_one_track() {
    use deck_core::{Frame, Loop, State, Status};

    struct Changing(u64);
    impl Deck for Changing {
        fn status(&self) -> Status {
            let id = self.0;
            let marked = id % 2 == 1;
            Status {
                frame: id,
                track: id,
                state: State::Paused,
                position: id as f64,
                cue: id,
                mark: marked.then_some(id),
                looping: (!marked && id > 0).then_some(Loop { start: id, length: 480.25 + id as f64 }),
                ..Status::default()
            }
        }

        fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
            Err(press)
        }

        fn render(&mut self, out: &mut [Frame]) {
            self.0 += out.len() as u64;
            out.fill(SILENCE);
        }

        fn take_back(&mut self) -> Option<Loaded> {
            None
        }

        fn set_rate(&mut self, _: u32) {}
    }

    let (mut window, mut card) = connect(Changing(0), 48_000);
    let fills = 32_768;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for i in 0..fills {
                let now = i * 1_000_000_000 / 48_000;
                card.fill(&mut [SILENCE], Some(now + MS), || now);
            }
        });
        for _ in 0..fills {
            let s = window.report(0).status;
            assert_eq!(s, Changing(s.track).status());
        }
    });
    assert_eq!(window.report(0).status, Changing(fills).status());
}
