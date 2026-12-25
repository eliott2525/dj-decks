//! Several playlists in one export, and an earlier export that is brought up to date in its place. Whatever stops that,
//! the player finds all of what it found before, or all of what is new (rule S10a).
use super::*;
use decks_types::{Correction, Device, Stamp};
use std::collections::BTreeMap;

/// The titles of each playlist in an export, in its order.
pub type Lists = Vec<(String, Vec<String>)>;

pub fn lists(library: &Library) -> Lists {
    let title = |at: &u32| library.songs[*at as usize].title.clone();
    library.playlists.iter().map(|list| (list.name.clone(), list.songs.iter().map(title).collect())).collect()
}

pub fn read(folder: &Path) -> Library {
    // Every track that it names is there, and is the right one.
    let checked = decks_store::check(folder, true, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
    assert!(checked.is_good(), "{checked:?}");
    checked.read.library
}

pub fn expected(all: &[(&str, &[&str])]) -> Lists {
    all.iter().map(|(name, songs)| (name.to_string(), songs.iter().map(|song| song.to_string()).collect())).collect()
}

const WARM: (&str, &[&str]) = ("Warm-up", &["Three", "One", "Four", "One"]);
const PEAK: (&str, &[&str]) = ("Peak", &["Five", "Three"]);

struct Update {
    desk: Desk,
    folder: PathBuf,
}

impl Update {
    /// `Warm-up` is exported already, with `Set`. Since then, `One` got another correction and `Peak` is new.
    fn new(name: &str) -> Update {
        let mut desk = Desk::new(name);
        fs::create_dir(desk.music.join("Deep")).unwrap();
        fs::write(desk.music.join("Deep/Four.wav"), wav(33_075, 3)).unwrap();
        fs::write(desk.music.join("Deep/Five.wav"), wav(30_000, 4)).unwrap();
        // The owner's order, and `One` twice.
        fs::write(desk.music.join("Warm-up.m3u8"), "Three.wav\nSet/One.wav\nDeep/Four.wav\nSet/One.wav\n").unwrap();
        fs::write(desk.music.join("Peak.m3u8"), "Deep/Five.wav\nThree.wav\n").unwrap();
        desk.prepare();
        let args = desk.args(&["Set", "Warm-up"]);
        let made = desk.start(&args).unwrap();
        assert_eq!((&made["tracks"], &made["playlists"]), (&json!(4), &json!(2)));
        let folder = desk.picked.join("Decks test");
        desk.home().correct(desk.id("One"), What::Grid(Some(NEW))).unwrap();
        Update { desk, folder }
    }

    /// What the owner sees and says yes to.
    fn ask(&mut self, playlists: &[&str]) -> Value {
        let picked = self.folder.clone();
        let tracks = self.desk.exports.tracks(&json!({"playlists": playlists})).unwrap();
        let place = self.desk.exports.choose(Some(&picked)).unwrap();
        assert_eq!((&place["name"], &place["folder"]), (&json!("Decks test"), &json!(self.desk.picked)));
        let mut args = json!({"tracks": tracks["number"], "place": place["number"]});
        args["changes"] = self.desk.exports.changes(&args).unwrap()["number"].clone();
        args
    }
}

impl Update {
    /// What a player writes on it: a tempo for a song.
    fn player_says(&self, title: &str, count: u64, bpm: f64) {
        let decoder = decks_store::read(&self.folder).unwrap().library.decoder;
        let one = Correction {
            id: self.desk.id(title),
            what: What::Grid(Some(Grid { bpm, first: 0.1, bar: true })),
            decoder,
            stamp: Stamp { count, by: Device(0x2A) },
            replaces: Vec::new(),
        };
        decks_store::corrections::add(&Ready::test_folder(&self.folder).unwrap(), &one).unwrap();
    }

    /// The tempo of a song on this Mac.
    fn bpm(&self, title: &str) -> Option<f64> {
        let id = self.desk.id(title);
        let entries = self.desk.home().entries().unwrap();
        entries.into_iter().find(|entry| entry.song.id == id).unwrap().shown.grid.map(|grid| grid.bpm)
    }

    fn go(&mut self, playlists: &[&str]) -> Result<Value, String> {
        let args = self.ask(playlists);
        self.desk.start(&args)
    }
}

impl Desk {
    fn args(&mut self, playlists: &[&str]) -> Value {
        let tracks = self.exports.tracks(&json!({"playlists": playlists})).unwrap();
        let place = self.exports.choose(Some(&self.picked.clone())).unwrap();
        json!({"tracks": tracks["number"], "place": place["number"]})
    }
}

const NEW: Grid = Grid { bpm: 121.0, first: 0.31, bar: true };

#[test]
fn two_playlists_come_with_their_order_and_the_same_songs() {
    let Update { mut desk, folder } = Update::new("two");
    let library = read(&folder);
    let set: (&str, &[&str]) = ("Set", &["One", "Two"]);
    let mut both = lists(&library);
    both.sort();
    assert_eq!(both, expected(&[set, WARM]));
    // They come as Decks shows them, whatever the order in the question.
    let order: Vec<_> = desk.home().playlists().unwrap().into_iter().map(|list| list.0).collect();
    let args = desk.args(&["Warm-up", "Peak", "Set"]);
    desk.start(&args).unwrap();
    let names = lists(&read(&desk.picked.join("Decks test 2"))).into_iter().map(|list| list.0).collect::<Vec<_>>();
    assert_eq!(names, order.into_iter().filter(|name| name != "Deep").collect::<Vec<_>>());
    // A song has the same number as on the Mac.
    for song in &library.songs {
        assert_eq!(song.id, desk.id(&song.title));
    }
    for bad in [json!({"playlists": ["Nowhere"]}), json!({"playlists": [3]}), json!({"playlists": "Set"})] {
        assert!(desk.exports.tracks(&bad).is_err(), "{bad}");
    }
    assert_eq!(desk.exports.tracks(&json!({"playlists": []})).unwrap()["tracks"], 0);
}

#[test]
fn an_earlier_export_is_brought_up_to_date() {
    let mut update = Update::new("update");
    let source = everything(&update.desk.music);
    fs::write(update.folder.join("mine.txt"), "stays").unwrap();
    fs::write(update.folder.join("DECKS/mine.txt"), "stays").unwrap();
    let before = read(&update.folder);

    let tracks = update.desk.exports.tracks(&json!({"playlists": ["Peak", "Warm-up"]})).unwrap();
    let place = update.desk.exports.choose(Some(&update.folder)).unwrap();
    let mut there: Vec<_> = place["update"]["playlists"].as_array().unwrap().iter().collect();
    there.sort_by_key(|name| name.to_string());
    assert_eq!((&place["update"]["tracks"], there), (&json!(4), vec![&json!("Set"), &json!("Warm-up")]));
    let mut args = json!({"tracks": tracks["number"], "place": place["number"]});
    // Nothing starts before the owner has seen what goes.
    assert!(update.desk.start(&args).unwrap_err().contains("choose a folder again"));
    let changes = update.desk.exports.changes(&args).unwrap();
    let size = fs::metadata(update.desk.music.join("Deep/Five.wav")).unwrap().len();
    assert_eq!(
        ["copy", "bytes", "stay", "going", "listsGoing"].map(|name| &changes[name]),
        [&json!(1), &json!(size), &json!(3), &json!(["Two"]), &json!(["Set"])]
    );
    args["changes"] = changes["number"].clone();
    assert_eq!(read(&update.folder), before);

    let done = update.desk.start(&args).unwrap();
    let wanted = json!({"updated": true, "stopped": false, "unchecked": false, "tracks": 4, "new": 1, "went": 1,
                        "playlists": 2, "folder": update.folder});
    for (name, value) in wanted.as_object().unwrap() {
        assert_eq!(&done[name], value, "{name}: {done}");
    }
    let after = read(&update.folder);
    let mut both = lists(&after);
    both.sort();
    assert_eq!(both, expected(&[PEAK, WARM]));
    assert!(after.stick == before.stick && after.number > before.number);
    // The newest correction counts.
    let one = after.songs.iter().position(|song| song.title == "One").unwrap();
    assert_eq!(after.shown(&[])[one].grid, Some(NEW));
    // Only the first export was there, and nothing else was made or touched.
    for mine in ["mine.txt", "DECKS/mine.txt"] {
        assert_eq!(fs::read(update.folder.join(mine)).unwrap(), b"stays");
    }
    assert_eq!(fs::read_dir(&update.desk.picked).unwrap().count(), 2);
    assert_eq!(everything(&update.desk.music), source);
    update.desk.clean();
    // The same yes doesn't count twice.
    assert!(update.desk.start(&args).unwrap_err().contains("has changed since you chose it"));
}

/// At every step, the folder is what a player would find after a power cut there.
#[test]
fn a_cancel_at_any_moment_leaves_the_earlier_export() {
    let mut stopped = BTreeMap::new();
    let mut update = Update::new("stops");
    let before = read(&update.folder);
    let old = lists(&before);
    let (mut last, mut waited) = (false, false);
    for moment in 0.. {
        let args = update.ask(&["Peak", "Warm-up"]);
        let (folder, mut step, mut at) = (update.folder.clone(), 0, String::new());
        let result = update.desk.start_with(&args, &mut |progress, stop| {
            let now = lists(&read(&folder));
            let stage = progress["stage"].as_str().unwrap();
            assert!(if stage == "Copying" { now == old } else { now.len() == 2 && now != old }, "{stage}: {now:?}");
            if step == moment {
                stop.store(true, Ordering::Relaxed);
                at = stage.into();
            }
            step += 1;
        });
        let result = result.unwrap();
        *stopped.entry(at.clone()).or_insert(0) += 1;
        let args = json!({"tracks": args["tracks"], "place": args["place"]});
        if at == "Copying" {
            // The only new track: not there, or waiting for the next try.
            let next = update.desk.exports.changes(&args).unwrap();
            assert_eq!(next["copy"].as_u64().unwrap() + next["waiting"].as_u64().unwrap(), 1, "{next}");
            waited |= next["waiting"] == 1 && next["bytes"] == 0;
            assert_eq!(result, json!({"stopped": true, "kept": "Decks test", "corrections": 0, "lost": null}));
            assert_eq!(read(&update.folder), before);
        } else {
            // Everything is there by then. Only the comparing can have been stopped.
            assert_eq!((&result["updated"], &result["unchecked"]), (&json!(true), &json!(!at.is_empty())), "{result}");
            last = at.is_empty();
            break;
        }
        update.desk.clean();
    }
    assert!(stopped["Copying"] > 0, "{stopped:?}");
    assert!(!last, "it was never stopped after the copying");
    println!("a finished copy waited after a stop: {waited}");
    assert_eq!(lists(&read(&update.folder)).len(), 2);
}

#[test]
fn an_update_that_fails_leaves_the_earlier_export() {
    let mut update = Update::new("fails");
    let before = read(&update.folder);
    let five = update.desk.music.join("Deep/Five.wav");
    let hidden = update.desk.root.join("Five.wav");
    // The only new track goes in the middle, as when its disk is pulled out.
    let args = update.ask(&["Peak", "Warm-up"]);
    let mut done = false;
    let why = update.desk.start_with(&args, &mut |_, _| {
        if !std::mem::replace(&mut done, true) {
            fs::rename(&five, &hidden).unwrap();
        }
    });
    let why = why.unwrap_err();
    assert!(why.contains("Five: The ") && why.contains("“Decks test” still has what it had before"), "{why}");
    assert_eq!(read(&update.folder), before);
    fs::rename(&hidden, &five).unwrap();

    // The disk of a track that would stay isn't there. So it would go, and nobody wanted that.
    let away = update.desk.root.join("away");
    fs::rename(&update.desk.music, &away).unwrap();
    let tracks = update.desk.exports.tracks(&json!({"playlists": ["Warm-up"]})).unwrap();
    let place = update.desk.exports.choose(Some(&update.folder)).unwrap();
    let args = json!({"tracks": tracks["number"], "place": place["number"]});
    let why = update.desk.exports.changes(&args).unwrap_err();
    assert!(why.contains("Connect its disk first"), "{why}");
    assert!(update.desk.start(&args).is_err());
    fs::rename(&away, &update.desk.music).unwrap();
    assert_eq!(read(&update.folder), before);

    // It works as soon as everything is there again.
    let args = update.ask(&["Peak", "Warm-up"]);
    assert_eq!(update.desk.start(&args).unwrap()["updated"], true);
}

#[test]
fn only_an_export_of_this_mac_is_changed() {
    let mut update = Update::new("whose");
    let elsewhere = Desk::new("whose-other");
    let mut refused = |folder: &Path, says: &str| {
        let before = everything(folder);
        let why = update.desk.exports.choose(Some(folder)).unwrap_err();
        assert!(why.contains(says) && why.contains("Choose another folder"), "{why}");
        assert_eq!(everything(folder), before);
    };
    // Made by a Mac with another library.
    let other = elsewhere.root.join("Decks test");
    let mut home = elsewhere.home();
    fs::create_dir(&other).unwrap();
    write_stick(&mut home, Ready::test_folder(&other).unwrap(), &Wish::default(), &AtomicBool::new(false), &mut |_| {})
        .unwrap();
    refused(&other, "this Mac didn't make it");

    // Nothing of it can be read.
    let damaged = elsewhere.root.join("Damaged");
    fs::create_dir_all(damaged.join("DECKS")).unwrap();
    fs::write(damaged.join("DECKS/LIBRARY.1"), "half").unwrap();
    refused(&damaged, "it can't be read");

    // A link in it would lead our writing somewhere else.
    let music = update.folder.join("DECKS/MUSIC");
    let moved = update.desk.root.join("moved");
    fs::rename(&music, &moved).unwrap();
    symlink(&moved, &music).unwrap();
    refused(&update.folder, "a part of it is somewhere else");
    fs::remove_file(&music).unwrap();
    fs::rename(&moved, &music).unwrap();

    // Something else wrote in it between the look and the yes.
    let args = update.ask(&["Peak", "Warm-up"]);
    let mut home = update.desk.home();
    let ready = Ready::test_folder(&update.folder).unwrap();
    write_stick(&mut home, ready, &Wish::default(), &AtomicBool::new(false), &mut |_| {}).unwrap();
    drop(home);
    let now = read(&update.folder);
    assert!(update.desk.start(&args).unwrap_err().contains("has changed since you chose it"));
    assert_eq!(read(&update.folder), now);
}

/// Rule N4. The Mac takes what a player wrote also when the copy is stopped, and the page has to know both.
#[test]
fn corrections_of_a_player_are_told_whatever_happens() {
    let mut update = Update::new("heard");
    update.player_says("Two", 100, 99.0);
    let args = update.ask(&["Set", "Warm-up", "Peak"]);
    let answer = update.desk.start_with(&args, &mut |_, stop| stop.store(true, Ordering::Relaxed)).unwrap();
    assert_eq!((&answer["stopped"], &answer["corrections"]), (&json!(true), &json!(1)), "{answer}");
    assert_eq!(update.bpm("Two"), Some(99.0));
    let answer = update.go(&["Set", "Warm-up", "Peak"]).unwrap();
    assert_eq!((&answer["updated"], &answer["corrections"], &answer["lost"]), (&json!(true), &json!(0), &Value::Null));

    // All three places of the next one are damaged. Nobody knows any more what it said.
    update.player_says("Two", 101, 98.0);
    let damaged = |folder: &Path| decks_store::corrections::read(folder).unwrap().damaged;
    for file in ["C1", "C2", "C3"] {
        let path = update.folder.join(format!("DECKS/0000002A.{file}"));
        if let Ok(mut bytes) = fs::read(&path) {
            let end = bytes.len() - 5;
            bytes[end] ^= 0xff;
            fs::write(&path, bytes).unwrap();
        }
    }
    assert!(damaged(&update.folder) > 0);
    // The owner hears it before the start, because Decks can be killed later. And again at each end.
    let args = update.ask(&["Set"]);
    let seen = update.desk.exports.changes(&args).unwrap();
    assert!(
        seen["lost"].as_str().unwrap().contains("A correction that a player wrote can't be read any more"),
        "{seen}"
    );
    // A new track can't be copied, so nothing is cleared.
    fs::write(update.desk.music.join("Late.wav"), wav(20_000, 5)).unwrap();
    fs::write(update.desk.music.join("Late.m3u8"), "Late.wav\n").unwrap();
    update.desk.prepare();
    let (late, hidden) = (update.desk.music.join("Late.wav"), update.desk.root.join("Late.wav"));
    let args = update.ask(&["Warm-up", "Peak", "Set", "Late"]);
    let mut done = false;
    let why = update.desk.start_with(&args, &mut |_, _| {
        if !std::mem::replace(&mut done, true) {
            fs::rename(&late, &hidden).unwrap();
        }
    });
    let why = why.unwrap_err();
    assert!(why.contains("still has what it had before") && why.contains("can't be read any more"), "{why}");
    assert!(damaged(&update.folder) > 0, "cleared, although the export from before stays");
    fs::rename(&hidden, &late).unwrap();
    let answer = update.go(&["Warm-up", "Peak", "Set", "Late"]).unwrap();
    assert!(
        answer["updated"] == true && answer["lost"].as_str().unwrap().contains("can't be read any more"),
        "{answer}"
    );
    assert_eq!(damaged(&update.folder), 0);
    assert_eq!(update.go(&["Warm-up", "Peak", "Set", "Late"]).unwrap()["lost"], Value::Null);
}

/// The one before the damaged list counts, and the owner is told. It would be wrong to refuse it: a computer that was
/// switched off in the middle can leave such a list.
#[test]
fn a_damaged_newest_list_is_told() {
    let mut update = Update::new("older");
    let place = update.desk.exports.choose(Some(&update.folder)).unwrap();
    assert_eq!(place["update"]["older"], false);
    update.go(&["Set", "Warm-up", "Peak"]).unwrap();
    let newest = decks_store::read(&update.folder).unwrap().library.number;
    for n in 1..=3 {
        let path = update.folder.join(format!("DECKS/LIBRARY.{n}"));
        let Ok(old) = fs::read(&path) else { continue };
        let mut bytes = old.clone();
        let at = bytes.len() - 9;
        bytes[at] ^= 0xff;
        fs::write(&path, bytes).unwrap();
        if decks_store::read(&update.folder).unwrap().library.number != newest {
            break;
        }
        fs::write(&path, old).unwrap();
    }
    let place = update.desk.exports.choose(Some(&update.folder)).unwrap();
    assert_eq!((&place["update"]["older"], &place["update"]["tracks"]), (&json!(true), &json!(4)));
    update.go(&["Set"]).unwrap();
    assert_eq!(lists(&read(&update.folder)), expected(&[("Set", &["One", "Two"])]));
}

/// Somebody put a link into the export. What it leads to belongs to the owner, and has nothing to do with us.
#[test]
fn nothing_is_written_through_a_link() {
    for name in ["folder", "file", "library"] {
        let mut update = Update::new(&format!("link-{name}"));
        let before = read(&update.folder);
        let outside = update.desk.root.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("precious"), "precious").unwrap();
        let id = update.desk.id("Five").to_string();
        let folder = update.folder.join("DECKS/MUSIC").join(id[..2].to_uppercase());
        match name {
            "folder" => symlink(&outside, folder).unwrap(),
            "file" => {
                fs::create_dir_all(&folder).unwrap();
                symlink(outside.join("precious"), folder.join(format!("Five [{}].wav", &id[..8]))).unwrap();
            }
            _ => {
                let free = (1..=3).map(|n| update.folder.join(format!("DECKS/LIBRARY.{n}"))).find(|one| !one.exists());
                symlink(outside.join("precious"), free.unwrap()).unwrap();
            }
        }
        let why = update.go(&["Set", "Warm-up", "Peak"]).unwrap_err();
        assert!(why.contains("is a link that leads somewhere else"), "{name}: {why}");
        assert_eq!(everything(&outside), [(outside.join("precious"), b"precious".to_vec())], "{name}");
        assert_eq!(read(&update.folder), before, "{name}");
    }
}

/// Old files leave an export after some updates. In a music folder, they would be the owner's only ones.
#[test]
fn an_export_with_a_music_folder_in_it_stays_as_it_is() {
    let mut update = Update::new("inside");
    prepare(&update.desk.dir, &update.folder.join("DECKS/MUSIC"));
    let before = everything(&update.folder);
    let why = update.desk.exports.choose(Some(&update.folder)).unwrap_err();
    assert!(why.contains("is a music folder of your library, and it is inside this export"), "{why}");
    // The command writes the same way, and doesn't ask the window.
    let ready = Ready::test_folder(&update.folder).unwrap();
    let wish = Wish { remove_songs: true, ..Wish::default() };
    let why = write_stick(&mut update.desk.home(), ready, &wish, &AtomicBool::new(false), &mut |_| {}).unwrap_err();
    assert!(why.0.contains("it is inside the folder that is written"), "{why}");
    assert_eq!(everything(&update.folder), before);
}

/// No stick can hold it. The owner sees that before the start, and the others come. `decks-store` tests the rule itself.
#[test]
#[ignore = "it reads a file of 4 GB, which takes three minutes"]
fn a_track_longer_than_4_gb_stays_out() {
    let mut update = Update::new("long");
    // Players of music read as far as the sound goes. It takes no room on this disk.
    let long = fs::OpenOptions::new().write(true).open(update.desk.music.join("Deep/Five.wav")).unwrap();
    long.set_len(decks_store::LONGEST + 1).unwrap();
    update.desk.prepare();
    let tracks = update.desk.exports.tracks(&json!({"playlists": ["Peak"]})).unwrap();
    let three = fs::metadata(update.desk.music.join("Three.wav")).unwrap().len();
    assert_eq!(
        ["tracks", "bytes", "tooLong", "missing"].map(|name| &tracks[name]),
        [&json!(1), &json!(three), &json!(["Five"]), &json!([])]
    );
    let answer = update.go(&["Peak", "Warm-up"]).unwrap();
    assert_eq!((&answer["updated"], &answer["tracks"], &answer["failed"]), (&json!(true), &json!(3), &json!([])));
    let mut both = lists(&read(&update.folder));
    both.sort();
    assert_eq!(both, expected(&[("Peak", &["Three"]), WARM]));
    // The same in a new folder.
    let args = update.desk.args(&["Peak"]);
    let answer = update.desk.start(&args).unwrap();
    assert_eq!((&answer["tracks"], &answer["failed"]), (&json!(1), &json!([])));
}

/// "It still has what it had before" is only said when that is true.
#[test]
fn a_loss_in_the_earlier_export_is_told_first() {
    let mut update = Update::new("loss");
    let song = read(&update.folder).songs.into_iter().find(|song| song.title == "Four").unwrap();
    let copy = decks_store::music(&update.folder, &song);
    let (five, hidden) = (update.desk.music.join("Deep/Five.wav"), update.desk.root.join("Five.wav"));
    let args = update.ask(&["Peak", "Warm-up"]);
    let mut done = false;
    let why = update.desk.start_with(&args, &mut |_, _| {
        if !std::mem::replace(&mut done, true) {
            fs::rename(&five, &hidden).unwrap();
            fs::remove_file(&copy).unwrap();
        }
    });
    let why = why.unwrap_err();
    assert!(why.contains("Five: The ") && why.contains("not all of what “Decks test” had before is there"), "{why}");
    assert!(!why.contains("still has"), "{why}");
}
