//! Faults that an attacker found, and that are repaired. Each test failed before. The words above it say what was wrong,
//! and which rule or promise that broke.

use decks_store::{Notebook, Ready};
use decks_types::{Grid, What};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct Place(PathBuf);

impl Place {
    /// An empty folder with `music` (three songs), `stick`, and a place for the library.
    fn new(name: &str) -> Place {
        let top = Path::new(env!("CARGO_TARGET_TMPDIR")).join("attack").join(name);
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

    /// How a command ended by itself within so many seconds, and what it said. It gets 3 GB of memory at most, also of the
    /// kind that is only reserved, so that a fault can't take the memory of the computer.
    #[track_caller]
    fn within(&self, words: &[&str], seconds: u64) -> (i32, String) {
        let said = self.0.join("said.txt");
        let file = std::fs::File::create(&said).unwrap();
        let mut child = Command::new("sh")
            .args(["-c", "ulimit -v 3000000; exec \"$0\" \"$@\"", env!("CARGO_BIN_EXE_decks-library")])
            .args(words)
            .current_dir(&self.0)
            .env("DECKS_LIBRARY", self.0.join("library"))
            .env_remove("DECKS_MODEL")
            .stdout(file.try_clone().unwrap())
            .stderr(file)
            .spawn()
            .unwrap();
        let start = Instant::now();
        let ended = loop {
            if let Some(ended) = child.try_wait().unwrap() {
                break Some(ended);
            }
            if start.elapsed() > Duration::from_secs(seconds) {
                child.kill().unwrap();
                child.wait().unwrap();
                break None;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let text = std::fs::read_to_string(said).unwrap();
        let ended = ended.unwrap_or_else(|| panic!("{words:?} was still busy after {seconds} s: {text}"));
        // No number: a signal ended it, for example because there was no memory.
        (ended.code().unwrap_or_else(|| panic!("{words:?} died, {ended}: {text}")), text)
    }

    /// A player says something about the song with this title.
    fn player_says(&self, title: &str, bpm: f64, other_decoder: bool) {
        let ready = Ready::test_folder(&self.0.join("stick")).unwrap();
        let mut player = Notebook::open(&self.0.join("player")).unwrap();
        let on_stick = decks_store::read(ready.top()).unwrap().library;
        let id = on_stick.songs.iter().find(|song| song.title == title).unwrap().id;
        let grid = What::Grid(Some(Grid { bpm, first: 0.25, bar: true }));
        player.correct(&ready, &on_stick, &[], id, grid, on_stick.decoder + u32::from(other_decoder)).unwrap();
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

/// A library file with 0 bytes counts as a new library, so every correction vanishes without a word, although there is a
/// backup. `prepare` then goes on with it. Breaks "With backups and no library, something went wrong. A new library would
/// hide that" (`lost` in main.rs only asks whether the file exists), and C4.
#[test]
fn an_empty_library_file_is_no_new_library() {
    let place = Place::new("empty-file");
    place.good(&["prepare", "music"]);
    place.good(&["correct", "one", "--bpm", "121"]);
    std::fs::write(place.0.join("library/library.sqlite"), b"").unwrap();
    has(&place.bad(&["list"]), &["restore"]);
}

/// A library that was copied to a second Mac keeps the number of the first one. Both then use the same stamps, and a
/// later correction of one Mac replaces one of the other that it never saw. No disagreement is shown on either. Breaks
/// C5 (never a stamp twice), C6 and C7 (nothing is ever chosen in silence).
#[test]
fn two_macs_with_a_copied_library_dont_swallow_a_correction() {
    let place = Place::new("copied");
    place.good(&["prepare", "music"]);
    std::fs::create_dir(place.0.join("second")).unwrap();
    for name in ["library.sqlite", "waves.sqlite"] {
        std::fs::copy(place.0.join("library").join(name), place.0.join("second").join(name)).unwrap();
    }
    place.good(&["correct", "one", "--bpm", "130", "--library", "second"]);
    place.good(&["correct", "one", "--bpm", "121"]);
    place.good(&["correct", "one", "--first", "0.3"]);
    place.good(&["write", "stick", "--test-folder"]);
    place.good(&["write", "stick", "--test-folder", "--library", "second"]);
    place.good(&["fetch", "stick", "--test-folder"]);
    has(&place.good(&["disagreements"]), &["130.00 BPM", "121.00 BPM"]);
}

/// A FLAC that gets an old ID3 or APE tag at its end becomes another song, and the end of its sound is left out. So the
/// correction stays with a song that is gone, and only `show` hints at it. Breaks I1: "New tags [...] don't change it". An MP3,
/// AAC, WAV and AIFF pass the same try.
#[test]
fn a_tag_at_the_end_of_a_flac_keeps_the_correction() {
    let place = Place::new("flac");
    let flac = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine/decode/tests/files/flac_s16.flac");
    let bytes = std::fs::read(flac).unwrap();
    let file = place.0.join("music/House/song.flac");
    std::fs::write(&file, &bytes).unwrap();
    place.good(&["prepare", "music"]);
    place.good(&["correct", "music/House/song.flac", "--bpm", "121", "--first", "0"]);
    std::fs::write(&file, [&bytes[..], b"TAG", &[0; 125]].concat()).unwrap();
    place.good(&["prepare"]);
    has(&place.good(&["show", "music/House/song.flac"]), &["121.00 BPM"]);
}

/// The numbers of two songs can begin with four signs that are also a title. `correct 1999 --key 3B` then corrects a
/// song that isn't called 1999, in silence. With 50,000 songs, every second title of this kind (1999, 2020, Cafe, Dead)
/// hits another song. Breaks "words that fit only one song" in the help.
#[test]
fn a_title_that_looks_like_a_number_never_corrects_another_song() {
    let place = Place::new("title");
    place.good(&["prepare", "music"]);
    let list = place.good(&["list", "two"]);
    place.song("music/House/title.wav", 118.0, 21, &list[..4]);
    place.good(&["prepare", "music"]);
    let (code, text) = place.run(&["correct", &list[..4], "--key", "3B"]);
    assert!(code == 1, "two songs fit, and this one was corrected: {text}");
}

/// `--right beats` on a song that isn't analysed yet writes down "no steady beat" as the owner's word, and `--right key`
/// writes "no key". The analysis that comes later is never shown. What was shown was "not analysed yet". Breaks "what is
/// shown is right" in the help.
#[test]
fn right_says_nothing_about_a_song_that_isnt_analysed() {
    let place = Place::new("right");
    place.good(&["scan", "music"]);
    has(&place.good(&["show", "one"]), &["not analysed yet"]);
    let (code, _) = place.run(&["correct", "one", "--right", "beats"]);
    place.good(&["prepare"]);
    let text = place.good(&["show", "one"]);
    assert!(code == 1 && text.contains("120.00 BPM"), "{text}");
}

/// A folder on a disk that isn't connected: `prepare` says that nobody looked in it, and marks all its songs as gone all
/// the same. Then `write` takes up to half of the songs off the stick, names none of them, says that everything is there
/// and ends with 0. The two crates disagree: "Its songs stay as they were" (cli/src/prepare.rs) and "In other folders,
/// we only look whether it is still there" (home/src/scan.rs).
#[test]
fn songs_of_an_unplugged_disk_dont_leave_the_stick_in_silence() {
    let place = Place::new("half");
    place.song("music/House/four.wav", 99.0, 44, "Four");
    place.good(&["prepare", "music/House", "music/Techno"]);
    place.good(&["write", "stick", "--test-folder"]);
    std::fs::rename(place.0.join("music/House"), place.0.join("unplugged")).unwrap();
    has(&place.bad(&["prepare"]), &["isn't there now"]);
    let (_, text) = place.run(&["write", "stick", "--test-folder"]);
    assert!(text.contains("Three") || text.contains("taken away,"), "2 of 4 songs left the stick: {text}");
}

/// After `restore`, the folders that were added since the backup are forgotten. The text says "Now type: decks-library
/// prepare", and that doesn't bring their songs back, nor says anything. The next `write` takes them off the stick.
/// Breaks the promise at `Home::restore`: "Songs and answers that came after the backup are found again".
#[test]
fn restore_doesnt_forget_a_folder_in_silence() {
    let place = Place::new("restore-folder");
    place.good(&["prepare", "music/Techno"]);
    place.good(&["prepare", "music/House"]);
    let day = place.good(&["backups"]).trim().to_string();
    let mut said = place.good(&["restore", &day]);
    said += &place.good(&["prepare"]);
    assert!(place.good(&["list"]).contains("Three") || said.contains("House"), "House is forgotten: {said}");
}

/// A correction that can't be read any more in the present library is lost at `restore`, and nobody says so: neither how
/// many, nor that there was one at all. Breaks "nobody may lose it in silence" (home/src/corrections.rs), and what N4
/// asks for on a stick.
#[test]
fn restore_says_how_many_corrections_are_lost() {
    let place = Place::new("restore-lost");
    place.good(&["prepare", "music"]);
    place.good(&["correct", "one", "--bpm", "121.37"]);
    let file = place.0.join("library/library.sqlite");
    let mut bytes = std::fs::read(&file).unwrap();
    let at = bytes.windows(8).position(|eight| eight == 121.37_f64.to_be_bytes()).unwrap();
    bytes[at + 7] ^= 1;
    std::fs::write(&file, bytes).unwrap();
    has(&place.bad(&["list"]), &["damaged"]);
    let day = place.good(&["backups"]).trim().to_string();
    let (_, text) = place.run(&["restore", &day]);
    assert!(!place.good(&["show", "one"]).contains("121.37"));
    assert!(text.contains("1 correction"), "it is lost, and this is all that was said: {text}");
}

/// A grid from a player with another decoder is shown with a warning. `choose` writes the same first beat again
/// with the number of our decoder, so the warning is gone, and the beats can be off. Breaks C8.
#[test]
fn a_grid_of_another_decoder_keeps_its_warning() {
    let place = Place::new("decoder");
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    place.player_says("Two", 62.5, true);
    place.good(&["correct", "two", "--key", "8A"]);
    place.good(&["correct", "two", "--bpm", "125.5"]);
    place.good(&["fetch", "stick", "--test-folder"]);
    let text = place.good(&["disagreements"]);
    let nr = if text.contains("1  62.50") { "1" } else { "2" };
    let text = place.good(&["choose", "two", nr]);
    has(&text, &["62.50 BPM, a bar begins at 0.250 s", "older version"]);
}

/// The same with `--half`, which never touches the first beat.
#[test]
fn half_keeps_the_warning_about_another_decoder() {
    let place = Place::new("decoder-half");
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    place.player_says("Two", 250.0, true);
    place.good(&["fetch", "stick", "--test-folder"]);
    has(&place.good(&["show", "two"]), &["older version"]);
    has(&place.good(&["correct", "two", "--half"]), &["125.00 BPM, a bar begins at 0.250 s", "older version"]);
}

/// When all files of one player are damaged, they are never cleared, because `write_stick` only clears devices with a
/// correction that can be read. So each `write` from then on fails with "The stick didn't keep everything that was
/// written on it" and tells the owner to buy another stick. `--repair-files` doesn't help. Breaks N4.
#[test]
fn a_damaged_correction_doesnt_make_a_good_stick_bad_for_ever() {
    let place = Place::new("damaged-notes");
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    place.player_says("Two", 62.5, false);
    for (file, bytes) in place.all("stick/DECKS") {
        if file.extension().is_some_and(|ending| ending.to_string_lossy().starts_with('C')) {
            std::fs::write(file, vec![0x55; bytes.len()]).unwrap();
        }
    }
    let (_, first) = place.run(&["write", "stick", "--test-folder"]);
    has(&first, &["1 damaged correction"]);
    place.run(&["write", "stick", "--test-folder", "--repair-files"]);
    let (code, text) = place.run(&["write", "stick", "--test-folder", "--repair-files"]);
    assert_eq!(code, 0, "the third time: {text}");
}

/// The waveforms are gone from the stick, and `check` says "Everything is there". It counts them in `without_wave`, and
/// nobody looks at that. Breaks S7 and the help: "says whether everything is there".
#[test]
fn check_sees_that_waveforms_are_missing() {
    let place = Place::new("waves");
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    std::fs::remove_dir_all(place.0.join("stick/DECKS/WAVES")).unwrap();
    let (_, text) = place.run(&["check", "stick", "--test-folder", "--deep"]);
    assert!(text.contains("wave"), "{text}");
}

/// After `scan`, or a `prepare` that was stopped, `write` puts songs without beats, key and waveform on the stick, and
/// says that everything is there. `list --check` shows 0 songs too. The owner hears it on stage.
#[test]
fn write_says_that_songs_arent_analysed() {
    let place = Place::new("not-analysed");
    place.good(&["scan", "music"]);
    let (_, text) = place.run(&["write", "stick", "--test-folder"]);
    assert!(text.contains("analysed"), "{text}");
}

/// Music whose name begins with a dot, such as "...Baby One More Time.mp3" or a folder "...And Justice", is left out by
/// `prepare` without a word. Only `._` names are the hidden ones of a Mac.
#[test]
fn a_name_that_begins_with_dots_is_not_left_out_in_silence() {
    let place = Place::new("dots");
    place.song("music/House/...Baby.wav", 110.0, 7, "Baby");
    let text = place.good(&["prepare", "music"]);
    assert!(place.good(&["list"]).contains("Baby") || text.contains("...Baby"), "{text}");
}

/// A folder of music that is a link, for example to another disk, is left out by `prepare` without a word. Not to follow
/// it is right (it could lead in a circle), but the owner has to hear it.
#[test]
fn a_link_to_a_folder_is_not_left_out_in_silence() {
    let place = Place::new("link");
    std::fs::create_dir(place.0.join("disk")).unwrap();
    place.song("disk/linked.wav", 117.0, 10, "Linked");
    std::os::unix::fs::symlink("../disk", place.0.join("music/Disk")).unwrap();
    let text = place.good(&["prepare", "music"]);
    assert!(place.good(&["list"]).contains("Linked") || text.contains("music/Disk"), "{text}");
}

/// A stick that also holds the owner's own music: `prepare STICK` takes the copies in DECKS for his music. Each of up to
/// 256 folders becomes a playlist like "DECKS / MUSIC / 3F", also on the stick, and a song that he deleted stays.
#[test]
fn our_own_folder_on_a_stick_is_no_music_of_the_owner() {
    let place = Place::new("own-stick");
    place.good(&["prepare", "music"]);
    place.good(&["write", "music", "--test-folder"]);
    place.good(&["prepare"]);
    let text = place.good(&["playlists"]);
    assert!(!text.contains("DECKS"), "{text}");
}

/// A folder was renamed and added with its new name. The M3U files of the old name stay for ever, so each playlist is
/// there twice, and the old one has the good name. Breaks P1: "An M3U file that is gone takes its playlist with it".
#[test]
fn a_renamed_folder_has_no_playlist_twice() {
    let place = Place::new("renamed");
    place.good(&["prepare", "music"]);
    std::fs::rename(place.0.join("music"), place.0.join("tunes")).unwrap();
    place.good(&["prepare", "tunes"]);
    let text = place.good(&["playlists"]);
    assert!(!text.contains("Best (2)"), "{text}");
}

/// A first beat long after the end of the song is taken, also 1e300, where a number has no beats any more. Breaks C9.
#[test]
fn a_beat_after_the_end_of_the_song_is_refused() {
    let place = Place::new("late");
    place.good(&["prepare", "music"]);
    place.bad(&["correct", "two", "--first", "1e300"]);
}

/// Four wrong bytes in a WAV, its sample rate, kept `prepare` busy for minutes and with gigabytes of memory, because the
/// waveform looks 0.05 s ahead. Ctrl-C didn't end it either. With 4,000,000,000 it took about 8 GB. Breaks A6, and A3: all
/// others go on.
#[test]
fn a_wrong_sample_rate_is_a_damaged_file_and_the_others_go_on() {
    let place = Place::new("rate");
    let good = std::fs::read(place.0.join("music/House/three.wav")).unwrap();
    let at = good.windows(4).position(|four| four == b"fmt ").unwrap() + 12;
    for rate in [1_u32, 3_999, 768_001, 500_000_000, 4_000_000_000] {
        let mut bytes = good.clone();
        bytes[at..at + 4].copy_from_slice(&rate.to_le_bytes());
        std::fs::write(place.0.join(format!("music/House/rate {rate}.wav")), bytes).unwrap();
    }
    let (code, text) = place.within(&["prepare", "music", "--threads", "2"], 30);
    assert_eq!(code, 0, "{text}");
    has(&text, &["3 new", "3 songs analysed now", "5 files left out"]);
    for rate in ["1", "3999", "768001", "500000000", "4000000000"] {
        has(
            &text,
            &[&format!("rate {rate}.wav: This file is damaged: it says that it has {rate} samples in a second.")],
        );
    }
    has(&place.good(&["list"]), &["One", "Two", "Three", "3 songs"]);
    has(&place.good(&["status"]), &["Complete: 3"]);
}

/// Something with the name of music that is no file, such as a pipe: `scan` waited for it for ever, and the first Ctrl-C
/// did nothing.
#[test]
fn a_pipe_with_the_name_of_music_doesnt_hang() {
    let place = Place::new("pipe");
    assert!(Command::new("mkfifo").arg(place.0.join("music/x.mp3")).status().unwrap().success());
    let (code, text) = place.within(&["scan", "music"], 20);
    assert_eq!(code, 0, "{text}");
    has(&text, &["3 new", "x.mp3: This is no file"]);
}

/// `find STICK --playlist` gives the songs by artist, and `list --playlist` in the order of the playlist. Breaks "with
/// the same options as list" in the help. (`--all` is refused, and small letters in the name don't count as the same.)
#[test]
fn find_keeps_the_order_of_a_playlist() {
    let place = Place::new("order");
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    let of = |text: String| text.find("Three") < text.find("One");
    assert!(of(place.good(&["list", "--playlist", "Best"])));
    assert!(of(place.good(&["find", "stick", "--test-folder", "--playlist", "Best"])));
}

/// A file that stops too early and that the owner corrected is in `list --check`, and not in `find STICK --check`.
/// Breaks "Only the songs that you should look at" and "with the same options as list".
#[test]
fn find_check_shows_a_cut_file() {
    let place = Place::new("cut");
    let bytes = std::fs::read(place.0.join("music/House/three.wav")).unwrap();
    std::fs::write(place.0.join("music/House/three.wav"), &bytes[..600_000]).unwrap();
    place.good(&["prepare", "music"]);
    place.good(&["correct", "three", "--bpm", "100", "--first", "0"]);
    has(&place.good(&["list", "--check"]), &["Three", "stops too early"]);
    place.good(&["write", "stick", "--test-folder"]);
    has(&place.good(&["find", "stick", "--test-folder", "--check"]), &["Three"]);
}

/// The owner replaced a file with a better one of the same name. Every `correct TITLE` now says that two songs fit, and
/// the list of both doesn't say which file is gone. The wrong choice gives the correction to a song that isn't there.
#[test]
fn a_song_that_is_gone_says_so_when_two_fit() {
    let place = Place::new("replaced");
    place.good(&["prepare", "music"]);
    place.song("music/House/three.wav", 100.0, 33, "Three");
    place.good(&["prepare"]);
    let (code, text) = place.run(&["correct", "three", "--key", "8A"]);
    assert!(code == 0 || text.contains("gone"), "{text}");
}

/// Another Mac wrote this stick since then, with other songs. `check` on the first Mac says "Everything is there" and
/// nothing about it. S7 compares the number with the one that this Mac wrote last, and only a smaller one is told.
#[test]
fn check_says_that_another_mac_wrote_the_stick() {
    let place = Place::new("other-mac");
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    place.good(&["prepare", "music/Techno", "--library", "second"]);
    place.good(&["write", "stick", "--test-folder", "--library", "second"]);
    let (_, text) = place.run(&["check", "stick", "--test-folder"]);
    has(&text, &["2 songs"]);
    assert!(text.contains("Mac"), "{text}");
}

/// When nobody reads the answer any more (`write STICK | head -1`, a closed window), the first line that can't be
/// written ends the program with 0, also before anything was written on the stick.
#[test]
fn write_without_a_reader_doesnt_end_well_with_nothing_written() {
    let place = Place::new("no-reader");
    place.good(&["prepare", "music"]);
    let mut child = Command::new(env!("CARGO_BIN_EXE_decks-library"))
        .args(["write", "stick", "--test-folder"])
        .current_dir(&place.0)
        .env("DECKS_LIBRARY", place.0.join("library"))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let ended = child.wait().unwrap();
    assert!(!ended.success() || place.0.join("stick/DECKS").exists(), "it ended well, and the stick is empty");
}

/// Nobody can read which songs are on the stick, and a disk with music isn't connected. So nobody would notice that its
/// songs leave the stick.
#[test]
fn a_damaged_stick_and_an_unplugged_disk_stop_the_writing() {
    let place = Place::new("damaged-and-unplugged");
    place.good(&["prepare", "music/House", "music/Techno"]);
    place.good(&["write", "stick", "--test-folder"]);
    for (file, bytes) in place.all("stick/DECKS") {
        if file.file_name().unwrap().to_string_lossy().starts_with("LIBRARY.") {
            std::fs::write(file, vec![0x55; bytes.len()]).unwrap();
        }
    }
    std::fs::rename(place.0.join("music/House"), place.0.join("unplugged")).unwrap();
    let before = place.all("stick");
    has(&place.bad(&["write", "stick", "--test-folder"]), &["Connect its disk first", "Nothing was written"]);
    assert_eq!(place.all("stick"), before);
    std::fs::rename(place.0.join("unplugged"), place.0.join("music/House")).unwrap();
    has(&place.good(&["write", "stick", "--test-folder"]), &["3 songs and", "everything is there"]);
}

/// A playlist can be typed with small letters in each command.
#[test]
fn a_playlist_has_the_same_name_everywhere() {
    let place = Place::new("small-letters");
    place.good(&["prepare", "music"]);
    has(&place.good(&["write", "stick", "--test-folder", "--playlist", "best"]), &["2 songs and 1 playlist"]);
    has(&place.good(&["find", "stick", "--test-folder", "--playlist", "BEST", "--all"]), &["One", "Three", "2 songs"]);
    place.bad(&["write", "stick", "--test-folder", "--playlist", "worst"]);
}

/// Somebody goes back to an older library by hand: `cp safe.sqlite library/library.sqlite`. `cp` writes into the file that
/// is there, so its place on the disk and its time of birth stay, and `claim` sees no copy. The Mac uses its old stamps
/// again, and a correction that is on a stick is replaced by one that never saw it. `disagreements` says "none". Breaks
/// C5 ("a Mac that goes back to a backup, and a copy of a library take a new number") and C7.
#[test]
fn an_older_library_copied_over_the_present_one_takes_a_new_number() {
    let place = Place::new("in-place");
    place.good(&["prepare", "music"]);
    let library = place.0.join("library/library.sqlite");
    std::fs::copy(&library, place.0.join("safe.sqlite")).unwrap();
    place.good(&["correct", "one", "--bpm", "130"]);
    place.good(&["write", "stick", "--test-folder"]);
    std::fs::copy(place.0.join("safe.sqlite"), &library).unwrap();
    place.good(&["correct", "one", "--bpm", "121"]);
    place.good(&["correct", "one", "--first", "0.3"]);
    has(&place.good(&["fetch", "stick", "--test-folder"]), &["130.00 BPM"]);
    has(&place.good(&["disagreements"]), &["130.00 BPM", "121.00 BPM"]);
}

/// A folder and its parent were both added, and the inner one is a disk that isn't connected. `prepare` says "its songs
/// stay as they were" about it, and in the same run its parent marks them as gone. So `write` takes them off the stick
/// without stopping. Breaks S11a ("The writing stops [...] when a song would go because its folder isn't there now").
#[test]
fn a_missing_folder_inside_another_one_stops_the_writing() {
    let place = Place::new("nested");
    place.good(&["prepare", "music/House"]);
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    std::fs::rename(place.0.join("music/House"), place.0.join("unplugged")).unwrap();
    let (_, said) = place.run(&["prepare"]);
    has(&said, &["music/House isn't there now", "its songs stay as they were"]);
    let (_, text) = place.run(&["write", "stick", "--test-folder"]);
    has(&text, &["--remove-songs"]);
    assert_eq!(decks_store::read(&place.0.join("stick")).unwrap().library.songs.len(), 3);
}

/// The same song lies in two folders, and one of them is on a disk that isn't connected. Looking through the other one
/// said that the song "had moved" there, so the file on the disk was forgotten. When the owner then deleted the file that
/// was left, the song went off the stick without stopping. Breaks S11a.
#[test]
fn a_second_file_on_an_unplugged_disk_is_remembered() {
    let place = Place::new("second-file");
    std::fs::create_dir(place.0.join("disk")).unwrap();
    std::fs::copy(place.0.join("music/House/three.wav"), place.0.join("disk/three.wav")).unwrap();
    place.good(&["prepare", "music", "disk"]);
    place.good(&["write", "stick", "--test-folder"]);
    std::fs::rename(place.0.join("disk"), place.0.join("unplugged")).unwrap();
    place.run(&["prepare"]);
    std::fs::remove_file(place.0.join("music/House/three.wav")).unwrap();
    place.run(&["prepare"]);
    let (_, text) = place.run(&["write", "stick", "--test-folder"]);
    has(&text, &["--remove-songs"]);
}

/// Many albums have a playlist with the same name and the same lines ("01.wav"). When the folder of one isn't there now,
/// and another one is added, `follow` gives the second playlist the songs that the first one remembers. It stays wrong
/// for good, also when the first folder is back. Breaks P1 and P3.
#[test]
fn a_playlist_never_takes_the_songs_of_another_album() {
    let place = Place::new("follow");
    for (album, number) in [("First", 41), ("Second", 42)] {
        std::fs::create_dir_all(place.0.join(album)).unwrap();
        place.song(&format!("{album}/01.wav"), 110.0, number, album);
        std::fs::write(place.0.join(album).join("album.m3u8"), "01.wav\n").unwrap();
    }
    place.good(&["prepare", "First"]);
    std::fs::rename(place.0.join("First"), place.0.join("unplugged")).unwrap();
    place.good(&["prepare", "Second"]);
    std::fs::rename(place.0.join("unplugged"), place.0.join("First")).unwrap();
    place.good(&["prepare"]);
    let lists =
        [&["list", "--playlist", "album"][..], &["list", "--playlist", "album (2)"]].map(|list| place.good(list));
    let all = lists.concat();
    assert!(all.contains("First") && all.contains("Second"), "both playlists have the same song:\n{all}");
}

/// The same with an album that is in the library already: while the first folder isn't there, its playlist is deleted.
/// Then `write` leaves it away without a word. Breaks A7: when the folder isn't there, nobody knows.
#[test]
fn a_playlist_of_a_missing_folder_isnt_deleted() {
    let place = Place::new("follow-known");
    for (album, number) in [("First", 41), ("Second", 42)] {
        std::fs::create_dir_all(place.0.join(album)).unwrap();
        place.song(&format!("{album}/01.wav"), 110.0, number, album);
        std::fs::write(place.0.join(album).join("album.m3u8"), "01.wav\n").unwrap();
    }
    place.good(&["prepare", "First", "Second"]);
    has(&place.good(&["playlists"]), &["1  album (2)"]);
    std::fs::rename(place.0.join("First"), place.0.join("unplugged")).unwrap();
    place.run(&["prepare"]);
    has(&place.good(&["playlists"]), &["1  album (2)"]);
}

/// `restore` counts a damaged row as saved when its number is small enough to be in the backup. After an earlier
/// `restore` to another day, the rows have other corrections. So one is lost, `restore` says nothing, and ends with 0.
/// Breaks M3: "The owner hears how many corrections are lost".
#[test]
fn restore_counts_a_lost_correction_after_an_earlier_restore() {
    let place = Place::new("lost-again");
    let library = place.0.join("library/library.sqlite");
    let backup = |day: &str| place.0.join(format!("library/backups/library {day}.sqlite"));
    place.good(&["prepare", "music"]);
    std::fs::create_dir_all(place.0.join("library/backups")).unwrap();
    std::fs::copy(&library, backup("2026-12-01")).unwrap();
    place.good(&["correct", "one", "--bpm", "130"]);
    place.good(&["correct", "one", "--key", "3B"]);
    std::fs::copy(&library, backup("2026-12-02")).unwrap();
    // The library is gone, and the owner goes back to the older day first.
    std::fs::remove_file(&library).unwrap();
    place.good(&["restore", "2026-12-01"]);
    place.good(&["correct", "two", "--bpm", "121.37"]);
    let mut bytes = std::fs::read(&library).unwrap();
    let at = bytes.windows(8).position(|eight| eight == 121.37_f64.to_be_bytes()).unwrap();
    bytes[at + 7] ^= 1;
    std::fs::write(&library, bytes).unwrap();
    let (_, text) = place.run(&["restore", "2026-12-02"]);
    assert!(!place.good(&["show", "two"]).contains("121.37"));
    assert!(text.contains("can't be read any more") || text.contains("Nobody can say"), "{text}");
}

/// `correct` asks when a title is also the beginning of another number. `choose` doesn't: it takes the number first, and
/// ends the disagreement of another song. Breaks "words that fit only one song" in the help, and C7.
#[test]
fn choose_never_ends_the_disagreement_of_another_song() {
    let place = Place::new("choose");
    place.good(&["prepare", "music"]);
    let title = place.good(&["list", "two"])[..4].to_string();
    place.song("music/House/title.wav", 118.0, 21, &title);
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    for (song, bpm) in [("Two", 62.5), (&title, 59.0)] {
        place.player_says(song, bpm, false);
    }
    place.good(&["correct", "two", "--bpm", "126", "--first", "0"]);
    place.good(&["correct", "music/House/title.wav", "--bpm", "119"]);
    place.good(&["fetch", "stick", "--test-folder"]);
    let (code, text) = place.run(&["choose", &title, "1"]);
    assert!(code == 1, "two songs fit, and this one was chosen: {text}");
}

/// Ctrl-C while songs are copied: the library that is published doesn't have the songs that go away, and `went` is empty.
/// The next `write` compares with that library, so nobody ever names them. Breaks S11a: "All songs that went are told by
/// name".
#[test]
fn songs_that_went_before_a_stop_are_told() {
    let place = Place::new("stopped");
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    std::fs::remove_file(place.0.join("music/House/three.wav")).unwrap();
    place.song("music/House/new.wav", 99.0, 51, "New");
    place.song("music/House/newer.wav", 98.0, 52, "Newer");
    place.good(&["prepare"]);
    let mut home = decks_home::Home::open(&place.0.join("library")).unwrap();
    let ready = Ready::test_folder(&place.0.join("stick")).unwrap();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut tell = |now: decks_sync::Now| {
        if let decks_sync::Now::Filling(decks_store::Step::Copying { .. }) = now {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    };
    let wrote = decks_sync::write_stick(&mut home, ready, &Default::default(), &stop, &mut tell).unwrap();
    assert!(wrote.filled.stopped);
    let on_stick = decks_store::read(&place.0.join("stick")).unwrap().library;
    assert!(on_stick.songs.iter().all(|song| song.title != "Three"), "it is gone from the stick");
    assert_eq!(wrote.went.len(), 1, "and nobody hears it");
}

/// Of 25 songs that leave the stick, 20 are named, and then "and 5 more". Breaks S11a: "All songs that went are told by
/// name".
#[test]
fn every_song_that_went_is_told_by_name() {
    let place = Place::new("many");
    for number in 0..25 {
        place.song(&format!("music/House/old{number}.wav"), 110.0, 100 + number, &format!("Old{number}x"));
        place.song(&format!("music/Techno/new{number}.wav"), 110.0, 200 + number, &format!("New{number}x"));
    }
    place.good(&["scan", "music"]);
    place.run(&["write", "stick", "--test-folder"]);
    for number in 0..25 {
        std::fs::remove_file(place.0.join(format!("music/House/old{number}.wav"))).unwrap();
    }
    place.good(&["scan"]);
    let (_, text) = place.run(&["write", "stick", "--test-folder"]);
    let told = (0..25).filter(|number| text.contains(&format!("Old{number}x"))).count();
    assert_eq!(told, 25, "{text}");
}

/// After a second `restore`, what the owner said on this Mac between the two is "on another device", also in
/// `disagreements`, where he has to choose: `was N` is only written for the number in the backup, and not for the one of
/// the library that is replaced.
#[test]
fn after_two_restores_the_owner_is_still_this_mac() {
    let place = Place::new("twice");
    place.good(&["prepare", "music"]);
    place.good(&["correct", "one", "--bpm", "121"]);
    let day = place.good(&["backups"]).trim().to_string();
    place.good(&["restore", &day]);
    place.good(&["correct", "two", "--bpm", "126", "--first", "0"]);
    has(&place.good(&["show", "two"]), &["(on this Mac)"]);
    place.good(&["restore", &day]);
    place.good(&["prepare"]);
    let text = place.good(&["show", "two"]);
    assert!(!text.contains("another device"), "{text}");
}

fn crc(bytes: &[u8], poly: u32, bits: u32) -> u32 {
    let mut c = 0u32;
    for b in bytes {
        c ^= (*b as u32) << (bits - 8);
        for _ in 0..8 {
            c = if c >> (bits - 1) & 1 == 1 { (c << 1) ^ poly } else { c << 1 };
            c &= (1 << bits) - 1;
        }
    }
    c
}

/// The three letters TAG may stand 128 bytes before the end of a FLAC file by
/// chance: there they are sound. The end of the song is then cut off, and the
/// noise becomes its title (A7: a whole file is never called too short).
#[test]
fn sound_in_a_flac_file_isnt_a_tag() {
    let place = Place::new("flac");
    let (frames, size) = (30u8, 4096u32);
    let mut file = b"fLaC\x80\0\0\x22".to_vec();
    file.extend([size as u16, size as u16].iter().flat_map(|n| n.to_be_bytes()));
    file.extend([0; 6]);
    file.extend((44_100_u64 << 44 | 15 << 36 | (frames as u64 * size as u64)).to_be_bytes());
    file.extend([0; 16]);
    let mut noise = 1u32;
    for nr in 0..frames {
        let mut frame = vec![0xff, 0xf8, 0xc9, 0x08, nr];
        frame.push(crc(&frame, 7, 8) as u8);
        frame.push(2);
        for _ in 0..size * 2 {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            frame.push((noise >> 24) as u8);
        }
        if nr + 1 == frames {
            let at = frame.len() + 2 - 128;
            frame[at..at + 3].copy_from_slice(b"TAG");
        }
        let sum = crc(&frame, 0x8005, 16) as u16;
        frame.extend(sum.to_be_bytes());
        file.extend(frame);
    }
    std::fs::write(place.0.join("music/noise.flac"), file).unwrap();
    place.good(&["prepare", "music"]);
    let text = place.good(&["list", "--check"]);
    assert!(!text.contains("stops too early"), "{text}");
    has(&place.good(&["list", "noise"]), &["1 song"]);
}

/// A program that is killed just after its library is on the stick hasn't noted
/// that it wrote. `check` then blames another Mac, and there is none. (It
/// depends on the moment: about 1 in 8 of these kills hits it.)
#[test]
fn a_killed_program_isnt_another_mac() {
    let place = Place::new("killed");
    place.good(&["prepare", "music"]);
    place.good(&["write", "stick", "--test-folder"]);
    let (song, off) = (place.0.join("music/House/three.wav"), place.0.join("three.wav"));
    for nr in 0..60 {
        if nr % 2 == 0 {
            std::fs::rename(&song, &off).unwrap();
        } else {
            std::fs::rename(&off, &song).unwrap();
        }
        place.good(&["prepare"]);
        let mut child = Command::new(env!("CARGO_BIN_EXE_decks-library"))
            .args(["write", "stick", "--test-folder"])
            .current_dir(&place.0)
            .env("DECKS_LIBRARY", place.0.join("library"))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2 + 2 * nr));
        let _ = child.kill();
        child.wait().unwrap();
        let (_, text) = place.run(&["check", "stick"]);
        assert!(
            !text.contains("another Mac") || text.contains("or by a program that was stopped"),
            "kill {nr}: {text}"
        );
        place.good(&["write", "stick", "--test-folder"]);
    }
}

/// An added folder gets another name (or its disk does: macOS makes "DJ" into "DJ 1"). Its M3U has whole paths, as most
/// programs write them. Its songs are found again, but the playlist in the new place is empty: `follow` asks whether the
/// old place is really gone, and `away` says no for every added folder that is gone. After `forget`, the playlist is lost.
/// Breaks P3 (one that has moved stays one playlist and still knows its songs). It worked in 3196667.
#[test]
fn a_playlist_with_whole_paths_moves_with_its_folder() {
    let place = Place::new("whole-paths");
    let set = place.0.canonicalize().unwrap().join("set");
    std::fs::create_dir(&set).unwrap();
    place.song("set/a.wav", 110.0, 11, "Aaa");
    place.song("set/b.wav", 115.0, 12, "Bbb");
    std::fs::write(set.join("evening.m3u8"), format!("{0}/b.wav\n{0}/a.wav\n", set.display())).unwrap();
    place.good(&["prepare", "set"]);
    has(&place.good(&["playlists"]), &["2  evening"]);
    std::fs::rename(&set, place.0.join("set 1")).unwrap();
    let text = place.good(&["prepare", "set 1"]);
    has(&text, &["2 moved, 0 gone"]);
    // What the program itself says that the owner should do with the old folder.
    place.good(&["forget", "set"]);
    place.good(&["prepare"]);
    has(&place.good(&["playlists"]), &["2  evening"]);
}

/// The owner copies new songs from an added inbox into the collection, prepares, and then empties the inbox. No song is
/// missing anywhere, but from now on each `prepare` warns about a disk and ends with 1, and the playlist of the empty
/// folder stays, also on the stick. `found` only counts files that are new at this look, and the copies were seen before.
/// The way out is to forget a folder that is used each day. Against the promise of no false alarm; worked in 3196667.
#[test]
fn an_inbox_that_was_emptied_is_no_missing_disk() {
    let place = Place::new("inbox");
    std::fs::create_dir_all(place.0.join("music/Inbox")).unwrap();
    place.song("music/Inbox/new.wav", 110.0, 11, "New");
    place.good(&["prepare", "music"]);
    place.good(&["prepare", "music/Inbox"]);
    std::fs::copy(place.0.join("music/Inbox/new.wav"), place.0.join("music/House/new.wav")).unwrap();
    place.good(&["prepare"]);
    std::fs::remove_file(place.0.join("music/Inbox/new.wav")).unwrap();
    place.run(&["prepare"]);
    let lists = place.good(&["playlists"]);
    let (code, text) = place.run(&["prepare"]);
    assert!(code == 0 && !lists.contains("Inbox"), "the second evening, {code}: {text}\n{lists}");
}

/// After a first `restore`, the present library and the older backups have different numbers of the Mac. When a page of
/// the present one is damaged, all rows in it count as lost, also those that the backup has: `same_until` only sees rows
/// that can still be read. The owner hears of 15 lost corrections too many. Breaks M3 (how many are lost).
#[test]
fn restore_doesnt_count_what_the_backup_has() {
    let place = Place::new("too-many");
    place.good(&["prepare", "music"]);
    let say = |from: usize, to: usize| {
        for nr in from..to {
            place.good(&["correct", "one", "--first", "0.5", "--bpm", &format!("{}", 100.0 + nr as f64 / 8.0)]);
        }
    };
    let file = place.0.join("library/library.sqlite");
    say(1, 16);
    std::fs::copy(&file, place.0.join("library/backups/library 2026-12-20.sqlite")).unwrap();
    place.good(&["restore", "2026-12-20"]);
    say(16, 70);
    // The page with the first correction: a leaf of a table, with this tempo in it.
    let mut bytes = std::fs::read(&file).unwrap();
    let first = 100.125_f64.to_be_bytes();
    let is_it = |page: &&mut [u8]| page[0] == 13 && page.windows(8).any(|eight| eight == first);
    let mut pages: Vec<&mut [u8]> = bytes.chunks_mut(4096).filter(is_it).collect();
    assert_eq!(pages.len(), 1);
    let rows = usize::from(pages[0][4]);
    assert!(rows > 16 && rows < 69, "{rows}");
    pages[0].fill(0xff);
    std::fs::write(&file, bytes).unwrap();
    let (_, text) = place.run(&["restore", "2026-12-20"]);
    // The backup has the first 15 of them.
    has(&text, &[&format!("\n{} corrections from after that day", rows - 15)]);
}

/// Takes away the list of blocks of this folder on a FAT32 image. That is what the driver of Linux leaves when it can't
/// read the folder for a moment. All names are short ones.
fn spoil_folder(image: &Path, folder: &str) {
    let mut disk = std::fs::read(image).unwrap();
    let small = |disk: &[u8], at: usize| usize::from(u16::from_le_bytes([disk[at], disk[at + 1]]));
    let large = |disk: &[u8], at: usize| small(disk, at) + (small(disk, at + 2) << 16);
    let (sector, cluster) = (small(&disk, 11), usize::from(disk[13]) * small(&disk, 11));
    let (first, tables, long) = (small(&disk, 14) * sector, usize::from(disk[16]), large(&disk, 36) * sector);
    let chain = |disk: &[u8], start: usize| {
        let next = |at: &usize| Some(large(disk, first + at * 4) & 0x0fff_ffff).filter(|at| *at < 0x0fff_fff7);
        std::iter::successors(Some(start), next).collect::<Vec<_>>()
    };
    let mut start = large(&disk, 44);
    for name in folder.split('/') {
        let name = format!("{:<11}", name.to_uppercase());
        let entries = chain(&disk, start).into_iter().flat_map(|at| {
            let begin = first + tables * long + (at - 2) * cluster;
            (begin..begin + cluster).step_by(32)
        });
        let is_it = |at: &usize| disk[*at..][..11] == *name.as_bytes() && disk[at + 11] & 0x10 != 0;
        let at = entries.into_iter().find(is_it).unwrap_or_else(|| panic!("{folder} isn't on the disk"));
        start = small(&disk, at + 26) + (small(&disk, at + 20) << 16);
    }
    for at in chain(&disk, start) {
        (0..tables).for_each(|table| disk[first + table * long + at * 4..][..4].fill(0));
    }
    std::fs::write(image, disk).unwrap();
}

fn shell(line: &str) -> String {
    let done = Command::new("sh").args(["-c", line]).output().unwrap();
    let text = [done.stdout, done.stderr].map(|text| String::from_utf8_lossy(&text).trim().to_owned()).join(" ");
    assert!(done.status.success(), "{line}: {text}");
    text.trim().to_owned()
}

/// The torture found it: when a FAT32 stick can't be read for a moment, the driver of Linux can throw away whole folders.
/// The command has to notice it, repair the stick before it writes, and bring everything back from the Mac.
#[test]
#[ignore = "makes and mounts disks, so it only runs on GitHub's machines"]
fn a_fat32_stick_that_lost_folders_comes_back() {
    let is = |name: &str, value: &str| std::env::var(name).is_ok_and(|now| now == value);
    assert!(is("GITHUB_ACTIONS", "true") && is("RUNNER_ENVIRONMENT", "github-hosted"), "only on GitHub's own machines");
    for lost in ["one of the waveforms", "one of the music", "both", "everything"] {
        println!("\n=== Lost: {lost}");
        let place = Place::new("fat32");
        let (image, stick) = (place.0.join("image"), place.0.join("stick").canonicalize().unwrap());
        std::fs::File::create(&image).unwrap().set_len(300 << 20).unwrap();
        shell(&format!("mkfs.vfat -F 32 -n 'MY STICK' '{}'", image.display()));
        let mount = || {
            let device = shell(&format!("losetup --find --show '{}'", image.display()));
            shell(&format!("mount -t vfat -o utf8=1 {device} '{}'", stick.display()));
            device
        };
        let mut device = mount();
        std::fs::write(stick.join("holiday.jpg"), vec![7; 300_000]).unwrap();
        place.good(&["prepare", "music"]);
        place.good(&["correct", "one", "--bpm", "121"]);
        place.good(&["write", "stick", "--test-image", "--keep-in"]);
        place.player_says("Two", 126.0, false);
        let first = |folder: &str| {
            let inside = std::fs::read_dir(stick.join("DECKS").join(folder)).unwrap().map(|one| one.unwrap());
            let name = inside.filter(|one| one.path().is_dir()).map(|one| one.file_name().into_string().unwrap()).min();
            format!("DECKS/{folder}/{}", name.unwrap())
        };
        let folders = match lost {
            "one of the waveforms" => vec![first("WAVES")],
            "one of the music" => vec![first("MUSIC")],
            "both" => vec![first("WAVES"), first("MUSIC")],
            _ => vec!["DECKS".into()],
        };
        shell(&format!("umount '{}' && losetup -d {device}", stick.display()));
        folders.iter().for_each(|folder| spoil_folder(&image, folder));
        let found = Command::new("fsck.fat").arg("-n").arg(&image).output().unwrap();
        let found = String::from_utf8_lossy(&found.stdout).into_owned();
        println!("{folders:?}. The repair program finds: {found}");
        has(&found, &["Contains a free cluster"]);
        device = mount();

        // It is noticed, and nothing is said to be good.
        let (code, text) = place.run(&["check", "stick", "--test-image"]);
        println!("--- check ends with {code}:\n{text}");
        assert!(code != 0 && !text.contains("Everything is there"), "{text}");
        // One command repairs the stick and brings everything back.
        let (code, text) = place.run(&["write", "stick", "--test-image", "--keep-in"]);
        println!("--- write ends with {code}:\n{text}");
        assert_eq!(code, 0, "{text}");
        assert_eq!(text.contains("the stick has lost it"), lost == "everything", "{text}");
        let text = place.good(&["check", "stick", "--test-image", "--deep"]);
        println!("--- check --deep:\n{text}");
        has(&text, &["3 songs", "Everything is there"]);
        assert_eq!(std::fs::read(stick.join("holiday.jpg")).unwrap(), vec![7; 300_000], "a file of the owner");
        // What the owner said on the Mac is still there. What a player said is there when its file could still be read.
        has(&place.good(&["show", "one"]), &["121"]);
        let from_player = place.good(&["show", "two"]).contains("126");
        println!("--- the correction of the player came back: {from_player}");
        assert!(from_player || lost == "everything");
        shell(&format!("umount '{}' && losetup -d {device}", stick.display()));
        let clean = Command::new("fsck.fat").arg("-n").arg(&image).output().unwrap();
        assert!(clean.status.success(), "{}", String::from_utf8_lossy(&clean.stdout));
    }
}
