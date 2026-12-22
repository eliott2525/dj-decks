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

/// Rule 30 puts the first return at round(24000.25). Heard promises the exact
/// position during uninterrupted play, including the first sample of that kick.
#[test]
fn the_screen_wraps_on_the_same_sample_as_the_kick() {
    let (mut window, mut card) = connect(playing(24_000.25, 47_880), 48_000);
    let mut out = [SILENCE; 240];
    card.fill(&mut out, Some(10 * MS), || 0);
    let actual = out[120][0] * 131_072.0;
    assert_eq!(actual, START as f32);
    let shown = window.report(12_500_000).heard.position;
    assert!((shown - f64::from(actual)).abs() < 1.0, "shown {shown}, heard {actual}");
}

/// A 512-frame block is longer than a legal 10 ms loop. Heard must still
/// follow play, even if the block ends further forward than it started.
#[test]
fn a_whole_lap_inside_one_block_is_visible() {
    let (mut window, mut card) = connect(playing(480.0, START + 480), 48_000);
    let mut out = [SILENCE; 512];
    card.fill(&mut out, Some(20 * MS), || 0);
    let actual = out[192][0] * 131_072.0;
    assert_eq!(actual, (START + 192) as f32);
    let shown = window.report(24 * MS).heard.position;
    assert!((shown - f64::from(actual)).abs() < 1.0, "shown {shown}, heard {actual}");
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

/// Four agreeing timestamps confirm a 15 ms gap well before the first
/// affected block sounds. Report.heard should then use that confirmed time.
#[test]
fn the_first_lap_after_a_confirmed_clock_jump_has_the_right_time() {
    let (mut window, mut card) = connect(playing(24_000.0, 48_000 - 960), 48_000);
    let mut out = [SILENCE; 240];
    let mut actual = 0.0;
    for ms in (0..=85).step_by(5).filter(|t| !(20..35).contains(t)) {
        card.fill(&mut out, Some((ms + 50) * MS), || ms * MS);
        if ms == 35 {
            actual = out[0][0] * 131_072.0;
        }
    }
    let report = window.report(85 * MS);
    assert_eq!(report.late_blocks, 3);
    assert_eq!(actual, START as f32);
    assert!((report.heard.position - f64::from(actual)).abs() < 1.0, "shown {:?}, heard {actual}", report.heard);
}

/// Rule 2 places a press from before sleep with the old clock. Exit was
/// heard before the jump, though the card had already rendered the jump.
/// Rule 29 should return to that earlier lap even if sleep intervenes.
#[test]
fn sleep_preserves_which_lap_the_owner_exited() {
    let (mut window, mut card) = connect(playing(24_000.0, 47_280), 48_000);
    let mut out = [SILENCE; 240];
    for t in [0, 5, 10, 15] {
        card.fill(&mut out, Some((t + 10) * MS), || t * MS);
    }
    let before = window.report(19 * MS);
    assert_eq!(before.heard.position, 47_712.0);
    assert_eq!(before.status.position, 24_240.0);
    window.press(Press::LoopExit, 19 * MS);
    card.restart_clock();
    for t in (720..=780).step_by(5) {
        card.fill(&mut out, Some((t + 10) * MS), || t * MS);
    }
    let status = window.report(780 * MS).status;
    assert!(status.looping.is_none());
    assert_eq!(status.position, 48_240.0 + 13.0 * 240.0);
    assert_eq!(out[0][0] * 131_072.0, 48_240.0 + 12.0 * 240.0);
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

/// Rule 29 chooses the lap heard when Exit went down. A callback gap
/// starts at 100 ms but only reaches the speaker at 150 ms. At 120 ms
/// the owner still hears an earlier block recorded with the old clock.
#[test]
fn exit_during_clock_confirmation_uses_the_block_still_in_the_speaker() {
    let (mut window, mut card) = connect(playing(24_000.0, 48_000 - 60 * 48), 48_000);
    let mut out = [SILENCE; 240];
    for t in (0..100).step_by(5) {
        card.fill(&mut out, Some((t + 50) * MS), || t * MS);
        if t == 70 {
            assert_eq!(out[0][0] * 131_072.0, 24_480.0);
        }
    }
    card.fill(&mut out, Some(165 * MS), || 115 * MS);
    assert_eq!(window.report(120 * MS).heard.position, 24_480.0);
    window.press(Press::LoopExit, 120 * MS);
    for t in (120..=200).step_by(5) {
        card.fill(&mut out, Some((t + 50) * MS), || t * MS);
    }
    let report = window.report(200 * MS);
    assert!(report.status.looping.is_none());
    // The last block starts 185 ms into the recording, 125 ms after the jump.
    assert_eq!(out[0][0] * 131_072.0, 24_000.0 + 125.0 * 48.0, "{report:?}");
}

/// Player accepts single-frame blocks and 250 ms of latency. Report.heard
/// must still find the frame sounding now when the window was hidden.
#[test]
fn small_blocks_do_not_overwrite_a_lap_before_it_is_heard() {
    let (mut window, mut card) = connect(playing(24_000.0, 48_000), 48_000);
    let mut out = [SILENCE];
    for frame in 0..=12_000 {
        let now = (frame * 1_000_000_000 + 24_000) / 48_000;
        card.fill(&mut out, Some(now + 250 * MS), || now);
        if frame == 0 {
            assert_eq!(out[0][0] * 131_072.0, START as f32);
        }
    }
    assert_eq!(window.report(250 * MS).heard.position, START as f64);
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

/// Report counts a block ready after its own speaker deadline even
/// when making it took less than a block. Four consistent readings
/// confirm both the gap and the deadline missed two callbacks later.
#[test]
fn a_confirmed_gap_does_not_hide_a_second_late_block() {
    let (mut window, mut card) = connect(playing(24_000.0, 47_040), 48_000);
    for t in [0, 5, 10, 15, 35, 40, 45, 50, 55] {
        let start = t * MS;
        let took = if t == 45 { 2 * MS } else { 0 };
        let clock = std::cell::Cell::new(start);
        card.fill(&mut [SILENCE; 240], Some(start + MS), || clock.replace(start + took));
    }
    let report = window.report(55 * MS);
    let mut events = Vec::new();
    window.take_late_events(&mut events);
    assert_eq!(report.slowest, 0.4);
    assert_eq!(report.late_blocks, 4, "three skipped plus one ready 1 ms late: {events:?}");
}
