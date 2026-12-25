//! The show: everything between the hands and one picture, without a window. It belongs to one thread, the one that draws.
//! What it asks of the deck and of the shelf never waits, and neither of them waits for it.
use crate::{
    board::Said,
    clock::{Nanos, SECOND},
    deck::DeckHandle,
    music::Music,
};
use deck_catalogue::{Catalogue, News, Song, SongId, Source, SourceKind};
use deck_core::Track;
use deck_face::{BELOW, Bars, Body, Face, Finger, Input, OVER, OnDeck, Other, Scene, Screen, Seen, Wish};
use deck_paint::{HIGH, MoreFonts, Paint, WIDE, area};
use deck_shelf::{Opened, Place, Step, Ticket, Told};
use says::{BROKE_OFF, Eyes, Says, Waits};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

mod says;

/// A stick that gives nothing for this long hangs.
const HANGS: Nanos = SECOND;
/// When a song that was chosen isn't there after this long, something is wrong with the stick (D4).
const LATE: Nanos = 2 * SECOND;

/// How this show is set up.
#[derive(Debug, Clone, Copy)]
pub struct Setup {
    /// Draws the controls around the screen too, for a window.
    pub body: bool,
    /// Pixels for one step.
    pub scale: f32,
    pub player: u8,
    /// Days since 1 January 1970.
    pub today: u32,
    /// The program can ask for a folder.
    pub can_open: bool,
}

impl Setup {
    /// The size of the whole picture, in steps.
    pub fn size(self) -> (f32, f32) {
        if self.body { (WIDE, OVER + HIGH + BELOW) } else { (WIDE, HIGH) }
    }
}

/// What comes to the show from the hands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hand {
    Input(Input),
    /// The mouse on the drawn controls, in steps of the whole picture. What it does to the deck was already done.
    Mouse(Finger, f32, f32),
    Scroll(f32, f32, f32),
    /// A key of the keyboard, for how its button looks.
    Key(deck_controls::Button, bool),
    /// The knob turned by itself, or with the keyboard: the drawn one turns with it.
    Turned(i32),
}

/// A song that was chosen, until it can be heard.
struct Chosen {
    ticket: Ticket,
    song: Song,
    id: SongId,
    at: Nanos,
    /// The number of the load, once the deck was told.
    load: Option<u64>,
    /// The songs before it still fill the memory (D12).
    no_room: bool,
    /// Since then, only the stick can keep it waiting.
    since: Nanos,
}

/// A track that went to the deck.
struct Landed {
    ticket: Ticket,
    load: u64,
    track: Arc<Track>,
    on: OnDeck,
    /// What the shelf said at the end: the whole file was read, or only a part.
    whole: Option<bool>,
    /// The last look at it is on the deck.
    done: bool,
    /// Its stick went away before all of it was read. When that comes back, this reading doesn't go on (D10).
    lost: bool,
    /// When more of it was read the last time, and when the shelf said that this is all.
    grew: Nanos,
    ended: Option<Nanos>,
    /// The screen said that its file is damaged.
    told: bool,
}

impl Landed {
    /// Its source isn't there any more. A reading that broke off just before was broken off by that: the news of the two
    /// come in any order. One that ended long before is a damaged file, and nothing more would have come.
    fn source_went(&mut self, now: Nanos) {
        self.lost |= match self.whole {
            None => true,
            Some(whole) => !whole && self.ended.is_some_and(|ended| now.saturating_sub(ended) < BROKE_OFF),
        };
    }
}

pub struct Show {
    setup: Setup,
    face: Face,
    body: Body,
    paint: Paint,
    music: Box<dyn Music>,
    deck: Arc<DeckHandle>,
    songs: Arc<Catalogue>,
    source: Source,
    /// The last source that had a name.
    name: Option<(String, SourceKind)>,
    chosen: Option<Chosen>,
    landed: Vec<Landed>,
    /// What went wrong, for as long as the screen says it.
    says: Says,
    other: Option<Other>,
    asks_for_folder: bool,
    /// A part of the screen broke this many times. The music never notices.
    pub panics: u64,
}

impl Show {
    pub fn new(setup: Setup, music: Box<dyn Music>, deck: Arc<DeckHandle>) -> Show {
        let (wide, high) = setup.size();
        Show {
            setup,
            face: Face::new(),
            body: Body::new(),
            paint: Paint::new(wide, high, setup.scale),
            music,
            deck,
            songs: Arc::default(),
            source: Source::None,
            name: None,
            chosen: None,
            landed: Vec::new(),
            says: Says::default(),
            other: None,
            asks_for_folder: false,
            panics: 0,
        }
    }

    /// The picture that was drawn last.
    pub fn paint(&self) -> &Paint {
        &self.paint
    }

    pub fn setup(&self) -> Setup {
        self.setup
    }

    pub fn source(&self) -> &Source {
        &self.source
    }

    pub fn songs(&self) -> &Catalogue {
        &self.songs
    }

    pub fn seen(&self) -> Seen {
        self.face.seen()
    }

    /// The song that is coming, and the one that was refused, with the words about it.
    pub fn loading(&self) -> (Option<&Song>, Option<(&Song, &Arc<str>)>) {
        (self.chosen.as_ref().map(|chosen| &chosen.song), self.says.refused())
    }

    /// Another size of a step, in pixels.
    pub fn resize(&mut self, scale: f32) {
        self.setup.scale = scale;
        let (wide, high) = self.setup.size();
        self.paint.resize(wide, high, scale);
    }

    pub fn add_fonts(&mut self, fonts: MoreFonts) {
        self.paint.add_fonts(fonts);
    }

    /// What the other player does. Until there is a cable, only a test says it.
    pub fn set_other(&mut self, other: Option<Other>) {
        self.other = other;
    }

    /// News of the button board.
    pub fn board(&mut self, said: Said) {
        match said {
            Said::Here => self.says.buttons(true),
            Said::Gone => self.says.buttons(false),
            Said::Fault(fault) => self.says.fault(&fault.to_string()),
        }
    }

    /// The words on the screen about what is wrong with the buttons or the source, and how many more wait for them.
    pub fn fault(&self) -> (Option<&Arc<str>>, usize) {
        (self.says.now(), self.says.waiting())
    }

    /// Another source of music.
    pub fn open(&mut self, place: Option<Place>) {
        self.music.open(place);
        // After it was pulled out, the same one can come back. Its name says whether it is.
        if !self.source.is_away() {
            self.name = None;
            self.forget_ids();
        }
    }

    /// For a test: from here on the source counts as pulled out, as when the shelf says so.
    pub fn pull(&mut self, now: Nanos) {
        if let Some((name, kind)) = self.source.named() {
            self.news(News::Source(Source::Gone { name: name.into(), kind }), now);
        }
    }

    /// The numbers of the songs belong to a source that isn't there any more.
    fn forget_ids(&mut self) {
        for landed in &mut self.landed {
            landed.on.id = None;
            landed.done = false;
        }
    }

    /// The owner wants to choose a folder. It says so once.
    pub fn take_open(&mut self) -> bool {
        std::mem::take(&mut self.asks_for_folder)
    }

    /// Nothing is being read, for a test.
    pub fn quiet(&self) -> bool {
        self.music.quiet()
    }

    /// A touch, the knob, or a button of the screen, at the moment `when`.
    pub fn hand(&mut self, hand: Hand, when: Nanos) {
        self.guarded(|show| {
            let scene = show.scene(when);
            match hand {
                Hand::Input(input) => show.face.input(&scene, input),
                // The window has done what these say, so here they only change how the controls look.
                Hand::Mouse(finger, x, y) => drop(show.body.mouse(&scene, finger, x, y)),
                Hand::Scroll(x, y, down) => drop(show.body.scroll(&scene, x, y, down)),
                Hand::Key(button, down) => show.body.key(button, down),
                Hand::Turned(steps) => show.body.turned(steps),
            }
            show.wishes(when);
        });
    }

    /// Hears what is new, and draws one picture of the moment `now`. Says whether it is another one than the last.
    pub fn picture(&mut self, now: Nanos) -> bool {
        self.guarded(|show| {
            show.hear(now);
            // On a deck without a track, and in the lists, the middle of the screen says what is wrong with the source.
            let source_elsewhere =
                show.face.screen() != Screen::Wave || show.landed.is_empty() && show.chosen.is_none();
            show.says.picture(now, Eyes { source_elsewhere, asked: show.face.asks() });
            let scene = show.scene(now);
            show.paint.begin();
            if show.setup.body {
                show.body.shows(show.face.seen().screen);
                show.body.draw(&scene, &mut show.paint);
                let face = &mut show.face;
                show.paint.moved(0.0, OVER, |paint| {
                    paint.clip(area(0.0, 0.0, WIDE, HIGH), |paint| face.draw(&scene, paint));
                });
            } else {
                show.face.draw(&scene, &mut show.paint);
            }
            show.wishes(now);
            show.paint.finish()
        })
        .unwrap_or(false)
    }

    /// What the shelf found since the last time. The picture does it too: this is for a test that waits.
    pub fn hear(&mut self, now: Nanos) {
        for told in self.music.told() {
            match told {
                Told::News(news) => self.news(news, now),
                Told::Load { ticket, step } => self.step(ticket, step, now),
            }
        }
        self.keep_up(now);
    }

    fn news(&mut self, news: News, now: Nanos) {
        match &news {
            News::Songs(songs) => self.songs = songs.clone(),
            News::Source(source) => {
                self.source = source.clone();
                self.says.source(source, now);
                if source.is_away() {
                    self.landed.iter_mut().for_each(|landed| landed.source_went(now));
                }
                // Another stick in place of the one that was there. The same one can go and come back (N4).
                if let Some(new) = source.named().map(|(name, kind)| (name.to_owned(), kind))
                    && self.name.as_ref() != Some(&new)
                    && self.name.replace(new).is_some()
                {
                    self.forget_ids();
                }
            }
            _ => {}
        }
        self.face.tell(news);
    }

    fn step(&mut self, ticket: Ticket, step: Step, now: Nanos) {
        match step {
            Step::Open(opened) => {
                // Only the newest choice counts (D5).
                let Some(chosen) = self.chosen.as_mut().filter(|chosen| chosen.ticket == ticket) else {
                    return;
                };
                let landed = land(&self.deck, ticket, chosen.id, opened, now);
                chosen.load = Some(landed.load);
                // The last one can still be heard for a moment, but its own news matters no more.
                self.landed = vec![landed];
            }
            Step::NoRoom(waits) => {
                if let Some(chosen) = self.chosen.as_mut().filter(|chosen| chosen.ticket == ticket) {
                    (chosen.no_room, chosen.since) = (waits, now);
                }
            }
            Step::Refused { why } => {
                if let Some(chosen) = self.chosen.take_if(|chosen| chosen.ticket == ticket && chosen.load.is_none()) {
                    eprintln!("'{}' can't be played: {why}", chosen.song.title);
                    self.says.refuse(chosen.song, &why, chosen.at, &self.source, now);
                    self.deck.coming(None);
                }
            }
            Step::Wave(wave) => {
                if let Some(landed) = self.landed.iter_mut().find(|landed| landed.ticket == ticket) {
                    landed.on.wave = Some(wave);
                    landed.done = false;
                }
            }
            Step::Cover(cover) => {
                if let Some(landed) = self.landed.iter_mut().find(|landed| landed.ticket == ticket) {
                    landed.on.cover = Some(cover);
                    landed.done = false;
                }
            }
            Step::Names(song) => {
                if let Some(landed) = self.landed.iter_mut().find(|landed| landed.ticket == ticket) {
                    let old = std::mem::replace(&mut landed.on.song, song);
                    // Its beats are known better by now, or its length.
                    if landed.on.bars.is_some() {
                        landed.on.song.bpm = old.bpm;
                    }
                    if landed.whole == Some(true) || landed.on.song.seconds <= 0.0 {
                        landed.on.song.seconds = old.seconds;
                    }
                    landed.done = false;
                }
            }
            Step::Beats { bpm, beats, first } => {
                if let Some(landed) = self.landed.iter_mut().find(|landed| landed.ticket == ticket) {
                    self.deck.beats(landed.load, beats.clone(), now);
                    landed.on.song.bpm = Some(bpm);
                    landed.on.bars = Some(Bars { beats, first });
                    landed.done = false;
                }
            }
            Step::End { whole } => {
                if let Some(landed) = self.landed.iter_mut().find(|landed| landed.ticket == ticket) {
                    landed.whole = Some(whole);
                    landed.ended = Some(now);
                    landed.done = false;
                }
            }
        }
    }

    /// Tells the deck how much of the newest track was read, as long as that grows.
    fn keep_up(&mut self, now: Nanos) {
        let gone = self.source.is_away();
        let late = |chosen: &Chosen| {
            chosen.load.is_none() && now.saturating_sub(if chosen.no_room { chosen.at } else { chosen.since }) >= LATE
        };
        let late = self.chosen.as_ref().filter(|chosen| late(chosen)).map(|chosen| chosen.no_room);
        let mut waits = !gone && late == Some(false);
        for landed in &mut self.landed {
            let read = landed.track.decoded();
            if read != landed.on.read {
                landed.grew = now;
            }
            // Without its number, it belongs to a source that isn't there any more. While it is still being read, it is
            // only another folder that was opened.
            if gone || landed.on.id.is_none() && landed.whole.is_some() {
                landed.source_went(now);
            }
            // It ended too early, and no news came that its stick is gone: the file is to blame.
            let early = landed.whole == Some(false) && !landed.lost && landed.on.ends().is_some();
            if early && !landed.told && landed.ended.is_some_and(|ended| now.saturating_sub(ended) >= BROKE_OFF) {
                landed.told = true;
                self.says.only_a_part();
            }
            // A stick that hangs says nothing at all.
            let hangs = landed.whole.is_none() && now.saturating_sub(landed.grew) > HANGS;
            // All of the sound can be there while its beats are still looked for.
            waits |= hangs && !landed.lost && landed.on.ends().is_some();
            self.deck.lost(landed.load, (landed.lost || hangs) && landed.whole != Some(true));
            if landed.done && read == landed.on.read {
                continue;
            }
            landed.on.read = read;
            landed.on.frames = match landed.whole {
                Some(true) => landed.track.len().unwrap_or(read),
                // A file that is cut keeps its full width (D9).
                _ => landed.on.frames.max(frames(&landed.track, &landed.on.song)),
            };
            if landed.whole == Some(true) && landed.on.rate > 0 {
                // It can have been a guess.
                landed.on.song.seconds = landed.on.frames as f64 / f64::from(landed.on.rate);
            }
            landed.done = landed.whole.is_some();
            self.deck.show(landed.load, Arc::new(landed.on.clone()));
        }
        let memory = (late == Some(true)).then_some(Waits::Memory);
        self.says.waits(if waits { Some(Waits::Source) } else { memory }, &self.source);
    }

    fn scene(&mut self, now: Nanos) -> Scene {
        let (mut deck, _) = self.deck.deck(now);
        // The new one is there as soon as it can be heard.
        let heard = deck.on.as_ref().map(|on| on.load);
        self.chosen.take_if(|chosen| chosen.load.is_some() && chosen.load <= heard);
        deck.coming = self.chosen.as_ref().map(|chosen| chosen.song.clone());
        deck.refused = self.says.refused().map(|(song, words)| (song.clone(), words.clone()));
        Scene {
            now,
            today: self.setup.today,
            player: self.setup.player,
            deck,
            other: self.other,
            can_open: self.setup.can_open,
            fault: self.says.now().cloned(),
            silent: self.deck.silent(),
        }
    }

    fn wishes(&mut self, when: Nanos) {
        for wish in self.face.take_wishes() {
            match wish {
                Wish::Sound(act) => self.deck.act(act, when),
                Wish::Load(id) => {
                    let Some(song) = self.songs.song(id).cloned() else {
                        continue;
                    };
                    self.says.chosen();
                    self.deck.coming(Some(when));
                    self.chosen = Some(Chosen {
                        ticket: self.music.load(id),
                        song,
                        id,
                        at: when,
                        load: None,
                        no_room: false,
                        since: when,
                    });
                }
                Wish::Cover(id) => self.music.cover(id),
                Wish::Small(id) => self.music.small(id),
                Wish::Open => self.asks_for_folder |= self.setup.can_open,
            }
        }
    }

    /// When a part of the screen breaks, the next picture tries again. The sound doesn't notice, and nor do the buttons.
    fn guarded<R>(&mut self, work: impl FnOnce(&mut Show) -> R) -> Option<R> {
        let result = catch_unwind(AssertUnwindSafe(|| work(self)));
        if result.is_err() {
            self.panics += 1;
            // It can have stopped in the middle of a picture.
            let (wide, high) = self.setup.size();
            self.paint = Paint::new(wide, high, self.setup.scale);
        }
        result.ok()
    }
}

/// Puts a track on the deck.
fn land(deck: &DeckHandle, ticket: Ticket, id: SongId, opened: Opened, now: Nanos) -> Landed {
    let Opened { track, song, cover, beats, first, wave } = opened;
    let on = OnDeck {
        load: 0,
        id: Some(id),
        cover,
        rate: track.rate(),
        frames: frames(&track, &song),
        read: track.decoded(),
        bars: beats.clone().map(|beats| Bars { beats, first }),
        wave,
        song,
    };
    let load = deck.load(track.clone(), beats, on.clone(), now);
    Landed {
        ticket,
        load,
        track,
        on: OnDeck { load, ..on },
        whole: None,
        done: false,
        lost: false,
        grew: now,
        ended: None,
        told: false,
    }
}

/// How long the track says it is, or how long it became. One that broke off before it came to the deck is known here only
/// by what its song says. When it was read to its end, `keep_up` puts the right length in.
fn frames(track: &Track, song: &Song) -> u64 {
    let said = song.seconds * f64::from(track.rate());
    let said = if said.is_finite() && said > 0.0 { said.min(deck_core::MAX_FRAMES as f64) as u64 } else { 0 };
    let own = if track.len().is_some() { None } else { track.expected_len() };
    own.unwrap_or(said).max(track.decoded())
}
