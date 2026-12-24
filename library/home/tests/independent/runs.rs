//! Rules A1 to A7 and C1 to C8, one at a time.

use crate::common::{Fake, Folder, Short, answer, grid, prepare, song, sorted, wav, write_songs};
use decks_analyse::{Analyser, Answer, DECODER, beats, key, wave};
use decks_home::{Home, Problem};
use decks_types::{Correction, Device, Field, Key, Stamp, What};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Rule A1.
#[test]
fn the_number_of_threads_changes_no_answer() {
    let folder = Folder::new("threads");
    let ids = write_songs(&folder, 24);
    let mut wanted = None;
    for threads in [1, 2, 5, 16] {
        let now = Mutex::new(BTreeMap::<i16, usize>::new());
        let most = AtomicUsize::new(0);
        let slow = |name: &'static str| {
            let (now, most) = (&now, &most);
            Fake::new(name, 1, move |song, version| {
                let songs = {
                    let mut now = now.lock().unwrap();
                    *now.entry(song).or_default() += 1;
                    now.len()
                };
                most.fetch_max(songs, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(1 + (song as u64 * 7) % 9));
                let mut now = now.lock().unwrap();
                *now.get_mut(&song).unwrap() -= 1;
                now.retain(|_, runs| *runs > 0);
                drop(now);
                if song == 5 {
                    panic!("five")
                }
                Ok(answer(name, song, version, 0))
            })
        };
        let all = [slow("beats"), slow("key"), slow("wave")];
        let mut master = Home::open(&folder.join(format!("master {threads}"))).unwrap();
        master.look(&folder.music()).unwrap();
        let mut told = vec![];
        let analysers: Vec<&dyn Analyser> = all.iter().map(|one| one as &dyn Analyser).collect();
        let go = AtomicBool::new(false);
        let report = master.prepare(&analysers, threads, &go, &mut |done, of, _| told.push((done, of))).unwrap();
        assert!(!report.stopped);
        let most = most.load(Ordering::Relaxed);
        assert!(most <= threads && (threads == 1 || most > 1), "{most} songs at once with {threads} threads");
        assert!(told.is_sorted() && told.iter().all(|(done, of)| done <= of && *of == 24), "{told:?}");
        assert_eq!(told.last(), Some(&(24, 24)));
        let waves: Vec<_> = ids.iter().map(|id| master.wave(*id).unwrap()).collect();
        let got = (master.library(), waves, sorted(report.done), sorted(report.failed));
        assert_eq!(got.2.len(), 23 * 3);
        assert!(*wanted.get_or_insert(got.clone()) == got, "{threads} threads give something else");
    }
}

/// Rule A3.
#[test]
fn a_failure_is_written_down_and_not_tried_again() {
    let folder = Folder::new("failure");
    let ids = write_songs(&folder, 8);
    let fail = |song: i16, version: u32| {
        match (song, version) {
            (2, 1) => return Err("no beat in two".to_string()),
            (3, 1) => panic!("three broke"),
            (4, 1) => panic!("four broke {}", song * 10),
            (5, 1) => std::panic::panic_any(42),
            (6, 1) => _ = [1, 2, 3][std::hint::black_box(song as usize)],
            _ => {}
        }
        Ok(answer("beats", song, version, 0))
    };
    let mut master = folder.master();
    master.look(&folder.music()).unwrap();
    let (beats, key) = (Fake::new("beats", 1, fail), Fake::good("key", 1));
    let report = prepare(&mut master, &[&beats, &key], 3);
    let failed: BTreeMap<_, _> = report.failed.iter().map(|(id, name, why)| ((*id, &**name), &**why)).collect();
    assert_eq!(failed.len(), 5, "{failed:?}");
    for (song, text) in [(2, "no beat in two"), (3, "three broke"), (4, "four broke 40"), (5, ""), (6, "out of bounds")]
    {
        let why = failed[&(ids[song - 1], "beats")];
        assert!(!why.is_empty() && why.contains(text), "song {song}: {why:?}");
    }
    prepare(&mut master, &[&beats, &key], 3);
    assert_eq!(sorted(beats.ran()), [1, 2, 3, 4, 5, 6, 7, 8], "each one once, in two runs");
    assert_eq!(sorted(key.ran()), [1, 2, 3, 4, 5, 6, 7, 8], "the other analyser has all its answers");

    drop(master);
    let mut master = folder.master();
    prepare(&mut master, &[&beats, &key], 3);
    assert_eq!(beats.ran(), [], "a new start is no reason to try again");
    master.forget_failures().unwrap();
    prepare(&mut master, &[&beats, &key], 3);
    assert_eq!((beats.ran(), key.ran()), (vec![2, 3, 4, 5, 6], vec![]), "the owner asked");
    let newer = Fake::new("beats", 2, fail);
    let report = prepare(&mut master, &[&newer, &key], 3);
    assert_eq!((newer.ran().len(), key.ran().len(), report.failed.len()), (8, 0, 0));
}

/// Rule A5.
#[test]
fn a_new_version_replaces_only_its_own_answers() {
    let folder = Folder::new("version");
    let ids = write_songs(&folder, 4);
    let mut master = folder.master();
    master.look(&folder.music()).unwrap();
    prepare(&mut master, &[&Fake::good("beats", 1), &Fake::good("key", 1), &Fake::good("wave", 1)], 2);
    let old = master.library().songs;
    // Version 2 fails for some, and is stopped for others. The old answers still count there.
    let stop = AtomicBool::new(false);
    let beats = Fake::new(
        "beats",
        2,
        |song, version| {
            if song == 1 { Err("no".into()) } else { Ok(answer("beats", song, version, 0)) }
        },
    );
    let key = Fake::good("key", 1);
    let halfway = |done: usize, _: usize, _: &str| {
        if done >= 2 {
            stop.store(true, Ordering::Relaxed)
        }
    };
    let report = master.prepare(&[&beats, &key], 1, &stop, &mut { halfway }).unwrap();
    assert!(report.stopped && key.ran().is_empty());
    let ran = beats.ran();
    assert!(!ran.is_empty() && ran.len() < 4, "{ran:?}");
    for (new, old) in master.library().songs.iter().zip(&old) {
        let number = 1 + ids.iter().position(|id| *id == new.id).unwrap() as i16;
        let version = if ran.contains(&number) && number != 1 { 2 } else { 1 };
        let Answer::Grid { grid, beats_doubt, bar_doubt } = answer("beats", number, version, 0) else { unreachable!() };
        assert_eq!((new.found_grid, new.beats_doubt, new.bar_doubt), (grid, beats_doubt, bar_doubt), "song {number}");
        assert_eq!((new.found_key, new.key_doubt, new.id), (old.found_key, old.key_doubt, old.id));
    }
    // A program that is older than the answers leaves them alone.
    prepare(&mut master, &[&beats], 2);
    let newest = master.library().songs;
    let older = Fake::good("beats", 1);
    prepare(&mut master, &[&older], 2);
    let without_failed = older.ran().into_iter().filter(|song| *song != 1).count();
    assert_eq!(without_failed, 0);
    let later = master.library().songs;
    assert!(later.iter().zip(&newest).all(|(a, b)| a.id == ids[0] || a == b));
}

/// Rule A6.
#[test]
fn stop_begins_no_new_song() {
    for threads in [1, 3] {
        let folder = Folder::new("stop");
        write_songs(&folder, 30);
        let mut master = folder.master();
        master.look(&folder.music()).unwrap();
        let stop = AtomicBool::new(true);
        let never = Fake::good("beats", 1);
        let report = master.prepare(&[&never], threads, &stop, &mut |_, _, _| {}).unwrap();
        assert!(report.stopped && never.ran().is_empty() && report.done.is_empty());

        stop.store(false, Ordering::Relaxed);
        let late = Mutex::new(BTreeSet::new());
        let begun = Mutex::new(BTreeSet::new());
        let slow = |name: &'static str| {
            let (late, begun, stop) = (&late, &begun, &stop);
            Fake::new(name, 1, move |song, version| {
                let new = begun.lock().unwrap().insert(song);
                // A song can begin in the moment that another one sets `stop`, so only later ones count.
                std::thread::sleep(Duration::from_millis(10));
                if stop.load(Ordering::Relaxed) && new && begun.lock().unwrap().len() > 7 + 2 * threads {
                    late.lock().unwrap().insert(song);
                }
                if begun.lock().unwrap().len() >= 7 {
                    stop.store(true, Ordering::Relaxed);
                }
                Ok(answer(name, song, version, 0))
            })
        };
        let all = [slow("beats"), slow("key")];
        let start = Instant::now();
        let report = master.prepare(&[&all[0], &all[1]], threads, &stop, &mut |_, _, _| {}).unwrap();
        assert!(report.stopped && start.elapsed() < Duration::from_secs(2));
        assert_eq!(*late.lock().unwrap(), BTreeSet::new());
        assert!(begun.lock().unwrap().len() <= 7 + 2 * threads);
        let ran =
            sorted(all[0].ran().into_iter().map(|s| (s, "beats")).chain(all[1].ran().into_iter().map(|s| (s, "key"))));
        assert_eq!(report.done.len(), ran.len(), "what was finished is saved");

        // The rest, and nothing twice.
        drop(master);
        let mut master = folder.master();
        let rest = [Fake::good("beats", 1), Fake::good("key", 1)];
        let report = prepare(&mut master, &[&rest[0], &rest[1]], threads);
        assert_eq!((report.done.len(), report.kept, report.stopped), (60 - ran.len(), ran.len(), false));
        let again =
            rest[0].ran().into_iter().map(|s| (s, "beats")).chain(rest[1].ran().into_iter().map(|s| (s, "key")));
        assert_eq!(sorted(again.chain(ran)).len(), 60);
    }
}

/// Rule A7.
#[test]
fn a_file_that_comes_back_is_known() {
    let folder = Folder::new("back");
    let ids = write_songs(&folder, 3);
    let mut master = folder.master();
    assert_eq!(sorted(master.look(&folder.music()).unwrap().new), sorted(ids.clone()));
    let beats = Fake::good("beats", 1);
    prepare(&mut master, &[&beats], 2);
    beats.ran();
    master.correct(ids[0], What::Grid(Some(grid(5)))).unwrap();
    let full = master.library();
    // The whole folder is gone, as when a disk isn't connected.
    fs::rename(folder.music(), folder.join("away")).unwrap();
    let _ = master.look(&folder.music());
    fs::create_dir(folder.music()).unwrap();
    assert_eq!(sorted(master.look(&folder.music()).unwrap().gone), sorted(ids.clone()));
    assert!(master.library().songs.is_empty());
    assert_eq!(master.history(ids[0], Field::Grid).unwrap().len(), 1);
    prepare(&mut master, &[&beats], 2);
    assert_eq!(master.correct(ids[1], What::Key(None)).unwrap().stamp.count, 2, "a song that is gone can be corrected");
    drop(master);
    let mut master = folder.master();
    fs::create_dir(folder.music().join("new")).unwrap();
    for number in 1..4 {
        let (from, to) = (folder.join(format!("away/{number}.wav")), folder.music().join(format!("new/ñ{number}.WAV")));
        fs::rename(from, to).unwrap();
    }
    let scan = master.look(&folder.music()).unwrap();
    assert_eq!((scan.new, scan.gone), (vec![], vec![]));
    prepare(&mut master, &[&beats], 2);
    assert_eq!(beats.ran(), [], "nothing is analysed again");
    let library = master.library();
    assert_eq!(library.corrections.len(), 2);
    let files = master.pack(None).unwrap().files;
    for song in &full.songs {
        let at = library.songs.iter().position(|new| new.id == song.id).unwrap();
        let new = &library.songs[at];
        assert_eq!((new.found_grid, new.beats_doubt, new.added), (song.found_grid, song.beats_doubt, song.added));
        assert!(files[at].starts_with(folder.music().join("new")), "{:?}", files[at]);
    }
}

/// The disk goes away between looking and analysing. That is no fault of the song.
#[test]
fn a_file_that_is_away_during_the_run() {
    let folder = Folder::new("away");
    write_songs(&folder, 3);
    let mut master = folder.master();
    master.look(&folder.music()).unwrap();
    fs::rename(folder.music(), folder.join("away")).unwrap();
    let beats = Fake::good("beats", 1);
    prepare(&mut master, &[&beats], 2);
    assert_eq!(beats.ran(), []);
    fs::rename(folder.join("away"), folder.music()).unwrap();
    master.look(&folder.music()).unwrap();
    prepare(&mut master, &[&beats], 2);
    assert_eq!(beats.ran(), [1, 2, 3], "the files are back");
}

/// Another song takes the name of an old one between looking and analysing. Its answers must not go to the old one.
#[test]
fn a_file_that_is_replaced_before_the_run() {
    let folder = Folder::new("replaced");
    let ids = write_songs(&folder, 2);
    let mut master = folder.master();
    master.look(&folder.music()).unwrap();
    fs::write(folder.music().join("1.wav"), song(2)).unwrap();
    prepare(&mut master, &[&Fake::good("wave", 1)], 1);
    let wave = master.wave(ids[0]).unwrap();
    let Answer::Wave(two) = answer("wave", 2, 1, 0) else { unreachable!() };
    assert_ne!(wave, Some(two), "song 1 has the answer of song 2");
}

/// The same before the stick is written: song 1 would be on the stick with the sound of song 3.
#[test]
fn a_file_that_is_replaced_before_the_library() {
    let folder = Folder::new("replaced");
    let ids = write_songs(&folder, 2);
    let mut master = folder.master();
    master.look(&folder.music()).unwrap();
    fs::write(folder.music().join("1.wav"), song(3)).unwrap();
    let songs = master.library().songs;
    assert!(songs.iter().all(|song| song.id != ids[0]), "song 1 is there");
    assert_eq!(master.pack(None).unwrap().left_out, [ids[0]], "and the owner hears of it");
}

/// Looking at a folder again, by itself, loses and doubles nothing.
#[test]
fn a_folder_inside_another() {
    let folder = Folder::new("inside");
    for (name, number) in [("a.wav", 1), ("in/b.wav", 2), ("in/deep/c.wav", 3), ("in/deep/d.wav", 4)] {
        let file = folder.music().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, song(number)).unwrap();
    }
    let mut master = folder.master();
    for name in ["in", "", "in/deep", "in", ""] {
        let scan = master.look(&folder.music().join(name)).unwrap();
        assert_eq!(scan.gone, [], "{name:?}");
    }
    assert_eq!(master.library().songs.len(), 4);
    fs::remove_file(folder.music().join("in/deep/c.wav")).unwrap();
    assert_eq!(master.look(&folder.music().join("in")).unwrap().gone.len(), 1);
    assert_eq!(master.library().songs.len(), 3);
    // Rule A7: another empty folder in the place of an added one can be what is left where a disk was. So its song stays.
    let (deep, disk) = (folder.music().join("in/deep"), folder.music().with_file_name("disk"));
    fs::rename(&deep, &disk).unwrap();
    fs::create_dir(&deep).unwrap();
    assert_eq!(master.look(&folder.music().join("in")).unwrap().gone.len(), 1);
    assert!(master.is_away(&deep).unwrap());
    assert_eq!(master.pack(None).unwrap().away.len(), 1);
    fs::remove_dir(&deep).unwrap();
    fs::rename(&disk, &deep).unwrap();
    // But a folder that the owner emptied is still the same one, and no disk is missing.
    fs::remove_file(deep.join("d.wav")).unwrap();
    assert!(!master.is_away(&deep).unwrap());
    assert_eq!(master.look(&folder.music().join("in")).unwrap().gone.len(), 2);
    assert_eq!((master.library().songs.len(), master.pack(None).unwrap().away.len()), (2, 0));
}

#[test]
fn only_music_is_listed() {
    let folder = Folder::new("listed");
    write_songs(&folder, 1);
    let music = folder.music();
    fs::write(music.join("notes.txt"), "text").unwrap();
    fs::write(music.join("cover.jpg"), [0xff; 50]).unwrap();
    fs::write(music.join("broken.mp3"), "no music").unwrap();
    fs::write(music.join("empty.flac"), "").unwrap();
    std::os::unix::fs::symlink(".", music.join("loop")).unwrap();
    std::os::unix::fs::symlink("nothing.wav", music.join("nowhere.wav")).unwrap();
    let mut master = folder.master();
    let scan = master.look(&music).unwrap();
    assert_eq!(scan.new.len(), 1);
    let names = sorted(scan.unreadable.iter().map(|(file, _)| file.file_name().unwrap().to_str().unwrap().to_string()));
    // A link to a folder isn't followed, and the owner hears it (rule A10).
    assert_eq!(names, ["broken.mp3", "empty.flac", "loop", "nowhere.wav"]);
    assert!(scan.unreadable.iter().all(|(_, why)| !why.is_empty()));
    assert_eq!(master.library().songs.len(), 1);
}

/// Rules C2, C3 and C6.
#[test]
fn the_owners_word_and_taking_it_back() {
    let folder = Folder::new("word");
    let id = write_songs(&folder, 1)[0];
    let mut master = folder.master();
    master.look(&folder.music()).unwrap();
    let said = What::Grid(Some(grid(500)));
    let first = master.correct(id, said).unwrap();
    let stamp = Stamp { count: 1, by: master.device() };
    assert_eq!(first, Correction { id, what: said, stamp, replaces: vec![], decoder: DECODER });
    for version in 1..4 {
        prepare(&mut master, &[&Fake::good("beats", version), &Fake::good("key", version)], 1);
        let shown = master.library().shown(&[])[0];
        assert_eq!((shown.grid, shown.beats_doubt, shown.grid_by_owner), (Some(grid(500)), false, true));
        assert!(!shown.key_by_owner);
    }
    master.correct(id, What::Found(Field::Grid)).unwrap();
    let Answer::Grid { grid: found, beats_doubt, .. } = answer("beats", 1, 3, 0) else { unreachable!() };
    let shown = master.library().shown(&[])[0];
    assert_eq!((shown.grid, shown.beats_doubt, shown.grid_by_owner), (found, beats_doubt, false));
    // Later on a player, then an old one that arrives last.
    let said = |what, by| {
        let stamp = Stamp { count: 9, by: Device(by) };
        Correction { id, what, stamp, replaces: vec![], decoder: DECODER }
    };
    let (later, old) = (said(What::Key(Some(Key::new(3, true))), 7), said(What::Key(None), 6));
    assert_eq!(master.take(&[later.clone(), later.clone()]).unwrap(), std::slice::from_ref(&later));
    assert_eq!(master.take(&[old.clone(), later.clone()]).unwrap(), [old]);
    assert_eq!(master.library().shown(&[])[0].key, Some(Key::new(3, true)));
    assert_eq!(master.correct(id, What::Key(None)).unwrap().stamp.count, 10);
    assert_eq!(master.library().shown(&[])[0].key, None);
    assert_eq!(master.history(id, Field::Key).unwrap().len(), 3);
    assert_eq!(master.history(id, Field::Grid).unwrap().len(), 2);
}

/// The limits of the types.
#[test]
fn odd_corrections_come_back() {
    let folder = Folder::new("odd");
    let id = write_songs(&folder, 1)[0];
    let mut master = folder.master();
    master.look(&folder.music()).unwrap();
    let with = |bpm, first| What::Grid(Some(decks_types::Grid { bpm, first, bar: true }));
    let whats = [with(1.0, 0.0), with(1000.0, 1e6), with(120.0, 5e-324), What::Grid(None)];
    // The trial also took counts up to the last number of all. With those, the owner could never correct anything again.
    let counts = [1, u64::from(u32::MAX) + 1, 1 << 40, 1 << 62];
    let all: Vec<_> = whats
        .into_iter()
        .zip(counts)
        .map(|(what, count)| {
            let stamp = Stamp { count, by: Device(u32::MAX) };
            Correction { id, what, stamp, replaces: vec![], decoder: 7 }
        })
        .collect();
    // Rule C9: past the limits, no deck could use it, and it isn't taken over.
    let past =
        [with(1.0_f64.next_down(), 0.0), with(1000.0, 1e6_f64.next_up()), with(1000.0, 1e9), with(120.0, -5e-324)];
    let past = past.map(|what| Correction { what, ..all[0].clone() });
    assert_eq!(master.take(&[&past[..], &all].concat()).unwrap(), all);
    drop(master);
    let master = folder.master();
    assert_eq!(master.history(id, Field::Grid).unwrap(), all, "from the lowest count to the largest");
    assert_eq!(sorted_text(&master.library().corrections), sorted_text(&all), "they didn't know of each other");
}

/// A damaged master, or another file with its name, isn't made empty.
#[test]
fn a_file_that_is_no_master() {
    let folder = Folder::new("other");
    fs::create_dir(folder.join("master")).unwrap();
    let file = folder.join("master/library.sqlite");
    let text = "a letter of the owner ".repeat(400);
    fs::write(&file, &text).unwrap();
    let opened: Result<Home, Problem> = Home::open(&folder.join("master"));
    assert!(opened.is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
}

/// Rule C8, and answers of another decoder, which don't count until they are made again. In the trial the old ones
/// counted until then. But a library has one number for the decoder of all its answers.
#[test]
fn another_decoder() {
    let folder = Folder::new("decoder");
    let ids = write_songs(&folder, 4);
    let file = folder.join("master");
    let open = |decoder| Home::open_with_decoder(&file, decoder).unwrap();
    let all = [Fake::good("beats", 1), Fake::good("key", 1), Fake::good("wave", 1)];
    let mut master = open(1);
    master.look(&folder.music()).unwrap();
    prepare(&mut master, &[&all[0], &all[1], &all[2]], 2);
    master.correct(ids[0], What::Grid(Some(grid(1)))).unwrap();
    master.correct(ids[1], What::Grid(Some(grid(2)))).unwrap();
    master.correct(ids[1], What::Found(Field::Grid)).unwrap();
    master.correct(ids[2], What::Grid(Some(grid(3)))).unwrap();
    let warned = |master: &Home| {
        let warned = master.entries().unwrap().into_iter().filter(|one| one.shown.grid_other_decoder);
        sorted(warned.map(|one| one.song.id))
    };
    assert_eq!(warned(&master), []);
    let old = master.library();
    drop(master);
    all.iter().for_each(|one| assert_eq!(one.ran().len(), 4));

    let mut master = open(2);
    assert_eq!(warned(&master), sorted([ids[0], ids[2]]));
    let now = master.library();
    assert_eq!((now.decoder, &now.corrections), (2, &old.corrections));
    assert!(now.songs.iter().all(|song| song.found_grid.is_none() && song.found_key.is_none()));
    assert!(ids.iter().all(|id| master.wave(*id).unwrap().is_none()));
    assert!(master.entries().unwrap().iter().all(|one| one.missing.len() == 3));
    prepare(&mut master, &[&all[0], &all[1], &all[2]], 2);
    all.iter().for_each(|one| assert_eq!(one.ran(), [1, 2, 3, 4], "{} is made again", one.name));
    prepare(&mut master, &[&all[0], &all[1], &all[2]], 2);
    all.iter().for_each(|one| assert_eq!(one.ran(), [], "{} is made once", one.name));
    assert_eq!(master.library().songs, old.songs);
    assert_eq!(master.library().corrections, old.corrections, "they stay as they are");
    // The owner looked at one again.
    master.correct(ids[0], What::Grid(Some(grid(9)))).unwrap();
    assert_eq!(warned(&master), [ids[2]]);
}

/// The sound at 0.0 has nothing to do with it: a silent file is a song too.
#[test]
fn a_silent_file_and_a_very_short_one() {
    let folder = Folder::new("silent");
    fs::write(folder.music().join("silent.wav"), wav(44_100, &[0; 88_200], &[], &[])).unwrap();
    fs::write(folder.music().join("short.wav"), wav(44_100, &[7, 7], &[], &[])).unwrap();
    let mut master = folder.master();
    assert_eq!(master.look(&folder.music()).unwrap().new.len(), 2);
    let go = AtomicBool::new(false);
    let report = master.prepare(&[&*beats(None, 2).unwrap(), &*key(), &*wave()], 2, &go, &mut |_, _, _| {}).unwrap();
    assert_eq!((report.done.len(), &report.failed), (6, &vec![]));
    assert!(master.library().songs.iter().all(|song| song.found_grid.is_none() && song.found_key.is_none()));
}

fn sorted_text(all: &[Correction]) -> Vec<String> {
    sorted(all.iter().map(|one| format!("{one:?}")))
}
