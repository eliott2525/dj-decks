//! What a hurried hand does with the next song, and what the desk says about outputs and files that aren't what they were.
use super::attack::write;
use super::*;

const OLD: i16 = 9000;
const NEW: i16 = -3000;

fn steady(name: &str, number: i16) -> (Song, Decoding) {
    sound(name, 5.0, move |_| number)
}

/// The old song waits on deck A, and the file of the next one is still being opened.
fn opening() -> (Trial, u64, (Song, Decoding)) {
    let mut t = Trial::new(&[SPEAKERS]);
    t.load(0, steady("old", OLD), grid(120.0, 0.25));
    let new = steady("new", NEW);
    let wish = t.desk.wish(0, Some(&new.0)).unwrap();
    (t, wish, new)
}

/// Whether the old song is in it, and the new one.
fn songs(sound: &[Vec<f32>]) -> (bool, bool) {
    (sound[0].iter().any(|n| *n > 0.0), sound[0].iter().any(|n| *n < 0.0))
}

fn play(t: &mut Trial) {
    t.press(0, "play", Value::Null);
}

#[test]
fn k1_play_right_after_a_load_starts_the_new_song() {
    for seconds in [0.0, 0.02, 0.3, 0.9] {
        let (mut t, wish, new) = opening();
        play(&mut t);
        assert_eq!(songs(&t.run(seconds)), (false, false), "nothing before it is there");
        assert_eq!(t.desk.load(0, wish, Ok(new)), Ok(true));
        assert_eq!(songs(&t.run(0.3)), (false, true), "after {seconds} s");
        let deck = t.deck(0);
        assert_eq!((&deck["id"], &deck["state"]), (&json!("new"), &json!("playing")));
        // It is an ordinary Play, and the next one pauses it.
        play(&mut t);
        t.run(0.1);
        assert_eq!(t.deck(0)["state"], "paused");
    }
}

/// Everything after which a song that starts by itself would be a surprise.
#[test]
fn k2_it_waits_when_the_hand_has_changed_its_mind() {
    type Change = (&'static str, fn(&mut Trial));
    let changes: [Change; 6] = [
        ("Play again", play),
        ("more than a second", |t| drop(t.run(1.1))),
        ("the page is gone", |t| t.desk.release()),
        ("another view", |t| {
            t.ask("mixRest", json!({})).unwrap();
            t.ask("mixOpen", json!({})).unwrap();
        }),
        ("the cable", |t| {
            t.plug(&[]);
            t.wait(LOOK);
            t.plug(&[SPEAKERS]);
            t.choose("speakers");
        }),
        ("a sleep", |t| {
            t.sleep();
            t.desk.tick();
        }),
    ];
    for (name, change) in changes {
        let (mut t, wish, new) = opening();
        play(&mut t);
        change(&mut t);
        assert_eq!(t.desk.load(0, wish, Ok(new)), Ok(true), "{name}");
        assert_eq!(songs(&t.run(0.5)), (false, false), "{name}");
        play(&mut t);
        assert_eq!(songs(&t.run(0.3)), (false, true), "{name}");
    }
    // Another song was chosen after it.
    let (mut t, _, _) = opening();
    play(&mut t);
    let newer = steady("newer", NEW);
    let wish = t.desk.wish(0, Some(&newer.0)).unwrap();
    assert_eq!(t.desk.load(0, wish, Ok(newer)), Ok(true));
    assert_eq!(songs(&t.run(0.5)), (false, false));
}

#[test]
fn k3_a_song_that_does_not_open_gives_the_old_one_back() {
    let (mut t, wish, _) = opening();
    let cue = t.ask("mixPress", json!({"deck": 0, "press": "cueDown"}));
    assert!(cue.unwrap_err().contains("opening the next song"));
    play(&mut t);
    assert_eq!(songs(&t.run(0.2)), (false, false));
    assert_eq!(t.desk.load(0, wish, Err("gone".into())), Err("gone".into()));
    assert_eq!(songs(&t.run(0.5)), (false, false), "nobody pressed Play for the old one");
    play(&mut t);
    assert_eq!(songs(&t.run(0.3)), (true, false));
    // The library doesn't have the next one.
    play(&mut t);
    t.run(0.1);
    t.desk.wish(0, None).unwrap();
    play(&mut t);
    assert_eq!(songs(&t.run(0.3)), (true, false));
}

/// The library is busy with something else, and the desk only knows that a song is coming.
#[test]
fn k7_play_while_the_library_still_looks_for_the_song() {
    let (mut t, _, new) = opening();
    // Nobody waits for this one any more.
    t.desk.wish(0, None).unwrap();
    let load = Arc::new(());
    t.desk.coming(0, Arc::downgrade(&load));
    play(&mut t);
    assert_eq!(songs(&t.run(0.3)), (false, false));
    let wish = t.desk.wish(0, Some(&new.0)).unwrap();
    assert_eq!(songs(&t.run(0.1)), (false, false));
    assert_eq!(t.desk.load(0, wish, Ok(new)), Ok(true));
    drop(load);
    assert_eq!(songs(&t.run(0.3)), (false, true));

    // A hand on Load by mistake. The deck plays on, and Play still stops it at once.
    let load = Arc::new(());
    t.desk.coming(0, Arc::downgrade(&load));
    play(&mut t);
    t.run(0.05);
    assert_eq!(songs(&t.run(0.3)), (false, false));
    // Another song after a Play: that Play was for the one before.
    play(&mut t);
    let second = Arc::new(());
    t.desk.coming(0, Arc::downgrade(&second));
    let newer = steady("newer", OLD);
    assert_eq!(t.desk.wish(0, Some(&newer.0)), Ok(REPLACED), "the library comes to the first one first");
    drop(load);
    let wish = t.desk.wish(0, Some(&newer.0)).unwrap();
    assert_eq!(t.desk.load(0, wish, Ok(newer)), Ok(true));
    drop(second);
    assert_eq!(songs(&t.run(0.3)), (false, false));
    // The library fell over, and nobody will ever answer. The song on the deck still plays.
    let lost = Arc::new(());
    t.desk.coming(0, Arc::downgrade(&lost));
    drop(lost);
    play(&mut t);
    assert_eq!(songs(&t.run(0.3)), (true, false));
}

#[test]
fn k4_two_outputs_with_one_name_get_numbers() {
    let row = |id: &str, name: &str| Device { id: id.into(), name: name.into(), channels: 2, ..device_of(id) };
    let names = |rows: &[(&str, &str)]| {
        let mut list: Vec<_> = rows.iter().map(|(id, name)| row(id, name)).collect();
        tell_apart(&mut list);
        list.into_iter().map(|device| device.name).collect::<Vec<_>>()
    };
    assert_eq!(
        names(&[("b", "USB Audio"), ("c", "Phones"), ("a", "USB Audio")]),
        ["USB Audio (2)", "Phones", "USB Audio (1)"]
    );
    assert_eq!(names(&[("b", "USB Audio"), ("c", "Phones")]), ["USB Audio", "Phones"]);
}

/// Two loads right after each other, because the first one was the wrong row. The song of the first one never sounds,
/// however far it had come, and it is never in the way of the second one.
#[test]
fn k8_a_play_belongs_to_the_newest_load() {
    // When the library finds the first one: before the hand chooses the second one, after it, or not at all.
    for (found, late) in [(0, false), (0, true), (1, false), (1, true), (2, false), (2, true)] {
        let mut t = Trial::new(&[SPEAKERS]);
        t.load(0, steady("old", OLD), grid(120.0, 0.25));
        let (wrong, right) = (steady("wrong", OLD), steady("right", NEW));
        let [one, two] = [Arc::new(()), Arc::new(())];
        t.desk.coming(0, Arc::downgrade(&one));
        let before = (found == 0).then(|| t.desk.wish(0, Some(&wrong.0)).unwrap());
        t.desk.coming(0, Arc::downgrade(&two));
        if !late {
            play(&mut t);
        }
        let after = (found == 1).then(|| t.desk.wish(0, Some(&wrong.0)).unwrap());
        assert_eq!(after, (found == 1).then_some(REPLACED));
        if let Some(wish) = before.or(after) {
            assert_eq!(t.desk.load(0, wish, Ok(wrong)), Ok(false));
            assert_eq!(t.deck(0)["id"], "old", "it never comes onto the deck");
        }
        drop(one);
        assert_eq!(songs(&t.run(0.2)), (false, false));
        if late {
            play(&mut t);
        }
        let wish = t.desk.wish(0, Some(&right.0)).unwrap();
        assert_eq!(t.desk.load(0, wish, Ok(right)), Ok(true));
        drop(two);
        assert_eq!(songs(&t.run(0.3)), (false, true), "{found} {late}");
    }
    // The library doesn't have the second one. The song on the deck stays, and waits for its own Play.
    let (mut t, first, wrong) = opening();
    let load = Arc::new(());
    t.desk.coming(0, Arc::downgrade(&load));
    play(&mut t);
    t.desk.wish(0, None).unwrap();
    drop(load);
    assert_eq!(t.desk.load(0, first, Ok(wrong)), Ok(false));
    assert_eq!(songs(&t.run(0.5)), (false, false));
    play(&mut t);
    assert_eq!(songs(&t.run(0.3)), (true, false));
}

fn device_of(id: &str) -> Device {
    Device { id: id.into(), name: String::new(), channels: 2, default: false, place: Place::Unknown }
}

/// A new tag in the Finder, another name or another file in its place change nothing of what is read.
#[test]
fn k5_only_new_content_counts_as_a_change() {
    use std::os::unix::fs::PermissionsExt;
    let snapshot = |path: &PathBuf| crate::audio::Source::snapshot(path).unwrap();
    let path = write(RATE as u32, 1, 1, true);
    let before = snapshot(&path);
    std::thread::sleep(Duration::from_millis(20));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(snapshot(&path) != before && !before.rewritten());
    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    std::io::Write::write_all(&mut file, &[0; 4]).unwrap();
    assert!(before.rewritten());
    let before = snapshot(&path);
    fs::rename(write(RATE as u32, 2, 2, true), &path).unwrap();
    assert!(!before.rewritten());
    fs::remove_file(&path).unwrap();
    assert!(!before.rewritten());
}

#[test]
fn k6_a_song_whose_file_changed_says_so() {
    let (mut t, wish, new) = opening();
    t.desk.load(0, wish, Ok(new)).unwrap();
    t.desk.changed(0, wish - 1);
    assert_eq!((&t.deck(0)["damaged"], t.note().as_str()), (&json!(false), ""), "that was the song before");
    t.desk.changed(0, wish);
    assert_eq!(t.deck(0)["damaged"], true);
    assert!(t.note().contains("new") && t.note().contains("Load it again"));
    // The next one is fine.
    t.run(0.1);
    t.load(0, steady("next", NEW), None);
    assert_eq!(t.deck(0)["damaged"], false);
}
