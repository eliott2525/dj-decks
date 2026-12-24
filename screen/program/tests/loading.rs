//! What happens to the deck when a song is loaded, and when the stick goes (rules D1 to D11 and N4 of `../SPEC.md`). The
//! test plays the part of the shelf: it says each step by hand.
use deck_catalogue::{Catalogue, News, Song, SongId, Source, SourceKind};
use deck_controls::{Act, Button};
use deck_core::{Beats, Engine, State, Track, TrackWriter};
use deck_face::{Input, Screen};
use deck_live::Player;
use deck_screen::{
    clock::{MS, Nanos, SECOND},
    deck::{self, DeckHandle},
    music::Music,
    show::{Hand, Setup, Show},
    sound::{RATE, Steps},
};
use deck_shelf::{Opened, Place, Step, Ticket, Told};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

const BEAT: usize = 24_000;

/// What the test says as the shelf, and what the show asked for.
#[derive(Default, Clone)]
struct Feed(Arc<(Mutex<Vec<Told>>, AtomicU64)>);

impl Feed {
    fn tell(&self, told: Told) {
        self.0.0.lock().unwrap().push(told);
    }

    fn step(&self, ticket: Ticket, step: Step) {
        self.tell(Told::Load { ticket, step });
    }

    fn source(&self, source: Source) {
        self.tell(Told::News(News::Source(source)));
    }

    /// The number of the last load that was asked for.
    fn asked(&self) -> Ticket {
        self.0.1.load(Ordering::Relaxed)
    }
}

impl Music for Feed {
    fn told(&mut self) -> Vec<Told> {
        std::mem::take(&mut self.0.0.lock().unwrap())
    }
    fn cover(&self, _: SongId) {}
    fn small(&self, _: SongId) {}
    fn load(&mut self, _: SongId) -> Ticket {
        self.0.1.fetch_add(1, Ordering::Relaxed) + 1
    }
    fn open(&mut self, _: Option<Place>) {}
    fn quiet(&self) -> bool {
        true
    }
}

struct Test {
    show: Show,
    deck: Arc<DeckHandle>,
    card: Steps,
    feed: Feed,
    now: Nanos,
}

fn name(name: &str) -> (String, SourceKind) {
    (name.into(), SourceKind::Prepared)
}

fn ready(is: &str) -> Source {
    let (name, kind) = name(is);
    Source::Ready { name, kind }
}

fn gone(is: &str) -> Source {
    let (name, kind) = name(is);
    Source::Gone { name, kind }
}

fn song(title: &str) -> Song {
    Song { title: title.into(), artist: "Somebody".into(), seconds: 60.0, bpm: Some(120.0), ..Song::default() }
}

impl Test {
    fn new() -> Test {
        let (remote, player): (_, Player<Engine>) = deck::engine(RATE);
        let deck = Arc::new(DeckHandle::new(remote, SECOND));
        let feed = Feed::default();
        let setup = Setup { body: false, scale: 0.25, player: 1, today: 20_000, can_open: false };
        let show = Show::new(setup, Box::new(feed.clone()), deck.clone());
        let test = Test { show, deck, card: Steps::new(player, SECOND), feed, now: SECOND };
        test.feed.tell(Told::News(News::Songs(Arc::new(Catalogue::new(vec![song("One"), song("Two")], vec![])))));
        test.feed.source(ready("A"));
        test
    }

    fn wait(&mut self, ms: u64) {
        let end = self.now + ms * MS;
        while self.now < end {
            self.now += SECOND / 60;
            self.card.until(self.now);
            self.deck.tick(self.now);
            self.show.picture(self.now);
        }
    }

    fn button(&mut self, button: Button, down: bool) {
        if button.is_sound() {
            self.deck.act(if down { Act::Down(button) } else { Act::Up(button) }, self.now);
        } else {
            self.show.hand(Hand::Input(Input::Button(button, down)), self.now);
        }
    }

    fn tap(&mut self, button: Button) {
        self.button(button, true);
        self.wait(60);
        self.button(button, false);
    }

    /// Chooses the song that the list is on, as a hand would, and gives back its ticket.
    fn choose(&mut self) -> Ticket {
        let before = self.feed.asked();
        self.tap(Button::Browse);
        self.wait(400);
        self.button(Button::Knob, true);
        self.wait(if self.state() == State::Playing { 400 } else { 60 });
        self.button(Button::Knob, false);
        self.wait(20);
        if self.show.seen().question.is_some() {
            self.wait(400);
            self.tap(Button::Knob);
        }
        assert_eq!(self.feed.asked(), before + 1, "the push of the knob loads a song");
        self.feed.asked()
    }

    fn state(&self) -> State {
        self.deck.deck(self.now).0.state
    }

    /// The title of the track that is heard, its load, and the place in seconds.
    fn heard(&self) -> Option<(String, u64, f64)> {
        let (deck, _) = self.deck.deck(self.now);
        let on = deck.on?;
        Some((on.song.title.clone(), on.load, deck.place / f64::from(on.rate)))
    }

    fn coming(&self) -> Option<String> {
        self.show.loading().0.map(|song| song.title.clone())
    }

    fn says(&self, words: &str) -> bool {
        self.show.paint().said().iter().any(|said| said.text.contains(words))
    }
}

fn whole(seconds: usize) -> Arc<Track> {
    Track::from_frames(RATE, &vec![[0.1, 0.1]; seconds * RATE as usize])
}

fn beats(seconds: usize) -> Arc<Beats> {
    Arc::new(Beats::new((0..seconds * RATE as usize / BEAT).map(|n| (n * BEAT) as f64)))
}

fn open(title: &str, track: Arc<Track>, beats: Option<Arc<Beats>>) -> Step {
    let first = beats.is_some().then_some(0);
    Step::Open(Opened { track, song: song(title), cover: None, beats, first, wave: None })
}

/// A track that is on the deck and plays.
fn playing() -> Test {
    let mut test = Test::new();
    test.wait(100);
    let ticket = test.choose();
    test.feed.step(ticket, open("Old", whole(60), Some(beats(60))));
    test.feed.step(ticket, Step::End { whole: true });
    test.wait(100);
    test.tap(Button::Play);
    test.wait(1000);
    assert_eq!(test.state(), State::Playing);
    test
}

#[test]
fn an_empty_deck_says_what_to_do_and_a_track_lands_paused() {
    let mut test = Test::new();
    test.wait(100);
    assert_eq!((test.heard(), test.state()), (None, State::Empty));
    let ticket = test.choose();
    // D1.
    assert_eq!(test.show.seen().screen, Screen::Wave);
    assert_eq!(test.coming().as_deref(), Some("One"));
    test.feed.step(ticket, open("One", whole(60), None));
    test.wait(500);
    assert_eq!(test.heard(), Some(("One".into(), 1, 0.0)));
    assert_eq!((test.state(), test.coming()), (State::Paused, None));
}

#[test]
fn the_old_track_plays_on_until_the_new_one_can_sound_and_that_one_lands_paused() {
    let mut test = playing();
    let ticket = test.choose();
    let (title, load, place) = test.heard().unwrap();
    assert_eq!((title.as_str(), load), ("Old", 1));
    test.wait(2000);
    let (title, _, later) = test.heard().unwrap();
    // D2.
    assert_eq!((title.as_str(), test.state()), ("Old", State::Playing));
    assert!((later - place - 2.0).abs() < 0.05, "it went from {place} to {later}");
    assert_eq!(test.coming().as_deref(), Some("One"));
    test.feed.step(ticket, open("New", whole(60), None));
    test.wait(1000);
    // D4.
    assert_eq!(test.heard(), Some(("New".into(), 2, 0.0)));
    assert_eq!((test.state(), test.coming()), (State::Paused, None));
}

#[test]
fn a_press_while_the_new_track_comes_goes_to_the_old_one_only() {
    let mut test = playing();
    let ticket = test.choose();
    test.wait(100);
    test.tap(Button::Play);
    test.wait(100);
    assert_eq!(test.state(), State::Paused);
    test.tap(Button::Play);
    test.feed.step(ticket, open("New", whole(60), None));
    test.wait(500);
    assert_eq!((test.heard(), test.state()), (Some(("New".into(), 2, 0.0)), State::Paused));
    test.tap(Button::Play);
    test.wait(1000);
    assert_eq!(test.state(), State::Playing);
}

#[test]
fn a_file_that_cant_be_opened_leaves_the_old_track_and_says_so_for_four_seconds() {
    let mut test = playing();
    let ticket = test.choose();
    test.feed.step(ticket, Step::Refused { why: "it is empty".into() });
    test.wait(100);
    assert_eq!((test.heard().unwrap().0.as_str(), test.state()), ("Old", State::Playing));
    assert!(test.show.loading().1.is_some() && test.coming().is_none());
    assert!(test.says("This file can’t be played"));
    test.wait(3700);
    assert!(test.show.loading().1.is_some());
    test.wait(300);
    assert!(test.show.loading().1.is_none() && !test.says("This file can’t be played"));
}

#[test]
fn only_the_newest_choice_counts() {
    let mut test = Test::new();
    test.wait(100);
    let first = test.choose();
    let second = test.choose();
    test.feed.step(first, open("First", whole(5), None));
    test.wait(200);
    assert_eq!(test.heard(), None);
    test.feed.step(second, open("Second", whole(5), None));
    test.feed.step(first, Step::Refused { why: "it is too late".into() });
    test.wait(200);
    assert_eq!(test.heard().unwrap().0, "Second");
    assert!(test.show.loading().1.is_none());
    // What still comes for the first one changes nothing.
    test.feed.step(first, Step::Beats { bpm: 99.0, beats: beats(5), first: None });
    test.wait(200);
    assert!(test.deck.deck(test.now).0.on.unwrap().bars.is_none());
}

#[test]
fn beats_that_come_later_change_nothing_that_is_heard() {
    let mut test = Test::new();
    test.wait(100);
    let ticket = test.choose();
    test.feed.step(ticket, open("One", whole(60), None));
    test.wait(100);
    test.tap(Button::Play);
    test.wait(1000);
    let before = test.heard().unwrap().2;
    test.feed.step(ticket, Step::Beats { bpm: 120.0, beats: beats(60), first: None });
    test.wait(1000);
    let after = test.heard().unwrap().2;
    assert!((after - before - 1.0).abs() < 0.03, "{before} {after}");
    let (deck, _) = test.deck.deck(test.now);
    let on = deck.on.unwrap();
    assert_eq!((on.song.bpm, on.bars.as_ref().map(|bars| bars.first)), (Some(120.0), Some(None)));
    // And now a loop can be made.
    test.tap(Button::Four);
    test.wait(200);
    assert_eq!(test.deck.deck(test.now).0.status.loop_beats, Some(4.0));
}

/// A track of 60 seconds, of which so many were read.
fn partly(seconds: usize) -> (TrackWriter, Arc<Track>) {
    let (mut writer, track) = Track::new(RATE, Some(60 * u64::from(RATE)));
    writer.push(&vec![[0.1, 0.1]; seconds * RATE as usize]).unwrap();
    (writer, track)
}

impl Test {
    /// Plays a track of which 10 seconds were read, and pulls the stick out.
    fn pulled(beats: Option<Arc<Beats>>) -> (Test, TrackWriter) {
        let mut test = Test::new();
        test.wait(100);
        let ticket = test.choose();
        let (writer, track) = partly(10);
        test.feed.step(ticket, open("One", track, beats));
        test.wait(100);
        test.tap(Button::Play);
        test.wait(1000);
        test.feed.step(ticket, Step::End { whole: false });
        test.feed.source(gone("A"));
        (test, writer)
    }
}

#[test]
fn without_the_stick_a_loop_keeps_the_music_going() {
    let (mut test, _writer) = Test::pulled(Some(beats(60)));
    test.wait(4000);
    // 5 seconds in: 10 beats are left, so nothing happens yet (D10).
    assert_eq!(test.deck.deck(test.now).0.status.looping, None);
    test.wait(15_000);
    let status = test.deck.deck(test.now).0.status;
    assert_eq!((test.state(), status.loop_beats, status.missing), (State::Playing, Some(4.0), 0));
    let looping = status.looping.unwrap();
    assert!(looping.end() <= 10.0 * f64::from(RATE), "{looping:?}");
    // It keeps its full width.
    assert_eq!(test.deck.deck(test.now).0.on.unwrap().frames, 60 * u64::from(RATE));
    // The DJ can leave it.
    test.tap(Button::LoopOut);
    test.wait(300);
    assert_eq!(test.deck.deck(test.now).0.status.looping, None);
}

#[test]
fn without_the_stick_and_without_beats_it_plays_what_it_has() {
    // The loading ended, or the stick hangs and it never does.
    for hangs in [false, true] {
        let (mut test, writer) = Test::pulled(None);
        let _hangs = hangs.then_some(writer);
        test.wait(7000);
        assert_eq!(test.state(), State::Playing);
        test.wait(5000);
        let status = test.deck.deck(test.now).0.status;
        assert_eq!((test.state(), status.looping), (State::Paused, None));
        assert!((status.position / f64::from(RATE) - 10.0).abs() < 0.1, "{hangs} {}", status.position);
    }
}

#[test]
fn a_track_that_was_read_to_its_end_needs_no_stick() {
    let mut test = playing();
    test.feed.source(gone("A"));
    test.wait(30_000);
    assert_eq!((test.state(), test.deck.deck(test.now).0.status.looping), (State::Playing, None));
}

#[test]
fn the_same_stick_that_comes_back_knows_its_songs_and_another_one_doesnt() {
    let mut test = playing();
    let id = |test: &Test| test.deck.deck(test.now).0.on.unwrap().id;
    assert!(id(&test).is_some());
    test.feed.source(gone("A"));
    test.wait(100);
    test.feed.source(ready("A"));
    test.wait(100);
    assert!(id(&test).is_some());
    test.feed.source(ready("B"));
    test.wait(100);
    assert_eq!(id(&test), None);
    assert_eq!(test.heard().unwrap().0, "Old");
}
