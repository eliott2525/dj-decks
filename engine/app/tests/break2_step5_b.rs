//! The second attack on the window of step 5.

use deck_app::fingers::{FingerEvent, FingerPhase, Fingers};
use deck_app::helpers::WheelDrag;

/// "A swipe up or down also goes a little sideways, and must not hold a paused deck" (`Fingers::handle`). At its beginning and
/// its end, one report of a swipe can be as wide as it is high. Then a hand touches the paused deck and moves it by 4.5 ms for
/// each point, so the deck isn't at its cue point any more, and the next Cue sets a new one (rule 17).
#[test]
fn the_slow_end_of_a_swipe_up_or_down_does_not_move_a_paused_deck() {
    let swipes: [&[(f64, f64)]; 3] = [
        // It slows down.
        &[(0.0, 2.0), (0.0, 9.0), (1.0, 14.0), (-1.0, 8.0), (0.0, 3.0), (1.0, 1.0)],
        // It begins slowly.
        &[(1.0, 1.0), (0.0, 4.0), (1.0, 12.0), (0.0, 7.0)],
        // It turns round.
        &[(0.0, 5.0), (1.0, 2.0), (1.0, 0.0), (0.0, -4.0), (-1.0, -9.0)],
    ];
    for swipe in swipes {
        let (mut fingers, mut drag) = (Fingers::new(), WheelDrag::new());
        for (i, &(points, up_down)) in swipe.iter().enumerate() {
            let phase = if i == 0 { FingerPhase::Begin } else { FingerPhase::Move };
            let event = FingerEvent { phase, points, up_down, when: 1_000_000_000 + i as u64 * 8_000_000 };
            let sent = fingers.handle(event, false, &mut drag);
            assert!(sent.is_empty(), "{swipe:?}: report {i} touches the deck: {sent:?}");
        }
    }
}
