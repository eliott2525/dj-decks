//! What stands around the screen in a window, in place of the real buttons: Browse and Search above it, and the wheel, the
//! buttons, the knob and the tempo below it, as on the page of the approved prototype.
use deck_controls::{Act, Button};
use deck_look::{Finger, Input, Scene, theme};
use deck_paint::{HIGH, Paint, WIDE, area};

/// How high the row above the screen is, and the one below it. The whole picture is `OVER + 720 + BELOW` high.
pub const OVER: f32 = 64.0;
pub const BELOW: f32 = 200.0;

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
    /// A push against the edge of the wheel, in seconds of track.
    Nudge(f64),
}

/// The drawn controls. Places are steps of the whole picture, with the screen from `OVER` on.
#[derive(Default)]
pub struct Body {}

impl Body {
    pub fn new() -> Body {
        Body::default()
    }

    /// The mouse, outside the screen or since it went down there. What it did comes in order.
    pub fn mouse(&mut self, scene: &Scene, finger: Finger, x: f32, y: f32) -> Vec<Do> {
        let _ = (scene, finger, x, y);
        Vec::new()
    }

    /// Two fingers on a trackpad or the wheel of a mouse, in steps, over any place of the picture. Over the wheel it pushes
    /// the track, and everywhere else it turns the knob.
    pub fn scroll(&mut self, scene: &Scene, x: f32, y: f32, down: f32) -> Vec<Do> {
        let _ = (scene, x, y, down);
        Vec::new()
    }

    /// A key of the keyboard went down or up: its button looks pressed.
    pub fn key(&mut self, button: Button, down: bool) {
        let _ = (button, down);
    }

    /// Draws both rows. The screen is drawn by `Face`, moved down by [`OVER`].
    pub fn draw(&mut self, scene: &Scene, paint: &mut Paint) {
        let _ = scene;
        paint.rect(area(0.0, 0.0, WIDE, OVER), theme::ROOM);
        paint.rect(area(0.0, OVER + HIGH, WIDE, BELOW), theme::ROOM);
    }
}
