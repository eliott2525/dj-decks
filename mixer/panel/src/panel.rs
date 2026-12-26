//! Everything on the panel together.

use crate::effect::Effect;
use crate::hand::{HAND_MS, Hand, Kind, SLIDER_MS};
use crate::lights::{held, level};
use crate::say::{Say, Says};
use crate::{Marks, Micros};
use board_message::mixer::{Fault, KNOBS, Key, Knob, News, Orders};
use mixer_core::{Channel, Control};

const CONTROLS: usize = Control::ALL.len();

/// The knobs, sliders, buttons and switches of the mixer, as the mixer should have them.
#[derive(Debug, Clone)]
pub struct Panel {
    marks: Marks,
    wires: [Wire; KNOBS + 1],
    /// Cue of A and of B.
    cues: [bool; 2],
    effect: Effect,
    /// The buttons that are down, one bit for each [`Key`]. A press that is told twice is one press.
    down: u16,
    /// The converter doesn't answer, so the knobs can move without being seen.
    blind: bool,
    /// The moment at which it answered again. What is told for this moment was moved while nobody saw it.
    saw: Option<Micros>,
    /// When everything last moved.
    last: Option<Micros>,
    /// What the mixer was told. Nothing until it was told once.
    told: [Option<f32>; CONTROLS],
    says: Says,
}

fn kind(knob: Knob) -> Kind {
    match knob {
        // The filter takes something away on both sides, Blend changes one sound for another, and LEVEL/DEPTH takes the
        // track away from the middle on.
        Knob::FilterA | Knob::FilterB | Knob::Blend | Knob::Amount => Kind::Other,
        _ => Kind::Loudness,
    }
}

fn fastest(knob: Knob) -> f64 {
    if matches!(knob, Knob::SliderA | Knob::SliderB) { SLIDER_MS } else { HAND_MS }
}

/// One control and the knob that moves it.
#[derive(Debug, Clone)]
struct Wire {
    knob: Knob,
    control: Control,
    hand: Hand,
}

impl Wire {
    fn new(knob: Knob, control: Control) -> Self {
        Self { knob, control, hand: Hand::new(control.range(), kind(knob), fastest(knob)) }
    }

    /// The place of its knob in a number that has one bit for each.
    fn bit(&self, yes: bool) -> u16 {
        u16::from(yes) << self.knob.number()
    }
}

/// [`Knob::Amount`] moves both effects, so that the one that rings out follows the knob too. Each of them goes its own way
/// there, because a script can have put them in different places.
fn wires() -> [Wire; KNOBS + 1] {
    use Channel::{A, B};
    [
        (Knob::GainA, Control::Gain(A)),
        (Knob::HighA, Control::High(A)),
        (Knob::MidA, Control::Mid(A)),
        (Knob::LowA, Control::Low(A)),
        (Knob::FilterA, Control::Filter(A)),
        (Knob::SliderA, Control::Slider(A)),
        (Knob::GainB, Control::Gain(B)),
        (Knob::HighB, Control::High(B)),
        (Knob::MidB, Control::Mid(B)),
        (Knob::LowB, Control::Low(B)),
        (Knob::FilterB, Control::Filter(B)),
        (Knob::SliderB, Control::Slider(B)),
        (Knob::Main, Control::Main),
        (Knob::Blend, Control::Blend),
        (Knob::Phones, Control::Phones),
        (Knob::Amount, Control::EchoAmount),
        (Knob::Amount, Control::ReverbAmount),
    ]
    .map(|(knob, control)| Wire::new(knob, control))
}

impl Panel {
    /// Everything off, and no knob is known.
    pub fn new(marks: Marks) -> Self {
        Self {
            marks,
            wires: wires(),
            cues: [false; 2],
            effect: Effect::new(),
            down: 0,
            blind: false,
            saw: None,
            last: None,
            told: [None; CONTROLS],
            says: Says::default(),
        }
    }

    /// Whether every knob has said where it stands. Until then `turn` gets nothing, and nothing may be heard (rule 117).
    pub fn is_known(&self) -> bool {
        self.wires.iter().all(|wire| wire.hand.is_known())
    }

    /// Whether some control isn't yet where its knob is. Then [`Panel::tick`] should come every millisecond.
    pub fn is_walking(&self) -> bool {
        self.wires.iter().any(|wire| wire.hand.is_walking())
    }

    /// The next sentence for a person, until there is none.
    pub fn says(&mut self) -> Option<Say> {
        self.says.next()
    }

    /// Somebody else had the controls until now, and the mixer can be heard. So nothing may jump: every control starts from
    /// where the mixer has it, and goes to its knob as after a cable that was out (rule 126). Only before any knob is known.
    pub fn takes_over(&mut self, at: impl Fn(Control) -> f32) {
        for wire in &mut self.wires {
            wire.hand.starts(at(wire.control).into());
        }
        self.cues = [Channel::A, Channel::B].map(|channel| at(Control::Cue(channel)) > 0.5);
    }

    /// A script has put a control here, and the mixer has it there already. The last word counts, so it stays until somebody
    /// moves the knob or presses the button. The effect's switches and buttons go on from where they were.
    pub fn put_aside(&mut self, control: Control, value: f32) {
        if !value.is_finite() {
            return;
        }
        match control {
            Control::Cue(channel) => {
                let [cue_a, cue_b] = &mut self.cues;
                *if channel == Channel::A { cue_a } else { cue_b } = value > 0.5;
            }
            _ => match self.wires.iter_mut().find(|wire| wire.control == control) {
                Some(wire) => wire.hand.put_aside(value.into()),
                None => return,
            },
        }
        // It isn't told again. The script may have moved it once more by now.
        if let Some((told, _)) = self.told.iter_mut().zip(Control::ALL).find(|(_, one)| *one == control) {
            *told = Some(value);
        }
    }

    /// Something happened on the board. `turn` gets each number that the mixer has to know now.
    pub fn news(&mut self, news: &News, now: Micros, turn: &mut impl FnMut(Control, f32)) {
        match *news {
            News::Here { places, choice, flags, .. } => {
                // What was held is held no more, and what is down now does nothing until a finger let go of it (rule R5).
                self.down = 0;
                self.saw = None;
                self.effect.chosen(choice);
                self.blind = places.is_none();
                if let Some(places) = places {
                    let mut walks = 0;
                    for (knob, place) in Knob::ALL.into_iter().zip(places) {
                        walks |= self.found(knob, place);
                    }
                    self.says.add(Say::Here { flags, walks });
                } else {
                    self.says.add(Say::Blind);
                }
            }
            News::Moved { knob, place, at } => {
                if std::mem::replace(&mut self.blind, false) {
                    self.saw = Some(at);
                    // The board names only the knobs that moved meanwhile. All others stand where they stood.
                    let mut walks = 0;
                    for wire in &mut self.wires {
                        let walk = wire.hand.seen_again();
                        walks |= wire.bit(walk);
                    }
                    self.says.add(Say::Sees { walks });
                }
                if self.saw == Some(at) {
                    let walk = self.found(knob, place);
                    self.says.walks_too(walk);
                } else {
                    let value = self.marks.value(knob, place);
                    self.wires.iter_mut().filter(|wire| wire.knob == knob).for_each(|wire| wire.hand.moved(value));
                }
            }
            News::Down { key, at } => {
                let bit = 1 << key.number();
                if self.down & bit == 0 {
                    self.down |= bit;
                    self.press(key, at);
                }
            }
            News::Up { key, .. } => self.down &= !(1 << key.number()),
            News::Turned { clicks, at } => self.effect.turn(clicks, at, self.taps()),
            News::Chosen { choice, .. } => self.effect.chosen(choice),
            News::Fault(fault) => {
                if fault == Fault::NoKnobs {
                    self.blind = true;
                    self.hold();
                }
                self.says.add(Say::Fault(fault));
            }
            News::Gone(away) => {
                self.down = 0;
                self.hold();
                self.says.add(Say::Gone(away));
            }
        }
        self.tick(now, turn);
    }

    /// Time goes by. Every control moves on, and `turn` gets those that did. It should come at least every 10 ms.
    pub fn tick(&mut self, now: Micros, turn: &mut impl FnMut(Control, f32)) {
        let since = self.last.replace(now).map_or(0, |last| now.saturating_sub(last));
        for wire in &mut self.wires {
            wire.hand.step(since);
        }
        if !self.is_known() {
            return;
        }
        for (i, control) in Control::ALL.into_iter().enumerate() {
            let Some(value) = self.value(control) else { continue };
            if let Some(told) = self.told.get_mut(i).filter(|told| **told != Some(value)) {
                *told = Some(value);
                turn(control, value);
            }
        }
    }

    /// Nobody hears the mixer now: it starts, or it stood still. So every control is at once where its knob is. The next
    /// [`Panel::tick`] tells it to the mixer, all of it, also what it knew before.
    pub fn silent(&mut self) {
        self.wires.iter_mut().for_each(|wire| wire.hand.jump());
        self.told = [None; CONTROLS];
    }

    /// What the board should show. `meters` are the ones of `mixer_live::Shared::meters`: both channels, the room, the
    /// headphones, and what the limiters of the room and the headphones leave.
    pub fn orders(&self, meters: [f32; 6], request: u16) -> Orders {
        let [a, b, room, _, left, _] = meters;
        let light = |key: Key, on: bool| u16::from(on) << key.number();
        let [cue_a, cue_b] = self.cues;
        let (beat, time) = self.effect.shown();
        Orders {
            request,
            on: light(Key::CueA, cue_a) | light(Key::CueB, cue_b) | light(Key::Effect, self.effect.on),
            blink: light(Key::Effect, self.effect.on),
            // The mixer has one number for the room, so both of its columns show it.
            levels: [a, b, room, room].map(level),
            held: held(left),
            choice: self.effect.choice,
            beat,
            tempo: (self.effect.tempo * 10.0).round() as u16,
            time,
        }
    }

    fn hold(&mut self) {
        self.wires.iter_mut().for_each(|wire| wire.hand.hold());
    }

    /// The knob was found at this place. Gives its bit when it walks there.
    fn found(&mut self, knob: Knob, place: u16) -> u16 {
        let value = self.marks.value(knob, place);
        let mut walks = 0;
        for wire in self.wires.iter_mut().filter(|wire| wire.knob == knob) {
            let walk = wire.hand.found(value);
            walks |= wire.bit(walk);
        }
        walks
    }

    fn taps(&self) -> bool {
        self.down & 1 << Key::Tap.number() != 0
    }

    fn press(&mut self, key: Key, at: Micros) {
        let [cue_a, cue_b] = &mut self.cues;
        match key {
            Key::CueA => *cue_a = !*cue_a,
            Key::CueB => *cue_b = !*cue_b,
            Key::Effect => self.effect.press(),
            Key::Tap => self.effect.tap(at),
            Key::Shorter => self.effect.beat(false, self.taps()),
            Key::Longer => self.effect.beat(true, self.taps()),
            // On a DJM this knob can't be pushed.
            Key::Time => {}
        }
    }

    /// The number for a control, or nothing when no knob moves it: the two settings.
    fn value(&self, wanted: Control) -> Option<f32> {
        let [cue_a, cue_b] = self.cues;
        let of = match wanted {
            Control::Cue(Channel::A) => Some(f64::from(u8::from(cue_a))),
            Control::Cue(Channel::B) => Some(f64::from(u8::from(cue_b))),
            _ => self.effect.value(wanted).or_else(|| {
                let wire = self.wires.iter().find(|wire| wire.control == wanted);
                wire.map(|wire| wire.hand.now())
            }),
        };
        of.map(|value| value as f32)
    }
}
