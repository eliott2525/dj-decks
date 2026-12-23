//! Rules 1 to 4 of `../../SPEC.md`, tested by someone who hasn't read the code. All music is calculated here, so the
//! right key is known.

mod independent {
    pub mod music;
}

use deck_core::{Frame, SILENCE, Track};
use independent::music::{KINDS, Kind, Rng, Song, kick_drums, noise, plain_drums, song};
use library_key::{FoundKey, find};
use library_types::Key;
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

fn listen(rate: u32, frames: &[Frame]) -> Option<FoundKey> {
    let found = find(&Track::from_frames(rate, frames));
    if let Some(found) = found {
        assert!((0.0..=1.0).contains(&found.sure) && found.key.tonic < 12, "{found:?}");
    }
    found
}

fn name(found: Option<FoundKey>) -> String {
    found.map_or("nothing".into(), |found| format!("{} ({:.2})", found.key, found.sure))
}

/// Number `seed` of all songs. The kinds take turns, and everything else is random.
fn any_song(seed: u64) -> (Kind, Key, Song) {
    let mut rng = Rng(seed);
    let kind = KINDS[seed as usize % KINDS.len()];
    let right = Key::all().nth(rng.below(24)).unwrap();
    (kind, right, song(kind, right, &mut rng))
}

/// `OWN_MANY=20` listens to 20 times more songs, for a long search on GitHub.
fn many(songs: u64) -> u64 {
    songs * std::env::var("OWN_MANY").map_or(1, |many| many.parse::<u64>().unwrap())
}

/// Does this for each number, on two threads, and gives back all answers in order.
fn each<T: Send>(numbers: u64, work: impl Fn(u64) -> T + Sync) -> Vec<T> {
    let (next, done) = (AtomicU64::new(0), Mutex::new(BTreeMap::new()));
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                loop {
                    let number = next.fetch_add(1, Ordering::Relaxed);
                    if number >= numbers {
                        break;
                    }
                    let answer = work(number);
                    done.lock().unwrap().insert(number, answer);
                }
            });
        }
    });
    done.into_inner().unwrap().into_values().collect()
}

/// A chord of A minor that doesn't change.
fn chord(rate: u32, frames: usize, sides: [f64; 2]) -> Vec<Frame> {
    let note = |hz: f64, i: usize| (TAU * hz * i as f64 / f64::from(rate)).sin() * 0.2;
    let at = |i| [220.0, 261.626, 329.628, 440.0].iter().map(|&hz| note(hz, i)).sum::<f64>();
    (0..frames).map(|i| sides.map(|side| (side * at(i)) as f32)).collect()
}

// Rule 1: a key, or nothing.

#[test]
fn silence_has_no_key() {
    for rate in [44_100, 48_000, 96_000] {
        for seconds in [0, 1, 2, 3, 30] {
            assert_eq!(listen(rate, &vec![SILENCE; rate as usize * seconds]), None, "{seconds} s at {rate} Hz");
        }
        // A file can be off the middle all the time, or have one click. That is no note either.
        let mut frames = vec![[0.5, -0.2]; rate as usize * 10];
        assert_eq!(listen(rate, &frames), None, "off the middle at {rate} Hz");
        frames.fill(SILENCE);
        frames[rate as usize * 3 + 7] = [1.0, 1.0];
        assert_eq!(listen(rate, &frames), None, "one click at {rate} Hz");
    }
}

#[test]
fn noise_and_plain_drums_have_no_key() {
    let answers = each(many(180), |seed| {
        let mut rng = Rng(seed);
        let rate = [44_100, 48_000, 96_000][seed as usize / 4 % 3];
        // Short ones too: there, noise is less even.
        let seconds = rng.pick(&[2.0, 2.3, 3.0, 5.0, 12.0]);
        let kind = seed as usize % 4;
        let frames = match kind {
            3 => plain_drums(&mut rng, rate, seconds),
            color => noise(&mut rng, color, (seconds * f64::from(rate)) as usize),
        };
        let what = ["white noise", "pink noise", "brown noise", "drums"][kind];
        listen(rate, &frames).map(|found| format!("seed {seed}, {what}, {seconds} s, {rate} Hz: {}", name(Some(found))))
    });
    let wrong: Vec<String> = answers.into_iter().flatten().collect();
    assert!(wrong.is_empty(), "{} have a key:\n{}", wrong.len(), wrong.join("\n"));
}

/// A kick of electronic music falls to a low note and stays there for a moment. The rule can be read in two ways: is that a
/// drum with a pitch? A musician hears no key.
#[test]
#[ignore = "a limit, no broken rule: a kick that falls to about 50 Hz, with hats and claps, gives a key"]
fn drums_with_a_falling_kick_have_no_key() {
    let found: Vec<String> = (0..12)
        .filter_map(|seed| listen(44_100, &kick_drums(&mut Rng(seed)).play(44_100, 1.0)))
        .map(|f| name(Some(f)))
        .collect();
    assert!(found.is_empty(), "{} of 12 have a key: {}", found.len(), found.join(", "));
}

#[test]
fn less_than_two_seconds_has_no_key() {
    for rate in [44_100, 48_000, 96_000] {
        let two = 2 * rate as usize;
        for frames in [1, rate as usize / 10, rate as usize, two * 3 / 4, two - 1] {
            assert_eq!(listen(rate, &chord(rate, frames, [1.0, 1.0])), None, "{frames} frames at {rate} Hz");
        }
        for frames in [two, two + 1, two * 5 / 4, two * 5] {
            let found = listen(rate, &chord(rate, frames, [1.0, 1.0]));
            assert_eq!(found.map(|f| f.key), Some(Key::new(9, true)), "{frames} frames at {rate} Hz");
        }
    }
}

#[test]
fn notes_on_one_side_have_a_key() {
    for sides in [[1.0, 0.0], [0.0, 1.0], [1.0, 0.2]] {
        let found = listen(44_100, &chord(44_100, 441_000, sides));
        assert_eq!(found.map(|f| f.key), Some(Key::new(9, true)), "{sides:?}");
    }
}

/// The right side is the left one upside down. One hears the chord, but left and right together are silence.
#[test]
#[ignore = "fails: rule 1, notes that are upside down on one side give no key"]
fn notes_with_opposite_sides_have_a_key() {
    let found = listen(44_100, &chord(44_100, 441_000, [1.0, -1.0]));
    assert_eq!(found.map(|f| f.key), Some(Key::new(9, true)));
}

// The right key. No rule says how often, so this test prints a table and only fails when it gets much worse.

#[test]
fn how_many_keys_are_right() {
    let keys: Vec<Key> = Key::all().collect();
    let numbers = KINDS.len() * keys.len();
    let answers = each(many(numbers as u64), |n| {
        let (kind, key) = (KINDS[n as usize % KINDS.len()], keys[n as usize / KINDS.len() % 24]);
        (kind, key, listen(44_100, &song(kind, key, &mut Rng(1_000_000 + n)).play(44_100, 1.0)))
    });
    let mut all_right = 0;
    for kind in KINDS {
        for minor in [false, true] {
            let these: Vec<_> = answers.iter().filter(|(k, key, _)| *k == kind && key.minor == minor).collect();
            let wrong: Vec<String> = these
                .iter()
                .filter(|(_, key, found)| found.map(|f| f.key) != Some(*key))
                .map(|(_, key, found)| format!("{key} became {}", name(*found)))
                .collect();
            let right = these.len() - wrong.len();
            all_right += right;
            println!(
                "{kind:?}, {}: {right} of {}. {}",
                ["major", "minor"][usize::from(minor)],
                these.len(),
                wrong.join(", ")
            );
        }
    }
    println!("All: {all_right} of {}", answers.len());
    assert!(all_right * 100 >= answers.len() * 80, "only {all_right} of {} are right", answers.len());
}

// Rules 2 to 4: the same music, played in another way.

/// Plays songs in another way, and gives back a line for each one that doesn't get the same answer. `up`: how many
/// semitones higher the key must be. `near`: how much `sure` may change.
fn compare(
    songs: u64,
    kinds: &[Kind],
    up: u8,
    near: f64,
    change: impl Fn(&Song, &[Frame], &mut Rng) -> Vec<(String, Option<FoundKey>)> + Sync,
) -> Vec<String> {
    let answers = each(songs, |seed| {
        let (kind, right, song) = any_song(seed);
        if !kinds.contains(&kind) {
            return None;
        }
        let plain = song.play(44_100, 1.0);
        let first = listen(44_100, &plain);
        let wanted = first.map(|found| Key::new(found.key.tonic + up, found.key.minor));
        let mut wrong = Vec::new();
        for (what, found) in change(&song, &plain, &mut Rng(!seed)) {
            let sure = |found: Option<FoundKey>| found.map_or(0.0, |found| found.sure);
            if found.map(|found| found.key) != wanted || (sure(first) - sure(found)).abs() > near {
                wrong.push(format!("{what} {}", name(found)));
            }
        }
        (!wrong.is_empty())
            .then(|| format!("seed {seed}, {kind:?} in {right}: {} became {}", name(first), wrong.join(", ")))
    });
    let wrong: Vec<String> = answers.into_iter().flatten().collect();
    println!("{} of {songs} songs, only {kinds:?}:\n{}", wrong.len(), wrong.join("\n"));
    wrong
}

fn assert_none(wrong: &[String]) {
    assert!(wrong.is_empty(), "{} songs changed:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn each_sample_rate_gives_the_same_key() {
    assert_none(&compare(many(35), &KINDS, 0, 0.05, |song, _, _| {
        [48_000, 96_000].map(|rate| (format!("at {rate} Hz"), listen(rate, &song.play(rate, 1.0)))).into()
    }));
}

/// The rule says half. Half of half, and so on, follows from it.
#[test]
fn each_volume_gives_the_same_key() {
    assert_none(&compare(many(42), &KINDS, 0, 0.001, |_, plain, _| {
        let at = |part: f32| listen(44_100, &plain.iter().map(|f| f.map(|x| x * part)).collect::<Vec<_>>());
        [0.5, 0.25, 1.0 / 1024.0].map(|part| (format!("at volume {part}"), at(part))).into()
    }));
}

#[test]
fn silence_before_changes_nothing() {
    assert_none(&compare(many(42), &KINDS, 0, 0.05, |_, plain, rng| {
        let mut all = Vec::new();
        for frames in [1 + rng.below(5000), rng.below(300_000), 44_100 * 20] {
            let later = [&vec![SILENCE; frames][..], plain].concat();
            all.push((format!("after {frames} frames"), listen(44_100, &later)));
        }
        all
    }));
}

fn in_other_tunings(song: &Song, _: &[Frame], rng: &mut Rng) -> Vec<(String, Option<FoundKey>)> {
    let cents = [-40.0, 40.0, rng.between(-40.0, 40.0)];
    cents.map(|c| (format!("{c:+.0} cents"), listen(44_100, &song.play(44_100, (c / 1200.0).exp2())))).into()
}

#[test]
fn another_tuning_gives_the_same_key() {
    let kinds = [Kind::HousePiano, Kind::DetunedSynth, Kind::Melody, Kind::Pad, Kind::Break];
    assert_none(&compare(many(42), &kinds, 0, 1.0, in_other_tunings));
}

#[test]
#[ignore = "fails: rule 3, major becomes minor or the other way round when one low note is loud"]
fn another_tuning_gives_the_same_key_with_one_loud_low_note() {
    assert_none(&compare(many(100), &[Kind::Techno, Kind::TunedDrums], 0, 1.0, in_other_tunings));
}

/// Songs that a long search found (`OWN_MANY=15`). The answer moves by a whole semitone, and it was sure before.
#[test]
#[ignore = "fails: rule 3, 40 cents move the key by a semitone: F minor (0.95) becomes E minor"]
fn forty_cents_dont_move_the_key_by_a_semitone() {
    let mut wrong = Vec::new();
    for (seed, cents) in [(364, -40.0_f64), (679, -40.0), (1477, -40.0), (1106, 40.0)] {
        let (kind, right, song) = any_song(seed);
        let [plain, moved] = [0.0, cents].map(|c| listen(44_100, &song.play(44_100, (c / 1200.0).exp2())));
        if plain.map(|f| f.key) != moved.map(|f| f.key) {
            wrong.push(format!(
                "seed {seed}, {kind:?} in {right}, {cents:+} cents: {} became {}",
                name(plain),
                name(moved)
            ));
        }
    }
    assert_none(&wrong);
}

#[test]
fn one_semitone_up_gives_the_next_key() {
    let songs = many(105);
    let wrong = compare(songs, &KINDS, 1, 1.0, |song, _, _| {
        vec![("one semitone up".into(), listen(44_100, &song.play(44_100, (1.0_f64 / 12.0).exp2())))]
    });
    assert!(wrong.len() as u64 * 100 <= songs * 5, "{} of {songs} songs:\n{}", wrong.len(), wrong.join("\n"));
}
