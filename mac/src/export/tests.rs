//! With the real library, the real writer and short files of silence or noise. No stick and no other disk is touched.
mod stick;
mod update;

use super::*;
use decks_types::{Grid, What};
use std::os::unix::fs::{PermissionsExt, symlink};

/// Mono, 16-bit. Another length or another number is another sound.
fn wav(frames: u32, number: u32) -> Vec<u8> {
    let sound = (0..frames).map(|n| (n.wrapping_mul(number.wrapping_mul(2_654_435_761)) >> 18) as i16);
    let data: Vec<u8> = sound.flat_map(i16::to_le_bytes).collect();
    let mut file = b"RIFF".to_vec();
    file.extend((36 + data.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(44_100_u32.to_le_bytes());
    file.extend(88_200_u32.to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    file
}

/// Everything below a folder: names, contents and links.
fn everything(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let (mut all, mut open) = (Vec::new(), vec![folder.to_path_buf()]);
    while let Some(folder) = open.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let (path, kind) = (entry.path(), entry.file_type().unwrap());
            let content = if kind.is_file() { fs::read(&path).unwrap() } else { Vec::new() };
            if kind.is_dir() {
                open.push(path.clone());
            }
            all.push((path, content));
        }
    }
    all.sort();
    all
}

/// Adds this folder to the library, without an AI model.
fn prepare(dir: &Path, music: &Path) {
    let look = crate::library::Look::Folder(music.into());
    crate::library::fixture::prepare(dir, look, &AtomicBool::new(false), &mut |_| {}).unwrap();
}

struct Desk {
    root: PathBuf,
    dir: PathBuf,
    music: PathBuf,
    /// The folder that the owner picks.
    picked: PathBuf,
    exports: Exports,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Desk {
    /// Three prepared tracks, two of them in the playlist `Set`, and a corrected grid for `One`.
    fn new(name: &str) -> Desk {
        let root = std::env::temp_dir().join(format!("decks-export-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let [dir, music, picked] = ["library", "music", "Desktop"].map(|name| root.join(name));
        fs::create_dir_all(music.join("Set")).unwrap();
        fs::create_dir(&picked).unwrap();
        fs::write(picked.join("mine.txt"), "stays").unwrap();
        fs::write(music.join("Set/One.wav"), wav(44_100, 0)).unwrap();
        fs::write(music.join("Set/Two.wav"), wav(22_050, 1)).unwrap();
        fs::write(music.join("Three.wav"), wav(11_025, 2)).unwrap();
        let desk = Desk { exports: Exports::new(&dir), root, dir, music, picked };
        desk.prepare();
        let one = desk.id("One");
        desk.home().correct(one, What::Grid(Some(GRID))).unwrap();
        desk
    }

    /// Looks through the music and analyses what is new.
    fn prepare(&self) {
        prepare(&self.dir, &self.music);
    }

    fn home(&self) -> Home {
        Home::open(&self.dir).unwrap()
    }

    fn id(&self, title: &str) -> AudioId {
        self.home().entries().unwrap().into_iter().find(|entry| entry.song.title == title).unwrap().song.id
    }

    /// What the page sends after the owner looked at the tracks and picked a folder.
    fn ask(&mut self, playlist: Option<&str>) -> Value {
        let tracks = self.exports.tracks(&json!({"playlist": playlist})).unwrap();
        let place = self.exports.choose(Some(&self.picked.clone())).unwrap();
        json!({"tracks": tracks["number"], "place": place["number"]})
    }

    fn start(&mut self, args: &Value) -> Result<Value, String> {
        self.start_with(args, &mut |_, _| {})
    }

    /// `each` sees every update, and can stop the export or change something on the disk.
    fn start_with(&mut self, args: &Value, each: &mut dyn FnMut(&Value, &AtomicBool)) -> Result<Value, String> {
        let stop = AtomicBool::new(false);
        self.exports.start(args, &stop, &mut |progress| each(&progress, &stop))
    }

    /// Nothing new is there: not in the chosen folder, not in our own one, and not in the music.
    #[track_caller]
    fn untouched(&self) {
        let there: Vec<_> = everything(&self.picked).into_iter().map(|(path, _)| path).collect();
        assert_eq!(there, [self.picked.join("mine.txt")]);
        self.clean();
    }

    #[track_caller]
    fn clean(&self) {
        assert!(!self.dir.join(UNFINISHED).exists(), "an unfinished export is still there");
        assert_eq!(fs::read(self.picked.join("mine.txt")).unwrap(), b"stays");
        assert_eq!(fs::read(self.music.join("Set/Two.wav")).unwrap(), wav(22_050, 1));
        assert_eq!(fs::read(self.music.join("Three.wav")).unwrap(), wav(11_025, 2));
    }
}

const GRID: Grid = Grid { bpm: 120.0, first: 0.251, bar: true };

fn titles(folder: &Path) -> Vec<String> {
    let mut titles: Vec<_> =
        decks_store::read(folder).unwrap().library.songs.into_iter().map(|song| song.title).collect();
    titles.sort();
    titles
}

#[test]
fn the_owner_sees_the_tracks_and_gets_a_new_folder_each_time() {
    let mut desk = Desk::new("good");
    let source = everything(&desk.music);
    let tracks = desk.exports.tracks(&json!({"playlist": null})).unwrap();
    let bytes: usize = source.iter().map(|(_, content)| content.len()).sum();
    assert_eq!((&tracks["tracks"], &tracks["bytes"]), (&json!(3), &json!(bytes)));
    // Nobody finds beats in a second of noise.
    assert_eq!((&tracks["missing"], &tracks["withoutBeats"]), (&json!([]), &json!(2)));
    let place = desk.exports.choose(Some(&desk.picked)).unwrap();
    assert_eq!((&place["folder"], &place["name"]), (&json!(desk.picked), &json!("Decks test")));
    // Nothing is there before the owner says yes, and dismissing the panel changes nothing.
    assert_eq!(desk.exports.choose(None).unwrap(), Value::Null);
    desk.untouched();

    let mut seen = Vec::new();
    let args = json!({"tracks": tracks["number"], "place": place["number"]});
    let result = desk.start_with(&args, &mut |progress, _| seen.push(progress.clone())).unwrap();
    let folder = desk.picked.join("Decks test");
    assert_eq!(
        result,
        json!({"stopped": false, "folder": folder, "tracks": 3, "bytes": bytes, "playlists": 1, "failed": []})
    );
    assert_eq!((&seen[0]["stage"], &seen[0]["done"], &seen[0]["total"]), (&json!("Copying"), &json!(0), &json!(3)));
    desk.clean();
    assert_eq!(everything(&desk.music), source);

    // The correction is there, and it counts.
    let library = decks_store::read(&folder).unwrap().library;
    let at = library.songs.iter().position(|song| song.title == "One").unwrap();
    let shown = library.shown(&[]);
    assert_eq!((shown[at].grid, shown[at].grid_by_owner), (Some(GRID), true));
    for song in &library.songs {
        let original = source.iter().find(|(path, _)| path.file_stem().unwrap() == song.title.as_str()).unwrap();
        assert_eq!(fs::read(decks_store::music(&folder, song)).unwrap(), original.1);
    }

    // The same answer never exports twice, and another export leaves the first one as it is.
    let first = everything(&folder);
    let again = desk.start(&args).unwrap_err();
    assert!(again.contains("There is a “Decks test” in this folder now"), "{again}");
    let args = desk.ask(Some("Set"));
    let result = desk.start(&args).unwrap();
    assert_eq!((&result["folder"], &result["tracks"]), (&json!(desk.picked.join("Decks test 2")), &json!(2)));
    assert_eq!(titles(&desk.picked.join("Decks test 2")), ["One", "Two"]);
    assert_eq!(everything(&folder), first);
    desk.clean();
}

#[test]
fn an_export_is_never_new_music() {
    let mut desk = Desk::new("import");
    let args = desk.ask(None);
    desk.start(&args).unwrap();
    // The owner adds the folder around the export to the library later.
    prepare(&desk.dir, &desk.picked);
    let entries = desk.home().entries().unwrap();
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().all(|entry| entry.files.iter().all(|file| file.starts_with(&desk.music))));
    // From then on, it is a music folder, and nothing is exported into it.
    let why = desk.exports.choose(Some(&desk.picked)).unwrap_err();
    assert!(why.contains("is a music folder of your library"), "{why}");
}

#[test]
fn places_that_are_no_good_are_refused_before_anything_is_written() {
    let mut desk = Desk::new("places");
    let source = everything(&desk.music);
    symlink(desk.music.join("Set"), desk.root.join("link")).unwrap();
    let ours = desk.root.join("stick/DECKS/MUSIC");
    // Not beside our own folder `library`, which is the same name for a Mac.
    let cloud = desk.root.join("home/Library/Mobile Documents/x");
    let locked = desk.root.join("locked");
    for folder in [&ours, &cloud, &locked] {
        fs::create_dir_all(folder).unwrap();
    }
    fs::write(desk.root.join("stick/DECKS/LIBRARY.1"), "").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    let mut cases = vec![
        (desk.music.clone(), "is a music folder"),
        (desk.music.join("Set"), "is a music folder"),
        (desk.root.join("link"), "is a music folder"),
        (desk.dir.clone(), "Decks keeps its own files"),
        (ours, "Decks keeps its own files"),
        (cloud, "copied to a cloud"),
        (locked.clone(), "Decks can't make a folder there"),
        (desk.music.join("Three.wav"), "Choose a folder"),
        (desk.root.join("nowhere"), "can't be used"),
    ];
    if cfg!(target_os = "linux") {
        cases.push(("/dev/shm".into(), "on this Mac's own disk"));
        cases.push(("/proc".into(), "on this Mac's own disk"));
    } else {
        // The system has the same number as the disk of the owner's files, but nobody can write there.
        cases.push(("/".into(), "Decks can't make a folder there: Read-only file system"));
        cases.push(("/dev".into(), "on this Mac's own disk"));
    }
    // Everything there with a name that Decks could give.
    let made = |folder: &Path| -> Vec<_> {
        let names = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.file_name());
        let mut ours: Vec<_> = names
            .filter(|name| [".decks-", "Decks"].iter().any(|start| name.to_string_lossy().starts_with(start)))
            .collect();
        ours.sort();
        ours
    };
    let tracks = desk.exports.tracks(&Value::Null).unwrap();
    for (folder, says) in cases {
        let good = desk.exports.choose(Some(&desk.picked)).unwrap();
        let before = made(&folder);
        let why = desk.exports.choose(Some(&folder)).unwrap_err();
        assert!(why.contains(says), "{}: {why}", folder.display());
        assert_eq!(made(&folder), before, "{}", folder.display());
        // The folder from before doesn't count any more, whatever the page says.
        let args = json!({"tracks": tracks["number"], "place": good["number"]});
        assert!(desk.start(&args).unwrap_err().contains("choose a folder again"));
    }
    // A folder of the owner with our name is fine.
    let own = desk.root.join("Decks");
    fs::create_dir(&own).unwrap();
    assert_eq!(desk.exports.choose(Some(&own)).unwrap()["name"], "Decks test");
    assert_eq!(fs::read_dir(&own).unwrap().count() + fs::read_dir(&locked).unwrap().count(), 0);
    assert_eq!(everything(&desk.music), source);
    desk.untouched();
}

#[test]
fn numbers_that_nobody_gave_start_nothing() {
    let mut desk = Desk::new("numbers");
    let good = desk.ask(None);
    for bad in [
        Value::Null,
        json!({"tracks": good["tracks"]}),
        json!({"place": good["place"]}),
        json!({"tracks": good["place"], "place": good["tracks"]}),
        json!({"tracks": good["tracks"], "place": "/tmp", "folder": "/tmp"}),
    ] {
        assert!(desk.start(&bad).unwrap_err().contains("choose a folder again"), "{bad}");
    }
    assert!(desk.exports.tracks(&json!({"playlist": "Nowhere"})).is_err());
    assert!(desk.start(&good).is_err(), "the tracks of the last look don't exist");
    desk.untouched();
}

#[test]
fn a_name_that_is_taken_is_never_touched() {
    let mut desk = Desk::new("taken");
    let elsewhere = desk.root.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    // Also a link that leads nowhere, and an ordinary file.
    symlink(desk.root.join("nothing"), desk.picked.join("Decks test")).unwrap();
    fs::write(desk.picked.join("Decks test 2"), "mine").unwrap();
    assert_eq!(desk.exports.choose(Some(&desk.picked)).unwrap()["name"], "Decks test 3");

    // Taken after the choice, by an empty folder, a full one and a link. Before the export, and in the middle of it.
    let name = desk.picked.join("Decks test 3");
    for how in 0..3 {
        for late in [false, true] {
            let take = || match how {
                0 => fs::create_dir(&name).unwrap(),
                1 => fs::create_dir(&name).and_then(|()| fs::write(name.join("a.txt"), "mine")).unwrap(),
                _ => symlink(&elsewhere, &name).unwrap(),
            };
            let args = desk.ask(None);
            if !late {
                take();
            }
            let mut taken = !late;
            let why = desk.start_with(&args, &mut |progress, _| {
                if !taken && progress["stage"] == "Checking" {
                    take();
                    taken = true;
                }
            });
            assert!(why.unwrap_err().contains("There is a “Decks test 3” in this folder now"));
            assert!(taken);
            match how {
                0 => fs::remove_dir(&name).unwrap(),
                1 => {
                    assert_eq!(fs::read_dir(&name).unwrap().count(), 1);
                    assert_eq!(fs::read(name.join("a.txt")).unwrap(), b"mine");
                    fs::remove_dir_all(&name).unwrap();
                }
                _ => fs::remove_file(&name).unwrap(),
            }
            assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
            desk.clean();
        }
    }
    assert_eq!(fs::read(desk.picked.join("Decks test 2")).unwrap(), b"mine");
}

#[test]
fn a_name_that_is_taken_after_the_last_look_is_not_replaced() {
    let mut desk = Desk::new("last moment");
    desk.ask(None);
    let (export, name) = (desk.root.join("export"), desk.picked.join("Decks test"));
    fs::create_dir(&export).unwrap();
    fs::write(export.join("a.txt"), "new").unwrap();
    let place = desk.exports.place.as_ref().unwrap();
    let mut names = vec![name.clone()];
    if cfg!(target_os = "macos") {
        // For a Mac, this is the same name.
        names.push(desk.picked.join("DECKS TEST"));
    }
    for name in names {
        for how in 0..4 {
            match how {
                // An ordinary rename replaces an empty folder without a word.
                0 => fs::create_dir(&name).unwrap(),
                1 => fs::create_dir(&name).and_then(|()| fs::write(name.join("b.txt"), "mine")).unwrap(),
                2 => fs::write(&name, "mine").unwrap(),
                _ => symlink(&desk.music, &name).unwrap(),
            }
            let before = (identity(&name).unwrap(), everything(&desk.picked));
            assert!(place.take(&export).unwrap_err().contains("There is a “Decks test” in this folder now"), "{how}");
            assert_eq!((identity(&name).unwrap(), everything(&desk.picked)), before, "{how}");
            assert_eq!(fs::read(export.join("a.txt")).unwrap(), b"new");
            if how < 2 { fs::remove_dir_all(&name).unwrap() } else { fs::remove_file(&name).unwrap() }
        }
    }
    assert_eq!(place.take(&export).unwrap(), name);
    assert_eq!(fs::read(name.join("a.txt")).unwrap(), b"new");
    desk.clean();
}

#[test]
fn a_copy_that_is_not_the_same_is_not_handed_over() {
    let mut desk = Desk::new("damaged");
    let args = desk.ask(None);
    let copies = desk.dir.join(UNFINISHED);
    let mut damaged = false;
    let why = desk.start_with(&args, &mut |progress, _| {
        // The writer looks at the lengths only, and this one stays as long as it was.
        if !damaged && progress["stage"] == "Checking" {
            let (path, mut content) = everything(&copies)
                .into_iter()
                .find(|(_, content)| content.len() == wav(44_100, 0).len())
                .expect("a copy of the first track");
            *content.last_mut().unwrap() ^= 1;
            fs::write(path, content).unwrap();
            damaged = true;
        }
    });
    assert!(why.unwrap_err().contains("aren't the same as the originals"));
    assert!(damaged);
    desk.untouched();
}

#[test]
fn a_folder_in_the_place_of_the_chosen_one_gets_nothing() {
    let mut desk = Desk::new("replaced");
    let away = desk.root.join("moved away");
    let other = desk.root.join("other");
    fs::create_dir(&other).unwrap();
    for link in [false, true] {
        for late in [false, true] {
            let args = desk.ask(None);
            let picked = desk.picked.clone();
            let swap = || {
                fs::rename(&picked, &away).unwrap();
                if link { symlink(&other, &picked).unwrap() } else { fs::create_dir(&picked).unwrap() }
            };
            if !late {
                swap();
            }
            let mut swapped = !late;
            let why = desk.start_with(&args, &mut |progress, _| {
                if !swapped && progress["stage"] == "Copying" {
                    swap();
                    swapped = true;
                }
            });
            assert!(why.unwrap_err().contains("was moved or replaced"));
            for folder in [&picked, &other] {
                assert_eq!(fs::read_dir(folder).unwrap().count(), 0, "{link} {late}");
            }
            if link {
                fs::remove_file(&picked).unwrap()
            } else {
                fs::remove_dir(&picked).unwrap()
            }
            fs::rename(&away, &picked).unwrap();
            desk.untouched();
        }
    }
    // Gone altogether.
    let args = desk.ask(None);
    fs::rename(&desk.picked, &away).unwrap();
    assert!(desk.start(&args).unwrap_err().contains("was moved or replaced"));
    fs::rename(&away, &desk.picked).unwrap();
    desk.untouched();
}

#[test]
fn a_cancel_at_any_moment_leaves_nothing_and_the_next_export_works() {
    let mut desk = Desk::new("cancel");
    let args = desk.ask(None);
    // Before it begins, while it copies, and while it reads everything again.
    let stop = AtomicBool::new(true);
    assert_eq!(desk.exports.start(&args, &stop, &mut |_| {}).unwrap(), json!({"stopped": true}));
    desk.untouched();
    for stage in ["Copying", "Checking", "Comparing"] {
        let result = desk.start_with(&args, &mut |progress, stop| {
            stop.store(progress["stage"] == stage, Ordering::Relaxed);
        });
        assert_eq!(result.unwrap(), json!({"stopped": true}), "{stage}");
        desk.untouched();
    }
    assert_eq!(desk.start(&args).unwrap()["tracks"], 3);
}

#[test]
fn what_a_killed_export_left_goes_and_nothing_else() {
    let mut desk = Desk::new("killed");
    let left = desk.dir.join(UNFINISHED);
    let litter = || {
        fs::create_dir_all(left.join("DECKS/MUSIC/3F")).unwrap();
        fs::write(left.join("DECKS/MUSIC/3F/half.wav"), "half").unwrap();
        // It isn't followed.
        symlink(&desk.music, left.join("DECKS/link")).unwrap();
    };
    litter();
    // Another program works on the library now: perhaps it is its export.
    let other = desk.home();
    let busy = other.busy().unwrap();
    recover(&desk.dir);
    assert!(left.join("DECKS/MUSIC/3F/half.wav").exists());
    let args = desk.ask(None);
    assert!(desk.start(&args).unwrap_err().contains("Another program is analysing or writing"));
    assert!(left.join("DECKS/MUSIC/3F/half.wav").exists());
    drop(busy);
    recover(&desk.dir);
    desk.untouched();
    // Without a start of Decks in between, the next export does it.
    fs::create_dir_all(left.join("DECKS")).unwrap();
    fs::write(left.join("DECKS/LIBRARY.1"), "half").unwrap();
    assert_eq!(desk.start(&args).unwrap()["tracks"], 3);
    desk.clean();
    // No library is made where there is none.
    let nowhere = desk.root.join("no library");
    recover(&nowhere);
    assert!(!nowhere.exists());
}

#[test]
fn tracks_that_are_gone_are_told_and_the_others_come() {
    let mut desk = Desk::new("gone");
    let two = desk.music.join("Set/Two.wav");
    let hidden = desk.root.join("Two.wav");
    // Gone before the owner looks: it is on the list.
    fs::rename(&two, &hidden).unwrap();
    for playlist in [None, Some("Set")] {
        let tracks = desk.exports.tracks(&json!({"playlist": playlist})).unwrap();
        assert_eq!(tracks["missing"], json!(["Two"]));
        assert_eq!(tracks["tracks"], if playlist.is_some() { 1 } else { 2 });
    }
    let args = desk.ask(None);
    assert_eq!(desk.start(&args).unwrap()["failed"], json!([]));
    assert_eq!(titles(&desk.picked.join("Decks test")), ["One", "Three"]);

    // Back between the look and the yes: that isn't what the owner agreed to.
    let args = desk.ask(None);
    fs::rename(&hidden, &two).unwrap();
    assert!(desk.start(&args).unwrap_err().contains("The tracks have changed since you looked"));

    // Gone in the middle, or another sound under the same name: it is told, and the others are there.
    for (nr, other) in [None, Some(wav(22_050, 9))].into_iter().enumerate() {
        let args = desk.ask(None);
        let mut done = false;
        let result = desk.start_with(&args, &mut |progress, _| {
            if !std::mem::replace(&mut done, true) {
                assert_ne!(progress["name"], "Two", "the test comes too late");
                fs::rename(&two, &hidden).unwrap();
                other.iter().for_each(|other| fs::write(&two, other).unwrap());
            }
        });
        let result = result.unwrap();
        let folder = desk.picked.join(format!("Decks test {}", nr + 2));
        assert_eq!((&result["folder"], &result["tracks"]), (&json!(folder), &json!(2)));
        assert!(result["failed"][0].as_str().unwrap().starts_with("Two: The "), "{result}");
        assert_eq!(titles(&folder), ["One", "Three"]);
        fs::rename(&hidden, &two).unwrap();
    }
    desk.clean();
}

#[test]
fn an_export_without_any_track_makes_no_folder() {
    let mut desk = Desk::new("empty");
    let args = desk.ask(Some("Set"));
    let mut done = false;
    let source = desk.music.join("Set");
    let why = desk.start_with(&args, &mut |_, _| {
        if !std::mem::replace(&mut done, true) {
            // The open file can still be read, but it isn't the one that was prepared any more.
            fs::rename(&source, desk_elsewhere(&source)).unwrap();
        }
    });
    let why = why.unwrap_err();
    assert!(why.contains("No track could be copied") && why.contains("Nothing was created"), "{why}");
    fs::rename(desk_elsewhere(&source), &source).unwrap();
    desk.untouched();
    fs::rename(&source, desk_elsewhere(&source)).unwrap();
    let args = desk.ask(Some("Set"));
    assert!(desk.start(&args).unwrap_err().contains("There are no tracks to export"));
    fs::rename(desk_elsewhere(&source), &source).unwrap();
    desk.untouched();
}

fn desk_elsewhere(folder: &Path) -> PathBuf {
    folder.with_file_name("Elsewhere")
}

#[test]
fn a_mac_without_room_is_told_before_anything_is_copied() {
    let mut desk = Desk::new("room");
    desk.ask(None);
    let place = desk.exports.place.as_ref().unwrap();
    place.has_room(1, 0).unwrap();
    let why = place.has_room(1 << 62, ROOM).unwrap_err();
    assert!(why.contains("There isn't enough room on this Mac") && why.contains("GB more"), "{why}");
    assert!(place.has_room(u64::MAX, ROOM).is_err());
    desk.untouched();
}
