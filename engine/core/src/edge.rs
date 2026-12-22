//! How far the edge of the wheel moves the track (rules 84 and 85 of `engine/SPEC.md`).
#![cfg_attr(not(test), expect(dead_code, reason = "the engine begins to use it when steps 3 and 4 are joined"))]

use crate::path::{Path, Step};
use crate::{GONE_MAX, Hand, NUDGE_MAX, Nudge, Wheel};

/// The path of the edge, smoothed like the one of a hand, and cut where it would change the speed by more than
/// [`NUDGE_MAX`]. Places are in seconds of music, and speeds are parts of the normal speed.
#[derive(Debug)]
pub(crate) struct Edge {
    /// Each report goes in as a whole touch of its own, with only the way since the one before. So it counts with its way
    /// and nothing glides after it: the edge has no touch and no release (rule 84).
    path: Path,
    rate: u32,
    /// The next output frame.
    frame: u64,
    /// The number of the last touch that went into `path`.
    touch: u64,
    /// The total of the last report that went in.
    total: f64,
    /// All the way that was more than the limit so far (rule 85).
    lost: f64,
}

impl Edge {
    /// All memory is reserved here.
    pub fn new(rate: u32) -> Edge {
        // `Path` keeps a rate in the same limits.
        Edge { path: Path::new(rate), rate: rate.max(1), frame: 0, touch: 0, total: 0.0, lost: 0.0 }
    }

    /// Takes a report, or gives it back when 1,000 of them wait. One that isn't a number is ignored.
    pub fn push(&mut self, nudge: Nudge) -> Result<(), Nudge> {
        if nudge.gone.is_nan() {
            return Ok(());
        }
        let total = nudge.gone.clamp(-GONE_MAX, GONE_MAX);
        let touch = self.touch + 1;
        // A report without a way counts too: it says that the edge was still there (rule 56).
        let hand = Hand { touch, at: nudge.at, gone: total - self.total, on: false };
        self.path.push(hand).map_err(|_| nudge)?;
        (self.touch, self.total) = (touch, total);
        Ok(())
    }

    /// The device has other times. They count once the edge is at rest.
    pub fn set_wheel(&mut self, wheel: Wheel) {
        self.path.set_wheel(wheel);
    }

    /// Another sound card (rule 26). Reports that wait count at once. The way so far stays.
    pub fn set_rate(&mut self, rate: u32) {
        let moved = self.moved();
        self.path.set_rate(rate);
        self.rate = rate.max(1);
        self.lost = self.path.peek().place - moved;
    }

    /// How far the edge has moved the track by the next output frame, within the limit.
    pub fn moved(&self) -> f64 {
        self.path.peek().place - self.lost
    }

    /// The way and the speed at the next output frame, and goes on to the one after it.
    pub fn next(&mut self) -> Step {
        let now = self.path.next();
        self.frame = self.frame.saturating_add(1);
        let step = Step { place: now.place - self.lost, speed: now.speed.clamp(-NUDGE_MAX, NUDGE_MAX) };
        // The limit is for the way of each frame, so blocks change nothing.
        let way = self.path.peek().place - now.place;
        let most = NUDGE_MAX / f64::from(self.rate);
        self.lost += way - way.clamp(-most, most);
        step
    }

    /// For how many output frames from the next one on the edge surely doesn't move the track. A block without a turn of
    /// the edge costs nothing then.
    pub fn still_for(&self) -> u64 {
        if !self.path.is_resting() {
            return 0;
        }
        self.path.next_report_at().map_or(u64::MAX, |at| at.saturating_sub(self.frame))
    }

    /// Goes on by `frames`, at most [`Edge::still_for`].
    pub fn skip(&mut self, frames: u64) {
        self.path.advance_idle(frames);
        self.frame = self.frame.saturating_add(frames);
    }
}

/// What the deck has taken of the way of the edge, or the ghost. Each counts only what the edge does while it may, and the
/// rest is lost for it (rules 85 and 88).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Taken {
    /// From the times that are over, in seconds of music.
    sum: f64,
    /// Where the edge was when this time began. `None`: it doesn't count now.
    from: Option<f64>,
}

impl Taken {
    /// From now on the edge counts, or doesn't. `moved` is [`Edge::moved`] at this frame.
    pub fn allow(&mut self, may: bool, moved: f64) {
        if may != self.from.is_some() {
            *self = Taken { sum: self.total(moved), from: may.then_some(moved) };
        }
    }

    /// The whole way that counted, at a frame where the edge has moved by `moved`.
    pub fn total(&self, moved: f64) -> f64 {
        self.sum + self.from.map_or(0.0, |from| moved - from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HAND_ROOM;

    const RATE: u32 = 48_000;

    /// An edge that turns by `way` frames of music between two output frames, with a report each millisecond.
    fn turned(way: f64, from: u64, to: u64) -> Edge {
        let mut edge = Edge::new(RATE);
        edge.set_wheel(Wheel::JOG);
        for at in (from..=to).step_by(48) {
            let part = (at - from) as f64 / (to - from) as f64;
            edge.push(Nudge { at, gone: way * part / f64::from(RATE) }).unwrap();
        }
        edge
    }

    /// How far it goes in `frames`, in frames of music, and its fastest speed.
    fn run(edge: &mut Edge, frames: u64) -> (f64, f64) {
        let before = edge.moved();
        let fastest = (0..frames).map(|_| edge.next().speed.abs()).fold(0.0, f64::max);
        ((edge.moved() - before) * f64::from(RATE), fastest)
    }

    #[test]
    fn a_turn_is_a_distance_fast_or_slow() {
        for frames in [1440, 4800, 24_000] {
            let mut edge = Edge::new(RATE);
            edge.set_wheel(Wheel::JOG);
            for at in (0..=frames).step_by(48) {
                edge.push(Nudge { at: 100 + at, gone: at as f64 / frames as f64 * 0.01 }).unwrap();
            }
            let (way, fastest) = run(&mut edge, frames + 2000);
            assert!((way - 480.0).abs() < 1e-6, "{way} in {frames}");
            assert!(fastest <= 480.0 / frames as f64 + 1e-9);
            assert_eq!(edge.still_for(), u64::MAX);
        }
    }

    /// 10 ms of music in 10 ms would be twice the normal speed. Smoothed over 6 ms, the speed of the edge goes up over 288
    /// frames, stays for 192 and goes down over 288. Below one half lies 0.078125 + 0.25 of each side.
    #[test]
    fn more_than_half_the_speed_is_lost() {
        let mut edge = Edge::new(RATE);
        edge.set_wheel(Wheel::JOG);
        for i in 0..=10 {
            edge.push(Nudge { at: 1000 + 48 * i, gone: i as f64 / 1000.0 }).unwrap();
        }
        let (way, fastest) = run(&mut edge, 4000);
        assert!((way - 285.0).abs() < 0.01, "{way}");
        assert_eq!(fastest, NUDGE_MAX);
        // Nothing of it comes later.
        assert_eq!(run(&mut edge, 10_000).0, 0.0);
    }

    #[test]
    fn a_big_leap_moves_it_at_half_the_speed_at_most() {
        let mut edge = Edge::new(RATE);
        edge.set_wheel(Wheel::JOG);
        edge.push(Nudge { at: 100, gone: 3.0 }).unwrap();
        let (way, fastest) = run(&mut edge, 2000);
        assert!(way > 0.0 && way < 0.5 * 400.0 && fastest <= NUDGE_MAX, "{way}");
    }

    #[test]
    fn lost_and_repeated_reports_change_nothing_in_the_end() {
        let way = |keep: fn(u64) -> bool| {
            let mut edge = Edge::new(RATE);
            edge.set_wheel(Wheel::JOG);
            for i in (0..=200).filter(|i| keep(*i)) {
                for _ in 0..1 + i % 3 {
                    edge.push(Nudge { at: 100 + 48 * i, gone: -(i as f64) / 200.0 * 0.02 }).unwrap();
                }
            }
            run(&mut edge, 12_000).0
        };
        assert!((way(|_| true) + 960.0).abs() < 1e-6);
        assert!((way(|i| i % 2 == 0) + 960.0).abs() < 1e-6);
    }

    #[test]
    fn skipping_what_is_still_changes_nothing() {
        let (mut all, mut some) = (turned(300.0, 5000, 9800), turned(300.0, 5000, 9800));
        let mut skipped = 0;
        let mut frame = 0;
        while frame < 20_000 {
            let still = some.still_for().min(64).min(20_000 - frame);
            if still > 0 {
                for _ in 0..still {
                    assert_eq!(all.next(), Step { place: some.moved(), speed: 0.0 });
                }
                some.skip(still);
                (frame, skipped) = (frame + still, skipped + still);
            } else {
                assert_eq!(all.next(), some.next(), "at {frame}");
                frame += 1;
            }
        }
        assert!(skipped > 10_000);
    }

    #[test]
    fn each_takes_only_what_comes_while_it_may() {
        let mut edge = turned(480.0, 3000, 7800);
        run(&mut edge, 2000);
        let (mut deck, mut ghost) = (Taken::default(), Taken::default());
        ghost.allow(true, edge.moved());
        let mut there = [0.0; 2];
        for frame in 2000..12_000 {
            // The deck stops in the middle of the turn, and starts again later.
            deck.allow(!(5000..6000).contains(&frame), edge.moved());
            if frame == 5000 || frame == 6000 {
                there[(frame == 6000) as usize] = edge.moved();
            }
            edge.next();
        }
        let (deck, ghost) = (deck.total(edge.moved()), ghost.total(edge.moved()));
        assert!((ghost - deck - (there[1] - there[0])).abs() < 1e-12);
        assert!((ghost - deck) * f64::from(RATE) > 90.0);
    }

    #[test]
    fn another_card_doesnt_move_the_track() {
        let mut edge = turned(480.0, 3000, 7800);
        run(&mut edge, 5000);
        let before = edge.moved();
        edge.set_rate(44_100);
        assert!((edge.moved() - before).abs() < 1e-12);
        let most = NUDGE_MAX / 44_100.0;
        for _ in 0..5000 {
            let before = edge.moved();
            edge.next();
            assert!((edge.moved() - before).abs() <= most + 1e-12);
        }
        assert!(edge.still_for() > 0);
    }

    #[test]
    fn a_new_device_counts_when_the_edge_is_at_rest() {
        let mut edge = turned(480.0, 100, 4900);
        run(&mut edge, 2000);
        edge.set_wheel(Wheel::TRACKPAD);
        let mut before = edge.moved();
        for _ in 0..8000 {
            edge.next();
            assert!((edge.moved() - before).abs() <= NUDGE_MAX / f64::from(RATE) + 1e-12);
            before = edge.moved();
        }
        edge.push(Nudge { at: 10_100, gone: 960.0 / f64::from(RATE) }).unwrap();
        // It would be over after 7.5 ms with the wheel, and takes 31 ms with the trackpad.
        run(&mut edge, 1000);
        assert_eq!(edge.still_for(), 0);
    }

    #[test]
    fn a_full_queue_gives_the_report_back_and_forgets_nothing() {
        let mut edge = Edge::new(RATE);
        edge.set_wheel(Wheel::JOG);
        for i in 0..HAND_ROOM as u64 {
            edge.push(Nudge { at: 50_000 + 48 * i, gone: 0.0 }).unwrap();
        }
        let late = Nudge { at: 99_000, gone: 0.01 };
        assert_eq!(edge.push(late), Err(late));
        run(&mut edge, 60_000);
        edge.push(late).unwrap();
        // It comes as one report, so most of it is faster than the limit.
        assert!(run(&mut edge, 60_000).0 > 100.0);
    }

    #[test]
    fn numbers_that_make_no_sense_do_no_harm() {
        let mut edge = Edge::new(RATE);
        edge.push(Nudge { at: 10, gone: f64::NAN }).unwrap();
        assert_eq!(edge.still_for(), u64::MAX);
        for (at, gone) in [(100, f64::INFINITY), (5000, f64::NEG_INFINITY), (10_000, 1e300), (15_000, 0.0)] {
            edge.push(Nudge { at, gone }).unwrap();
        }
        let (way, fastest) = run(&mut edge, 30_000);
        assert!(way.is_finite() && fastest <= NUDGE_MAX);
    }
}
