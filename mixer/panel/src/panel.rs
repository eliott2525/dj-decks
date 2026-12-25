//! Everything on the panel together.

use crate::effect::Effect;
use crate::hand::{HAND_MS, Hand, Kind, VOLUME_MS};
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
    hands: [Hand; KNOBS],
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
    if matches!(knob, Knob::FilterA | Knob::FilterB | Knob::Amount) { HAND_MS } else { VOLUME_MS }
}

/// The first of the mixer's controls that a knob moves. [`Knob::Amount`] moves both effects, so that the one that rings out
/// follows the knob too.
fn control(knob: Knob) -> Control {
    use Channel::{A, B};
    match knob {
        Knob::GainA => Control::Gain(A),
        Knob::HighA => Control::High(A),
        Knob::MidA => Control::Mid(A),
        Knob::LowA => Control::Low(A),
        Knob::FilterA => Control::Filter(A),
        Knob::SliderA => Control::Slider(A),
        Knob::GainB => Control::Gain(B),
        Knob::HighB => Control::High(B),
        Knob::MidB => Control::Mid(B),
        Knob::LowB => Control::Low(B),
        Knob::FilterB => Control::Filter(B),
        Knob::SliderB => Control::Slider(B),
        Knob::Main => Control::Main,
        Knob::Blend => Control::Blend,
        Knob::Phones => Control::Phones,
        Knob::Amount => Control::EchoAmount,
    }
}

impl Panel {
    /// Everything off, and no knob is known.
    pub fn new(marks: Marks) -> Self {
        Self {
            marks,
            hands: Knob::ALL.map(|knob| Hand::new(control(knob).range(), kind(knob), fastest(knob))),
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
        self.hands.iter().all(Hand::is_known)
    }

    /// Whether some control isn't yet where its knob is. Then [`Panel::tick`] should come every millisecond.
    pub fn is_walking(&self) -> bool {
        self.hands.iter().any(Hand::is_walking)
    }

    /// The next sentence for a person, until there is none.
    pub fn says(&mut self) -> Option<Say> {
        self.says.next()
    }

    /// Somebody else had the controls until now, and the mixer can be heard. So nothing may jump: every control starts from
    /// where the mixer has it, and goes to its knob as after a cable that was out (rule 126). Only before any knob is known.
    pub fn takes_over(&mut self, at: impl Fn(Control) -> f32) {
        for (knob, hand) in Knob::ALL.into_iter().zip(&mut self.hands) {
            hand.starts(at(control(knob)).into());
        }
        self.cues = [Channel::A, Channel::B].map(|channel| at(Control::Cue(channel)) > 0.5);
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
                    for (knob, hand) in Knob::ALL.into_iter().zip(&mut self.hands) {
                        walks |= u16::from(hand.seen_again()) << knob.number();
                    }
                    self.says.add(Say::Sees { walks });
                }
                if self.saw == Some(at) {
                    let walk = self.found(knob, place);
                    self.says.walks_too(walk);
                } else {
                    let value = self.marks.value(knob, place);
                    if let Some(hand) = self.hands.get_mut(usize::from(knob.number())) {
                        hand.moved(value);
                    }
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
        for hand in &mut self.hands {
            hand.step(since);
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
        self.hands.iter_mut().for_each(Hand::jump);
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
        self.hands.iter_mut().for_each(Hand::hold);
    }

    /// The knob was found at this place. Gives its bit when it walks there.
    fn found(&mut self, knob: Knob, place: u16) -> u16 {
        let value = self.marks.value(knob, place);
        let Some(hand) = self.hands.get_mut(usize::from(knob.number())) else { return 0 };
        u16::from(hand.found(value)) << knob.number()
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
            Control::ReverbAmount => return self.value(Control::EchoAmount),
            _ => self.effect.value(wanted).or_else(|| {
                let mut knobs = Knob::ALL.into_iter().zip(&self.hands);
                knobs.find(|(knob, _)| control(*knob) == wanted).map(|(_, hand)| hand.now())
            }),
        };
        of.map(|value| value as f32)
    }
}
