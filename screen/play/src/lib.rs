//! The waveform screen (rules W1 to W15, and D2, D3, D11 for what it says).
#![forbid(unsafe_code)]

mod body;

pub use body::{BELOW, Body, Do, OVER};

use deck_catalogue::News;
use deck_look::{Input, Open, Scene, Seen, Wish, theme};
use deck_paint::{Align, HIGH, Paint, Style, WIDE, area};

/// The waveform screen.
#[derive(Default)]
pub struct Play {}

impl Play {
    pub fn new() -> Play {
        Play::default()
    }

    /// Something about the source: its name and whether it is there.
    pub fn tell(&mut self, news: &News) {
        let _ = news;
    }

    /// Another screen comes, or this one again: no finger and no knob is down any more.
    pub fn leave(&mut self) {}

    pub fn input(&mut self, scene: &Scene, input: Input, wishes: &mut Vec<Wish>) {
        let _ = (scene, input, wishes);
    }

    pub fn draw(&mut self, scene: &Scene, paint: &mut Paint, wishes: &mut Vec<Wish>) {
        let _ = (scene, wishes);
        paint.rect(area(0.0, 0.0, WIDE, HIGH), theme::GROUND);
        let style = Style::new(28.0, theme::QUIET);
        paint.words(area(0.0, 0.0, WIDE, HIGH), Align::Middle, style, "The waveform comes here");
    }

    pub fn seen(&self, seen: &mut Seen) {
        seen.open = Open::Nothing;
    }
}
