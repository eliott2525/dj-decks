//! How far the edge of the wheel moves the track (rules 84 and 85 of `engine/SPEC.md`).

use crate::path::{Path, Step};
use crate::{GONE_MAX, Hand, NUDGE_MAX, Nudge, Wheel};

/// The path of the edge, smoothed like the one of a hand, and cut where it would change the speed by more than
/// [`NUDGE_MAX`]. Places are in seconds of music, and speeds are parts of the normal speed.
#[derive(Debug)]
pub(crate) struct Edge {
    /// Each report goes in as a whole touch of its own, with only the way since the one before. So it counts with its way
    /// and nothing glides after it: the edge has no touch and no release (rule 84).
    path: Path,
    /// Where `path` is at its next frame. Each frame asks for that several times.
    here: Step,
    rate: u32,
    /// The next output frame.
    frame: u64,
    /// The number of the last touch that went into `path`.
    touch: u64,
    /// The total of the last report that went in.
    total: f64,
    /// All the way that was more than the limit so far (rule 85).
    lost: f64,
    /// The way of the next output frame, once somebody has asked for it. `path` is one frame further then.
    ahead: Option<f64>,
}

impl Edge {
    /// All memory is reserved here.
    pub fn new(rate: u32) -> Edge {
        // `Path` keeps a rate in the same limits.
        let path = Path::alone(rate);
        let here = path.peek();
        Edge { path, here, rate: rate.max(1), frame: 0, touch: 0, total: 0.0, lost: 0.0, ahead: None }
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
        self.here = self.path.peek();
    }

    /// Another sound card (rule 26). Reports that wait count at once. The way so far stays.
    pub fn set_rate(&mut self, rate: u32) {
        let moved = self.moved();
        self.path.set_rate(rate);
        self.here = self.path.peek();
        self.rate = rate.max(1);
        self.lost = self.here.place - moved;
    }

    /// How far the edge has moved the track so far, within the limit.
    fn moved(&self) -> f64 {
        self.here.place - self.lost
    }

    /// The speed at the next output frame.
    pub fn speed(&self) -> f64 {
        self.here.speed.clamp(-NUDGE_MAX, NUDGE_MAX)
    }

    /// How far the edge moves the track in the next output frame.
    pub fn way(&mut self) -> f64 {
        if let Some(way) = self.ahead {
            return way;
        }
        let before = self.moved();
        self.next();
        let way = self.moved() - before;
        self.ahead = Some(way);
        way
    }

    /// Goes on by `frames`.
    pub fn go_on(&mut self, frames: u64) {
        let mut left = frames;
        if left > 0 && self.ahead.take().is_some() {
            left -= 1;
        }
        // Bounded by `frames`, and what is still goes by at once.
        while left > 0 {
            let still = self.still_for().min(left);
            if still > 0 {
                self.skip(still);
                left -= still;
            } else {
                self.next();
                left -= 1;
            }
        }
    }

    /// The way and the speed at the next output frame, and goes on to the one after it.
    fn next(&mut self) -> Step {
        if self.path.has_due() {
            self.path.take_due();
            self.here = self.path.peek();
        }
        let now = self.here;
        self.path.step_on();
        self.here = self.path.peek();
        self.frame = self.frame.saturating_add(1);
        let step = Step { place: now.place - self.lost, speed: now.speed.clamp(-NUDGE_MAX, NUDGE_MAX) };
        // The limit is for the way of each frame, so blocks change nothing.
        let way = self.here.place - now.place;
        let most = NUDGE_MAX / f64::from(self.rate);
        self.lost += way - way.clamp(-most, most);
        step
    }

    /// For how many output frames from the next one on the edge surely doesn't move the track. A block without a turn of
    /// the edge costs nothing then.
    pub fn still_for(&self) -> u64 {
        if self.ahead.is_some() || !self.path.is_resting() {
            return 0;
        }
        self.path.next_report_at().map_or(u64::MAX, |at| at.saturating_sub(self.frame))
    }

    /// Goes on by `frames`, at most [`Edge::still_for`].
    fn skip(&mut self, frames: u64) {
        self.path.advance_idle(frames);
        self.here = self.path.peek();
        self.frame = self.frame.saturating_add(frames);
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

    /// A wheel can ask for no smoothing at all, or for less than one frame of it.
    #[test]
    fn a_turn_is_a_distance_also_without_smoothing() {
        for smooth in [0.0, 0.001, 0.01, 0.0208, 0.021, 0.05] {
            for step in [1, 7, 48, 100] {
                let mut edge = Edge::new(RATE);
                edge.set_wheel(Wheel { gap: 1.5, smooth });
                for at in (0..=4800).step_by(step) {
                    edge.push(Nudge { at: 100 + at as u64, gone: (at as f64 / 700.0).sin() * 0.005 }).unwrap();
                    run(&mut edge, step as u64);
                }
                run(&mut edge, 3000);
                let asked = ((4800 / step * step) as f64 / 700.0).sin() * 240.0;
                let way = edge.moved() * f64::from(RATE);
                assert!((way - asked).abs() < 1e-6, "{way} and not {asked}, {smooth} ms, every {step} frames");
            }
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
    fn the_way_of_each_frame_adds_up_to_the_whole_way() {
        let (mut all, mut some) = (turned(480.0, 3000, 7800), turned(480.0, 3000, 7800));
        let whole = run(&mut all, 12_000).0;
        let (mut sum, mut frame) = (0.0, 0);
        while frame < 12_000 {
            let still = some.still_for().min(12_000 - frame);
            if still == 0 {
                sum += some.way();
                assert_eq!((some.still_for(), some.way()), (0, some.way()), "asking twice changes nothing");
            }
            some.go_on(still.max(1));
            frame += still.max(1);
        }
        assert!((sum * f64::from(RATE) - whole).abs() < 1e-9 && (whole - 480.0).abs() < 1e-6);
        // Whoever doesn't ask loses it.
        let mut other = turned(480.0, 3000, 7800);
        other.go_on(12_000);
        assert_eq!((other.moved(), other.way()), (all.moved(), 0.0));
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
