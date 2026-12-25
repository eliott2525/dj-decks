//! A copy to a stick. Here a folder plays the stick, so a repair and a full disk are only in `tests/stick.py`, and on a
//! Mac in the last test, which makes a disk image.
use super::update::{Lists, expected, lists, read};
use super::*;
use crate::drives::{Drive, Sticks};
use decks_stick::{About, Format};
use decks_types::{Correction, Device, Stamp};

const WARM: (&str, &[&str]) = ("Warm-up", &["Three", "One", "Four", "One"]);
const SET: (&str, &[&str]) = ("Set", &["One", "Two"]);
/// No name on a stick can have these.
const AWKWARD: [&str; 4] = ["What? No: *this* <is> \"it\"|", "🎧 Žluťoučký kůň", "And then...", "CON"];

struct Party {
    desk: Desk,
    sticks: Sticks,
    top: PathBuf,
}

impl Party {
    /// `Warm-up` has `One` twice. The stick has a picture of the owner.
    fn new(name: &str) -> Party {
        Party::with(name, |_| {})
    }

    fn with(name: &str, more: impl Fn(&mut About)) -> Party {
        let desk = Desk::new(&format!("stick-{name}"));
        fs::create_dir(desk.music.join("Deep")).unwrap();
        fs::write(desk.music.join("Deep/Four.wav"), wav(33_075, 3)).unwrap();
        fs::write(desk.music.join("Warm-up.m3u8"), "Three.wav\nSet/One.wav\nDeep/Four.wav\nSet/One.wav\n").unwrap();
        desk.prepare();
        let top = desk.root.join("MY STICK");
        fs::create_dir(&top).unwrap();
        fs::write(top.join("holiday.jpg"), "a picture").unwrap();
        let mut about = About {
            folder: top.clone(),
            name: "MY STICK".into(),
            format: Format::Fat32,
            size: 8_000_000_000,
            free: 7_000_000_000,
            device: "a folder".into(),
            read_only: false,
        };
        more(&mut about);
        let sticks = Sticks::test(&desk.dir, vec![Drive::Folder(about)]);
        Party { desk, sticks, top }
    }

    fn look(&mut self) -> Result<Value, String> {
        self.desk.exports.stick(&self.sticks, &json!({"id": "0"}))
    }

    /// What the owner sees before saying yes, and what the page sends then.
    fn plan(&mut self, playlists: Option<&[&str]>) -> (Value, Value) {
        let tracks = self.desk.exports.tracks(&json!({"playlists": playlists})).unwrap();
        let place = self.look().unwrap();
        let mut args = json!({"tracks": tracks["number"], "place": place["number"],
                              "chosen": {"all": playlists.is_none(), "keys": playlists.unwrap_or_default()}});
        let plan = self.desk.exports.changes(&args).unwrap();
        args["changes"] = plan["number"].clone();
        (plan, args)
    }

    fn copy(&mut self, playlists: Option<&[&str]>) -> Result<Value, String> {
        let (_, args) = self.plan(playlists);
        self.desk.start(&args)
    }

    /// Everything on the stick, and when each file was written.
    fn there(&self) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
        let when = |path: &Path| fs::metadata(path).unwrap().modified().unwrap();
        // The time of a folder changes with everything in it.
        let all = everything(&self.top).into_iter();
        all.map(
            |(path, bytes)| {
                if path.is_dir() { (path, bytes, std::time::UNIX_EPOCH) } else { (path.clone(), bytes, when(&path)) }
            },
        )
        .collect()
    }

    /// Each song on the stick has the bytes of its file on the Mac, and the picture is still there.
    #[track_caller]
    fn is_good(&self) -> Library {
        let library = read(&self.top);
        let pack = self.desk.home().pack(None).unwrap();
        for song in &library.songs {
            let at = pack.library.songs.iter().position(|one| one.id == song.id).unwrap();
            let copy = decks_store::music(&self.top, song);
            assert!(fs::read(copy).unwrap() == fs::read(&pack.files[at]).unwrap(), "{}", song.title);
        }
        assert_eq!(fs::read(self.top.join("holiday.jpg")).unwrap(), b"a picture");
        library
    }
}

fn sorted(library: &Library) -> Lists {
    let mut all = lists(library);
    all.sort();
    all
}

#[track_caller]
fn has(answer: &Value, wanted: Value) {
    for (name, value) in wanted.as_object().unwrap() {
        assert_eq!(&answer[name], value, "{name}: {answer}");
    }
}

#[test]
fn a_new_stick_gets_the_playlists_in_their_order() {
    let mut party = Party::new("new");
    for (n, name) in AWKWARD.iter().enumerate() {
        fs::write(party.desk.music.join(format!("{name}.wav")), wav(9_000, 10 + n as u32)).unwrap();
    }
    let names = AWKWARD.map(|name| format!("{name}.wav")).join("\n");
    fs::write(party.desk.music.join("Čas: ½?.m3u8"), names).unwrap();
    party.desk.prepare();
    let source = everything(&party.desk.music);

    has(
        &party.look().unwrap(),
        json!({"name": "MY STICK", "update": null, "other": false, "damaged": false, "chosen": null}),
    );
    let wanted = ["Warm-up", "Čas: ½?"];
    let (plan, args) = party.plan(Some(&wanted));
    has(&plan, json!({"copy": 7, "waiting": 0, "stay": 0, "going": [], "listsGoing": [], "same": false, "short": 0}));
    assert_eq!(fs::read_dir(&party.top).unwrap().count(), 1, "a look must not write");
    let done = party.desk.start(&args).unwrap();
    has(
        &done,
        json!({"stopped": false, "name": "MY STICK", "tracks": 7, "new": 7, "went": 0, "playlists": 2,
                      "failed": [], "missing": 0, "unchecked": false, "corrections": 0, "lost": null}),
    );

    let library = party.is_good();
    assert_eq!(sorted(&library), {
        let mut both = expected(&[WARM, ("Čas: ½?", &AWKWARD)]);
        both.sort();
        both
    });
    for song in &library.songs {
        for part in song.place.split('/') {
            assert!(!part.contains(['\\', ':', '*', '?', '"', '<', '>', '|']), "{}", song.place);
            assert!(!part.ends_with(['.', ' ']) && part.len() < 256, "{}", song.place);
        }
    }
    assert_eq!(everything(&party.desk.music), source);
    // The next time, the same playlists are chosen, and nothing is left to do.
    let look = party.look().unwrap();
    has(&look, json!({"other": false, "chosen": {"all": false, "keys": wanted}, "repair": false}));
    has(&look["update"], json!({"tracks": 7, "older": false, "all": false}));
    has(&party.plan(Some(&wanted)).0, json!({"same": true, "copy": 0, "stay": 7}));
}

#[test]
fn the_second_time_only_what_changed_is_written() {
    let mut party = Party::new("again");
    party.copy(Some(&["Warm-up"])).unwrap();
    let before = party.there();
    let old = party.is_good();
    // A song leaves the playlist, and a playlist with one new song comes.
    fs::write(party.desk.music.join("Warm-up.m3u8"), "Set/One.wav\nThree.wav\n").unwrap();
    party.desk.prepare();
    let (plan, args) = party.plan(Some(&["Set", "Warm-up"]));
    has(&plan, json!({"copy": 1, "stay": 2, "going": ["Four"], "listsGoing": [], "same": false}));
    let done = party.desk.start(&args).unwrap();
    has(&done, json!({"tracks": 3, "new": 1, "went": 1, "playlists": 2}));
    let library = party.is_good();
    assert_eq!(sorted(&library), expected(&[SET, ("Warm-up", &["One", "Three"])]));
    assert!(library.stick == old.stick && library.number > old.number);
    let after = party.there();
    for (path, bytes, when) in before.iter().filter(|(path, ..)| path.to_string_lossy().contains("/MUSIC/")) {
        let same = after.iter().any(|one| (&one.0, &one.1, &one.2) == (path, bytes, when));
        assert!(same, "{} was written again", path.display());
    }
    // A playlist that goes is said too. Its songs stay when another one has them.
    has(&party.plan(Some(&["Warm-up"])).0, json!({"copy": 0, "stay": 2, "going": ["Two"], "listsGoing": ["Set"]}));
    // Only another order of the same songs is a change.
    fs::write(party.desk.music.join("Warm-up.m3u8"), "Three.wav\nSet/One.wav\n").unwrap();
    party.desk.prepare();
    has(&party.plan(Some(&["Set", "Warm-up"])).0, json!({"copy": 0, "going": [], "same": false}));
    // All music has songs that are in no playlist, so the page can choose it again.
    fs::write(party.desk.music.join("Alone.wav"), wav(8_000, 9)).unwrap();
    party.desk.prepare();
    party.copy(None).unwrap();
    let look = party.look().unwrap();
    assert_eq!((&look["chosen"]["all"], &look["update"]["tracks"]), (&json!(true), &json!(5)), "{look}");
}

/// Whether the stick was empty or not, and at each step up to the moment when the new list counts.
#[test]
fn a_cancel_takes_everything_back() {
    for first in [&[][..], &["Set"][..]] {
        let mut party = Party::new(&format!("cancel-{}", first.len()));
        if !first.is_empty() {
            party.copy(Some(first)).unwrap();
            // Somebody else's files in our folders stay too.
            fs::write(party.top.join("DECKS/MUSIC/mine.txt"), "stays").unwrap();
        }
        let before = party.there();
        let mut stages = Vec::new();
        for moment in 0.. {
            let (_, args) = party.plan(Some(&["Warm-up", "Set"]));
            let cancelled = party.desk.exports.cancelled.clone();
            cancelled.store(false, Ordering::Release);
            let (mut step, mut at) = (0, String::new());
            let answer = party.desk.start_with(&args, &mut |progress, stop| {
                if step == moment {
                    at = progress["stage"].as_str().unwrap().into();
                    cancelled.store(true, Ordering::Release);
                    stop.store(true, Ordering::Relaxed);
                }
                step += 1;
            });
            let answer = answer.unwrap();
            stages.push(at.clone());
            if answer["stopped"] == true {
                let after = party.there();
                let other = before
                    .iter()
                    .filter(|one| !after.contains(one))
                    .chain(after.iter().filter(|one| !before.contains(one)));
                let other: Vec<_> = other.map(|(path, bytes, _)| (path, bytes.len())).collect();
                assert!(other.is_empty(), "after a cancel while {at}, step {moment}: {other:?}");
                continue;
            }
            // The list with everything new was there already.
            assert!(["Finishing", "Removing", "Checking", "Comparing"].contains(&at.as_str()), "{at}: {answer}");
            assert_eq!(answer["unchecked"], true);
            break;
        }
        assert!(stages.iter().filter(|stage| *stage == "Copying").count() > 2, "{stages:?}");
        assert_eq!(sorted(&party.is_good()), expected(&[SET, WARM]));
    }
}

/// Decks quits in the middle, or the Mac is switched off. What was copied isn't copied twice.
#[test]
fn after_a_quit_the_next_copy_goes_on() {
    let mut party = Party::new("quit");
    let (_, args) = party.plan(Some(&["Warm-up"]));
    let answer = party.desk.start_with(&args, &mut |progress, stop| {
        if progress["stage"] == "Copying" && progress["done"] == 2 {
            stop.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(answer.unwrap()["stopped"], true);
    // A player finds nothing yet, and no half playlist.
    assert!(read(&party.top).songs.is_empty());
    let look = party.look().unwrap();
    has(&look, json!({"update": null, "other": false, "chosen": {"all": false, "keys": ["Warm-up"]}}));
    let (plan, args) = party.plan(Some(&["Warm-up"]));
    assert!(plan["waiting"].as_u64().unwrap() >= 1 && plan["copy"].as_u64().unwrap() < 3, "{plan}");
    has(&party.desk.start(&args).unwrap(), json!({"tracks": 3, "stopped": false}));
    assert_eq!(sorted(&party.is_good()), expected(&[WARM]));
}

#[test]
fn a_stick_that_is_pulled_out_keeps_what_it_had() {
    for first in [&[][..], &["Set"][..]] {
        let mut party = Party::new(&format!("pulled-{}", first.len()));
        if !first.is_empty() {
            party.copy(Some(first)).unwrap();
        }
        let had = decks_store::read(&party.top).ok().map(|read| read.library);
        let (_, args) = party.plan(Some(&["Warm-up", "Set"]));
        let (top, away) = (party.top.clone(), party.desk.root.join("in a pocket"));
        let why = party.desk.start_with(&args, &mut |progress, _| {
            if progress["stage"] == "Copying" && progress["done"] == 1 && top.exists() {
                fs::rename(&top, &away).unwrap();
            }
        });
        let why = why.unwrap_err();
        let has = if first.is_empty() { "There is nothing on it for a player yet" } else { "what was there before" };
        assert!(why.starts_with("“MY STICK” was pulled out.") && why.contains(has), "{why}");
        assert!(why.contains("Put it in again and copy again: it goes on where it stopped"), "{why}");
        assert!(!top.exists(), "it was written on the Mac instead");
        assert!(party.look().unwrap_err().contains("isn't there any more"));

        fs::rename(&away, &top).unwrap();
        if let Some(had) = had {
            assert_eq!(read(&top), had);
        }
        party.copy(Some(&["Warm-up", "Set"])).unwrap();
        assert_eq!(sorted(&party.is_good()), expected(&[SET, WARM]));
    }
}

#[test]
fn a_correction_from_a_player_comes_into_the_library() {
    let mut party = Party::new("notes");
    party.copy(Some(&["Set"])).unwrap();
    let new = Grid { bpm: 99.0, first: 0.1, bar: true };
    let one = Correction {
        id: party.desk.id("Two"),
        what: What::Grid(Some(new)),
        decoder: read(&party.top).decoder,
        stamp: Stamp { count: 100, by: Device(0x2A) },
        replaces: Vec::new(),
    };
    decks_store::corrections::add(&Ready::test_folder(&party.top).unwrap(), &one).unwrap();
    // The look alone brings it, and the copy takes it to the new list.
    assert_eq!(party.look().unwrap()["corrections"], 1);
    let entries = party.desk.home().entries().unwrap();
    let two = entries.iter().find(|entry| entry.song.title == "Two").unwrap();
    assert_eq!(two.shown.grid, Some(new));
    has(&party.plan(Some(&["Set"])).0, json!({"copy": 0, "same": false}));
    party.copy(Some(&["Set"])).unwrap();
    let library = party.is_good();
    let at = library.songs.iter().position(|song| song.title == "Two").unwrap();
    assert_eq!(library.shown(&[])[at].grid, Some(new));
    has(&party.plan(Some(&["Set"])).0, json!({"same": true}));
}

/// Some cheap sticks say that they have saved what they have not.
#[test]
fn a_stick_that_loses_songs_is_found_and_repaired() {
    let mut party = Party::new("liar");
    let (_, args) = party.plan(Some(&["Set"]));
    let top = party.top.clone();
    let mut spoiled = false;
    let why = party.desk.start_with(&args, &mut |progress, _| {
        if progress["stage"] == "Comparing" && !std::mem::replace(&mut spoiled, true) {
            for song in read(&top).songs {
                let copy = decks_store::music(&top, &song);
                let mut bytes = fs::read(&copy).unwrap();
                let end = bytes.len() - 100;
                bytes[end] ^= 0xff;
                fs::write(copy, bytes).unwrap();
            }
        }
    });
    let why = why.unwrap_err();
    assert!(why.contains("“MY STICK” didn't keep") && why.contains("Copy again"), "{why}");
    assert_eq!(party.look().unwrap()["repair"], true);
    party.copy(Some(&["Set"])).unwrap();
    assert_eq!(sorted(&party.is_good()), expected(&[SET]));
    assert_eq!(party.look().unwrap()["repair"], false);
}

#[test]
fn what_doesnt_fit_is_said_before() {
    let mut party = Party::with("full", |about| about.free = 1_000_000);
    let (plan, _) = party.plan(Some(&["Set"]));
    assert!(plan["short"].as_u64().unwrap() > 1_000_000, "{plan}");
    // What nobody needs any more counts as free.
    assert_eq!(plan["short"], plan["shortAfter"]);
    let mut party = Party::new("room");
    party.copy(Some(&["Set"])).unwrap();
    has(&party.plan(Some(&["Warm-up"])).0, json!({"short": 0, "shortAfter": 0}));
}

#[test]
fn a_stick_that_cant_be_used_says_why() {
    let mut locked = Party::with("locked", |about| about.read_only = true);
    assert!(locked.look().unwrap_err().contains("can only be read"));
    let mut mac = Party::with("format", |about| about.format = Format::Other("APFS".into()));
    let why = mac.look().unwrap_err();
    assert!(why.contains("Its format is APFS") && why.contains("Disk Utility"), "{why}");
    for party in [&locked, &mac] {
        assert_eq!(fs::read_dir(&party.top).unwrap().count(), 1);
    }
}

#[test]
fn the_stick_of_somebody_else_and_a_damaged_one_are_told() {
    let mut mine = Party::new("mine");
    let other = Party::new("other");
    write_stick(
        &mut other.desk.home(),
        Ready::test_folder(&mine.top).unwrap(),
        &Wish::default(),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    has(&mine.look().unwrap(), json!({"other": true, "damaged": false, "chosen": null}));
    for n in 1..=3 {
        fs::write(mine.top.join(format!("DECKS/LIBRARY.{n}")), "nothing").unwrap();
    }
    has(&mine.look().unwrap(), json!({"other": false, "damaged": true, "update": null}));
    mine.copy(Some(&["Set"])).unwrap();
    assert_eq!(sorted(&mine.is_good()), expected(&[SET]));

    // The stick changes between the look and the yes.
    let (_, args) = mine.plan(Some(&["Warm-up"]));
    write_stick(
        &mut mine.desk.home(),
        Ready::test_folder(&mine.top).unwrap(),
        &Wish::default(),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    let now = mine.there();
    let why = mine.desk.start(&args).unwrap_err();
    assert!(why.contains("has changed since you looked at it"), "{why}");
    assert_eq!(mine.there(), now);
}

#[test]
fn it_can_be_pulled_out_after_an_eject() {
    let mut party = Party::new("eject");
    party.copy(Some(&["Set"])).unwrap();
    assert_eq!(party.sticks.eject(&json!("0")).unwrap(), json!({"name": "MY STICK"}));
    assert!(!party.top.exists());
    assert!(party.sticks.eject(&json!("0")).unwrap_err().contains("isn't there any more"));
    assert!(party.sticks.eject(&json!("7")).is_err());
}

/// The real programs of a Mac: it takes the disk off, repairs it and mounts it again. Only an image in a temporary folder.
#[cfg(target_os = "macos")]
#[test]
fn a_disk_image_on_a_mac() {
    use decks_stick::Stick;
    use std::process::Command;
    let run = |words: &[&str]| {
        let out = Command::new("hdiutil").args(words).output().unwrap();
        assert!(out.status.success(), "{words:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    for (n, format) in ["MS-DOS FAT32", "ExFAT"].iter().enumerate() {
        let mut party = Party::new(&format!("image-{n}"));
        let (image, name) = (party.desk.root.join("stick.dmg"), format!("DECKS{}{n}", std::process::id() % 10_000));
        let image = image.to_str().unwrap();
        run(&["create", "-quiet", "-size", "300m", "-layout", "MBRSPUD", "-fs", format, "-volname", &name, image]);
        run(&["attach", "-quiet", "-nobrowse", image]);
        let top = PathBuf::from("/Volumes").join(&name);
        fs::write(top.join("holiday.jpg"), "a picture").unwrap();
        let stick = Stick::test_image(&top).unwrap();
        party.sticks = Sticks::test(&party.desk.dir, vec![Drive::Real { stick, image: true }]);
        party.top = top.clone();

        // A cancel in the middle, then all of it, and then a change.
        let (_, args) = party.plan(Some(&["Warm-up"]));
        let cancelled = party.desk.exports.cancelled.clone();
        let answer = party.desk.start_with(&args, &mut |progress, stop| {
            if progress["stage"] == "Copying" && progress["done"] == 1 {
                cancelled.store(true, Ordering::Release);
                stop.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(answer.unwrap()["stopped"], true);
        assert!(!top.join("DECKS").exists());
        has(&party.copy(Some(&["Warm-up"])).unwrap(), json!({"tracks": 3, "unchecked": false}));
        assert_eq!(sorted(&party.is_good()), expected(&[WARM]));
        has(&party.copy(Some(&["Set", "Warm-up"])).unwrap(), json!({"tracks": 4, "new": 1}));
        assert_eq!(sorted(&party.is_good()), expected(&[SET, WARM]));
        party.sticks.eject(&json!("0")).unwrap();
        assert!(!top.exists());
    }
}
