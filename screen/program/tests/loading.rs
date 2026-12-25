//! What happens to the deck when a song is loaded, and when the stick goes (rules D1 to D11 and N4 of `../SPEC.md`). The
//! test plays the part of the shelf: it says each step by hand.
use board_message::{Button as Key, Fault};
use deck_catalogue::{Catalogue, News, Song, SongId, Source, SourceKind};
use deck_controls::{Act, Button};
use deck_core::{Beats, CHUNK, Engine, State, Track, TrackWriter};
use deck_face::{Input, OnDeck, Screen};
use deck_live::Player;
use deck_screen::{
    board::Said,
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
fn while_the_new_track_comes_a_playing_deck_listens_and_play_on_a_paused_one_is_for_the_new_track() {
    // D4: how often Play is pressed after the old track was paused, and what the new one does.
    for (presses, does) in [(0, State::Paused), (1, State::Playing), (2, State::Paused), (3, State::Playing)] {
        let mut test = playing();
        let ticket = test.choose();
        test.wait(100);
        test.tap(Button::Play);
        test.wait(100);
        assert_eq!(test.state(), State::Paused);
        let stood = test.heard();
        for button in [Button::Play].repeat(presses).into_iter().chain([Button::Cue, Button::Four]) {
            test.tap(button);
            test.wait(100);
        }
        // Nothing of that is heard from the old one.
        assert_eq!((test.heard(), test.state()), (stood, State::Paused));
        test.feed.step(ticket, open("New", whole(60), Some(beats(60))));
        test.wait(500);
        let (title, load, place) = test.heard().unwrap();
        assert_eq!((title.as_str(), load, test.state()), ("New", 2, does));
        assert!(if does == State::Playing { (0.4..0.55).contains(&place) } else { place == 0.0 }, "{place}");
        assert_eq!(test.deck.deck(test.now).0.status.looping, None);
    }
}

#[test]
fn when_the_stick_hangs_the_old_track_can_be_played_again() {
    let mut test = playing();
    let ticket = test.choose();
    test.wait(1000);
    test.tap(Button::Play);
    test.wait(1200);
    assert_eq!(test.state(), State::Paused);
    test.tap(Button::Four);
    test.tap(Button::Play);
    test.wait(1000);
    assert_eq!(test.state(), State::Playing);
    assert_eq!((test.heard().unwrap().0.as_str(), test.deck.deck(test.now).0.status.loop_beats), ("Old", Some(4.0)));
    // And the music goes on when it answers.
    test.feed.step(ticket, open("New", whole(60), None));
    test.wait(500);
    assert_eq!((test.heard().unwrap().0.as_str(), test.state()), ("New", State::Playing));
}

#[test]
fn an_old_track_that_was_started_and_stopped_again_leaves_the_new_one_paused() {
    let mut test = playing();
    let ticket = test.choose();
    test.wait(100);
    test.tap(Button::Play);
    test.wait(2300);
    test.tap(Button::Play);
    test.wait(300);
    assert_eq!(test.state(), State::Playing);
    test.tap(Button::Cue);
    test.wait(300);
    assert_eq!(test.state(), State::Paused);
    test.feed.step(ticket, open("New", whole(60), None));
    test.wait(500);
    assert_eq!((test.heard().unwrap().0.as_str(), test.state()), ("New", State::Paused));
}

#[test]
fn play_right_after_the_choice_counts_for_the_new_track_also_when_the_deck_hears_it_first() {
    // The deck gets a press at once, and the choice only with the next picture.
    for (play, does) in [(5, State::Playing), (0, State::Paused)] {
        let mut test = playing();
        test.tap(Button::Play);
        test.wait(200);
        let chosen = test.now + 2 * MS;
        test.deck.act(Act::Down(Button::Play), test.now + play * MS);
        test.deck.coming(Some(chosen));
        test.wait(100);
        let on = OnDeck { song: song("New"), rate: RATE, ..OnDeck::default() };
        test.deck.load(whole(60), None, on, test.now);
        test.wait(500);
        assert_eq!((test.heard().unwrap().1, test.state()), (2, does));
    }
}

#[test]
fn a_new_sound_card_gets_the_track_and_still_starts_it() {
    let mut test = Test::new();
    test.wait(100);
    let on = OnDeck { song: song("One"), rate: RATE, ..OnDeck::default() };
    test.deck.coming(Some(test.now));
    test.deck.act(Act::Down(Button::Play), test.now);
    test.deck.load(whole(60), None, on, test.now);
    let player = test.deck.replace(RATE, test.now);
    test.card = Steps::new(player, test.now);
    test.wait(500);
    assert_eq!(test.state(), State::Playing);
}

#[test]
fn play_on_an_empty_deck_is_for_the_track_that_comes_and_a_refused_one_forgets_it() {
    let mut test = Test::new();
    test.wait(100);
    let ticket = test.choose();
    test.tap(Button::Play);
    test.feed.step(ticket, Step::Refused { why: "it is empty".into() });
    test.wait(100);
    let ticket = test.choose();
    test.feed.step(ticket, open("One", whole(60), None));
    test.wait(100);
    assert_eq!(test.state(), State::Paused);
    let ticket = test.choose();
    test.tap(Button::Play);
    test.feed.step(ticket, open("Two", whole(60), None));
    test.wait(100);
    assert_eq!((test.heard().unwrap().0.as_str(), test.state()), ("Two", State::Playing));
    // The next press is for what is on the deck.
    test.tap(Button::Play);
    test.wait(100);
    assert_eq!(test.state(), State::Paused);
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

const NO: &str = "This file can’t be played";
const AWAY: &str = "Not loaded: the stick was pulled out";

/// A song was chosen while another one plays, and can't be played.
fn refused() -> Test {
    let mut test = playing();
    let ticket = test.choose();
    test.feed.step(ticket, Step::Refused { why: "file contains no audio".into() });
    test.wait(50);
    test
}

impl Test {
    /// For how many tenths of a second these words can still be read.
    fn read(&mut self, words: &str) -> u64 {
        let begun = self.now;
        while self.says(words) && self.now < begun + 10 * SECOND {
            self.wait(10);
        }
        (self.now - begun + 50 * MS) / (100 * MS)
    }

    fn fault(&mut self, fault: Fault) {
        self.show.board(Said::Fault(fault));
    }
}

#[test]
fn a_fault_doesnt_hide_a_song_that_cant_be_played() {
    for first in [true, false] {
        let mut test = if first { refused() } else { playing() };
        test.fault(Fault::NoWheel);
        if !first {
            let ticket = test.choose();
            // It stands beside the word that the song is coming.
            assert!(test.says("Loading") && test.says("The wheel doesn’t answer"));
            test.feed.step(ticket, Step::Refused { why: "file contains no audio".into() });
            test.wait(50);
        }
        assert!(test.says(NO) && !test.says("The wheel"));
        assert!((39..=41).contains(&test.read(NO)));
        // Then the other one has its turn, with all the time that it didn't have yet.
        test.wait(50);
        let left = test.read("The wheel doesn’t answer");
        assert!(if first { (39..=41).contains(&left) } else { (25..=40).contains(&left) }, "{first}: {left}");
        assert!(test.says("01:00"), "the facts are there again");
    }
}

#[test]
fn two_faults_at_once_can_both_be_read() {
    let mut test = playing();
    test.fault(Fault::TooLate { button: Key::Play });
    test.fault(Fault::NoLights);
    test.fault(Fault::TooLate { button: Key::Play });
    test.wait(50);
    assert!((39..=41).contains(&test.read("Too late: play")));
    assert!((39..=41).contains(&test.read("The lights of the buttons don’t follow")));
    assert!(!test.says("Too late"));
}

#[test]
fn buttons_that_are_gone_for_a_moment_are_said_long_enough_to_read() {
    let mut test = playing();
    test.show.board(Said::Gone);
    test.wait(100);
    assert!(test.says("The buttons don’t answer"));
    test.show.board(Said::Here);
    assert!((17..=20).contains(&test.read("The buttons don’t answer")));
    // When they are gone for longer, the words go with it.
    test.show.board(Said::Gone);
    test.wait(9000);
    assert!(test.says("The buttons don’t answer"));
    test.fault(Fault::NoLights);
    test.wait(50);
    assert!(!test.says("The buttons don’t answer") && test.read("The lights of the buttons don’t follow") >= 39);
    assert!(test.says("The buttons don’t answer"), "it is still true");
    test.show.board(Said::Here);
    test.wait(50);
    assert!(!test.says("The buttons don’t answer"));
}

#[test]
fn a_song_that_cant_be_played_is_said_in_the_lists_too_and_waits_for_a_question() {
    let mut test = refused();
    test.tap(Button::Browse);
    test.wait(400);
    assert!(test.says(NO));
    // The question stands in front of it.
    test.button(Button::Knob, true);
    test.wait(100);
    test.button(Button::Knob, false);
    test.wait(100);
    if test.show.seen().question.is_some() {
        test.wait(9000);
        test.tap(Button::Back);
        test.wait(50);
        assert!(test.says(NO));
    }
    assert!((25..=39).contains(&test.read(NO)));
}

#[test]
fn a_stick_that_goes_while_a_song_is_loaded_is_the_reason_and_not_the_file() {
    // The two news come in any order, and the stick can be back already.
    for (order, back) in [(0, false), (1, false), (1, true)] {
        let mut test = playing();
        let ticket = test.choose();
        let refuse = Step::Refused { why: "not a supported audio file".into() };
        if order == 0 {
            test.feed.step(ticket, refuse);
            test.wait(300);
            test.feed.source(gone("A"));
        } else {
            test.feed.source(gone("A"));
            test.wait(300);
            if back {
                test.feed.source(ready("A"));
                test.wait(100);
            }
            test.feed.step(ticket, refuse);
        }
        test.wait(50);
        assert!(test.says(AWAY) && !test.says(NO), "{order} {back}");
        assert!((39..=41).contains(&test.read(AWAY)));
        assert_eq!(test.heard().unwrap().0, "Old");
    }
    // Long after that, the file is to blame again.
    let mut test = playing();
    test.feed.source(gone("A"));
    test.wait(100);
    test.feed.tell(Told::News(News::Songs(Arc::new(Catalogue::new(vec![song("One")], vec![])))));
    test.feed.source(ready("A"));
    test.wait(3000);
    let ticket = test.choose();
    test.feed.step(ticket, Step::Refused { why: "not a supported audio file".into() });
    test.wait(50);
    assert!(test.says(NO));
}

#[test]
fn a_file_that_ends_too_early_is_said_once_and_never_when_the_stick_was_pulled_out() {
    let words = "Only a part of this file can be read";
    // 40 seconds of the 60 that it says it has.
    let part = |pull: bool| {
        let mut test = Test::new();
        test.wait(100);
        let ticket = test.choose();
        let (writer, track) = partly(40);
        test.feed.step(ticket, open("Cut", track, Some(beats(40))));
        test.wait(100);
        drop(writer);
        test.feed.step(ticket, Step::End { whole: false });
        test.wait(2500);
        assert!(!test.says(words), "nobody knows yet whether the stick is gone");
        if pull {
            test.feed.source(gone("A"));
        }
        test.wait(700);
        test
    };
    let mut test = part(false);
    assert!((38..=40).contains(&test.read(words)));
    test.wait(9000);
    assert!(!test.says(words));
    let mut test = part(true);
    assert!(!test.says(words) && test.says("The stick was pulled out"));
    test.wait(9000);
    assert!(!test.says(words));
}

#[test]
fn a_stick_that_gives_nothing_is_said_beside_the_word_that_a_song_is_coming_and_over_a_track() {
    let words = "Nothing comes from the stick";
    let mut test = playing();
    let ticket = test.choose();
    test.wait(1800);
    assert!(test.says("Loading") && !test.says(words));
    test.wait(300);
    assert!(test.says("Loading") && test.says(words));
    test.wait(9000);
    assert!(test.says(words), "it is still true");
    // The first second came, and then nothing for a second.
    let (mut writer, track) = partly(2);
    test.feed.step(ticket, open("New", track, None));
    test.wait(100);
    assert!(!test.says(words));
    test.wait(800);
    assert!(!test.says(words));
    test.wait(300);
    assert!(test.says(words));
    writer.push(&vec![[0.1, 0.1]; RATE as usize]).unwrap();
    writer.finish();
    test.feed.step(ticket, Step::End { whole: true });
    test.wait(50);
    assert!((17..=20).contains(&test.read(words)), "it goes on, and the words could be read");
    // A stick that was pulled out says that, and not this.
    test.feed.source(gone("A"));
    test.wait(50);
    assert!(test.says("The stick was pulled out"));
    test.wait(9000);
    assert!(!test.says(words));
}

/// D12: the songs before it still fill the memory. The stick isn't to blame.
#[test]
fn a_song_that_waits_for_memory_says_so_and_blames_nobody() {
    let (words, stick) = ("Waits for room in the memory", "Nothing comes from");
    let mut test = playing();
    let ticket = test.choose();
    test.wait(100);
    test.feed.step(ticket, Step::NoRoom(true));
    test.wait(1600);
    // Most of the time it's over by now.
    assert!(test.says("Loading") && !test.says(words));
    test.wait(400);
    assert!(test.says("Loading") && test.says(words));
    test.wait(50_000);
    assert!(test.says(words) && !test.says(stick) && test.state() == State::Playing);
    // From here on it is the stick again, and it has its time.
    test.feed.step(ticket, Step::NoRoom(false));
    test.wait(1900);
    assert!(!test.says(stick));
    test.wait(600);
    assert!(!test.says(words) && test.says(stick));
    test.feed.step(ticket, Step::NoRoom(true));
    test.wait(2500);
    assert!(test.says(words) && !test.says(stick));
    let why = "the songs before it still fill the memory of this computer";
    test.feed.step(ticket, Step::Refused { why: why.into() });
    test.wait(50);
    assert!(test.says("Not loaded: the memory is still full") && !test.says(NO));
    test.wait(9000);
    assert!(!test.says(words) && !test.says(stick));
}

/// D14: names that come late take the place of the file's own, and what is known better stays.
#[test]
fn names_that_come_late_take_the_place_of_the_name_of_the_file() {
    let mut test = Test::new();
    test.wait(100);
    let ticket = test.choose();
    let file = Song { title: "file 01".into(), seconds: 60.0, ..Song::default() };
    let opened = Opened { track: whole(60), song: file, cover: None, beats: None, first: None, wave: None };
    test.feed.step(ticket, Step::Open(opened));
    test.wait(200);
    assert!(test.says("file 01"));
    test.feed.step(ticket, Step::Beats { bpm: 120.0, beats: beats(60), first: None });
    test.feed.step(ticket, Step::Names(Song { title: "Late".into(), bpm: Some(99.0), ..Song::default() }));
    test.wait(100);
    let on = test.deck.deck(test.now).0.on.unwrap();
    assert_eq!((on.song.title.as_str(), on.song.bpm, on.song.seconds), ("Late", Some(120.0), 60.0));
    assert!(test.says("Late") && !test.says("file 01"));
}

/// D12: an MP3 can look much longer than it is, until all of it was read.
#[test]
fn a_length_that_was_a_guess_becomes_the_real_one() {
    let mut test = Test::new();
    test.wait(100);
    let ticket = test.choose();
    let (mut writer, track) = Track::new(RATE, Some(6000 * u64::from(RATE)));
    writer.push(&vec![[0.1, 0.1]; RATE as usize]).unwrap();
    let song = Song { seconds: 6000.0, ..song("New") };
    test.feed.step(ticket, Step::Open(Opened { track, song, cover: None, beats: None, first: None, wave: None }));
    test.wait(500);
    let length = |test: &Test| {
        let on = test.deck.deck(test.now).0.on.unwrap();
        (on.frames / u64::from(on.rate), on.song.seconds)
    };
    assert_eq!(length(&test), (6000, 6000.0));
    writer.push(&vec![[0.1, 0.1]; 19 * RATE as usize]).unwrap();
    writer.finish();
    test.feed.step(ticket, Step::End { whole: true });
    test.wait(500);
    assert_eq!(length(&test), (20, 20.0));
}

#[test]
fn a_source_that_goes_is_said_over_a_track_too() {
    let mut test = playing();
    test.feed.source(gone("A"));
    test.wait(50);
    assert!((39..=41).contains(&test.read("The stick was pulled out")));
    assert!(test.says("01:00"), "the facts are there again");
    let (name, kind) = name("B");
    test.feed.source(Source::Unreadable { name, kind, why: "Because".into() });
    test.wait(50);
    assert!((39..=41).contains(&test.read("This stick can’t be read")));
    // The list says it for as long as it is true, so that counts as read.
    test.feed.source(gone("A"));
    test.tap(Button::Browse);
    test.wait(5000);
    assert!(test.says("The stick was pulled out"));
    test.tap(Button::Browse);
    test.wait(50);
    assert!(!test.says("The stick was pulled out"));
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

/// So many chunks of sound. A deck sees what is read in steps of one chunk, a third of a second.
fn chunks(count: usize) -> Vec<[f32; 2]> {
    vec![[0.1, 0.1]; count * CHUNK]
}

#[test]
fn a_loop_also_fits_when_the_stick_goes_with_little_music_left() {
    const READ: usize = 29;
    let end = (READ * CHUNK) as f64;
    // So many beats are left when it goes.
    for left in [4.7, 4.2, 2.5, 1.0, 0.4] {
        let mut test = Test::new();
        test.wait(100);
        let ticket = test.choose();
        let (mut writer, track) = Track::new(RATE, Some(60 * u64::from(RATE)));
        let mut read = 19;
        writer.push(&chunks(read)).unwrap();
        test.feed.step(ticket, open("One", track, Some(beats(60))));
        test.wait(100);
        test.tap(Button::Play);
        // Until then the stick is only slow: a chunk comes now and then, but it never says nothing for a second.
        let mut next = test.now + 800 * MS;
        while test.deck.deck(test.now).0.place < end - left * BEAT as f64 {
            test.wait(10);
            assert_eq!(test.state(), State::Playing, "{left}");
            if read < READ && test.now >= next {
                writer.push(&chunks(1)).unwrap();
                read += 1;
                next += 900 * MS;
            }
        }
        writer.push(&chunks(READ - read)).unwrap();
        assert_eq!(test.deck.deck(test.now).0.status.looping, None, "{left}");
        test.feed.step(ticket, Step::End { whole: false });
        test.feed.source(gone("A"));
        test.wait(10_000);
        let status = test.deck.deck(test.now).0.status;
        assert_eq!((test.state(), status.loop_beats, status.missing), (State::Playing, Some(4.0), 0), "{left}");
        let looping = status.looping.unwrap();
        assert!(looping.end() <= end, "{left} {looping:?}");
        // It is on the beat, so the music goes on as if nothing had happened.
        let off = looping.start as f64 / BEAT as f64;
        assert!((off - off.round()).abs() < 0.001, "{left} {looping:?}");
    }
}

#[test]
fn a_short_loop_keeps_the_music_going_when_there_is_no_room_for_four_beats() {
    // So many chunks were read when the stick goes (6 are 4.1 beats, 5 are 3.4, 4 are 2.7 and 3 are 2), and the deck is at
    // this beat. In the last three it first has to go back, by two beats or by one.
    for (read, gone_at, size) in
        [(6, 0.5, 2.0), (4, 0.5, 1.0), (3, 0.5, 0.5), (5, 2.4, 2.0), (5, 3.0, 1.0), (4, 2.05, 0.5)]
    {
        let mut test = Test::new();
        test.wait(100);
        let ticket = test.choose();
        let (mut writer, track) = Track::new(RATE, Some(60 * u64::from(RATE)));
        writer.push(&chunks(read - 1)).unwrap();
        test.feed.step(ticket, open("One", track, Some(beats(60))));
        test.wait(100);
        test.tap(Button::Play);
        // The last chunk comes a little later, so that the stick doesn't count as one that hangs.
        let mut last = chunks(1);
        while test.deck.deck(test.now).0.place < gone_at * BEAT as f64 {
            test.wait(10);
            assert_eq!(test.state(), State::Playing, "{read} {gone_at}");
            if test.deck.deck(test.now).0.place > 1.2 * BEAT as f64 {
                writer.push(&last).unwrap();
                last.clear();
            }
        }
        writer.push(&last).unwrap();
        assert_eq!(test.deck.deck(test.now).0.status.looping, None, "{read} {gone_at}");
        test.feed.step(ticket, Step::End { whole: false });
        test.feed.source(gone("A"));
        test.wait(10_000);
        let status = test.deck.deck(test.now).0.status;
        assert_eq!(
            (test.state(), status.loop_beats, status.missing),
            (State::Playing, Some(size), 0),
            "{read} {gone_at}"
        );
        assert!(status.looping.unwrap().end() <= (read * CHUNK) as f64, "{read} {gone_at}");
    }
}

#[test]
fn a_stick_that_comes_back_or_another_one_doesnt_bring_the_rest() {
    for back in [vec![ready("A")], vec![gone("A"), ready("A")], vec![ready("B")]] {
        let (mut test, _writer) = Test::pulled(Some(beats(60)));
        test.wait(100);
        for source in back {
            test.feed.source(source);
            test.wait(100);
        }
        test.wait(15_000);
        let status = test.deck.deck(test.now).0.status;
        assert_eq!((test.state(), status.loop_beats, status.missing), (State::Playing, Some(4.0), 0));
    }
    // Nobody said that it was pulled out, but another source is there now.
    let mut test = Test::new();
    test.wait(100);
    let ticket = test.choose();
    let (_writer, track) = partly(10);
    test.feed.step(ticket, open("One", track, Some(beats(60))));
    test.wait(100);
    test.tap(Button::Play);
    test.wait(100);
    test.feed.step(ticket, Step::End { whole: false });
    test.feed.source(ready("B"));
    test.wait(15_000);
    assert_eq!(test.deck.deck(test.now).0.status.loop_beats, Some(4.0));
}

#[test]
fn a_stick_that_hangs_gives_a_loop_too_and_a_damaged_file_plays_to_its_end() {
    // Nobody says that anything is wrong, or another source was put in.
    for other in [false, true] {
        let mut test = Test::new();
        test.wait(100);
        let ticket = test.choose();
        let (_writer, track) = partly(10);
        test.feed.step(ticket, open("One", track, Some(beats(60))));
        test.wait(100);
        test.tap(Button::Play);
        if other {
            test.feed.source(ready("B"));
        }
        test.wait(15_000);
        let status = test.deck.deck(test.now).0.status;
        assert_eq!((test.state(), status.loop_beats, status.missing), (State::Playing, Some(4.0), 0), "{other}");
    }
    // All of it was read long ago, and something in it is broken. Then its stick goes.
    for then in [gone("A"), ready("B")] {
        let mut test = Test::new();
        test.wait(100);
        let ticket = test.choose();
        let (writer, track) = partly(10);
        writer.finish();
        test.feed.step(ticket, open("One", track, Some(beats(60))));
        test.feed.step(ticket, Step::End { whole: false });
        test.wait(4000);
        test.tap(Button::Play);
        test.feed.source(then);
        test.wait(12_000);
        let (deck, _) = test.deck.deck(test.now);
        assert_eq!((deck.state, deck.status.looping, deck.place), (State::Paused, None, 10.0 * f64::from(RATE)));
    }
}

#[test]
fn a_stick_that_goes_and_comes_back_between_two_pictures_is_noticed() {
    let mut test = Test::new();
    test.wait(100);
    let ticket = test.choose();
    let (_writer, track) = partly(10);
    test.feed.step(ticket, open("One", track, Some(beats(60))));
    test.wait(100);
    test.tap(Button::Play);
    test.feed.step(ticket, Step::End { whole: false });
    test.feed.source(gone("A"));
    test.feed.source(ready("A"));
    test.wait(15_000);
    assert_eq!(test.deck.deck(test.now).0.status.loop_beats, Some(4.0));
}

#[test]
fn without_the_rest_a_finger_leaves_room_for_the_loop() {
    let (mut test, _writer) = Test::pulled(Some(beats(60)));
    test.tap(Button::Play);
    test.wait(100);
    test.deck.act(Act::Place(0.9), test.now);
    test.wait(100);
    // Nearly 20 beats were read, and 5 of them are left.
    assert!((14.7..=15.0).contains(&(test.heard().unwrap().2 * 2.0)), "{:?}", test.heard());
    test.tap(Button::Play);
    test.wait(5000);
    let status = test.deck.deck(test.now).0.status;
    assert_eq!((test.state(), status.loop_beats, status.missing), (State::Playing, Some(4.0), 0));
    let long = status.looping.unwrap().length / BEAT as f64;
    assert!((long - 4.0).abs() < 0.01, "{long}");
}

#[test]
fn a_finger_works_on_a_file_of_which_only_a_small_part_is_there() {
    let mut test = Test::new();
    test.wait(100);
    let ticket = test.choose();
    let (mut writer, track) = Track::new(RATE, Some(600 * u64::from(RATE)));
    writer.push(&vec![[0.1, 0.1]; 4 * RATE as usize]).unwrap();
    test.feed.step(ticket, open("One", track, None));
    test.wait(100);
    writer.finish();
    test.feed.step(ticket, Step::End { whole: false });
    test.wait(100);
    for (part, seconds) in [(0.005, 3.0), (0.5, 3.8), (0.0025, 1.5)] {
        test.deck.act(Act::Place(part), test.now);
        test.wait(100);
        assert!((test.heard().unwrap().2 - seconds).abs() < 0.001, "{part}: {:?}", test.heard());
    }
}

#[test]
fn a_jump_to_what_was_not_read_does_nothing() {
    // C11. 10 seconds of 60 were read: 20 beats.
    for (jumps, beat) in [(vec![64.0], 0.0), (vec![16.0], 16.0), (vec![16.0, 16.0], 16.0), (vec![8.0, 8.0, 8.0], 16.0)]
    {
        for apart in [0, 200] {
            let mut test = Test::new();
            test.wait(100);
            let ticket = test.choose();
            let (_writer, track) = partly(10);
            test.feed.step(ticket, open("One", track, Some(beats(60))));
            test.wait(100);
            for by in &jumps {
                test.deck.act(Act::Jump(*by), test.now);
                test.wait(apart);
            }
            test.wait(200);
            assert_eq!(test.heard().unwrap().2 * 2.0, beat, "{jumps:?} {apart}");
        }
    }
}

#[test]
fn a_finger_on_the_whole_track_puts_a_deck_that_stands_still_there() {
    for grid in [None, Some(beats(60))] {
        let mut test = Test::new();
        test.wait(100);
        let ticket = test.choose();
        test.feed.step(ticket, open("One", whole(60), grid.clone()));
        test.wait(100);
        let mut there = 0.0;
        // Also several times before the deck has told where it is, as a finger that slides.
        for (part, then) in [(0.5, 200), (0.25, 0), (0.26, 0), (0.9, 0), (0.3, 200), (0.0, 200), (0.7, 200)] {
            test.deck.act(Act::Place(part), test.now);
            test.wait(then);
            there = part * 60.0;
            if then > 0 {
                let place = test.heard().unwrap().2;
                assert!((place - there).abs() < 0.001, "{part}: {place}");
                assert_eq!(test.state(), State::Paused);
            }
        }
        // The very end is no place to stand on.
        test.deck.act(Act::Place(1.0), test.now);
        test.wait(200);
        assert!((test.heard().unwrap().2 - 59.8).abs() < 0.001);
        test.deck.act(Act::Place(0.7), test.now);
        test.wait(200);
        // Its own beats are there again: a loop has its length, and a jump too.
        test.tap(Button::Four);
        test.wait(100);
        let looping = test.deck.deck(test.now).0.status.looping;
        assert_eq!(looping.map(|on| on.length), grid.is_some().then_some(4.0 * BEAT as f64));
        // A loop is left, and doesn't come along.
        test.deck.act(Act::Place(0.1), test.now);
        test.wait(200);
        assert_eq!(test.deck.deck(test.now).0.status.looping, None);
        assert!((test.heard().unwrap().2 - 6.0).abs() < 0.001, "{:?}", test.heard());
        // While it plays, a finger changes nothing.
        test.tap(Button::Play);
        test.wait(500);
        test.deck.act(Act::Place(0.9), test.now);
        test.wait(200);
        assert!((6.6..6.9).contains(&test.heard().unwrap().2), "{:?} {there}", test.heard());
    }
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
