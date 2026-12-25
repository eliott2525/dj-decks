use crate::{Point, Seen};
use deck_board::{Feel, Micros};

/// At these speeds the brake is measured, in speeds of a record. From the first to the second is the test in Pioneer's
/// service manual.
const LEVELS: [f64; 3] = [3.0, 1.5, 0.5];
/// Seconds in which a record at 33⅓ turns once.
const RECORD: f64 = 1.8;
/// A wheel that runs out by itself never gets faster by more than this. It is the trembling of a measured speed.
const FASTER: f64 = 0.3;

/// The speed of the wheel at each point, measured over [`Feel::over`], in normal speeds. `None`: it wasn't watched for as
/// long as that.
pub fn speeds(points: &[Point], feel: &Feel) -> Vec<Option<f64>> {
    let (mut all, mut first, mut before) = (Vec::with_capacity(points.len()), 0, 0);
    for (i, point) in points.iter().enumerate() {
        if point.fresh {
            (first, before) = (i, i);
        }
        let from = point.at.checked_sub(feel.over()).filter(|from| *from >= points[first].at);
        all.push(from.map(|from| {
            while points[before + 1].at <= from {
                before += 1;
            }
            // When messages were lost, it turned evenly meanwhile, as the player takes it.
            let (a, b) = (points[before], points[before + 1]);
            let part = (from - a.at) as f64 / (b.at - a.at) as f64;
            let then = a.place as f64 + (b.place - a.place) as f64 * part;
            feel.speed(point.place as f64 - then, feel.over())
        }));
    }
    all
}

/// How the wheel ran out by itself after a hand let go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Run {
    /// Its speed at that moment, in normal speeds. The player measures it 2 to 4 ms later. Below 0 is to the left.
    pub speed: f64,
    /// Seconds from 3 times the speed of a record to 1.5 times, whatever [`Feel::turn`] is.
    pub fast: Option<f64>,
    /// Seconds from 1.5 times the speed of a record to half of it.
    pub slow: Option<f64>,
    /// Seconds until it was slower than [`Feel::rest`]. `None`: somebody touched it before, or the recording ended.
    pub stops: Option<f64>,
    /// The way it made, in turns.
    pub turns: f64,
}

/// Follows the wheel from the moment `from`, until it rests, but not further than `until`. `speeds` are those of
/// [`speeds`]. `None`: nobody watched it then.
pub fn run(points: &[Point], speeds: &[Option<f64>], feel: &Feel, from: Micros, until: Micros) -> Option<Run> {
    let begin = points.partition_point(|point| point.at < from);
    let (start, speed) = (points.get(begin)?, (*speeds.get(begin)?)?);
    let mut run = Run { speed, fast: None, slow: None, stops: None, turns: 0.0 };
    // A wheel whose turn holds less music is slower for the player, and as fast for the brake.
    let levels = LEVELS.map(|level| level * feel.turn / RECORD);
    let mut passed = [None; LEVELS.len()];
    // The speed is an average that ends now, so it can still rise for a moment after the hand has left.
    let (settled, mut slowest) = (from + 2 * feel.over(), f64::INFINITY);
    for (i, point) in points.iter().enumerate().skip(begin + 1) {
        let (Some(was), Some(now)) = (speeds[i - 1], speeds[i]) else { break };
        let (was, now) = (was * speed.signum(), now * speed.signum());
        if point.at >= until || point.fresh || now > slowest + FASTER {
            break;
        }
        if point.at >= settled {
            slowest = slowest.min(now);
        }
        let before = points[i - 1].at;
        for (level, passed) in levels.iter().zip(&mut passed) {
            if passed.is_none() && was > *level && now <= *level {
                let part = (was - level) / (was - now);
                *passed = Some((before as f64 + part * (point.at - before) as f64) / 1e6);
            }
        }
        run.turns = (point.place - start.place) as f64 / feel.steps;
        if now <= feel.rest {
            run.stops = Some((point.at - start.at) as f64 / 1e6);
            break;
        }
    }
    let between = |a: Option<f64>, b: Option<f64>| a.zip(b).map(|(a, b)| b - a);
    (run.fast, run.slow) = (between(passed[0], passed[1]), between(passed[1], passed[2]));
    Some(run)
}

/// The wheel turned without a hand on top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Push {
    /// The greatest speed. Below 0 is to the left.
    pub speed: f64,
    pub turns: f64,
}

/// Each time that the wheel turned faster than [`Feel::rest`] without a hand on top. It is over when the wheel is slower
/// than half of that, so that a speed that trembles around it is one push.
pub fn pushes(seen: &Seen, speeds: &[Option<f64>], feel: &Feel) -> Vec<Push> {
    let mut all: Vec<Push> = Vec::new();
    let mut from: Option<i64> = None;
    for (point, speed) in seen.points.iter().zip(speeds) {
        let slowest = if from.is_some() { feel.rest / 2.0 } else { feel.rest };
        let Some(speed) = speed.filter(|speed| !point.hand && speed.abs() > slowest) else {
            from = None;
            continue;
        };
        // One that turns round without a rest is another push.
        let other = all.last().is_some_and(|push| push.speed * speed < 0.0);
        if from.is_none() || other {
            from = Some(point.place);
            all.push(Push { speed, turns: 0.0 });
        }
        if let (Some(push), Some(from)) = (all.last_mut(), from) {
            push.turns = (point.place - from) as f64 / feel.steps;
            push.speed = if speed.abs() > push.speed.abs() { speed } else { push.speed };
        }
    }
    all
}
