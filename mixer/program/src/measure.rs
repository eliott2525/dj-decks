//! Finds out where the ends and the middle of each real knob are, by asking for one movement after the other. The result is
//! the text that [`mixer_panel::Marks`] reads.
//!
//! No data sheet says how far a click is from the electrical middle, or where exactly a track ends. So each knob is measured.
//! A click is asked for from both sides, because a knob can rest in it a little to the left or to the right. What a mark is
//! made of is rule 121 of `mixer/SPEC.md`, and [`Mark::seen`] does it.

use board_message::mixer::{KNOBS, Knob, PLACES};
use mixer_live::Nanos;
use mixer_panel::{Mark, Marks, name};
use std::fmt::Write as _;

/// An end that is further away than this from the end of the numbers is worth a sentence: 5%.
const FAR: u16 = 205;
/// The same for a click beside the middle.
const BESIDE: u16 = 205;
/// A knob that went less far than this didn't move.
const MOVED: u16 = 400;
/// At rest, a place that goes to and fro by more than this trembles: 0.3%. The board leaves out what is less than its own step.
const TREMBLES: u16 = 12;
/// What counts as at rest: this long before the person says that it is done.
const REST: Nanos = 300_000_000;
/// Whoever said "done" while the knob went further than this in that time was too early, or the knob has a loose wire. An end
/// that a knob springs back from by more than this isn't one: 1.5%.
const STILL: u16 = 60;

/// One movement that is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Left,
    /// Only a knob with a click has it.
    Click,
    Right,
    /// The click once more, from the other side.
    Back,
}

/// What happened when a person said that a movement is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Done {
    /// The next movement of the same knob.
    Next,
    /// It hasn't come to rest, for this reason. The same movement is asked for once more.
    Moves(String),
    /// This knob is measured. What a person should know about it.
    Knob(Vec<String>),
    /// Its numbers can't be used, for this reason. It is asked for once more.
    Again(String),
}

/// How far a knob went since the step began, and where it is.
#[derive(Debug, Clone, Copy)]
struct Seen {
    lowest: u16,
    highest: u16,
    last: u16,
}

impl Seen {
    fn from(place: u16) -> Seen {
        Seen { lowest: place, highest: place, last: place }
    }

    fn sees(&mut self, place: u16) {
        (self.lowest, self.highest, self.last) = (self.lowest.min(place), self.highest.max(place), place);
    }

    /// The outermost place that was seen, on the side where the knob is now, and of the places at rest the innermost one.
    fn end(self, rest: Seen) -> (u16, u16) {
        if self.last <= PLACES / 2 { (self.lowest, rest.highest) } else { (self.highest, rest.lowest) }
    }

    fn way(self) -> u16 {
        self.highest - self.lowest
    }
}

#[derive(Debug)]
pub struct Measure {
    /// The number of the knob that is asked for now.
    at: usize,
    step: Step,
    seen: [Option<Seen>; KNOBS],
    /// How far each one went since the first step of this knob.
    whole: [Option<Seen>; KNOBS],
    /// The last places of this knob, and when they were told.
    rest: Vec<(Nanos, u16)>,
    trembles: u16,
    /// Where it stood at rest at each of the steps so far.
    left: u16,
    right: u16,
    clicks: Vec<u16>,
    lines: Vec<String>,
}

fn has_click(knob: Knob) -> bool {
    Marks::default().of(knob).is_some_and(|mark| mark.middle.is_some())
}

fn percent(places: u16) -> f64 {
    f64::from(places) * 100.0 / f64::from(PLACES)
}

impl Default for Measure {
    fn default() -> Self {
        Self::new()
    }
}

impl Measure {
    pub fn new() -> Measure {
        Measure {
            at: 0,
            step: Step::Left,
            seen: [None; KNOBS],
            whole: [None; KNOBS],
            rest: Vec::new(),
            trembles: 0,
            left: 0,
            right: 0,
            clicks: Vec::new(),
            lines: Vec::new(),
        }
    }

    /// The knob that is asked for now, and what to do with it. Nothing when all are done.
    pub fn asks(&self) -> Option<(Knob, Step)> {
        Knob::ALL.get(self.at).map(|knob| (*knob, self.step))
    }

    /// The same as a sentence.
    pub fn sentence(&self) -> Option<String> {
        let (knob, step) = self.asks()?;
        let slider = matches!(knob, Knob::SliderA | Knob::SliderB);
        let to = match (step, slider) {
            (Step::Left, false) => "all the way to the left",
            (Step::Left, true) => "all the way down",
            (Step::Click, _) => "to its click in the middle",
            (Step::Back, _) => "back to its click in the middle",
            (Step::Right, false) => "all the way to the right",
            (Step::Right, true) => "all the way up",
        };
        let does = if slider { "Move" } else { "Turn" };
        Some(format!("{} of {KNOBS}. {does} {} {to}, and let go.", self.at + 1, name(knob)))
    }

    /// A knob stands here. Every knob has to be told once at the start, and then each time that it moves.
    pub fn place(&mut self, knob: Knob, place: u16, now: Nanos) {
        let at = usize::from(knob.number());
        for all in [&mut self.seen, &mut self.whole] {
            if let Some(seen) = all.get_mut(at) {
                seen.get_or_insert(Seen::from(place)).sees(place);
            }
        }
        if at == self.at {
            self.rest.push((now, place));
            // The newest one of before that time says where it stood then.
            let old = self.rest.partition_point(|(when, _)| *when + REST < now);
            self.rest.drain(..old.saturating_sub(1));
        }
    }

    /// Whether every knob has said where it stands.
    pub fn is_ready(&self) -> bool {
        self.seen.iter().all(Option::is_some)
    }

    /// From here on, only new movements count.
    fn begin(&mut self, step: Step) {
        self.step = step;
        for seen in self.seen.iter_mut().flatten() {
            *seen = Seen::from(seen.last);
        }
        if step == Step::Left {
            self.whole = self.seen;
            self.trembles = 0;
            self.clicks.clear();
        }
    }

    /// The person says that it is there.
    pub fn done(&mut self, now: Nanos) -> Done {
        let Some((knob, step)) = self.asks() else { return Done::Knob(Vec::new()) };
        let (Some(seen), Some(whole)) = (self.of(&self.seen), self.of(&self.whole)) else {
            return Done::Again("The board hasn't said yet where the knobs stand.".into());
        };
        let old = self.rest.partition_point(|(when, _)| *when + REST < now).saturating_sub(1);
        let mut rest = Seen::from(seen.last);
        self.rest.iter().skip(old).for_each(|(_, place)| rest.sees(*place));
        if rest.way() > STILL {
            self.begin(step);
            return Done::Moves(format!(
                "{} still went to and fro by {} places. Let go, wait a second, and press Enter again. If no hand is on it, look \
                 for a loose wire.",
                name(knob),
                rest.way()
            ));
        }
        self.trembles = self.trembles.max(rest.way());
        let next = match step {
            Step::Click | Step::Back => {
                self.clicks.extend([rest.lowest, rest.highest]);
                (step == Step::Click).then_some(Step::Right)
            }
            Step::Left | Step::Right => {
                let (outermost, inside) = seen.end(rest);
                if outermost.abs_diff(inside) > STILL {
                    // Only once. A knob that jumped for a moment must not be asked for ever.
                    self.begin(step);
                    return Done::Moves(format!(
                        "{} came back from that end by {:.1}%. Go there once more and let go of it. If it does the same \
                         again, press Enter again: then this place is its end.",
                        name(knob),
                        percent(outermost.abs_diff(inside))
                    ));
                }
                if step == Step::Left {
                    self.left = inside;
                    Some(if has_click(knob) { Step::Click } else { Step::Right })
                } else {
                    self.right = inside;
                    has_click(knob).then_some(Step::Back)
                }
            }
        };
        if let Some(next) = next {
            self.begin(next);
            return Done::Next;
        }
        let result = self.knob(knob, whole);
        match &result {
            Done::Knob(_) => self.next(),
            _ => self.begin(Step::Left),
        }
        result
    }

    /// This knob once more, from its first movement.
    pub fn again(&mut self) {
        self.begin(Step::Left);
    }

    /// This knob isn't measured. The mixer takes it for a perfect one.
    pub fn skip(&mut self) {
        if let Some((knob, _)) = self.asks() {
            self.lines.push(format!("# {knob:?} wasn't measured"));
            self.next();
        }
    }

    /// The file for the mixer.
    pub fn text(&self) -> String {
        let mut text =
            String::from("# The left end, the click and the right end of each knob, from 0 to 4095. By deck-knobs.\n");
        for line in &self.lines {
            let _ = writeln!(text, "{line}");
        }
        text
    }

    fn next(&mut self) {
        self.at += 1;
        self.rest.clear();
        // The next knob hasn't moved yet, and where it rests is already known.
        if let Some(seen) = self.of(&self.seen) {
            self.rest.push((0, seen.last));
        }
        self.begin(Step::Left);
    }

    fn of(&self, all: &[Option<Seen>; KNOBS]) -> Option<Seen> {
        all.get(self.at).copied().flatten()
    }

    /// All movements of one knob are done.
    fn knob(&mut self, knob: Knob, whole: Seen) -> Done {
        let (left, right, called) = (self.left, self.right, name(knob));
        if whole.way() < MOVED {
            // Perhaps the wire of another one is in its place.
            let others = Knob::ALL.into_iter().zip(self.whole).filter(|(other, _)| *other != knob);
            let most = others.filter_map(|(other, seen)| Some((seen?.way(), other))).max_by_key(|(way, _)| *way);
            return Done::Again(match most {
                Some((way, other)) if way >= MOVED => {
                    format!("{called} didn't move, but {} did. Are their wires in each other's place?", name(other))
                }
                _ => format!("{called} didn't move. Is one of its wires loose?"),
            });
        }
        if left.abs_diff(right) < MOVED {
            return Done::Again(format!("{called} had nearly the same place at both ends: {left} and {right}."));
        }
        let clicks = self.clicks.iter().min().zip(self.clicks.iter().max());
        let Some(mark) = Mark::seen(&[left], &self.clicks, &[right]) else {
            let (one, other) = clicks.map_or((0, 0), |(one, other)| (*one, *other));
            return Done::Again(if other - one > STILL {
                format!("The click of {called} was at {one} and then at {other}. Did it really rest in the click?")
            } else {
                format!("The click of {called} isn't between its ends: {left}, {one}, {right}.")
            });
        };
        let click = mark.middle.map_or(String::new(), |click| format!(" {click}"));
        let line = format!("{knob:?} {}{click} {}", mark.left, mark.right);
        let mut remarks = Vec::new();
        if left > right {
            remarks.push(format!(
                "{called} counts the wrong way round: its two outer wires are changed over. The file makes up for it."
            ));
        }
        for (side, place) in [("first", left), ("second", right)] {
            let away = place.min(PLACES - place);
            if away > FAR {
                remarks.push(format!(
                    "{called} stops {:.1}% before its {side} end. The file makes up for it, but look at its wires.",
                    percent(away)
                ));
            }
        }
        if let Some(click) = mark.middle {
            let away = (click - f64::from(PLACES) / 2.0).abs();
            if away > f64::from(BESIDE) {
                let away = away * 100.0 / f64::from(PLACES);
                remarks
                    .push(format!("The click of {called} is {away:.1}% beside the middle. The file makes up for it."));
            }
        }
        if self.trembles > TREMBLES {
            remarks.push(format!(
                "{called} went to and fro by {} places at rest. If no hand was on it, it trembles.",
                self.trembles
            ));
        }
        self.lines.push(line);
        Done::Knob(remarks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Nanos = 1_000_000;

    /// A person at a panel. `real` says which place the board tells when a knob is turned so far, from 0 to 1.
    struct Person<F> {
        measure: Measure,
        now: Nanos,
        real: F,
    }

    impl<F: Fn(Knob, f64) -> (Knob, u16)> Person<F> {
        fn new(real: F) -> Self {
            let mut person = Person { measure: Measure::new(), now: 0, real };
            Knob::ALL.into_iter().for_each(|knob| person.turn(knob, 0.3));
            assert!(person.measure.is_ready());
            person
        }

        fn turn(&mut self, knob: Knob, to: f64) {
            self.now += 20 * MS;
            let (told, place) = (self.real)(knob, to);
            self.measure.place(told, place, self.now);
        }

        /// Does what is asked, as a hand does: on many places on the way there.
        fn does(&mut self) -> Done {
            let (knob, step) = self.measure.asks().unwrap();
            let (from, to) = match step {
                Step::Left => (0.3, 0.0),
                Step::Click => (0.0, 0.5),
                Step::Right => (0.0, 1.0),
                Step::Back => (1.0, 0.5),
            };
            for i in 0..=20 {
                self.turn(knob, from + (to - from) * f64::from(i) / 20.0);
            }
            self.now += 1000 * MS;
            self.measure.done(self.now)
        }

        /// The whole knob.
        fn knob(&mut self) -> Done {
            loop {
                match self.does() {
                    Done::Next => {}
                    other => return other,
                }
            }
        }
    }

    fn straight(knob: Knob, to: f64) -> (Knob, u16) {
        (knob, (f64::from(PLACES) * to).round() as u16)
    }

    #[test]
    fn good_knobs_give_a_file_that_the_mixer_reads() {
        // A real one: it stops a bit before both ends, and its click is a bit beside the middle.
        let mut person = Person::new(|knob, to| {
            let place = 40.0 + 4_000.0 * to + if to == 0.5 { 60.0 } else { 0.0 };
            (knob, place as u16)
        });
        for _ in Knob::ALL {
            assert_eq!(person.knob(), Done::Knob(vec![]));
        }
        assert_eq!((person.measure.asks(), person.measure.sentence()), (None, None));
        let marks = Marks::read(&person.measure.text()).unwrap();
        for knob in Knob::ALL {
            let mark = marks.of(knob).unwrap();
            assert_eq!((mark.left, mark.right), (60.0, 4_020.0), "{knob:?}");
            assert_eq!(mark.middle, has_click(knob).then_some(2_100.0));
            assert_eq!(marks.value(knob, 41), if has_click(knob) { -1.0 } else { 0.0 }, "it reaches its end");
            assert_eq!(marks.value(knob, 4_039), 1.0);
        }
    }

    #[test]
    fn what_is_wrong_is_said_and_the_file_makes_up_for_it() {
        let mut person = Person::new(|knob, to| match knob {
            Knob::GainA => straight(knob, 1.0 - to),
            Knob::HighA => straight(knob, 0.08 + 0.92 * to),
            Knob::MidA => straight(knob, if to == 0.5 { 0.57 } else { to }),
            _ => straight(knob, to),
        });
        for part in ["the wrong way round", "stops 8.0% before its first end", "is 7.0% beside the middle"] {
            let Done::Knob(remarks) = person.knob() else { panic!("{part}") };
            assert!(remarks.len() == 1 && remarks[0].contains(part), "{remarks:?}");
        }
        // This one never rests.
        for step in [0.0, 0.5, 1.0, 0.5] {
            person.turn(Knob::LowA, step);
            for i in 0..40 {
                person.turn(Knob::LowA, (step + if i % 2 == 0 { 0.0 } else { 0.005 }).min(0.999));
            }
            let done = person.measure.done(person.now);
            if let Done::Knob(remarks) = done {
                assert!(remarks[0].contains("to and fro by 20 places"), "{remarks:?}");
            }
        }
        assert_eq!(person.measure.asks(), Some((Knob::FilterA, Step::Left)));
        let marks = Marks::read(&person.measure.text()).unwrap();
        assert_eq!([4_095, 2_047, 0].map(|place| marks.value(Knob::GainA, place).round()), [-1.0, 0.0, 1.0]);
        assert_eq!(marks.value(Knob::HighA, 330), -1.0);
    }

    #[test]
    fn a_knob_that_gives_no_numbers_is_asked_for_again() {
        // The first one is dead, and the next two have each other's wires.
        let mut person = Person::new(|knob, to| match knob {
            Knob::GainA => (knob, 1_000),
            Knob::HighA => straight(Knob::MidA, to),
            Knob::MidA => straight(Knob::HighA, to),
            Knob::LowA => straight(knob, [0.0, to][usize::from(to != 0.5)]),
            _ => straight(knob, to),
        });
        assert_eq!(person.knob(), Done::Again("Gain A didn't move. Is one of its wires loose?".into()));
        assert_eq!(person.measure.asks(), Some((Knob::GainA, Step::Left)), "from the start");
        person.measure.skip();
        let Done::Again(why) = person.knob() else { panic!() };
        assert_eq!(why, "High A didn't move, but Mid A did. Are their wires in each other's place?");
        person.measure.skip();
        person.measure.skip();
        let Done::Again(why) = person.knob() else { panic!() };
        assert!(why.contains("The click of Low A isn't between its ends"), "{why}");
        person.measure.skip();
        assert_eq!(person.knob(), Done::Knob(vec![]));
        let text = person.measure.text();
        assert!(text.contains("# GainA wasn't measured\n") && text.contains("\nFilterA 20 "), "{text}");
        assert!(Marks::read(&text).is_ok());
    }

    #[test]
    fn whoever_presses_enter_too_early_is_asked_again() {
        let mut person = Person::new(straight);
        for i in 0..=20 {
            person.turn(Knob::GainA, 0.3 - 0.015 * f64::from(i));
        }
        let Done::Moves(why) = person.measure.done(person.now) else { panic!() };
        assert!(why.contains("still went to and fro by"), "{why}");
        assert_eq!(person.measure.asks(), Some((Knob::GainA, Step::Left)), "the same movement again");
        // It was at the end, and the hand took it back a bit.
        person.turn(Knob::GainA, 0.03);
        person.now += 1000 * MS;
        let Done::Moves(why) = person.measure.done(person.now) else { panic!() };
        assert!(why.contains("came back from that end by 3.0%"), "{why}");
        // Whoever says it again is believed.
        let mut other = Person::new(straight);
        for to in [0.0, 0.03] {
            other.turn(Knob::GainA, to);
        }
        other.now += 1000 * MS;
        assert!(matches!(other.measure.done(other.now), Done::Moves(_)));
        assert_eq!(other.measure.done(other.now), Done::Next);
        assert_eq!(person.does(), Done::Next);
        // The click was missed the second time: 2% beside the first.
        assert_eq!((person.does(), person.does()), (Done::Next, Done::Next));
        person.turn(Knob::GainA, 0.52);
        person.now += 1000 * MS;
        let Done::Again(why) = person.measure.done(person.now) else { panic!() };
        assert!(why.contains("was at 2048 and then at 2129"), "{why}");
        assert_eq!(person.knob(), Done::Knob(vec![]));
        assert!(person.measure.text().ends_with("\nGainA 20 2048 4075\n"), "{}", person.measure.text());
    }

    #[test]
    fn it_asks_in_plain_words() {
        let mut measure = Measure::new();
        assert_eq!(measure.sentence().unwrap(), "1 of 16. Turn Gain A all the way to the left, and let go.");
        assert!(matches!(measure.done(0), Done::Again(_)), "nothing is known yet");
        (0..5).for_each(|_| measure.skip());
        assert_eq!(measure.sentence().unwrap(), "6 of 16. Move slider A all the way down, and let go.");
    }
}
