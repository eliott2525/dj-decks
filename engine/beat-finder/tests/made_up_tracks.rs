//! Whole tracks that we calculated ourselves: is each beat of the grid where the kick starts?

mod made_up;

use beat_finder::{Found, find};
use deck_core::{Frame, Track};
use made_up::{MadeUp, Random, Recipe, Style, make};

/// How far the grid may be from a kick, in ms.
const NEAR: f64 = 5.0;
/// 7 minutes, so that a tempo that is only nearly right shows at the end.
const LONG: f64 = 420.0;

/// How far the grid is from a time, in ms. Above 0 when the grid is late.
fn off(found: &Found, time: f64) -> f64 {
    let gap = 60.0 / found.bpm;
    let beat = ((time - found.first) / gap).round();
    (found.first + beat * gap - time) * 1000.0
}

/// The grid must be on every kick and snare that lies on a beat, and on the very last beat of the track.
fn check(name: &str, recipe: &Recipe) {
    let made = make(recipe);
    let found = find(&made.track).unwrap_or_else(|| panic!("{name}: no steady tempo found"));
    let last = made.beats.last().expect("the track has beats");
    for time in made.hit.iter().chain([last]) {
        let off = off(&found, *time);
        assert!(off.abs() < NEAR, "{name}: {off:.1} ms off at {time:.1} s, with {found:?} for {} BPM", recipe.bpm);
    }
    assert!((found.bpm - recipe.bpm).abs() < 0.002, "{name}: {found:?} for {} BPM", recipe.bpm);
}

fn plain(bpm: f64) -> Recipe {
    Recipe::plain(1, bpm, LONG)
}

#[test]
fn round_tempos_come_out_exactly() {
    for bpm in [96.0, 124.0, 127.5, 174.3] {
        let made = make(&Recipe::plain(2, bpm, 90.0));
        assert_eq!(find(&made.track).map(|f| (f.bpm * 1e6).round() / 1e6), Some(bpm));
    }
}

#[test]
fn a_tempo_with_many_decimals_stays_on_the_kick_to_the_end() {
    check("decimals", &plain(123.457));
}

#[test]
fn slow_and_fast_attacks() {
    check("click", &Recipe { attack_ms: 0.1, click: 0.5, ..plain(125.0) });
    check("soft", &Recipe { attack_ms: 8.0, click: 0.0, ..plain(125.0) });
}

#[test]
fn a_bass_and_hats_between_the_kicks() {
    check("offbeat bass", &Recipe { offbeat_bass: 0.5, hats: 0.35, squeeze: 1.0, ..plain(126.0) });
    check("rolling bass", &Recipe { rolling_bass: 0.25, duck: true, ..plain(140.0) });
}

#[test]
fn a_long_intro_and_a_pause_without_kicks() {
    check("intro", &Recipe { intro: 192, pads: 0.2, ..plain(122.0) });
    check("pause", &Recipe { pause: (400, 528), pads: 0.2, tune: 0.2, ..plain(128.02) });
}

#[test]
fn a_swung_rhythm() {
    check("swing", &Recipe { swing: 0.66, hats: 0.35, tune: 0.2, ..plain(118.0) });
}

#[test]
fn drums_that_are_not_on_each_beat() {
    check("drum and bass", &Recipe { style: Style::DrumAndBass, ..plain(174.0) });
    check("broken", &Recipe { style: Style::Broken, swing: 0.6, ..plain(132.0) });
}

#[test]
fn a_very_quiet_track_and_other_rates() {
    check("quiet", &Recipe { volume: 0.003, noise: 0.0, ..plain(130.0) });
    check("48 kHz", &Recipe { rate: 48_000, seconds: 120.0, ..plain(130.0) });
    check("192 kHz", &Recipe { rate: 192_000, seconds: 60.0, ..plain(130.0) });
}

/// The answer is always from 90 to 180.
#[test]
fn slow_and_very_fast_music_comes_out_twice_or_half_as_fast() {
    for (bpm, expected) in [(64.0, 128.0), (80.0, 160.0), (195.0, 97.5)] {
        let made = make(&Recipe::plain(3, bpm, 120.0));
        let found = find(&made.track).expect("a steady tempo");
        assert!((found.bpm - expected).abs() < 0.001, "{found:?} for {bpm}");
        // At half the tempo, every second kick has a beat.
        if expected > bpm {
            assert!(made.hit.iter().all(|t| off(&found, *t).abs() < NEAR), "{found:?}");
        }
    }
}

#[test]
fn people_who_play_without_a_click_have_no_steady_tempo() {
    for seed in 0..6 {
        let recipe = Recipe::live(seed);
        assert_eq!(find(&make(&recipe).track), None, "{recipe:?}");
    }
}

#[test]
fn a_track_that_changes_its_tempo_has_no_steady_one() {
    let [one, two] = [120.0, 128.0].map(|bpm| frames(&make(&Recipe::plain(4, bpm, 60.0))));
    assert_eq!(find(&Track::from_frames(44_100, &[one, two].concat())), None);
}

#[test]
fn sound_without_beats_has_no_tempo() {
    let none = |name: &str, frames: &[Frame]| {
        assert_eq!(find(&Track::from_frames(44_100, frames)), None, "{name}");
    };
    none("nothing", &[]);
    none("one frame", &[[0.5; 2]]);
    none("silence", &vec![[0.0; 2]; 44_100 * 60]);
    let r = &mut Random::new(9);
    none("noise", &(0..44_100 * 60).map(|_| [r.between(-0.5, 0.5) as f32; 2]).collect::<Vec<_>>());
    let note = |i: usize| [(i as f32 * 0.01).sin() * 0.5; 2];
    none("one note", &(0..44_100 * 60).map(note).collect::<Vec<_>>());
    none("one kick", &frames(&make(&Recipe::plain(5, 120.0, 0.4))));
    none("two seconds", &frames(&make(&Recipe::plain(5, 120.0, 2.0))));
}

fn frames(made: &MadeUp) -> Vec<Frame> {
    let mut out = vec![[0.0; 2]; made.track.decoded() as usize];
    made.track.read(0, &mut out);
    out
}
