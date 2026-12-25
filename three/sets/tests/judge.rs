//! Each planted fault is found, and by the check that is there for it.

use deck_sets::evening::chaos::How;
use deck_sets::evening::word::one;
use deck_sets::faults::Fault;
use deck_sets::judge::check;
use deck_sets::plan::{What, Who};
use mixer_core::Channel;

/// Plants the fault with these words in its name.
fn finds(name: &str, seed: u64, minutes: f64, how: How) {
    let mut these = Fault::ALL.into_iter().filter(|(its, ..)| its.contains(name));
    let (name, fault, by) = these.next().expect("a fault with this name");
    assert!(these.next().is_none(), "two faults have this name");
    let night = one(seed, minutes * 60.0, how, Some(fault), false);
    let wrong = night.verdict.wrong();
    assert!(wrong.contains(&by), "{name}: '{by}' didn't find it, only {wrong:?}\n{}", night.verdict);
}

const ANY: How = How::Often(120.0);
const FROZEN: How = How::Only(What::Freeze(Who::Mixer));

#[test]
fn a_leak_of_minus_120_db() {
    finds("through a closed slider", 2, 0.5, ANY);
}

#[test]
fn a_leak_that_comes_late() {
    finds("3.9 s late", 2, 0.5, ANY);
}

#[test]
fn the_headphones_in_the_room() {
    finds("headphones in the room", 2, 0.5, ANY);
}

#[test]
fn a_channel_without_cue_in_the_headphones() {
    finds("without Cue", 2, 0.5, ANY);
}

#[test]
fn a_delay_that_grows_by_a_frame_a_minute() {
    finds("grows by one frame", 1, 5.0, How::Calm);
}

#[test]
fn a_clock_that_isnt_corrected() {
    finds("isn't corrected", 2, 3.0, How::Calm);
}

#[test]
fn pieces_that_are_lost_or_changed_over() {
    finds("lost piece", 2, 0.6, How::Calm);
    finds("the cable changes", 2, 0.6, How::Calm);
    finds("two pieces changed over by the mixer", 2, 0.6, How::Calm);
}

#[test]
fn old_sound_after_a_return() {
    finds("old sound", 6, 0.5, FROZEN);
}

#[test]
fn a_mixer_that_doesnt_ask() {
    finds("without asking", 2, 1.0, FROZEN);
}

#[test]
fn a_player_that_waits() {
    finds("waits for the mixer", 2, 1.0, FROZEN);
}

#[test]
fn one_bit_and_3_ms() {
    finds("one changed bit", 1, 1.1, How::Calm);
    finds("a gap of 3 ms", 1, 1.1, How::Calm);
}

#[test]
fn a_player_that_never_comes_back() {
    finds("never heard again", 4, 1.0, How::Only(What::Crash(Who::Player(Channel::A))));
}

#[test]
fn a_mixer_that_says_nothing() {
    finds("doesn't say who", 4, 1.0, How::Only(What::Crash(Who::Player(Channel::A))));
}

#[test]
fn a_mixer_that_stops_for_ever() {
    finds("stops for ever", 1, 1.0, How::Calm);
    finds("its card was gone", 8, 1.0, How::Only(What::Card));
    finds("its card was gone", 8, 1.0, How::Only(What::CardStalls));
}

#[test]
fn a_player_that_never_connects_or_comes_back_late() {
    finds("never connects", 2, 0.5, ANY);
    finds("only silence", 1, 0.5, How::Calm);
    finds("comes back after 0.9 s", 4, 1.0, How::Only(What::Crash(Who::Player(Channel::A))));
}

#[test]
fn another_delay_after_a_return() {
    finds("begins with another delay", 5, 1.0, How::Only(What::Cable(Channel::A)));
}

/// The copies have these faults too, so only the check without the code of the mixer can find them.
#[test]
fn a_mixer_that_makes_another_sound() {
    for name in ["right side in the room", "side in the headphones", "left and right", "too quiet", "every ten seconds"]
    {
        finds(name, 1, 1.0, How::Calm);
    }
}

#[test]
fn too_loud() {
    finds("behind its limiter", 2, 1.0, How::Calm);
}

/// Without a fault, the same sets are right. So it is the fault that was found.
#[test]
fn nothing_is_found_where_nothing_is() {
    for (seed, minutes, how) in [(2, 0.6, ANY), (2, 1.0, FROZEN), (1, 1.1, How::Calm)] {
        let night = one(seed, minutes * 60.0, how, None, false);
        // The memory belongs to all tests of this program together.
        assert!(night.verdict.wrong().iter().all(|what| *what == check::MEMORY), "{}", night.verdict);
        assert_eq!(night.verdict.checks.len(), 27);
        assert!(night.verdict.checks.iter().any(|one| one.what == check::HEARD));
    }
}
