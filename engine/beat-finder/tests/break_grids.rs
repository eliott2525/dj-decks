//! Tracks where a part lies beside the grid, or where only the notes between the kicks change. The finder without AI must
//! not be wrong and sure. Each test accepts the right grid, "not sure" and "no steady tempo".

mod made_up;

use beat_finder::{Found, find};
use deck_core::{Frame, Track};
use made_up::{MadeUp, Random, Recipe, make};
use std::f64::consts::TAU;

const RATE: f64 = 44_100.0;
/// The window shows its warning below this.
const SURE: f64 = 0.8;

fn frames(made: &MadeUp) -> Vec<Frame> {
    let mut out = vec![[0.0; 2]; made.track.decoded() as usize];
    made.track.read(0, &mut out);
    out
}

fn place(time: f64) -> usize {
    (time * RATE).round() as usize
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
    let wrong = kicks.iter().filter(|t| off(&found, **t).abs() > 10.0).count();
    assert!(
        found.sure < SURE || wrong == 0,
        "{name}: {wrong} of {} kicks are more than 10 ms from the grid, and it is sure: {found:?}",
        kicks.len()
    );
}

/// The second track right after the first one, and all kicks of both.
fn joined(one: &MadeUp, two: &MadeUp) -> (Vec<Frame>, Vec<f64>) {
    let first = frames(one);
    let start = first.len() as f64 / RATE;
    let kicks = one.hit.iter().copied().chain(two.hit.iter().map(|t| t + start)).collect();
    ([first, frames(two)].concat(), kicks)
}

/// A track that was recorded from a mix still has 20 seconds of the track before it. Those are 40 kicks.
#[test]
fn twenty_seconds_at_another_tempo_at_the_start_are_a_doubt() {
    let (sound, kicks) = joined(&make(&Recipe::plain(1, 120.0, 20.0)), &make(&Recipe::plain(2, 126.0, 160.0)));
    check("another tempo at the start", &sound, &kicks);
}

#[test]
fn twenty_seconds_at_another_tempo_at_the_end_are_a_doubt() {
    let (sound, kicks) = joined(&make(&Recipe::plain(2, 126.0, 160.0)), &make(&Recipe::plain(1, 120.0, 20.0)));
    check("another tempo at the end", &sound, &kicks);
}

/// 32 beats played by hand, and then the machine starts.
#[test]
fn an_intro_played_by_hand_is_a_doubt() {
    let hand = Recipe { human_ms: 15.0, wander: 0.01, ..Recipe::plain(1, 121.0, 16.0) };
    // The list of kicks holds the beats, and each hit is a few ms beside its beat. So most of them must be off.
    let (sound, kicks) = joined(&make(&hand), &make(&Recipe::plain(2, 125.0, 160.0)));
    check("intro by hand", &sound, &kicks);
}

/// Half a beat is missing at beat 128, and it comes back 32 beats later. All drums between the two are between the lines.
#[test]
fn a_part_of_32_beats_between_the_lines_is_a_doubt() {
    let made = make(&Recipe { hats: 0.3, offbeat_bass: 0.4, ..Recipe::plain(1, 124.0, 160.0) });
    let (mut sound, half) = (frames(&made), 30.0 / 124.0);
    // Just before a beat, so that no kick is cut.
    let [from, to] = [128, 160].map(|beat| made.beats[beat] - 0.01);
    let piece = sound[place(to)..place(to + half)].to_vec();
    sound.splice(place(to)..place(to), piece);
    sound.drain(place(from)..place(from + half));
    let kicks: Vec<f64> = made.hit.iter().map(|t| if (from..to).contains(t) { t - half } else { *t }).collect();
    check("32 beats moved by half a beat", &sound, &kicks);
}

/// Whoever cuts a piece out by hand is easily 11.5 ms beside the beat. All kicks after the cut are then early.
#[test]
fn a_cut_that_misses_the_beat_by_11_ms_is_a_doubt() {
    let made = make(&Recipe { hats: 0.3, ..Recipe::plain(3, 120.0, 150.0) });
    let mut sound = frames(&made);
    let (at, long) = (made.beats[176] - 0.02, 0.0115);
    sound.drain(place(at)..place(at + long));
    let kicks: Vec<f64> = made.hit.iter().map(|t| if *t < at { *t } else { t - long }).collect();
    check("a cut that is 11.5 ms wrong", &sound, &kicks);
}

/// The last 20 seconds are 1.5 BPM faster. At the end, the kicks are half a beat from the lines.
#[test]
fn a_little_faster_in_the_last_twenty_seconds_is_a_doubt() {
    let (sound, kicks) = joined(&make(&Recipe::plain(2, 126.0, 160.0)), &make(&Recipe::plain(2, 127.5, 20.0)));
    check("a little faster at the end", &sound, &kicks);
}

/// A sound that lasts 0.3 seconds. The function gets the time in seconds.
fn sound(mut wave: impl FnMut(f64) -> f64) -> Vec<f32> {
    let fade = |t: f64| ((0.3 - t) / 0.01).min(1.0);
    (0..place(0.3)).map(|i| i as f64 / RATE).map(|t| (wave(t) * fade(t)) as f32).collect()
}

/// A techno tool of 3 minutes: the same kick on each beat from start to end. Between the kicks there is a short chord,
/// and an open hat on every second one. The hat and the chord come and go every 32 beats.
#[test]
fn a_kick_on_each_beat_is_the_beat_when_only_the_sounds_between_the_kicks_change() {
    let gap = 60.0 / 130.0;
    let r = &mut Random::new(1);
    let kick = sound(|t| (TAU * (50.0 * t + 3.0 * (1.0 - (-t / 0.02).exp()))).sin() * (-t / 0.1).exp() * 0.8);
    let mut last = 0.0;
    let hat = sound(|t| {
        // The change from one random number to the next holds mostly high sounds.
        let now = r.between(-0.5, 0.5);
        let high = now - last;
        last = now;
        0.35 * high * (-t / 0.09).exp()
    });
    let chord = sound(|t| {
        let note = |hz: f64| (1..9).map(|n| (TAU * hz * f64::from(n) * t).sin() / f64::from(n)).sum::<f64>();
        [220.0, 261.6, 329.6].map(note).iter().sum::<f64>() * 0.1 * (t / 0.002).min(1.0) * (-t / 0.1).exp()
    });
    // Whether the hat and the chord play, for each part of 32 beats.
    let parts = [(false, false), (true, false), (true, true), (false, true), (true, true), (true, false)];
    let parts = [parts, parts].concat();
    let kicks: Vec<f64> = (0..32 * parts.len()).map(|n| 0.2 + n as f64 * gap).collect();
    let mut out = vec![[0.0_f32; 2]; place(kicks[kicks.len() - 1] + 1.0)];
    let mut add = |sound: &[f32], time: f64| {
        for (frame, x) in out[place(time)..].iter_mut().zip(sound) {
            *frame = frame.map(|y| y + x);
        }
    };
    for (n, time) in kicks.iter().enumerate() {
        add(&kick, *time);
        let (hats, chords) = parts[n / 32];
        if hats && n % 2 == 0 {
            add(&hat, time + gap / 2.0);
        }
        if chords {
            add(&chord, time + gap / 2.0);
        }
    }
    check("only the sounds between the kicks change", &out, &kicks);
}

/// The part before the track is a bit less than half as loud. It has the same 40 kicks, and they are easy to hear.
#[test]
fn a_soft_part_at_another_tempo_at_the_start_is_a_doubt() {
    let soft = make(&Recipe::plain(1, 120.0, 20.0));
    let (mut sound, kicks) = joined(&soft, &make(&Recipe::plain(1, 126.0, 160.0)));
    sound[..place(20.0)].iter_mut().for_each(|frame| *frame = frame.map(|x| x * 0.45));
    check("a soft part at another tempo", &sound, &kicks);
}

/// A transition edit takes the dancers from house to hip-hop. In the last 40 seconds, 3 kicks come in the time of 4 of our
/// beats, so few of our beats have a new drum.
#[test]
fn a_track_that_goes_from_house_to_a_much_slower_beat_is_a_doubt() {
    for then in [94.0, 96.0] {
        let (sound, kicks) = joined(&make(&Recipe::plain(702, 128.0, 100.0)), &make(&Recipe::plain(703, then, 40.0)));
        check(&format!("128 BPM, then {then}"), &sound, &kicks);
    }
}

/// Trap: of 8 beats, only 3 have a kick, and 2 have a clap. Two more kicks are between the
/// beats, and a hat plays on each half beat.
fn trap(bpm: f64, beats: usize) -> (Vec<Frame>, Vec<f64>) {
    let r = &mut Random::new(1);
    let kick = sound(|t| (TAU * (48.0 * t + 2.5 * (1.0 - (-t / 0.02).exp()))).sin() * (-t / 0.12).exp() * 0.8);
    let mut last = 0.0;
    let mut noise = |fall: f64, loud: f64| {
        sound(|t| {
            let now = r.between(-0.5, 0.5);
            let high = now - last;
            last = now;
            loud * high * (-t / fall).exp()
        })
    };
    let (clap, hat) = (noise(0.05, 0.6), noise(0.02, 0.2));
    let time = |beat: f64| beat * 60.0 / bpm;
    let mut out = vec![[0.0_f32; 2]; place(time(beats as f64))];
    let mut add = |sound: &[f32], beat: f64| {
        for (frame, x) in out[place(time(beat))..].iter_mut().zip(sound) {
            *frame = frame.map(|y| y + x);
        }
    };
    for start in (0..beats).step_by(8).map(|n| n as f64) {
        [0.0, 3.0, 3.5, 5.0, 7.25].iter().for_each(|beat| add(&kick, start + beat));
        [2.0, 6.0].iter().for_each(|beat| add(&clap, start + beat));
        (0..16).for_each(|half| add(&hat, start + f64::from(half) / 2.0));
    }
    let kicks = (0..beats).filter(|n| [0, 3, 5].contains(&(n % 8))).map(|n| time(n as f64)).collect();
    (out, kicks)
}

/// The last 48 beats are as loud as the rest, but 7 BPM faster. Most of the beats have no kick, in every part.
#[test]
fn a_trap_track_with_another_tempo_at_the_end_is_a_doubt() {
    let ((one, mut kicks), (two, more)) = (trap(140.0, 320), trap(147.0, 48));
    let start = one.len() as f64 / RATE;
    kicks.extend(more.iter().map(|t| t + start));
    check("trap with another tempo at the end", &[one, two].concat(), &kicks);
}

/// Loudness and channels are no rhythm.
#[test]
fn a_quiet_copy_or_only_one_channel_has_the_same_grid() {
    let sound = frames(&make(&Recipe { offbeat_bass: 0.4, ..Recipe::plain(1, 127.0, 60.0) }));
    let ask = |[left, right]: [f32; 2]| {
        let copy: Vec<Frame> = sound.iter().map(|f| [left * f[0], right * f[1]]).collect();
        find(&Track::from_frames(44_100, &copy)).expect("a steady tempo")
    };
    let first = ask([1.0; 2]);
    for loud in [[0.01; 2], [1.0, 0.0], [0.0, 1.0], [1.0, 0.3]] {
        let other = ask(loud);
        assert!(
            (other.bpm - first.bpm).abs() < 1e-6 && off(&other, first.first).abs() < 0.5,
            "{loud:?}: {other:?} {first:?}"
        );
        assert_eq!(other.sure >= SURE, first.sure >= SURE, "{loud:?}: {other:?} {first:?}");
    }
}

/// A broken file can hold any number. The finder may give any answer that makes sense, but it must give one.
#[test]
fn broken_numbers_in_a_file_never_stop_the_finder() {
    let sound = frames(&make(&Recipe::plain(1, 127.0, 20.0)));
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, 1e-45] {
        let one = sound.iter().enumerate().map(|(i, f)| if i == 300_000 { [bad, 0.0] } else { *f }).collect::<Vec<_>>();
        let many = sound.iter().enumerate().map(|(i, f)| if i % 997 == 0 { [bad; 2] } else { *f }).collect::<Vec<_>>();
        for (rate, sound) in [(44_100, &one), (8000, &many), (192_000, &many), (44_100, &vec![[bad; 2]; 200_000])] {
            if let Some(found) = find(&Track::from_frames(rate, sound)) {
                let fine = found.bpm.is_finite() && found.first.is_finite() && (0.0..=1.0).contains(&found.sure);
                assert!(fine, "{bad} at {rate}: {found:?}");
            }
        }
    }
}
