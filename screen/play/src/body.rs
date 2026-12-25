//! What stands around the screen in a window, in place of the real buttons: Browse and Search above it, and the wheel, the
//! buttons, the knob and the tempo below it, as on the page of the approved prototype.
use crate::rows::arrow;
use deck_controls::{Act, Button};
use deck_core::State;
use deck_look::{
    Deck, Finger, Input, Scene, Screen,
    parts::{beats_text, percent},
    theme,
};
use deck_paint::{Align, Area, Colour, HIGH, Paint, Style, WIDE, area};
use std::f32::consts::{PI, TAU};

/// How high the row above the screen is, and the one below it. The whole picture is `OVER + 720 + BELOW` high.
pub const OVER: f32 = 64.0;
pub const BELOW: f32 = 200.0;

/// The page of the prototype has more room around the screen than a window, so its controls are a little bigger here.
const BIG: f32 = 1.2;
/// One turn of the wheel is so many seconds of music on top, and a twentieth of that on the edge.
const TURN: f64 = 1.8;
const EDGE: f64 = TURN / EDGE_LESS;
pub const EDGE_LESS: f64 = 20.0;
/// From here on, against its radius, a hand on the wheel is on its edge.
const EDGE_FROM: f32 = 0.72;
/// A hand moves this far for one step of the knob, and a scroll goes so far for one step and for one turn of the wheel.
const DRAG: f32 = 9.0 * BIG;
const SCROLL: f32 = 26.0;
const SCROLL_TURN: f32 = 700.0;
/// How far the drawn slider goes. The keys go further (rule C8).
const SLIDE: f64 = 0.1;

/// What a drawn control does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Do {
    Sound(Act),
    Screen(Input),
    /// A hand on the middle of the wheel: how far the track was pulled since the touch, in seconds. `on` is false when the
    /// hand lets go. `first` when it came down.
    Hand {
        gone: f64,
        first: bool,
        on: bool,
    },
    /// A push against the edge of the wheel, in seconds of a track that plays. One that stands still goes [`EDGE_LESS`] times
    /// as far (rule B13).
    Nudge(f64),
}

/// The panel below the screen, and what stands on it, in steps of the prototype from the corner of the panel.
const PANEL: Area = area(0.0, 0.0, 1038.0, 136.0);
const WHEEL: Area = area(16.0, 12.0, 112.0, 112.0);
const DIAL: Area = area(830.5, 19.8, 52.0, 52.0);
/// As wide as the middle of the round handle can go.
const SLIDER: Area = area(924.0, 57.2, 88.0, 16.0);

/// The buttons: where they are, what is written on them, and their key on the keyboard.
struct Control {
    button: Button,
    at: Area,
    round: bool,
    words: &'static str,
    key: &'static str,
}

const fn control(button: Button, x: f32, wide: f32, words: &'static str, key: &'static str) -> Control {
    Control { button, at: area(x, 37.0, wide, 62.0), round: false, words, key }
}

const fn round(button: Button, x: f32, words: &'static str, key: &'static str) -> Control {
    Control { button, at: area(x, 34.0, 68.0, 68.0), round: true, words, key }
}

/// The words of the two jump buttons are the number they jump.
const CONTROLS: [Control; 8] = [
    round(Button::Cue, 144.0, "Cue", "C"),
    round(Button::Play, 220.0, "Play", "Space"),
    control(Button::LoopIn, 304.0, 63.0, "Loop in", "I"),
    control(Button::LoopOut, 375.0, 109.0, "Loop out / Exit", "O"),
    control(Button::Four, 500.0, 80.0, "4 beat  ½×", "4"),
    control(Button::Eight, 588.0, 79.0, "8 beat  2×", "8"),
    control(Button::JumpBack, 683.0, 54.0, "", "←"),
    control(Button::JumpAhead, 745.0, 54.0, "", "→"),
];

/// Browse and Search, from the middle of the row above the screen.
const TOPS: [Control; 2] = [
    Control { button: Button::Browse, at: area(-120.0, -17.0, 116.0, 34.0), round: false, words: "Browse", key: "B" },
    Control { button: Button::Search, at: area(4.0, -17.0, 116.0, 34.0), round: false, words: "Search", key: "F" },
];

/// From the steps of the prototype to a place on the picture.
fn on_panel(at: Area) -> Area {
    let x = (WIDE - PANEL.w * BIG) / 2.0;
    let y = OVER + HIGH + (BELOW - PANEL.h * BIG) / 2.0;
    area(x + at.x * BIG, y + at.y * BIG, at.w * BIG, at.h * BIG)
}

fn above(at: Area) -> Area {
    area(WIDE / 2.0 + at.x * BIG, OVER / 2.0 + at.y * BIG, at.w * BIG, at.h * BIG)
}

/// What the mouse holds.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Held {
    Button(Button),
    /// The middle of the wheel. `turns` since the touch.
    Middle {
        angle: f32,
        turns: f64,
    },
    Edge {
        angle: f32,
    },
    /// The knob, and where the hand was at the last step.
    Knob {
        y: f32,
    },
    Slider,
}

/// The drawn controls. Places are steps of the whole picture, with the screen from `OVER` on.
#[derive(Default)]
pub struct Body {
    held: Option<Held>,
    /// The buttons that a key of the keyboard holds.
    keys: Vec<Button>,
    screen: Screen,
    /// How far the wheel was turned, in turns, and the knob, in steps.
    wheel: f64,
    knob: i64,
    /// What is left of a scroll that wasn't a whole step yet.
    rest: f32,
    /// How fast the hand turns the knob, in steps a second, and when it last did.
    rate: f32,
    last: u64,
}

impl Body {
    pub fn new() -> Body {
        Body::default()
    }

    /// The screen that is on: Browse or Search is lit.
    pub fn shows(&mut self, screen: Screen) {
        self.screen = screen;
    }

    /// The knob was turned with the keyboard: the drawn one turns with it.
    pub fn turned(&mut self, steps: i32) {
        self.knob = (self.knob + i64::from(steps)).rem_euclid(24);
    }

    /// The mouse, outside the screen or since it went down there. What it did comes in order.
    pub fn mouse(&mut self, scene: &Scene, finger: Finger, x: f32, y: f32) -> Vec<Do> {
        let mut out = Vec::new();
        if !x.is_finite() || !y.is_finite() {
            return out;
        }
        match finger {
            Finger::Down => {
                self.let_go(false, &mut out);
                self.down(x, y, &mut out);
            }
            Finger::Move => self.pull(scene, x, y, &mut out),
            Finger::Up => {
                self.pull(scene, x, y, &mut out);
                self.let_go(false, &mut out);
            }
            Finger::Cancel => self.let_go(true, &mut out),
        }
        out
    }

    fn down(&mut self, x: f32, y: f32, out: &mut Vec<Do>) {
        let from_middle = |at: Area| {
            let (mx, my) = at.middle();
            ((x - mx).hypot(y - my) / (at.w / 2.0), (y - my).atan2(x - mx) / TAU)
        };
        let (far, angle) = from_middle(on_panel(WHEEL));
        if far <= 1.0 {
            self.held = Some(if far > EDGE_FROM {
                Held::Edge { angle }
            } else {
                out.push(Do::Hand { gone: 0.0, first: true, on: true });
                Held::Middle { angle, turns: 0.0 }
            });
        } else if from_middle(on_panel(DIAL)).0 <= 1.1 {
            self.held = Some(Held::Knob { y });
            out.push(Do::Screen(Input::Button(Button::Knob, true)));
        } else if on_panel(SLIDER).grow(14.0, 10.0).has(x, y) {
            self.held = Some(Held::Slider);
            out.push(slide(x));
        } else if let Some(button) = button_at(x, y) {
            self.held = Some(Held::Button(button));
            out.push(pressed(button, true));
        }
    }

    fn pull(&mut self, scene: &Scene, x: f32, y: f32, out: &mut Vec<Do>) {
        let (mx, my) = on_panel(WHEEL).middle();
        let now = (y - my).atan2(x - mx) / TAU;
        // The short way round.
        let gone = |from: f32| f64::from((now - from + 1.5) % 1.0 - 0.5);
        match self.held {
            Some(Held::Middle { angle, turns }) => {
                let step = gone(angle);
                if step != 0.0 {
                    let turns = turns + step;
                    self.held = Some(Held::Middle { angle: now, turns });
                    self.wheel = (self.wheel + step).rem_euclid(1.0);
                    out.push(Do::Hand { gone: turns * TURN, first: false, on: true });
                }
            }
            Some(Held::Edge { angle }) => {
                let step = gone(angle);
                if step != 0.0 {
                    self.held = Some(Held::Edge { angle: now });
                    self.wheel = (self.wheel + step).rem_euclid(1.0);
                    out.push(Do::Nudge(step * EDGE));
                }
            }
            Some(Held::Knob { y: from }) => {
                let steps = ((from - y) / DRAG).trunc();
                if steps != 0.0 {
                    self.held = Some(Held::Knob { y: from - steps * DRAG });
                    out.push(self.turn(scene, steps as i32));
                }
            }
            Some(Held::Slider) => out.push(slide(x)),
            Some(Held::Button(_)) | None => {}
        }
    }

    /// The hand goes away. `taken`: by the system, so it presses nothing.
    fn let_go(&mut self, taken: bool, out: &mut Vec<Do>) {
        match self.held.take() {
            Some(Held::Button(button)) => out.push(pressed(button, false)),
            Some(Held::Middle { turns, .. }) => out.push(Do::Hand { gone: turns * TURN, first: false, on: false }),
            Some(Held::Knob { .. }) => {
                if taken {
                    // A knob that was turned is not a push.
                    out.push(Do::Screen(Input::Turn { steps: 0, rate: 0.0 }));
                }
                out.push(Do::Screen(Input::Button(Button::Knob, false)));
            }
            Some(Held::Edge { .. } | Held::Slider) | None => {}
        }
    }

    /// Two fingers on a trackpad or the wheel of a mouse, in steps, over any place of the picture. Over the wheel it pushes
    /// the track, and everywhere else it turns the knob.
    pub fn scroll(&mut self, scene: &Scene, x: f32, y: f32, down: f32) -> Vec<Do> {
        if !down.is_finite() || down == 0.0 {
            return Vec::new();
        }
        let (mx, my) = on_panel(WHEEL).middle();
        if (x - mx).hypot(y - my) <= WHEEL.w * BIG / 2.0 {
            let turns = f64::from(down / SCROLL_TURN);
            self.wheel = (self.wheel + turns).rem_euclid(1.0);
            return vec![Do::Nudge(turns * EDGE)];
        }
        self.rest += down / SCROLL;
        let steps = self.rest.trunc();
        self.rest -= steps;
        if steps == 0.0 { Vec::new() } else { vec![self.turn(scene, steps as i32)] }
    }

    /// Steps of the knob, with how fast the hand is.
    fn turn(&mut self, scene: &Scene, steps: i32) -> Do {
        let gap = scene.now.saturating_sub(self.last) as f32 / 1e6;
        self.last = scene.now;
        self.rate =
            if gap > 260.0 { 0.0 } else { self.rate * 0.7 + steps.unsigned_abs() as f32 * 300.0 / gap.max(8.0) };
        self.turned(steps);
        Do::Screen(Input::Turn { steps, rate: self.rate })
    }

    /// A key of the keyboard went down or up: its button looks pressed.
    pub fn key(&mut self, button: Button, down: bool) {
        self.keys.retain(|b| *b != button);
        if down {
            self.keys.push(button);
        }
    }

    fn is_down(&self, button: Button) -> bool {
        self.held == Some(Held::Button(button))
            || self.keys.contains(&button)
            || button == Button::Knob && matches!(self.held, Some(Held::Knob { .. }))
    }

    /// Draws both rows. The screen is drawn by `Face`, moved down by [`OVER`].
    pub fn draw(&mut self, scene: &Scene, paint: &mut Paint) {
        paint.rect(area(0.0, 0.0, WIDE, OVER), theme::ROOM);
        paint.rect(area(0.0, OVER + HIGH, WIDE, BELOW), theme::ROOM);
        for control in &TOPS {
            self.top(paint, control);
        }
        rounded(paint, on_panel(PANEL), 14.0, theme::PANEL);
        self.draw_wheel(paint);
        for control in &CONTROLS {
            self.control(scene, paint, control);
        }
        self.draw_knob(paint);
        draw_tempo(paint, scene.deck.status.tempo);
    }

    fn top(&self, paint: &mut Paint, control: &Control) {
        let screen = if control.button == Button::Browse { Screen::Browse } else { Screen::Search };
        let lit = self.screen == screen;
        let at = self.plate(paint, above(control.at), 7.0, control.button, lit.then_some(theme::PANEL_INK), lit);
        let ink = if lit { theme::GROUND } else { theme::PANEL_INK };
        let inside = at.grow(-13.0 * BIG, 0.0);
        paint.words(inside, Align::Left, Style::new(14.0 * BIG, ink), control.words);
        let (right, middle) = (inside.right() - 9.5 * BIG, at.middle().1);
        cap(paint, right, middle, control.key, lit);
    }

    /// The ground of a button. Gives back where its face is: a button that is down stands lower, and has no shadow.
    fn plate(
        &self,
        paint: &mut Paint,
        at: Area,
        corner: f32,
        button: Button,
        lamp: Option<Colour>,
        filled: bool,
    ) -> Area {
        let deep = 2.0 * BIG;
        let down = self.is_down(button);
        let at = if down { area(at.x, at.y + deep, at.w, at.h) } else { at };
        if !down {
            rounded(paint, area(at.x, at.y + deep, at.w, at.h), corner, Colour::hex(0).cover(0.4));
        }
        if let Some(lamp) = lamp {
            rounded(paint, at.grow(1.0, 1.0), corner + 1.0, lamp);
        } else {
            rounded(paint, at, corner, theme::PANEL_LINE);
        }
        let line = if lamp.is_some() { -1.4 } else { -1.2 };
        rounded(paint, at.grow(line, line), corner - 1.0, if filled { theme::PANEL_INK } else { theme::PANEL_2 });
        at
    }

    fn control(&self, scene: &Scene, paint: &mut Paint, control: &Control) {
        let at = on_panel(control.at);
        let corner = if control.round { control.at.w / 2.0 } else { 9.0 };
        let at = self.plate(paint, at, corner, control.button, lamp(scene, control.button), false);
        let style = Style::new(12.0 * BIG, theme::PANEL_INK);
        // The words and the key of the keyboard are together 39.4 high.
        let top = at.y + (at.h - 39.4 * BIG) / 2.0;
        let line = area(at.x, top, at.w, 14.4 * BIG);
        let x = at.middle().0;
        if matches!(control.button, Button::JumpBack | Button::JumpAhead) {
            let back = control.button == Button::JumpBack;
            let size = if scene.deck.jump > 0.0 { scene.deck.jump } else { 4.0 };
            let text = beats_text(size);
            let (sign, space) = (0.79 * style.size, 0.35 * style.size);
            let wide = paint.width(style, &text) + space + sign;
            let from = x - wide / 2.0;
            let words = area(if back { from + sign + space } else { from }, line.y, at.w, line.h);
            paint.words(words, Align::Left, style, &text);
            let sign_at = if back { from } else { from + wide - sign };
            arrow(paint, sign_at, line.middle().1 + 0.5, style.size, back, theme::PANEL_INK);
        } else {
            paint.words(line, Align::Middle, style, control.words);
        }
        cap(paint, x, top + 29.9 * BIG, control.key, false);
    }

    fn draw_wheel(&self, paint: &mut Paint) {
        let at = on_panel(WHEEL);
        let (x, y) = at.middle();
        circle(paint, x, y, at.w / 2.0, theme::PANEL_2);
        let angle = self.wheel as f32 * TAU - PI / 2.0;
        let out = 31.0 * BIG;
        circle(paint, x + angle.cos() * out, y + angle.sin() * out, 7.0 * BIG, theme::PANEL_DARK);
        let word = area(at.x, at.y + 47.6 * BIG, at.w, 16.8 * BIG);
        paint.words(word, Align::Middle, Style::new(12.0 * BIG, theme::PANEL_QUIET), "Wheel");
        for (dx, key, button) in [(-11.0, "N", Button::PushBack), (10.5, "M", Button::PushOn)] {
            cap(paint, x + dx * BIG, at.y + 78.5 * BIG, key, self.is_down(button));
        }
    }

    fn draw_knob(&self, paint: &mut Paint) {
        let at = on_panel(DIAL);
        let (x, y) = at.middle();
        circle(paint, x, y, at.w / 2.0, theme::PANEL_QUIET);
        let face = if self.is_down(Button::Knob) { theme::PANEL_2 } else { theme::PANEL_LINE };
        circle(paint, x, y, at.w / 2.0 - 1.2, face);
        // 24 steps are one turn.
        let (sin, cos) = (self.knob as f32 / 24.0 * TAU).sin_cos();
        let spot = |side: f32, out: f32| (x + (cos * side + sin * out) * BIG, y + (sin * side - cos * out) * BIG);
        paint.shape([spot(-1.5, 7.0), spot(-1.5, 20.0), spot(1.5, 20.0), spot(1.5, 7.0)], theme::PANEL_INK);
        let word = on_panel(area(800.0, 76.8, 113.0, 14.4));
        paint.words(word, Align::Middle, Style::new(12.0 * BIG, theme::PANEL_INK), "Zoom, browse");
        for (at, key) in [(824.5, "↑"), (843.5, "↓"), (878.0, "Enter")] {
            let spot = on_panel(area(at, 106.7, 0.0, 0.0));
            cap(paint, spot.x, spot.y, key, false);
        }
    }
}

/// What a press of this button is for the program.
fn pressed(button: Button, down: bool) -> Do {
    if button.is_sound() {
        Do::Sound(if down { Act::Down(button) } else { Act::Up(button) })
    } else {
        Do::Screen(Input::Button(button, down))
    }
}

fn button_at(x: f32, y: f32) -> Option<Button> {
    let below = CONTROLS.iter().find(|c| {
        let at = on_panel(c.at);
        let (mx, my) = at.middle();
        if c.round { (x - mx).hypot(y - my) <= at.w / 2.0 } else { at.has(x, y) }
    });
    below.or_else(|| TOPS.iter().find(|c| above(c.at).has(x, y))).map(|c| c.button)
}

/// The tempo at this place of the slider, in whole tenths of a percent.
fn slide(x: f32) -> Do {
    let at = on_panel(SLIDER);
    let part = f64::from((x - at.x) / at.w).clamp(0.0, 1.0);
    Do::Sound(Act::Tempo(((part * 2.0 - 1.0) * SLIDE * 1000.0).round() / 1000.0))
}

/// A lamp that blinks is on for this long, and off for as long, in nanoseconds.
const BLINK: u64 = 400_000_000;

/// The lamp in a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glow {
    Off,
    On,
    Blinks,
}

/// What the lamp of this button shows (rule C12), here and on the button board.
pub fn glow(deck: &Deck, button: Button) -> Glow {
    let looped = deck.status.looping.is_some();
    let paused = deck.on.as_ref().filter(|_| deck.state == State::Paused);
    let on = match button {
        // As on a CDJ: Play blinks on a deck that stands still, and Cue does when a push of it would make a new point.
        Button::Play if paused.is_some() => return Glow::Blinks,
        Button::Play => matches!(deck.state, State::Playing | State::Previewing),
        Button::Cue => match paused {
            Some(on) if (deck.place - deck.status.cue as f64).abs() < f64::from(on.rate) / 1000.0 => true,
            Some(_) => return Glow::Blinks,
            None => false,
        },
        Button::LoopIn => looped || deck.status.mark.is_some(),
        Button::LoopOut | Button::Four | Button::Eight => looped,
        _ => false,
    };
    if on { Glow::On } else { Glow::Off }
}

/// The colour around a button, as the lamp in it would be.
fn lamp(scene: &Scene, button: Button) -> Option<Colour> {
    let colour = match button {
        Button::Play => theme::GO,
        Button::Cue => theme::CUE,
        _ => theme::LOOP,
    };
    let on = match glow(&scene.deck, button) {
        Glow::Off => false,
        Glow::On => true,
        Glow::Blinks => (scene.now / BLINK).is_multiple_of(2),
    };
    on.then_some(colour)
}

fn draw_tempo(paint: &mut Paint, tempo: f64) {
    let tempo = if tempo.is_finite() { tempo } else { 0.0 };
    let word = on_panel(area(908.0, 32.8, 120.0, 14.4));
    let style = Style::new(12.0 * BIG, theme::PANEL_INK);
    paint.words(word, Align::Middle, style, &format!("Tempo {}", percent(tempo, 1)));
    let at = on_panel(SLIDER);
    let line = area(at.x - 8.0 * BIG, at.y + 5.0 * BIG, at.w + 16.0 * BIG, 6.0 * BIG);
    let x = at.x + (tempo / SLIDE + 1.0).clamp(0.0, 2.0) as f32 / 2.0 * at.w;
    rounded(paint, line, 3.0, theme::PANEL_DARK);
    rounded(paint, area(line.x, line.y, x - line.x, line.h), 3.0, theme::PANEL_INK);
    circle(paint, x, at.middle().1, 8.0 * BIG, theme::PANEL_INK);
    for (at, key) in [(946.5, "−"), (965.5, "+"), (989.5, "R")] {
        let spot = on_panel(area(at, 93.7, 0.0, 0.0));
        cap(paint, spot.x, spot.y, key, false);
    }
}

/// A key of the keyboard, written small, with its middle here.
fn cap(paint: &mut Paint, x: f32, y: f32, key: &str, lit: bool) {
    let style = Style::new(11.0 * BIG, if lit { theme::PANEL_DARK } else { theme::PANEL_QUIET });
    let wide = (paint.width(style, key) + 10.0 * BIG).max(19.0 * BIG);
    let high = 19.0 * BIG;
    let at = area((x - wide / 2.0).round(), (y - high / 2.0).round(), wide.round(), high.round());
    paint.frame(at, 1.0, theme::PANEL_LINE);
    if lit {
        paint.rect(at, theme::PANEL_INK);
    }
    paint.words(at, Align::Middle, style, key);
}

fn circle(paint: &mut Paint, x: f32, y: f32, radius: f32, colour: Colour) {
    let many = 48;
    let spot = |i: usize| (i as f32 / many as f32 * TAU).sin_cos();
    paint.shape((0..many).map(|i| (x + spot(i).0 * radius, y + spot(i).1 * radius)), colour);
}

/// A rectangle with round corners. `corner` is in steps of the prototype.
fn rounded(paint: &mut Paint, at: Area, corner: f32, colour: Colour) {
    let r = (corner * BIG).min(at.w / 2.0).min(at.h / 2.0).max(0.0);
    // Enough straight pieces to look round at this size.
    let many = if r > 20.0 { 12 } else { 5 };
    let corners = [
        (at.right() - r, at.y + r),
        (at.right() - r, at.bottom() - r),
        (at.x + r, at.bottom() - r),
        (at.x + r, at.y + r),
    ];
    let points = corners.into_iter().enumerate().flat_map(|(k, (x, y))| {
        (0..=many).map(move |i| {
            let (sin, cos) = ((k as f32 + i as f32 / many as f32) * PI / 2.0).sin_cos();
            (x + sin * r, y - cos * r)
        })
    });
    paint.shape(points, colour);
}
