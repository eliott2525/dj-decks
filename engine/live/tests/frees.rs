//! Rule 23b of `engine/SPEC.md`: the memory of a track is freed on a thread of its own, whoever lets go of it last.
#![allow(clippy::disallowed_macros, clippy::disallowed_methods)]

use deck_core::{CHUNK, Engine, Loaded, Press, SILENCE, Track};
use deck_live::{Player, Remote, connect};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
const PIECES: u64 = 40;
/// A piece of a track is this big, and nothing else here is.
const BIG: usize = CHUNK * size_of::<deck_core::Frame>();

struct Counts;

#[global_allocator]
static ALLOC: Counts = Counts;

static FREED: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static FREED_HERE: Cell<u64> = const { Cell::new(0) };
}

// SAFETY: hands everything to `System`, and counts in a number that needs no memory.
unsafe impl GlobalAlloc for Counts {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if (BIG..BIG + 64).contains(&layout.size()) {
            let _ = FREED_HERE.try_with(|count| count.set(count.get() + 1));
            FREED.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn track(pieces: u64) -> Arc<Track> {
    let (mut writer, track) = Track::new(RATE, None);
    let piece = vec![[0.25; 2]; CHUNK];
    for _ in 0..pieces {
        writer.push(&piece).expect("room");
    }
    writer.finish();
    track
}

fn load(remote: &mut Remote, track: &Arc<Track>, now: u64) {
    remote.press(Press::Load(Loaded { track: track.clone(), beats: Arc::default() }), now);
}

/// Plays until the deck has given everything back that it doesn't need.
fn play(player: &mut Player<Engine>, now: &mut u64) {
    for _ in 0..100 {
        let (at, mut out) = (*now, [SILENCE; 480]);
        player.fill(&mut out, Some(at + 10_000_000), || at);
        *now += 10_000_000;
    }
}

fn here() -> u64 {
    FREED_HERE.with(Cell::get)
}

/// One test, because the count of all threads is shared.
#[test]
fn a_track_is_never_freed_by_who_lets_go_of_it() {
    let (mut remote, mut player) = connect(Engine::new(RATE), RATE);
    let mut now = 1_000_000_000;
    // The piece that `track` copies from is as big, and is freed right there.
    let [first, second, third] = [(); 3].map(|()| track(PIECES));
    let (all, mine) = (FREED.load(Ordering::Relaxed), here());
    let wait = |pieces: u64| {
        let until = Instant::now() + Duration::from_secs(20);
        while FREED.load(Ordering::Relaxed) < all + pieces {
            assert!(Instant::now() < until, "{} of {pieces} pieces were freed", FREED.load(Ordering::Relaxed) - all);
            std::thread::yield_now();
        }
        assert_eq!((FREED.load(Ordering::Relaxed), here()), (all + pieces, mine));
    };

    // The deck gives it back, and nobody else holds it.
    load(&mut remote, &first, now);
    drop(first);
    play(&mut player, &mut now);
    load(&mut remote, &second, now);
    play(&mut player, &mut now);
    remote.report(now);
    wait(PIECES);

    // The program still held it, and lets go later.
    load(&mut remote, &third, now);
    play(&mut player, &mut now);
    remote.report(now);
    wait(PIECES);
    drop(second);
    wait(2 * PIECES);

    // The window goes away, and then the card with its deck.
    drop(third);
    drop(remote);
    play(&mut player, &mut now);
    drop(player);
    wait(3 * PIECES);
}

/// `cargo test --release -p deck-live --test frees -- --ignored --nocapture`: how long a window waits when the deck gives a
/// track of an hour back. It needs 1.3 GB.
#[test]
#[ignore = "for measuring"]
fn an_hour_of_sound() {
    let (mut remote, mut player) = connect(Engine::new(RATE), RATE);
    let mut now = 1_000_000_000;
    load(&mut remote, &track(3600 * 44_100 / CHUNK as u64), now);
    play(&mut player, &mut now);
    load(&mut remote, &track(1), now);
    play(&mut player, &mut now);
    let start = Instant::now();
    remote.report(now);
    println!("`report` took {:.3} ms", start.elapsed().as_secs_f64() * 1e3);
}
