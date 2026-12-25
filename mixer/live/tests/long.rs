//! A player that stays away for a very long time. The moment of its last piece is kept in 32 bits of microseconds, and those
//! go round after 71.6 minutes. Half of that is where the difference changes its sign.

use mixer_core::{Frame, SILENCE};
use mixer_live::{Blocks, Inlet, Nanos, State, input};

const RATE: u32 = 48_000;
const BLOCKS: Blocks = Blocks { piece: 256, card: 128, late: 480 };
const ROUND: Nanos = (1 << 32) * 1000;

fn nanos(frames: u64) -> Nanos {
    frames * 1_000_000_000 / u64::from(RATE)
}

/// Reads for so many frames from `now` on. Says how many of them weren't silent.
fn reads(inlet: &mut Inlet, now: Nanos, frames: u64) -> usize {
    let mut out = [SILENCE; 128];
    let blocks = (0..frames).step_by(128).map(|frame| {
        inlet.read(&mut out, now + nanos(frame));
        out.iter().filter(|x| **x != SILENCE).count()
    });
    blocks.sum()
}

#[test]
fn nothing_old_comes_back_when_the_clock_goes_round() {
    let piece: [Frame; 256] = [[0.5, -0.5]; 256];
    // It ends after a few pieces, also so soon that its reserve was never full.
    for pieces in [1, 2, 3, 4, 5, 200] {
        // The mixer has just started, or its clock is about to go round itself.
        for begun in [1_000_000, ROUND - nanos(300), ROUND - nanos(20_000)] {
            let (mut feed, mut inlet) = input(RATE, BLOCKS);
            feed.start(RATE).unwrap();
            let mut now = begun;
            for _ in 0..pieces {
                now += nanos(256);
                feed.push(&piece, now);
                reads(&mut inlet, now, 256);
            }
            feed.stop();
            // Whatever is left of it is over after some milliseconds.
            reads(&mut inlet, now, 9_600);
            for part in [ROUND / 2, ROUND, ROUND * 3 / 2, ROUND * 2] {
                let near = now + part - nanos(9_600);
                assert_eq!(reads(&mut inlet, near, 19_200), 0, "{pieces} pieces, {part} ns later");
                assert_eq!(inlet.state(near), State::Stopped);
            }
        }
    }
}

#[test]
fn it_comes_back_as_after_a_second() {
    let piece: [Frame; 256] = [[0.5, -0.5]; 256];
    for away in
        [nanos(48_000), ROUND / 2 - nanos(700), ROUND / 2 + nanos(700), ROUND - nanos(700), ROUND, ROUND * 3 / 2]
    {
        let (mut feed, mut inlet) = input(RATE, BLOCKS);
        let mut now = 1_000_000;
        for time in 0..2 {
            feed.start(RATE).unwrap();
            for _ in 0..400 {
                now += nanos(256);
                feed.push(&piece, now);
                reads(&mut inlet, now + 1_000, 256);
            }
            assert_eq!(inlet.state(now), State::Playing, "time {time}, away for {away} ns");
            assert!((inlet.reserve() - inlet.line() as f64).abs() < 2.0, "{} in reserve", inlet.reserve());
            feed.stop();
            reads(&mut inlet, now, 9_600);
            now += away;
        }
        assert_eq!(inlet.stops(), 2);
    }
}
