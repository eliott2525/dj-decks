use crate::Micros;
use deck_core::Wheel;
use std::fmt::Write as _;

/// The highest number that the board gives for the slider.
const SLIDER_MAX: f64 = 65_520.0;

/// Every number that only a real wheel, a real slider and a hand can settle. All of them are FIRST VALUES. Nothing was
/// measured yet.
///
/// Speeds count in normal speeds: 1 is the record at the speed of the track, below 0 is backwards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Feel {
    /// Steps of the sensor in one turn of the wheel.
    pub steps: f64,
    /// Seconds of music in one turn with a hand on top. A record at 33⅓ turns once in 1.8 s.
    pub turn: f64,
    /// Seconds of music in one turn at the edge, without a hand on top.
    pub edge: f64,
    /// The wheel must turn by more than this many steps before it counts: the sensor is never quite still.
    pub still: f64,
    /// What the engine must know about the messages of the wheel, in ms (rules 56 and 57 of `engine/SPEC.md`).
    pub gap: f64,
    pub smooth: f64,
    /// A speed is measured over this time, in ms.
    pub over: f64,
    /// A wheel that is let go turns on with the record when its speed is at least this far from that of the deck, and from
    /// standing still. The same as for the drawn wheel.
    pub push: f64,
    /// A wheel that is slower than this stands still.
    pub rest: f64,
    /// The numbers of the slider at both ends and in the middle.
    pub slider_low: f64,
    pub slider_middle: f64,
    pub slider_high: f64,
    /// So far from the middle, on both sides, the tempo is exactly 0.
    pub slider_flat: f64,
    /// The tempo at the ends: 0.1 is 10%. Below 0, the low end is the fast one.
    pub slider_range: f64,
}

impl Default for Feel {
    fn default() -> Feel {
        Feel {
            steps: 16_384.0,
            turn: 1.8,
            edge: 1.8 / 20.0,
            still: 4.0,
            gap: Wheel::JOG.gap,
            smooth: Wheel::JOG.smooth,
            over: 20.0,
            push: 1.5,
            rest: 0.15,
            slider_low: 330.0,
            slider_middle: SLIDER_MAX / 2.0,
            slider_high: SLIDER_MAX - 330.0,
            slider_flat: 330.0,
            slider_range: 0.1,
        }
    }
}

/// The name of each number in the file, and what it can be.
type Line = (&'static str, fn(&mut Feel) -> &mut f64, f64, f64);

const LINES: [Line; 14] = [
    ("steps", |f| &mut f.steps, 1.0, 1e9),
    ("turn", |f| &mut f.turn, 0.01, 60.0),
    ("edge", |f| &mut f.edge, 0.0, 60.0),
    ("still", |f| &mut f.still, 0.0, 10_000.0),
    ("gap", |f| &mut f.gap, 0.5, 50.0),
    ("smooth", |f| &mut f.smooth, 0.0, 50.0),
    ("over", |f| &mut f.over, 2.0, 500.0),
    ("push", |f| &mut f.push, 0.1, 100.0),
    ("rest", |f| &mut f.rest, 0.001, 10.0),
    ("slider-low", |f| &mut f.slider_low, 0.0, SLIDER_MAX),
    ("slider-middle", |f| &mut f.slider_middle, 0.0, SLIDER_MAX),
    ("slider-high", |f| &mut f.slider_high, 0.0, SLIDER_MAX),
    ("slider-flat", |f| &mut f.slider_flat, 0.0, SLIDER_MAX),
    ("slider-range", |f| &mut f.slider_range, -0.16, 0.16),
];

impl Feel {
    /// Seconds of music for this many steps with a hand on top.
    pub fn on_top(&self, steps: f64) -> f64 {
        steps / self.steps * self.turn
    }

    /// Seconds of music for this many steps at the edge.
    pub fn at_the_edge(&self, steps: f64) -> f64 {
        steps / self.steps * self.edge
    }

    /// The speed of a wheel that makes this many steps in this time, in normal speeds.
    pub fn speed(&self, steps: f64, time: Micros) -> f64 {
        if time == 0 { 0.0 } else { self.on_top(steps) / (time as f64 / 1e6) }
    }

    /// The time of [`Feel::over`].
    pub fn over(&self) -> Micros {
        (self.over * 1000.0) as Micros
    }

    pub fn wheel(&self) -> Wheel {
        Wheel { gap: self.gap, smooth: self.smooth }
    }

    /// The tempo when the slider stands here: 0.04 is 4% faster.
    pub fn tempo(&self, place: u16) -> f64 {
        let from_middle = f64::from(place) - self.slider_middle;
        let end = if from_middle < 0.0 { self.slider_low } else { self.slider_high };
        let way = (end - self.slider_middle).abs() - self.slider_flat;
        let part = ((from_middle.abs() - self.slider_flat) / way).clamp(0.0, 1.0);
        // Adding 0 makes 0 out of -0.
        part.copysign(from_middle) * self.slider_range + 0.0
    }

    /// Reads a text file: a name and a number on each line, and `#` in front of a remark. What isn't in it stays as in
    /// [`Feel::default`].
    pub fn read(text: &str) -> Result<Feel, String> {
        let mut feel = Feel::default();
        let mut seen: Vec<&str> = Vec::new();
        for (at, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            let wrong = |why: String| format!("line {}: {why}", at + 1);
            let (name, value) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            let found = LINES.iter().find(|(known, ..)| *known == name);
            let (name, field, low, high) = found.ok_or_else(|| wrong(format!("nothing is called '{name}'")))?;
            if seen.contains(name) {
                return Err(wrong(format!("'{name}' is there twice")));
            }
            seen.push(name);
            let value: Option<f64> = value.trim().parse().ok().filter(|x| (*low..=*high).contains(x));
            *field(&mut feel) = value.ok_or_else(|| wrong(format!("'{name}' is a number from {low} to {high}")))?;
        }
        let (down, up) = (feel.slider_middle - feel.slider_low, feel.slider_high - feel.slider_middle);
        if down <= feel.slider_flat || up <= feel.slider_flat {
            return Err("the slider needs room between its middle and both ends".into());
        }
        Ok(feel)
    }

    /// The same file, with all numbers in it.
    pub fn write(&self) -> String {
        let mut feel = *self;
        let mut out = String::new();
        for (name, field, ..) in LINES {
            let _ = writeln!(out, "{name} {}", field(&mut feel));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_turn_is_a_record_on_top_and_a_twentieth_at_the_edge() {
        let feel = Feel::default();
        assert_eq!(feel.on_top(16_384.0), 1.8);
        // As decided: a quarter turn at the edge is 22 ms.
        assert!((feel.at_the_edge(4_096.0) - 0.0225).abs() < 1e-12);
        // A turn in 1.8 s is normal speed, and backwards is below 0.
        assert!((feel.speed(16_384.0, 1_800_000) - 1.0).abs() < 1e-12);
        assert!((feel.speed(-16_384.0, 900_000) + 2.0).abs() < 1e-12);
        assert_eq!(feel.speed(100.0, 0), 0.0);
    }

    #[test]
    fn the_slider_reaches_both_ends_and_0() {
        let feel = Feel::default();
        for (place, tempo) in [(0, -0.1), (330, -0.1), (32_760, 0.0), (32_430, 0.0), (33_090, 0.0), (65_520, 0.1)] {
            assert_eq!(feel.tempo(place), tempo, "at {place}");
            assert!(feel.tempo(place).is_sign_positive() || tempo < 0.0);
        }
        // It never goes back on the way, and never jumps: not at the edge of the flat part either.
        let all: Vec<f64> = (0..=65_520).step_by(16).map(|place| feel.tempo(place)).collect();
        assert!(all.windows(2).all(|two| (0.0..0.000_06).contains(&(two[1] - two[0]))));
        let round = Feel { slider_range: -0.1, ..feel };
        assert_eq!((round.tempo(0), round.tempo(65_520), round.tempo(32_760)), (0.1, -0.1, 0.0));
    }

    #[test]
    fn the_file_comes_back_as_it_was() {
        let feel = Feel { steps: 4096.0, edge: 0.123, slider_range: -0.08, ..Feel::default() };
        assert_eq!(Feel::read(&feel.write()), Ok(feel));
        assert_eq!(Feel::read(""), Ok(Feel::default()));
        assert_eq!(Feel::read("# nothing\n\n turn  2 # slower\n"), Ok(Feel { turn: 2.0, ..Feel::default() }));
        assert_eq!(feel.write().lines().count(), LINES.len());
    }

    #[test]
    fn a_mistake_in_the_file_says_where_it_is() {
        for (text, part) in [
            ("turn 1.8\nturns 2", "line 2: nothing is called 'turns'"),
            ("turn", "line 1: 'turn' is a number"),
            ("turn 0", "from 0.01 to 60"),
            ("edge NaN", "'edge' is a number"),
            ("push inf", "'push' is a number"),
            ("turn 2\nturn 3", "there twice"),
            ("slider-low 40000", "room between"),
        ] {
            let why = Feel::read(text).expect_err(text);
            assert!(why.contains(part), "{text}: {why}");
        }
    }
}
