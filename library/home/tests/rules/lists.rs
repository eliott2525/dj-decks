//! Rules P1 to P3: playlists from folders and from M3U files.

use crate::common::{Short, folder, put, wav};
use decks_analyse::identify;
use decks_home::Home;
use decks_types::AudioId;
use std::path::{Path, PathBuf};

/// Folders with these files. The id of file `n` is that of `wav(n)`.
fn filled(name: &str, files: &[&str]) -> (PathBuf, Home, Vec<AudioId>) {
    let folder = folder(name);
    let ids = files.iter().zip(0..).map(|(name, number)| identify(&put(&folder, name, &wav(number))).unwrap().id);
    let ids = ids.collect();
    let home = Home::open(&folder.join("library")).unwrap();
    (folder, home, ids)
}

fn songs(home: &Home, name: &str) -> Vec<AudioId> {
    let all = home.playlists().unwrap();
    let found = all.iter().find(|list| list.0 == name);
    found.unwrap_or_else(|| panic!("there is no {name:?} in {all:?}")).1.clone()
}

fn names(home: &Home) -> Vec<String> {
    home.playlists().unwrap().into_iter().map(|list| list.0).collect()
}

/// Rule P1.
#[test]
fn each_folder_with_music_is_a_playlist() {
    let files = [
        "music/loose.wav",
        "music/Techno/Peak/10 b.wav",
        "music/Techno/Peak/2 a.wav",
        "music/Techno/Peak/1 c.wav",
        "music/Techno/Peak/D.wav",
        "music/Techno/Peak/e.wav",
        "music/House 10/x.wav",
        "music/House 9/y.wav",
        "music/E\u{301}te\u{301}/z.wav",
    ];
    let (folder, mut home, ids) = filled("folders-as-lists", &files);
    std::fs::create_dir_all(folder.join("music/empty/deep")).unwrap();
    home.look(&folder.join("music")).unwrap();
    // The two accents of "Été" are written in one way, and "Techno" has no music of its own.
    assert_eq!(names(&home), ["House 9", "House 10", "Techno / Peak", "\u{c9}t\u{e9}"]);
    assert_eq!(songs(&home, "Techno / Peak"), [3, 2, 1, 4, 5].map(|number: usize| ids[number]));
    // When a folder inside is added too, nothing comes twice and nothing gets another name.
    home.look(&folder.join("music/Techno")).unwrap();
    assert_eq!(names(&home).len(), 4);
    std::fs::rename(folder.join("music/Techno/Peak/e.wav"), folder.join("music/House 9/e.wav")).unwrap();
    home.look(&folder.join("music")).unwrap();
    assert_eq!(songs(&home, "House 9"), [ids[5], ids[7]]);
    assert_eq!(songs(&home, "Techno / Peak").len(), 4);
}

/// Rule P2, for the ways in which programs write a path.
#[test]
fn m3u_files_of_many_programs() {
    let files =
        ["music/Techno/a b.wav", "music/Techno/Caf\u{e9}.wav", "music/House/c.wav", "music/House/Nai\u{308}ve.wav"];
    let (folder, mut home, ids) = filled("m3u", &files);
    let [a, cafe, c, naive] = ids[..] else { unreachable!() };
    let music = folder.join("music");
    let at = |name: &str| music.join(name).to_str().unwrap().to_string();
    let url = |name: &str| format!("file://{}", at(name).replace(' ', "%20"));
    let lists: Vec<(&str, Vec<u8>, Vec<AudioId>)> = vec![
        ("relative.m3u", b"a b.wav\n../House/c.wav\n./a b.wav\n".into(), vec![a, c, a]),
        ("absolute.m3u8", format!("#EXTM3U\n{}\n{}", at("House/c.wav"), at("Techno/a b.wav")).into(), vec![c, a]),
        (
            "notes.m3u8",
            "\u{feff}#EXTM3U\r\n#EXTINF:12,Zor - c\r\n../House/c.wav\r\n\r\n#EXTINF:3,x\r\nCaf\u{e9}.wav\r\n".into(),
            vec![c, cafe],
        ),
        ("url.m3u", format!("{}\nfile://localhost{}\n", url("Techno/a b.wav"), at("House/c.wav")).into(), vec![a, c]),
        ("url accents.m3u8", format!("{}\n", url("Techno/Caf%C3%A9.wav")).into(), vec![cafe]),
        ("percent.m3u", b"a%20b.wav\n".into(), vec![a]),
        ("windows.m3u", b"C:\\Users\\Zor\\Music\\Techno\\a b.wav\r\nd:\\House\\c.wav\r\n".into(), vec![a, c]),
        ("windows beside.m3u", b"C:\\Old\\a b.wav\r\n".into(), vec![a]),
        ("windows relative.m3u", b"..\\House\\c.wav\r\n.\\a b.wav\r\n".into(), vec![c, a]),
        ("windows url.m3u", b"file:///C:/Music/Techno/a%20b.wav\r\n".into(), vec![a]),
        ("network.m3u", b"\\\\server\\share\\House\\c.wav\r\n".into(), vec![c]),
        ("another mac.m3u", b"/Volumes/Zor/Music/House/c.wav\n".into(), vec![c]),
        ("1252.m3u", b"Caf\xe9.wav\r\n".into(), vec![cafe]),
        ("old mac.m3u", b"Caf\x8e.wav\r../House/c.wav\r".into(), vec![cafe, c]),
        ("wide.m3u", "\u{feff}Caf\u{e9}.wav\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect(), vec![cafe]),
        // NFD where the disk has NFC, and the other way round.
        ("accents.m3u8", "Cafe\u{301}.wav\n../House/Na\u{ef}ve.wav\n".into(), vec![cafe, naive]),
        ("large.m3u", b"A B.WAV\n../house/C.wav\n".into(), vec![a, c]),
    ];
    for (name, bytes, _) in &lists {
        put(&music, &format!("Techno/{name}"), bytes);
    }
    let scan = home.look(&music).unwrap();
    assert_eq!((scan.missing, scan.unreadable), (vec![], vec![]));
    for (name, _, want) in &lists {
        assert_eq!(songs(&home, Path::new(name).file_stem().unwrap().to_str().unwrap()), *want, "{name}");
    }
    // Nothing was written next to the music.
    assert_eq!(std::fs::read_dir(music.join("Techno")).unwrap().count(), lists.len() + 2);
}

/// Rule P2: what can't be found is listed, and nothing is guessed that can be wrong.
#[test]
fn lines_that_lead_nowhere_are_listed() {
    let files = ["music/01 Intro.wav", "music/a.wav", "outside/b.wav", "outside/a.wav"];
    let (folder, mut home, ids) = filled("missing", &files);
    let outside = folder.join("outside/b.wav");
    let same_name = folder.join("outside/a.wav");
    let lines = [
        "a.wav",
        outside.to_str().unwrap(),
        same_name.to_str().unwrap(),
        "Album 2/01 Intro.wav",
        "..\\Album 2\\01 Intro.wav",
        "/Volumes/Gone/01 Intro.wav",
        "https://example.com/a.wav",
        "Caf\u{e9}.wav",
        "../../../../../../../../../../a.wav",
        ".",
    ];
    let list = put(&folder, "music/list.m3u8", format!("#EXTM3U\n# a note\n{}\n", lines.join("\n")).as_bytes());
    let scan = home.look(&folder.join("music")).unwrap();
    let want: Vec<_> = lines[1..].iter().map(|line| (list.clone(), line.to_string())).collect();
    assert_eq!(scan.missing, want);
    assert_eq!(home.missing_lines().unwrap(), want);
    assert_eq!(songs(&home, "list"), [ids[1]]);
    // When the other folder is added, its songs are found, without another look at the first one.
    home.look(&folder.join("outside")).unwrap();
    assert_eq!(songs(&home, "list"), [ids[1], ids[2], ids[3]]);
    assert_eq!(home.missing_lines().unwrap().len(), want.len() - 2);
}

/// Rule P3.
#[test]
fn a_song_that_moves_stays_in_its_playlists() {
    let (folder, mut home, ids) = filled("moved", &["music/a.wav", "music/b.wav", "music/c.wav"]);
    let music = folder.join("music");
    put(&folder, "music/list.m3u", b"a.wav\nb.wav\na.wav\n");
    home.look(&music).unwrap();
    std::fs::create_dir(music.join("new")).unwrap();
    std::fs::rename(music.join("a.wav"), music.join("new/other name.wav")).unwrap();
    let scan = home.look(&music).unwrap();
    assert_eq!((scan.missing, scan.moved), (vec![], vec![ids[0]]));
    assert_eq!(songs(&home, "list"), [ids[0], ids[1], ids[0]]);
    // Another song takes the old name. Nobody touched the M3U, so it still means the first one.
    std::fs::rename(music.join("c.wav"), music.join("a.wav")).unwrap();
    home.look(&music).unwrap();
    assert_eq!(songs(&home, "list"), [ids[0], ids[1], ids[0]]);
    // A song that is gone is missing, and comes back to its place.
    std::fs::rename(music.join("b.wav"), folder.join("away.wav")).unwrap();
    assert_eq!(home.look(&music).unwrap().missing.len(), 1);
    assert_eq!(songs(&home, "list"), [ids[0], ids[0]]);
    std::fs::rename(folder.join("away.wav"), music.join("new/back.wav")).unwrap();
    assert_eq!(home.look(&music).unwrap().missing, []);
    assert_eq!(songs(&home, "list"), [ids[0], ids[1], ids[0]]);
    // A program writes the M3U again. Now the name means the file that has it, and `b.wav` is still remembered.
    put(&folder, "music/list.m3u", b"b.wav\na.wav\n");
    home.look(&music).unwrap();
    assert_eq!(songs(&home, "list"), [ids[1], ids[2]]);
    // Better files in the old places, with other sound: the old songs are gone.
    put(&folder, "music/a.wav", &wav(70));
    let new = home.look(&music).unwrap().new;
    assert_eq!(songs(&home, "list"), [ids[1], new[0]]);

    std::fs::remove_file(music.join("list.m3u")).unwrap();
    home.look(&music).unwrap();
    assert_eq!(names(&home), ["new"]);
}

#[test]
fn no_two_playlists_have_the_same_name() {
    let files = ["one/Peak/a.wav", "two/Peak/b.wav", "two/Peak (2)/c.wav"];
    let (folder, mut home, ids) = filled("names", &files);
    put(&folder, "one/Peak.m3u", b"Peak/a.wav\nPeak/a.wav\n");
    put(&folder, "two/lists/Peak.m3u8", b"../Peak/b.wav\n");
    for name in ["one", "two"] {
        home.look(&folder.join(name)).unwrap();
    }
    assert_eq!(names(&home), ["Peak", "Peak (3)", "Peak (4)", "Peak (5)", "Peak (2)"]);
    let same = names(&home);
    home.look(&folder.join("one")).unwrap();
    assert_eq!(names(&home), same, "they are the same each time");

    // A stick with one of them has only its songs, in its order, also twice.
    let pack = home.pack(Some(&["Peak (4)".to_string()])).unwrap();
    assert_eq!(pack.library.songs.iter().map(|song| song.id).collect::<Vec<_>>(), [ids[0]]);
    assert_eq!((pack.library.playlists.len(), &pack.library.playlists[0].songs), (1, &vec![0, 0]));
    assert_eq!(home.pack(None).unwrap().library.playlists.len(), 5);
    assert!(home.pack(Some(&["Nothing".to_string()])).unwrap_err().0.contains("Nothing"));
    // Between the last look and now, the file got other music.
    put(&folder, "one/Peak/a.wav", &wav(80));
    let pack = home.pack(None).unwrap();
    assert_eq!((pack.left_out, pack.library.songs.len(), pack.files.len()), (vec![ids[0]], 2, 2));
    let lists = pack.library.playlists;
    assert!(lists.iter().all(|list| list.songs.iter().all(|song| *song < 2)), "{lists:?}");
}

/// Rules P2 and P3: when a folder gets another name, its playlists are there once, and keep the songs that had moved.
#[test]
fn a_renamed_folder_keeps_its_playlists_once() {
    let (folder, mut home, ids) = filled("renamed list", &["music/a.wav", "music/b.wav"]);
    let (music, tunes) = (folder.join("music"), folder.join("tunes"));
    put(&music, "Best.m3u8", b"b.wav\na.wav\nnothing.wav\n");
    home.look(&music).unwrap();
    // The line about this song leads nowhere from now on, and the library remembers it.
    std::fs::rename(music.join("b.wav"), music.join("other name.wav")).unwrap();
    home.look(&music).unwrap();
    let best = songs(&home, "Best");
    assert_eq!(best, [ids[1], ids[0]]);

    std::fs::rename(&music, &tunes).unwrap();
    for _ in 0..2 {
        home.look(&tunes).unwrap();
        assert_eq!((names(&home), songs(&home, "Best")), (vec!["Best".to_string()], best.clone()));
        assert_eq!(home.missing_lines().unwrap(), [(tunes.join("Best.m3u8"), "nothing.wav".to_string())]);
    }
    // A copy of the file is a second playlist, as long as both are there.
    std::fs::create_dir(tunes.join("deep")).unwrap();
    std::fs::copy(tunes.join("Best.m3u8"), tunes.join("deep/Best.m3u8")).unwrap();
    home.look(&tunes).unwrap();
    assert_eq!(names(&home), ["Best", "Best (2)"]);
    std::fs::remove_file(tunes.join("Best.m3u8")).unwrap();
    home.look(&tunes).unwrap();
    assert_eq!(names(&home), ["Best"]);
}
