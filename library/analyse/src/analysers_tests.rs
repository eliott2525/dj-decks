//! The beats with a made-up listener in place of the AI model, and the way to leave a slow analysis.

use super::*;
use std::time::Instant;

/// A kick on each beat of 125 BPM for a minute, with quiet noise between them. The first one is at 0.4 seconds.
fn kicks() -> std::sync::Arc<Track> {
    let mut noise = 1_u32;
    let frames: Vec<[f32; 2]> = (0..44_100 * 60)
        .map(|n| {
            let time = f64::from(n) / 44_100.0 - 0.4;
            let since = time.rem_euclid(0.48);
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let turns = 50.0 * since + 3.0 * (1.0 - (-since / 0.03).exp());
            let kick = 0.7 * (std::f64::consts::TAU * turns).sin() * (-since / 0.1).exp();
            let x = if time < 0.0 { 0.0 } else { kick } + f64::from(noise >> 16) / 65_536.0 * 0.002;
            [x as f32; 2]
        })
        .collect();
    Track::from_frames(44_100, &frames)
}

/// A listener who hears all beats, and a first beat of a bar on every beat that `first` says.
fn heard(first: impl Fn(usize) -> bool) -> Heard {
    let mut heard = Heard { rate: 50.0, beat: vec![-8.0; 3000], first: vec![-8.0; 3000] };
    for n in 0..124 {
        let place = ((0.4 + 0.48 * n as f64) * 50.0).round() as usize;
        heard.beat[place] = 8.0;
        if first(n) {
            heard.first[place] = 8.0;
        }
    }
    heard
}

fn grid(answer: Answer) -> (Grid, bool, bool) {
    match answer {
        Answer::Grid { grid: Some(grid), beats_doubt, bar_doubt } => (grid, beats_doubt, bar_doubt),
        other => panic!("{other:?}"),
    }
}

/// Rule A9: what is known without the model, and with it.
#[test]
fn the_first_beat_of_the_bar_needs_a_listener() {
    let track = kicks();
    let (alone, beats_doubt, bar_doubt) = grid(found(&track, None));
    assert!((alone.bpm - 125.0).abs() < 0.01 && !alone.bar && !beats_doubt && bar_doubt, "{alone:?}");

    // The third beat is the first one of a bar.
    let (with, beats_doubt, bar_doubt) = grid(found(&track, Some(&heard(|n| n % 4 == 2))));
    assert!((with.bpm - 125.0).abs() < 0.01 && with.bar && !beats_doubt && !bar_doubt, "{with:?}");
    let off = (with.first - 0.4 - 0.96).rem_euclid(1.92);
    assert!(off.min(1.92 - off) < 0.02, "{with:?}");

    // Two beats of the bar are as likely: a guess, with a doubt.
    let (unsure, _, bar_doubt) = grid(found(&track, Some(&heard(|n| n % 2 == 0))));
    assert!(unsure.bar && bar_doubt, "{unsure:?}");
    // Bars of three beats have no first beat of four.
    let (waltz, _, bar_doubt) = grid(found(&track, Some(&heard(|n| n % 3 == 0))));
    assert!(!waltz.bar && bar_doubt, "{waltz:?}");
    // Nobody hears where a bar begins.
    let (unknown, _, bar_doubt) = grid(found(&track, Some(&heard(|_| false))));
    assert!(!unknown.bar && bar_doubt, "{unknown:?}");
}

/// The same choice as in the test window: when only the model doubts that there is a steady tempo, the lines stay.
#[test]
fn lines_that_only_the_model_doubts_stay_with_a_doubt() {
    let lines = Found { bpm: 125.0, first: 0.4, sure: 1.0, bar: Bar::Unknown };
    let grid = Grid { bpm: 125.0, first: 0.4, bar: false };
    let stays = Answer::Grid { grid: Some(grid), beats_doubt: true, bar_doubt: true };
    assert_eq!(answer(best(None, || Some(lines))), stays);
    assert_eq!(best(None, || None), None);
    // What the finder says with the model counts, and then nobody asks for more.
    let with = Found { bpm: 93.75, bar: Bar::Sure, ..lines };
    assert_eq!(best(Some(with), || panic!("asked twice")), Some(with));

    // It hears 100 beats a minute where 125 are.
    let track = kicks();
    let mut other = Heard { rate: 50.0, beat: vec![-8.0; 3000], first: vec![-8.0; 3000] };
    (0..100).for_each(|n| other.beat[n * 30 + 7] = 8.0);
    let Answer::Grid { grid: Some(grid), beats_doubt: true, bar_doubt: true } = found(&track, Some(&other)) else {
        panic!("no doubt")
    };
    assert!((grid.bpm - 125.0).abs() < 0.01, "{grid:?}");
}

#[test]
fn doubts_come_from_the_finder() {
    let found = |sure, bar| answer(Some(Found { bpm: 120.0, first: -1e-9, sure, bar }));
    let grid = |bar| Some(Grid { bpm: 120.0, first: 0.0, bar });
    let all = [
        (0.8, Bar::Sure, Answer::Grid { grid: grid(true), beats_doubt: false, bar_doubt: false }),
        (0.79, Bar::Sure, Answer::Grid { grid: grid(true), beats_doubt: true, bar_doubt: false }),
        (1.0, Bar::Unsure, Answer::Grid { grid: grid(true), beats_doubt: false, bar_doubt: true }),
        (1.0, Bar::Unknown, Answer::Grid { grid: grid(false), beats_doubt: false, bar_doubt: true }),
        (1.0, Bar::Other(3), Answer::Grid { grid: grid(false), beats_doubt: false, bar_doubt: true }),
    ];
    for (sure, bar, wanted) in all {
        assert_eq!(found(sure, bar), wanted);
    }
    assert_eq!(answer(None), Answer::Grid { grid: None, beats_doubt: true, bar_doubt: true });
}

/// Rule A9: with the model is always newer, also than a later finder without it.
#[test]
fn an_answer_with_the_model_is_never_replaced_by_one_without() {
    assert_eq!((beats_version(false), beats_version(true)), (BEATS, LISTENED + BEATS));
    assert_eq!(beats(None, 1).unwrap().version(), BEATS);
    const { assert!(BEATS < LISTENED) }
}

#[test]
fn a_file_that_is_no_model_is_refused_with_a_text() {
    let file = std::env::temp_dir().join(format!("no model {}.onnx", std::process::id()));
    let mut random = 1_u32;
    let noise: Vec<u8> = (0..5000)
        .map(|_| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (random >> 24) as u8
        })
        .collect();
    for bytes in [&b""[..], b"This is no model.", &noise] {
        std::fs::write(&file, bytes).unwrap();
        let why = beats(Some(&file), 1).err().unwrap();
        assert!(
            why.starts_with("The file of the AI model can't be used: ") && why.contains("Download it again"),
            "{why}"
        );
    }
    std::fs::remove_file(&file).unwrap();
    assert!(beats(Some(&file), 1).is_err());
}

/// Rule A6, for the analyses that can't look at `stop` themselves.
#[test]
fn a_slow_analysis_is_left_alone_after_a_stop() {
    let track = Track::from_frames(44_100, &[[0.5; 2]; 100]);
    let stop = AtomicBool::new(false);
    assert_eq!(until(&stop, &track, |track, _| track.len()), Some(Some(100)));
    let start = Instant::now();
    let (tell, told) = sync_channel(1);
    let slow = move |_: &Track, left: &AtomicBool| {
        std::thread::sleep(Duration::from_secs(2));
        let _ = tell.send(left.load(Ordering::Relaxed));
    };
    let answer = std::thread::scope(|scope| {
        let work = scope.spawn(|| until(&stop, &track, slow));
        std::thread::sleep(Duration::from_millis(50));
        stop.store(true, Ordering::Relaxed);
        work.join().unwrap()
    });
    assert_eq!(answer, None);
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(told.recv(), Ok(true), "the thread hears that nobody waits any more");
    // A panic keeps its text.
    let panic = catch_unwind(AssertUnwindSafe(|| until(&AtomicBool::new(false), &track, |_, _| panic!("it broke"))));
    assert_eq!(panic.unwrap_err().downcast_ref::<&str>(), Some(&"it broke"));
}

/// Only so many songs are with the AI model at once. One that waits hears of a stop, and a panic gives the turn back.
#[test]
fn turns_are_never_lost() {
    let turns = Arc::new(Turns { free: Mutex::new(1), changed: Condvar::new() });
    let go = AtomicBool::new(false);
    let first = turns.clone().take(&go).unwrap();
    let stopped = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| turns.clone().take(&stopped).is_none());
        std::thread::sleep(Duration::from_millis(20));
        assert!(!waits.is_finished());
        stopped.store(true, Ordering::Relaxed);
        assert!(waits.join().unwrap());
        let next = scope.spawn(|| turns.clone().take(&go).is_some());
        drop(first);
        assert!(next.join().unwrap());
    });
    let again = turns.clone();
    let panicked = catch_unwind(AssertUnwindSafe(move || {
        let _turn = again.take(&AtomicBool::new(false));
        panic!("on purpose");
    }));
    assert!(panicked.is_err());
    assert_eq!(*turns.lock(), 1);
}
