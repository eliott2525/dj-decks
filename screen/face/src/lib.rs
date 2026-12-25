//! What the screen shows, and what a touch, a button or the knob does to it. It holds no files, no threads and no clock:
//! everything it knows about the moment comes in a [`Scene`]. The rules are in `../SPEC.md`.
#![forbid(unsafe_code)]

pub use deck_look::*;
pub use deck_play_view::{BELOW, Body, Do, EDGE_LESS, Glow, OVER, glow};

use deck_browse::Browse;
use deck_catalogue::News;
use deck_controls::Button;
use deck_paint::Paint;
use deck_play_view::Play;

/// The whole screen of one player.
pub struct Face {
    on: Screen,
    play: Play,
    browse: Browse,
    wishes: Vec<Wish>,
}

impl Default for Face {
    fn default() -> Face {
        Face::new()
    }
}

impl Face {
    pub fn new() -> Face {
        Face { on: Screen::Wave, play: Play::new(), browse: Browse::new(), wishes: Vec::new() }
    }

    /// Something about the source of the music.
    pub fn tell(&mut self, news: News) {
        self.play.tell(&news);
        self.browse.tell(news);
    }

    /// A touch, a button or the knob. `scene` is what is true now.
    pub fn input(&mut self, scene: &Scene, input: Input) {
        match input {
            Input::Button(Button::Browse, down) => self.switch(scene, Screen::Browse, down),
            Input::Button(Button::Search, down) => self.switch(scene, Screen::Search, down),
            Input::Button(Button::Waveform, true) => self.go(scene, Screen::Wave),
            Input::Button(Button::Waveform, false) => {}
            _ if self.on == Screen::Wave => self.play.input(scene, input, &mut self.wishes),
            _ => {
                if self.browse.input(scene, input, &mut self.wishes) == Go::Wave {
                    self.go(scene, Screen::Wave);
                }
            }
        }
    }

    /// The same button goes back to the waveform.
    fn switch(&mut self, scene: &Scene, to: Screen, down: bool) {
        if down {
            self.go(scene, if self.on == to { Screen::Wave } else { to });
        }
    }

    fn go(&mut self, scene: &Scene, to: Screen) {
        self.play.leave();
        self.browse.leave();
        self.on = to;
        if to != Screen::Wave {
            self.browse.open(scene, to == Screen::Search);
        }
    }

    /// Draws the screen from 0, 0 to 1280, 720. It is asked for each picture, also when nothing was pressed: a held knob, a
    /// question and a big letter live on time.
    pub fn draw(&mut self, scene: &Scene, paint: &mut Paint) {
        if self.on != Screen::Wave && self.browse.tick(scene, &mut self.wishes) == Go::Wave {
            self.go(scene, Screen::Wave);
        }
        match self.on {
            Screen::Wave => self.play.draw(scene, paint, &mut self.wishes),
            _ => self.browse.draw(scene, paint, &mut self.wishes),
        }
    }

    /// What the program must do now. Each wish comes once.
    pub fn take_wishes(&mut self) -> Vec<Wish> {
        std::mem::take(&mut self.wishes)
    }

    pub fn screen(&self) -> Screen {
        self.on
    }

    /// A question stands in front of the list.
    pub fn asks(&self) -> bool {
        self.browse.asks()
    }

    /// What is on the screen, for a test.
    pub fn seen(&self) -> Seen {
        let mut seen = Seen { screen: self.on, ..Seen::default() };
        self.play.seen(&mut seen);
        self.browse.seen(&mut seen);
        seen
    }
}
