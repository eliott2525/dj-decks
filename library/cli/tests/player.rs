//! From a folder of music to the sound of the player, with the two real programs: `decks-library` prepares, corrects and
//! writes a stick, and `deck-play` finds the song there and plays it. The stick is a folder, and the music is calculated
//! here. `library/README.md` says how to do the same by hand, with a real stick.
//!
//! `DECK_PLAY=FILE` tests a `deck-play` that is built already. Without it, the test builds the one of this checkout.
//! `STICKS=FOLDER` puts the sticks into this folder, which can be on another disk. `library/player-on-images.sh` uses both,
//! for FAT32 and exFAT.

use deck_bench::tracks::{place, places};
use decks_store::{Notebook, Ready};
use decks_types::{Grid, Library, Song, What};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// Of the music and of the card, so that the player gives the frames of the track bit for bit.
const RATE: u32 = 48_000;

fn deck_play() -> &'static Path {
    static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
    PROGRAM.get_or_init(|| {
        if let Some(program) = std::env::var_os("DECK_PLAY") {
            return program.into();
        }
        let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine");
        let built = Command::new(env!("CARGO"))
            .args(["build", "--locked", "-p", "deck-play", "--message-format=json"])
            .current_dir(engine)
            .output()
            .unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        let lines = String::from_utf8(built.stdout).unwrap();
        let mut lines = lines.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok());
        let program = lines.find_map(|line| {
            (line["target"]["name"] == "deck-play").then(|| line["executable"].as_str().map(PathBuf::from)).flatten()
        });
        program.expect("cargo says where deck-play is")
    })
}

struct Desk(PathBuf);

/// What the player did with a song.
struct Played {
    report: Value,
    text: String,
    /// The number of the track's frame that is heard in each frame of the sound.
    heard: Vec<Option<u64>>,
}

impl Played {
    fn grid(&self) -> &Value {
        &self.report["track"]["grid"]
    }

    fn hash(&self) -> &str {
        self.report["sound"]["hash"].as_str().unwrap()
    }

    /// Each jump back in the track: the last frame before it, and the first one after it.
    fn jumps_back(&self) -> Vec<(u64, u64)> {
        let heard: Vec<u64> = self.heard.iter().flatten().copied().collect();
        heard.windows(2).filter(|pair| pair[1] < pair[0]).map(|pair| (pair[0], pair[1])).collect()
    }
}

impl Desk {
    fn new(name: &str) -> Desk {
        let sticks = std::env::var_os("STICKS").map(PathBuf::from);
        // Two runs at the same moment, for two kinds of disks, don't meet.
        let run = sticks.as_ref().map_or("".into(), |sticks| sticks.file_name().unwrap().to_string_lossy());
        let top = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("player {run} {name}"));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("music")).unwrap();
        match sticks {
            None => std::fs::create_dir(top.join("stick")).unwrap(),
            Some(sticks) => {
                // It must be empty: nothing is ever deleted there.
                std::fs::create_dir(sticks.join(name)).unwrap();
                std::os::unix::fs::symlink(sticks.join(name), top.join("stick")).unwrap();
            }
        }
        Desk(top)
    }

    fn at(&self, place: &str) -> PathBuf {
        self.0.join(place)
    }

    fn song(&self, file: &str, title: &str, frames: &[[f32; 2]]) {
        std::fs::write(self.at("music").join(file), wav(title, frames)).unwrap();
    }

    /// Types a command of the Mac program.
    #[track_caller]
    fn mac(&self, words: &[&str]) -> String {
        let mut command = Command::new(env!("CARGO_BIN_EXE_decks-library"));
        command.args(words).current_dir(&self.0);
        let done = command.env("DECKS_LIBRARY", self.at("library")).env_remove("DECKS_MODEL").output().unwrap();
        let text = [done.stdout, done.stderr].map(|text| String::from_utf8(text).unwrap()).concat();
        assert!(done.status.success(), "{words:?}: {text}");
        text
    }

    /// Writes the stick when one song isn't analysed. It ends with 1 then.
    #[track_caller]
    fn write_unfinished(&self) {
        let done = Command::new(env!("CARGO_BIN_EXE_decks-library"))
            .args(["write", "stick", "--test-folder"])
            .current_dir(&self.0)
            .env("DECKS_LIBRARY", self.at("library"))
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&done.stdout).contains("Not analysed completely: 1 song"));
    }

    /// Types a command of the player.
    fn deck(&self, words: &[&str]) -> (i32, String) {
        let done = Command::new(deck_play()).args(words).current_dir(&self.0).output().unwrap();
        let text = [done.stdout, done.stderr].map(|text| String::from_utf8(text).unwrap()).concat();
        assert!(!text.contains("panicked"), "{words:?}: {text}");
        (done.status.code().unwrap(), text)
    }

    /// Plays from 0.1 s on, and loops 4 beats from 1.62 s on. `what` is a song with its options.
    #[track_caller]
    fn play(&self, what: &[&str]) -> Played {
        std::fs::write(self.at("script.txt"), "0 key-lock off\n0.1 play\n1.62 loop 4\n6 end\n").unwrap();
        let options = ["run", "--runs", "1", "--script", "script.txt", "--save", "sound.wav", "--json", "report.json"];
        let (code, text) = self.deck(&[&options, what].concat());
        // 1 only says that a block was late, and that says something about this computer.
        assert!(matches!(code, 0 | 1), "{what:?}: {text}");
        let report: Value = serde_json::from_slice(&std::fs::read(self.at("report.json")).unwrap()).unwrap();
        for bad in ["/missing_frames", "/sound/broken", "/memory/allocations"] {
            assert_eq!(report.pointer(bad), Some(&json!(0)), "{bad}: {text}");
        }
        let sound = std::fs::read(self.at("sound.wav")).unwrap();
        let data = sound.windows(4).position(|name| name == b"data").unwrap() + 8;
        let numbers: Vec<f32> =
            sound[data..].as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect();
        let heard = numbers.as_chunks::<2>().0.iter().map(|frame| place(*frame)).collect();
        Played { report, text, heard }
    }

    #[track_caller]
    fn play_stick(&self, song: &str) -> Played {
        self.play(&["--stick", "stick", song])
    }

    fn library(&self) -> Library {
        decks_store::read(&self.at("stick")).unwrap().library
    }

    fn on_stick(&self, title: &str) -> Song {
        self.library().songs.into_iter().find(|song| song.title == title).unwrap()
    }

    /// Everything on the stick.
    fn everything(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let (mut all, mut open) = (Vec::new(), vec![self.at("stick")]);
        while let Some(folder) = open.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() { open.push(path) } else { all.push((path.clone(), std::fs::read(path).unwrap())) }
            }
        }
        all.sort();
        all
    }
}

/// A WAV with 32-bit floats and a title.
fn wav(title: &str, frames: &[[f32; 2]]) -> Vec<u8> {
    let part = |name: &[u8], content: &[u8]| [name, &(content.len() as u32).to_le_bytes(), content].concat();
    let format = [&[3, 0, 2, 0][..], &RATE.to_le_bytes(), &(RATE * 8).to_le_bytes(), &[8, 0, 32, 0]].concat();
    // Always as long, so that two tracks of the same length are two files of the same length.
    let info = [&b"INFO"[..], &part(b"INAM", format!("{title:<16}").as_bytes())].concat();
    let sound: Vec<u8> = frames.as_flattened().iter().flat_map(|number| number.to_le_bytes()).collect();
    let inside = [&b"WAVE"[..], &part(b"fmt ", &format), &part(b"LIST", &info), &part(b"data", &sound)].concat();
    part(b"RIFF", &inside)
}

/// Each frame says which one it is. It sounds like noise, so no program finds a beat in it.
fn numbered(first: u64) -> Vec<[f32; 2]> {
    places(first, 12 * RATE as usize)
}

/// A click on each beat, the first one at 0.2 s.
fn clicks(bpm: f64) -> Vec<[f32; 2]> {
    let beat = f64::from(RATE) * 60.0 / bpm;
    let click = |frame: u32| {
        let since = (f64::from(frame) - 0.2 * f64::from(RATE)).rem_euclid(beat);
        [((since / 40.0).sin() * 0.6 * (-since / 600.0).exp()) as f32; 2]
    };
    (0..12 * RATE).map(click).collect()
}

fn owner(bpm: f64, first: f64) -> Value {
    json!({"bpm": bpm, "first": first, "bar": true, "from": "owner", "doubts": []})
}

#[test]
fn what_the_mac_knows_is_what_the_player_plays() {
    let desk = Desk::new("day");
    desk.song("1.wav", "Numbered", &numbered(0));
    desk.song("2.wav", "Clicks", &clicks(125.0));
    desk.mac(&["prepare", "music"]);
    desk.mac(&["write", "stick", "--test-folder"]);

    // What the program on the Mac found arrives bit for bit, with its doubt about the bar, because there is no AI model.
    let found = desk.on_stick("Clicks").found_grid.unwrap();
    let clicks = desk.play_stick("clicks");
    let wanted = json!({"bpm": found.bpm, "first": found.first, "bar": false, "from": "program", "doubts": ["bar"]});
    assert_eq!(clicks.grid(), &wanted, "also a doubt \"decoder\" means that DECODER in deck-play is an old number");
    assert!((found.bpm - 125.0).abs() < 0.05, "{found:?}");
    assert_eq!(
        (&clicks.report["stick"]["file"], &clicks.report["stick"]["why_no_grid"]),
        (&json!("whole"), &json!(null))
    );
    // Without the stick, the old way with the same beats makes the same sound.
    let (bpm, first) = (found.bpm.to_string(), found.first.to_string());
    let typed = desk.play(&["--bpm", &bpm, "--first", &first, "music/2.wav"]);
    assert_eq!((typed.hash(), &typed.report["stick"]), (clicks.hash(), &json!(null)));

    // Nobody found beats in this one, so the loop did nothing.
    let before = desk.play_stick("numbered");
    assert_eq!((before.grid(), &before.report["stick"]["why_no_grid"]), (&json!(null), &json!("none_found")));
    assert_eq!(before.jumps_back(), []);

    // The owner says where the bar begins. The loop begins on that grid, to the exact frame.
    desk.mac(&["correct", "numbered", "--bpm", "120", "--first", "0.3"]);
    desk.mac(&["write", "stick", "--test-folder"]);
    let after = desk.play_stick("numbered");
    assert_eq!(after.grid(), &owner(120.0, 0.3));
    assert!(after.text.contains("Song:  Numbered") && after.text.contains("your correction"), "{}", after.text);
    let jumps = after.jumps_back();
    assert!(!jumps.is_empty(), "the loop never went back");
    for (_, to) in &jumps {
        assert_eq!((to - 14_400) % 24_000, 0, "a loop begins beside the beats: {jumps:?}");
    }

    // A better correction replaces the first one, and moves the loop.
    desk.mac(&["correct", "numbered", "--first", "0.35"]);
    desk.mac(&["write", "stick", "--test-folder"]);
    let moved = desk.play_stick("numbered");
    assert_eq!(moved.grid(), &owner(120.0, 0.35));
    assert_eq!(moved.jumps_back()[0].1, jumps[0].1 + 2_400);

    // Another name and another folder change nothing, and nothing is analysed or copied again.
    std::fs::create_dir(desk.at("music/New")).unwrap();
    std::fs::rename(desk.at("music/1.wav"), desk.at("music/New/other name.wav")).unwrap();
    let text = desk.mac(&["prepare"]);
    assert!(text.contains("0 new") && text.contains("0 songs analysed now"), "{text}");
    let text = desk.mac(&["write", "stick", "--test-folder"]);
    assert!(text.contains("Copied now: 0") && text.contains("There already: 2"), "{text}");
    let renamed = desk.play_stick("numbered");
    assert_eq!((renamed.grid(), renamed.hash()), (moved.grid(), moved.hash()));

    // The start of its number says the same as its name, and the options still win.
    let id = desk.on_stick("Numbered").id.to_string();
    assert_eq!(desk.play_stick(&id[..8]).hash(), moved.hash());
    let options = desk.play(&["--stick", "stick", "--bpm", "100", "--first", "0", "numbered"]);
    assert_eq!(options.grid(), &json!({"bpm": 100.0, "first": 0.0, "bar": false, "from": "options", "doubts": []}));
}

#[test]
fn what_a_player_said_counts_before_the_mac_has_seen_it() {
    let desk = Desk::new("two devices");
    desk.song("1.wav", "Numbered", &numbered(0));
    desk.mac(&["prepare", "music"]);
    desk.mac(&["correct", "numbered", "--bpm", "120", "--first", "0.3"]);
    desk.mac(&["write", "stick", "--test-folder"]);

    let ready = Ready::test_folder(&desk.at("stick")).unwrap();
    let mut player = Notebook::open(&desk.at("player")).unwrap();
    let (library, id) = (desk.library(), desk.on_stick("Numbered").id);
    let grid = What::Grid(Some(Grid { bpm: 120.0, first: 0.4, bar: true }));
    player.correct(&ready, &library, &[], id, grid, library.decoder).unwrap();
    let played = desk.play_stick("numbered");
    assert_eq!(played.grid(), &owner(120.0, 0.4));
    assert_eq!((played.jumps_back()[0].1 - 19_200) % 24_000, 0);

    // The Mac says something else without knowing of it. The player shows that the owner has to choose.
    desk.mac(&["correct", "numbered", "--first", "0.45"]);
    desk.mac(&["write", "stick", "--test-folder"]);
    let both = desk.play_stick("numbered");
    assert_eq!(both.grid()["doubts"], json!(["disagreement"]));
    assert!(both.text.contains("you haven't chosen yet"), "{}", both.text);
    desk.mac(&["choose", "numbered", "1"]);
    desk.mac(&["write", "stick", "--test-folder"]);
    assert_eq!(desk.play_stick("numbered").grid()["doubts"], json!([]));
}

#[test]
fn a_song_without_beats_plays_and_says_why() {
    let desk = Desk::new("no beats");
    desk.song("1.wav", "Numbered", &numbered(0));
    // Only looked for, and never analysed.
    desk.mac(&["scan", "music"]);
    desk.mac(&["correct", "numbered", "--key", "8A"]);
    desk.write_unfinished();
    let plays = |why: &str, words: &str| {
        let played = desk.play_stick("numbered");
        assert_eq!((played.grid(), &played.report["stick"]["why_no_grid"]), (&json!(null), &json!(why)));
        assert!(played.text.contains(words), "{}", played.text);
        // The whole track is heard from its start, and the loop does nothing.
        assert_eq!(played.heard.iter().flatten().next(), Some(&0));
        assert_eq!(played.jumps_back(), []);
    };
    plays("not_prepared", "The Mac hasn't looked for the beats of this song yet");
    desk.mac(&["prepare"]);
    desk.mac(&["write", "stick", "--test-folder"]);
    plays("none_found", "The Mac found no steady beat");
    desk.mac(&["correct", "numbered", "--no-beat"]);
    desk.mac(&["write", "stick", "--test-folder"]);
    plays("owner_says_none", "You said that this song has no steady beat");
}

/// The player finds the same beats as the Mac, because it is the same finder.
#[test]
fn a_song_that_was_never_analysed_gets_its_beats_from_the_player() {
    let desk = Desk::new("unprepared");
    desk.song("1.wav", "Clicks", &clicks(125.0));
    // Only looked for, and written with something else that is known about it.
    desk.mac(&["scan", "music"]);
    desk.mac(&["correct", "clicks", "--key", "8A"]);
    desk.write_unfinished();
    let before = desk.everything();
    let find = |more: &[&str]| desk.play(&[more, &["--beats", "find:1.2", "--stick", "stick", "clicks"]].concat());
    let played = find(&[]);
    assert_eq!(played.report["search"]["came_at"], json!(1.2), "{}", played.text);
    assert_eq!(played.report["stick"]["why_no_grid"], json!("not_prepared"));
    assert_eq!((&played.grid()["from"], &played.grid()["doubts"]), (&json!("player"), &json!(["bar"])));
    // Beats that the owner types count more.
    assert_eq!(find(&["--bpm", "100", "--first", "0"]).report["search"]["answer"], "known");
    assert_eq!(desk.everything(), before, "the player only reads the stick");

    desk.mac(&["prepare"]);
    desk.mac(&["write", "stick", "--test-folder"]);
    let mac = desk.on_stick("Clicks").found_grid.unwrap();
    let grid = |played: &Played| (played.grid()["bpm"].as_f64().unwrap(), played.grid()["first"].as_f64().unwrap());
    assert_eq!(grid(&played), (mac.bpm, mac.first));
    // Now the Mac has said it, and the same presses give the same sound.
    let prepared = find(&[]);
    assert_eq!((&prepared.report["search"]["answer"], &prepared.grid()["from"]), (&json!("known"), &json!("program")));
    assert_eq!(prepared.hash(), played.hash());
    desk.mac(&["correct", "clicks", "--no-beat"]);
    desk.mac(&["write", "stick", "--test-folder"]);
    let none = find(&[]);
    assert_eq!((&none.report["search"]["answer"], none.grid()), (&json!("left_out"), &json!(null)));
}

/// Two tracks that last as long are two WAV files of the same length. A name and a length don't say which one it is.
#[test]
fn another_track_of_the_same_length_never_gets_the_beats() {
    let desk = Desk::new("twins");
    desk.song("1.wav", "One", &numbered(0));
    desk.song("2.wav", "Two", &numbered(5_000_000));
    desk.mac(&["prepare", "music"]);
    desk.mac(&["correct", "one", "--bpm", "120", "--first", "0.3"]);
    desk.mac(&["correct", "two", "--bpm", "100", "--first", "0.1"]);
    desk.mac(&["write", "stick", "--test-folder"]);
    let [one, two] = ["One", "Two"].map(|title| desk.on_stick(title));
    assert_eq!(one.size, two.size, "the test needs files of the same length");
    let [file_one, file_two] = [&one, &two].map(|song| desk.at("stick").join(&song.place));
    let (good, other) = (std::fs::read(&file_one).unwrap(), std::fs::read(&file_two).unwrap());
    assert_eq!(desk.play_stick("one").grid(), &owner(120.0, 0.3));

    let refused = |played: &Played| {
        assert_eq!(played.grid(), &json!(null), "it got the beats of another track");
        let stick = &played.report["stick"];
        assert_eq!((&stick["file"], &stick["why_no_grid"]), (&json!("changed"), &json!("file_changed")));
        assert!(played.text.contains("isn't what the Mac wrote"), "{}", played.text);
        assert_eq!(played.jumps_back(), []);
    };
    std::fs::write(&file_one, &other).unwrap();
    let swapped = desk.play_stick("one");
    refused(&swapped);
    assert_eq!(swapped.heard.iter().flatten().next(), Some(&5_000_000), "the other track still plays");
    // One changed byte in the middle, a missing end, and one byte too many.
    let mut damaged = good.clone();
    damaged[good.len() / 2] ^= 1;
    let longer = [&good[..], &[0]].concat();
    for bytes in [&damaged[..], &good[..good.len() - 4_096], &longer] {
        std::fs::write(&file_one, bytes).unwrap();
        refused(&desk.play_stick("one"));
    }

    // The Mac brings the right file back, and its beats with it.
    std::fs::write(&file_one, &other).unwrap();
    desk.mac(&["write", "stick", "--test-folder", "--repair-files"]);
    assert_eq!(desk.play_stick("one").grid(), &owner(120.0, 0.3));
    assert_eq!(desk.play_stick("two").grid(), &owner(100.0, 0.1));
}

#[test]
fn the_player_only_reads_the_stick_and_finds_what_is_there() {
    let desk = Desk::new("reads");
    desk.song("1.wav", "Night One", &numbered(0));
    desk.song("2.wav", "Night Two", &clicks(125.0));
    desk.mac(&["prepare", "music"]);
    desk.mac(&["correct", "one", "--bpm", "120", "--first", "0.3"]);
    desk.mac(&["write", "stick", "--test-folder"]);
    let before = desk.everything();

    let (code, text) = desk.deck(&["find", "stick"]);
    assert!(code == 0 && text.contains("120.00*") && text.contains("125.00?") && text.contains("2 songs"), "{text}");
    let (code, text) = desk.deck(&["find", "stick", "NI", "tw"]);
    assert!(code == 0 && text.contains("Night Two") && !text.contains("Night One"), "{text}");
    let played = desk.play(&["--stick", "stick", "night", "one"]);
    let json = played.report.to_string();
    assert!(!json.contains("Night") && !json.contains(&desk.on_stick("Night One").id.to_string()[..8]), "{json}");

    for (words, says) in [
        (&["run", "--stick", "stick", "night"][..], "2 songs fit 'night'"),
        (&["run", "--stick", "stick", "morning"], "no song on the stick fits 'morning'"),
        (&["run", "--stick", "music", "night"], "no library on this stick"),
        (&["run", "--stick", "nowhere", "night"], "no stick at 'nowhere'"),
        (&["find", "nowhere"], "no stick at 'nowhere'"),
        (&["run", "--stick", "stick", "--save", "stick/DECKS/x.wav", "two"], "into the folder DECKS of the stick"),
        (
            &["run", "--stick", "stick", "--json", "stick/DECKS/../DECKS/WAVES/x", "two"],
            "into the folder DECKS of the stick",
        ),
    ] {
        let (code, text) = desk.deck(words);
        assert!(code == 2 && text.contains(says), "{words:?} ends with {code}: {text}");
    }
    assert_eq!(desk.everything(), before);
}
