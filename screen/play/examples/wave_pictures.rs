//! Pictures of the waveform screen in every state, to look at:
//!
//!     cargo run -p deck-play-view --example wave_pictures -- MUSIC OUT [SCALE]
//!
//! MUSIC is what `bun screen/test/music.js` writes. The states with a picture of the prototype have its name.
mod common;
use common::{Any, Music, on_beat, write};
use deck_catalogue::{Catalogue, News, Song, Source, SourceKind};
use deck_controls::Button;
use deck_core::{Loop, State};
use deck_look::{Bars, Finger, Input, OnDeck, Other, Scene, Screen};
use deck_paint::{HIGH, Paint, WIDE, fonts_of_the_computer};
use deck_play_view::{BELOW, Body, OVER, Play};
use std::{path::PathBuf, sync::Arc};

struct Camera {
    out: PathBuf,
    paint: Paint,
}

impl Camera {
    /// What the hands do, and then the picture of a second later.
    fn photo(&mut self, name: &str, play: &mut Play, scene: &mut Scene, hands: &[Input]) -> Any<()> {
        for hand in hands {
            self.draw(play, scene);
            play.input(scene, *hand, &mut Vec::new());
        }
        for _ in 0..60 {
            scene.now += 16_666_667;
            self.draw(play, scene);
        }
        self.paint.finish();
        write(&self.out.join(format!("{name}.png")), self.paint.size(), self.paint.pixels())
    }

    fn draw(&mut self, play: &mut Play, scene: &Scene) {
        self.paint.begin();
        play.draw(scene, &mut self.paint, &mut Vec::new());
    }
}

fn turn(steps: i32) -> Input {
    Input::Turn { steps, rate: 0.0 }
}

fn touch(x: f32, y: f32) -> [Input; 2] {
    [Input::Touch(Finger::Down, x, y), Input::Touch(Finger::Up, x, y)]
}

fn with(scene: &Scene, change: impl FnOnce(&mut OnDeck)) -> Scene {
    let mut scene = scene.clone();
    if let Some(on) = &mut scene.deck.on {
        change(Arc::make_mut(on));
    }
    scene
}

fn main() -> Any<()> {
    let mut args = std::env::args().skip(1);
    let music = Music(args.next().ok_or("where is the music?")?.into());
    let out = PathBuf::from(args.next().ok_or("where do the pictures go?")?);
    let scale = args.next().map_or(Ok(1.0), |s| s.parse())?;
    std::fs::create_dir_all(&out)?;
    let mut paint = Paint::new(WIDE, HIGH, scale);
    paint.add_fonts(fonts_of_the_computer());
    let mut camera = Camera { out: out.clone(), paint };
    let ready = Source::Ready { name: "STICK".into(), kind: SourceKind::Prepared };
    let songs = |many: usize| {
        News::Songs(Arc::new(Catalogue::new(vec![Song { title: "a".into(), ..Song::default() }; many], Vec::new())))
    };
    let play_with = |source: &Source, many: usize| {
        let mut play = Play::new();
        play.tell(&News::Source(source.clone()));
        play.tell(&songs(many));
        play
    };
    let new = || play_with(&ready, 5000);

    let tide = music.load(17)?;
    let start = on_beat(&tide, 126.0);
    let mut scene = start.clone();
    let mut play = new();
    let c = &mut camera;
    c.photo("wave", &mut play, &mut scene, &[])?;
    c.photo("wave-far", &mut play, &mut scene, &[turn(-5)])?;
    c.photo("wave-near", &mut play, &mut scene, &[turn(9)])?;
    let mut switched = scene.clone();
    let status = &mut switched.deck.status;
    (status.slip, status.key_lock, status.tempo) = (true, false, 0.011);
    c.photo("wave-switches", &mut play, &mut switched, &[turn(-5)])?;
    scene.now = switched.now;
    c.photo("jumps", &mut play, &mut scene, &touch(1200.0, 40.0))?;
    play.input(&scene, Input::Button(Button::Back, true), &mut Vec::new());
    play.input(&scene, Input::Button(Button::Knob, true), &mut Vec::new());
    c.photo("grid", &mut play, &mut scene, &[])?;
    c.photo("grid", &mut play, &mut scene, &[turn(1)])?;
    play.input(&scene, Input::Button(Button::Back, true), &mut Vec::new());
    c.photo("details", &mut play, &mut scene, &touch(500.0, 40.0))?;

    let mut scene = start.clone();
    let mut play = new();
    let place = scene.deck.place;
    scene.deck.status.mark = Some(place.round() as u64);
    scene.deck.status.cue = place.round() as u64;
    c.photo("loop-in", &mut play, &mut scene, &[&[turn(3)][..], &touch(1080.0, 40.0)].concat())?;
    let mut looped = on_beat(&tide, 128.0);
    looped.now = scene.now;
    looped.deck.status.cue = scene.deck.status.cue;
    let length = 4.0 * 60.0 / 136.0 * f64::from(tide.rate);
    looped.deck.status.looping = Some(Loop { start: looped.deck.place.round() as u64, length });
    looped.deck.status.loop_beats = Some(4.0);
    c.photo("loop", &mut play, &mut looped, &[])?;
    looped.deck.status.loop_beats = None;
    looped.deck.status.ghost = Some(looped.deck.place + 3.0 * length);
    c.photo("x-loop-seconds-ghost", &mut play, &mut looped, &[])?;

    let late = music.load(42)?;
    let other = |player, on: &OnDeck, beat: f64, master| Other {
        player,
        beat,
        bpm: on.song.bpm.unwrap_or(0.0),
        key: on.song.key,
        playing: false,
        master,
    };
    // The first one played for a moment before the picture, so its beat is read from the picture.
    let mut one = on_beat(&tide, 129.26);
    one.other = Some(other(2, &late, 30.0, false));
    c.photo("two-master", &mut new(), &mut one, &[])?;
    let mut two = on_beat(&late, 30.0);
    two.player = 2;
    two.other = Some(other(1, &tide, 129.32, true));
    c.photo("two-other", &mut new(), &mut two, &[])?;

    // The states that have no picture.
    let empty =
        Scene { now: 1, player: 1, deck: deck_look::Deck { jump: 4.0, ..Default::default() }, ..Scene::default() };
    let window = Scene { can_open: true, ..empty.clone() };
    c.photo("x-empty-ready", &mut new(), &mut empty.clone(), &[])?;
    c.photo("x-empty-none", &mut play_with(&Source::None, 0), &mut empty.clone(), &[])?;
    c.photo("x-empty-none-window", &mut play_with(&Source::None, 0), &mut window.clone(), &[])?;
    let reading = Source::Reading { name: "STICK".into(), kind: SourceKind::Prepared, songs: 1234 };
    c.photo("x-empty-reading", &mut play_with(&reading, 0), &mut window.clone(), &[])?;
    c.photo("x-empty-nothing-on-it", &mut play_with(&ready, 0), &mut window.clone(), &[])?;
    let why = "It is in a format that this player can’t open".into();
    let broken = Source::Unreadable { name: "STICK".into(), kind: SourceKind::Prepared, why };
    c.photo("x-empty-unreadable", &mut play_with(&broken, 0), &mut window.clone(), &[])?;
    let gone = Source::Gone { name: "MUSIC".into(), kind: SourceKind::Folder };
    c.photo("x-gone", &mut play_with(&gone, 5000), &mut start.clone(), &[])?;
    let (name, kind) = (String::from("STICK"), SourceKind::Player(1));
    let there = Source::Ready { name: name.clone(), kind };
    c.photo("x-other-player", &mut play_with(&there, 5000), &mut start.clone(), &[])?;
    let silent = Source::Silent { name, kind };
    c.photo("x-silent-empty", &mut play_with(&silent, 5000), &mut empty.clone(), &[])?;
    let mut lost = with(&start, |on| on.read = (start.deck.place + 12.0 * f64::from(on.rate)) as u64);
    lost.fault = Some("Player 1 doesn’t answer".into());
    c.photo("x-silent", &mut play_with(&silent, 5000), &mut lost, &[])?;

    let mut loading = start.clone();
    loading.deck.coming = Some(late.song.clone());
    c.photo("x-loading", &mut new(), &mut loading, &[])?;
    let mut refused = start.clone();
    refused.deck.refused = Some((late.song.clone(), "This file can’t be played: there is no sound in it".into()));
    c.photo("x-refused", &mut new(), &mut refused, &[])?;

    let place = start.deck.place;
    let mut half = with(&start, |on| {
        if let Some(wave) = &mut on.wave {
            Arc::make_mut(wave).columns.truncate(((place / f64::from(on.rate) + 6.0) * 150.0) as usize);
        }
        on.bars = None;
        on.song.bpm = None;
        on.song.key = None;
        on.cover = None;
        on.read = on.frames / 3;
    });
    c.photo("x-being-read", &mut new(), &mut half, &[])?;
    // A prepared song brings its whole waveform. The sound of it ends 12 seconds after now.
    let mut short = with(&start, |on| on.read = (place + 12.0 * f64::from(on.rate)) as u64);
    c.photo("x-loaded-part", &mut play_with(&ready, 5000), &mut short, &[])?;
    c.photo("x-loaded-part-near", &mut play_with(&ready, 5000), &mut short, &[turn(-4)])?;
    let mut wrong = refused.clone();
    wrong.fault = Some("The buttons don’t answer".into());
    c.photo("x-refused-no-buttons", &mut new(), &mut wrong, &[])?;
    let mut wrong = loading.clone();
    wrong.fault = Some("The buttons don’t answer".into());
    c.photo("x-loading-no-buttons", &mut new(), &mut wrong, &[])?;
    let mut plain = with(&start, |on| on.bars = None);
    c.photo("x-no-beats-loops", &mut new(), &mut plain, &touch(1080.0, 40.0))?;
    c.photo("x-no-beats-jumps", &mut new(), &mut plain, &touch(1200.0, 40.0))?;
    let no_bars = |on: &mut OnDeck| on.bars = on.bars.take().map(|bars| Bars { first: None, ..bars });
    c.photo("x-unknown-bars", &mut new(), &mut with(&start, no_bars), &[turn(3)])?;
    let mut soon = on_beat(&tide, 460.0);
    (soon.deck.state, soon.deck.status.state) = (State::Playing, State::Playing);
    c.photo("x-last-seconds", &mut new(), &mut soon, &touch(500.0, 550.0))?;
    c.photo("x-last-seconds-left", &mut new(), &mut soon, &[])?;
    c.photo("x-start", &mut new(), &mut on_beat(&tide, 1.0), &[])?;
    let mut long = with(&start, |on| {
        on.song.title = "The Longest Name That Anybody Has Ever Given to a Piece of Music (Somebody’s Extended Club Mix, 2026 Edition)".into();
    });
    c.photo("x-long-title", &mut new(), &mut long, &[])?;
    let mut far = with(&start, |on| on.song.title = "夜明けのメロディー (真夜中ミックス)".into());
    c.photo("x-japanese", &mut new(), &mut far, &[])?;

    // The drawn controls around the screen, as in a window.
    let high = OVER + HIGH + BELOW;
    camera.paint.resize(WIDE, high, scale);
    let mut body = Body::new();
    for (name, scene) in [("body", &start), ("body-loop", &looped), ("body-soon", &soon), ("body-empty", &window)] {
        let mut play = new();
        body.shows(if name == "body-loop" { Screen::Browse } else { Screen::Wave });
        if name == "body-loop" {
            body.key(Button::Eight, true);
        }
        camera.paint.begin();
        body.draw(scene, &mut camera.paint);
        camera.paint.moved(0.0, OVER, |paint| play.draw(scene, paint, &mut Vec::new()));
        camera.paint.finish();
        body.key(Button::Eight, false);
        write(&out.join(format!("{name}.png")), camera.paint.size(), camera.paint.pixels())?;
    }
    Ok(())
}
