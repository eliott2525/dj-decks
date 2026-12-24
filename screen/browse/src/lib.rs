//! The lists, the search and the question (rules L, S, Q and N).
#![forbid(unsafe_code)]

use deck_catalogue::News;
use deck_look::{Go, Input, Scene, Seen, Wish, theme};
use deck_paint::{Align, HIGH, Paint, Style, WIDE, area};

/// The lists, the search and the question.
#[derive(Default)]
pub struct Browse {}

impl Browse {
    pub fn new() -> Browse {
        Browse::default()
    }

    /// It also comes while the waveform is on.
    pub fn tell(&mut self, news: News) {
        let _ = news;
    }

    /// Browse or Search was pressed.
    pub fn open(&mut self, scene: &Scene, search: bool) {
        let _ = (scene, search);
    }

    /// Another screen comes, or this one again: no finger and no knob is down any more, and no question is open.
    pub fn leave(&mut self) {}

    pub fn input(&mut self, scene: &Scene, input: Input, wishes: &mut Vec<Wish>) -> Go {
        let _ = (scene, input, wishes);
        Go::Stay
    }

    /// Before each picture: what happens by itself, as a hold that is long enough.
    pub fn tick(&mut self, scene: &Scene, wishes: &mut Vec<Wish>) -> Go {
        let _ = (scene, wishes);
        Go::Stay
    }

    pub fn draw(&mut self, scene: &Scene, paint: &mut Paint, wishes: &mut Vec<Wish>) {
        let _ = (scene, wishes);
        paint.rect(area(0.0, 0.0, WIDE, HIGH), theme::GROUND);
        let style = Style::new(28.0, theme::QUIET);
        paint.words(area(0.0, 0.0, WIDE, HIGH), Align::Middle, style, "The lists come here");
    }

    pub fn seen(&self, seen: &mut Seen) {
        let _ = seen;
    }
}
