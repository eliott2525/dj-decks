//! Made-up people who listen to a track and tell the finder what they hear. When it is sure of its answer, the grid must
//! be on the beats, and the strong lines must be on the first beats of nearly all bars.

mod made_up;

use beat_finder::{Bar, Found, Heard, find_with};
use deck_core::{Frame, Track};
use made_up::{MadeUp, Recipe, make};

const BPM: f64 = 125.0;

/// 5 minutes with a kick on each beat. The low rate only makes the test faster.
fn track() -> MadeUp {
    make(&Recipe { rate: 8_000, first: 0.4, ..Recipe::plain(1, BPM, 300.0) })
}

/// Hears each beat. `first` says for each bar of the track which of its beats, from 0 to 3, is the first one.
fn listener(made: &MadeUp, first: impl Fn(usize) -> usize) -> Heard {
    let mut heard = Heard { rate: 50.0, beat: vec![-6.0; 15_001], first: vec![-7.0; 15_001] };
    for (n, beat) in made.beats.iter().enumerate() {
        let at = (beat * heard.rate).round() as usize;
        heard.beat[at] = 5.0;
        heard.first[at] = if n % 4 == first(n / 4) { 5.0 } else { -5.0 };
    }
    heard
}

/// The part of all bars that begin on a strong line, from 0 to 1.
fn right(found: &Found, made: &MadeUp, first: impl Fn(usize) -> usize) -> f64 {
    let bars: Vec<f64> =
        made.beats.as_chunks::<4>().0.iter().enumerate().map(|(bar, beats)| beats[first(bar)]).collect();
    let on = |time: &&f64| {
        let beats = ((*time - found.first) * found.bpm / 60.0).rem_euclid(4.0);
        beats.min(4.0 - beats) < 0.25
    };
    bars.iter().filter(on).count() as f64 / bars.len() as f64
}

/// A sure first beat must be right in 9 of 10 bars, as in the exam.
fn check(name: &str, first: impl Fn(usize) -> usize) {
    let made = track();
    let found = find_with(&made.track, Some(&listener(&made, &first))).expect("a steady tempo");
    let right = right(&found, &made, &first);
    assert!(found.bar != Bar::Sure || right >= 0.9, "{name}: sure, but {:.0}% of the bars are right", 100.0 * right);
}

/// Four times, 11 bars apart, a bar has one beat too many. The fourth one brings the old count back. No other count lasts
/// long, but a fifth of the track has its strong lines on a wrong beat.
#[test]
fn a_count_that_moves_on_again_and_again_is_not_sure() {
    check("four long bars", |bar| if (62..95).contains(&bar) { 1 + (bar - 62) / 11 } else { 0 });
}

/// A song with a bar of two beats before and after three of its parts. Each part is short, but a quarter of the song is
/// half a bar off.
#[test]
fn a_song_with_three_parts_half_a_bar_off_is_not_sure() {
    let off = |bar: usize| [24, 70, 118].into_iter().any(|from| (from..from + 12).contains(&bar));
    check("half a bar off", |bar| if off(bar) { 2 } else { 0 });
}

/// House at 135 with a bass on each sixteenth, and someone who counts only three beats where the kick has four. Then the
/// listener and the drums don't agree about the tempo. Who is right can't be known, so it is a doubt.
#[test]
fn a_listener_who_counts_three_for_four_kicks_is_a_doubt() {
    let gap = 60.0 / 135.0;
    let recipe = Recipe { rate: 8_000, rolling_bass: 0.3, hats: 0.3, ..Recipe::plain(1, 135.0, 60.0) };
    let mut heard = Heard { rate: 50.0, beat: vec![-6.0; 3_001], first: vec![-7.0; 3_001] };
    for n in 0..100 {
        let at = ((recipe.first + f64::from(n) * gap / 0.75) * heard.rate).round() as usize;
        heard.beat[at] = 5.0;
        heard.first[at] = if n % 4 == 0 { 5.0 } else { -5.0 };
    }
    let found = find_with(&make(&recipe).track, Some(&heard));
    let wrong = found.filter(|f| f.sure >= 0.8 && (f.bpm - 135.0).abs() > 1.0);
    assert!(wrong.is_none(), "sure of another tempo than the kicks: {wrong:?}");
}

/// A hip-hop song of about 80 BPM with a kick on each beat. After a minute and a half, another beat begins, for one more
/// minute. The finder counts such a song twice as fast, so only every second line has a kick. No grid fits both parts.
#[test]
fn a_slow_song_that_changes_its_tempo_is_a_doubt() {
    const RATE: usize = 8_000;
    let mut wrong = Vec::new();
    for (bpm, then) in [(84.5, 74.4), (78.5, 69.1), (73.8, 82.7), (80.0, 90.0)] {
        let part = |bpm: f64, seconds: usize| {
            let made = make(&Recipe { rate: RATE as u32, first: 0.0, hats: 0.2, ..Recipe::plain(1, bpm, 100.0) });
            let mut frames: Vec<Frame> = vec![[0.0; 2]; seconds * RATE];
            made.track.read(0, &mut frames);
            frames
        };
        let song = [part(bpm, 90), part(then, 60)].concat();
        // Someone who hears each beat of both parts.
        let mut heard = Heard { rate: 50.0, beat: vec![-6.0; 7_501], first: vec![-7.0; 7_501] };
        for (from, to, bpm) in [(0.0, 90.0, bpm), (90.0, 150.0, then)] {
            let beats = (0..).map(|n| from + f64::from(n) * 60.0 / bpm).take_while(|time| *time < to);
            beats.for_each(|time| heard.beat[(time * heard.rate).round() as usize] = 5.0);
        }
        for heard in [None, Some(&heard)] {
            let found = find_with(&Track::from_frames(RATE as u32, &song), heard);
            if let Some(found) = found.filter(|f| f.sure >= 0.8) {
                wrong.push(format!("{bpm} BPM, then {then}, with a listener: {}: {found:?}", heard.is_some()));
            }
        }
    }
    assert!(wrong.is_empty(), "sure of one grid for two tempos:\n{}", wrong.join("\n"));
}

/// The lists can end early, be empty, or hold numbers that are no numbers. That may cost the help of the listener, but
/// it never stops the search, and never moves the beats.
#[test]
fn a_listener_with_broken_lists_does_no_harm() {
    let made = track();
    let good = listener(&made, |_| 0);
    let every = |step: usize, x: f32| {
        let mut heard = good.clone();
        for list in [&mut heard.beat, &mut heard.first] {
            list.iter_mut().step_by(step).for_each(|y| *y = x);
        }
        heard
    };
    let cases = [
        ("nothing", Heard { rate: 50.0, beat: vec![], first: vec![] }),
        ("no first beats", Heard { first: vec![], ..good.clone() }),
        ("a third of the beats", Heard { beat: good.beat[..5_000].to_vec(), ..good.clone() }),
        ("too long", Heard { rate: 50.0, beat: good.beat.repeat(2), first: good.first.repeat(2) }),
        ("no numbers at all", every(1, f32::NAN)),
        ("some that are none", every(7, f32::NAN)),
        ("endless ones", every(7, f32::INFINITY)),
        ("below everything", every(7, f32::NEG_INFINITY)),
        ("no rate", Heard { rate: f64::NAN, ..good.clone() }),
    ];
    for (name, heard) in cases {
        let found = find_with(&made.track, Some(&heard)).unwrap_or_else(|| panic!("{name}: no answer"));
        let gap = 60.0 / BPM;
        let off = (found.first - made.beats[0] + gap / 2.0).rem_euclid(gap) - gap / 2.0;
        assert!((found.bpm - BPM).abs() < 0.001 && off.abs() < 0.005, "{name}: {found:?}");
    }
}
