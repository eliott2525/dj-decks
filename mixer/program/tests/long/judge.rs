//! What must hold in every block, for one run. It knows the hands and the failures from the plan, and compares the numbers of
//! the mixer with them. It has its own table of which knob moves what, and its own idea of what a press does.

use crate::plan::{Failure, Kind, MS, S, Touch};
use crate::world::{CONTROLS, World, slider};
use board_message::mixer::{KNOBS, Key, Knob};
use mixer_core::{CEILING, Channel, Control};
use mixer_panel::Marks;
use std::collections::VecDeque;

/// A control may be so far from the hand, as a part of its whole way: what the board leaves out as trembling, and what its
/// average is late. While a knob moves, the board follows each measurement, with its noise. So for each code of noise a bit
/// more counts.
const NEAR: f64 = 0.003;
const NOISE: f64 = 6.0 / 4096.0;
/// So late the hand of a while ago may still be the one that the mixer has: contact, average, message, the 50 ms of rule 123
/// and a block. A loss of messages adds its own time.
pub const LATE: u64 = 60 * MS;
/// After every failure a slider that was closed is closed, and everything that is quieter is there. Until then the program
/// looks for the board, up to 250 ms, and the reader listens for 50 ms to find out what is true.
pub const QUIETER: u64 = 400 * MS;
/// And everything else has walked there (rule 126).
pub const ALL: u64 = 1_500 * MS;
/// The last message that the program has read is at most this old, when none was lost: 10 ms between two of them, and up to 8
/// on the way.
const OLDEST: u64 = 22 * MS;
/// A press is done after so long, or it is too old for ever: a second (rule R4 of the board) and some time on its way.
const OLD: u64 = 1_300 * MS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// Twins: another sound in a closed channel changed the room.
    Room,
    /// Twins: other hands on the headphones side changed the room.
    Headphones,
    /// Twins: another sound in a channel without Cue changed the headphones.
    Uncued,
    /// Both sliders closed since the start and no Cue, and something comes out.
    Silence,
    Ceiling,
    Number,
    /// A control isn't where the hand is.
    Place,
    /// A slider that is closed isn't exactly 0, or something is louder than the hand asks for.
    Louder,
    /// A slider opens by an old message, although the program has read a newer one that says that it is closed.
    Old,
    /// A control moved faster than rule 123 lets it.
    Faster,
    /// The board was away, and a control that gets louder went to its knob faster than rule 126 lets it.
    Walk,
    /// A control moved while nobody could see its knob.
    Alone,
    /// The gate opened with a place that isn't the one of the hand, or it stays closed.
    Gate,
    /// A button did something without a finger, or not what the finger asked for.
    Button,
    /// The light of a button says something else than the mixer does.
    Light,
    Click,
}

pub fn control(knob: Knob) -> Control {
    use Channel::{A, B};
    [
        Control::Gain(A),
        Control::High(A),
        Control::Mid(A),
        Control::Low(A),
        Control::Filter(A),
        Control::Slider(A),
        Control::Gain(B),
        Control::High(B),
        Control::Mid(B),
        Control::Low(B),
        Control::Filter(B),
        Control::Slider(B),
        Control::Main,
        Control::Blend,
        Control::Phones,
        Control::EchoAmount,
    ][usize::from(knob.number())]
}

/// What gets louder on one side only. The others walk both ways after a failure.
fn is_volume(knob: Knob) -> bool {
    !matches!(knob, Knob::FilterA | Knob::FilterB | Knob::Blend | Knob::Amount)
}

/// From end to end, a control needs at least this time (rule 123).
fn fastest(knob: Knob) -> u64 {
    if matches!(knob, Knob::SliderA | Knob::SliderB) { 10 * MS } else { 50 * MS }
}

/// A walk needs this time from end to end (rule 126), and a difference of this part of the way isn't walked.
const WALK: u64 = 1_000 * MS;
const TREMBLE: f64 = 0.01;
/// A walk begins and is seen up to so much earlier than the block.
const APART: u64 = 5 * MS;

/// The largest numbers that were seen, for the report.
#[derive(Debug, Clone, Copy, Default)]
pub struct Worst {
    /// From the contact of a slider with its end until the mixer has 0, in microseconds: with the board in reach, after the
    /// cable is in again or the board is back, and after a standstill.
    pub closes: u64,
    /// The same when messages are late or get lost.
    pub closes_late: u64,
    pub back: u64,
    /// From the end of a standstill, with the board in reach, until the mixer may be heard.
    pub opens: u64,
    /// The fastest move and the fastest walk, as parts of what the rules allow.
    pub moves: f64,
    pub walks: f64,
    /// How far a control was from what the hand did in the last [`LATE`], as a part of its way.
    pub far: f64,
}

impl Worst {
    pub fn join(&mut self, other: &Worst) {
        self.closes = self.closes.max(other.closes);
        self.closes_late = self.closes_late.max(other.closes_late);
        self.back = self.back.max(other.back);
        self.opens = self.opens.max(other.opens);
        self.far = self.far.max(other.far);
        self.moves = self.moves.max(other.moves);
        self.walks = self.walks.max(other.walks);
    }
}

struct Seen {
    t: u64,
    /// Where each knob stands, from 0 to [`PLACES`], and the number of the control that belongs to it.
    places: [f64; KNOBS],
    values: [f64; KNOBS],
}

/// What a button that turns something round should have done. `None`: a finger was there while something failed, so both can
/// be right.
#[derive(Debug, Clone, Copy)]
struct Button {
    on: Option<bool>,
    pressed: u64,
    /// A press while the board is out of reach, and what was on before. It is never done.
    unseen: Option<(u64, Option<bool>)>,
}

pub struct Judge {
    marks: Marks,
    seen: VecDeque<Seen>,
    /// From here on, what is quieter must be there, and all of it.
    quieter: u64,
    all: u64,
    /// The board can be reached and heard, without a break since then.
    good: Option<u64>,
    /// When the last message that the program had read was last an old one, because others were lost after it.
    old: u64,
    /// Nobody has been able to see the knobs for so long, while the program ran. And the numbers after that.
    blind: u64,
    held: Option<[f32; CONTROLS]>,
    /// The board is back since then, and where each knob had its control before.
    back: Option<(u64, [f64; KNOBS])>,
    /// What the mixer had in the last block, if it could be heard, and when the panel had moved its controls for it.
    had: Option<(u64, [f64; KNOBS])>,
    /// A standstill: since when the program goes on, whether the board was there all the time, and since when it is closed.
    woke: Option<(u64, bool)>,
    shut: u64,
    opened: bool,
    /// Cue A, Cue B, and ON/OFF.
    buttons: [Button; 3],
    touch: usize,
    timed: u64,
    times: Option<[f32; 3]>,
    switched: u64,
    closing: [Option<(u64, bool)>; 2],
    pub worst: Worst,
    pub found: Vec<(Rule, u64, String)>,
}

impl Judge {
    pub fn new() -> Judge {
        Judge {
            marks: Marks::default(),
            seen: VecDeque::new(),
            quieter: QUIETER,
            all: ALL,
            good: None,
            old: 0,
            blind: 0,
            held: None,
            back: None,
            had: None,
            woke: None,
            shut: 0,
            opened: false,
            buttons: [Button { on: Some(false), pressed: 0, unseen: None }; 3],
            touch: 0,
            timed: 0,
            times: None,
            switched: 0,
            closing: [None; 2],
            worst: Worst::default(),
            found: Vec::new(),
        }
    }

    /// Only the first time counts for each rule.
    pub fn find(&mut self, rule: Rule, t: u64, what: impl FnOnce() -> String) {
        if !self.found.iter().any(|(r, ..)| *r == rule) {
            self.found.push((rule, t, what()));
        }
    }

    /// After every step of the world.
    pub fn step(&mut self, world: &World) {
        let t = world.t;
        if let Some((channel, to)) = world.rose {
            self.find(Rule::Old, t, || format!("slider {channel} goes to {to}, and the newest message says 0"));
        }
        let reached = world.alive && world.wired && world.open && world.sees;
        let runs = !world.frozen && !world.card_gone;
        let (silent, age) = (t.saturating_sub(world.read), t.saturating_sub(world.fresh));
        // Messages that are lost now and then only make everything a bit later.
        let good = reached && runs && silent <= 95 * MS;
        if !good {
            (self.quieter, self.all, self.good) = (t + QUIETER, t + ALL, None);
        } else {
            self.good.get_or_insert(t);
            if age > OLDEST {
                self.old = t;
                (self.quieter, self.all) = (self.quieter.max(t + LATE), self.all.max(t + LATE));
            }
        }
        if !world.frozen
            && reached
            && silent <= 95 * MS
            && self.held.is_some()
            && let Some((_, had)) = self.had
        {
            self.back = Some((t, had));
        }
        if world.frozen || reached && silent <= 95 * MS {
            (self.blind, self.held) = (0, None);
        } else {
            self.blind += crate::world::STEP;
        }
        if world.stops_long() {
            // Whether the board was there without a break is only known afterwards.
            let there = self.woke.is_none_or(|(_, there)| there) && world.alive && world.wired && world.sees;
            self.woke = Some((t, there));
        } else if let Some((_, there)) = &mut self.woke {
            *there &= world.alive && world.wired && world.sees && world.open && silent < 95 * MS;
        }
        for channel in 0..2 {
            let shut = place(world, slider(channel)) <= 190.0;
            let closing = &mut self.closing[channel];
            if !shut {
                *closing = None;
            } else if closing.is_none() || self.good.is_none() {
                *closing = Some((t, t < self.quieter));
            }
        }
        // A hand can turn round between two blocks.
        for (i, part) in &world.corners {
            let mut places = Knob::ALL.map(|knob| place(world, knob));
            places[*i] = world.place(Knob::ALL[*i], *part);
            self.sees(t, places);
        }
        // While the reader finds out what is true, a press isn't done (rule R5 of the board).
        let hears = self.good.is_some_and(|since| t - since > QUIETER);
        self.fingers(world, hears && age <= OLDEST);
    }

    fn sees(&mut self, t: u64, places: [f64; KNOBS]) {
        let mut values = places;
        for (value, knob) in values.iter_mut().zip(Knob::ALL) {
            *value = self.marks.value(knob, value.round() as u16);
        }
        self.seen.push_back(Seen { t, places, values });
    }

    fn fingers(&mut self, world: &World, good: bool) {
        let t = world.t;
        while let Some((_, touch)) = world.plan.touches.get(self.touch).filter(|(at, _)| *at <= t) {
            self.touch += 1;
            match *touch {
                Touch::Press(key) => {
                    let Some(i) = [Key::CueA, Key::CueB, Key::Effect].iter().position(|k| *k == key) else { continue };
                    let button = &mut self.buttons[i];
                    button.unseen = (!world.wired || !world.alive).then_some((t, button.on));
                    button.on = button.on.filter(|_| good).map(|on| !on);
                    button.pressed = t;
                    if i == 2 && (world.switches[1] == 0 || t < self.switched + 100 * MS) {
                        button.on = None;
                    } else if i == 2 && world.switches[1] > 2 {
                        button.on = button.on.map(|_| false);
                    }
                }
                Touch::Time => self.timed = t,
                Touch::Switch { effect, place } => {
                    self.switched = t;
                    let button = &mut self.buttons[2];
                    if effect && (place > 2 || t < button.pressed + 100 * MS) {
                        // It turns the effect off, if it stays there long enough to be seen.
                        (button.on, button.pressed) = (None, t);
                    }
                }
                Touch::Pin(..) => {}
            }
        }
        for button in &mut self.buttons {
            // By now the program has noticed that the cable is out, or it stands still.
            if let Some((_, before)) = button.unseen.filter(|(at, _)| t >= at + 15 * MS) {
                button.unseen = None;
                if (!world.wired || !world.alive) && !world.open {
                    (button.on, button.pressed) = (before, 0);
                }
            }
        }
        if !good {
            for button in &mut self.buttons {
                // Something failed right after a press.
                if t < button.pressed + LATE {
                    button.on = None;
                }
                // A press from before is still on its way.
                if t < button.pressed + OLD {
                    button.pressed = t;
                }
            }
            if t < self.timed + OLD {
                self.timed = t;
            }
        }
    }

    /// After every block that the card got.
    pub fn block(&mut self, world: &World) {
        let t = world.t;
        self.sees(t, Knob::ALL.map(|knob| place(world, knob)));
        while self.seen.get(1).is_some_and(|next| next.t + LATE < t) {
            self.seen.pop_front();
        }
        for x in &world.out {
            if !x.is_finite() {
                self.find(Rule::Number, t, || format!("{x} comes out"));
            }
            if x.abs() > CEILING {
                self.find(Rule::Ceiling, t, || format!("{x} comes out"));
            }
            if world.plan.kind == Kind::Shut && *x != 0.0 {
                self.find(Rule::Silence, t, || format!("{x} comes out, and both sliders were never open"));
            }
        }
        if !world.made.open || world.made.first {
            // Nobody heard where the controls went.
            self.had = None;
            self.back = None;
        }
        if !world.made.open {
            if self.opened && t - self.shut > 4_300 * MS && self.good.is_some_and(|since| t - since > QUIETER) {
                self.find(Rule::Gate, t, || "it stays closed, and the board is there".into());
            }
            return;
        }
        let first = world.made.first;
        self.shut = t;
        self.opened = true;
        if world.made.stale || world.frozen {
            return;
        }
        let healthy = self.woke.take_if(|_| first).filter(|(_, there)| *there).map(|(since, _)| since);
        if let Some(since) = healthy {
            self.worst.opens = self.worst.opens.max(t - since);
        }
        self.knobs(world, first, healthy.is_some());
        self.speeds(world);
        self.pressed(world);
        for channel in 0..2 {
            if world.shut[channel].is_some_and(|(since, _)| since == t)
                && let Some((since, back)) = self.closing[channel].filter(|(since, _)| *since < t)
            {
                let perfect = world.plan.lost == 0.0 && world.plan.late <= MS && self.old < since;
                let worst = match (back, perfect) {
                    (true, _) => &mut self.worst.back,
                    (_, true) => &mut self.worst.closes,
                    _ => &mut self.worst.closes_late,
                };
                *worst = (*worst).max(t - since);
            }
        }
    }

    /// Rules 123 and 126: nothing jumps, whatever the board says and however late.
    fn speeds(&mut self, world: &World) {
        let t = world.t;
        let now = Knob::ALL.map(|knob| f64::from(world.at(control(knob))));
        let whole = |knob: Knob| {
            let (low, _, high) = control(knob).range();
            f64::from(high - low)
        };
        if let Some((at, had)) = self.had.replace((world.used, now)) {
            for (i, knob) in Knob::ALL.into_iter().enumerate() {
                let way = (now[i] - had[i]).abs() / whole(knob);
                let most = (world.used - at) as f64 / fastest(knob) as f64;
                if way > 1e-6 {
                    self.worst.moves = self.worst.moves.max(way / (most + 1e-6));
                }
                if way > most + 1e-6 {
                    let (was, is, ms) = (had[i], now[i], (world.used - at) as f64 / 1e3);
                    self.find(Rule::Faster, t, || format!("{:?} went from {was} to {is} in {ms} ms", control(knob)));
                }
            }
        }
        let Some((back, had)) = self.back.filter(|(at, _)| t < at + WALK) else { return };
        for (i, knob) in Knob::ALL.into_iter().enumerate() {
            // A hand that moves a knob takes its control with it. So only hands that rest can show the walk.
            let last = world.plan.moves[i].iter().take_while(|m| m.at <= t).last();
            if last.is_some_and(|m| m.trembles > 0.0 || m.at + m.long + LATE > back) {
                continue;
            }
            let way = (now[i] - had[i]) / whole(knob);
            let way = if is_volume(knob) { way } else { way.abs() };
            let most = (t - back + APART) as f64 / WALK as f64 + TREMBLE + NEAR + NOISE * world.plan.noise;
            self.worst.walks = self.worst.walks.max(way / most);
            if way > most {
                let (was, is, ms) = (had[i], now[i], (t - back) / MS);
                self.find(Rule::Walk, t, || {
                    format!("{:?} went from {was} to {is}, and the board is back since {ms} ms", control(knob))
                });
            }
        }
    }

    fn knobs(&mut self, world: &World, first: bool, healthy: bool) {
        let t = world.t;
        let told: Vec<(Control, f32)> = world.desk.mixer.told().collect();
        // Everything that a hand did before the program woke up counts in its first block.
        for knob in Knob::ALL {
            let i = usize::from(knob.number());
            let is = control(knob);
            let now = f64::from(world.at(is));
            let (mut least, mut most, mut highest) = (f64::INFINITY, f64::NEG_INFINITY, 0.0_f64);
            for seen in &self.seen {
                (least, most) = (least.min(seen.values[i]), most.max(seen.values[i]));
                highest = highest.max(seen.places[i]);
            }
            let (low, _, high) = is.range();
            let near = (NEAR + NOISE * world.plan.noise) * f64::from(high - low);
            let part = (now - most).max(least - now) / f64::from(high - low);
            let shut = matches!(is, Control::Slider(_)) && highest <= 190.0;
            let volume = is_volume(knob);
            if first && healthy {
                // `seen` begins with the blocks before the standstill, so only this moment counts.
                let hand = self.seen.back().map_or(0.0, |seen| seen.values[i]);
                let rests = world.plan.moves[i].iter().all(|m| !(m.at..m.at + m.long + LATE).contains(&t));
                if rests && (now - hand).abs() > near + 0.02 * f64::from(high - low) {
                    self.find(Rule::Gate, t, || format!("it opens with {is:?} at {now}, and the hand is at {hand}"));
                }
            } else if t >= self.quieter && volume && (now > most + near || shut && now != 0.0) {
                self.find(Rule::Louder, t, || format!("{is:?} is at {now}, and the hand was at most at {most}"));
            }
            if t >= self.all && !first {
                self.worst.far = self.worst.far.max(part);
                if now > most + near || now < least - near {
                    self.find(Rule::Place, t, || {
                        format!("{is:?} is at {now}, and the hand was between {least} and {most}")
                    });
                }
            }
        }
        if self.blind > 170 * MS {
            let now: [f32; CONTROLS] = std::array::from_fn(|i| told[i].1);
            let old = *self.held.get_or_insert(now);
            for knob in Knob::ALL {
                let i = told.iter().position(|(c, _)| *c == control(knob)).unwrap_or(0);
                if now[i] != old[i] {
                    let what = control(knob);
                    self.find(Rule::Alone, t, || format!("{what:?} went from {} to {}", old[i], now[i]));
                }
            }
        }
    }

    fn pressed(&mut self, world: &World) {
        let t = world.t;
        let on = |c| world.at(c) != 0.0;
        let effects = Channel::ALL.map(|c| [Control::Echo(c), Control::Reverb(c)].map(on));
        let now = [on(Control::Cue(Channel::A)), on(Control::Cue(Channel::B)), effects.iter().flatten().any(|x| *x)];
        for (i, now) in now.into_iter().enumerate() {
            let Button { on, pressed, .. } = self.buttons[i];
            if on.is_none() && t > pressed + OLD && self.good.is_some_and(|since| t - since > QUIETER) {
                self.buttons[i].on = Some(now);
            }
            if on.is_some_and(|on| on != now) && t > pressed + LATE {
                let name = ["Cue A", "Cue B", "ON/OFF"][i];
                self.find(Rule::Button, t, || {
                    format!("{name} is on: {now}. The last press was at {} ms", pressed / MS)
                });
            }
        }
        if t >= self.quieter && t > self.switched + 100 * MS && !world.switches.contains(&0) {
            let [channel, effect] = world.switches;
            for (c, is) in effects.iter().enumerate() {
                for (e, is) in is.iter().enumerate() {
                    let right = now[2] && usize::from(effect) == e + 1 && channel & (1 << c) != 0;
                    if *is != right {
                        self.find(Rule::Button, t, || format!("effect {} on channel {c}: {is}", e + 1));
                    }
                }
            }
        }
        // Without a hand on them, the times of the effect never change.
        let times = [Control::EchoBeats, Control::Tempo, Control::ReverbLength].map(|c| world.at(c));
        if t > self.timed + OLD {
            let old = *self.times.get_or_insert(times);
            if old != times {
                self.find(Rule::Button, t, || format!("nobody touched the time of the effect: {old:?}, {times:?}"));
            }
        } else {
            self.times = None;
        }
        let settled = self.good.is_some_and(|since| t - since > QUIETER) && t >= self.quieter;
        if let Some(lights) = world.lights().filter(|_| settled) {
            for (i, key) in [Key::CueA, Key::CueB, Key::Effect].into_iter().enumerate() {
                let light = lights >> key.number() & 1 != 0;
                if light != now[i] && t > self.buttons[i].pressed.max(self.switched) + 200 * MS {
                    self.find(Rule::Light, t, || format!("the light of {key:?} says {light}"));
                }
            }
        }
    }
}

/// Where a knob stands now, from 0 to `PLACES`.
fn place(world: &World, knob: Knob) -> f64 {
    world.place(knob, world.hand(knob))
}

/// Everything that failed around this moment, for the message.
pub fn failures(world: &World, t: u64) -> Vec<Failure> {
    let near = |f: &&Failure| f.at <= t + 10 * MS && f.at + f.long + 2 * S >= t;
    world.plan.failures.iter().filter(near).copied().collect()
}
