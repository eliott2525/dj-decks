//! Tracks that the beat finder gets wrong while it says that it is sure. The owner then gets no warning to look at the
//! lines. Each test accepts the right grid, "not sure" and "no steady tempo".

mod made_up;

use beat_finder::{Found, find};
use deck_core::{Frame, Track};
use made_up::{MadeUp, Recipe, Style, make};
use std::f64::consts::TAU;

const RATE: f64 = 44_100.0;
/// The window shows its warning below this.
const SURE: f64 = 0.8;

fn frames(made: &MadeUp) -> Vec<Frame> {
    let mut out = vec![[0.0; 2]; made.track.decoded() as usize];
    made.track.read(0, &mut out);
    out
}

/// How far the grid is from a time, in ms.
fn off(found: &Found, time: f64) -> f64 {
    let gap = 60.0 / found.bpm;
    let beat = ((time - found.first) / gap).round();
    (found.first + beat * gap - time) * 1000.0
}

/// When the finder is sure, the grid may be at most 10 ms from each of these kicks.
fn check(name: &str, sound: &[Frame], kicks: &[f64]) {
    let Some(found) = find(&Track::from_frames(44_100, sound)) else { return };
    let wrong: Vec<f64> = kicks.iter().map(|t| off(&found, *t)).filter(|off| off.abs() > 10.0).collect();
    assert!(
        found.sure < SURE || wrong.is_empty(),
        "{name}: {} of {} kicks are more than 10 ms from the grid, the last of them {:.0} ms, and it is sure: {found:?}",
        wrong.len(),
        kicks.len(),
        wrong.last().unwrap()
    );
}

/// A short note with a sharp start. Its highest point is about 1.4.
fn note(hz: f64, fall: f64) -> Vec<f32> {
    (0..(0.2 * RATE) as usize)
        .map(|i| {
            let t = i as f64 / RATE;
            let wave = |n: f64| (TAU * hz * n * t).sin() / n;
            let ends = (t / 0.001).min(1.0) * ((0.2 - t) / 0.005).min(1.0);
            ((wave(1.0) + wave(2.0) + wave(3.0)) * (-t / fall).exp() * ends) as f32
        })
        .collect()
}

fn add(to: &mut [Frame], sound: &[f32], at: f64, volume: f32) {
    for (frame, x) in to.iter_mut().skip((at * RATE).round() as usize).zip(sound) {
        *frame = frame.map(|y| y + volume * x);
    }
}

/// An edit of 5 minutes where half a beat is missing at 3:30. All drums after it are between the lines. That is a third
/// of the track, but there is no drum near a line any more, so nothing tells the finder that this part exists.
#[test]
fn a_cut_of_half_a_beat_is_not_sure() {
    let bpm = 125.0;
    let made = make(&Recipe::plain(1, bpm, 300.0));
    let mut sound = frames(&made);
    let half = 30.0 / bpm;
    // Just before beat 437, so that no kick is cut.
    let at = made.beats[437] - 0.01;
    sound.drain((at * RATE) as usize..((at + half) * RATE) as usize);
    let kicks: Vec<f64> = made.hit.iter().map(|t| if *t < at { *t } else { t - half }).collect();
    check("half a beat cut out", &sound, &kicks);
}

/// The last 25 seconds of 5 minutes are another track, 9 BPM faster. With 30 seconds, the finder does say "not sure".
#[test]
fn an_end_at_another_tempo_is_not_sure() {
    let [one, two] = [(125.0, 275.0), (134.0, 25.0)].map(|(bpm, seconds)| make(&Recipe::plain(1, bpm, seconds)));
    let sound = [frames(&one), frames(&two)].concat();
    let kicks: Vec<f64> = one.hit.iter().copied().chain(two.hit.iter().map(|t| t + 275.0)).collect();
    check("another tempo at the end", &sound, &kicks);
}

/// The same at the start: 25 seconds that are 9 BPM faster.
#[test]
fn a_start_at_another_tempo_is_not_sure() {
    let [one, two] = [(134.0, 25.0), (125.0, 275.0)].map(|(bpm, seconds)| make(&Recipe::plain(1, bpm, seconds)));
    let sound = [frames(&one), frames(&two)].concat();
    let kicks: Vec<f64> = one.hit.iter().copied().chain(two.hit.iter().map(|t| t + 25.0)).collect();
    check("another tempo at the start", &sound, &kicks);
}

/// A second snare on 2 and 4 that begins 15 ms before the kick, at half the height of the kick. The kicks on 1 and 3
/// have nothing before them, but the whole grid moves about 15 ms early.
#[test]
fn an_early_snare_does_not_move_the_grid_off_the_kicks() {
    let made = make(&Recipe::plain(1, 125.0, 120.0));
    let mut sound = frames(&made);
    for kick in made.hit.iter().skip(1).step_by(2) {
        add(&mut sound, &note(190.0, 0.05), kick - 0.015, 0.2);
    }
    check("early snare", &sound, &made.hit);
}

/// A plucked bass between the kicks that is louder than them. The grid goes on the bass, half a beat from each kick.
/// A doubt that catches this also doubts many right grids, so without the model it stays wrong.
#[test]
#[ignore = "a known fault, see engine/notes/06-beat-finder.md"]
fn a_bass_between_the_kicks_does_not_take_the_grid() {
    let made = make(&Recipe::plain(1, 125.0, 120.0));
    let mut sound = frames(&made);
    for kick in &made.hit {
        add(&mut sound, &note(50.0, 0.1), kick + 0.24, 0.9);
    }
    let sound: Vec<Frame> = sound.iter().map(|f| f.map(f32::tanh)).collect();
    check("bass between the kicks", &sound, &made.hit);
}

/// Four tracks out of 200 new ones from our own recipe for the exam (seeds 5000 to 5199) are wrong and sure. The note
/// says that this never happened in its 200. All four have a loud bass on the sixteenths. That they can be wrong is known,
/// but not that they can be sure. This one is 18 ms early on every kick.
#[test]
fn a_drum_and_bass_track_of_our_exam_is_not_wrong_and_sure() {
    let recipe = Recipe::random(5035);
    assert_eq!((recipe.style, recipe.rate), (Style::DrumAndBass, 44_100));
    let made = make(&recipe);
    check("seed 5035", &frames(&made), &made.hit);
}
