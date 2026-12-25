//! Which place of a real knob is its left end, its middle and its right end.

use board_message::mixer::{KNOBS, Knob, PLACES};
use std::fmt::Write as _;

/// The places of one knob or slider, from 0 to 4,095. The left end may be the higher number, when its two outer wires are
/// changed over.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub left: f64,
    /// Only for a knob with a click in the middle.
    pub middle: Option<f64>,
    pub right: f64,
}

/// One [`Mark`] for each knob. Without a file, every knob is perfect, except that what closes a way closes [`EARLY`].
#[derive(Debug, Clone, PartialEq)]
pub struct Marks([Mark; KNOBS]);

/// Two marks of a knob are at least this far apart: a tenth of the way.
const APART: f64 = 400.0;

const END: f64 = PLACES as f64;

/// So far above its bottom, a slider or a volume that nobody has measured is closed: 5% of the way. The data sheet of a usual
/// one (Bourns PTA and PTV09) allows 500 ohms at the end, which is up to 4.9% of the way. At -56 dB, such a slider would still
/// play when it is closed.
const EARLY: f64 = 205.0;

/// What is added to the ends that were seen, so that the next time also reaches them: half a percent.
const SPARE: f64 = 20.0;
/// The click in the middle may move by so much from one time to the next. The mixer takes 2% of a perfect way for the middle.
const LOOSE: f64 = 60.0;

pub(crate) fn has_middle(knob: Knob) -> bool {
    use Knob::*;
    matches!(knob, GainA | HighA | MidA | LowA | FilterA | GainB | HighB | MidB | LowB | FilterB)
}

impl Default for Marks {
    fn default() -> Self {
        use Knob::{Main, Phones, SliderA, SliderB};
        let mark = |knob| Mark {
            left: if matches!(knob, SliderA | SliderB | Main | Phones) { EARLY } else { 0.0 },
            middle: has_middle(knob).then_some(END / 2.0),
            right: END,
        };
        Self(Knob::ALL.map(mark))
    }
}

impl Mark {
    /// From -1 over 0 to 1 for a knob with a middle, from 0 to 1 for one without. Each half is spread evenly.
    fn value(&self, place: f64) -> f64 {
        let part = |from: f64, to: f64| ((place - from) / (to - from)).clamp(0.0, 1.0);
        match self.middle {
            Some(middle) => part(middle, self.right) - part(middle, self.left),
            None => part(self.left, self.right),
        }
    }

    /// From what the board said while the knob stood at its left end, in its click and at its right end, each a few times. A
    /// knob without a click has no places in the middle. Nothing when they don't fit a knob: the ends too close to each other,
    /// or a click that is somewhere else each time.
    pub fn seen(left: &[u16], middle: &[u16], right: &[u16]) -> Option<Self> {
        let ends = |places: &[u16]| Some((f64::from(*places.iter().min()?), f64::from(*places.iter().max()?)));
        let ((a, b), (c, d)) = (ends(left)?, ends(right)?);
        let click = ends(middle);
        if click.is_some_and(|(from, to)| to - from > LOOSE) {
            return None;
        }
        // The innermost place that was seen at each end, and a little more.
        let (left, right) = if b < c { (b + SPARE, c - SPARE) } else { (a - SPARE, d + SPARE) };
        let mark = Mark { left, middle: click.map(|(from, to)| (from + to) / 2.0), right };
        mark.is_possible().then_some(mark)
    }

    fn is_possible(&self) -> bool {
        let numbers = [Some(self.left), self.middle, Some(self.right)];
        let way = if self.left < self.right { 1.0 } else { -1.0 };
        let mut last = None;
        numbers.into_iter().flatten().all(|n| {
            let far = last.replace(n).is_none_or(|last| (n - last) * way >= APART);
            far && (0.0..=END).contains(&n)
        })
    }
}

impl Marks {
    /// The number for the mixer's control when the knob stands here.
    pub fn value(&self, knob: Knob, place: u16) -> f64 {
        self.0.get(usize::from(knob.number())).map_or(0.0, |mark| mark.value(place.into()))
    }

    pub fn of(&self, knob: Knob) -> Option<Mark> {
        self.0.get(usize::from(knob.number())).copied()
    }

    /// Reads a text file. Each line has the name of a knob and its places: `HighA 12 2101 4080` for one with a click in the
    /// middle, `SliderA 9 4088` for the others. `#` starts a remark. A knob that isn't in it is perfect.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut marks = Self::default();
        let mut seen = [false; KNOBS];
        for (at, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or_default();
            let mut words = line.split_whitespace();
            let Some(name) = words.next() else { continue };
            let wrong = |why: String| format!("line {}: {why}", at + 1);
            let found = Knob::ALL.into_iter().zip(&mut marks.0).zip(&mut seen);
            let ((knob, mark), seen) = found
                .into_iter()
                .find(|((knob, _), _)| format!("{knob:?}") == name)
                .ok_or_else(|| wrong(format!("there is no knob '{name}'")))?;
            if std::mem::replace(seen, true) {
                return Err(wrong(format!("'{name}' is there twice")));
            }
            let numbers: Option<Vec<f64>> = words.map(|word| word.parse().ok()).collect();
            let new = match numbers.as_deref() {
                Some(&[left, middle, right]) if has_middle(knob) => Mark { left, middle: Some(middle), right },
                Some(&[left, right]) if !has_middle(knob) => Mark { left, middle: None, right },
                _ if has_middle(knob) => {
                    return Err(wrong(format!("'{name}' needs its left end, middle and right end")));
                }
                _ => return Err(wrong(format!("'{name}' needs its two ends"))),
            };
            if !new.is_possible() {
                return Err(wrong(format!(
                    "the places of '{name}' go from 0 to {END}, one way, at least {APART} apart"
                )));
            }
            *mark = new;
        }
        Ok(marks)
    }

    /// The same file, with every knob in it.
    pub fn write(&self) -> String {
        let mut out = String::new();
        for (knob, mark) in Knob::ALL.into_iter().zip(&self.0) {
            let middle = mark.middle.map_or(String::new(), |middle| format!(" {middle}"));
            let _ = writeln!(out, "{knob:?} {}{middle} {}", mark.left, mark.right);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_perfect_knob_reaches_its_ends_and_its_middle() {
        let marks = Marks::default();
        for knob in Knob::ALL {
            let low = if has_middle(knob) { -1.0 } else { 0.0 };
            assert_eq!((marks.value(knob, 0), marks.value(knob, PLACES)), (low, 1.0), "{knob:?}");
            // A number that the board can't send does nothing worse than the end.
            assert_eq!(marks.value(knob, u16::MAX), 1.0);
            let all: Vec<f64> = (0..=PLACES).map(|place| marks.value(knob, place)).collect();
            assert!(all.windows(2).all(|two| two[0] <= two[1] && two[1] - two[0] < 0.000_5));
        }
        // What closes a way is closed a little early, because a real slider may not get to 0.
        for (knob, first) in [(Knob::SliderA, 206), (Knob::Main, 206), (Knob::Blend, 1), (Knob::Amount, 1)] {
            assert_eq!((marks.value(knob, first - 1), marks.value(knob, first) > 0.0), (0.0, true), "{knob:?}");
        }
        // The two places next to the middle are within the 0.02 of rule 2.
        assert!(marks.value(Knob::HighA, 2047).abs() < 0.000_3 && marks.value(Knob::HighA, 2048).abs() < 0.000_3);
    }

    #[test]
    fn a_real_knob_reaches_them_too() {
        let marks = Marks::read("HighA 12 2201 4080 # the click is off by 4%\nSliderB 4090 7\n").unwrap();
        let value = |place| marks.value(Knob::HighA, place);
        assert_eq!([0, 12, 2201, 4080, 4095].map(value), [-1.0, -1.0, 0.0, 1.0, 1.0]);
        assert!((value(1106) + 0.5).abs() < 0.001 && (value(3140) - 0.5).abs() < 0.001);
        // Its outer wires are changed over.
        assert_eq!([4095, 4090, 7, 0].map(|place| marks.value(Knob::SliderB, place)), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(marks.value(Knob::MidA, 0), -1.0, "the others stay as they were");
        let round = Marks::read("LowA 4000 2000 5").unwrap();
        assert_eq!([4000, 2000, 5].map(|place| round.value(Knob::LowA, place)), [-1.0, 0.0, 1.0]);
    }

    #[test]
    fn a_mark_comes_from_what_was_seen() {
        let mark = Mark::seen(&[3, 201, 40], &[2_130, 2_160], &[4_095, 4_050]).unwrap();
        assert_eq!(mark, Mark { left: 221.0, middle: Some(2_145.0), right: 4_030.0 });
        // Every place that was seen counts as what it was.
        for (places, value) in [([3, 201], -1.0), ([4_095, 4_050], 1.0)] {
            assert!(places.iter().all(|place| mark.value(f64::from(*place)) == value));
        }
        assert!([2_130, 2_160].iter().all(|place| mark.value(f64::from(*place)).abs() < 0.02));
        let turned = Mark::seen(&[4_090], &[], &[12, 7]).unwrap();
        assert_eq!(turned, Mark { left: 4_070.0, middle: None, right: 32.0 });
        assert_eq!(Mark::seen(&[0], &[2_000, 2_100], &[4_095]), None, "a click that is somewhere else each time");
        assert_eq!(Mark::seen(&[0], &[], &[300]), None, "a hand that never moved it");
        assert_eq!(Mark::seen(&[0], &[4_000], &[4_095]), None);
        assert_eq!(Mark::seen(&[], &[], &[4_095]), None);
    }

    #[test]
    fn the_file_comes_back_as_it_was() {
        let marks = Marks::read("HighA 12 2201.5 4080\nMain 30 4000").unwrap();
        assert_eq!(Marks::read(&marks.write()), Ok(marks.clone()));
        assert_eq!(Marks::read("# nothing\n\n"), Ok(Marks::default()));
        assert_eq!(marks.write().lines().count(), KNOBS);
    }

    #[test]
    fn a_mistake_in_the_file_says_where_it_is() {
        for (text, part) in [
            ("HighA 0 2000 4095\nTreble 0 1 2", "line 2: there is no knob 'Treble'"),
            ("HighA 0 4095", "line 1: 'HighA' needs its left end, middle and right end"),
            ("Main 0 2000 4095", "'Main' needs its two ends"),
            ("Main 0 x", "'Main' needs its two ends"),
            ("Main 0 NaN", "from 0 to 4095"),
            ("Main 0 4096", "from 0 to 4095"),
            ("Main 100 300", "at least 400 apart"),
            ("HighA 0 200 4095", "at least 400 apart"),
            ("HighA 0 4000 2000", "one way"),
            ("Main 0 4095\nMain 0 4095", "line 2: 'Main' is there twice"),
        ] {
            let why = Marks::read(text).expect_err(text);
            assert!(why.contains(part), "{text}: {why}");
        }
    }
}
