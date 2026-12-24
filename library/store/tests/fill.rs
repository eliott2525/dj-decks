//! Rules S1 and S9 to S12 of `../../SPEC.md`: music, waveforms and the library on a stick, in an order that is safe at
//! every moment.

#[allow(dead_code)]
#[path = "independent/common.rs"]
mod common;

use common::{Files, Folder, Rng, files, rounds, seeds};
use decks_store::{
    Checked, Filled, How, LONGEST, Load, Problem, Ready, Step, Wrong, check, fill, fill_again, fill_as, fill_limited,
    music, read, waits, wave,
};
use decks_types::{AudioId, Library, Playlist, Song};
use decks_wave::{Column, Wave};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A computer with songs. Each number is one song, and always the same one.
struct Mac {
    folder: Folder,
    /// The version of the drawing of the waveforms.
    drawing: u8,
    longest: usize,
    /// Doesn't look at every step, which takes long.
    quick: bool,
}

fn song(number: u64) -> Song {
    let mut rng = Rng(number + 77);
    let mut song = decks_store::made_up::library(number, 1).songs.remove(0);
    (song.id, song.place, song.size, song.sum) = (rng.id(), String::new(), 0, [0; 16]);
    song
}

impl Mac {
    fn new(longest: usize) -> Mac {
        Mac { folder: Folder::new("mac"), drawing: 1, longest, quick: false }
    }

    fn file(&self, number: u64) -> PathBuf {
        self.folder.join(format!("{number}.mp3"))
    }

    fn bytes(&self, number: u64) -> Vec<u8> {
        let mut rng = Rng(number + 5000);
        (0..1 + rng.below(self.longest)).map(|_| rng.next() as u8).collect()
    }

    /// These songs, with a playlist of all of them that ends with the first one again.
    fn load<'a>(
        &self,
        songs: &[u64],
        wave: &'a dyn Fn(AudioId) -> Option<Vec<u8>>,
        still: &'a dyn Fn(AudioId, &Path) -> bool,
    ) -> Load<'a> {
        for &number in songs {
            if !self.file(number).exists() {
                fs::write(self.file(number), self.bytes(number)).unwrap();
            }
        }
        let list = (0..songs.len() as u32).chain(songs.first().map(|_| 0)).collect();
        let library = Library {
            decoder: 3,
            songs: songs.iter().map(|&number| song(number)).collect(),
            playlists: vec![Playlist { name: "All".into(), songs: list }],
            ..Library::default()
        };
        let files = songs.iter().map(|&number| self.file(number)).collect();
        Load { library, files, wave, still, last: 0 }
    }

    /// Fills, and looks at every step whether all libraries on the stick have all their files.
    fn fill(&self, top: &Path, songs: &[u64], limit: Option<u64>) -> Result<Filled, Problem> {
        let drawing = self.drawing;
        let wave = move |id: AudioId| drawn(id, drawing);
        let load = self.load(songs, &wave, &|_, _| true);
        let stick = Ready::test_folder(top).unwrap();
        fill_limited(&stick, &load, &[], limit, &AtomicBool::new(false), &mut |_| {
            if !self.quick {
                assert_all_files_are_there(top);
                assert!(limit.is_none_or(|limit| size(top) <= limit), "it took more than there is");
            }
        })
    }
}

/// Each tenth song has no waveform.
fn drawn(id: AudioId, drawing: u8) -> Option<Vec<u8>> {
    let columns = (0..200).map(|i| Column { peak: i as u8, low: drawing, mid: id.0[1], high: id.0[2] }).collect();
    (!id.0[0].is_multiple_of(10)).then(|| Wave { rate: 44_100, frames: 58_800, columns }.to_bytes())
}

fn size(folder: &Path) -> u64 {
    files(folder).values().flatten().map(|bytes| bytes.len() as u64).sum()
}

/// Rule S10: whichever of the three copies is read, its music and its waveforms are there.
fn assert_all_files_are_there(top: &Path) {
    for library in each_copy(top) {
        for song in &library.songs {
            let bytes = fs::read(music(top, song)).unwrap_or_else(|err| panic!("{}: {err}", song.place));
            assert_eq!(bytes.len() as u64, song.size, "{}", song.place);
            assert_eq!(blake3::hash(&bytes).as_bytes()[..16], song.sum, "{}", song.place);
            if drawn(song.id, 1).is_some() {
                let bytes = wave(top, song.id).unwrap().unwrap_or_else(|| panic!("{} has no waveform", song.id));
                assert!(Wave::from_bytes(&bytes).is_ok(), "{}", song.id);
            }
        }
    }
}

/// What each of the three files says, when it is the only one.
fn each_copy(top: &Path) -> Vec<Library> {
    let alone = Folder::new("alone");
    fs::create_dir(alone.join("DECKS")).unwrap();
    let one = |number: u32| {
        fs::copy(top.join(format!("DECKS/LIBRARY.{number}")), alone.join("DECKS/LIBRARY.1")).ok()?;
        read(&alone).ok().map(|read| read.library)
    };
    (1..=3).filter_map(one).collect()
}

/// Only music and waveforms.
fn long_files(top: &Path) -> Files {
    let is_long = |name: &Path| name.starts_with("DECKS/MUSIC") || name.starts_with("DECKS/WAVES");
    files(top).into_iter().filter(|(name, bytes)| bytes.is_some() && is_long(name)).collect()
}

fn look(top: &Path) -> Checked {
    check(top, true, &AtomicBool::new(false), &mut |_, _| {}).unwrap()
}

/// Everything is right, and exactly these songs are there.
fn assert_good(top: &Path, filled: &Filled, songs: &[u64]) {
    let checked = look(top);
    assert!(checked.is_good(), "{checked:?}");
    assert_eq!(checked.read.library, filled.library);
    let ids: Vec<AudioId> = filled.library.songs.iter().map(|song| song.id).collect();
    assert_eq!(ids, songs.iter().map(|&number| song(number).id).collect::<Vec<_>>());
    let without = ids.iter().filter(|id| drawn(**id, 1).is_none()).copied().collect::<Vec<_>>();
    assert_eq!(checked.without_wave, without);
    let list: Vec<u32> = (0..songs.len() as u32).chain(songs.first().map(|_| 0)).collect();
    assert_eq!(filled.library.playlists[0].songs, list);
}

fn same_without_number(a: &Library, b: &Library) -> bool {
    Library { number: 0, stick: 0, ..a.clone() } == Library { number: 0, stick: 0, ..b.clone() }
}

#[test]
fn everything_comes_on_the_stick_once() {
    let (mac, stick) = (Mac::new(30_000), Folder::new("fill"));
    let songs: Vec<u64> = (0..25).collect();
    let first = mac.fill(&stick, &songs, None).unwrap();
    assert_eq!((first.copied, first.kept, first.removed, first.failed.len()), (25, 0, 0, 0));
    assert_eq!(first.bytes, songs.iter().map(|&number| mac.bytes(number).len() as u64).sum::<u64>());
    assert!(!first.stopped && first.missing == 0 && first.library.number == 1 && first.library.stick != 0);
    assert_good(&stick, &first, &songs);
    for (song, &number) in first.library.songs.iter().zip(&songs) {
        assert_eq!(fs::read(music(&stick, song)).unwrap(), mac.bytes(number));
        assert_eq!(wave(&stick, song.id).unwrap(), drawn(song.id, 1));
        assert!(song.place.starts_with("DECKS/MUSIC/") && song.place.ends_with(".mp3"), "{}", song.place);
    }

    // Rule S11: nothing is copied again, also with other tags or without the file on the Mac.
    let before = long_files(&stick);
    let mut load = mac.load(&songs, &|id| drawn(id, 1), &|_, _| true);
    load.library.songs[3].title = "Another title".into();
    load.files[4] = "gone".into();
    load.last = 700;
    let ready = Ready::test_folder(&stick).unwrap();
    let second = fill(&ready, &load, &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert_eq!((second.copied, second.kept, second.removed, second.failed.len()), (0, 25, 0, 0));
    assert_eq!((second.library.number, second.library.stick), (701, first.library.stick));
    assert_eq!(second.library.songs[3].place, first.library.songs[3].place);
    assert!(long_files(&stick) == before);
    // The number goes up from the one on the stick too.
    assert_eq!(mac.fill(&stick, &songs, None).unwrap().library.number, 702);
}

/// Rule S10: the two libraries before the newest one still name old songs, so those stay for that long.
#[test]
fn old_songs_go_when_no_library_names_them() {
    let (mac, stick) = (Mac::new(3_000), Folder::new("old"));
    mac.fill(&stick, &[1, 2, 3, 4], None).unwrap();
    // Files of other programs, and names that are nearly ours.
    let folder = music(&stick, &read(&stick).unwrap().library.songs[0]);
    let folder = folder.parent().unwrap();
    let two = folder.file_name().unwrap().to_str().unwrap().to_lowercase();
    let own = ["mine.mp3".into(), format!("._A [{two}000000].mp3"), format!("A [{two}000000].mp3.part")];
    own.iter().for_each(|name| fs::write(folder.join(name), "x").unwrap());
    fs::write(stick.join("DECKS/MUSIC/mine.mp3"), "x").unwrap();
    // A rest of a broken fill.
    let rest = folder.join(format!("A [{two}000000].mp3"));
    fs::write(&rest, "x").unwrap();
    let count = |top: &Path| long_files(top).len();
    let start = count(&stick) - 1;

    let songs = [3, 4, 5];
    let gone = mac.fill(&stick, &songs, None).unwrap();
    assert_eq!((gone.removed, rest.exists()), (1, false));
    let new = count(&stick) - start;
    let again = mac.fill(&stick, &songs, None).unwrap();
    assert_eq!((again.removed, count(&stick)), (0, start + new));
    let last = mac.fill(&stick, &songs, None).unwrap();
    let old_files = 2 + [1, 2].iter().filter(|&&number| drawn(song(number).id, 1).is_some()).count();
    assert_eq!((last.removed, count(&stick)), (old_files, start + new - old_files));
    assert_good(&stick, &last, &songs);
    assert!(own.iter().all(|name| folder.join(name).exists()) && stick.join("DECKS/MUSIC/mine.mp3").exists());
}

/// Rule S11. A file on the Mac that makes trouble fails alone. It is no problem of the stick.
#[test]
fn a_bad_song_fails_alone() {
    let (mac, stick) = (Mac::new(3_000), Folder::new("bad"));
    let songs: Vec<u64> = (0..8).collect();
    let changed = song(6).id;
    let still = |id, _: &Path| id != changed;
    let mut load = mac.load(&songs, &|id| drawn(id, 1), &still);
    load.files[0] = mac.folder.join("not there");
    load.files[1] = mac.folder.to_path_buf();
    // An empty file with a length of 4 GB. It takes no room on this disk.
    fs::File::create(mac.folder.join("long")).unwrap().set_len(1 << 32).unwrap();
    load.files[2] = mac.folder.join("long");
    // It can be opened, but not read.
    load.files[3] = "/proc/self/mem".into();
    fs::set_permissions(mac.file(4), PermissionsExt::from_mode(0o000)).unwrap();
    let for_everybody = fs::File::open(mac.file(4)).is_ok();
    load.library.playlists.push(Playlist { name: "Some".into(), songs: vec![7, 0, 5, 3, 7, 99] });

    let ready = Ready::test_folder(&stick).unwrap();
    let filled = fill(&ready, &load, &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert!(!ready.has_failed());
    let failed: Vec<AudioId> = filled.failed.iter().map(|(id, _)| *id).collect();
    let bad = [0, 1, 2, 3, 4, 6].into_iter().filter(|number| *number != 4 || !for_everybody);
    assert_eq!(failed.len(), bad.clone().count(), "{:?}", filled.failed);
    assert!(bad.clone().all(|number| failed.contains(&song(number).id)), "{:?}", filled.failed);
    let good: Vec<AudioId> = songs.iter().map(|&n| song(n).id).filter(|id| !failed.contains(id)).collect();
    assert_eq!(filled.library.songs.iter().map(|song| song.id).collect::<Vec<_>>(), good);
    let place = |number| good.iter().position(|id| *id == song(number).id).unwrap() as u32;
    assert_eq!(filled.library.playlists[1].songs, [place(7), place(5), place(7)]);
    assert!(look(&stick).is_good());
    // What was copied of the failed ones is gone.
    assert_eq!(files(&stick.join("DECKS/MUSIC")).values().flatten().count(), good.len());
}

/// Rule S5: an error of the stick ends everything, and what was there before is still there.
#[test]
fn an_error_of_the_stick_stops_everything() {
    let (mac, stick) = (Mac::new(3_000), Folder::new("error"));
    let first = mac.fill(&stick, &[1, 2, 3], None).unwrap();
    let lock = |mode| fs::set_permissions(stick.join("DECKS/MUSIC"), PermissionsExt::from_mode(mode)).unwrap();
    lock(0o555);
    if fs::write(stick.join("DECKS/MUSIC/try"), "").is_ok() {
        return; // The administrator may write everywhere.
    }
    // A folder that isn't there yet can't be made.
    let songs: Vec<u64> = (1..30).collect();
    let load = mac.load(&songs, &|_| None, &|_, _| true);
    let ready = Ready::test_folder(&stick).unwrap();
    let done = fill(&ready, &load, &AtomicBool::new(false), &mut |_| {});
    lock(0o755);
    assert!(matches!(done, Err(Problem::Stick(_))), "{done:?}");
    assert!(ready.has_failed());
    assert_eq!(read(&stick).unwrap().library, first.library);
    assert!(look(&stick).is_good());
    assert_good(&stick, &mac.fill(&stick, &songs, None).unwrap(), &songs);
}

/// After a stop at any moment, the stick is complete, and the next fill finishes the work.
#[test]
fn a_stop_at_every_moment() {
    let mac = Mac::new(3_000);
    let (old, new) = ([1, 2, 3], [2, 3, 4, 5, 6]);
    let mut stopped = 0;
    for moment in 1.. {
        let stick = Folder::new("stop");
        mac.fill(&stick, &old, None).unwrap();
        let load = mac.load(&new, &|id| drawn(id, 1), &|_, _| true);
        let (stop, mut steps) = (AtomicBool::new(false), 0);
        let ready = Ready::test_folder(&stick).unwrap();
        let filled = fill(&ready, &load, &stop, &mut |_| {
            steps += 1;
            stop.store(steps >= moment, Ordering::Relaxed);
        });
        let filled = filled.unwrap();
        let checked = look(&stick);
        assert!(checked.is_good() && checked.read.library == filled.library, "moment {moment}: {checked:?}");
        assert!(filled.failed.is_empty());
        stopped += usize::from(filled.stopped);
        if filled.stopped {
            assert!(filled.library.songs.len() < new.len() || filled.library.songs[0].id == song(1).id);
        }
        assert_good(&stick, &mac.fill(&stick, &new, None).unwrap(), &new);
        if steps < moment {
            break;
        }
    }
    assert!(stopped > 8, "{stopped}");
}

/// Rule S10 on a full stick: the old songs go first, and at every moment each library has all its files.
#[test]
fn a_full_stick_changes_its_songs() {
    let mac = Mac { longest: 1_500_000, ..Mac::new(0) };
    let (old, new) = ((0..12).collect::<Vec<u64>>(), (10..24).collect::<Vec<u64>>());
    let bytes = |songs: &[u64]| songs.iter().map(|&number| mac.bytes(number).len() as u64).sum::<u64>();
    // The room that is always kept free, and a little for the libraries.
    let extra = 8_900_000;
    let limit = bytes(&old).max(bytes(&new)) + extra;
    let stick = Folder::new("swap");
    for _ in 0..3 {
        mac.fill(&stick, &old, Some(limit)).unwrap();
    }
    let filled = mac.fill(&stick, &new, Some(limit)).unwrap();
    assert_good(&stick, &filled, &new);
    assert_eq!((filled.missing, filled.kept, filled.copied), (0, 2, 12));
    // It had to publish the small library first.
    assert!(filled.library.number > 5, "{}", filled.library.number);
    // And back, with too little room for all of them.
    let small = bytes(&old[..6]) + extra;
    let filled = mac.fill(&stick, &old, Some(small)).unwrap();
    let there = filled.library.songs.len();
    assert!((3..12).contains(&there) && filled.failed.len() == 12 - there && filled.missing > 0);
    assert!(filled.failed[0].1.contains("There is no room"), "{}", filled.failed[0].1);
    assert!(look(&stick).is_good());
    assert_all_files_are_there(&stick);
    // The number is right: with so much more, everything fits, and with much less it doesn't.
    let more = small + filled.missing;
    assert_eq!(mac.fill(&stick, &old, Some(more)).unwrap().missing, 0);
}

/// Rule S7: `check` finds what is missing or wrong. Then the next fill repairs it.
#[test]
fn check_finds_it_and_fill_repairs_it() {
    let (mac, stick) = (Mac::new(3_000), Folder::new("repair"));
    let songs = [1, 2, 3, 4, 5, 6];
    let first = mac.fill(&stick, &songs, None).unwrap();
    let before = long_files(&stick);
    let path = |i: usize| music(&stick, &first.library.songs[i]);
    let ids: Vec<AudioId> = first.library.songs.iter().map(|song| song.id).collect();
    let change = |path: &Path, at: usize| {
        let mut bytes = fs::read(path).unwrap();
        bytes[at] ^= 1;
        fs::write(path, bytes).unwrap();
    };
    fs::remove_file(path(0)).unwrap();
    fs::write(path(1), "short").unwrap();
    change(&path(2), 0);
    let wave_file = |i: usize| {
        let id = ids[i].to_string();
        stick.join(format!("DECKS/WAVES/{}/{id}.WVF", id[..2].to_uppercase()))
    };
    let drawn_songs: Vec<usize> = (3..6).filter(|&i| drawn(ids[i], 1).is_some()).take(2).collect();
    change(&wave_file(drawn_songs[0]), 40);
    fs::remove_file(wave_file(drawn_songs[1])).unwrap();

    let found = look(&stick);
    let wanted = [(ids[0], Wrong::Missing), (ids[1], Wrong::Length(5)), (ids[2], Wrong::Changed)];
    assert_eq!(found.music, wanted);
    assert_eq!(found.waves, [(ids[drawn_songs[0]], Wrong::Changed)]);
    assert!(found.without_wave.contains(&ids[drawn_songs[1]]) && !found.is_good());
    let quick = check(&stick, false, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
    assert_eq!(quick.music, wanted[..2]);

    // A plain fill sees all but the changed bytes.
    let load = mac.load(&songs, &|id| drawn(id, 1), &|_, _| true);
    let (go, mut quiet) = (AtomicBool::new(false), |_: Step| {});
    let filled = fill(&Ready::test_folder(&stick).unwrap(), &load, &go, &mut quiet).unwrap();
    assert_eq!((filled.copied, filled.kept), (2, 4));
    let found = look(&stick);
    assert_eq!((found.music.len(), found.waves.len()), (1, 1));
    // With the list, it repairs those too. A good file on the list is only read.
    let mut wrong = found.wrong();
    wrong.push(ids[5]);
    let filled = fill_again(&Ready::test_folder(&stick).unwrap(), &load, &wrong, &go, &mut quiet).unwrap();
    assert_eq!((filled.copied, filled.kept), (1, 5));
    assert_good(&stick, &filled, &songs);
    assert_eq!(filled.library.songs, first.library.songs);
    // The same files, except that one waveform has the other of its two names.
    let mut now = long_files(&stick);
    now.retain(|name, bytes| before.get(name) != Some(bytes));
    assert!(now.len() == 1 && now.keys().all(|name| name.extension().unwrap() == "WV2"), "{:?}", now.keys());
}

/// A new version of the drawing comes on the stick. At every step, one of the two waveforms is whole.
#[test]
fn a_new_drawing_takes_the_place_of_the_old_one() {
    let (mut mac, stick) = (Mac::new(2_000), Folder::new("drawing"));
    let songs = [1, 2, 3, 4, 5, 6];
    for drawing in [1, 2, 3, 3, 1] {
        mac.drawing = drawing;
        let filled = mac.fill(&stick, &songs, None).unwrap();
        assert_good(&stick, &filled, &songs);
        let mut count = 0;
        for song in &filled.library.songs {
            assert_eq!(wave(&stick, song.id).unwrap(), drawn(song.id, drawing));
            count += usize::from(drawn(song.id, drawing).is_some());
        }
        assert_eq!(files(&stick.join("DECKS/WAVES")).values().flatten().count(), count);
    }
}

/// After a power cut, FAT32 can have a new drawing that nobody can read before the repair. The old one is still there.
#[test]
fn a_drawing_that_cant_be_read_hides_no_other() {
    let (mac, stick) = (Mac::new(2_000), Folder::new("unread drawing"));
    let songs: Vec<u64> = (1..4).filter(|&number| drawn(song(number).id, 1).is_some()).collect();
    let id = song(songs[0]).id;
    mac.fill(&stick, &songs, None).unwrap();
    let name = id.to_string();
    let place = |ending| stick.join(format!("DECKS/WAVES/{}/{name}.{ending}", name[..2].to_uppercase()));
    // Reading a folder as a file is an error, too.
    fs::create_dir(place("WV2")).unwrap();
    assert_eq!(wave(&stick, id).unwrap(), drawn(id, 1));
    fs::write(place("WVF"), b"damaged").unwrap();
    assert!(matches!(wave(&stick, id), Err(Problem::Stick(_))));
    fs::remove_file(place("WVF")).unwrap();
    assert!(matches!(wave(&stick, id), Err(Problem::Stick(_))));
}

/// A power cut can leave the end of a new drawing without its middle. The old one must not go then.
#[test]
fn a_torn_drawing_is_no_drawing() {
    let (mut mac, stick) = (Mac::new(2_000), Folder::new("torn"));
    let songs: Vec<u64> = (1..4).filter(|&number| drawn(song(number).id, 1).is_some()).collect();
    let id = song(songs[0]).id;
    mac.fill(&stick, &songs, None).unwrap();
    let name = id.to_string();
    let place = |ending| stick.join(format!("DECKS/WAVES/{}/{name}.{ending}", name[..2].to_uppercase()));
    mac.drawing = 2;
    let mut torn = drawn(id, 2).unwrap();
    torn[100..200].fill(0);
    // Next to the old one, and alone, when no library has the song yet.
    fs::write(place("WV2"), &torn).unwrap();
    assert_eq!(wave(&stick, id).unwrap(), drawn(id, 1));
    mac.fill(&stick, &songs, None).unwrap();
    assert_eq!(wave(&stick, id).unwrap(), drawn(id, 2));
    assert!(place("WVF").exists() != place("WV2").exists());
    let stick = Folder::new("torn");
    let place = stick.join(format!("DECKS/WAVES/{}", name[..2].to_uppercase()));
    fs::create_dir_all(&place).unwrap();
    fs::write(place.join(format!("{name}.WVF")), &torn).unwrap();
    let filled = mac.fill(&stick, &songs, None).unwrap();
    assert_good(&stick, &filled, &songs);
}

/// When every copy of the library is damaged, the music is still there, and isn't copied again.
#[test]
fn the_music_survives_a_lost_library() {
    let (mac, stick) = (Mac::new(3_000), Folder::new("lost"));
    let songs = [1, 2, 3, 4];
    let first = mac.fill(&stick, &songs, None).unwrap();
    for number in 1..=3 {
        let _ = fs::write(stick.join(format!("DECKS/LIBRARY.{number}")), "nothing");
    }
    assert!(matches!(read(&stick), Err(Problem::Damaged(_))));
    // One that was broken off has the right length and the wrong bytes.
    let one = music(&stick, &first.library.songs[1]);
    fs::write(&one, vec![0; fs::metadata(&one).unwrap().len() as usize]).unwrap();
    let filled = mac.fill(&stick, &songs, None).unwrap();
    assert_eq!((filled.copied, filled.kept), (1, 3));
    assert!(same_without_number(&filled.library, &first.library));
    assert_good(&stick, &filled, &songs);
}

/// Rule S9: when one of the libraries can't be read for a moment, nobody knows which files it names.
#[test]
fn an_unreadable_library_stops_the_fill() {
    let (mac, stick) = (Mac::new(3_000), Folder::new("unread"));
    (1..4).for_each(|last| _ = mac.fill(&stick, &[last, last + 1], None).unwrap());
    for name in ["LIBRARY.1", "LIBRARY.2", "LIBRARY.3", "LIBRARY.NR"] {
        let (path, away) = (stick.join("DECKS").join(name), stick.join("DECKS/AWAY"));
        fs::rename(&path, &away).unwrap();
        fs::create_dir(&path).unwrap();
        let before = files(&stick);
        let done = mac.fill(&stick, &[7, 8], None);
        assert!(matches!(done, Err(Problem::Stick(_))), "{name}: {done:?}");
        assert!(files(&stick) == before, "{name}: something was written");
        fs::remove_dir(&path).unwrap();
        fs::rename(&away, &path).unwrap();
    }
}

/// When the stick is full, a damaged waveform that can't be drawn again goes away. Then the stick is only full, and nobody
/// thinks that it is bad. One of an older drawing stays.
#[test]
fn a_full_stick_keeps_no_damaged_waveform() {
    let (mut mac, stick) = (Mac::new(3_000), Folder::new("full"));
    let songs = [1, 2, 3];
    mac.fill(&stick, &songs, None).unwrap();
    let place = |number| {
        let id = song(number).id.to_string();
        stick.join(format!("DECKS/WAVES/{}/{id}.WVF", id[..2].to_uppercase()))
    };
    let bytes = fs::read(place(2)).unwrap();
    fs::write(place(2), &bytes[..bytes.len() / 2]).unwrap();
    // One waveform is missing for a while, so not every step has all of them.
    (mac.drawing, mac.quick) = (2, true);
    let filled = mac.fill(&stick, &songs, Some(1_000)).unwrap();
    assert!(filled.missing > 0 && filled.failed.is_empty() && filled.library.songs.len() == 3);
    let checked = look(&stick);
    assert!(checked.is_good(), "{:?}", checked.waves);
    assert_eq!(checked.without_wave, [song(2).id]);
    assert!(place(1).exists() && !place(2).exists());
    // With room again, everything comes.
    let filled = mac.fill(&stick, &songs, None).unwrap();
    assert_good(&stick, &filled, &songs);
}

/// Two songs with the same name, the same first signs of the id, and once the same song twice.
#[test]
fn songs_that_look_the_same() {
    let (mac, stick) = (Mac::new(3_000), Folder::new("same"));
    let mut load = mac.load(&[1, 2, 3, 3], &|id| drawn(id, 1), &|_, _| true);
    let mut id = load.library.songs[0].id;
    id.0[15] ^= 1;
    load.library.songs[1] = Song { id, ..load.library.songs[0].clone() };
    let (go, mut quiet) = (AtomicBool::new(false), |_: Step| {});
    for copied in [3, 0, 0, 0] {
        let filled = fill(&Ready::test_folder(&stick).unwrap(), &load, &go, &mut quiet).unwrap();
        assert_eq!((filled.copied, filled.kept, filled.library.songs.len()), (copied, 3 - copied, 4));
        let places: Vec<&str> = filled.library.songs.iter().map(|song| song.place.as_str()).collect();
        assert!(places[0] != places[1] && places[1].contains("-2]") && places[2] == places[3], "{places:?}");
        assert_eq!(fs::read(music(&stick, &filled.library.songs[1])).unwrap(), mac.bytes(2));
        assert!(look(&stick).is_good());
    }
}

/// Rule S12: tags can hold anything, and nothing leaves our folder.
#[test]
fn strange_tags() {
    let (mac, stick) = (Mac::new(300), Folder::new("tags"));
    let tags = [
        ("../../../..", "../x"),
        ("/etc", "passwd"),
        ("CON", ""),
        ("", ""),
        ("a\0b", "c\nd"),
        ("ÉTÉ", "x. . ."),
        ("été", "X"),
        ("東京".repeat(200).leak() as &str, "🎧"),
    ];
    let songs: Vec<u64> = (0..tags.len() as u64).collect();
    let mut load = mac.load(&songs, &|_| None, &|_, _| true);
    for (song, (artist, title)) in load.library.songs.iter_mut().zip(tags) {
        (song.artist, song.title) = (artist.into(), title.into());
    }
    let ready = Ready::test_folder(&stick).unwrap();
    let filled = fill(&ready, &load, &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert!(filled.failed.is_empty() && look(&stick).is_good(), "{:?}", filled.failed);
    let names: Vec<PathBuf> = files(&stick).into_keys().collect();
    assert!(names.iter().all(|name| name.starts_with("DECKS")), "{names:?}");
    // A library that wants to lead out of the stick doesn't.
    for place in ["/etc/passwd", "../../x", "DECKS/../../x"] {
        let song = Song { place: place.into(), ..filled.library.songs[0].clone() };
        let path = music(&stick, &song);
        assert!(path.starts_with(&*stick) && !path.to_str().unwrap().contains(".."), "{path:?}");
    }
}

/// Many days with random songs, room, stops and damage. After each one, everything is right.
#[test]
fn random_days() {
    for seed in seeds(400, rounds(8, 100)) {
        let mut rng = Rng(seed);
        let (mut mac, stick) = (Mac::new(200_000), Folder::new("days"));
        for day in 0..12 {
            let songs: Vec<u64> = (0..24).filter(|_| rng.chance(50)).collect();
            mac.drawing = 1 + rng.below(2) as u8;
            let limit = rng.chance(40).then(|| 8_700_000 + size(&stick).min(2_000_000) + rng.below(800_000) as u64);
            let stop_at = if rng.chance(30) { rng.below(60) } else { usize::MAX };
            let mut names: Vec<PathBuf> = files(&stick).into_iter().filter(|f| f.1.is_some()).map(|f| f.0).collect();
            names.retain(|name| rng.chance(3) && !name.to_str().unwrap().contains("LIBRARY"));
            for name in &names {
                let bytes = fs::read(stick.join(name)).unwrap();
                fs::write(stick.join(name), &bytes[..rng.below(bytes.len())]).unwrap();
            }
            let drawing = mac.drawing;
            let wave = move |id: AudioId| drawn(id, drawing);
            let load = mac.load(&songs, &wave, &|_, _| true);
            let (stop, mut steps) = (AtomicBool::new(false), 0);
            let ready = Ready::test_folder(&stick).unwrap();
            let filled = fill_limited(&ready, &load, &[], limit, &stop, &mut |_| {
                steps += 1;
                stop.store(steps > stop_at, Ordering::Relaxed);
            });
            let why = format!("seed {seed}, day {day}");
            let filled = filled.unwrap_or_else(|problem| panic!("{why}: {problem:?}"));
            if filled.stopped && filled.kept + filled.copied == 0 && !names.is_empty() {
                continue; // It was stopped before it could repair anything.
            }
            if read(&stick) == Err(Problem::Nothing) {
                assert!(filled.stopped && filled.library == Library::default(), "{why}");
                continue;
            }
            let checked = look(&stick);
            if !filled.stopped {
                assert!(checked.is_good(), "{why}: {checked:?}");
                assert_eq!(filled.library.songs.len() + filled.failed.len(), songs.len(), "{why}");
                assert_eq!(filled.failed.is_empty(), filled.missing == 0, "{why}: {:?}", filled.failed);
            }
            assert!(checked.read.library == filled.library, "{why}");
        }
    }
}

/// The program that gets killed. It does nothing in a normal run of the tests.
#[test]
fn child() {
    let Ok(stick) = std::env::var("FILL_STICK") else { return };
    let mac = PathBuf::from(std::env::var("FILL_MAC").unwrap());
    let songs: Vec<u64> = (4..16).collect();
    let library = Library {
        decoder: 3,
        songs: songs.iter().map(|&number| song(number)).collect(),
        playlists: vec![Playlist { name: "All".into(), songs: (0..12).chain([0]).collect() }],
        ..Library::default()
    };
    let files = songs.iter().map(|number| mac.join(format!("{number}.mp3"))).collect();
    let load = Load { library, files, wave: &|id| drawn(id, 2), still: &|_, _| true, last: 0 };
    let ready = Ready::test_folder(Path::new(&stick)).unwrap();
    println!("\n@go");
    let limit = std::env::var("FILL_LIMIT").ok().map(|limit| limit.parse().unwrap());
    let how = How { limit, whole: std::env::var_os("FILL_WHOLE").is_some(), ..How::default() };
    fill_as(&ready, &load, how, &AtomicBool::new(false), &mut |_| {}).unwrap();
    println!("@ok");
}

/// Rule S10: killed at any moment, every library has its files. The next fill ends with exactly the same stick as one
/// that was never killed.
#[test]
fn a_killed_fill_goes_on() {
    let mut mac = Mac::new(400_000);
    let (old, new): (Vec<u64>, Vec<u64>) = ((0..8).collect(), (4..16).collect());
    mac.load(&new, &|_| None, &|_, _| true);
    let start = Folder::new("start");
    mac.fill(&start, &old, None).unwrap();
    let whole = files(&start);
    let mut rng = Rng(seeds(410, 1).start);
    // With enough room, and so full that the old songs have to go first.
    let tight = 8_750_000 + new.iter().map(|&number| mac.bytes(number).len() as u64).sum::<u64>();
    // The last time all or nothing (rule S10a).
    for (limit, whole_or_not) in [(None, false), (Some(tight), false), (None, true)] {
        (mac.drawing, mac.quick) = (2, false);
        let stick = Folder::new("killed");
        let put_back = || common::put(&stick, &whole);
        put_back();
        let wanted = mac.fill(&stick, &new, limit).unwrap();
        assert_good(&stick, &wanted, &new);
        let wanted_files = long_files(&stick);
        mac.quick = true;
        let (mut middle, mut before, mut after) = (0, 0, 0);
        let many = rounds(25, 250);
        // How long it takes on this computer when nobody kills it, in µs. The first round finds it out. When that one was
        // slow by chance, most kills would come too late: so each round corrects it.
        let mut whole_time = None;
        for round in 0..=many {
            put_back();
            let mut child = Command::new(std::env::current_exe().unwrap());
            child.args(["--exact", "child", "--nocapture"]).stdout(Stdio::piped()).stderr(Stdio::null());
            child.env("FILL_STICK", &*stick).env("FILL_MAC", &*mac.folder);
            limit.map(|limit| child.env("FILL_LIMIT", limit.to_string()));
            whole_or_not.then(|| child.env("FILL_WHOLE", "yes"));
            let mut child = child.spawn().unwrap();
            let mut said = BufReader::new(child.stdout.take().unwrap());
            let mut text = String::new();
            while !text.contains("@go") {
                assert!(said.read_line(&mut text).unwrap() > 0, "the child never began: {text}");
            }
            let begun = Instant::now();
            if let Some(time) = whole_time {
                std::thread::sleep(Duration::from_micros(rng.below(time as usize) as u64));
                child.kill().unwrap();
            }
            child.wait().unwrap();
            let time = *whole_time.get_or_insert(begun.elapsed().as_micros() as f64);
            said.read_to_string(&mut text).unwrap();
            let too_late = text.contains("@ok");
            whole_time = Some((time * if too_late { 0.9 } else { 1.03 }).max(1_000.0));
            assert_all_files_are_there(&stick);
            let now = read(&stick).unwrap_or_else(|problem| panic!("round {round}: {problem:?}")).library;
            match now.songs.len() {
                8 => before += 1,
                12 => after += 1,
                some => assert!(!whole_or_not, "round {round}: a player finds {some} songs"),
            }
            middle += u64::from(!too_late);
            let filled = mac.fill(&stick, &new, limit).unwrap();
            assert!(same_without_number(&filled.library, &wanted.library), "round {round}");
            let files = long_files(&stick);
            // Which of its two names a new waveform gets, depends on what the killed program had begun.
            let [files, wanted_files] = [&files, &wanted_files].map(|files| {
                let one_name = |(name, bytes): (&PathBuf, &Option<Vec<u8>>)| {
                    let wave = name.extension().is_some_and(|ending| ending == "WV2");
                    (if wave { name.with_extension("WVF") } else { name.clone() }, bytes.clone())
                };
                files.iter().map(one_name).collect::<Vec<_>>()
            });
            // On a full stick, the number of small libraries that were published depends on the moment.
            assert!(files == wanted_files || limit.is_some(), "round {round}: {files:?}");
            assert_good(&stick, &filled, &new);
        }
        println!("{middle} of {many} killed in the middle, {before} with the old library, {after} with the new one");
        assert!(middle > many / 4, "{middle}");
    }
}

/// Rule S10a, as a player sees it: the library in use is the one from before, or the new one with everything. Never less.
fn assert_old_or_new(top: &Path, old: &[u64], new: &[u64], why: &str) {
    let found: Vec<AudioId> = read(top).unwrap().library.songs.iter().map(|song| song.id).collect();
    let is = |songs: &[u64]| found == songs.iter().map(|&number| song(number).id).collect::<Vec<_>>();
    assert!(is(old) || is(new), "{why}: a player finds {} songs", found.len());
}

fn whole(top: &Path, load: &Load, limit: Option<u64>, stop: &AtomicBool, tell: &mut dyn FnMut(Step)) -> Filled {
    let how = How { whole: true, limit, ..How::default() };
    fill_as(&Ready::test_folder(top).unwrap(), load, how, stop, tell).unwrap()
}

/// Rule S10a: a stop at any moment changes nothing for a player. What was copied isn't copied again.
#[test]
fn all_or_nothing_after_a_stop() {
    let mac = Mac::new(3_000);
    // Songs come, songs go, and one stays.
    let (old, new) = ([1, 2, 3], [3, 4, 5, 6]);
    let wave = |id: AudioId| drawn(id, 1);
    let mut stopped = 0;
    for moment in 1.. {
        let stick = Folder::new("whole");
        let before = mac.fill(&stick, &old, None).unwrap();
        let (stop, mut steps) = (AtomicBool::new(false), 0);
        let filled = whole(&stick, &mac.load(&new, &wave, &|_, _| true), None, &stop, &mut |_| {
            // The same as a power cut here: the player finds what is there now.
            assert_old_or_new(&stick, &old, &new, &format!("moment {moment}, step {steps}"));
            assert_all_files_are_there(&stick);
            steps += 1;
            stop.store(steps >= moment, Ordering::Relaxed);
        });
        assert_eq!(filled.stopped, filled.old_stays);
        if filled.stopped {
            assert_eq!((read(&stick).unwrap().older, &filled.library), (false, &before.library), "moment {moment}");
            assert!(look(&stick).is_good());
            stopped += 1;
        }
        let copied = filled.copied;
        let last = whole(&stick, &mac.load(&new, &wave, &|_, _| true), None, &AtomicBool::new(false), &mut |_| {});
        assert!(!last.old_stays && (!filled.stopped || last.copied == 3 - copied), "moment {moment}: {last:?}");
        assert_good(&stick, &last, &new);
        if steps < moment {
            break;
        }
    }
    assert!(stopped > 8, "{stopped}");
}

/// Rule S10a: a song that is gone or changed on the Mac, for example because its disk was pulled out in the middle.
#[test]
fn all_or_nothing_when_a_song_cant_be_copied() {
    let (mac, stick) = (Mac::new(3_000), Folder::new("fails"));
    let (old, new) = ([1, 2, 3], [3, 4, 5, 6]);
    let before = mac.fill(&stick, &old, None).unwrap();
    let wave = |id: AudioId| drawn(id, 1);
    let go = AtomicBool::new(false);
    let bad = song(5).id;
    let changed = whole(&stick, &mac.load(&new, &wave, &|id, _| id != bad), None, &go, &mut |_| {});
    let load = mac.load(&new, &wave, &|_, _| true);
    fs::remove_file(mac.file(5)).unwrap();
    let gone = whole(&stick, &load, None, &go, &mut |_| {});
    for filled in [changed, gone] {
        assert!(filled.old_stays && !filled.stopped && filled.missing == 0, "{filled:?}");
        assert_eq!(filled.failed.iter().map(|failed| failed.0).collect::<Vec<_>>(), [bad]);
        assert_eq!(filled.library, before.library);
        assert!(look(&stick).is_good());
    }
    let last = whole(&stick, &mac.load(&new, &wave, &|_, _| true), None, &go, &mut |_| {});
    assert_eq!(last.copied, 1);
    assert_good(&stick, &last, &new);
}

/// Rule S10a on a full stick: only the songs of the libraries before the present one go. When that isn't enough, nothing
/// is copied, and the owner hears how much is missing.
#[test]
fn all_or_nothing_on_a_full_stick() {
    let mac = Mac { longest: 900_000, ..Mac::new(0) };
    let bytes = |songs: &[u64]| songs.iter().map(|&number| mac.bytes(number).len() as u64).sum::<u64>();
    let (first, old, new): (Vec<u64>, Vec<u64>, Vec<u64>) = ((0..10).collect(), (10..20).collect(), (18..28).collect());
    let wave = |id: AudioId| drawn(id, 1);
    let go = AtomicBool::new(false);
    let extra = 8_900_000;
    let stick = Folder::new("full");
    mac.fill(&stick, &first, None).unwrap();
    let before = mac.fill(&stick, &old, None).unwrap();
    let same = |now: &Library| same_without_number(now, &before.library);

    // Room for the old songs, and for half of the new ones.
    let small = bytes(&old) + bytes(&new[2..]) / 2 + extra;
    let mut copying = 0;
    let filled = whole(&stick, &mac.load(&new, &wave, &|_, _| true), Some(small), &go, &mut |step| {
        copying += usize::from(matches!(step, Step::Copying { .. }));
        assert!(same(&read(&stick).unwrap().library));
        assert_all_files_are_there(&stick);
    });
    assert!(filled.old_stays && filled.missing > 0 && copying == 0 && same(&filled.library), "{filled:?}");
    assert!(filled.failed[0].1.contains("There is no room"));
    assert!(look(&stick).is_good());

    // The number is right. The first songs have to go for it, and the old ones stay until the end.
    let more = small + filled.missing;
    mac.fill(&stick, &first, None).unwrap();
    let before = mac.fill(&stick, &old, None).unwrap();
    let filled = whole(&stick, &mac.load(&new, &wave, &|_, _| true), Some(more), &go, &mut |step| {
        assert!(size(&stick) <= more.max(bytes(&first) + bytes(&old) + extra), "it took more than there is");
        assert_all_files_are_there(&stick);
        if matches!(step, Step::Copying { .. }) {
            assert!(same_without_number(&read(&stick).unwrap().library, &before.library));
        }
    });
    assert_good(&stick, &filled, &new);
    assert!(!filled.old_stays && filled.missing == 0);
}

/// Rule S10a when all of it seemed to fit, and then the room goes while it copies: files take more room than their length,
/// and another program can write on the stick. The first songs go for it, and when that isn't enough, the old ones stay.
#[test]
fn all_or_nothing_when_the_room_goes_in_the_middle() {
    let mac = Mac { longest: 900_000, ..Mac::new(0) };
    let bytes = |songs: &[u64]| songs.iter().map(|&number| mac.bytes(number).len() as u64).sum::<u64>();
    let (first, old, new): (Vec<u64>, Vec<u64>, Vec<u64>) = ((0..10).collect(), (10..20).collect(), (20..30).collect());
    let wave = |id: AudioId| drawn(id, 1);
    for (taken, fits) in [(bytes(&first) / 2, true), (bytes(&first) + bytes(&new), false)] {
        let stick = Folder::new("taken");
        mac.fill(&stick, &first, None).unwrap();
        mac.fill(&stick, &old, None).unwrap();
        let limit = size(&stick) + bytes(&new) + 8_800_000;
        let mut copying = 0;
        let filled =
            whole(&stick, &mac.load(&new, &wave, &|_, _| true), Some(limit), &AtomicBool::new(false), &mut |step| {
                assert_old_or_new(&stick, &old, &new, &format!("{fits}, {step:?}"));
                assert_all_files_are_there(&stick);
                if let Step::Copying { number: 3, .. } = step {
                    fs::write(stick.join("DECKS/other"), vec![0; taken as usize]).unwrap();
                }
                copying += usize::from(matches!(step, Step::Copying { .. }));
            });
        assert!(copying > 2, "it saw too early that there is no room");
        assert_eq!((filled.old_stays, filled.missing > 0), (!fits, !fits), "{filled:?}");
        if fits {
            assert_good(&stick, &filled, &new);
        } else {
            assert_old_or_new(&stick, &old, &old, "after it");
            assert!(look(&stick).is_good());
        }
    }
}

/// Rule S10a while a damaged file is repaired. The library in use names it, and a deck can still play it. So the repaired
/// one goes beside it, whatever ends the copy.
#[test]
fn all_or_nothing_while_a_file_is_repaired() {
    let (mac, stick) = (Mac::new(3_000_000), Folder::new("repair-whole"));
    let songs = [1, 2, 3];
    let before = mac.fill(&stick, &songs, None).unwrap();
    let bad = &before.library.songs[1];
    let path = music(&stick, bad);
    let mut bytes = fs::read(&path).unwrap();
    bytes[10] ^= 1;
    fs::write(&path, &bytes).unwrap();
    let damaged = files(&stick);
    let (wave, wrong) = (|id: AudioId| drawn(id, 1), [bad.id]);
    let try_it = |still: &dyn Fn(AudioId, &Path) -> bool, stop_at: usize| {
        let (stop, mut steps) = (AtomicBool::new(false), 0);
        let how = How { whole: true, wrong: &wrong, ..How::default() };
        let load = mac.load(&songs, &wave, still);
        fill_as(&Ready::test_folder(&stick).unwrap(), &load, how, &stop, &mut |step| {
            assert_eq!(fs::read(&path).unwrap(), bytes, "{step:?}");
            steps += usize::from(matches!(step, Step::Copying { .. }));
            stop.store(steps >= stop_at, Ordering::Relaxed);
        })
        .unwrap()
    };
    for stop_at in [1, 2, usize::MAX] {
        // The last one isn't stopped. The song has changed on the Mac.
        let filled = try_it(&|id, _| id != bad.id, stop_at);
        assert!(filled.old_stays && filled.stopped == (stop_at < usize::MAX), "{filled:?}");
        assert_eq!(files(&stick), damaged, "stopped at {stop_at}");
    }
    let filled = try_it(&|_, _| true, usize::MAX);
    assert!(!filled.old_stays && filled.copied == 1 && filled.library.songs[1].place != bad.place, "{filled:?}");
    assert_good(&stick, &filled, &songs);
    // No library may name the damaged one any more: when the newest list or the new file is lost, it would come back.
    assert!(!path.exists() && each_copy(&stick).iter().all(|library| library.songs[1].place != bad.place));
    for lost in ["list", "file"] {
        if lost == "list" {
            let newest = read(&stick).unwrap().library.number;
            let list = (1..=3).map(|n| stick.join(format!("DECKS/LIBRARY.{n}"))).find(|path| {
                let old = fs::read(path).unwrap();
                fs::write(path, &old[..old.len() - 1]).unwrap();
                let found = read(&stick).unwrap().library.number != newest;
                fs::write(path, old).unwrap();
                found
            });
            fs::write(list.unwrap(), "lost").unwrap();
        } else {
            fs::remove_file(music(&stick, &read(&stick).unwrap().library.songs[1])).unwrap();
        }
        let load = mac.load(&songs, &wave, &|_, _| true);
        let filled = whole(&stick, &load, None, &AtomicBool::new(false), &mut |_| {});
        assert_eq!(filled.copied, usize::from(lost == "file"), "{lost}");
        assert_good(&stick, &filled, &songs);
    }

    // A file with another length is seen without a list.
    let short = music(&stick, &read(&stick).unwrap().library.songs[0]);
    fs::write(&short, "short").unwrap();
    let stop = AtomicBool::new(false);
    let filled = whole(&stick, &mac.load(&songs, &wave, &|_, _| true), None, &stop, &mut |step| {
        stop.store(matches!(step, Step::Copying { .. }), Ordering::Relaxed);
    });
    assert!(filled.old_stays && fs::read(&short).unwrap() == b"short");
    let filled = whole(&stick, &mac.load(&songs, &wave, &|_, _| true), None, &AtomicBool::new(false), &mut |_| {});
    assert_good(&stick, &filled, &songs);
}

/// A song leaves, and its file waits for the older libraries. It is damaged there, where no `check` looks. Then the song
/// comes back.
#[test]
fn a_song_that_comes_back_is_compared() {
    let (mac, stick) = (Mac::new(3_000), Folder::new("back"));
    let first = mac.fill(&stick, &[1, 2], None).unwrap();
    mac.fill(&stick, &[1], None).unwrap();
    let path = music(&stick, &first.library.songs[1]);
    let mut bytes = fs::read(&path).unwrap();
    bytes[0] ^= 1;
    fs::write(&path, bytes).unwrap();
    let load = mac.load(&[1, 2], &|id| drawn(id, 1), &|_, _| true);
    let filled = fill(&Ready::test_folder(&stick).unwrap(), &load, &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert_good(&stick, &filled, &[1, 2]);
}

/// The disk of a computer needs some room for everything else. What was copied before a stop counts as there.
#[test]
fn some_room_stays_free() {
    let (mac, stick) = (Mac::new(3_000), Folder::new("leave"));
    let (wave, ready) = (|id: AudioId| drawn(id, 1), Ready::test_folder(&stick).unwrap());
    let before = mac.fill(&stick, &[1], None).unwrap();
    let load = mac.load(&[1, 2, 3], &wave, &|_, _| true);
    let how = How { whole: true, leave: u64::MAX, ..How::default() };
    let filled = fill_as(&ready, &load, how, &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert!(filled.old_stays && filled.missing > 0 && filled.library == before.library, "{filled:?}");
    let there = || [1, 2, 3].map(|n| waits(&stick, &song(n), &mac.file(n), mac.bytes(n).len() as u64));
    assert_eq!(there(), [true, false, false]);
    let stop = AtomicBool::new(false);
    whole(&stick, &load, None, &stop, &mut |step| {
        stop.store(matches!(step, Step::Copying { number: 2, .. }), Ordering::Relaxed);
    });
    assert_eq!(there(), [true, true, false]);
    assert!(!waits(&stick, &song(2), &mac.file(2), 1));
}

/// No stick can ever hold this song. It would keep all the others away for ever.
#[test]
fn all_or_nothing_without_a_song_that_is_too_long() {
    let (mac, stick) = (Mac::new(3_000), Folder::new("long"));
    let (wave, go) = (|id: AudioId| drawn(id, 1), AtomicBool::new(false));
    mac.fill(&stick, &[1, 2], None).unwrap();
    // It takes no room on this disk.
    fs::File::create(mac.file(9)).unwrap().set_len(LONGEST + 1).unwrap();
    let ids = |all: &[u64]| all.iter().map(|&number| song(number).id).collect::<Vec<_>>();
    let there = |filled: &Filled| filled.library.songs.iter().map(|song| song.id).collect::<Vec<_>>();
    let filled = whole(&stick, &mac.load(&[2, 9, 3], &wave, &|_, _| true), None, &go, &mut |_| {});
    assert!(!filled.old_stays && filled.failed.len() == 1 && filled.failed[0].1.contains("4 GB"), "{filled:?}");
    assert_eq!((filled.failed[0].0, there(&filled)), (song(9).id, ids(&[2, 3])));
    assert!(look(&stick).is_good());
    // Another reason still counts.
    let changed = song(4).id;
    let filled = whole(&stick, &mac.load(&[2, 9, 4], &wave, &|id, _| id != changed), None, &go, &mut |_| {});
    assert!(filled.old_stays && filled.failed.len() == 2 && there(&filled) == ids(&[2, 3]), "{filled:?}");
}

/// Nothing is there that could stay. So what got there is of use.
#[test]
fn all_or_nothing_begins_on_an_empty_stick_with_what_got_there() {
    let (mac, stick) = (Mac::new(3_000), Folder::new("empty"));
    let (stop, wave) = (AtomicBool::new(false), |id: AudioId| drawn(id, 1));
    let filled = whole(&stick, &mac.load(&[1, 2, 3, 4], &wave, &|_, _| true), None, &stop, &mut |step| {
        stop.store(matches!(step, Step::Copying { number: 3, .. }), Ordering::Relaxed);
    });
    assert!(filled.stopped && !filled.old_stays);
    assert_eq!(filled.library.songs.len(), 2);
    assert!(look(&stick).is_good());
}

/// Rule S10a on many days with random songs, room, stops, songs that fail, and damaged files.
#[test]
fn random_days_all_or_nothing() {
    let (mut stayed, mut done) = (0, 0);
    for seed in seeds(430, rounds(8, 100)) {
        let mut rng = Rng(seed);
        let (mut mac, stick) = (Mac::new(200_000), Folder::new("whole-days"));
        for day in 0..12 {
            let why = format!("seed {seed}, day {day}");
            let songs: Vec<u64> = (0..24).filter(|_| rng.chance(50)).collect();
            mac.drawing = 1 + rng.below(2) as u8;
            let limit = rng.chance(40).then(|| 8_700_000 + size(&stick) / 2 + rng.below(2_500_000) as u64);
            let stop_at = if rng.chance(30) { rng.below(60) } else { usize::MAX };
            let bad = rng.chance(20).then(|| song(rng.below(24) as u64).id);
            let drawing = mac.drawing;
            let wave = move |id: AudioId| drawn(id, drawing);
            let still = move |id: AudioId, _: &Path| Some(id) != bad;
            let load = mac.load(&songs, &wave, &still);
            let before = read(&stick).ok().map(|read| read.library);
            let (stop, mut steps) = (AtomicBool::new(false), 0);
            // Another program writes on the stick, and takes it away again before the next day.
            let other = rng.chance(30).then(|| (rng.below(40), rng.below(3_000_000)));
            let filled = whole(&stick, &load, limit, &stop, &mut |_| {
                steps += 1;
                if let Some((_, long)) = other.filter(|(at, _)| *at == steps && stick.join("DECKS").is_dir()) {
                    fs::write(stick.join("DECKS/other"), vec![0; long]).unwrap();
                }
                stop.store(steps > stop_at, Ordering::Relaxed);
                if let Some(before) = &before {
                    let now = read(&stick).unwrap().library;
                    let is_new = now.songs.len() == songs.len()
                        && now.songs.iter().zip(&songs).all(|(s, n)| s.id == song(*n).id);
                    assert!(is_new || same_without_number(&now, before), "{why}");
                }
                assert_all_files_are_there(&stick);
            });
            let _ = fs::remove_file(stick.join("DECKS/other"));
            let now = read(&stick).map(|read| read.library).unwrap_or_default();
            assert!(now == filled.library, "{why}");
            if let Some(before) = before {
                let whole = !filled.stopped && filled.missing == 0 && filled.failed.is_empty();
                assert_eq!(filled.old_stays, !whole, "{why}");
                assert!(whole || same_without_number(&now, &before), "{why}");
                assert!(!whole || now.songs.len() == songs.len(), "{why}");
                (stayed, done) = (stayed + usize::from(!whole), done + usize::from(whole));
            }
            assert!(now.number == 0 || look(&stick).is_good(), "{why}");
        }
    }
    assert!(stayed > 10 && done > 10, "{stayed} stayed, {done} done");
}
