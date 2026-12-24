//! A short night, and the proof that a night notices what goes wrong. Longer ones run with `decks-endurance`.

use decks_endurance::night::{Fault, Plan, night};
use std::sync::Mutex;

/// The night looks at the memory, the threads and the open files of the whole program, so only one runs at a time.
static ALONE: Mutex<()> = Mutex::new(());

fn play(seed: u64, changes: usize, fault: Option<Fault>) -> Result<String, String> {
    let _alone = ALONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    night(&Plan { seed, changes, longest: 40.0, fault }).map(|report| report.to_string())
}

#[test]
fn songs_play_on_whatever_happens_to_the_stick() {
    let report = play(1, 60, None).unwrap_or_else(|why| panic!("{why}"));
    println!("{report}");
    for what in [
        "songs put on the deck",
        "songs loaded over one that played",
        "damaged or very short files played",
        "files refused",
        "loads given up",
        "corrections",
        "corrections refused without a stick",
        "times the stick was pulled out",
        "times the stick came back",
        "visits to the Mac",
        "scratches",
    ] {
        assert!(report.lines().any(|line| line.ends_with(&format!(" {what}"))), "no {what} in this night:\n{report}");
    }
}

fn notices(fault: Fault, what: &str) {
    // Whether the memory grows can only be seen after some time.
    let changes = if fault == Fault::KeptMemory { 120 } else { 80 };
    let found = play(2, changes, Some(fault)).expect_err("nobody noticed it");
    assert!(found.contains(what), "{fault:?} looks like something else: {found}");
}

#[test]
fn one_silent_block_is_noticed() {
    notices(Fault::SilentBlock, "the sound is another one");
}

#[test]
fn a_song_that_stays_in_memory_is_noticed() {
    notices(Fault::KeptSongs, "songs are in memory");
}

#[cfg(target_os = "linux")]
#[test]
fn memory_that_grows_is_noticed() {
    notices(Fault::KeptMemory, "the memory grows");
}

#[cfg(target_os = "linux")]
#[test]
fn a_file_that_stays_open_is_noticed() {
    notices(Fault::KeptFiles, "files are open");
}

#[test]
fn a_lost_correction_is_noticed() {
    notices(Fault::LostCorrections, "is lost");
}

/// Two of the ways to see it: the deck lands on another place, or makes another sound.
#[test]
fn beats_that_forget_the_owner_are_noticed() {
    let found = play(2, 80, Some(Fault::FoundBeats)).expect_err("nobody noticed it");
    assert!(found.contains("the decks stand elsewhere") || found.contains("the sound is another one"), "{found}");
}
