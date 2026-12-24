use crate::{PAUSED, PLAYS, Run, Seen, Watch, pushes, run, speeds};
use board_tapes::Line;
use deck_board::{Feel, Micros};
use std::fmt;

/// The wheel of the proposal, in mm across.
const WHEEL: f64 = 190.0;
/// A strip of tape at a mark can be this many degrees off. At the edge of the wheel, that is 3.3 mm.
const LINED_UP: f64 = 2.0;
/// A touch, or a pause between two touches, that is shorter than this many ms is no hand. The touch flickers.
const FLICKER: f64 = 50.0;
/// More steps than this in a minute are no trembling: the wheel creeps. In less than a minute, as many are allowed.
const CREEPS: f64 = 4.0;
/// A rest of fewer seconds than this says little about a wheel that creeps.
const SHORT: f64 = 30.0;
/// Seconds from 3 times the normal speed to 1.5 times, on a CDJ-2000NXS2 with its knob at maximum.
const CDJ: f64 = 0.17;

/// What a hand does with the wheel, so that there is something to measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// Whatever you like.
    Look,
    /// Nobody touches it.
    Rest,
    /// So many whole turns to the right.
    Turns(u32),
    /// So many to the right, and as many back.
    Back(u32),
    /// A hand comes down on the top and leaves again, so many times.
    Touch(u32),
    /// So many pushes at the edge.
    Edge(u32),
    /// So many throws.
    Throw(u32),
}

impl Check {
    /// Those of the worksheet, in their order.
    pub const ALL: [Check; 6] =
        [Check::Rest, Check::Turns(1), Check::Back(10), Check::Touch(10), Check::Edge(10), Check::Throw(10)];

    /// Without a number, it is the one of the worksheet.
    pub fn read(name: &str, number: Option<u32>) -> Option<Check> {
        Some(match name {
            "look" => Check::Look,
            "rest" => Check::Rest,
            "turns" => Check::Turns(number.unwrap_or(1)),
            "back" => Check::Back(number.unwrap_or(10)),
            "touch" => Check::Touch(number.unwrap_or(10)),
            "edge" => Check::Edge(number.unwrap_or(10)),
            "throw" => Check::Throw(number.unwrap_or(10)),
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Check::Look => "look",
            Check::Rest => "rest",
            Check::Turns(_) => "turns",
            Check::Back(_) => "back",
            Check::Touch(_) => "touch",
            Check::Edge(_) => "edge",
            Check::Throw(_) => "throw",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Check::Look => "What the wheel did",
            Check::Rest => "The wheel at rest",
            Check::Turns(_) => "A turn that you know",
            Check::Back(_) => "There and back",
            Check::Touch(_) => "The touch, and a gentle release",
            Check::Edge(_) => "The edge",
            Check::Throw(_) => "Throws, and the brake",
        }
    }

    /// What the hand must do.
    pub fn todo(self) -> String {
        match self {
            Check::Look => "Do what you like with the wheel.".into(),
            Check::Rest => "Take your hands off the wheel and off the table. It ends by itself after a minute.".into(),
            Check::Turns(1) => {
                "Line up the strip of tape with the mark. Lay your hand on the top, turn the wheel once to the right, \
                 until the tape is at the mark again, and take your hand off."
                    .into()
            }
            Check::Turns(n) => format!(
                "Line up the strip of tape with the mark. Turn the wheel {n} times to the right with your hand on the \
                 top. Stop with the tape at the mark, and take your hand off."
            ),
            Check::Back(n) => format!(
                "Line up the strip of tape with the mark. Turn the wheel {n} times to the right, fast. Stop at the \
                 mark, and stay there for a second. Turn it {n} times back to the left, and stop at the mark again."
            ),
            Check::Touch(n) => format!(
                "Lay your hand flat on the top, keep it still for a moment, and lift it straight up. Do it {n} times. \
                 Don't turn the wheel."
            ),
            Check::Edge(n) => format!(
                "Push the wheel at its edge with one finger, {n} times, and let it stop each time. Don't touch the top."
            ),
            Check::Throw(n) => format!(
                "Lay your hand on the top, throw the wheel as for a fast scratch, and let it stop by itself. Do it {n} \
                 times: to the right, to the left, and so on."
            ),
        }
    }

    /// Seconds after which it ends by itself.
    pub fn lasts(self) -> Option<u64> {
        (self == Check::Rest).then_some(60)
    }

    /// Measures a recording. `feel` holds the numbers that the player uses now.
    pub fn report(self, lines: &[(Micros, Line)], feel: &Feel) -> Report {
        let seen = Watch::tape(lines, *feel, PLAYS);
        let mut report = Report { title: self.title().into(), simulated: seen.simulated, lines: Vec::new() };
        if seen.points.is_empty() {
            report.say(Mark::Wrong, "No wheel answered. Is its sensor connected, and does the board run?");
            faults(&mut report, &seen);
            return report;
        }
        if seen.held_before {
            let text = "A hand was on the wheel before the start, and the player ignores such a hand until it leaves. \
                        Take it off and measure again.";
            report.say(Mark::Wrong, text);
        }
        let speeds = speeds(&seen.points, feel);
        let all = Measured { seen: &seen, speeds: &speeds, feel, lines };
        match self {
            Check::Look => all.look(&mut report),
            Check::Rest => all.rest(&mut report),
            Check::Turns(n) => all.turns(&mut report, n),
            Check::Back(n) => all.back(&mut report, n),
            Check::Touch(n) => all.touch(&mut report, n),
            Check::Edge(n) => all.edge(&mut report, n),
            Check::Throw(n) => all.throw(&mut report, n),
        }
        all.messages(&mut report);
        faults(&mut report, &seen);
        report
    }
}

/// What a line of a report means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    /// Only a number.
    Fact,
    Good,
    /// It can be right. A person has to look at it.
    Look,
    Wrong,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub title: String,
    /// The hands were pretended, so it says nothing about a real wheel.
    pub simulated: bool,
    pub lines: Vec<(Mark, String)>,
}

impl Report {
    fn say(&mut self, mark: Mark, text: impl Into<String>) {
        self.lines.push((mark, text.into()));
    }

    /// `good`: this is right. Otherwise it is wrong.
    fn judge(&mut self, good: bool, text: impl Into<String>) {
        self.say(if good { Mark::Good } else { Mark::Wrong }, text);
    }

    pub fn worst(&self) -> Mark {
        self.lines.iter().map(|(mark, _)| *mark).max().unwrap_or(Mark::Fact)
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{}", self.title)?;
        if self.simulated {
            writeln!(f, "SIMULATED hands. This says nothing about a real wheel.")?;
        }
        for (mark, text) in &self.lines {
            let mark = match mark {
                Mark::Fact => "",
                Mark::Good => "ok",
                Mark::Look => "look",
                Mark::Wrong => "WRONG",
            };
            writeln!(f, "{mark:<6}{text}")?;
        }
        Ok(())
    }
}

/// A recording, with what the player made of it.
struct Measured<'a> {
    seen: &'a Seen,
    speeds: &'a [Option<f64>],
    feel: &'a Feel,
    lines: &'a [(Micros, Line)],
}

impl Measured<'_> {
    /// The way from the first point to the last, in steps.
    fn steps(&self) -> f64 {
        let place = |at: Option<&crate::Point>| at.map_or(0, |point| point.place);
        (place(self.seen.points.last()) - place(self.seen.points.first())) as f64
    }

    /// Seconds of music that the player took for pushes at the edge.
    fn nudged(&self) -> f64 {
        // Adding 0 makes 0 out of -0.
        self.seen.nudges.iter().map(|(_, by)| by).sum::<f64>() + 0.0
    }

    /// The same in ms, with pushes to the left counted as those to the right.
    fn nudged_both_ways(&self) -> f64 {
        self.seen.nudges.iter().map(|(_, by)| by.abs() * 1000.0).sum::<f64>() + 0.0
    }

    fn top_speed(&self) -> f64 {
        self.speeds.iter().flatten().fold(0.0, |most: f64, speed| most.max(speed.abs()))
    }

    /// The way of the wheel after each release.
    fn runs(&self) -> Vec<(bool, Run)> {
        let touches = &self.seen.touches;
        let next = |i: usize| touches.get(i + 1).map_or(Micros::MAX, |touch| touch.down);
        let one = |(i, touch): (usize, &crate::Touch)| {
            let run = run(&self.seen.points, self.speeds, self.feel, touch.up?, next(i))?;
            Some((touch.thrown, run))
        };
        touches.iter().enumerate().filter_map(one).collect()
    }

    fn look(&self, report: &mut Report) {
        let turns = self.steps() / self.feel.steps;
        let way = if turns < 0.0 { "down" } else { "up" };
        report.say(Mark::Fact, format!("All in all it counted {way} by {:.2} turns.", turns.abs()));
        report.say(Mark::Fact, format!("At most, it had {:.1} times the normal speed.", self.top_speed()));
        report.say(Mark::Fact, format!("The player felt {}.", many(self.seen.touches.len(), "touch", "touches")));
        self.music(report);
    }

    /// What the player made of it.
    fn music(&self, report: &mut Report) {
        let gone: f64 = self.seen.touches.iter().map(|touch| touch.gone).sum();
        let text =
            format!("The player moved the record by {gone:+.3} s under the hand, and by {:+.4} s", self.nudged());
        report.say(Mark::Fact, text + " for pushes at the edge.");
    }

    fn rest(&self, report: &mut Report) {
        let points = &self.seen.points;
        let (trembles, width) = (trembles(self.seen), width(self.seen));
        let ms = 1000.0 * self.feel.on_top(trembles as f64);
        if width == 0 {
            let text = "The place never changed, not by a single step. A sensor without power looks like that too. Turn \
                        the wheel, and see with `look` whether it counts.";
            report.say(Mark::Look, text);
        } else {
            let text = format!("It trembles by {trembles} steps. Under a hand, that is {ms:.2} ms of music.");
            report.say(Mark::Fact, text);
        }
        let long = seconds(points[points.len() - 1].at - points[0].at);
        if long < SHORT {
            let text = format!("That was only {long:.0} s. A wheel can creep slowly, so give it a whole minute.");
            report.say(Mark::Look, text);
        }
        let (crept, creeps) = crept(self.seen);
        if !creeps && width as f64 > trembles as f64 + may_creep(self.seen) {
            let text = format!("But all places lie within {width} steps, and trembling doesn't explain that.");
            report.say(Mark::Look, text + " Did somebody knock against the table?");
        }
        let text = format!("After {long:.0} s, it stands {crept:+.1} steps from where it began.");
        if creeps {
            let ms = 1000.0 * self.feel.at_the_edge(crept);
            let text = format!("{text} So it creeps, and that alone pushes the track by {ms:+.2} ms.");
            report.say(Mark::Look, text + " Was the table still? Or is the magnet loose?");
        } else {
            report.say(Mark::Good, text);
        }
        let touches = self.seen.touches.len();
        let text = format!("{} came, and nobody touched it.", many(touches, "touch", "touches"));
        report.judge(touches == 0, if touches == 0 { "No touch came.".to_string() } else { text });
        let still = self.feel.still;
        match still_enough(self.seen) {
            Some(least) if f64::from(least) <= still => {
                let text =
                    format!("The player takes that for a wheel at rest: {least} is enough for `still`, and it is");
                report.say(Mark::Good, format!("{text} {still}."));
            }
            Some(least) => {
                let text = "It trembles by more than the player allows, so the track would be pushed to and fro.";
                report.say(Mark::Wrong, format!("{text} `still` is {still}, and at least {least} is needed."));
            }
            None => report.say(Mark::Fact, "So nobody can say here how large `still` must be."),
        }
    }

    /// Which way it counts, for a wheel that went to the right. `false`: it hardly moved, or went the wrong way.
    fn counts_up(&self, report: &mut Report, turns: f64) -> bool {
        if turns.abs() < 0.25 {
            report.say(Mark::Wrong, format!("The wheel hardly turned: {:.2} turns came.", turns.abs()));
            return false;
        }
        let text = "It counts down when you turn to the right. Give WHEEL_COUNTS_BACKWARDS the other value, in \
                    board/watch/src/pins.rs, and put the program on the board again.";
        report.judge(turns > 0.0, if turns > 0.0 { "It counts up when you turn to the right." } else { text });
        turns > 0.0
    }

    /// Compares so many turns with those that the hand made.
    fn lined_up(&self, report: &mut Report, what: &str, came: f64, due: f64) {
        let off = came - due;
        let (degrees, mm) = (off * 360.0, off * std::f64::consts::PI * WHEEL);
        let [steps, wanted] = [came, due].map(|turns| (turns * self.feel.steps).round() as i64);
        let text = format!("{what}{steps} steps came, and {wanted} were due. That is off by {degrees:+.1} degrees, or");
        let text = format!("{text} {mm:+.1} mm at the edge.");
        if degrees.abs() <= LINED_UP {
            report.say(Mark::Good, text + " A hand can hardly line up the tape better.");
        } else {
            let more = " Line it up again. If it stays, make 10 turns: a wrong count grows with each turn, and a tape \
                        that is badly lined up doesn't.";
            report.say(Mark::Wrong, text + more);
        }
    }

    fn turns(&self, report: &mut Report, due: u32) {
        let turns = self.steps() / self.feel.steps;
        self.counts_up(report, turns);
        self.lined_up(report, "", turns.abs(), due.into());
        // While nobody touches it, the sensor trembles, and that cancels out.
        let steps = self.seen.points.windows(2).filter(|p| !p[1].hand).map(|p| p[1].place - p[0].place);
        let without_hand = steps.sum::<i64>().abs() as f64;
        let some = 2.0 * self.feel.still + 4.0;
        if without_hand <= some && self.seen.touches.len() == 1 {
            let (gone, music) = (self.seen.touches[0].gone, self.feel.on_top(self.steps()));
            let text =
                format!("Under the hand, the player moved the record by {gone:+.3} s, and {music:+.3} s are due.");
            report.judge((gone - music).abs() <= self.feel.on_top(some + without_hand), text);
        } else {
            self.music(report);
        }
    }

    fn back(&self, report: &mut Report, due: u32) {
        let start = self.seen.points[0].place;
        let far = self.seen.points.iter().map(|p| p.place - start).max_by_key(|way| way.abs()).unwrap_or(0);
        if self.counts_up(report, far as f64 / self.feel.steps) {
            if let Some(stood) = self.stood_near(start + far) {
                self.lined_up(report, "There: ", (stood - start) as f64 / self.feel.steps, due.into());
            } else {
                let text = format!("There: {far} steps came at the most, and the wheel never stood still there.");
                report.say(Mark::Look, text);
            }
        }
        self.lined_up(report, "And back: ", self.steps() / self.feel.steps, 0.0);
    }

    /// Where the wheel stood still for the longest time, within 30 degrees of this place. A hand often goes too far, and
    /// then back to the mark. Further away, it only takes a new grip.
    fn stood_near(&self, place: i64) -> Option<i64> {
        let points = &self.seen.points;
        let still = |i: usize| {
            let near = (points[i].place - place).abs() as f64 <= self.feel.steps / 12.0;
            near && self.speeds[i].is_some_and(|speed| speed.abs() <= self.feel.rest)
        };
        let (mut from, mut longest) = (None, None);
        for i in 0..points.len() {
            if !still(i) {
                from = None;
                continue;
            }
            let from: usize = *from.get_or_insert(i);
            let long = points[i].at - points[from].at;
            if longest.is_none_or(|(most, _)| long > most) {
                longest = Some((long, points[(from + i) / 2].place));
            }
        }
        longest.map(|(_, place)| place)
    }

    /// From which speed a release counts as a throw.
    fn limits(&self) -> String {
        let push = self.feel.push;
        let right = push + PLAYS;
        format!(
            "Beside a track that plays, a throw begins at {right} times the normal speed to the right, and at {push} to \
             the left. Beside a paused one, at {push} both ways. That is `push`."
        )
    }

    fn touch(&self, report: &mut Report, due: u32) {
        let touches = &self.seen.touches;
        let text = format!("{} came, and {due} were due.", many(touches.len(), "touch", "touches"));
        report.judge(touches.len() == due as usize, text);

        let shortest = |all: &mut dyn Iterator<Item = Micros>| all.min().map(|time| seconds(time) * 1000.0);
        let long = shortest(&mut touches.iter().filter_map(|touch| touch.up?.checked_sub(touch.down)));
        let pause = shortest(&mut touches.windows(2).filter_map(|two| two[1].down.checked_sub(two[0].up?)));
        for (what, ms) in [("touch lasted", long), ("pause between two touches lasted", pause)] {
            let Some(ms) = ms else { continue };
            let text = format!("The shortest {what} {ms:.0} ms.");
            if ms < FLICKER {
                report.say(Mark::Look, text + " That is too short for a hand, so the touch flickers.");
            } else {
                report.say(Mark::Good, text);
            }
        }

        let runs = self.runs();
        if let Some(most) = runs.iter().map(|(_, run)| run.speed.abs()).max_by(f64::total_cmp) {
            let text = format!("When the hand left, the wheel had up to {most:.2} times the normal speed.");
            // The same hands beside a paused deck, where less is a throw.
            let paused = Watch::tape(self.lines, *self.feel, PAUSED);
            let [playing, paused] = [self.seen, &paused].map(|s| s.touches.iter().filter(|t| t.thrown).count());
            let text = format!("{text} Beside a track that plays, {playing} of {} releases counted as a", runs.len());
            report.judge(playing + paused == 0, format!("{text} throw, and beside a paused one {paused}."));
            report.say(Mark::Fact, self.limits());
        }
        let moved = touches.iter().map(|touch| touch.gone.abs()).fold(0.0, f64::max);
        report.say(Mark::Fact, format!("Under a hand, the record moved by up to {:.1} ms.", moved * 1000.0));
        let ms = self.nudged_both_ways();
        let text = format!("Before a touch was felt and after it, the player took {ms:.2} ms for pushes at the edge.");
        report.say(Mark::Fact, text);
    }

    fn edge(&self, report: &mut Report, due: u32) {
        let touches = self.seen.touches.len();
        let text = format!("{} came, and the hand was only at the edge.", many(touches, "touch", "touches"));
        report.judge(touches == 0, if touches == 0 { "No touch came. That is right.".to_string() } else { text });
        let pushes = pushes(self.seen, self.speeds, self.feel);
        let text = format!("The wheel was pushed {}, and {due} were due.", many(pushes.len(), "time", "times"));
        report.say(if pushes.len() == due as usize { Mark::Good } else { Mark::Look }, text);
        let most = pushes.iter().map(|push| push.speed.abs()).fold(0.0, f64::max);
        report.say(Mark::Fact, format!("The fastest push turned it at {most:.1} times the normal speed."));
        let (nudged, music) = (self.nudged() * 1000.0, self.feel.at_the_edge(self.steps()) * 1000.0);
        let text = format!("All together, the player moved the track by {nudged:+.2} ms, and {music:+.2} ms are due.");
        if touches == 0 {
            let least = self.feel.at_the_edge(2.0 * self.feel.still + 4.0) * 1000.0;
            report.judge((nudged - music).abs() <= least, text);
        } else {
            report.say(Mark::Fact, text);
        }
    }

    fn throw(&self, report: &mut Report, due: u32) {
        let runs = self.runs();
        let text = format!("{} came, and {due} were due.", many(runs.len(), "release", "releases"));
        report.say(if runs.len() == due as usize { Mark::Good } else { Mark::Look }, text);
        let time = |time: Option<f64>| time.map_or("-".into(), |time| format!("{time:.3} s"));
        report.say(Mark::Fact, " no  way     speed   3 to 1.5   1.5 to 0.5   stops after   turns   the player");
        for (i, (thrown, run)) in runs.iter().enumerate() {
            let way = if run.speed < 0.0 { "left" } else { "right" };
            let (fast, slow, stops) = (time(run.fast), time(run.slow), time(run.stops));
            let player = if *thrown { "a throw" } else { "no throw" };
            let (no, speed, turns) = (i + 1, run.speed.abs(), run.turns.abs());
            let text = format!("{no:>3}  {way:<6}{speed:>7.1}{fast:>11}{slow:>13}{stops:>14}{turns:>8.2}   {player}");
            report.say(Mark::Fact, text);
        }
        self.brake(report, &runs);

        report.say(Mark::Fact, self.limits());
        let speeds = |which: bool| runs.iter().filter(move |(thrown, _)| *thrown == which).map(|(_, r)| r.speed.abs());
        let slowest = |right: bool| {
            let speeds = runs.iter().map(|(_, run)| run.speed).filter(|speed| (*speed > 0.0) == right);
            speeds.map(f64::abs).min_by(f64::total_cmp).map_or("-".into(), |speed| format!("{speed:.1}"))
        };
        let text = format!("The slowest of all had {} times the normal speed to the right,", slowest(true));
        report.say(Mark::Fact, format!("{text} and {} to the left.", slowest(false)));
        if let Some(fastest) = speeds(false).max_by(f64::total_cmp) {
            let text = format!("{} didn't count as a throw, up to {fastest:.1} times", speeds(false).count());
            report.say(Mark::Look, text + " the normal speed. If you meant them as throws, `push` is too large.");
        }
        let each = self.nudged_both_ways() / runs.len().max(1) as f64;
        let text =
            format!("What was left of each throw pushed the track by {each:.2} ms. `rest` is {}.", self.feel.rest);
        if each <= 1.0 {
            report.say(Mark::Good, text);
        } else {
            report.say(Mark::Look, text + " A smaller one makes it less.");
        }
    }

    fn brake(&self, report: &mut Report, runs: &[(bool, Run)]) {
        let way = |right: bool| runs.iter().map(|(_, run)| run).filter(move |run| (run.speed > 0.0) == right);
        let fast = [true, false].map(|right| middle(way(right).filter_map(|run| run.fast)));
        let Some(both) = middle(runs.iter().filter_map(|(_, run)| run.fast)) else {
            let text = "No throw ran out by itself from more than 3 times the speed of a record, so the brake can't be \
                        compared with a CDJ. Throw harder.";
            return report.say(Mark::Look, text);
        };
        let text = format!(
            "The brake: from 3 to 1.5 times the speed of a record in {both:.3} s. A CDJ-2000NXS2 with its knob"
        );
        report.say(Mark::Fact, format!("{text} at maximum needs {CDJ} s, says its service manual."));
        if let [Some(right), Some(left)] = fast {
            let text = format!("To the right it is {right:.3} s, and to the left {left:.3} s.");
            if (right - left).abs() <= 0.2 * both {
                report.say(Mark::Good, text);
            } else {
                report.say(Mark::Look, text + " It brakes harder one way.");
            }
        }
        if let Some(slow) = middle(runs.iter().filter_map(|(_, run)| run.slow)) {
            // From 3 to 1.5 is 1.5 normal speeds, and from 1.5 to 0.5 is 1.
            let (fast, slow) = (1.5 / both, 1.0 / slow);
            let text =
                format!("In each second it loses {fast:.1} times that speed when it is fast, and {slow:.1} when slow.");
            let same = (fast - slow).abs() <= 0.2 * fast;
            report.say(Mark::Fact, text + if same { " So it brakes evenly." } else { " So it doesn't brake evenly." });
        }
    }

    /// Which messages are missing, and how regularly the others came.
    fn messages(&self, report: &mut Report) {
        let points = &self.seen.points;
        let lost: u32 = points.iter().map(|point| point.lost).sum();
        if lost == 0 {
            report.say(Mark::Good, format!("{} messages came, and none is missing.", points.len()));
        } else {
            let row = points.iter().map(|point| point.lost).max().unwrap_or(0);
            let all = points.len() as u32 + lost;
            let text =
                format!("{lost} of {all} messages never came, at most {row} in a row. The place is still right,");
            report.say(Mark::Look, text + " because each message holds the whole count.");
        }
        // Only a wheel that turns, or has a hand on it, says something each millisecond.
        let turns = |speed: Option<f64>| speed.is_some_and(|speed| speed.abs() > self.feel.rest);
        let mut waits: Vec<Micros> = (1..points.len())
            .filter(|i| !points[*i].fresh && (points[i - 1].hand && points[*i].hand || turns(self.speeds[*i])))
            .map(|i| points[i].at - points[i - 1].at)
            .collect();
        waits.sort_unstable();
        if let (Some(usual), Some(longest)) = (waits.get(waits.len() / 2), waits.last()) {
            let gap = self.feel.gap;
            let over = waits.iter().filter(|wait| **wait as f64 > gap * 1000.0).count();
            let part = 100.0 * over as f64 / waits.len() as f64;
            let (usual, longest) = (*usual as f64 / 1000.0, *longest as f64 / 1000.0);
            let text = format!("While it moved or was held, the board spoke every {usual:.1} ms. The longest wait was");
            let text = format!("{text} {longest:.1} ms, and {part:.1}% were longer than `gap`, {gap} ms.");
            report.say(if longest > 10.0 { Mark::Look } else { Mark::Fact }, text);
        }
        if let Some(late) = self.seen.late.iter().max() {
            let ms = *late as f64 / 1000.0;
            report.say(Mark::Fact, format!("The latest one came {ms:.1} ms later than the quickest ones."));
        }
        if self.seen.breaks > 0 {
            let times = many(self.seen.breaks as usize, "time", "times");
            let text = format!("The board or its sensor was away {times}. Nobody knows what the wheel did meanwhile.");
            report.say(Mark::Wrong, text + " Check the cables, and measure again.");
        }
    }
}

fn faults(report: &mut Report, seen: &Seen) {
    for fault in &seen.faults {
        report.say(Mark::Wrong, format!("The player would show: {fault}"));
    }
}

/// The least `still`, in whole steps, that hides the trembling of a wheel at rest. The player leaves a room of `still` on
/// both sides, so it is half of the trembling. `None`: the wheel crept, was touched or was away, or nothing trembled.
pub fn still_enough(seen: &Seen) -> Option<u32> {
    let rested = seen.touches.is_empty() && seen.breaks == 0 && !seen.held_before && !seen.points.is_empty();
    let trembles = if rested && !crept(seen).1 { trembles(seen) } else { 0 };
    (trembles > 0).then_some((trembles as u32).div_ceil(2))
}

/// From the lowest place to the highest one within a second, in steps. One second in ten may have more, so that neither a
/// knock against the table nor a slow drift counts.
fn trembles(seen: &Seen) -> i64 {
    let second = |point: &crate::Point| (point.at - seen.points[0].at) / 1_000_000;
    let places = |points: &[crate::Point]| {
        let places = || points.iter().map(|point| point.place);
        places().max().unwrap_or(0) - places().min().unwrap_or(0)
    };
    let mut all: Vec<i64> = seen.points.chunk_by(|a, b| second(a) == second(b)).map(places).collect();
    all.sort_unstable();
    all.get(all.len().saturating_sub(1) * 9 / 10).copied().unwrap_or(0)
}

/// From the lowest place to the highest one of the whole recording, in steps.
fn width(seen: &Seen) -> i64 {
    let places = || seen.points.iter().map(|point| point.place);
    places().max().unwrap_or(0) - places().min().unwrap_or(0)
}

/// Steps from the average place in the first tenth of the time to that in the last tenth, and whether that is too many.
fn crept(seen: &Seen) -> (f64, bool) {
    let (Some(first), Some(last)) = (seen.points.first(), seen.points.last()) else { return (0.0, false) };
    let tenth = (last.at - first.at) / 10;
    let mean = |from: Micros, to: Micros| {
        let places = seen.points.iter().filter(|p| (from..=to).contains(&p.at)).map(|p| p.place as f64);
        let (many, sum) = places.fold((0.0, 0.0), |(many, sum), place| (many + 1.0, sum + place));
        sum / f64::max(many, 1.0)
    };
    let steps = mean(last.at - tenth, last.at) - mean(first.at, first.at + tenth) + 0.0;
    (steps, steps.abs() > may_creep(seen))
}

/// So many steps are allowed in the time of this recording.
fn may_creep(seen: &Seen) -> f64 {
    let points = &seen.points;
    let minutes = points.last().map_or(0.0, |last| seconds(last.at - points[0].at)) / 60.0;
    CREEPS * minutes.max(1.0)
}

fn seconds(time: Micros) -> f64 {
    time as f64 / 1e6
}

/// The one in the middle, so that one bad throw changes nothing.
fn middle(all: impl Iterator<Item = f64>) -> Option<f64> {
    let mut all: Vec<f64> = all.collect();
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied()
}

fn many(number: usize, one: &str, more: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { more })
}
