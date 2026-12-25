//! The ten checks, and the proof with our real mixer in the way. Each one asks the person for something, measures, and says yes
//! or NO. After the first NO nothing else is played.

use crate::card::Facts;
use crate::desk::{Desk, Next};
use crate::log::Log;
use crate::person::{Answer, Cables, Does, Eye, Knob, Mix, Monitor, Person, Pull, Setup, is_stop};
use crate::pretend::{GIVES, LINE};
use crate::tone::{PATTERN, PITCHES, find_pattern};
use crate::wav::Tape;
use crate::worker::{Event, Order, Playing, TRACKS, Window};
use crate::{FOUR, Nanos, RATE, db};
use mixer_core::{Channel, Control};
use mixer_live::Card;
use std::cell::Cell;
use std::fmt::Write;
use std::time::Duration;

/// How loud our note is, in dB below the loudest number.
pub const NOTE: f64 = -20.0;
/// Where it should arrive, calculated from the maker's page.
pub const EXPECTED: f64 = GIVES + NOTE - LINE;
/// All that an input hears without any note must be below this, or a hum hides too much.
pub const FLOOR: f64 = -80.0;
/// At the pitch of the note alone. Below the first one an input is silent, and above the second one it has the note. What
/// lies between is a leak.
pub const SILENT: f64 = -100.0;
pub const MOVES: f64 = -90.0;
/// So far may a level be from the calculated one, and so far may the four inputs be from each other.
pub const WIDE: f64 = 10.0;
pub const ALIKE: f64 = 3.0;
/// One side of a player is this much below the other one, while only the other one plays.
pub const APART: f64 = 30.0;
/// A note that is 20 dB quieter must be measured 20 dB lower, give or take this.
pub const RATIO: f64 = 1.0;
/// So loud must a player be before somebody pulls its cable, or its end couldn't be seen.
const PLAYING: f64 = -60.0;

/// The first 10 seconds of the program. What is lost then doesn't count. In windows of half a second.
const BEGINNING: u64 = 20;

/// The length of one note. It ends earlier when everything is measured.
const NOTE_FRAMES: u64 = 6 * RATE as u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Id {
    Eyes,
    Card,
    Room,
    Mix,
    Phones,
    Leak,
    Mixer,
    PlayerA,
    PlayerB,
    PlayerGone,
    CardGone,
}

impl Id {
    pub const ALL: [Id; 11] = [
        Id::Eyes,
        Id::Card,
        Id::Room,
        Id::Mix,
        Id::Phones,
        Id::Leak,
        Id::Mixer,
        Id::PlayerA,
        Id::PlayerB,
        Id::PlayerGone,
        Id::CardGone,
    ];

    /// What a person types after `--check`.
    pub fn name(self) -> &'static str {
        match self {
            Id::Eyes => "1",
            Id::Card => "2",
            Id::Room => "3",
            Id::Mix => "4",
            Id::Phones => "5",
            Id::Leak => "6",
            Id::Mixer => "mixer",
            Id::PlayerA => "7",
            Id::PlayerB => "8",
            Id::PlayerGone => "9",
            Id::CardGone => "10",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Id::Eyes => "The switches, by eye",
            Id::Card => "The card alone",
            Id::Room => "The outputs of the room",
            Id::Mix => "Is MIX at its end?",
            Id::Phones => "The headphones socket",
            Id::Leak => "Does MIX reach the sockets of the room?",
            Id::Mixer => "Our mixer: a closed slider and the headphones never reach the room",
            Id::PlayerA => "Player A, at its loudest",
            Id::PlayerB => "Player B, at its loudest",
            Id::PlayerGone => "One player goes",
            Id::CardGone => "The card goes and comes back",
        }
    }

    /// This check, and those that have to be done again after it, because it moved a switch or a plug.
    pub fn with_after(self) -> Vec<Id> {
        match self {
            Id::Leak => vec![Id::Leak, Id::Mix, Id::Phones],
            Id::CardGone => vec![Id::CardGone, Id::Room],
            it => vec![it],
        }
    }

    /// The whole order. The mixer has the same cables as check 6, which ends with those of check 4.
    pub fn everything() -> Vec<Id> {
        use Id::*;
        vec![Eyes, Card, Room, Mix, Phones, Mixer, Leak, Mix, Phones, PlayerA, PlayerB, PlayerGone, CardGone, Room]
    }
}

/// What came out of one check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Yes,
    /// What was measured, and what the reason may be and where to look.
    No {
        what: String,
        look: String,
    },
    NotDone(String),
}

/// How it is done.
#[derive(Debug, Clone)]
pub struct Plan {
    pub checks: Vec<Id>,
    /// How long the card runs alone in check 2, in seconds.
    pub alone: f64,
    /// How often a cable or the card is pulled out in checks 9 and 10.
    pub pulls: usize,
}

impl Plan {
    /// A few minutes.
    pub fn short(checks: Vec<Id>) -> Self {
        Self { checks, alone: 30.0, pulls: 3 }
    }

    pub fn long(checks: Vec<Id>, hours: f64) -> Self {
        Self { checks, alone: hours * 3600.0, pulls: 20 }
    }
}

/// One line of the map: a socket, what plays there, and how loud it arrived.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub socket: &'static str,
    pub is: &'static str,
    pub through: String,
    pub level: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub results: Vec<(Id, Verdict)>,
    pub map: Vec<Row>,
    /// Frames from the moment in which the card gets a sound to the moment in which the program has it back.
    pub delay: Option<usize>,
}

impl Report {
    pub fn all_yes(&self) -> bool {
        !self.results.is_empty() && self.results.iter().all(|r| r.1 == Verdict::Yes)
    }

    pub fn no(&self) -> Option<(Id, &str)> {
        self.results.iter().find_map(|(id, v)| match v {
            Verdict::No { what, .. } => Some((*id, what.as_str())),
            _ => None,
        })
    }
}

/// Why it doesn't go on.
#[derive(Debug)]
enum Stop {
    No {
        what: String,
        look: String,
    },
    /// The person, or something outside of the checks.
    Quit(String),
    /// This check needs something that isn't there. The next one may go on.
    Skip(String),
}

type Done<T = ()> = Result<T, Stop>;

fn no<T>(what: impl Into<String>, look: impl Into<String>) -> Done<T> {
    Err(Stop::No { what: what.into(), look: look.into() })
}

/// Four levels in dB over some windows: the lowest and the highest.
#[derive(Debug, Clone, Copy)]
struct Levels {
    low: [f64; FOUR],
    high: [f64; FOUR],
}

impl Levels {
    fn of(windows: &[Window], what: impl Fn(&Window, usize) -> f32) -> Self {
        let all = |i: usize| windows.iter().map(|w| db(what(w, i).into())).collect::<Vec<_>>();
        Self {
            low: std::array::from_fn(|i| all(i).into_iter().fold(f64::INFINITY, f64::min)),
            high: std::array::from_fn(|i| all(i).into_iter().fold(f64::NEG_INFINITY, f64::max)),
        }
    }

    fn at(windows: &[Window], pitch: usize) -> Self {
        Self::of(windows, |w, i| w.ins[i].at[pitch])
    }
}

/// What the numbers of the card stood at when they were last all right.
#[derive(Debug, Clone, Copy, Default)]
struct Base {
    losses: u64,
    short: u64,
    gaps: u64,
    full: [u64; FOUR],
}

impl Base {
    fn of(w: &Window) -> Self {
        Self { losses: w.view.losses, short: w.short, gaps: w.gaps, full: w.view.full }
    }
}

pub struct Bench<'a> {
    desk: &'a mut dyn Desk,
    person: &'a mut dyn Person,
    log: &'a mut Log,
    tape: Option<Tape>,
    first: Facts,
    /// Where the volume controls of Linux stood at the beginning. They must not move on their own.
    volumes: Vec<String>,
    setup: Option<Setup>,
    base: Base,
    windows: u64,
    last: Option<Window>,
    /// On these inputs a hand is at the plugs now: a click may be at full volume.
    hands: [bool; FOUR],
    /// The card may go now.
    may_go: bool,
    back: Option<Facts>,
    caught: Option<Box<[f32]>>,
    longest: Nanos,
    players: [Option<bool>; 2],
    report: Report,
}

const LOOK_CABLE: &str = "The cable isn't in, is broken, or is in other sockets. Look at its four plugs and at LINE. Turn nothing up: \
                          when nothing arrives, a higher volume is never the answer";

impl<'a> Bench<'a> {
    pub fn new(desk: &'a mut dyn Desk, person: &'a mut dyn Person, log: &'a mut Log, tape: Option<Tape>) -> Self {
        let first = desk.link().facts.clone();
        if tape.is_some() {
            for _ in 0..8 {
                // Half a second each. A full queue only means fewer of them.
                let _ = desk.link().orders.try_send(Order::Room(Vec::with_capacity(TRACKS * RATE as usize / 2)));
            }
        }
        Self {
            desk,
            person,
            log,
            tape,
            first,
            volumes: vec![],
            setup: None,
            base: Base::default(),
            windows: 0,
            last: None,
            hands: [false; FOUR],
            may_go: false,
            back: None,
            caught: None,
            longest: 0,
            players: [None; 2],
            report: Report::default(),
        }
    }

    // ---- talking and waiting ---------------------------------------------------------------------------------------------

    fn say(&mut self, text: &str) {
        self.log.note("says", text);
        self.person.say(text);
    }

    /// Waits for something to happen, and looks at it. `None` when it wasn't a window.
    fn next(&mut self) -> Done<Option<Window>> {
        match self.desk.next(Duration::from_millis(50)) {
            Next::Nothing => Ok(None),
            Next::Ended => {
                Err(Stop::Quit("The program was stopped. The outputs of the card had silence at the end.".into()))
            }
            Next::Event(Event::Window(w)) => {
                self.log.window(&w);
                self.windows += 1;
                self.last = Some(w);
                self.look_at(&w)?;
                Ok(Some(w))
            }
            Next::Event(Event::Pattern(sound)) => {
                self.caught = Some(sound);
                Ok(None)
            }
            Next::Event(Event::Back(facts)) => {
                self.log.card(&facts);
                self.back = Some(facts);
                Ok(None)
            }
            Next::Event(Event::Tracks(mut sound)) => {
                self.write_down(&sound);
                sound.clear();
                let _ = self.desk.link().orders.try_send(Order::Room(sound));
                Ok(None)
            }
        }
    }

    fn write_down(&mut self, sound: &[f32]) {
        let Some(tape) = &mut self.tape else { return };
        let end = match tape.add(sound) {
            Ok(true) => return,
            Ok(false) => "The sound file is full. Nothing more is written into it.".to_string(),
            Err(e) => format!("The sound file can't be written any more: {e}"),
        };
        if let Some(Err(e)) = self.tape.take().map(Tape::end) {
            self.say(&format!("The sound file has no end: {e}"));
        }
        self.say(&end);
    }

    /// Everything that ends a check at once, whatever it is doing.
    fn look_at(&mut self, w: &Window) -> Done {
        if let Some(refused) = w.refused {
            return no(
                format!("This program made {refused}. The last stage let nothing through, and stays closed"),
                "That is a mistake in this program, and not in the card. Don't use it again before it is repaired",
            );
        }
        if w.too_loud {
            return no(
                "An input was far too loud, so the sound ended",
                "Sound goes round in a circle inside the card (MIX, MONITOR and PHONES), or a GAIN knob is up",
            );
        }
        let now = Base::of(w);
        if self.windows <= BEGINNING || self.may_go {
            self.base = now;
            return Ok(());
        }
        // Before anything can say NO, so that the pause of the gap itself is in the last lines.
        self.longest = self.longest.max(w.pause);
        let was = self.base;
        let cable = "Look at the card's USB cable and its supply, and at what else this computer does at the same time";
        if w.view.card != Card::Running {
            return no("The card doesn't run", cable);
        }
        if now.losses > was.losses {
            return no("The card was away and came back", cable);
        }
        if now.gaps != was.gaps {
            return no(format!("The driver reports gaps: {}", now.gaps - was.gaps), cable);
        }
        if now.short > was.short {
            return no(format!("The card left out {} frames", now.short - was.short), cable);
        }
        if (w.view.outs as usize) < FOUR {
            return no(
                format!("The card has only {} outputs now", w.view.outs),
                "It came back as something else. Pull it out and put it back",
            );
        }
        let most = self.first.buffer() as f64 / f64::from(RATE) * 1000.0;
        if w.pause as f64 / 1e6 > most {
            return no(
                format!(
                    "The card stood still for {:.1} ms, and all its blocks together last {most:.1} ms",
                    w.pause as f64 / 1e6
                ),
                cable,
            );
        }
        for i in 0..FOUR {
            if self.hands[i] {
                self.base.full[i] = now.full[i];
            } else if now.full[i] > was.full[i] {
                return no(
                    format!("INPUT {} was at full volume, so its wave is cut", i + 1),
                    "All four GAIN knobs belong at their lowest end. If they are, this source is too loud for the card",
                );
            }
        }
        Ok(())
    }

    /// `n` whole windows, all of them made after this moment.
    fn windows(&mut self, n: usize) -> Done<Vec<Window>> {
        let mut all = Vec::with_capacity(n);
        let mut early = true;
        while all.len() < n {
            if let Some(w) = self.next()?
                && !std::mem::take(&mut early)
            {
                all.push(w);
            }
        }
        Ok(all)
    }

    fn ask(&mut self, text: &str, does: Does) -> Done<String> {
        self.ask_and_watch(text, does, |_| Ok(()))
    }

    /// Asks, and looks at every window until the answer is there.
    fn ask_and_watch(&mut self, text: &str, does: Does, mut watch: impl FnMut(&Window) -> Done) -> Done<String> {
        self.log.note("says", text);
        self.person.ask(text, &does);
        loop {
            match self.person.answer() {
                Some(Answer::Line(line)) => {
                    self.log.note("answer", if line.is_empty() { "(Enter)" } else { &line });
                    let line = line.trim().to_lowercase();
                    if is_stop(&line) {
                        return Err(Stop::Quit("You stopped it.".into()));
                    }
                    return Ok(line);
                }
                Some(Answer::Closed) => {
                    return Err(Stop::Quit("Nobody can answer any more, so nothing else is played.".into()));
                }
                None => (),
            }
            if let Some(w) = self.next()? {
                watch(&w)?;
            }
        }
    }

    /// Asks for Enter alone. Whoever types a word may mean no, so a word never goes on, and never starts a sound.
    fn enter(&mut self, text: &str, does: Does) -> Done {
        self.enter_and_watch(text, does, |_| Ok(()))
    }

    fn enter_and_watch(&mut self, text: &str, does: Does, mut watch: impl FnMut(&Window) -> Done) -> Done {
        while !self.ask_and_watch(text, does, &mut watch)?.is_empty() {
            self.say("Only Enter alone goes on, without a word. To end everything, type stop.");
        }
        Ok(())
    }

    /// Asks until the answer is one of these words.
    fn ask_word(&mut self, text: &str, does: Does, words: &[&str]) -> Done<String> {
        let hint = format!("{text}\nType one of: {}", words.join(", "));
        loop {
            let line = self.ask(&hint, does)?;
            if words.contains(&line.as_str()) {
                return Ok(line);
            }
            self.say("That isn't one of the words.");
        }
    }

    /// Says what has to change at the card, and waits until it is done.
    fn set(&mut self, setup: Setup) -> Done {
        let lines = setup.says(self.setup);
        if lines.is_empty() {
            return Ok(());
        }
        let text: String = lines.iter().fold(String::new(), |mut all, l| {
            let _ = writeln!(all, "  - {l}");
            all
        });
        // Hands go to the plugs only after our last sound has ended.
        self.wait_for(Playing::Nothing, 1)?;
        // When it ends in the middle, nobody knows how things stand.
        self.setup = None;
        self.hands = [true; FOUR];
        self.enter(&format!("{text}When it is done, press Enter."), Does::Set(setup))?;
        self.settle()?;
        self.setup = Some(setup);
        Ok(())
    }

    /// The plugs are left alone again. What clicked until now doesn't count.
    fn settle(&mut self) -> Done {
        self.windows(1)?;
        self.hands = [false; FOUR];
        Ok(())
    }

    // ---- notes ---------------------------------------------------------------------------------------------------------------

    /// Waits until a sound is steady, and gives some windows of it.
    fn wait_for(&mut self, playing: Playing, n: usize) -> Done<Vec<Window>> {
        for _ in 0..12 {
            let first = loop {
                if let Some(w) = self.next()? {
                    break w;
                }
            };
            if first.playing == playing {
                let mut all = vec![first];
                while all.len() < n {
                    if let Some(w) = self.next()? {
                        all.push(w);
                    }
                }
                if all.iter().all(|w| w.playing == playing) {
                    return Ok(all);
                }
            }
        }
        no("The sound of this program didn't begin, or didn't end", "That is a mistake in this program. Begin again")
    }

    /// What the inputs hear without any note.
    fn quiet(&mut self) -> Done<Levels> {
        let windows = self.wait_for(Playing::Nothing, 2)?;
        let floor = Levels::of(&windows, |w, i| w.ins[i].loud);
        for (i, x) in floor.high.iter().enumerate() {
            if *x > FLOOR {
                return no(
                    format!(
                        "INPUT {} isn't quiet: it hears {x:.1} dB while nothing plays, and {FLOOR:.0} is allowed",
                        i + 1
                    ),
                    "A hum, a player that still plays, or a GAIN knob that is up. Look at the cable, and at what shares its \
                     power strip",
                );
            }
        }
        for (pitch, hz) in PITCHES.into_iter().enumerate() {
            let at = Levels::at(&windows, pitch);
            for (i, x) in at.high.iter().enumerate() {
                if *x > SILENT {
                    return no(
                        format!("INPUT {} hears our pitch ({} Hz) while nothing plays: {x:.1} dB", i + 1, hz),
                        "Something else plays this note. Stop every player",
                    );
                }
            }
        }
        Ok(floor)
    }

    fn order(&mut self, order: Order) -> Done {
        if self.desk.link().orders.try_send(order).is_err() {
            return Err(Stop::Quit("The part that plays doesn't listen any more.".into()));
        }
        Ok(())
    }

    /// The note on one output, and what the inputs hear. It starts with a press, and it is over afterwards.
    fn note(&mut self, output: usize) -> Done<Vec<Window>> {
        self.quiet()?;
        self.enter(
            &format!("Press Enter: a note on output {output}, for some seconds, {} dB below the loudest.", -NOTE),
            Does::Start,
        )?;
        self.order(Order::Note { output, frames: NOTE_FRAMES })?;
        let windows = self.wait_for(Playing::Note(output), 3)?;
        self.order(Order::Silence)?;
        Ok(windows)
    }

    /// Plays on one output, and looks which inputs have it. Gives their levels.
    fn play(&mut self, check: Id, output: usize, moves: &[usize]) -> Done<[f64; FOUR]> {
        let windows = self.note(output)?;
        let level = self.judge(&windows, 0, moves, &format!("Output {output}"), |got| {
            likely(check, output, moves, got).to_string()
        })?;
        self.heard(&format!("Output {output}"), moves, &level);
        self.steady(&windows, moves)?;
        Ok(level.low)
    }

    fn heard(&mut self, what: &str, moves: &[usize], level: &Levels) {
        let list = |yes: bool| {
            (1..=FOUR)
                .filter(|i| moves.contains(i) == yes)
                .map(|i| format!("INPUT {i} {:.1}", level.high[i - 1]))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let (have, silent) = (list(true), list(false));
        let have = if have.is_empty() { "no input".into() } else { have + " dB" };
        let rest = if silent.is_empty() { String::new() } else { format!(". Silent: {silent} dB") };
        self.say(&format!("  {what} arrives on {have}{rest}"));
    }

    /// Exactly these inputs have the note, and the others are silent.
    fn judge(
        &mut self,
        windows: &[Window],
        pitch: usize,
        moves: &[usize],
        what: &str,
        reason: impl Fn([bool; FOUR]) -> String,
    ) -> Done<Levels> {
        let level = Levels::at(windows, pitch);
        let got = level.high.map(|x| x > MOVES);
        for i in 0..FOUR {
            let should = moves.contains(&(i + 1));
            let wrong = if should && level.low[i] <= MOVES {
                format!("{what} doesn't arrive on INPUT {}: {:.1} dB", i + 1, level.low[i])
            } else if !should && level.high[i] > MOVES {
                format!("{what} arrives on INPUT {}, which should be silent: {:.1} dB", i + 1, level.high[i])
            } else if !should && level.high[i] > SILENT {
                format!("{what} leaks into INPUT {}: {:.1} dB, and {SILENT:.0} is allowed", i + 1, level.high[i])
            } else {
                continue;
            };
            let all = level.high.map(|x| format!("{x:.1}")).join(", ");
            return no(format!("{wrong}. Inputs 1 to 4 have {all} dB"), reason(got));
        }
        Ok(level)
    }

    /// Nothing grows and nothing is missing while the note stays the same.
    fn steady(&mut self, windows: &[Window], moves: &[usize]) -> Done {
        let (Some(first), Some(last)) = (windows.first(), windows.last()) else { return Ok(()) };
        for i in moves.iter().map(|i| i - 1) {
            let [from, to] = [first, last].map(|w| db(w.ins[i].at[0].into()));
            if to > from + ALIKE {
                return no(
                    format!("INPUT {} gets louder while the note stays the same: from {from:.1} to {to:.1} dB", i + 1),
                    "Sound goes round in a circle inside the card: MIX, MONITOR and PHONES",
                );
            }
            // Only where the note is far above everything else.
            if from > PLAYING && windows.iter().any(|w| w.ins[i].low < 0.3 * w.ins[i].at[0]) {
                return no(
                    format!("The note has a gap on INPUT {}", i + 1),
                    "A plug that is loose, or a card that stumbles",
                );
            }
        }
        Ok(())
    }

    fn row(&mut self, socket: &'static str, is: &'static str, through: String, level: f64) {
        self.report.map.retain(|r| r.socket != socket);
        self.report.map.push(Row { socket, is, through, level });
    }

    // ---- the checks ------------------------------------------------------------------------------------------------------------

    /// Does the checks of a plan, one after the other, up to the first NO.
    pub fn run(mut self, plan: &Plan) -> Report {
        let facts = self.first.clone();
        self.log.card(&facts);
        self.say(&format!("The card: {facts}"));
        let mut ready = self.begin();
        for (i, &id) in plan.checks.iter().enumerate() {
            let again = if plan.checks[..i].contains(&id) { ", once more" } else { "" };
            let result = match std::mem::replace(&mut ready, Ok(())) {
                Ok(()) => {
                    let number = if id == Id::Mixer { "The mixer".into() } else { format!("Check {}", id.name()) };
                    let other = if facts.other { "   (NOT THE REAL CARD, only for a test)" } else { "" };
                    self.say(&format!("\n{number}{again}: {}{other}", id.title()));
                    self.check(id, plan)
                }
                Err(stop) => Err(stop),
            };
            // A hand is only at the plugs, and the card only away, when a check says so.
            (self.hands, self.may_go) = ([false; FOUR], false);
            let (verdict, end) = match result {
                Ok(()) => (Verdict::Yes, false),
                Err(Stop::Skip(why)) => (Verdict::NotDone(why), false),
                Err(Stop::No { what, look }) => (Verdict::No { what, look }, true),
                Err(Stop::Quit(why)) => (Verdict::NotDone(why), true),
            };
            let text = match &verdict {
                Verdict::Yes => "yes".to_string(),
                Verdict::NotDone(why) => format!("not done. {why}"),
                Verdict::No { what, look } => format!("NO. {what}.\n  Likely: {look}."),
            };
            self.log.note("result", &format!("{} {text}", id.name()));
            self.person.say(&format!("  -> {text}"));
            self.report.results.push((id, verdict));
            if end {
                break;
            }
        }
        self.finish()
    }

    fn finish(mut self) -> Report {
        let _ = self.desk.link().orders.try_send(Order::Silence);
        let went_well = self.report.no().is_none();
        let begin = if went_well { "Put everything away, in this order" } else { "Stop here, in this order" };
        self.say(&format!(
            "\n{begin}:\n  1. The note of every player off, and every volume of the players at its lowest place.\n  2. PHONES to its \
             lowest end.\n  3. MIX to PB, and the switch MONITOR on B (pressed).\n  4. The cables out of the inputs, the outputs \
             and PHONES."
        ));
        if !went_well {
            self.say("Then find the reason, and begin again with check 1. Turn nothing up to make a check pass.");
        }
        if let Some(w) = self.last {
            self.say(&format!(
                "The card made {} blocks. The longest pause between two of them was {:.1} ms. The driver reported {} gaps.",
                w.blocks,
                self.longest as f64 / 1e6,
                w.gaps
            ));
            if w.missed + w.unwritten > 0 {
                self.say(&format!(
                    "This program was too slow: {} measurements and {} frames of the sound file are missing.",
                    w.missed, w.unwritten
                ));
            }
        }
        let map = map(&self.report);
        if !map.is_empty() {
            self.log.note("map", &map);
            self.person.say(&map);
        }
        if self.log.failed() {
            self.person.say("The log couldn't be written completely.");
        }
        if let Some(Err(e)) = self.tape.take().map(Tape::end) {
            self.say(&format!("The sound file has no end: {e}"));
        }
        self.report
    }

    fn begin(&mut self) -> Done {
        if self.first.ins < FOUR || self.first.outs < FOUR {
            return no(
                format!(
                    "The card has {} inputs and {} outputs, and four of each are needed",
                    self.first.ins, self.first.outs
                ),
                "This isn't a UMC404HD, or Linux opened it in another way",
            );
        }
        let line = self.ask(
            "Nobody listens to anything here. No headphones and no speakers are plugged in, not into the card, not into a \
             player, and not into this computer. Bluetooth is off on every player, and their own speakers are mute.\nWhen \
             nothing at all can sound, type: silent",
            Does::Safe,
        )?;
        if line != "silent" {
            return Err(Stop::Quit("Without the word `silent`, nothing is ever played.".into()));
        }
        self.say("The card runs for 10 seconds, with silence.");
        while self.windows <= BEGINNING {
            self.next()?;
        }
        self.volumes = (self.desk.link().volumes)();
        Ok(())
    }

    fn check(&mut self, id: Id, plan: &Plan) -> Done {
        match id {
            Id::Eyes => self.eyes(),
            Id::Card => self.card(plan.alone),
            Id::Room => self.room(),
            Id::Mix => self.mix(),
            Id::Phones => self.phones(),
            Id::Leak => self.leak(),
            Id::Mixer => self.mixer(),
            Id::PlayerA => self.player(0),
            Id::PlayerB => self.player(1),
            Id::PlayerGone => self.player_gone(plan.pulls),
            Id::CardGone => self.card_gone(plan.pulls),
        }
    }

    fn look(&mut self, eye: Eye) -> Done {
        let (question, words, look): (&str, &[&str], &str) = match eye {
            Eye::Phantom => ("The switch +48 V", &["off", "on"], "Switch +48 V off. It is a voltage for microphones"),
            Eye::PhantomLamp => {
                ("The lamp +48 V", &["dark", "lit"], "Switch +48 V off. It is a voltage for microphones")
            }
            Eye::Line => (
                "How many of the four switches LINE/INST are on INST",
                &["0", "1", "2", "3", "4"],
                "All four belong on LINE",
            ),
            Eye::Pad => {
                ("How many of the four PAD switches are pressed", &["0", "1", "2", "3", "4"], "None may be pressed")
            }
            Eye::Gain => (
                "How many of the four GAIN knobs are NOT at their lowest end",
                &["0", "1", "2", "3", "4"],
                "All four belong at their lowest end",
            ),
            Eye::Mono => ("The switch MONO", &["not", "pressed"], "It may not be pressed"),
            Eye::Mix => (
                "Where MIX points: at its end PB, at its end IN, or between",
                &["pb", "in", "between"],
                "Turn it to PB, until it stops",
            ),
            Eye::Monitor => ("The switch MONITOR: A (not pressed) or B (pressed)", &["a", "b"], "It belongs on B"),
            Eye::Phones => ("The knob PHONES", &["lowest", "higher"], "Turn it to its lowest end"),
            Eye::Chargers => (
                "The two players: each with a charger or battery of its own, or shared",
                &["own", "shared", "none"],
                "One charger for both makes a hum, and can harm them",
            ),
            Eye::SourceVolume => (
                "Every volume of this player that changes what comes out of the cable",
                &["highest", "lower"],
                "It has to be at its highest place here, because a hand can turn it there later",
            ),
        };
        let right = match eye {
            Eye::Monitor => "b",
            _ => words[0],
        };
        let line = self.ask_word(question, Does::Look(eye), words)?;
        if line == right || line == "none" {
            return Ok(());
        }
        no(format!("{question}: {line}"), look)
    }

    fn eyes(&mut self) -> Done {
        self.set(Setup::REST)?;
        self.say(
            "Only an eye can see some of these, so look at each one now. Type what you see, and not what it should be. All \
             questions come twice. The second time, somebody else looks, if there is somebody.",
        );
        let all = [
            Eye::Phantom,
            Eye::Line,
            Eye::Pad,
            Eye::Gain,
            Eye::Mono,
            Eye::Mix,
            Eye::Monitor,
            Eye::Phones,
            Eye::Chargers,
        ];
        for eye in all.into_iter().chain(all.into_iter().rev()) {
            self.look(eye)?;
        }
        Ok(())
    }

    fn card(&mut self, seconds: f64) -> Done {
        self.set(Setup::REST)?;
        self.look(Eye::PhantomLamp)?;
        let how_long =
            if seconds < 600.0 { format!("{seconds:.0} seconds") } else { format!("{:.1} hours", seconds / 3600.0) };
        self.say(&format!("Now the card runs for {how_long}, with silence. Leave it alone."));
        let floor = self.quiet()?;
        let began = self.last.map_or(0, |w| w.now);
        let (mut highest, mut said) = (floor.high, 0);
        loop {
            let Some(w) = self.next()? else { continue };
            let gone = (w.now.saturating_sub(began)) as f64 / 1e9;
            for (i, highest) in highest.iter_mut().enumerate() {
                let x = db(w.ins[i].loud.into());
                *highest = highest.max(x);
                if x > FLOOR {
                    return no(
                        format!("INPUT {} was at {x:.1} dB after {gone:.0} seconds, and nothing plays", i + 1),
                        "A hum, or something that is switched on and off near the card",
                    );
                }
            }
            if gone >= seconds {
                break;
            }
            if gone as u64 / 600 > said {
                said = gone as u64 / 600;
                self.say(&format!("  {} minutes without a gap", said * 10));
            }
        }
        let highest = highest.map(|x| format!("{x:.1}")).join(", ");
        self.say(&format!("  The loudest that inputs 1 to 4 heard: {highest} dB. No gap, and nothing missing."));
        self.say(&format!("  Volume controls that Linux has for this card: {}", names(&self.volumes)));
        Ok(())
    }

    fn room(&mut self) -> Done {
        let mut levels = vec![];
        for (cables, first) in [(Cables::Room, 1), (Cables::RoomHigh, 3)] {
            self.set(Setup { cables, ..Setup::REST })?;
            for output in 1..=FOUR {
                let moves: Vec<usize> = if output <= 2 { vec![first + output - 1] } else { vec![] };
                let level = self.play(Id::Room, output, &moves)?;
                let Some(&input) = moves.first() else { continue };
                let x = level[input - 1];
                if (x - EXPECTED).abs() > WIDE {
                    return no(
                        format!("INPUT {input} hears {x:.1} dB. Calculated were {EXPECTED:.0}, give or take {WIDE:.0}"),
                        "LINE/INST not on LINE, a GAIN knob that is up, or PAD",
                    );
                }
                levels.push((input, x));
                let socket = ["PLAYBACK OUTPUTS A, left", "PLAYBACK OUTPUTS A, right"][output - 1];
                let is = ["output 1: room, left", "output 2: room, right"][output - 1];
                if first == 1 {
                    self.row(socket, is, format!("INPUT {input}"), x);
                }
            }
            if first == 1 {
                self.measure_delay()?;
            }
        }
        let by = |a: &&(usize, f64), b: &&(usize, f64)| a.1.total_cmp(&b.1);
        if let (Some(low), Some(high)) = (levels.iter().min_by(by), levels.iter().max_by(by)) {
            self.say(&format!("  The four inputs are {:.1} dB apart.", high.1 - low.1));
            if high.1 - low.1 > ALIKE {
                return no(
                    format!(
                        "The same note is {:.1} dB on INPUT {} and {:.1} dB on INPUT {}: more than {ALIKE:.0} apart",
                        low.1, low.0, high.1, high.0
                    ),
                    "A PAD that is pressed on one input, a GAIN knob that isn't at its lowest end, or one INST",
                );
            }
        }
        Ok(())
    }

    /// How long a sound is on its way: out of this program, through the card and the cable, and back.
    fn measure_delay(&mut self) -> Done {
        self.quiet()?;
        self.enter(
            "Press Enter: a short noise on output 1, 0.02 seconds, to measure how late it comes back.",
            Does::Start,
        )?;
        self.caught = None;
        let room = self.first.buffer() + PATTERN + RATE as usize / 5;
        self.order(Order::Pattern { output: 1, into: vec![0.0; room * FOUR].into() })?;
        for _ in 0..200 {
            self.next()?;
            if let Some(sound) = self.caught.take() {
                let one: Vec<f32> = sound.as_chunks::<FOUR>().0.iter().map(|f| f[0]).collect();
                let Some((frames, _)) = find_pattern(&one).filter(|(_, sure)| sure.abs() > 3.0) else {
                    break;
                };
                self.report.delay = Some(frames);
                let ahead = self.first.ahead();
                self.say(&format!(
                    "  It comes back after {frames} frames ({:.1} ms). {ahead} of them it waits in the blocks of the card, and \
                     {} are the way out, through the cable, and in.",
                    frames as f64 * 1000.0 / f64::from(RATE),
                    frames as i64 - ahead as i64
                ));
                return Ok(());
            }
        }
        no("The short noise didn't come back, and the note did", "A card that changes sounds, or a gap. Begin again")
    }

    fn mix(&mut self) -> Done {
        let setup =
            Setup { cables: Cables::BackAndPhones, monitor: Monitor::A, mix: Mix::Playback, phones: Knob::Middle };
        self.set(setup)?;
        self.play(Id::Mix, 1, &[3])?;
        self.play(Id::Mix, 2, &[4])?;
        self.set(Setup { mix: Mix::Middle, ..setup })?;
        self.say("  Now the note has to arrive on INPUT 3 too, or this check couldn't see a wrong MIX.");
        self.play(Id::Mix, 3, &[1, 3])?;
        self.set(setup)?;
        self.play(Id::Mix, 3, &[1])?;
        self.play(Id::Mix, 4, &[2])?;
        Ok(())
    }

    fn phones(&mut self) -> Done {
        self.set(Setup {
            cables: Cables::BackAndPhones,
            monitor: Monitor::B,
            mix: Mix::Playback,
            phones: Knob::Middle,
        })?;
        self.play(Id::Phones, 1, &[])?;
        self.play(Id::Phones, 2, &[])?;
        let left = self.play(Id::Phones, 3, &[1, 3])?;
        let right = self.play(Id::Phones, 4, &[2, 4])?;
        self.row("PLAYBACK OUTPUTS B, left", "output 3: headphones, left", "INPUT 1".into(), left[0]);
        self.row("PLAYBACK OUTPUTS B, right", "output 4: headphones, right", "INPUT 2".into(), right[1]);
        self.row("PHONES, left", "output 3: headphones, left", "INPUT 3".into(), left[2]);
        self.row("PHONES, right", "output 4: headphones, right", "INPUT 4".into(), right[3]);
        self.say("  Put a mark on the plug of cable 2 that is in INPUT 3: it is the left one.");
        Ok(())
    }

    fn leak(&mut self) -> Done {
        self.set(Setup {
            cables: Cables::RoomAndPhones,
            monitor: Monitor::B,
            mix: Mix::Playback,
            phones: Knob::Middle,
        })?;
        self.play(Id::Leak, 1, &[1])?;
        self.play(Id::Leak, 2, &[2])?;
        let before = [self.play(Id::Leak, 3, &[3])?, self.play(Id::Leak, 4, &[4])?];
        self.turn_mix(3, &before[0])?;
        self.turn_mix(4, &before[1])?;
        // With MONITOR on B nothing shows where MIX stands. On A, a note of output 3 only reaches PHONES through it.
        self.say("  Now MIX has to show that it was turned. Leave it where it is.");
        self.set(Setup { cables: Cables::BackAndPhones, monitor: Monitor::A, mix: Mix::Input, phones: Knob::Middle })?;
        self.play(Id::Leak, 3, &[1, 3])?;
        self.say("  It stands at IN, and it stood there while the notes played.");
        Ok(())
    }

    /// The note plays while somebody turns `MIX`. The room must hear nothing of it.
    fn turn_mix(&mut self, output: usize, before: &[f64; FOUR]) -> Done {
        let again = self.setup.is_some_and(|s| s.mix == Mix::Input);
        self.quiet()?;
        self.enter(
            &format!(
                "Press Enter: a note on output {output}, for at most 25 seconds, {} dB below the loudest. Put your hand on MIX \
                 first. You turn it while the note plays.",
                -NOTE
            ),
            Does::Start,
        )?;
        self.order(Order::Note { output, frames: u64::MAX })?;
        self.wait_for(Playing::Note(output), 1)?;
        let mut highest = [f64::NEG_INFINITY; 2];
        let mut turned = 0;
        let mut watch = |w: &Window| {
            if w.playing != Playing::Note(output) {
                return Ok(());
            }
            turned += 1;
            let level = w.ins.map(|s| db(s.at[0].into()));
            for i in 0..2 {
                highest[i] = highest[i].max(level[i]);
                if level[i] > SILENT {
                    return no(
                        format!(
                            "While MIX turns, output {output} reaches INPUT {}, so the room: {:.1} dB",
                            i + 1,
                            level[i]
                        ),
                        "Cable 1 is in MAIN OUT, and it belongs in PLAYBACK OUTPUTS A. If it is in A, then MIX reaches these \
                         sockets too in this card: the room isn't clean, and the wiring of the mixer has to change",
                    );
                }
            }
            if (level[output - 1] - before[output - 1]).abs() > ALIKE {
                return no(
                    format!(
                        "While MIX turns, the headphones change from {:.1} to {:.1} dB",
                        before[output - 1],
                        level[output - 1]
                    ),
                    "MONITOR isn't on B, or somebody turned PHONES",
                );
            }
            Ok(())
        };
        let way = if again { "back to PB, and then to IN again" } else { "to its other end, marked IN" };
        let question = format!("Turn MIX slowly {way}, and leave it there. After 3 more seconds, press Enter.");
        self.enter_and_watch(&question, Does::TurnMix { again }, &mut watch)?;
        let still = self.last.is_some_and(|w| w.playing == Playing::Note(output));
        self.order(Order::Silence)?;
        if !still || turned < 6 {
            return Err(Stop::Quit("The note was over before MIX was turned. Do this check again.".into()));
        }
        self.setup = self.setup.map(|s| Setup { mix: Mix::Input, ..s });
        self.say(&format!(
            "  While MIX turned, INPUT 1 had at most {:.1} dB and INPUT 2 {:.1} dB.",
            highest[0], highest[1]
        ));
        Ok(())
    }

    /// Our real mixer plays two quiet notes, and the cables say where they come out.
    fn mixer(&mut self) -> Done {
        self.set(Setup {
            cables: Cables::RoomAndPhones,
            monitor: Monitor::B,
            mix: Mix::Playback,
            phones: Knob::Middle,
        })?;
        let hands = self.desk.link().proof.clone();
        let turn = |sliders: [f32; 2], cues: [f32; 2]| {
            for (i, channel) in Channel::ALL.into_iter().enumerate() {
                hands.turn(Control::Slider(channel), sliders[i]);
                hands.turn(Control::Cue(channel), cues[i]);
            }
        };
        self.quiet()?;
        turn([0.0; 2], [1.0, 0.0]);
        self.enter(
            "Press Enter: our mixer plays two quiet notes for some 20 seconds, one for each player. The program moves its sliders \
             and its two Cue buttons.",
            Does::Start,
        )?;
        self.order(Order::Mixer)?;
        self.wait_for(Playing::Mixer, 1)?;
        let (o, x) = (1.0, 0.0);
        let steps = [
            ("Slider A closed, Cue A on", [x, x], [o, x]),
            ("Slider A open, Cue A off", [o, x], [x, x]),
            ("Slider A open, and Cue B on for the next track", [o, x], [x, o]),
            ("Both sliders closed, no Cue", [x, x], [x, x]),
            ("Both sliders open, both Cues on", [o, o], [o, o]),
        ];
        let mut lowest = [[0.0; 2]; 2];
        for (what, sliders, cues) in steps {
            turn(sliders, cues);
            self.windows(1)?;
            let windows = self.windows(2)?;
            self.mixer_says(&windows, what, sliders, cues)?;
            let at = [0, 1].map(|p| Levels::at(&windows, p));
            let arrive = |on: bool, x: f64| if on { format!("{x:.1}") } else { format!("silent ({x:.1})") };
            self.say(&format!(
                "  {what}: in the room A is {}, B {}; in the headphones A is {}, B {} dB",
                arrive(sliders[0] > 0.0, at[0].high[0].max(at[0].high[1])),
                arrive(sliders[1] > 0.0, at[1].high[0].max(at[1].high[1])),
                arrive(cues[0] > 0.0, at[0].high[2].max(at[0].high[3])),
                arrive(cues[1] > 0.0, at[1].high[2].max(at[1].high[3])),
            ));
            lowest = [0, 1].map(|p| [at[p].low[0], at[p].low[2]]);
        }
        // Then one slider closes in five steps, while everything goes on.
        let mut before = lowest[1][0];
        for place in [0.8, 0.6, 0.4, 0.2, 0.0] {
            turn([o, place], [o, o]);
            let w = self.windows(1)?[0];
            self.still_mixer(&w)?;
            let [room, a, phones] = [w.ins[0].at[1], w.ins[0].at[0], w.ins[2].at[1]].map(|x| db(x.into()));
            if room > before + 0.5 {
                return no("The room gets louder while a slider closes", "That is a mistake in this program");
            }
            if (a - lowest[0][0]).abs() > 1.0 || (phones - lowest[1][1]).abs() > 1.0 {
                return no(
                    "While slider B closes, player A or the headphones change too",
                    "That is a mistake in this program",
                );
            }
            before = room;
        }
        let windows = self.windows(2)?;
        self.mixer_says(&windows, "Slider B just closed", [o, x], [o, o])?;
        self.say("  While slider B closed, the room lost B step by step, and A and the headphones stayed.");
        self.order(Order::Silence)?;
        Ok(())
    }

    fn still_mixer(&mut self, w: &Window) -> Done {
        if w.playing == Playing::Mixer {
            return Ok(());
        }
        no("The two notes of our mixer ended early", "The card stumbled. Begin again")
    }

    fn mixer_says(&mut self, windows: &[Window], what: &str, sliders: [f32; 2], cues: [f32; 2]) -> Done {
        for w in windows {
            self.still_mixer(w)?;
        }
        // First the numbers that the card got. Here silent means exactly 0.
        for (pair, open, name) in [(0, sliders, "room"), (2, cues, "headphones")] {
            let peak = windows.iter().flat_map(|w| &w.outs[pair..pair + 2]).map(|s| s.peak).fold(0.0, f32::max);
            if open == [0.0; 2] && peak != 0.0 {
                return no(
                    format!("{what}: the {name} should have nothing, and this program sent {:.1} dB", db(peak.into())),
                    "That is a mistake in this program, and not in the card",
                );
            }
        }
        for (pitch, player) in ["Player A", "Player B"].into_iter().enumerate() {
            let sent = Levels::of(windows, |w, i| w.outs[i].at[pitch]);
            let mut moves = vec![];
            for (open, pair) in [(sliders, [1, 2]), (cues, [3, 4])] {
                if open[pitch] > 0.0 {
                    moves.extend(pair);
                } else if sent.high[pair[0] - 1].max(sent.high[pair[1] - 1]) > SILENT {
                    return no(
                        format!("{what}: this program sent {player} to outputs {} and {}", pair[0], pair[1]),
                        "That is a mistake in this program, and not in the card",
                    );
                }
            }
            self.judge(windows, pitch, &moves, &format!("{what}: {player}"), |_| {
                "The program sent the right numbers, so it is the card or a cable: MONITOR on B, MIX at PB, and cable 1 from \
                 PLAYBACK OUTPUTS A to INPUT 1 and 2"
                    .into()
            })?;
        }
        Ok(())
    }

    /// Whether there is this player. It is asked once.
    fn has_player(&mut self, p: usize) -> Done {
        let name = ["A", "B"][p];
        let there = match self.players[p] {
            Some(there) => there,
            None => {
                self.ask_word(
                    &format!(
                        "Is there a player {name}, with the notes of `card-check --notes FOLDER` on it? Any device that plays \
                         files is one"
                    ),
                    Does::HasPlayer(p),
                    &["yes", "no"],
                )? == "yes"
            }
        };
        self.players[p] = Some(there);
        if there { Ok(()) } else { Err(Stop::Skip(format!("There is no player {name} here."))) }
    }

    fn player(&mut self, p: usize) -> Done {
        self.has_player(p)?;
        let name = ["A", "B"][p];
        let cables = [Cables::PlayerA, Cables::PlayerB][p];
        self.set(Setup { cables, ..Setup::REST })?;
        self.quiet()?;
        self.look(Eye::SourceVolume)?;
        let first = 2 * p + 1;
        let mut loud = [0.0; 2];
        for side in 0..2 {
            let (input, other) = (first + side, first + 1 - side);
            let word = ["left", "right"][side];
            let mut before = None;
            for quieter in [0.0, 20.0] {
                let file = format!("{}-{word}{}.wav", name.to_lowercase(), if quieter > 0.0 { "-quiet" } else { "" });
                let mut notes = [[None; 2]; 2];
                notes[p][side] = Some(-quieter);
                self.enter(&format!("Play {file} on player {name}. When it plays, press Enter."), Does::Notes(notes))?;
                let windows = self.windows(2)?;
                let level = Levels::at(&windows, p);
                let what = format!("The {word} side of player {name}");
                let (here, there) = (level.low[input - 1], level.high[other - 1]);
                if there > here - APART {
                    return no(
                        format!(
                            "{what} should be on INPUT {input} alone. It has {here:.1} dB, and INPUT {other} has {there:.1} dB"
                        ),
                        "Left and right are changed over, the player plays both sides the same (mono), or the wrong file plays",
                    );
                }
                if here < MOVES {
                    return no(format!("{what} doesn't arrive on INPUT {input}: {here:.1} dB"), LOOK_CABLE);
                }
                for i in (1..=FOUR).filter(|i| *i != input && *i != other) {
                    if level.high[i - 1] > SILENT {
                        return no(
                            format!("{what} also reaches INPUT {i}: {:.1} dB", level.high[i - 1]),
                            "The cables of the two players are mixed up, or MIX isn't at PB",
                        );
                    }
                }
                if let Some(before) = before {
                    let less: f64 = before - here;
                    if (less - 20.0).abs() > RATIO {
                        return no(
                            format!("The file that is 20 dB quieter arrives {less:.1} dB quieter on INPUT {input}"),
                            "The loud one is cut: the player is too loud for the card, or a GAIN knob is up. Or the player changes \
                             the volume by itself",
                        );
                    }
                } else {
                    loud[side] = here;
                }
                before = Some(here);
                self.say(&format!("  {what}: {here:.1} dB on INPUT {input}, and {there:.1} dB on INPUT {other}"));
            }
            let sockets = [["INPUT 1", "INPUT 2"], ["INPUT 3", "INPUT 4"]];
            let players = [["player A, left", "player A, right"], ["player B, left", "player B, right"]];
            self.row(sockets[p][side], players[p][side], "its loudest note".into(), loud[side]);
        }
        self.say(&format!(
            "  Left and right are {:.1} dB apart. The mixer's trim can make them equal, and never the GAIN knobs.",
            (loud[0] - loud[1]).abs()
        ));
        self.all_notes_off()
    }

    fn all_notes_off(&mut self) -> Done {
        self.enter(
            "Stop the note, and put every volume of the player at its lowest place. Then press Enter.",
            Does::Notes([[None; 2]; 2]),
        )?;
        self.quiet().map(|_| ())
    }

    fn player_gone(&mut self, pulls: usize) -> Done {
        self.has_player(0)?;
        self.has_player(1)?;
        self.both_play()?;
        for p in 0..2 {
            let (name, other) = (["A", "B"][p], 1 - p);
            let windows = self.windows(2)?;
            let usual = Levels::at(&windows, p);
            let steady = Levels::at(&windows, other);
            let mine = [2 * p, 2 * p + 1];
            let theirs = [2 * other, 2 * other + 1];
            for i in mine {
                self.hands[i] = true;
            }
            let (gone, ends) = (Cell::new(false), Cell::new(0));
            let mut watch = |w: &Window| {
                let at = db(w.ins[mine[0]].at[p].into()).max(db(w.ins[mine[1]].at[p].into()));
                let now = at < usual.low[mine[0]] - 20.0;
                ends.set(ends.get() + usize::from(now && !gone.get()));
                gone.set(now);
                for i in theirs {
                    let it = &w.ins[i];
                    let x = db(it.at[other].into());
                    if (x - steady.low[i]).abs() > 1.0 || it.low < 0.5 * it.at[other] {
                        return no(
                            format!(
                                "INPUT {} belongs to the other player, and it changed: {x:.1} dB, with a gap or a click",
                                i + 1
                            ),
                            "The two players share something: a supply, a ground, or a plug that was touched",
                        );
                    }
                    // And in the mix that this mixer would play, the other one goes on.
                    if db(w.mix[i % 2].at[other].into()) < SILENT {
                        return no("The other player left the mix too", "That is a mistake in this program");
                    }
                }
                Ok(())
            };
            let question = format!(
                "Pull both plugs of player {name} out of the card, wait 2 seconds, put them back, wait 2 seconds. {pulls} times. \
                 Then press Enter."
            );
            self.enter_and_watch(&question, Does::PullPlayer(p, pulls), &mut watch)?;
            self.enter_and_watch(
                &format!("Now switch player {name} off, or stop it the hard way. Then press Enter."),
                Does::SwitchOff(p),
                &mut watch,
            )?;
            for w in self.windows(2)? {
                watch(&w)?;
            }
            let (ended, silent) = (ends.get(), gone.get());
            self.enter_and_watch(
                &format!(
                    "Switch player {name} on again, and play {}-both-quiet.wav. Then press Enter.",
                    name.to_lowercase()
                ),
                Does::SwitchOn(p),
                &mut watch,
            )?;
            if !silent {
                return no(
                    format!("Player {name} is off, and still arrives"),
                    "It isn't the player that is plugged in there",
                );
            }
            if ended < pulls + 1 {
                return no(
                    format!("Player {name} ended {ended} times, and {} times were asked for", pulls + 1),
                    "The plugs weren't out for 2 seconds each time, or the wrong ones were pulled",
                );
            }
            self.settle()?;
            self.say(&format!("  Player {name} went {ended} times. The other one played on, without a gap."));
        }
        self.all_notes_off()
    }

    fn both_play(&mut self) -> Done {
        self.set(Setup { cables: Cables::Players, ..Setup::REST })?;
        self.quiet()?;
        for channel in Channel::ALL {
            // The mix goes to the log and to the sound file, and never to the card.
            self.desk.link().listen.turn(Control::Slider(channel), 1.0);
        }
        let quiet = [Some(-20.0); 2];
        self.enter(
            "Play a-both-quiet.wav on player A, and b-both-quiet.wav on player B. Turn their volumes down, but not to nothing. \
             When both play, press Enter.",
            Does::Notes([quiet; 2]),
        )?;
        let windows = self.windows(2)?;
        for p in 0..2 {
            let level = Levels::at(&windows, p);
            for i in [2 * p, 2 * p + 1] {
                if level.low[i] < PLAYING {
                    return no(
                        format!("INPUT {} has {:.1} dB, and this check needs {PLAYING:.0}", i + 1, level.low[i]),
                        "The player doesn't play, is too quiet, or its cable isn't in",
                    );
                }
            }
        }
        Ok(())
    }

    fn card_gone(&mut self, pulls: usize) -> Done {
        let players = self.has_player(0).and_then(|()| self.has_player(1));
        match players {
            Ok(()) => self.both_play()?,
            Err(Stop::Skip(_)) => {
                self.set(Setup::REST)?;
                self.say("  There aren't two players, so this check only looks at the card.");
            }
            Err(other) => return Err(other),
        }
        let playing = players.is_ok();
        let mut turns = vec![(Pull::Usb, "the USB cable of the card"); pulls];
        turns.push((Pull::Supply, "the supply of the card, and not its USB cable"));
        turns.push((Pull::Both, "the USB cable and the supply of the card"));
        for (pull, what) in turns {
            let losses = self.last.map_or(0, |w| w.view.losses);
            self.back = None;
            self.may_go = true;
            self.hands = [true; FOUR];
            self.enter(&format!("Pull out {what}. Then press Enter."), Does::PullOut(pull))?;
            let windows = self.windows(2)?;
            let gone = windows.iter().any(|w| w.view.card != Card::Running);
            if gone && windows.iter().any(|w| w.view.card != Card::Running && w.view.levels.is_some()) {
                return no("The card is gone, and the program still shows levels", "That is a mistake in this program");
            }
            if !gone && pull != Pull::Supply {
                return no(
                    "The cable is out, and the card still runs",
                    "It was another cable, or this is another card",
                );
            }
            self.enter(&format!("Put it back: {what}. Then press Enter."), Does::PutBack(pull))?;
            if gone {
                let mut patience = 120;
                while self.back.is_none() {
                    if self.next()?.is_some() {
                        patience -= 1;
                    }
                    if patience == 0 {
                        let why = self.desk.link().why.lock().map(|w| w.clone()).unwrap_or_default();
                        return no(
                            "The card didn't come back within a minute",
                            format!("At the last try: {}", why.trim_end_matches('.')),
                        );
                    }
                }
            }
            // The first seconds after it came back don't count.
            self.windows(6)?;
            self.may_go = false;
            self.settle()?;
            let last = self.windows(2)?[1];
            let now = last.view.losses;
            if now != losses + u64::from(gone) {
                return no(
                    format!("The card was away once, and the program counts {}", now - losses),
                    "It came and went more than once. A plug that is loose, or a supply that is too weak",
                );
            }
            if let Some(back) = self.back.take() {
                self.same_card(&back)?;
            }
            if last.playing != Playing::Nothing || last.outs.iter().any(|s| s.peak > 0.0) {
                return no("The card is back, and this program plays something", "That is a mistake in this program");
            }
            if playing {
                for p in 0..2 {
                    if db(last.ins[2 * p].at[p].into()) < PLAYING {
                        return no(
                            format!("Player {} isn't there again", ["A", "B"][p]),
                            "Its note ended, or a plug is out",
                        );
                    }
                }
            }
            let how = if gone { "went and came back as the same card" } else { "went on without its supply" };
            self.say(&format!("  The card {how}. Nothing played by itself."));
        }
        if playing { self.all_notes_off() } else { Ok(()) }
    }

    fn same_card(&self, back: &Facts) -> Done {
        if back.outs < FOUR || back.ins < FOUR {
            return no(
                format!("The card came back with {} inputs and {} outputs", back.ins, back.outs),
                "Pull it out, wait 10 seconds, and put it back. If it stays like this, the card or its cable is wrong",
            );
        }
        // Read now, some seconds after it came back: Linux may first have to put them where they were.
        let now = (self.desk.link().volumes)();
        if now != self.volumes {
            return no(
                format!("The volume controls of Linux moved. Before: {}. Now: {}", names(&self.volumes), names(&now)),
                "Another program of this computer sets them. Switch it off",
            );
        }
        // Linux may give it another short name. The USB number is what counts.
        if (Facts { name: self.first.name.clone(), ..back.clone() }) != self.first {
            return no(format!("The card came back as something else: {back}"), "Pull it out and put it back");
        }
        Ok(())
    }
}

fn names(volumes: &[String]) -> String {
    if volumes.is_empty() { "none".into() } else { volumes.join(", ") }
}

/// The likely reason, from which inputs have the note.
fn likely(check: Id, output: usize, moves: &[usize], got: [bool; FOUR]) -> &'static str {
    let has = |i: usize| got[i - 1];
    let other_side = |i: usize| if i % 2 == 1 { i + 1 } else { i - 1 };
    let missing = moves.iter().copied().find(|i| !has(*i));
    // The end of check 6 sees MIX as check 4 does.
    let sees_mix = check == Id::Mix || (check == Id::Leak && moves == [1, 3]);
    if sees_mix && output == 3 && has(4) {
        return "The switch MONO is pressed";
    }
    if check == Id::Mix && output >= 3 && moves.len() == 1 && missing.is_none() {
        return "MIX isn't quite at its end PB. Turn it until it stops";
    }
    if check == Id::Leak && moves == [1, 3] && missing == Some(3) && has(1) {
        return "MIX doesn't stand at IN, so nobody turned it while the notes played, and this check knows nothing about the \
                room. Or MONITOR isn't on A";
    }
    if check == Id::Mix && missing == Some(3) && has(1) {
        return "This check can't see MIX on this card. Nobody turns anything up to make it pass: the plan stops here until \
                there is a better check";
    }
    if matches!(check, Id::Phones | Id::Leak) && output <= 2 && (has(3) || has(4)) {
        return "The switch MONITOR is on A. It belongs on B (pressed)";
    }
    match missing {
        Some(i) if has(other_side(i)) && !moves.contains(&other_side(i)) => {
            "Left and right are changed over at one end of the cable. White is left"
        }
        Some(_) if got.contains(&true) => {
            "The plugs are in other sockets: look at A and B of PLAYBACK OUTPUTS, and at the numbers of the inputs"
        }
        Some(_) => LOOK_CABLE,
        None if output >= 3 && check == Id::Room => {
            "The cable is in PLAYBACK OUTPUTS B. It belongs in A. Or the card has its outputs in another order"
        }
        None => "Two sockets of the card aren't apart from each other. Look at MIX, MONITOR and MONO first",
    }
}

/// What each socket plays, as a small table. Empty when nothing was measured.
pub fn map(report: &Report) -> String {
    if report.map.is_empty() {
        return String::new();
    }
    let mut text = format!("\n{:<27}{:<30}{:<20}{:>9}\n", "Socket", "Measured to be", "Measured with", "Level");
    for Row { socket, is, through, level } in &report.map {
        let _ = writeln!(text, "{socket:<27}{is:<30}{through:<20}{level:>6.1} dB");
    }
    text
}
