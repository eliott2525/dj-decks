//! Whole sets in calculated time, in which nothing may be wrong, whatever fails.

use deck_sets::evening::Night;
use deck_sets::evening::chaos::How;
use deck_sets::evening::word::{dj, one};
use deck_sets::judge::check;
use deck_sets::plan::{Plan, Trouble, What, Who};
use mixer_core::Channel;

/// The memory belongs to the whole program, and other tests run in it too. `judge_memory.rs` looks at that.
fn wrong(night: &Night) -> Vec<&'static str> {
    night.verdict.wrong().into_iter().filter(|what| *what != check::MEMORY).collect()
}

fn is_right(seed: u64, minutes: f64, how: How) {
    let night = one(seed, minutes * 60.0, how, None, false);
    assert!(wrong(&night).is_empty(), "seed {seed}, {how:?}\n{}{}", night.verdict, night.verdict.table());
}

#[test]
fn nothing_fails() {
    is_right(1, 1.5, How::Calm);
}

#[test]
fn anything_fails_at_any_moment() {
    is_right(2, 1.5, How::Often(200.0));
}

#[test]
fn a_player_crashes_freezes_and_loses_its_cable() {
    is_right(3, 1.0, How::Only(What::Crash(Who::Player(Channel::A))));
    is_right(4, 1.0, How::Only(What::Freeze(Who::Player(Channel::B))));
    is_right(5, 1.0, How::Only(What::Cable(Channel::A)));
}

#[test]
fn the_mixer_crashes_and_freezes() {
    is_right(6, 1.5, How::Only(What::Crash(Who::Mixer)));
    is_right(7, 1.5, How::Only(What::Freeze(Who::Mixer)));
}

#[test]
fn the_card_goes_with_and_without_a_word() {
    is_right(8, 1.5, How::Only(What::Card));
    is_right(9, 1.5, How::Only(What::CardStalls));
}

#[test]
fn the_hands_go_and_the_computer_is_busy() {
    is_right(10, 1.5, How::Only(What::Hands));
    is_right(11, 1.5, How::Only(What::Busy));
}

#[test]
fn the_worst_moments_of_a_dj() {
    let plan = Plan::make(1, 2.0, Trouble::Worst);
    let night = dj(&plan, None, false);
    assert!(wrong(&night).is_empty(), "{}{}", night.verdict, night.verdict.table());
}

#[test]
fn the_same_number_gives_the_same_set() {
    let set = || one(12, 30.0, How::Often(400.0), None, false);
    let (one, two) = (set(), set());
    assert_eq!(one.counts, two.counts);
    assert_eq!(one.verdict.failures, two.verdict.failures);
}
