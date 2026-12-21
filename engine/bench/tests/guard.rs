//! Does the counter see every reservation and every release on this thread, and nothing else?

mod sounds;

use deck_bench::guard::{forbid, peak};
use deck_core::{CHUNK, SILENCE, Track};
use sounds::panic_of;
use std::hint::black_box;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;

// `black_box` keeps the compiler from removing memory that nobody uses.

#[track_caller]
fn assert_caught<T>(what: &str, work: impl FnOnce() -> T) {
    assert!(panic_of(|| forbid(work)).is_some(), "{what} wasn't noticed");
}

#[test]
fn work_without_memory_passes_and_gives_its_result() {
    let mut out = vec![SILENCE; 1000];
    let sum = forbid(|| {
        out.fill([0.5, 0.25]);
        out.iter().map(|f| f[0] + f[1]).sum::<f32>()
    });
    assert_eq!(sum, 750.0);
}

#[test]
fn reserving_is_caught() {
    let mut kept: Vec<Box<u64>> = Vec::with_capacity(10);
    assert_caught("a box", || kept.push(black_box(Box::new(1))));
    assert_caught("a list", || black_box(Vec::<u8>::with_capacity(1)));
    assert_caught("a list of zeros", || black_box(vec![0_u8; 100_000]));
    assert_caught("a text", || black_box(format!("{}", black_box(5))));
    assert_caught("a large alignment", || {
        #[repr(align(4096))]
        struct Aligned(#[allow(dead_code)] u8);
        black_box(Box::new(Aligned(1)))
    });
}

#[test]
fn reserving_and_freeing_at_once_is_caught() {
    assert_caught("a short-lived box", || drop(black_box(Box::new(1_u64))));
}

#[test]
fn freeing_is_caught() {
    let old = black_box(Box::new(1_u64));
    assert_caught("the end of a box", move || drop(old));
    let old = black_box(vec![1_u8; 10]);
    assert_caught("the end of a list", move || drop(old));
}

#[test]
fn growing_and_shrinking_a_list_is_caught() {
    let mut full = black_box(vec![1_u64; 4]);
    assert_caught("a list that grows", || full.push(black_box(5)));
    let mut wide = black_box(Vec::<u64>::with_capacity(1000));
    wide.push(1);
    assert_caught("a list that shrinks", || wide.shrink_to_fit());
}

#[test]
fn using_room_that_is_already_there_passes() {
    let mut list = Vec::with_capacity(100);
    forbid(|| (0..100_u64).for_each(|i| list.push(black_box(i))));
    assert_eq!(forbid(|| list.pop()), Some(99));
    forbid(|| list.clear());
    // A list with nothing in it has no memory.
    forbid(|| drop(black_box(Vec::<u64>::new())));
}

#[test]
fn the_last_reference_to_a_track_is_caught_and_the_others_pass() {
    let track = Track::from_frames(44_100, &[SILENCE; CHUNK + 5]);
    let second = Arc::clone(&track);
    let third = forbid(|| Arc::clone(&track));
    forbid(move || drop(second));
    forbid(move || drop(third));
    let mut out = [SILENCE; 600];
    assert_eq!(forbid(|| track.read(CHUNK as i64 - 300, &mut out)), 0);
    assert_caught("the last reference to a track", move || drop(track));
}

#[test]
fn the_error_says_how_many_times() {
    let message = panic_of(|| {
        forbid(|| {
            for i in 0..37_u64 {
                std::mem::forget(black_box(Box::new(i)));
            }
        })
    });
    let message = message.expect("37 boxes weren't noticed");
    assert!(message.contains("37"), "the message is: {message}");
}

#[test]
fn memory_before_and_after_is_free_to_use() {
    for _ in 0..3 {
        drop(black_box(Box::new(1_u64)));
        forbid(|| ());
        drop(black_box(Box::new(1_u64)));
    }
}

#[test]
fn it_works_again_after_it_caught_something() {
    for _ in 0..3 {
        assert_caught("a box", || black_box(Box::new(1_u64)));
        forbid(|| ());
    }
}

#[test]
fn it_can_be_used_inside_itself() {
    assert_eq!(forbid(|| forbid(|| forbid(|| 5))), 5);
    assert_caught("a box two levels down", || forbid(|| black_box(Box::new(1_u64))));
}

#[test]
fn the_end_of_the_inner_one_does_not_switch_off_the_outer_one() {
    assert_caught("a box after an inner one", || {
        forbid(|| ());
        black_box(Box::new(1_u64))
    });
}

#[test]
fn the_start_of_the_inner_one_does_not_forget_what_came_before() {
    assert_caught("a box before an inner one", || {
        let kept = black_box(Box::new(1_u64));
        forbid(|| ());
        kept
    });
}

/// Reserves memory without a pause on another thread, while `work` runs on this one.
fn beside_a_busy_thread<T>(work: impl FnOnce(&AtomicU64) -> T) -> T {
    let stop = AtomicBool::new(false);
    let count = AtomicU64::new(0);
    thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                drop(black_box(vec![1_u8; 1_000_000]));
                count.fetch_add(1, Ordering::Relaxed);
            }
        });
        // The other thread must stop even when `work` panics, or the test would never end.
        struct Stop<'a>(&'a AtomicBool);
        impl Drop for Stop<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let _stop = Stop(&stop);
        work(&count)
    })
}

/// Waits until the other thread has surely reserved and freed something.
fn wait(count: &AtomicU64) {
    let start = count.load(Ordering::Relaxed);
    while count.load(Ordering::Relaxed) < start + 5 {
        thread::yield_now();
    }
}

#[test]
fn another_thread_may_reserve_and_free() {
    beside_a_busy_thread(|count| forbid(|| wait(count)));
}

#[test]
fn a_mistake_here_is_caught_while_another_thread_is_busy() {
    beside_a_busy_thread(|count| {
        assert_caught("a box beside a busy thread", || {
            wait(count);
            black_box(Box::new(1_u64))
        });
    });
}

#[test]
fn a_track_freed_by_another_thread_passes() {
    let track = Track::from_frames(44_100, &[SILENCE; 100]);
    let second = Arc::clone(&track);
    let mine_is_gone = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            let track = track;
            while !mine_is_gone.load(Ordering::Acquire) {
                thread::yield_now();
            }
            drop(track);
        });
        forbid(|| drop(second));
        mine_is_gone.store(true, Ordering::Release);
    });
}

#[test]
fn a_panic_inside_comes_out_as_it_was_and_leaves_nothing_behind() {
    for _ in 0..3 {
        let message = panic_of(|| forbid(|| panic!("the deck broke")));
        assert!(message.is_some_and(|m| m.contains("the deck broke")), "the first error was hidden");
        // Memory is allowed again, and the next mistake is still caught.
        drop(black_box(Box::new(1_u64)));
        forbid(|| ());
        assert_caught("a box after a panic", || black_box(Box::new(1_u64)));
    }
}

const CHILD: &str = "DECK_GUARD_TEST_CHILD";

/// Runs this test program again, with only the test below, and says whether it lived past a mistake.
fn child_survives(abort: Option<&str>) -> bool {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args(["--exact", "with_deck_abort_the_program_stops_at_the_mistake"])
        .env(CHILD, "1")
        .env_remove("DECK_ABORT");
    if let Some(value) = abort {
        child.env("DECK_ABORT", value);
    }
    child.output().unwrap().status.code() == Some(SURVIVED)
}

/// An exit code that nothing else uses.
const SURVIVED: i32 = 42;

#[test]
fn with_deck_abort_the_program_stops_at_the_mistake() {
    if std::env::var_os(CHILD).is_some() {
        let mut past_the_mistake = false;
        let _ = panic_of(|| {
            forbid(|| {
                drop(black_box(Box::new(1_u64)));
                past_the_mistake = true;
            })
        });
        std::process::exit(if past_the_mistake { SURVIVED } else { 1 });
    }
    assert!(child_survives(None), "without DECK_ABORT, the work goes on to its end");
    assert!(!child_survives(Some("1")), "with DECK_ABORT=1, the program must stop at the mistake");
}

const MB: usize = 1_000_000;

#[track_caller]
fn assert_bytes(found: usize, wanted: usize) {
    // A little more is fine, for what the system keeps for itself.
    assert!((wanted..=wanted + 4096).contains(&found), "{found} bytes instead of {wanted}");
}

#[test]
fn the_peak_of_work_without_memory_is_zero() {
    assert_eq!(peak(|| 5), (5, 0));
}

#[test]
fn the_peak_counts_memory_that_was_freed_again() {
    let ((), bytes) = peak(|| drop(black_box(vec![1_u8; MB])));
    assert_bytes(bytes, MB);
}

#[test]
fn the_peak_counts_memory_that_is_returned_or_kept() {
    let (list, bytes) = peak(|| black_box(vec![0_u8; MB]));
    assert_eq!(list.len(), MB);
    assert_bytes(bytes, MB);
    let mut kept = Vec::new();
    let ((), bytes) = peak(|| kept = black_box(vec![1_u8; MB]));
    assert_eq!(kept.len(), MB);
    assert_bytes(bytes, MB);
}

#[test]
fn the_peak_is_what_was_held_at_once_and_not_the_sum() {
    let ((), one_by_one) = peak(|| (0..5).for_each(|_| drop(black_box(vec![1_u8; MB]))));
    assert_bytes(one_by_one, MB);
    let ((), together) = peak(|| drop(black_box([vec![1_u8; MB], vec![1_u8; 2 * MB]])));
    assert_bytes(together, 3 * MB);
    let ((), highest_first) = peak(|| {
        drop(black_box(vec![1_u8; 3 * MB]));
        drop(black_box(vec![1_u8; MB]));
    });
    assert_bytes(highest_first, 3 * MB);
}

#[test]
fn the_peak_does_not_count_what_was_held_before() {
    let before = black_box(vec![1_u8; 5 * MB]);
    let ((), bytes) = peak(|| drop(black_box(vec![1_u8; MB])));
    assert_bytes(bytes, MB);
    drop(before);
}

#[test]
fn the_peak_of_work_that_frees_older_memory_starts_lower() {
    let before = black_box(vec![1_u8; 5 * MB]);
    let ((), bytes) = peak(move || {
        drop(before);
        drop(black_box(vec![1_u8; 3 * MB]));
    });
    // It never held more than before it started.
    assert_bytes(bytes, 0);
    let before = black_box(vec![1_u8; 5 * MB]);
    let ((), bytes) = peak(move || {
        drop(before);
        drop(black_box(vec![1_u8; 7 * MB]));
    });
    assert_bytes(bytes, 2 * MB);
}

#[test]
fn the_peak_follows_a_list_that_grows() {
    let (list, bytes) = peak(|| {
        let mut list = black_box(Vec::<u8>::with_capacity(MB));
        list.reserve_exact(2 * MB);
        list
    });
    assert!(list.capacity() >= 2 * MB);
    // The old and the new list may both exist for a moment.
    assert!((2 * MB..=3 * MB + 4096).contains(&bytes), "{bytes} bytes");
}

#[test]
fn the_peak_does_not_count_other_threads() {
    let ((), bytes) = beside_a_busy_thread(|count| peak(|| wait(count)));
    assert_eq!(bytes, 0);
}

#[test]
fn the_peak_of_a_track_is_at_least_its_frames() {
    let frames = vec![SILENCE; 10 * CHUNK];
    let (track, bytes) = peak(|| Track::from_frames(44_100, &frames));
    assert_eq!(track.len(), Some(10 * CHUNK as u64));
    assert!(bytes >= 80 * CHUNK, "{bytes} bytes");
}
