//! What the hands do, from the window, the panel or the robot: the sound gets its part at once, on the thread of the event,
//! and the rest is for the show (rule P1).
use crate::{
    clock::{MS, Nanos, SECOND},
    deck::{DeckHandle, Source},
    show::Hand,
};
use deck_board::Edge;
use deck_controls::{Act, Button};
use deck_face::{BELOW, Body, Do, EDGE_LESS, Finger, Input, OVER, Scene};
use deck_paint::{HIGH, Paint, WIDE};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

/// Where a finger went down. It belongs there until it comes up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum On {
    Screen,
    Body,
}

/// One for each source of events.
pub struct Hands {
    deck: Arc<DeckHandle>,
    source: Source,
    /// The controls that are drawn around the screen, only in a window. The show has its own, which it draws. This one
    /// decides what a press does, so it never waits for a picture.
    body: Option<(Body, Paint)>,
    on: Option<On>,
    /// Where the pointer was last.
    at: (f32, f32),
    /// The buttons that are down here. Another source of events can hold others.
    down: Vec<Button>,
    /// Steps a second of the knob, and when it turned last.
    rate: f32,
    turned: Nanos,
}

impl Hands {
    /// `body`: the controls are drawn around the screen, and places count from the corner of the whole picture.
    pub fn new(deck: Arc<DeckHandle>, body: bool) -> Hands {
        // Its picture is never filled in: the keys on it are put in place by drawing.
        let body = body.then(|| (Body::new(), Paint::new(WIDE, OVER + HIGH + BELOW, 1.0 / 64.0)));
        static SOURCES: AtomicU32 = AtomicU32::new(0);
        let source = SOURCES.fetch_add(1, Ordering::Relaxed);
        Hands { deck, source, body, on: None, at: (0.0, 0.0), down: Vec::new(), rate: 0.0, turned: 0 }
    }

    fn scene(&self, now: Nanos) -> Scene {
        Scene { now, deck: self.deck.deck(now).0, ..Scene::default() }
    }

    /// A button of the player, or the key of the keyboard that stands for it.
    pub fn button(&mut self, button: Button, down: bool, when: Nanos) -> Vec<Hand> {
        // Another source still holds it.
        if !self.deck.holds(self.source, button, down, when) {
            self.down.retain(|held| *held != button);
            return Vec::new();
        }
        if let Some((body, _)) = &mut self.body {
            body.key(button, down);
        }
        let look = Hand::Key(button, down);
        self.down.retain(|held| *held != button);
        if down {
            self.down.push(button);
        }
        if button.is_sound() {
            return vec![look];
        }
        vec![look, Hand::Input(Input::Button(button, down))]
    }

    /// A button that was down is gone, and no finger let go of it.
    pub fn lost(&mut self, button: Button, when: Nanos) -> Vec<Hand> {
        let mut hands = self.button(button, false, when);
        // The knob must not load the song that is chosen (rule L8). A knob that was turned is not a push.
        if button == Button::Knob && !hands.is_empty() {
            hands.insert(0, Hand::Input(Input::Turn { steps: 0, rate: 0.0 }));
        }
        hands
    }

    /// Something that has no button, such as the slider.
    pub fn act(&self, act: Act, when: Nanos) {
        self.deck.act(act, when);
    }

    /// The knob turned by itself, so how fast it goes is measured here, as in the prototype.
    pub fn turn(&mut self, steps: i32, when: Nanos) -> Vec<Hand> {
        let gap = when.saturating_sub(self.turned).max(8 * MS);
        self.turned = when;
        self.rate = if gap > 260 * MS {
            0.0
        } else {
            self.rate * 0.7 + steps.unsigned_abs() as f32 * SECOND as f32 / gap as f32 * 0.3
        };
        vec![Hand::Turned(steps), Hand::Input(Input::Turn { steps, rate: self.rate })]
    }

    /// A finger or the mouse, in steps from the corner of the whole picture.
    pub fn pointer(&mut self, finger: Finger, x: f32, y: f32, when: Nanos) -> Vec<Hand> {
        if !(x.is_finite() && y.is_finite()) {
            return Vec::new();
        }
        self.at = (x, y);
        let over = if self.body.is_some() { OVER } else { 0.0 };
        if finger == Finger::Down {
            let inside = (over..over + HIGH).contains(&y) && (0.0..WIDE).contains(&x);
            self.on = match self.body {
                _ if inside => Some(On::Screen),
                Some(_) => Some(On::Body),
                None => None,
            };
        }
        let Some(on) = self.on else {
            return Vec::new();
        };
        if matches!(finger, Finger::Up | Finger::Cancel) {
            self.on = None;
        }
        if on == On::Screen {
            return vec![Hand::Input(Input::Touch(finger, x, y - over))];
        }
        let scene = self.scene(when);
        let Some((body, paint)) = &mut self.body else {
            return Vec::new();
        };
        if finger == Finger::Down {
            paint.begin();
            body.draw(&scene, paint);
        }
        let done = body.mouse(&scene, finger, x, y);
        let mut hands = vec![Hand::Mouse(finger, x, y)];
        hands.extend(self.done(done, when));
        hands
    }

    /// Two fingers on a trackpad, or the wheel of a mouse. `down` in steps.
    pub fn scroll(&mut self, x: f32, y: f32, down: f32, when: Nanos) -> Vec<Hand> {
        if !(x.is_finite() && y.is_finite() && down.is_finite()) {
            return Vec::new();
        }
        let scene = self.scene(when);
        let Some((body, paint)) = &mut self.body else {
            return Vec::new();
        };
        paint.begin();
        body.draw(&scene, paint);
        let done = body.scroll(&scene, x, y, down);
        let mut hands = vec![Hand::Scroll(x, y, down)];
        hands.extend(self.done(done, when));
        hands
    }

    /// This source is gone, or the window lost the keyboard: no button, no finger and no hand is down any more. What
    /// somebody holds on another source stays down.
    pub fn let_go(&mut self, when: Nanos) -> Vec<Hand> {
        let (x, y) = self.at;
        let mut hands = self.pointer(Finger::Cancel, x, y, when);
        for button in std::mem::take(&mut self.down) {
            hands.extend(self.lost(button, when));
        }
        if self.body.is_some() {
            self.deck.let_go(when);
        }
        hands
    }

    fn done(&mut self, done: Vec<Do>, when: Nanos) -> Vec<Hand> {
        let mut hands = Vec::new();
        for one in done {
            match one {
                Do::Sound(Act::Down(button)) => _ = self.deck.holds(self.source, button, true, when),
                Do::Sound(Act::Up(button)) => _ = self.deck.holds(self.source, button, false, when),
                Do::Sound(act) => self.deck.act(act, when),
                Do::Screen(Input::Button(button, down)) if !self.deck.holds(self.source, button, down, when) => {}
                Do::Screen(input) => hands.push(Hand::Input(input)),
                Do::Hand { gone, first, on } => self.deck.hand(gone, first, on, when),
                Do::Nudge(plays) => self.deck.nudge(Edge { plays, stands: plays * EDGE_LESS }, when),
            }
        }
        hands
    }
}
