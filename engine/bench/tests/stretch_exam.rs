//! The sounds of `stretch_lab --exam`, and the measures of notes that lie beside or under other sounds. An exam is only
//! fair when a perfect key lock passes it with any seed.

use deck_bench::measure::stretch::exam::{HELD, Kind, Sound, percents};
use deck_bench::measure::stretch::{
    Model, Piece, Ride, Taste, Windows, beside_stabs, distance, hits, play, through_kicks, under_kicks,
};
use deck_core::Frame;

const RATE: u32 = 48_000;
/// Different from the reference in ways that nobody hears.
const OTHER: Taste = Taste { whole_drums: true, turn: 0.15, apart: 1.7, noise: 3 };

fn perfect(piece: Piece, ride: &Ride, seconds: f64, taste: Taste) -> Vec<Frame> {
    piece.direct(RATE, ride, (seconds * f64::from(RATE)) as usize, None, taste)
}

/// Runs a check for a few seeds at the same time, each at another tempo.
fn seeds(check: impl Fn(u64, f64) + Sync) {
    std::thread::scope(|scope| {
        for (seed, percent) in [(1, -15.9), (2, 6.1), (3, -3.3), (4, 15.9)] {
            let check = &check;
            scope.spawn(move || check(seed, percent));
        }
    });
}

#[test]
fn a_seed_always_gives_the_same_sounds_and_another_seed_gives_others() {
    let kinds = [Kind::Kicks(0), Kind::Mix(0), Kind::Mix(1), Kind::Voice, Kind::Noise, Kind::Held(1), Kind::Stabs];
    for kind in kinds {
        let sound = |seed| Piece::Exam(Sound { kind, seed }).material(RATE, 40_000);
        assert_eq!(sound(5), sound(5));
        assert!(sound(5) != sound(6), "{kind:?}");
    }
    assert_eq!(percents(5), percents(5));
    assert_ne!(percents(5), percents(6));
    for seed in 0..200 {
        let all = percents(seed);
        assert!(all.len() == 13 && all[0] == 0.0 && all.iter().all(|percent| percent.abs() < 16.0));
        for kind in [Kind::Kicks(0), Kind::Kicks(1), Kind::Kicks(2), Kind::KicksWithBass, Kind::House] {
            let starts = Piece::Exam(Sound { kind, seed }).groove().starts(RATE, 9 * RATE as usize);
            let nearest = starts.windows(2).map(|pair| pair[1] - pair[0]).fold(f64::MAX, f64::min);
            assert!(nearest > 0.17 * f64::from(RATE), "{kind:?} with seed {seed}: {nearest}");
        }
    }
}

#[test]
fn perfect_kicks_pass_any_exam() {
    seeds(|seed, percent| {
        for kind in [Kind::Kicks(0), Kind::Kicks(1), Kind::Kicks(2), Kind::House, Kind::KicksWithBass] {
            let piece = Piece::Exam(Sound { kind, seed });
            let ride = Ride::steady(0.0, percent);
            let sound = perfect(piece, &ride, 4.0, OTHER);
            let wanted = perfect(piece, &ride, 4.0, Taste::default());
            let last = sound.len() - RATE as usize / 2;
            let starts = piece.groove().starts(RATE, 2 * sound.len());
            let at: Vec<f64> = starts.into_iter().filter_map(|kick| ride.when(kick, last)).collect();
            for hit in hits(&sound, &wanted, RATE, &at, kind != Kind::KicksWithBass) {
                let why = format!("{kind:?} with seed {seed} at {percent}%: {hit:?}");
                assert!(!hit.missing() && !hit.twice() && hit.late.abs() < 0.3 && hit.rise < 0.4, "{why}");
                assert!(hit.attack.abs() < 1.5 && hit.level.abs() < 1.5, "{why}");
            }
        }
    });
}

#[test]
fn perfect_held_sounds_and_mixes_pass_any_exam() {
    seeds(|seed, percent| {
        let ride = Ride::steady(0.25 * f64::from(RATE), percent);
        for which in 0..HELD.len() as u64 {
            let piece = Piece::Exam(Sound { kind: Kind::Held(which), seed });
            let sound = perfect(piece, &ride, 4.0, OTHER);
            let found = Model::new(piece, RATE, &ride, sound.len()).compare(&sound);
            let why = format!("{} with seed {seed} at {percent}%: {found:?}", HELD[which as usize]);
            assert!(found.moves < 1.0 && found.added < -60.0 && found.rough < -40.0, "{why}");
        }
        for kind in [Kind::Mix(0), Kind::Mix(1), Kind::Mix(2), Kind::Voice] {
            let piece = Piece::Exam(Sound { kind, seed });
            // Drums may keep their length or not, and the exam takes the nearer one.
            let wanted = perfect(piece, &ride, 4.0, Taste { whole_drums: true, ..Taste::default() });
            let far = distance(&perfect(piece, &ride, 4.0, OTHER), &wanted, RATE);
            assert!(far < 0.5, "{kind:?} with seed {seed} at {percent}%: {far}");
        }
    });
}

/// Mixes `sound` with another version of it: `share(n)` of the other one at frame `n`.
fn between(sound: &[Frame], other: &[Frame], share: impl Fn(usize) -> f32) -> Vec<Frame> {
    let mix = |n: usize, side: usize| sound[n][side] + share(n) * (other[n][side] - sound[n][side]);
    (0..sound.len()).map(|n| [mix(n, 0), mix(n, 1)]).collect()
}

/// 1 from `from` to `to` ms after each kick, and 0 elsewhere, with short ways between them.
fn near_kicks(at: &[f64], from: f64, to: f64) -> impl Fn(usize) -> f32 + '_ {
    move |n| {
        let near = |kick: &f64| {
            let ms = (n as f64 - kick) / f64::from(RATE) * 1000.0;
            ((ms - from) / 4.0).clamp(0.0, 1.0) * ((to - ms) / 4.0).clamp(0.0, 1.0)
        };
        at.iter().map(near).fold(0.0, f64::max) as f32
    }
}

#[test]
fn a_note_that_changes_under_a_kick_is_caught() {
    let ride = Ride::steady(0.25 * f64::from(RATE), 6.0);
    let piece = Piece::UnderKick;
    let wanted = perfect(piece, &ride, 4.0, Taste::default());
    let listen = |sound: &[Frame]| under_kicks(sound, &wanted, RATE, &piece.followed());
    let starts = piece.groove().starts(RATE, 6 * RATE as usize);
    let at: Vec<f64> = starts.into_iter().filter_map(|kick| ride.when(kick, wanted.len())).collect();
    let sound = perfect(piece, &ride, 4.0, OTHER);
    let clean = listen(&sound);
    assert!(clean.moves < 1.5 && clean.turns < 8.0, "{clean:?}");

    // The kick alone is the same sound without its notes.
    let kick: Vec<Frame> = perfect(Piece::Kicks, &ride, 4.0, OTHER).iter().map(|f| f.map(|side| 0.6 * side)).collect();
    let quieter = between(&sound, &kick, |_| 0.5);
    let dip = listen(&between(&sound, &quieter, near_kicks(&at, 0.0, 60.0)));
    assert!((dip.moves - 6.0).abs() < 1.2, "half as loud for 60 ms: {dip:?}");
    let stop = listen(&between(&sound, &kick, near_kicks(&at, -10.0, 40.0)));
    assert!(stop.moves > 15.0, "silent for 50 ms: {stop:?}");

    // Only right gets another turn, by an eighth of a wave.
    let turned = perfect(piece, &ride, 4.0, Taste { turn: OTHER.turn + 0.125, ..OTHER });
    let right: Vec<Frame> = sound.iter().zip(&turned).map(|(a, b)| [a[0], b[1]]).collect();
    let apart = listen(&between(&sound, &right, near_kicks(&at, 0.0, 80.0)));
    assert!((apart.turns - 45.0).abs() < 6.0, "{apart:?}");
}

#[test]
fn a_bass_that_starts_anew_at_each_kick_is_caught() {
    let ride = Ride::steady(0.25 * f64::from(RATE), -6.0);
    let piece = Piece::ThroughKicks;
    let wanted = perfect(piece, &ride, 5.0, Taste::default());
    let listen = |sound: &[Frame]| through_kicks(sound, &wanted, RATE, piece, &ride);
    let sound = perfect(piece, &ride, 5.0, OTHER);
    let clean = listen(&sound);
    assert!(clean.moves < 0.5 && clean.turns < 5.0, "{clean:?}");

    // From one kick to the next, the wave is a sixth of a turn further.
    let turned = perfect(piece, &ride, 5.0, Taste { turn: OTHER.turn + 1.0 / 6.0, ..OTHER });
    let starts = piece.groove().starts(RATE, 6 * RATE as usize);
    let at: Vec<f64> = starts.into_iter().filter_map(|kick| ride.when(kick, wanted.len())).collect();
    let odd = |n: usize| (at.iter().filter(|kick| **kick <= n as f64).count() % 2) as f32;
    let jumping = listen(&between(&sound, &turned, odd));
    assert!((jumping.turns - 60.0).abs() < 5.0 && jumping.moves < 0.5, "{jumping:?}");

    let quiet: Vec<Frame> = sound.iter().map(|frame| frame.map(|side| 0.7 * side)).collect();
    let uneven = listen(&between(&sound, &quiet, odd));
    assert!((uneven.moves - 3.1).abs() < 0.4 && uneven.turns < 5.0, "{uneven:?}");
}

#[test]
fn what_is_left_beside_a_short_chord_is_measured() {
    let ride = Ride::steady(0.0, -8.0);
    let sound = perfect(Piece::Stabs, &ride, 4.0, OTHER);
    let listen = |sound: &[Frame]| beside_stabs(sound, RATE, Piece::Stabs, &ride);
    assert!(listen(&sound).iter().all(|db| *db < -100.0));
    let shift = RATE as usize * 60 / 1000;
    let copy = |late: bool| {
        let mut out = sound.clone();
        for n in shift..sound.len() {
            let (to, from) = if late { (n, n - shift) } else { (n - shift, n) };
            for side in 0..2 {
                out[to][side] += 0.03 * sound[from][side];
            }
        }
        listen(&out)
    };
    // A copy at -30.5 dB, 60 ms away, so it fills both windows.
    let ([before, after], [before_late, after_late]) = (copy(false), copy(true));
    assert!(before > -33.0 && before < -28.0 && after < -100.0, "{before} and {after}");
    assert!(after_late > -33.0 && after_late < -28.0 && before_late < -100.0, "{before_late} and {after_late}");

    // The simple machine has short windows, so it keeps the silence.
    let track = Piece::Stabs.material(RATE, 6 * RATE as usize);
    let windows = listen(&play(&mut Windows::new(RATE), &track, &ride, sound.len()));
    assert!(windows.iter().all(|db| *db < -30.0), "{windows:?}");
}
