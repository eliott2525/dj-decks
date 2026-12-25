//! Types the real command, as the owner does, with small files that are made here. The "stick" is a folder.

use decks_store::{Notebook, Ready};
use decks_types::{Grid, Key, What};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Place(PathBuf);

impl Place {
    /// An empty folder with `music` (three songs), `stick`, and a place for the library.
    fn new(name: &str) -> Place {
        let top = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&top);
        for folder in ["music/Techno/Peak", "music/House", "stick"] {
            std::fs::create_dir_all(top.join(folder)).unwrap();
        }
        let place = Place(top);
        place.song("music/Techno/Peak/1 one.wav", 120.0, 1, "One");
        place.song("music/Techno/Peak/2 two.wav", 125.0, 2, "Two");
        place.song("music/House/three.wav", 100.0, 3, "Three");
        std::fs::write(place.0.join("music/Best.m3u8"), "House/three.wav\nTechno/Peak/1 one.wav\nlost.wav\n").unwrap();
        place
    }

    /// Ten seconds with a click on each beat.
    fn song(&self, name: &str, bpm: f64, number: i16, title: &str) {
        let rate = 44_100.0;
        let beat = rate * 60.0 / bpm;
        let sound = (0..441_000).map(|frame| {
            let since = f64::from(frame) % beat;
            let click = (since / 40.0).sin() * 20_000.0 * (-since / 600.0).exp();
            click as i16 + number
        });
        let data: Vec<u8> = sound.flat_map(i16::to_le_bytes).collect();
        let name_tag = [title.as_bytes(), &vec![0; 2 - title.len() % 2]].concat();
        let info =
            [b"INFOINAM".as_slice(), &(name_tag.len() as u32).to_le_bytes(), &name_tag, b"IART\x04\0\0\0Test"].concat();
        let mut file = b"WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        file.extend(44_100_u32.to_le_bytes());
        file.extend(88_200_u32.to_le_bytes());
        file.extend(b"\x02\0\x10\0");
        for (name, part) in [(b"LIST", &info), (b"data", &data)] {
            file.extend(name);
            file.extend((part.len() as u32).to_le_bytes());
            file.extend(part);
        }
        let whole = [b"RIFF".as_slice(), &(file.len() as u32).to_le_bytes(), &file].concat();
        std::fs::write(self.0.join(name), whole).unwrap();
    }

    /// Types a command. Gives how it ended, and what it said.
    fn run(&self, words: &[&str]) -> (i32, String) {
        let done = Command::new(env!("CARGO_BIN_EXE_decks-library"))
            .args(words)
            .current_dir(&self.0)
            .env("DECKS_LIBRARY", self.0.join("library"))
            .env_remove("DECKS_MODEL")
            .output()
            .unwrap();
        let text = [done.stdout, done.stderr].map(|text| String::from_utf8(text).unwrap()).concat();
        (done.status.code().unwrap(), text)
    }

    /// The command ends well.
    #[track_caller]
    fn good(&self, words: &[&str]) -> String {
        let (code, text) = self.run(words);
        assert_eq!(code, 0, "{words:?}: {text}");
        text
    }

    #[track_caller]
    fn bad(&self, words: &[&str]) -> String {
        let (code, text) = self.run(words);
        assert_eq!(code, 1, "{words:?}: {text}");
        text
    }

    /// Everything in a folder.
    fn all(&self, folder: &str) -> Vec<(PathBuf, Vec<u8>)> {
        let (mut all, mut open) = (Vec::new(), vec![self.0.join(folder)]);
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

#[track_caller]
fn has(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "\"{part}\" isn't in:\n{text}");
    }
}

#[test]
fn from_a_folder_to_the_stick_and_back() {
    let place = Place::new("day");
    let music = place.all("music");
    assert!(place.bad(&["list"]).contains("no library"));
    assert!(!place.0.join("library").exists(), "a command that only looks makes no library");

    let text = place.good(&["prepare", "music"]);
    has(
        &text,
        &["3 new", "1 line in M3U files lead to no song", "lost.wav", "3 songs analysed now", "AI model isn't there"],
    );
    has(&place.good(&["prepare"]), &["0 new", "0 songs analysed now"]);
    has(&place.good(&["playlists"]), &["2  Best", "1  House", "2  Techno / Peak"]);
    has(&place.good(&["list"]), &["120.0", "Test - One", "125.0", "Test - Two", "Test - Three", "3 songs"]);
    has(&place.good(&["list", "tw", "te"]), &["Test - Two", "1 song"]);
    assert!(!place.good(&["list", "--bpm", "119-121"]).contains("Two"));
    let best = place.good(&["list", "--playlist", "best"]);
    assert!(best.find("Three") < best.find("One"), "in the order of the playlist: {best}");
    has(&place.good(&["list", "--check"]), &["the first beat of the bar isn't known"]);

    // The owner's word, which a new analysis never takes away.
    has(&place.good(&["correct", "one", "--first", "0.5", "--key", "8A"]), &["a bar begins at 0.500 s", "8A (Am)"]);
    place.good(&["prepare", "--all", "--again"]);
    has(&place.good(&["show", "music/Techno/Peak/1 one.wav"]), &["0.500 s", "your word", "on this Mac"]);
    assert!(place.bad(&["correct", "test", "--half"]).contains("3 songs fit"));

    // The stick, and a player that corrects something.
    assert!(place.bad(&["write", "stick"]).contains("stick"), "a folder is refused without --test-folder");
    assert_eq!(place.all("stick"), []);
    has(&place.good(&["write", "stick", "--test-folder"]), &["3 songs and 3 playlists", "everything is there"]);
    has(&place.good(&["check", "stick", "--deep"]), &["exactly what was written"]);
    has(&place.good(&["find", "stick", "one", "--goes-with", "9A"]), &["8A*", "Test - One"]);
    let ready = Ready::test_folder(&place.0.join("stick")).unwrap();
    let mut player = Notebook::open(&place.0.join("player")).unwrap();
    let on_stick = decks_store::read(ready.top()).unwrap().library;
    let two = on_stick.songs.iter().find(|song| song.title == "Two").unwrap().id;
    let grid = What::Grid(Some(Grid { bpm: 62.5, first: 0.25, bar: true }));
    player.correct(&ready, &on_stick, &[], two, grid, on_stick.decoder).unwrap();
    has(&place.good(&["find", "stick", "two"]), &["62.50*"]);

    // The Mac said something else about the same song in the meantime.
    place.good(&["correct", "two", "--double"]);
    has(&place.good(&["fetch", "stick"]), &["1 new correction", "62.50 BPM", "decks-library disagreements"]);
    let text = place.good(&["disagreements"]);
    has(&text, &["Test - Two", "from this Mac", "from another device", "62.50 BPM", "250.00 BPM"]);
    let nr = if text.contains("1  62.50") { "1" } else { "2" };
    has(&place.good(&["choose", "two", nr]), &["From now on: 62.50 BPM"]);
    has(&place.good(&["disagreements"]), &["none"]);
    place.good(&["write", "stick", "--test-folder"]);
    let on_stick = decks_store::read(ready.top()).unwrap().library;
    let notes = decks_store::corrections::read(ready.top()).unwrap().all;
    let shown = on_stick.shown(&notes);
    let at = on_stick.songs.iter().position(|song| song.id == two).unwrap();
    assert_eq!((shown[at].grid.unwrap().bpm, shown[at].grid_disagrees), (62.5, false));

    assert_eq!(place.all("music"), music, "the music of the owner is only read");
}

#[test]
fn most_songs_never_leave_the_stick_by_accident() {
    let place = Place::new("unplugged");
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    let before = place.all("stick");
    // As if the disk with most of the music wasn't connected.
    std::fs::rename(place.0.join("music/Techno"), place.0.join("Techno")).unwrap();
    has(&place.good(&["scan"]), &["2 gone"]);
    has(&place.bad(&["write", "stick", "--test-folder"]), &["2 of the 3 songs", "--remove-songs"]);
    assert_eq!(place.all("stick"), before);
    has(&place.good(&["write", "stick", "--test-folder", "--remove-songs"]), &["1 song and"]);
    // Everything that was found and said is still there.
    std::fs::rename(place.0.join("Techno"), place.0.join("music/Techno")).unwrap();
    has(&place.good(&["prepare"]), &["0 songs analysed now"]);
    // The older libraries on the stick still named their music, so it never went away.
    has(&place.good(&["write", "stick", "--test-folder"]), &["3 songs and", "Copied now: 0", "There already: 3"]);
}

#[test]
fn a_damaged_file_on_the_stick_is_written_again() {
    let place = Place::new("damaged");
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    let (file, mut bytes) = place.all("stick/DECKS/MUSIC").remove(0);
    bytes[5000] ^= 1;
    std::fs::write(&file, &bytes).unwrap();
    place.good(&["check", "stick"]);
    has(&place.bad(&["check", "stick", "--deep"]), &["It is damaged", "--repair-files"]);
    has(&place.good(&["write", "stick", "--test-folder", "--repair-files"]), &["Copied now: 1"]);
    place.good(&["check", "stick", "--deep"]);
}

/// Rule S10a: all or nothing, except when the owner asks for the parts.
#[test]
fn a_stopped_copy_leaves_the_stick_as_it_was() {
    let place = Place::new("all or nothing");
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    let on_stick = || decks_store::read(&place.0.join("stick")).unwrap().library;
    let before = on_stick();
    place.good(&["correct", "one", "--bpm", "130"]);
    // Large enough that nobody can copy all of them before the stop.
    for number in 0..12 {
        let name = format!("music/House/{number}.wav");
        place.song(&name, 110.0, 10 + number, "Large");
        let mut file = std::fs::read(place.0.join(&name)).unwrap();
        file.extend(b"junk");
        file.extend((20_u32 << 20).to_le_bytes());
        file.resize(file.len() + (20 << 20), 0);
        let size = file.len() as u32 - 8;
        file[4..8].copy_from_slice(&size.to_le_bytes());
        std::fs::write(place.0.join(&name), file).unwrap();
    }
    place.good(&["prepare"]);
    let stop = |more: &[&str]| {
        let inside = |folder: &Path| std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path());
        let music = || inside(&place.0.join("stick/DECKS/MUSIC")).flat_map(|part| inside(&part)).count();
        let enough = music() + 2;
        let child = Command::new(env!("CARGO_BIN_EXE_decks-library"))
            .args(["write", "stick", "--test-folder", "--library", "library"])
            .args(more)
            .current_dir(&place.0)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        while music() < enough {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(Command::new("kill").args(["-INT", &child.id().to_string()]).status().unwrap().success());
        let done = child.wait_with_output().unwrap();
        assert_eq!(done.status.code(), Some(130));
        String::from_utf8(done.stdout).unwrap()
    };
    has(&stop(&[]), &["it still finds what was on the stick before", "--in-parts"]);
    assert_eq!(on_stick(), before);
    // Asked for it, the player gets what is there.
    has(&stop(&["--in-parts"]), &["Stopped. What is on the stick is complete and can be used."]);
    let parts = on_stick();
    assert!((4..15).contains(&parts.songs.len()) && !parts.corrections.is_empty(), "{} songs", parts.songs.len());
    let rest = place.good(&["write", "stick", "--test-folder"]);
    has(&rest, &["On the stick: 15 songs", "everything is there"]);
    assert!(!rest.contains("Copied now: 12"), "what was copied before a stop counts: {rest}");
}

/// Rule N4: the owner hears of a damaged correction once, before it is cleared away.
#[test]
fn damaged_corrections_are_told_once() {
    let place = Place::new("damaged words");
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    let ready = Ready::test_folder(&place.0.join("stick")).unwrap();
    let mut player = Notebook::open(&place.0.join("player")).unwrap();
    let library = decks_store::read(ready.top()).unwrap().library;
    player.correct(&ready, &library, &[], library.songs[0].id, What::Key(None), library.decoder).unwrap();
    for (file, bytes) in place.all("stick/DECKS") {
        if file.extension().is_some_and(|ending| ["C1", "C2", "C3"].iter().any(|one| ending == *one)) {
            std::fs::write(file, vec![7; bytes.len()]).unwrap();
        }
    }
    has(&place.bad(&["fetch", "stick"]), &["1 damaged correction"]);
    has(&place.good(&["write", "stick", "--test-folder"]), &["1 damaged correction", "everything is there"]);
    assert!(!place.good(&["fetch", "stick"]).contains("damaged"));
}

#[test]
fn a_lost_library_is_never_replaced_in_silence() {
    let place = Place::new("lost");
    place.good(&["prepare", "music"]);
    place.good(&["correct", "one", "--key", "3B"]);
    let day = place.good(&["backups"]).trim().to_string();
    std::fs::remove_file(place.0.join("library/library.sqlite")).unwrap();
    for command in [&["list"][..], &["prepare", "music"], &["fetch", "stick"]] {
        has(&place.bad(command), &["is gone", &format!("restore {day}")]);
    }
    assert!(place.bad(&["restore", "1999-01-01"]).contains("no backup from that day"));
    place.good(&["restore", &day]);
    place.good(&["prepare", "music"]);
    has(&place.good(&["list"]), &["3 songs"]);
}

#[test]
fn wrong_words_change_nothing() {
    let place = Place::new("wrong");
    has(&place.good(&["help"]), &["prepare", "write STICK", "--library FOLDER"]);
    assert_eq!(place.good(&[]), place.good(&["list", "--help"]));
    for wrong in [
        &["prepare"][..],
        &["prepare", "nothing-here"],
        &["dance"],
        &["list", "--deep"],
        &["prepare", "music", "--threads", "0"],
        &["prepare", "music", "--model", "none.onnx"],
        &["write"],
        &["write", "a", "b"],
        &["check", "no-stick"],
        &["restore"],
    ] {
        place.bad(wrong);
    }
    place.good(&["prepare", "music"]);
    let key = Key::parse("8A").unwrap().to_string();
    for wrong in [&["correct", "one"][..], &["correct", "one", "--key", "20A"], &["choose", "one", "1"], &["show", "x"]]
    {
        place.bad(wrong);
    }
    assert!(!place.good(&["show", "one"]).contains(&format!("({key})   (your")));
}

#[test]
fn ctrl_c_stops_well_and_the_next_run_goes_on() {
    let place = Place::new("ctrl-c");
    for number in 0..40 {
        place.song(&format!("music/House/{number}.wav"), 100.0, 10 + number, "Many");
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_decks-library"))
        .args(["prepare", "music", "--threads", "1", "--library", "library"])
        .current_dir(&place.0)
        .env_remove("DECKS_MODEL")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Some songs are complete, and most are not.
    let library = place.0.join("library/library.sqlite");
    let begun = || {
        let status = place.run(&["status"]).1;
        status.contains("43 songs") && !status.contains("Complete: 0")
    };
    while !library.exists() || !begun() {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(Command::new("kill").args(["-INT", &child.id().to_string()]).status().unwrap().success());
    assert_eq!(child.wait().unwrap().code(), Some(130));
    let mut text = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take().unwrap(), &mut text).unwrap();
    has(&text, &["43 new", "Stopped. Everything that was finished is saved"]);
    has(&place.good(&["status"]), &["Still to do:"]);
    let rest = place.good(&["prepare"]);
    has(&rest, &["0 new", "songs analysed now"]);
    assert!(!rest.contains("43 songs analysed now"), "nothing is done twice: {rest}");
    has(&place.good(&["status"]), &["Complete: 43"]);
}
