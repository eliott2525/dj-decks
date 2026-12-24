//! A made-up track on a deck, and hands for the screen.
#![allow(dead_code)]
use deck_catalogue::{Catalogue, Key, News, Song, Source, SourceKind};
use deck_core::{Beats, State, Status};
use deck_look::{Bars, Deck, Finger, Input, OnDeck, Scene, Seen, Wish};
use deck_paint::{HIGH, Paint, Said, WIDE};
use deck_play_view::Play;
use decks_wave::{Column, Wave};
use std::sync::Arc;

pub const RATE: u32 = 44_100;
/// Two beats in a second.
pub const BPM: f64 = 120.0;

/// Four minutes of sound that is different everywhere, with a beat every half second.
pub fn track() -> OnDeck {
    let mut state = 7_u32;
    let mut some = move |most: u32| {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (state >> 16) % most
    };
    let columns = (0..240 * 150).map(|i| {
        let fall = 200 - (i % 75) * 2;
        Column { peak: 255, low: (fall + some(50)) as u8, mid: (fall / 2 + some(60)) as u8, high: some(120) as u8 }
    });
    OnDeck {
        load: 1,
        id: Some(3),
        song: Song {
            title: "A Name".into(),
            artist: "Somebody".into(),
            seconds: 240.0,
            bpm: Some(BPM),
            key: Key::parse("8A"),
            ..Song::default()
        },
        rate: RATE,
        frames: 240 * u64::from(RATE),
        read: 240 * u64::from(RATE),
        bars: Some(Bars { beats: Arc::new(Beats::steady(BPM, 0.0, RATE, 240 * u64::from(RATE))), first: Some(0) }),
        wave: Some(Arc::new(Wave { rate: RATE, frames: 240 * u64::from(RATE), columns: columns.collect() })),
        ..OnDeck::default()
    }
}

/// This track, paused at so many seconds.
pub fn at(on: &OnDeck, seconds: f64) -> Scene {
    let place = seconds * f64::from(on.rate);
    Scene {
        now: 5_000_000_000,
        player: 1,
        deck: Deck {
            status: Status {
                state: State::Paused,
                position: place,
                quantize: true,
                key_lock: true,
                ..Status::default()
            },
            state: State::Paused,
            place,
            on: Some(Arc::new(on.clone())),
            jump: 4.0,
            ..Deck::default()
        },
        ..Scene::default()
    }
}

/// The same moment with another track, or another state of it.
pub fn with(scene: &Scene, change: impl FnOnce(&mut OnDeck)) -> Scene {
    let mut scene = scene.clone();
    change(Arc::make_mut(scene.deck.on.as_mut().unwrap()));
    scene
}

/// The screen, what it draws on, and what it asked for.
pub struct Hands {
    pub play: Play,
    pub paint: Paint,
    pub wishes: Vec<Wish>,
}

impl Hands {
    pub fn new() -> Hands {
        let mut hands = Hands { play: Play::new(), paint: Paint::new(WIDE, HIGH, 1.0), wishes: Vec::new() };
        hands.source(Source::Ready { name: "STICK".into(), kind: SourceKind::Prepared }, 3);
        hands
    }

    pub fn source(&mut self, source: Source, songs: usize) {
        self.play.tell(&News::Source(source));
        let all = vec![Song { title: "a".into(), ..Song::default() }; songs];
        self.play.tell(&News::Songs(Arc::new(Catalogue::new(all, Vec::new()))));
    }

    pub fn draw(&mut self, scene: &Scene) {
        self.paint.begin();
        self.play.draw(scene, &mut self.paint, &mut self.wishes);
        self.paint.finish();
    }

    pub fn input(&mut self, scene: &Scene, input: Input) {
        self.play.input(scene, input, &mut self.wishes);
    }

    /// Draws, and touches the middle of these words.
    pub fn touch(&mut self, scene: &Scene, words: &str) {
        self.draw(scene);
        let (x, y) = self.find(words).unwrap_or_else(|| panic!("{words} isn't on the screen")).at.middle();
        self.finger(scene, x, y);
        self.draw(scene);
    }

    pub fn finger(&mut self, scene: &Scene, x: f32, y: f32) {
        self.input(scene, Input::Touch(Finger::Down, x, y));
        self.input(scene, Input::Touch(Finger::Up, x, y));
    }

    pub fn find(&self, words: &str) -> Option<&Said> {
        self.paint.said().iter().find(|said| said.text == words)
    }

    pub fn says(&self, words: &str) -> bool {
        self.find(words).is_some()
    }

    pub fn seen(&self) -> Seen {
        let mut seen = Seen::default();
        self.play.seen(&mut seen);
        seen
    }

    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * WIDE as usize + x) * 4;
        self.paint.pixels()[i..i + 3].try_into().unwrap()
    }
}
