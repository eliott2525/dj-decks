//! The AI model is a fake here: it needs no file, and a test decides when it is ready with a song. The first pass is the
//! real one.
use super::*;
use crate::library::fixture::{Fixture, silence};
use deck_core::Track;
use decks_analyse::{Answer, beats_version};
use decks_home::Home;
use decks_types::{Grid, What};
use std::fs;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

/// Longer than anything here needs, also on a busy machine.
const LONG: Duration = Duration::from_secs(60);
const FROM_THE_MODEL: Grid = Grid { first: 0.05, bpm: 121.0, bar: true };

/// What the test and the model know of each other. Each song has another length, and that is its number.
#[derive(Default)]
struct Ear {
    begun: Mutex<Vec<usize>>,
    finished: Mutex<Vec<usize>>,
    /// So many songs it may finish.
    may: Mutex<usize>,
    opened: Mutex<usize>,
}

struct Fake(Arc<Ear>);

fn frames(number: usize) -> u32 {
    4410 + 441 * number as u32
}

impl Analyser for Fake {
    fn name(&self) -> &str {
        "beats"
    }

    fn version(&self) -> u32 {
        beats_version(true)
    }

    fn run(&self, track: &Track, stop: &AtomicBool) -> Result<Option<Answer>, String> {
        let number = (track.len().unwrap() as usize - 4410) / 441;
        self.0.begun.lock().unwrap().push(number);
        loop {
            if stop.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let mut may = self.0.may.lock().unwrap();
            if *may > 0 {
                *may -= 1;
                self.0.finished.lock().unwrap().push(number);
                return Ok(Some(Answer::Grid { grid: Some(FROM_THE_MODEL), beats_doubt: false, bar_doubt: false }));
            }
            drop(may);
            thread::sleep(Duration::from_millis(1));
        }
    }
}

#[derive(Debug, PartialEq)]
enum Told {
    Event(Event),
    /// The answer to the question with this name.
    Reply(&'static str, Result<Value, String>),
}

struct Room {
    f: Fixture,
    ear: Arc<Ear>,
    wanted: Arc<Mutex<Vec<AudioId>>>,
    passes: Passes,
    told: Receiver<Told>,
    send: std::sync::mpsc::Sender<Told>,
    looks: Arc<Mutex<Vec<(&'static str, Value)>>>,
}

enum Ears {
    Good,
    Missing,
    Broken,
}

impl Room {
    /// A folder with so many songs, and nothing else yet.
    fn new(songs: usize, ears: Ears) -> Self {
        let f = Fixture::new();
        fs::remove_file(&f.file).unwrap();
        for number in 0..songs {
            put(&f.music, number);
        }
        let (send, told) = channel();
        let (ear, wanted) = (Arc::new(Ear::default()), Arc::new(Mutex::new(Vec::new())));
        let (mine, want, events) = (ear.clone(), wanted.clone(), send.clone());
        let open: super::Ears = match ears {
            Ears::Broken => Box::new(|| Err("The model is damaged.".into())),
            _ => Box::new(move || {
                *mine.opened.lock().unwrap() += 1;
                Ok(Box::new(Fake(mine.clone())))
            }),
        };
        let passes = Passes::start(Around {
            dir: f.dir.clone(),
            ears: (!matches!(ears, Ears::Missing)).then_some(open),
            threads: 3,
            sounding: Box::new(|| false),
            wanted: Box::new(move || want.lock().unwrap().clone()),
            tell: Box::new(move |event| drop(events.send(Told::Event(event)))),
        });
        Self { f, ear, wanted, passes, told, send, looks: Arc::default() }
    }

    /// The answer comes without what the look found, which has tests of its own.
    fn begin(&self, name: &'static str, look: Look) {
        self.passes.begin(look, self.reply(name));
    }

    fn reply(&self, name: &'static str) -> Reply {
        let (send, looks) = (self.send.clone(), self.looks.clone());
        Box::new(move |mut answer| {
            if let Some(look) = answer.as_mut().ok().and_then(|answer| answer.as_object_mut()?.remove("look")) {
                looks.lock().unwrap().push((name, look));
            }
            drop(send.send(Told::Reply(name, answer)));
        })
    }

    /// What the look of this answer found.
    fn look(&self, name: &str) -> Value {
        let mut looks = self.looks.lock().unwrap();
        let place = looks.iter().position(|(whose, _)| *whose == name).expect("it looked for nothing");
        looks.remove(place).1
    }

    fn choose(&self, name: &'static str) {
        self.begin(name, Look::Folder(self.f.music.clone()));
    }

    fn next(&self) -> Told {
        self.told.recv_timeout(LONG).expect("the passes said nothing for a minute")
    }

    /// Everything that is told until this comes, and it.
    fn until(&self, end: impl Fn(&Told) -> bool) -> Vec<Told> {
        let mut all = Vec::new();
        while !all.last().is_some_and(&end) {
            all.push(self.next());
        }
        all
    }

    fn until_reply(&self, name: &str) -> (Vec<Told>, Value) {
        let mut all = self.until(|told| matches!(told, Told::Reply(whose, _) if *whose == name));
        let Some(Told::Reply(_, Ok(value))) = all.pop() else { panic!("{all:?}") };
        (all, value)
    }

    fn until_quiet(&self) -> Vec<Told> {
        self.until(|told| matches!(told, Told::Event(Event::Listening { on: false, .. })))
    }

    fn until_begun(&self, songs: usize) {
        let start = std::time::Instant::now();
        while self.ear.begun.lock().unwrap().len() < songs {
            assert!(start.elapsed() < LONG, "the model never got to song {songs}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn nothing_more(&self) {
        assert_eq!(self.told.recv_timeout(Duration::from_millis(200)), Err(RecvTimeoutError::Timeout));
    }

    fn nothing_more_but_quiet(&self) {
        while let Ok(told) = self.told.recv_timeout(Duration::from_millis(200)) {
            assert_eq!(told, listening(false));
        }
    }

    fn next_reply(&self) -> Told {
        self.until(|told| matches!(told, Told::Reply(..))).pop().unwrap()
    }

    fn may(&self, songs: usize) {
        *self.ear.may.lock().unwrap() = songs;
    }

    fn home(&self) -> Home {
        Home::open(&self.f.dir).unwrap()
    }

    /// The song with this number.
    fn id(&self, number: usize) -> AudioId {
        let seconds = f64::from(frames(number)) / 44_100.0;
        let entries = self.home().entries().unwrap();
        entries.iter().find(|entry| (entry.song.seconds - seconds).abs() < 1e-6).unwrap().song.id
    }

    /// How many songs have everything from the first pass, and how many the model has heard.
    fn ready(&self) -> (usize, usize) {
        let entries = self.home().entries().unwrap();
        let quick = entries.iter().filter(|entry| entry.missing.is_empty()).count();
        (quick, entries.iter().filter(|entry| entry.beats_version == beats_version(true)).count())
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        // Before the folder goes away.
        self.passes.finish();
    }
}

fn put(folder: &Path, number: usize) {
    fs::create_dir_all(folder).unwrap();
    fs::write(folder.join(format!("{number:02}.wav")), silence(frames(number))).unwrap();
}

fn songs(told: &[Told]) -> Vec<AudioId> {
    let song = |told: &Told| if let Told::Event(Event::Song(id)) = told { Some(*id) } else { None };
    told.iter().filter_map(song).collect()
}

fn listening(on: bool) -> Told {
    Told::Event(Event::Listening { on, warnings: Vec::new(), error: None })
}

fn sorted(mut list: Vec<usize>) -> Vec<usize> {
    list.sort_unstable();
    list
}

/// Point one of the whole change: every song has its tempo, key and waveform before the model hears any of them.
#[test]
fn every_song_is_ready_before_the_model_hears_the_first() {
    let room = Room::new(8, Ears::Good);
    room.choose("choose");
    let (told, result) = room.until_reply("choose");
    assert_eq!(result, json!({"stopped": false, "warnings": []}));
    assert_eq!(songs(&told).len(), 8, "each song is told as soon as it is ready");
    assert!(!told.contains(&listening(true)));
    assert_eq!(room.next(), listening(true));
    room.until_begun(1);
    assert_eq!(room.ready(), (8, 0));
    room.may(8);
    let told = room.until_quiet();
    assert_eq!((songs(&told).len(), told.last()), (8, Some(&listening(false))));
    assert_eq!(*room.ear.finished.lock().unwrap(), (0..8).collect::<Vec<_>>(), "in the order of the list");
    assert_eq!(room.ready(), (8, 8));
    // Nothing is left, so nobody opens the model or tells anything.
    room.begin("again", Look::Nowhere);
    assert!(room.until_reply("again").0.is_empty());
    room.nothing_more();
    assert_eq!(*room.ear.opened.lock().unwrap(), 1);
}

/// A song on a deck or in the editor comes next, also when it gets there after the model has begun.
#[test]
fn the_song_on_a_deck_is_heard_next() {
    let room = Room::new(6, Ears::Good);
    room.choose("choose");
    room.until_begun(1);
    *room.wanted.lock().unwrap() = vec![room.id(4), room.id(2)];
    room.may(6);
    room.until_quiet();
    assert_eq!(*room.ear.finished.lock().unwrap(), [0, 4, 2, 1, 3, 5]);
}

/// A new folder never waits for the model. The model gives way, and then goes on with what is left.
#[test]
fn new_music_goes_before_the_model() {
    let room = Room::new(5, Ears::Good);
    room.choose("first");
    room.until_begun(1);
    room.may(2);
    room.until_begun(3);
    let more = room.f.root.join("more");
    for number in 20..23 {
        put(&more, number);
    }
    room.until(|told| *told == listening(true));
    room.begin("second", Look::Folder(more));
    let (told, result) = room.until_reply("second");
    assert_eq!(result["stopped"], false);
    let gave_way = told.iter().position(|told| *told == listening(false)).expect("the page hears that it paused");
    let new: Vec<_> = (20..23).map(|number| room.id(number)).collect();
    let ready = songs(&told[gave_way..]);
    assert!(ready.len() == 3 && new.iter().all(|id| ready.contains(id)), "only the new songs are made");
    assert_eq!(room.ready(), (8, 2));
    room.may(20);
    room.until_quiet();
    assert_eq!(sorted(room.ear.finished.lock().unwrap().clone()), [0, 1, 2, 3, 4, 20, 21, 22], "each of them once");
    assert_eq!(room.ready(), (8, 8));
}

/// Rule A6 in both passes, and on the way from one to the other.
#[test]
fn a_stop_ends_either_pass_and_the_next_one_goes_on() {
    let room = Room::new(12, Ears::Good);
    room.choose("choose");
    room.until(|told| matches!(told, Told::Event(Event::Song(_))));
    room.passes.cancel();
    let (_, result) = room.until_reply("choose");
    assert_eq!(result["stopped"], true);
    room.nothing_more();
    let (ready, heard) = room.ready();
    assert!((1..12).contains(&ready) && heard == 0, "{ready}");

    room.begin("rest", Look::Nowhere);
    let (told, _) = room.until_reply("rest");
    assert_eq!(songs(&told).len(), 12 - ready, "nothing twice");
    room.may(3);
    room.until_begun(4);
    room.passes.cancel();
    assert_eq!(songs(&room.until_quiet()).len(), 3);
    room.nothing_more();
    assert_eq!(room.ready(), (12, 3));

    // The model had given way when the owner stopped, so it doesn't come back by itself.
    room.begin("model", Look::Nowhere);
    room.until_begun(5);
    room.begin("rescan", Look::All);
    room.passes.cancel();
    assert_eq!(room.until_reply("rescan").1["stopped"], true);
    room.passes.finish();
    room.nothing_more_but_quiet();
    assert_eq!(room.ready(), (12, 3));

    room.may(20);
    room.begin("end", Look::Nowhere);
    room.until(|told| *told == listening(true));
    room.until_quiet();
    assert_eq!(sorted(room.ear.finished.lock().unwrap().clone()), (0..12).collect::<Vec<_>>());
}

/// A stop at the very moment when the first pass has ended and the model hasn't begun.
#[test]
fn a_stop_between_the_passes_isnt_lost() {
    let room = Room::new(3, Ears::Good);
    let (passes, send) = (room.passes.clone(), room.send.clone());
    let look = Look::Folder(room.f.music.clone());
    room.passes.begin(
        look,
        Box::new(move |answer| {
            passes.cancel();
            drop(send.send(Told::Reply("choose", answer)));
        }),
    );
    assert_eq!(room.until_reply("choose").1["stopped"], false);
    room.nothing_more();
    assert_eq!((room.ready(), *room.ear.opened.lock().unwrap()), ((3, 0), 0));
}

/// The program quits only when nothing is in progress. Otherwise the next start would count a death (rule A4).
#[test]
fn the_end_waits_until_nothing_is_in_progress() {
    for model in [false, true] {
        let room = Room::new(6, Ears::Good);
        room.choose("choose");
        if model {
            room.until_begun(1);
        } else {
            room.until(|told| matches!(told, Told::Event(Event::Song(_))));
        }
        room.passes.finish();
        assert!(room.home().busy().is_ok());
        let begun = room.ear.begun.lock().unwrap().len();
        thread::sleep(Duration::from_millis(50));
        assert_eq!(room.ear.begun.lock().unwrap().len(), begun);
    }
}

/// Rule C1: what the owner sets while a song waits for the model stays.
#[test]
fn a_correction_between_the_passes_stays() {
    let room = Room::new(3, Ears::Good);
    room.choose("choose");
    room.until_begun(1);
    let mine = Grid { first: 0.02, bpm: 99.0, bar: true };
    // The model is listening to the first one right now, and hasn't begun with the last one.
    let ids = [room.id(0), room.id(2)];
    for id in ids {
        room.home().correct(id, What::Grid(Some(mine))).unwrap();
    }
    room.may(3);
    room.until_quiet();
    let shown = |id| room.home().entry(id).unwrap().unwrap().shown;
    for id in ids {
        assert_eq!((shown(id).grid, shown(id).grid_by_owner), (Some(mine), true));
    }
    assert_eq!(shown(room.id(1)).grid, Some(FROM_THE_MODEL));
}

/// Without the file of the model, the first pass is all, with the warning that there always was.
#[test]
fn without_a_model_the_first_pass_runs_alone() {
    let room = Room::new(3, Ears::Missing);
    room.choose("choose");
    let (told, result) = room.until_reply("choose");
    assert_eq!((songs(&told).len(), room.ready()), (3, (3, 0)));
    assert!(result["warnings"][0].as_str().unwrap().contains("beat model is missing"), "{result}");
    room.nothing_more();
}

/// A damaged model costs only its own answers. The next folder still gets the first pass.
#[test]
fn a_model_that_cant_be_opened_says_so_once() {
    let room = Room::new(2, Ears::Broken);
    room.choose("choose");
    assert_eq!(room.until_reply("choose").1["warnings"], json!([]));
    let told = room.until_quiet();
    let error = Some("The model is damaged.".to_string());
    assert_eq!(told.last(), Some(&Told::Event(Event::Listening { on: false, warnings: Vec::new(), error })));
    room.nothing_more();
    put(&room.f.music, 9);
    room.begin("again", Look::All);
    assert_eq!(room.until_reply("again").1["stopped"], false);
    assert_eq!(room.ready(), (3, 0));
}

/// After a start, the program finishes by itself what was begun. A folder that is chosen meanwhile goes first.
#[test]
fn a_folder_doesnt_wait_for_what_nobody_asked_for() {
    let room = Room::new(40, Ears::Good);
    room.choose("choose");
    room.until(|told| matches!(told, Told::Event(Event::Song(_))));
    room.passes.cancel();
    room.until_reply("choose");
    let more = room.f.root.join("more");
    put(&more, 50);
    room.begin("start", Look::Nowhere);
    room.until(|told| matches!(told, Told::Event(Event::Song(_))));
    room.begin("folder", Look::Folder(more));
    assert_eq!(room.until_reply("start").1["stopped"], true);
    assert_eq!(room.until_reply("folder").1["stopped"], false);
    assert_eq!(room.ready(), (41, 0));
    room.may(41);
    room.until_quiet();
    assert_eq!(room.ready(), (41, 41));
}

/// Two first passes never run at once. A page that starts again only hears how the one that runs ends, and one that
/// comes back while the model works hears that it does.
#[test]
fn whoever_asks_while_it_works_gets_an_answer() {
    let room = Room::new(6, Ears::Good);
    room.choose("choose");
    room.begin("too much", Look::All);
    room.begin("new page", Look::Nowhere);
    assert_eq!(room.next_reply(), Told::Reply("too much", Err(BUSY.into())));
    let done = json!({"stopped": false, "warnings": []});
    assert_eq!(room.next_reply(), Told::Reply("new page", Ok(done.clone())));
    assert_eq!(room.next_reply(), Told::Reply("choose", Ok(done.clone())));
    room.until_begun(1);
    room.until(|told| *told == listening(true));
    room.begin("newer page", Look::Nowhere);
    assert_eq!(room.next(), listening(true));
    assert_eq!(room.next(), Told::Reply("newer page", Ok(done)));
    assert_eq!(room.ear.begun.lock().unwrap().len(), 1, "it goes on with the same song");

    // The model is busy ending, so these wait. A folder still goes first, and a stop answers everybody.
    let stopped = Ok(json!({"stopped": true, "warnings": []}));
    for ends in [false, true] {
        room.begin("rescan", Look::All);
        room.begin("page", Look::Nowhere);
        if ends {
            room.passes.cancel();
        }
        let mut told = [room.next_reply(), room.next_reply()];
        told.sort_by_key(|told| format!("{told:?}"));
        let answer = if ends { &stopped } else { &Ok(json!({"stopped": false, "warnings": []})) };
        assert_eq!(told, [Told::Reply("page", answer.clone()), Told::Reply("rescan", answer.clone())]);
        if !ends {
            room.until(|told| *told == listening(true));
        }
    }
    room.passes.finish();
    room.begin("page", Look::Nowhere);
    room.begin("rescan", Look::All);
    let told = [room.next_reply(), room.next_reply()];
    assert!(told.iter().all(|told| matches!(told, Told::Reply(_, Ok(_)))), "{told:?}");
}

/// The model can listen for hours, and an export needs the library for itself. So the model gives way at once, and goes on
/// with the same song afterwards.
#[test]
fn an_export_doesnt_wait_for_the_model() {
    let room = Room::new(4, Ears::Good);
    room.choose("choose");
    room.until_begun(1);
    room.until(|told| *told == listening(true));
    assert!(room.home().busy().is_err(), "the model works, so nobody else can");
    let turn = room.passes.export().unwrap();
    turn.ready();
    assert!(room.home().busy().is_ok(), "the export has the library for itself");
    room.may(4);
    assert_eq!(room.next(), listening(false));
    // Nothing else begins, and a page that starts again is not told that it did.
    assert!(room.passes.export().is_err());
    room.begin("folder", Look::All);
    assert_eq!(room.next(), Told::Reply("folder", Err(BUSY.into())));
    room.begin("page", Look::Nowhere);
    room.nothing_more();
    assert_eq!(room.ready(), (4, 0));
    drop(turn);
    assert_eq!(room.until_reply("page").1["stopped"], false);
    room.until_quiet();
    assert_eq!(*room.ear.finished.lock().unwrap(), [0, 1, 2, 3], "each of them once");
    assert_eq!(room.ready(), (4, 4));
}

/// After a start, the program finishes by itself what was begun. An export goes before that, and whoever waits for the end
/// of the pass hears of no end before it is there.
#[test]
fn a_pass_that_nobody_asked_for_goes_on_after_an_export() {
    let room = Room::new(40, Ears::Missing);
    room.choose("choose");
    room.until(|told| matches!(told, Told::Event(Event::Song(_))));
    assert!(room.passes.export().is_err(), "the owner waits for this one");
    room.passes.cancel();
    room.until_reply("choose");
    room.begin("start", Look::Nowhere);
    room.until(|told| matches!(told, Told::Event(Event::Song(_))));
    let turn = room.passes.export().unwrap();
    turn.ready();
    let before = room.ready().0;
    assert!(before < 40 && room.home().busy().is_ok(), "{before}");
    while let Ok(told) = room.told.recv_timeout(Duration::from_millis(200)) {
        assert!(!matches!(told, Told::Reply(..)), "{told:?}");
    }
    drop(turn);
    let (told, result) = room.until_reply("start");
    assert_eq!((songs(&told).len(), &result["stopped"]), (40 - before, &json!(false)));
    assert_eq!(room.ready().0, 40);
}

/// An export can come when a first pass has done its last song and isn't at its end yet. No order of the threads may lose
/// the model or a warning, so the end is made by hand here.
#[test]
fn an_export_at_the_very_end_of_a_pass_loses_nothing() {
    let room = Room::new(1, Ears::Good);
    room.choose("choose");
    room.until_begun(1);
    room.passes.cancel();
    room.until_quiet();
    let end = |stopped: bool, warning: &str, name: &'static str| {
        let stop = Arc::new(AtomicBool::new(false));
        let mut now = room.passes.lock();
        (now.doing, now.yields, now.stop) = (Doing::Quick, true, stop.clone());
        drop(now);
        let turn = room.passes.export().unwrap();
        room.passes.ended(Ok(json!({"stopped": stopped, "warnings": [warning]})), room.reply(name), &stop);
        turn
    };
    // It has read `stop` for the last time before the export came.
    let turn = end(false, "One broke.", "whole");
    assert_eq!(room.next(), Told::Reply("whole", Ok(json!({"stopped": false, "warnings": ["One broke."]}))));
    room.nothing_more();
    drop(turn);
    room.until_begun(2);
    room.until(|told| *told == listening(true));
    room.passes.cancel();
    room.until_quiet();
    // Or it has stopped for it. The one that goes on doesn't try the broken song again, and still tells of it.
    let turn = end(true, "Two broke.", "half");
    room.nothing_more();
    drop(turn);
    assert_eq!(room.next(), Told::Reply("half", Ok(json!({"stopped": false, "warnings": ["Two broke."]}))));
    room.until_begun(3);
    room.passes.cancel();
    room.until_quiet();
    // The owner stops the one that goes on. Nobody else waits then, so that one tells it.
    let turn = end(true, "Three broke.", "stopped");
    let (_, reply) = room.passes.lock().next.take().unwrap();
    drop(turn);
    let stop = Arc::new(AtomicBool::new(false));
    let mut now = room.passes.lock();
    (now.doing, now.yields, now.stop) = (Doing::Quick, true, stop.clone());
    drop(now);
    room.passes.cancel();
    room.nothing_more();
    room.passes.ended(Ok(json!({"stopped": true, "warnings": []})), reply, &stop);
    assert_eq!(room.next(), Told::Reply("stopped", Ok(json!({"stopped": true, "warnings": ["Three broke."]}))));
    // Or it gives way to a folder, which tells it then.
    let mut now = room.passes.lock();
    (now.doing, now.yields, now.stop) = (Doing::Quick, true, stop.clone());
    now.next = Some((Look::All, room.reply("folder")));
    // The end is made by hand, so the thread of the passes must not begin with the folder before it.
    now.export = Some(stop.clone());
    let turn = Turn { passes: room.passes.clone(), stop: stop.clone() };
    drop(now);
    room.passes.ended(Ok(json!({"stopped": true, "warnings": ["Four broke."]})), room.reply("start"), &stop);
    assert_eq!(room.next(), Told::Reply("start", Ok(json!({"stopped": true, "warnings": []}))));
    drop(turn);
    let folder = Told::Reply("folder", Ok(json!({"stopped": false, "warnings": ["Four broke."]})));
    assert_eq!(room.next_reply(), folder);
}

/// The first export can be gone before the model has stopped for it.
#[test]
fn two_exports_in_a_row_dont_stop_the_model_for_good() {
    let room = Room::new(1, Ears::Good);
    room.choose("choose");
    let mut times = 1;
    for _ in 0..50 {
        room.until_begun(times);
        drop(room.passes.export().unwrap());
        let turn = room.passes.export().unwrap();
        turn.ready();
        // It can also have begun once more between the two.
        times = room.ear.begun.lock().unwrap().len() + 1;
        drop(turn);
    }
    room.until_begun(times);
}

/// Cancel means what the owner sees at the bottom of the window, the export. Quitting ends everything, and waits for it.
#[test]
fn a_stop_ends_the_export_alone_and_the_end_ends_all() {
    let room = Room::new(3, Ears::Good);
    room.choose("choose");
    room.until_begun(1);
    let turn = room.passes.export().unwrap();
    room.passes.cancel();
    assert!(turn.stop.load(Ordering::Acquire));
    turn.ready();
    drop(turn);
    room.until_begun(2);
    // Too late or too early for an export, so nothing stops.
    assert!(!room.passes.cancel_export());
    thread::sleep(Duration::from_millis(50));
    assert_eq!(room.ear.begun.lock().unwrap().len(), 2);
    assert!(room.home().busy().is_err(), "the model still works");

    let turn = room.passes.export().unwrap();
    let passes = room.passes.clone();
    let end = thread::spawn(move || passes.finish());
    while !turn.stop.load(Ordering::Acquire) {
        thread::sleep(Duration::from_millis(1));
    }
    thread::sleep(Duration::from_millis(50));
    assert!(!end.is_finished(), "the export still works");
    turn.ready();
    drop(turn);
    end.join().unwrap();
    let begun = room.ear.begun.lock().unwrap().len();
    thread::sleep(Duration::from_millis(50));
    assert_eq!(room.ear.begun.lock().unwrap().len(), begun, "the model came back after the end");

    // A model that the owner stopped doesn't come back because of an export either.
    let turn = room.passes.export().unwrap();
    turn.ready();
    drop(turn);
    thread::sleep(Duration::from_millis(50));
    assert_eq!(room.ear.begun.lock().unwrap().len(), begun);
}

/// Bought songs that are dropped on the window while a large folder is prepared. The large one goes on afterwards, and
/// whoever waits for it hears of its real end.
#[test]
fn new_music_doesnt_wait_for_other_music() {
    let room = Room::new(40, Ears::Good);
    room.choose("large");
    room.until(|told| matches!(told, Told::Event(Event::Song(_))));
    let (bought, single) = (room.f.root.join("bought"), room.f.root.join("Downloads"));
    put(&bought, 50);
    put(&single, 51);
    put(&single, 52);
    let file = single.join("51.wav");
    room.begin("bought", Look::These { places: vec![bought, file.clone()], all: false });
    let before = room.until(|told| matches!(told, Told::Event(Event::Progress(news)) if news["stage"] == "Scanning"));
    let told = room.until(|told| matches!(told, Told::Reply(..)));
    assert_eq!(told.last(), Some(&Told::Reply("large", Ok(json!({"stopped": false, "warnings": []})))));
    assert_eq!(room.next(), Told::Reply("bought", Ok(json!({"stopped": false, "warnings": []}))));
    assert_eq!(room.ready(), (42, 0), "and not the other file beside the one that was dropped");
    let (ready, new) = (songs(&told), [room.id(50), room.id(51)]);
    // Three songs are worked on at once.
    let last = new.map(|id| ready.iter().position(|one| *one == id).unwrap()).into_iter().max().unwrap();
    assert!(last < 6 && ready.len() > 10 && songs(&before).len() < 30, "{last} of {}", ready.len());
    assert_eq!(room.home().single_files().unwrap(), [file]);
    let look = room.look("bought");
    assert_eq!((&look["new"], &look["troubles"]), (&json!(42), &json!([])));
}

/// The folder was dropped while an export runs, or just before the owner stopped everything.
#[test]
fn new_music_is_never_forgotten() {
    let room = Room::new(3, Ears::Good);
    let turn = room.passes.export().unwrap();
    turn.ready();
    room.choose("choose");
    room.nothing_more();
    drop(turn);
    room.until_reply("choose");
    assert_eq!(room.ready(), (3, 0));
    room.passes.finish();

    let more = room.f.root.join("more");
    for number in 20..30 {
        put(&more, number);
    }
    let places = crate::library::music::chosen(&room.f.dir, std::slice::from_ref(&more), &Value::Null).unwrap();
    let turn = room.passes.export().unwrap();
    room.begin("more", Look::These { places, all: false });
    room.passes.cancel_all();
    assert_eq!(room.until_reply("more").1["stopped"], true);
    drop(turn);
    assert_eq!(room.home().folders().unwrap(), std::slice::from_ref(&room.f.music));
    room.begin("go on", Look::Nowhere);
    assert_eq!(room.until_reply("go on").1["stopped"], false);
    assert_eq!((room.ready().0, room.home().folders().unwrap().len()), (13, 2));
    assert!(!room.f.dir.join("pending-folders.json").exists());
}

/// A stop in the middle of a look, and the rest of the folder comes with the next pass.
#[test]
fn a_look_that_was_stopped_goes_on() {
    let room = Room::new(400, Ears::Missing);
    room.choose("choose");
    let begun = |told: &Told| matches!(told, Told::Event(Event::Progress(news)) if news["total"] == 400);
    room.until(begun);
    room.passes.cancel();
    assert_eq!(room.until_reply("choose").1["stopped"], true);
    let known = room.home().entries().unwrap().len();
    room.begin("rest", Look::Nowhere);
    let (_, result) = room.until_reply("rest");
    assert_eq!((&result["stopped"], room.ready().0), (&json!(false), 400), "{known} at the stop");
}

/// The window looks for new music by itself when it opens. It gives way to everything, and a disk that isn't connected is
/// no news.
#[test]
fn a_quiet_look_finds_new_songs_and_disturbs_nobody() {
    let room = Room::new(3, Ears::Missing);
    let more = room.f.root.join("more");
    put(&more, 20);
    // A file younger than three seconds is read once more by the next look, and that counts as a change.
    thread::sleep(Duration::from_millis(3100));
    room.choose("choose");
    room.begin("more", Look::Folder(more.clone()));
    room.until_reply("choose");
    room.until_reply("more");
    room.look("more");
    room.begin("nothing new", Look::Quietly);
    let (told, _) = room.until_reply("nothing new");
    assert!(
        songs(&told).is_empty()
            && !told
                .iter()
                .any(|told| { matches!(told, Told::Event(Event::Progress(news)) if news["stage"] == "Analysing") })
    );
    assert_eq!(room.look("nothing new")["changed"], 0);

    fs::rename(&more, room.f.root.join("away")).unwrap();
    put(&room.f.music, 30);
    fs::write(room.f.music.join("broken.mp3"), "no music").unwrap();
    room.begin("quiet", Look::Quietly);
    let (told, result) = room.until_reply("quiet");
    assert_eq!((songs(&told), &result["warnings"]), (vec![room.id(30)], &json!([])));
    let look = room.look("quiet");
    assert_eq!((&look["new"], &look["changed"], &look["places"]), (&json!(1), &json!(1), &json!([room.f.music])));
    let mut kinds: Vec<_> =
        look["troubles"].as_array().unwrap().iter().map(|one| one["kind"].as_str().unwrap()).collect();
    // Which folder came first depends on how far the first look was when the second one came.
    kinds.sort();
    assert_eq!(kinds, ["away", "file"]);

    // The owner asks for the same meanwhile, and hears of the disk.
    room.begin("quiet", Look::Quietly);
    room.begin("asked", Look::All);
    let (_, result) = room.until_reply("asked");
    assert!(result["warnings"].to_string().contains("Check its disk"), "{result}");
}
