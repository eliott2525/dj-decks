//! What the hands do, from the window, the panel or the robot: the sound gets its part at once, on the thread of the event,
//! and the rest is for the show (rule P1).
use crate::{
    clock::{MS, Nanos, SECOND},
    deck::DeckHandle,
    show::Hand,
};
use deck_controls::Button;
use deck_face::{BELOW, Body, Do, Finger, Input, OVER, Scene};
use deck_paint::{HIGH, Paint, WIDE};
use std::sync::Arc;

/// Where a finger went down. It belongs there until it comes up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum On {
    Screen,
    Body,
}

/// One for each source of events.
pub struct Hands {
    deck: Arc<DeckHandle>,
    /// The controls that are drawn around the screen, only in a window. The show has its own, which it draws. This one
    /// decides what a press does, so it never waits for a picture.
    body: Option<(Body, Paint)>,
    on: Option<On>,
    /// Where the pointer was last.
    at: (f32, f32),
    /// The buttons of the screen that are down.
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
        Hands { deck, body, on: None, at: (0.0, 0.0), down: Vec::new(), rate: 0.0, turned: 0 }
    }

    fn scene(&self, now: Nanos) -> Scene {
        Scene { now, deck: self.deck.deck(now).0, ..Scene::default() }
    }

    /// A button of the player, or the key of the keyboard that stands for it.
    pub fn button(&mut self, button: Button, down: bool, when: Nanos) -> Vec<Hand> {
        if let Some((body, _)) = &mut self.body {
            body.key(button, down);
        }
        let look = Hand::Key(button, down);
        if button.is_sound() {
            let act = if down { deck_controls::Act::Down(button) } else { deck_controls::Act::Up(button) };
            self.deck.act(act, when);
            return vec![look];
        }
        self.down.retain(|held| *held != button);
        if down {
            self.down.push(button);
        }
        vec![look, Hand::Input(Input::Button(button, down))]
    }

    /// Something that has no button, such as the slider.
    pub fn act(&self, act: deck_controls::Act, when: Nanos) {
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

    /// The window lost the keyboard: no button, no finger and no hand is down any more.
    pub fn let_go(&mut self, when: Nanos) -> Vec<Hand> {
        let (x, y) = self.at;
        let mut hands = self.pointer(Finger::Cancel, x, y, when);
        for button in std::mem::take(&mut self.down) {
            hands.extend(self.button(button, false, when));
        }
        self.deck.let_go(when);
        for button in Button::ALL.into_iter().filter(|button| button.is_sound()) {
            if let Some((body, _)) = &mut self.body {
                body.key(button, false);
                hands.push(Hand::Key(button, false));
            }
        }
        hands
    }

    fn done(&mut self, done: Vec<Do>, when: Nanos) -> Vec<Hand> {
        let mut hands = Vec::new();
        for one in done {
            match one {
                Do::Sound(act) => self.deck.act(act, when),
                Do::Screen(input) => hands.push(Hand::Input(input)),
                Do::Hand { gone, first, on } => self.deck.hand(gone, first, on, when),
                Do::Nudge(seconds) => self.deck.nudge(seconds, when),
            }
        }
        hands
    }
}
