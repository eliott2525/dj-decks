//! Folders of music that nobody prepared: F2 to F4, L14, N1 to N6. All sound here is calculated, and so are the tags.

use crate::robot::{KINDS, Music, Robot, Word};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const RATE: u32 = 44_100;

#[derive(Clone, Copy, PartialEq)]
pub enum Sound {
    /// A kick on every beat at 125 BPM, and a hat between two.
    Kicks,
    /// A tone that never changes: nothing in it is a beat.
    Steady,
}

/// A WAV file.
#[derive(Clone, Copy)]
pub struct File<'a> {
    pub sound: Sound,
    pub seconds: f64,
    /// Frames of ID3, as `TIT2` for the title, `TPE1` artist, `TALB` album, `TBPM` and `TKEY`.
    pub tags: &'a [(&'a str, &'a str)],
    /// The part of the sound that is really in the file. The head promises all of it.
    pub there: f64,
}

pub const KICKS: File = File { sound: Sound::Kicks, seconds: 40.0, tags: &[], there: 1.0 };
pub const STEADY: File = File { sound: Sound::Steady, seconds: 20.0, tags: &[], there: 1.0 };
pub const SHORT: File = File { sound: Sound::Steady, seconds: 2.0, tags: &[], there: 1.0 };

fn sound(sound: Sound, seconds: f64) -> Vec<u8> {
    let turn = std::f64::consts::TAU;
    let beat = 60.0 / 125.0;
    let mut chance = 1_u32;
    let mut bytes = Vec::new();
    for at in 0..(seconds * f64::from(RATE)) as u32 {
        let t = f64::from(at) / f64::from(RATE);
        let much = match sound {
            Sound::Steady => 0.3 * (turn * 220.0 * t).sin(),
            Sound::Kicks => {
                chance = chance.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = f64::from(chance >> 16) / 32768.0 - 1.0;
                let (kick, hat) = (t % beat, (t + beat / 2.0) % beat);
                let low = (turn * (50.0 * kick + 6.0 * (1.0 - (-kick * 30.0).exp()))).sin() * (-kick * 9.0).exp();
                0.7 * low + 0.12 * noise * (-hat * 60.0).exp()
            }
        };
        bytes.extend_from_slice(&((much * 32000.0) as i16).to_le_bytes());
    }
    bytes
}

/// The four bytes of a size in ID3, with 7 bits in each.
fn sevens(size: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|by| (size >> by & 0x7f) as u8)
}

fn id3(tags: &[(&str, &str)]) -> Vec<u8> {
    let mut frames = Vec::new();
    for (name, text) in tags {
        frames.extend_from_slice(name.as_bytes());
        frames.extend_from_slice(&sevens(text.len() + 1));
        // No flags, and the text is UTF-8.
        frames.extend_from_slice(&[0, 0, 3]);
        frames.extend_from_slice(text.as_bytes());
    }
    [b"ID3\x04\x00\x00".as_slice(), &sevens(frames.len()), &frames].concat()
}

pub fn wav(file: &File) -> Vec<u8> {
    let data = sound(file.sound, file.seconds);
    let mut head = Vec::new();
    let mut chunk = |name: &[u8], size: usize, bytes: &[u8]| {
        head.extend_from_slice(name);
        head.extend_from_slice(&(size as u32).to_le_bytes());
        head.extend_from_slice(bytes);
        if bytes.len() % 2 == 1 {
            head.push(0);
        }
    };
    let format = [
        [1_u16, 1].map(u16::to_le_bytes).concat(),
        [RATE, RATE * 2].map(u32::to_le_bytes).concat(),
        [2_u16, 16].map(u16::to_le_bytes).concat(),
    ];
    chunk(b"fmt ", 16, &format.concat());
    if !file.tags.is_empty() {
        let tags = id3(file.tags);
        chunk(b"id3 ", tags.len(), &tags);
    }
    let there = ((data.len() / 2) as f64 * file.there) as usize * 2;
    chunk(b"data", data.len(), &data[..there]);
    let size = head.len() - there + data.len() + 4;
    [b"RIFF".as_slice(), &(size as u32).to_le_bytes(), b"WAVE", &head].concat()
}

/// An empty folder of its own for a test.
pub fn folder(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("rules").join(name);
    if path.exists() {
        fs::remove_dir_all(&path).expect("the old folder goes away");
    }
    fs::create_dir_all(&path).expect("a new folder");
    path
}

pub fn put(folder: &Path, name: &str, bytes: &[u8]) {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().expect("a folder")).expect("a new folder");
    fs::write(&path, bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

/// A folder with these files, and its path for the program.
pub fn folder_with(name: &str, files: &[(&str, &File)]) -> String {
    let path = folder(name);
    for (file, what) in files {
        put(&path, file, &wav(what));
    }
    text(&path)
}

pub fn text(path: &Path) -> String {
    path.to_str().expect("a path in plain text").to_owned()
}

fn open(folder: &str) -> Robot {
    let mut robot = Robot::start(&["--folder", folder]);
    robot.wait(300);
    robot
}

fn titles(robot: &mut Robot) -> Vec<String> {
    robot.lists();
    robot.walk().iter().map(|song| song["title"].as_str().expect("a title").to_owned()).collect()
}

/// Everything in a folder: names, sizes, times and bytes.
fn all_of(folder: &Path, into: &mut BTreeMap<PathBuf, (SystemTime, Vec<u8>)>) {
    for entry in fs::read_dir(folder).expect("a folder") {
        let entry = entry.expect("an entry");
        let when = entry.metadata().expect("its facts").modified().expect("its time");
        if entry.path().is_dir() {
            into.insert(entry.path(), (when, Vec::new()));
            all_of(&entry.path(), into);
        } else {
            into.insert(entry.path(), (when, fs::read(entry.path()).expect("its bytes")));
        }
    }
}

// F3, F2: the tags are used, and a file without them shows its name.
#[test]
fn songs_show_their_tags_or_their_file_name() {
    let tags =
        [("TIT2", "Harbour Lights"), ("TPE1", "The Night Boat"), ("TALB", "Tides"), ("TBPM", "124"), ("TKEY", "Am")];
    let folder =
        folder_with("tags", &[("a 1.wav", &File { tags: &tags, ..SHORT }), ("deep/er/Plain Name.wav", &SHORT)]);
    let mut robot = open(&folder);
    assert_eq!(titles(&mut robot), ["Harbour Lights", "Plain Name"]);
    robot.say("turn -5");
    let song = robot.state().at("/list/song").clone();
    assert_eq!((song["artist"].as_str(), song["bpm"].as_f64()), (Some("The Night Boat"), Some(124.0)), "{song}");
    let seen = robot.state();
    assert!(seen.says("Tides") && seen.says("8A") && seen.says("124.0"), "{:?}", seen.texts());
}

// F2: a name is cut at 500 letters. L14, N8: empty and broken tags are unknown facts.
#[test]
fn tags_that_are_wrong_never_break_anything() {
    let long = "é".repeat(70_000);
    let hostile = "a\u{0}b\nc\td\u{1b}[31m\u{202e}e\u{feff}";
    let empty: [(&str, &str); 5] = [("TIT2", ""), ("TPE1", ""), ("TALB", ""), ("TBPM", ""), ("TKEY", "")];
    let wrong = [("TIT2", "Wrong"), ("TBPM", "fast"), ("TKEY", "H#9")];
    let huge = [("TIT2", "Huge"), ("TBPM", "-99999999999999999999"), ("TKEY", long.as_str())];
    let nan = [("TIT2", "Nan"), ("TBPM", "NaN"), ("TKEY", "o")];
    let dir = folder("hostile");
    for (name, tags) in [
        ("1.wav", &[("TIT2", long.as_str()), ("TPE1", long.as_str())][..]),
        ("2.wav", &[("TIT2", hostile), ("TPE1", hostile)]),
        ("3 empty.wav", &empty),
        ("4.wav", &wrong),
        ("5.wav", &huge),
        ("6.wav", &nan),
    ] {
        put(&dir, name, &wav(&File { tags, ..SHORT }));
    }
    // A tag that isn't text at all, and one that promises more than there is.
    let mut broken = wav(&File { tags: &[("TIT2", "xxxxxxxxxxxxxxxxxxxxxxxx")], ..SHORT });
    let at = broken.windows(8).position(|w| w == b"xxxxxxxx").expect("the title");
    for (i, byte) in broken[at..at + 24].iter_mut().enumerate() {
        *byte = [0xff, 0xfe, 0x00, 0xd8, 0x80, 0x01][i % 6];
    }
    put(&dir, "7.wav", &broken);
    broken[at - 7..at - 3].copy_from_slice(&[0x7f, 0x7f, 0x7f, 0x7f]);
    put(&dir, "8.wav", &broken);

    let mut robot = open(&text(&dir));
    robot.lists();
    let songs = robot.walk();
    assert_eq!(songs.len(), 8, "every file is a song: {songs:?}");
    for song in &songs {
        for name in ["title", "artist"] {
            let letters = song[name].as_str().expect("a name").chars().count();
            assert!(letters <= 500, "{letters} letters in the {name}");
        }
        assert!(!song["title"].as_str().expect("a title").is_empty(), "{song}");
        if let Some(bpm) = song["bpm"].as_f64() {
            assert!((1.0..1000.0).contains(&bpm), "{song}");
        }
    }
    assert!(
        songs.iter().any(|s| s["title"] == "3 empty" && s["artist"] == "" && s["bpm"].is_null() && s["key"].is_null())
    );
    let of =
        |title: &str| songs.iter().find(|s| s["title"] == title).unwrap_or_else(|| panic!("no {title}: {songs:?}"));
    assert!(of("Wrong")["bpm"].is_null() && of("Huge")["bpm"].is_null() && of("Nan")["bpm"].is_null());
    // All of them load, and all lists open.
    for _ in 0..songs.len() {
        robot.load_chosen();
        robot.lists();
        robot.say("turn -1");
    }
    for kind in KINDS {
        robot.kind(kind);
        robot.all(&["turn 9 40", "wait 400", "tap knob", "wait 400", "tap waveform", "tap browse", "wait 100"]);
    }
    assert!(!robot.state().at("/deck/track").is_null());
}

// L14: in the list of artists they stand last, under `No artist`. Songs without BPM or key aren't in those two lists.
#[test]
fn facts_that_nobody_knows_stay_unknown_in_the_lists() {
    let full = [("TIT2", "Known"), ("TPE1", "Zebra"), ("TBPM", "126"), ("TKEY", "Am")];
    let folder = folder_with(
        "unknown",
        &[("known.wav", &File { tags: &full, ..SHORT }), ("bare one.wav", &SHORT), ("bare two.wav", &SHORT)],
    );
    let mut robot = open(&folder);
    robot.lists();
    let words = |robot: &mut Robot| robot.state().first_column().into_iter().map(|w| w.text).collect::<Vec<_>>();
    robot.kind("Artist");
    assert_eq!(words(&mut robot), ["Zebra", "No artist"]);
    robot.kind("BPM");
    assert_eq!(words(&mut robot), ["126"]);
    robot.kind("Key");
    assert_eq!(words(&mut robot), ["8A"]);
    robot.kind("Artist");
    robot.all(&["wait 400", "turn 5", "wait 100", "tap knob", "wait 400"]);
    assert_eq!(robot.state().count("/list/many"), 2);
    // N8: a dash for what nobody knows, on the right side and in the row.
    let seen = robot.state();
    assert!(seen.words().iter().filter(|w| w.text == "–").count() >= 4, "{:?}", seen.texts());
}

// F3: everything inside it, but no links to folders.
#[cfg(unix)]
#[test]
fn a_folder_is_read_with_everything_inside_but_not_through_links() {
    use std::os::unix::fs::symlink;
    let outside = folder("links_outside");
    put(&outside, "outside.wav", &wav(&SHORT));
    let dir = folder("links");
    put(&dir, "top.wav", &wav(&SHORT));
    put(&dir, "one/two/three/deep.WAV", &wav(&SHORT));
    symlink(&outside, dir.join("link")).expect("a link");
    symlink(&dir, dir.join("one").join("round and round")).expect("a link");
    put(&dir, "words.txt", b"no music");
    put(&dir, "noise.jpg", b"no music");
    let mut robot = open(&text(&dir));
    assert_eq!(titles(&mut robot), ["deep", "top"]);
}

// F3: 32 folders deep. Where exactly the counting starts is not said, so only clear cases count.
#[test]
fn a_folder_is_read_thirty_folders_deep_and_not_forty() {
    let dir = folder("deep");
    put(&dir, &format!("{}thirty.wav", "d/".repeat(30)), &wav(&SHORT));
    put(&dir, &format!("{}forty.wav", "d/".repeat(40)), &wav(&SHORT));
    let mut robot = open(&text(&dir));
    assert_eq!(titles(&mut robot), ["thirty"]);
}

// F4.
#[test]
fn nothing_is_written_in_the_folder() {
    let dir = folder("untouched");
    put(&dir, "kicks.wav", &wav(&KICKS));
    put(&dir, "in/steady.wav", &wav(&File { tags: &[("TIT2", "Steady")], ..STEADY }));
    put(&dir, "broken.wav", b"RIFF");
    let mut before = BTreeMap::new();
    all_of(&dir, &mut before);
    {
        let mut robot = open(&text(&dir));
        robot.all(&["tap browse", "wait 400", "turn 1", "wait 100", "tap knob", "wait 1000", "tap play", "wait 3000"]);
        for kind in KINDS {
            robot.all(&["tap waveform", "tap browse", "wait 50"]);
            robot.kind(kind);
        }
        robot.search("st");
        robot.all(&["tap waveform", "pull", "wait 500", &format!("folder {}", text(&dir)), "wait 500", "quit"]);
    }
    let mut after = BTreeMap::new();
    all_of(&dir, &mut after);
    assert!(before == after, "{:?} became {:?}", before.keys(), after.keys());
}

// N1.
#[test]
fn without_a_stick_the_screen_says_so_everywhere() {
    let mut robot = Robot::start(&[]);
    robot.wait(300);
    assert!(robot.state().says("No USB stick"), "{:?}", robot.state().texts());
    robot.say("tap browse");
    for kind in KINDS {
        robot.kind(kind);
        assert!(robot.state().says("No USB stick"), "{kind}: {:?}", robot.state().texts());
    }
    // Every control may be used, and nothing happens.
    for button in ["play", "cue", "loop-in", "loop-out", "four", "eight", "jump-back", "jump-ahead", "knob", "back"] {
        robot.all(&[&format!("tap {button}"), "wait 50"]);
    }
    let seen = robot.state();
    assert_eq!(seen.text("/deck/state"), "empty");
}

// N1, D11: with music there and nothing on the deck.
#[test]
fn an_empty_deck_says_what_to_do() {
    let mut robot = Robot::songs(20);
    assert!(robot.state().says("Press Browse and choose a track"));
    robot.load_chosen();
    assert!(!robot.state().says("Press Browse and choose a track"));
}

// N11.
#[test]
fn a_missing_sound_card_stands_on_the_empty_deck() {
    let mut robot = Robot::start(&[]);
    robot.wait(300);
    assert!(!robot.state().says("No sound card"));
    robot.all(&["card gone", "wait 50"]);
    let seen = robot.state();
    assert!(seen.says("No sound card") && seen.says("No USB stick"), "{:?}", seen.texts());
    // One stands above the other.
    let y = |text: &str| seen.words().iter().find(|word| word.text == text).expect("it is there").y;
    assert!(y("No sound card") < y("No USB stick"));
    robot.all(&["card there", "wait 50"]);
    assert!(!robot.state().says("No sound card"));

    // With a track, the deck shows its waveform and goes on.
    let mut robot = Robot::songs(20);
    robot.all(&["card gone", "wait 50"]);
    assert!(robot.state().says("No sound card") && robot.state().says("Press Browse and choose a track"));
    robot.load_chosen();
    robot.all(&["tap play", "wait 500"]);
    assert!(robot.state().plays() && !robot.state().says("No sound card"));
}

// N5.
#[test]
fn a_source_without_music_says_so() {
    let dir = folder("nothing");
    let mut robot = open(&text(&dir));
    assert!(robot.state().says("No music in this folder"), "{:?}", robot.state().texts());
    robot.say("tap browse");
    assert!(robot.state().says("No music in this folder"), "{:?}", robot.state().texts());
    put(&dir, "words.txt", b"no music");
    let mut robot = open(&text(&dir));
    assert!(robot.state().says("No music in this folder"));

    // An empty stick has no library either. Which of the two sentences it gets isn't said clearly.
    let stick = folder("nothing_on_the_stick");
    let mut robot = Robot::start(&["--stick", &text(&stick)]);
    robot.wait(300);
    let seen = robot.state();
    assert!(seen.says("No music on this stick") || seen.says("This stick can't be read"), "{:?}", seen.texts());
}

// N6: with the reason in one line.
#[cfg(unix)]
#[test]
fn a_folder_that_cant_be_read_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let dir = folder("locked");
    let allow = |mode: u32| fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).expect("other rights");
    allow(0o000);
    // Root may read everything.
    let may = fs::read_dir(&dir).is_ok();
    let mut robot = Robot::start(&["--folder", &text(&dir), "--slow"]);
    let mut seen = robot.state();
    for _ in 0..100 {
        if may || seen.says("This folder can't be read") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        robot.wait(17);
        seen = robot.state();
    }
    allow(0o755);
    if !may {
        let line = seen.word("This folder can't be read");
        let below = |w: &Word| w.y > line.y && w.y < line.y + 60.0 && w.x > 200.0 && w.x < 1000.0;
        assert!(seen.words().iter().any(below), "no reason: {:?}", seen.texts());
    }
}

// N6.
#[test]
fn a_folder_that_isnt_there_cant_be_read() {
    let mut robot = Robot::start(&["--folder", &text(&folder("gone").join("nowhere"))]);
    robot.wait(500);
    assert!(robot.state().says("This folder can't be read"), "{:?}", robot.state().texts());
}

// N3, N4, D10: a folder goes away and comes back.
#[test]
fn a_folder_that_goes_away_leaves_its_songs_in_grey_and_comes_back_at_the_same_place() {
    let dir = folder("away");
    for i in 10..40 {
        put(&dir, &format!("song {i}.wav"), &wav(&if i == 10 { STEADY } else { SHORT }));
    }
    let path = text(&dir);
    let mut robot = open(&path);
    robot.load_chosen();
    robot.all(&["tap play", "wait 500"]);
    let mut music = Music::listen(&mut robot);
    robot.lists();
    robot.all(&["turn 17", "wait 500"]);
    let old = robot.state();
    music.during(&mut robot, &["pull", "wait 300"]);
    let seen = robot.state();
    assert!(seen.says("The folder is gone"), "{:?}", seen.texts());
    assert_eq!(seen.song(), old.song(), "the songs can still be read");
    // None can be loaded.
    music.during(&mut robot, &["down knob", "wait 500", "up knob", "wait 400", "tap knob", "wait 300"]);
    assert!(!robot.state().asks());
    music.during(&mut robot, &[&format!("folder {path}"), "wait 500"]);
    let seen = robot.state();
    assert!(!seen.says("The folder is gone"), "{:?}", seen.texts());
    assert_eq!((seen.song(), seen.at("/list/top")), (old.song(), old.at("/list/top")));
    // And now it can.
    robot.all(&["tap waveform", "tap play", "wait 100"]);
    robot.load_chosen();
}

// N3, D10: a stick that is pulled out. The whole track was read, so nothing changes.
#[test]
fn a_track_that_was_read_plays_on_without_its_stick() {
    let mut robot = Robot::playing(40);
    let mut music = Music::listen(&mut robot);
    music.during(&mut robot, &["pull", "wait 1000", "tap browse", "wait 400"]);
    assert!(robot.state().says("The stick was pulled out"), "{:?}", robot.state().texts());
    music.during(&mut robot, &["down knob", "wait 500", "up knob", "wait 5000", "tap waveform", "wait 1000"]);
    assert!(!robot.state().asks());
}
