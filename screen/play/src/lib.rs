//! The waveform screen (rules W1 to W15, and D2, D3, D11 for what it says).
#![forbid(unsafe_code)]

mod below;
mod body;
mod rows;
mod tape;
mod top;

pub use body::{BELOW, Body, Do, Glow, OVER, glow};

use below::WHOLE;
use deck_catalogue::{News, Source};
use deck_controls::{Act, Button};
use deck_look::{
    Finger, Input, Keys, Open, Scene, Seen, Wish,
    card::{CardOf, Covers, Layout, card},
    parts::{Whole, source_says},
    theme,
};
use deck_paint::{Align, Area, HIGH, Paint, Style, WIDE, area};
use tape::Tape;

/// Seconds of music across the waveform, from close to far (rule W2).
const WIDTHS: [f64; 10] = [2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 33.0, 48.0];
/// It begins at 33.
const FIRST_WIDTH: usize = 8;
/// So long the knob is held for Grid, in nanoseconds (rule W10).
const HOLD: u64 = 600_000_000;
/// Each picture at 60 a second goes this part of the way to a new width.
const EASE: f64 = 0.3;
/// Between the top and the numbers: the waveform, with the beats above it and the keys under it.
const MIDDLE: Area = area(0.0, 90.0, WIDE, 394.0);
/// The top of the waveform, and how high a row of keys under it is.
const WAVE_TOP: f32 = 182.0;
const ROW: f32 = 100.0;

/// The keys on this screen.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Key {
    /// It asks for a folder of music.
    Source,
    /// The whole track: it goes to the place under the finger (rule W15).
    Whole,
    /// It opens and closes this.
    Opens(Open),
    Sound(Button),
    /// What is left, or what has passed (rule W13).
    Time,
    LoopSize(f64),
    Jump(f64),
    /// Moves the red marks by this many beats.
    Bars(i64),
    Reset,
}

/// The waveform screen.
#[derive(Default)]
pub struct Play {
    source: Source,
    songs: usize,
    keys: Keys<Key>,
    /// The key under the finger.
    held: Option<Key>,
    /// When the knob went down.
    knob: Option<u64>,
    open: Open,
    zoom: Zoom,
    /// The time shows what has passed.
    passed: bool,
    /// The track that is on the deck, for closing what belonged to the last one.
    load: Option<u64>,
    /// The beat of 0 to 3 that the owner made the first of a bar. It counts until another track is loaded.
    first: Option<u32>,
    /// The one of the analysis, as it was drawn last.
    known: Option<u32>,
    tape: Tape,
    whole: Whole,
    covers: Covers,
    thumb: top::Thumb,
}

/// How many seconds of music are across the waveform. It grows and shrinks over a few pictures.
struct Zoom {
    chosen: usize,
    seconds: f64,
    /// When the last picture was drawn.
    at: Option<u64>,
}

impl Default for Zoom {
    fn default() -> Zoom {
        Zoom { chosen: FIRST_WIDTH, seconds: WIDTHS[FIRST_WIDTH], at: None }
    }
}

impl Zoom {
    fn want(&self) -> f64 {
        WIDTHS[self.chosen]
    }

    /// Clockwise is closer.
    fn turn(&mut self, steps: i32) {
        let to = (self.chosen as i64 - i64::from(steps)).clamp(0, WIDTHS.len() as i64 - 1);
        self.chosen = to as usize;
    }

    /// The width for a picture at this moment.
    fn step(&mut self, now: u64) -> f64 {
        let gone = self.at.map_or(1.0, |at| now.saturating_sub(at) as f64 / 1e9);
        self.at = Some(now);
        let want = self.want();
        self.seconds += (want - self.seconds) * (1.0 - (1.0 - EASE).powf(gone * 60.0));
        if (self.seconds - want).abs() < 0.02 {
            self.seconds = want;
        }
        self.seconds
    }
}

impl Play {
    pub fn new() -> Play {
        Play::default()
    }

    /// Something about the source: its name and whether it is there.
    pub fn tell(&mut self, news: &News) {
        match news {
            News::Source(source) => {
                // Songs of another source don't count for this one.
                if name_of(source) != name_of(&self.source) {
                    self.songs = 0;
                }
                self.source = source.clone();
            }
            News::Songs(all) => self.songs = all.songs().len(),
            News::Cover { .. } | News::Small { .. } => {}
        }
    }

    /// Another screen comes, or this one again: no finger and no knob is down any more.
    pub fn leave(&mut self) {
        (self.held, self.knob, self.zoom.at) = (None, None, None);
        if matches!(self.open, Open::Grid | Open::Details) {
            self.open = Open::Nothing;
        }
    }

    pub fn input(&mut self, scene: &Scene, input: Input, wishes: &mut Vec<Wish>) {
        self.follow(scene);
        match input {
            Input::Button(Button::Back, true) => self.open = Open::Nothing,
            Input::Button(Button::Knob, true) => self.knob = Some(scene.now),
            Input::Button(Button::Knob, false) => self.knob = None,
            Input::Button(..) => {}
            Input::Turn { steps, .. } => {
                // Who turns the knob while it is down doesn't ask for Grid.
                self.knob = None;
                if self.open == Open::Grid { self.move_bars(scene, i64::from(steps)) } else { self.zoom.turn(steps) }
            }
            Input::Touch(Finger::Down, x, y) => {
                self.held = self.keys.at(x, y);
                match self.held {
                    Some(Key::Whole) => go_to(scene, x, wishes),
                    Some(key) => self.press(scene, key, wishes),
                    None => {}
                }
            }
            Input::Touch(Finger::Move, x, _) => {
                if self.held == Some(Key::Whole) {
                    go_to(scene, x, wishes);
                }
            }
            Input::Touch(Finger::Up | Finger::Cancel, ..) => {
                if let Some(Key::Sound(button)) = self.held.take() {
                    wishes.push(Wish::Sound(Act::Up(button)));
                }
            }
        }
    }

    /// Every key works when the finger comes down (rule L7).
    fn press(&mut self, scene: &Scene, key: Key, wishes: &mut Vec<Wish>) {
        match key {
            Key::Source => wishes.push(Wish::Open),
            Key::Opens(what) => self.open = if self.open == what { Open::Nothing } else { what },
            Key::Sound(button) => wishes.push(Wish::Sound(Act::Down(button))),
            Key::Time => self.passed = !self.passed,
            Key::LoopSize(beats) => wishes.push(Wish::Sound(Act::LoopSize(beats))),
            Key::Jump(beats) => wishes.push(Wish::Sound(Act::Jump(beats))),
            Key::Bars(beats) => self.move_bars(scene, beats),
            Key::Reset => self.first = None,
            Key::Whole => {}
        }
    }

    /// Another track closes what belonged to the last one, and forgets the marks that were moved.
    fn follow(&mut self, scene: &Scene) {
        let on = scene.deck.on.as_ref();
        let load = on.map(|on| on.load);
        if self.load != load {
            (self.load, self.first, self.open) = (load, None, Open::Nothing);
            // A finger that slides along the last track means nothing on this one.
            self.held.take_if(|key| *key == Key::Whole);
        }
        self.known = on.and_then(|on| on.bars.as_ref()?.first);
        if self.knob.is_some_and(|since| scene.now.saturating_sub(since) >= HOLD) {
            self.knob = None;
            self.open = if self.open == Open::Grid { Open::Nothing } else { Open::Grid };
        }
    }

    /// The beat of 0 to 3 that has the red mark.
    fn red(&self) -> Option<u32> {
        self.first.or(self.known)
    }

    fn move_bars(&mut self, scene: &Scene, beats: i64) {
        let Some(on) = scene.deck.on.as_ref() else { return };
        let Some(bars) = on.bars.as_ref().filter(|bars| bars.beats.places().len() > 1) else { return };
        self.first = match self.red() {
            Some(first) => Some((i64::from(first) + beats).rem_euclid(4) as u32),
            // Nobody knows the bars: the first turn puts a red mark on the beat nearest to now (rule W10).
            None => bars.beats.number(scene.deck.place, None).map(|n| (n.round().max(0.0) % 4.0) as u32),
        };
    }

    pub fn draw(&mut self, scene: &Scene, paint: &mut Paint, wishes: &mut Vec<Wish>) {
        // Everything that this screen shows is in the scene: it asks for nothing.
        let _ = wishes;
        self.follow(scene);
        self.keys.clear();
        let seconds = self.zoom.step(scene.now);
        // The waveform brings its own ground.
        paint.rect(area(0.0, 0.0, WIDE, WAVE_TOP), theme::GROUND);
        paint.rect(area(0.0, MIDDLE.bottom(), WIDE, HIGH - MIDDLE.bottom()), theme::GROUND);
        self.top(scene, paint);
        self.below(scene, paint);
        let on = scene.deck.on.as_ref();
        if let (Open::Details, Some(on)) = (self.open, on) {
            let of = CardOf { song: &on.song, cover: on.cover.as_ref(), with: master_of_others(scene) };
            paint.rect(MIDDLE, theme::GROUND);
            card(paint, MIDDLE, Layout::Over, of, &mut self.covers);
            return;
        }

        self.players(scene, paint);
        let row = matches!(self.open, Open::Loops | Open::Jumps | Open::Grid);
        let (keys, _) = MIDDLE.cut_bottom(if row { ROW } else { 0.0 });
        let wave = area(0.0, WAVE_TOP, WIDE, MIDDLE.bottom() - keys.h - WAVE_TOP);
        self.tape.draw(paint, wave, scene, seconds, self.red());
        paint.rect(keys, theme::GROUND);
        if on.is_some() {
            loop_mark(paint, wave, scene);
        } else if scene.deck.coming.is_none() {
            self.nothing(scene, paint, wave);
        }
        modes(paint, wave, self.open == Open::Grid);
        match self.open {
            Open::Loops => self.loops(scene, paint, keys),
            Open::Jumps => self.jumps(scene, paint, keys),
            Open::Grid => self.grid(scene, paint, keys),
            Open::Nothing | Open::Details => {}
        }
    }

    /// What to do on a deck without a track (rules D11, N1 to N6 and N11).
    fn nothing(&mut self, scene: &Scene, paint: &mut Paint, at: Area) {
        let says = source_says(&self.source, self.songs);
        let can_open = scene.can_open && says.is_some() && !matches!(self.source, Source::Reading { .. });
        let (first, second) = says.unwrap_or(("Press Browse and choose a track", String::new()));
        let lines = [if scene.silent { "No sound card" } else { "" }, first, &second];
        let lines = lines.iter().filter(|line| !line.is_empty());
        let high = 34.0 * lines.clone().count() as f32 + if can_open { 88.0 } else { 0.0 };
        let mut y = at.y + (at.h - high) / 2.0;
        let style = Style::new(24.0, theme::QUIET);
        for line in lines {
            paint.words(area(at.x + 40.0, y, at.w - 80.0, 34.0), Align::Middle, style, line);
            y += 34.0;
        }
        if can_open {
            let key = area(at.x + (at.w - 340.0) / 2.0, y + 20.0, 340.0, 68.0);
            let down = self.held == Some(Key::Source);
            paint.rect(key, if down { theme::PICK } else { theme::RAISED_2 });
            paint.words(key, Align::Middle, style.colour(theme::INK), "Open a folder of music");
            self.keys.add(key, Key::Source);
        }
    }

    pub fn seen(&self, seen: &mut Seen) {
        seen.open = self.open;
        seen.width = self.zoom.want();
        seen.first = self.red();
    }
}

/// A finger on the whole track. As on a CDJ with its needle lock, only on a deck that doesn't play.
fn go_to(scene: &Scene, x: f32, wishes: &mut Vec<Wish>) {
    if scene.deck.on.is_some() && !scene.playing() {
        wishes.push(Wish::Sound(Act::Place(f64::from((x - WHOLE.x) / WHOLE.w).clamp(0.0, 1.0))));
    }
}

/// The name of a source and its kind, to tell whether it is another one.
fn name_of(source: &Source) -> Option<(&str, deck_catalogue::SourceKind)> {
    match source {
        Source::None => None,
        Source::Reading { name, kind, .. }
        | Source::Ready { name, kind }
        | Source::Gone { name, kind }
        | Source::Unreadable { name, kind, .. } => Some((name, *kind)),
    }
}

/// The key of the master, when that is another player.
fn master_of_others(scene: &Scene) -> Option<deck_catalogue::Key> {
    if scene.master() { None } else { scene.master_key() }
}

/// Under the line of now: how long the loop is, or would be.
fn loop_mark(paint: &mut Paint, wave: Area, scene: &Scene) {
    use deck_look::{icons, parts};
    let Some(zone) = parts::loop_shown(scene) else { return };
    let rate = f64::from(scene.deck.on.as_ref().map_or(1, |on| on.rate).max(1));
    let text = match zone.beats {
        Some(beats) => parts::beats_text(beats),
        None if zone.on => {
            let seconds = (zone.end - zone.start) / rate / (1.0 + scene.deck.status.tempo).max(0.01);
            format!("{seconds:.1} s")
        }
        None => return,
    };
    let (ground, ink) = if zone.on { (theme::LOOP, theme::LOOP_INK) } else { (theme::GROUND, theme::QUIET) };
    let style = Style { bold: zone.on, ..Style::new(25.0, ink) };
    let wide = 8.0 + 30.0 + 6.0 + paint.width(style, &text) + 8.0;
    let at = area((wave.x + (wave.w - wide) / 2.0).round(), wave.bottom() - 32.0, wide.round(), 30.0);
    paint.rect(at, ground);
    paint.lines(&icons::LOOP, area(at.x + 8.0, at.y, 30.0, 30.0), icons::STROKE, ink);
    paint.words(area(at.x + 44.0, at.y, wide - 44.0, at.h), Align::Left, style, &text);
}

/// What the knob does: Zoom, or Grid.
fn modes(paint: &mut Paint, wave: Area, grid: bool) {
    let mut right = wave.right() - 14.0;
    for (word, on) in [("Grid", grid), ("Zoom", !grid)] {
        let style = Style::new(17.0, if on { theme::INK } else { theme::QUIET });
        let wide = (paint.width(style, word) + 16.0).round();
        let at = area(right - wide, wave.bottom() - 30.0, wide, 25.0);
        if on {
            paint.frame(at, 2.0, theme::PICK);
        }
        paint.words(at, Align::Middle, style, word);
        right -= wide + 6.0;
    }
}
