//! A list with a screen, a deck and a finger, for the tests.
#![allow(dead_code)]
use deck_browse::Browse;
use deck_catalogue::*;
use deck_controls::Button;
use deck_core::State;
use deck_look::{Finger, Go, Input, OnDeck, Scene, Seen, Wish};
use deck_paint::{HIGH, Paint, WIDE};
use std::sync::Arc;

pub const MS: u64 = 1_000_000;
/// The middle of the first row, and how far the next one is.
pub const ROW: (f32, f32) = (162.0, 48.8);

pub struct Rig {
    pub browse: Browse,
    pub scene: Scene,
    pub paint: Paint,
    pub wishes: Vec<Wish>,
    pub go: Go,
}

pub fn song(title: &str, artist: &str, bpm: f64, key: &str) -> Song {
    Song {
        title: title.into(),
        artist: artist.into(),
        seconds: 200.0,
        bpm: (bpm > 0.0).then_some(bpm),
        key: Key::parse(key),
        ..Song::default()
    }
}

/// `Song 000`, `Song 001` and so on: in the order of their titles, with 7 artists, tempos from 120 and all keys.
pub fn many(count: usize) -> Vec<Song> {
    (0..count)
        .map(|i| {
            let key = format!("{}{}", i % 12 + 1, if i % 5 == 0 { 'B' } else { 'A' });
            song(&format!("Song {i:03}"), &format!("Artist {}", i % 7), 120.0 + (i % 20) as f64, &key)
        })
        .collect()
}

pub fn stick(name: &str) -> Source {
    Source::Ready { name: name.into(), kind: SourceKind::Prepared }
}

pub fn songs(songs: Vec<Song>) -> News {
    News::Songs(Arc::new(Catalogue::new(songs, Vec::new())))
}

impl Rig {
    /// Nothing was said yet about any source.
    pub fn bare() -> Rig {
        Rig {
            browse: Browse::new(),
            scene: Scene { now: 1000 * MS, today: 20_811, player: 1, ..Scene::default() },
            paint: Paint::new(WIDE, HIGH, 1.0),
            wishes: Vec::new(),
            go: Go::Stay,
        }
    }

    pub fn new(all: Vec<Song>) -> Rig {
        let mut rig = Rig::bare();
        rig.browse.tell(News::Source(stick("A")));
        rig.browse.tell(songs(all));
        rig.open(false);
        rig
    }

    pub fn open(&mut self, search: bool) {
        self.browse.leave();
        self.browse.open(&self.scene, search);
        self.wait(400);
    }

    /// Lets time pass, with a picture each 16 ms.
    pub fn wait(&mut self, ms: u64) {
        let end = self.scene.now + ms * MS;
        while self.scene.now < end {
            self.scene.now = (self.scene.now + 16 * MS).min(end);
            self.draw();
        }
    }

    pub fn draw(&mut self) {
        if self.browse.tick(&self.scene, &mut self.wishes) == Go::Wave {
            self.go = Go::Wave;
        }
        self.paint.begin();
        self.browse.draw(&self.scene, &mut self.paint, &mut self.wishes);
    }

    pub fn input(&mut self, input: Input) {
        if self.browse.input(&self.scene, input, &mut self.wishes) == Go::Wave {
            self.go = Go::Wave;
        }
        self.draw();
    }

    pub fn turn(&mut self, steps: i32) {
        for _ in 0..steps.abs() {
            self.input(Input::Turn { steps: steps.signum(), rate: 0.0 });
        }
    }

    pub fn knob(&mut self, down: bool) {
        self.input(Input::Button(Button::Knob, down));
    }

    pub fn push(&mut self, ms: u64) {
        self.knob(true);
        self.wait(ms);
        self.knob(false);
    }

    pub fn finger(&mut self, what: Finger, x: f32, y: f32) {
        self.input(Input::Touch(what, x, y));
    }

    pub fn tap(&mut self, x: f32, y: f32) {
        self.finger(Finger::Down, x, y);
        self.wait(60);
        self.finger(Finger::Up, x, y);
    }

    pub fn tap_row(&mut self, row: usize) {
        self.tap(300.0, ROW.0 + ROW.1 * row as f32);
    }

    /// A kind on the left, from 0 for Track to 7 for Added.
    pub fn kind(&mut self, at: usize) {
        self.tap(45.0, 123.0 + 67.0 * at as f32);
    }

    pub fn play(&mut self, playing: bool) {
        self.scene.deck.state = if playing { State::Playing } else { State::Paused };
        self.draw();
    }

    /// Another song lands on the deck.
    pub fn land(&mut self, id: Option<SongId>, song: Song) {
        let load = self.scene.deck.on.as_ref().map_or(1, |on| on.load + 1);
        let on = OnDeck { load, id, song, rate: 44_100, frames: 44_100 * 200, read: 44_100 * 200, ..OnDeck::default() };
        self.scene.deck.on = Some(Arc::new(on));
        self.draw();
    }

    pub fn seen(&self) -> Seen {
        let mut seen = Seen::default();
        self.browse.seen(&mut seen);
        seen
    }

    /// The row on the screen where the chosen song stands.
    pub fn row(&self) -> usize {
        self.seen().list.chosen - self.seen().list.top
    }

    pub fn title(&self) -> String {
        // The chosen song is the only bold one that isn't a key.
        let bold = self.paint.said().iter().find(|said| said.style.bold && said.style.size == 28.0);
        bold.map(|said| said.text.clone()).unwrap_or_default()
    }

    pub fn says(&self, words: &str) -> bool {
        self.paint.said().iter().any(|said| said.text == words)
    }

    /// A touch in the middle of these words.
    pub fn tap_word(&mut self, words: &str) {
        let found = self.paint.said().iter().rev().find(|said| said.text == words).map(|said| said.at.middle());
        let (x, y) = found.unwrap_or_else(|| panic!("nothing says {words}"));
        self.tap(x, y);
    }

    pub fn loads(&self) -> Vec<SongId> {
        self.wishes.iter().filter_map(|wish| if let Wish::Load(id) = wish { Some(*id) } else { None }).collect()
    }
}
