//! The echo and the reverb against rules 60 to 66 of `mixer/SPEC.md`.

use mixer_bench::measure::curve::{answer, point};
use mixer_bench::measure::echo::{echoes, how_late, passes, wet};
use mixer_bench::measure::{correlation, db, frames, open_with, reverb, slide, through};
use mixer_bench::report::length;
use mixer_bench::{at, signals};
use mixer_core::{Channel, Control, Frame, Mixer};

use Control::*;

const A: Channel = Channel::A;
const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

fn with_echo(amount: f64, beats: f64, tempo: f64) -> [(Control, f64); 4] {
    [(Echo(A), 1.0), (EchoAmount, amount), (EchoBeats, beats), (Tempo, tempo)]
}

#[test]
fn echoes_come_to_the_nearest_frame() {
    for rate in RATES {
        for (beats, tempo) in
            [(0.5, 120.0), (0.75, 133.0), (0.25, 174.0), (0.0625, 250.0), (1.0, 97.3), (0.333, 128.0), (4.0, 60.0)]
        {
            let gap = (f64::from(beats as f32) * 60.0 / f64::from(tempo as f32) * f64::from(rate)).round() as usize;
            let count = if gap > rate as usize { 1 } else { 3 };
            for (k, e) in
                echoes(&mut Mixer::new(rate), &with_echo(0.5, beats, tempo), gap, count, 60).iter().enumerate()
            {
                assert_eq!(e.frame, Some((k + 1) * gap), "{rate}: {beats} beats at {tempo}, echo {}", k + 1);
            }
        }
    }
}

#[test]
fn a_time_over_4_seconds_is_halved() {
    let rate = 48_000;
    // 4 beats at 40 are 6 seconds, so 3. At 59 they are 4.07, so 2.03. At 60 they are exactly 4.
    for (beats, tempo, seconds) in [(4.0, 40.0, 3.0), (3.0, 40.0, 2.25), (4.0, 59.0, 120.0 / 59.0), (4.0, 60.0, 4.0)] {
        let heard = answer(&mut Mixer::new(rate), &with_echo(1.0, beats, tempo), 4.2);
        let first = heard.iter().position(|x| *x != 0.0);
        assert_eq!(first, Some(frames(seconds, rate)), "{beats} beats at {tempo}");
    }
}

#[test]
fn each_echo_is_quieter_and_has_less_bass_and_treble() {
    for rate in RATES {
        let gap = rate as usize / 4;
        let all = echoes(&mut Mixer::new(rate), &with_echo(0.5, 0.5, 120.0), gap, 6, 0);
        for hz in [950.0, 1_000.0, 1_150.0, 1_300.0] {
            assert!(all[0].db(hz).abs() < 0.1, "{rate}, {hz}: the first one is at {}", all[0].db(hz));
            for (k, w) in all.windows(2).enumerate() {
                let lost = w[1].db(hz) - w[0].db(hz);
                assert!((lost + 4.4).abs() < 0.1, "{rate}, {hz}: echo {} loses {lost}", k + 2);
            }
        }
        let first = &all[0];
        assert!((first.db(200.0) + 3.0).abs() < 0.2, "{rate}: {} at 200 Hz", first.db(200.0));
        for hz in [25.0, 50.0] {
            let slope = first.db(2.0 * hz) - first.db(hz);
            assert!((slope - 12.0).abs() < 0.5, "{rate}: {slope} dB per octave from {hz}");
        }
        for w in all.windows(2) {
            let lost = |hz| (w[1].db(hz) - w[1].db(1_000.0)) - (w[0].db(hz) - w[0].db(1_000.0));
            assert!((lost(12_000.0) + 3.0).abs() < 0.3, "{rate}: {} at 12 kHz", lost(12_000.0));
            assert!(lost(5_000.0) < -0.5 && lost(2_000.0) > -0.3, "{rate}: from about 5 kHz");
        }
        // Later echoes have so little bass that the cut between two of them is louder.
        for w in all[..3].windows(2) {
            assert!(w[1].db(100.0) - w[0].db(100.0) < -4.4 - 1.0, "{rate}: the bass goes away too");
        }
    }
}

#[test]
fn the_amount_adds_the_effect_and_then_takes_the_track_away() {
    let rate = 48_000;
    let gap = 12_000;
    let dry_alone = answer(&mut Mixer::new(rate), &[], 0.7);
    let half = echoes(&mut Mixer::new(rate), &with_echo(slide(0.5), 0.5, 120.0), gap, 1, 0)[0].db(1_000.0);
    for i in 0..=20 {
        let place = f64::from(i) / 20.0;
        let track = if place <= 0.5 { 1.0 } else { (2.0 - 2.0 * place).powi(2) };
        let effect = if place >= 0.5 { 1.0 } else { (2.0 * place).powi(2) };
        let heard = answer(&mut Mixer::new(rate), &with_echo(slide(place), 0.5, 120.0), 0.4);
        assert!((heard[0] - track).abs() < 1e-5, "{place}: the track is at {}", heard[0]);
        let echo = point(&heard[gap..], 1_000.0, rate).db();
        if i == 0 {
            assert!(heard[1..].iter().all(|x| *x == 0.0), "at 0 the echo adds nothing at all");
        } else {
            assert!((echo - half - db(effect)).abs() < 0.05, "{place}: the echo is at {echo}");
        }
        // The same for the reverb. Its sound starts 5 ms later, so the first number is the track alone.
        let places = [(Reverb(A), 1.0), (ReverbAmount, slide(place))];
        let heard = answer(&mut Mixer::new(rate), &places, 0.7);
        assert!((heard[0] - track).abs() < 1e-5, "{place}, reverb: the track is at {}", heard[0]);
        assert!(i != 0 || heard == dry_alone, "at 0 the reverb adds nothing at all");
        // A channel whose button is off stays as it is, at every amount.
        let off = answer(&mut Mixer::new(rate), &[(EchoAmount, slide(place)), (ReverbAmount, slide(place))], 0.7);
        assert!(off == dry_alone, "{place}: a channel without a button changed");
    }
}

#[test]
fn a_button_that_is_off_takes_nothing_new_and_lets_the_rest_ring_out() {
    let rate = 48_000;
    for (button, amount) in [(Echo(A), EchoAmount), (Reverb(A), ReverbAmount)] {
        let mut sound = signals::impulse(0.25, 4_800, frames(2.0, rate));
        let mut moves = open_with(&[(button, 1.0), (amount, 0.5)]);
        moves.push(at(6_000, button, 0.0));
        let one = through(&mut Mixer::new(rate), &moves, &sound).room;
        // A second one after the button is off, and 30 ms have passed.
        sound[9_600] = [0.25; 2];
        let two = through(&mut Mixer::new(rate), &moves, &sound).room;
        assert!(one[20_000..].iter().any(|x| *x != [0.0; 2]), "{button:?}: what is inside rings out");
        for (i, (a, b)) in one.iter().zip(&two).enumerate() {
            assert!(i == 9_600 || a == b, "{button:?}: something new went in, at frame {i}");
        }
    }
}

/// White noise in the echo, with nothing else in the room, and the script on top of the start.
fn noise_through(moves: &[mixer_core::Move], seconds: f64) -> (Vec<Frame>, Vec<Frame>) {
    let sound = signals::noise(11, 0.25, frames(seconds, 48_000));
    let out = through(&mut Mixer::new(48_000), moves, &sound).room;
    (sound, out)
}

#[test]
fn a_new_time_blends_in_20_ms_and_never_glides() {
    let rate = 48_000;
    let change = 28_800;
    // Half a second, then 0.4005 s.
    let (old, new) = (24_000, 19_224);
    let mut moves = wet();
    moves.insert(0, at(0, EchoBeats, 1.0));
    moves.push(at(change, EchoBeats, 0.801));
    let (sound, out) = noise_through(&moves, 0.78);
    let late = how_late(&sound, &out, 19_000..24_200, 240);
    for l in &late {
        assert!(l.like > 0.6, "frame {}: nothing fits", l.at);
        assert!(l.gap == old || l.gap == new, "frame {}: {} is neither the old time nor the new one", l.at, l.gap);
        assert!(l.gap != old || l.at < change + 960, "frame {}: still the old time", l.at);
        assert!(l.gap != new || l.at + 240 > change, "frame {}: too early", l.at);
    }
    let volumes = |gap| passes(&mut Mixer::new(rate), &moves, 96, gap, 0.78);
    let (from, to) = (volumes(old), volumes(new));
    let whole = |all: &[(usize, f64)], a: usize, b: usize| {
        let part: Vec<f64> = all.iter().filter(|(at, _)| (a..b).contains(at)).map(|x| x.1).collect();
        part.iter().sum::<f64>() / part.len() as f64
    };
    let loud = whole(&from, 24_500, change);
    let gone = from.iter().find(|(at, v)| *at > change && *v < 0.05 * loud).map_or(0, |x| x.0);
    let there = to.iter().find(|(at, v)| *at > change && *v > 0.95 * loud).map_or(0, |x| x.0);
    for (what, frame) in [("the old one is gone", gone), ("the new one is there", there)] {
        let ms = (frame as f64 - change as f64) / 48.0;
        assert!((14.0..=23.0).contains(&ms), "{what} after {ms} ms, not 20");
    }
    println!("old gone after {} frames, new there after {}", gone - change, there - change);
}

/// Rule 65: a longer time makes a pause, because each moment in the memory is read only once. The pause is as long as the time
/// has grown.
#[test]
fn a_longer_time_pauses_and_goes_on_where_it_stopped() {
    let change = 28_800;
    let (old, new) = (19_200, 24_000);
    let mut moves = wet();
    moves.insert(0, at(0, EchoBeats, 0.8));
    moves.push(at(change, EchoBeats, 1.0));
    // The second pass starts after 2 * 0.4 s.
    let (sound, out) = noise_through(&moves, 0.78);
    let loud = |s: &[Frame]| (s.iter().map(|x| f64::from(x[0]).powi(2)).sum::<f64>() / s.len() as f64).sqrt();
    let before = loud(&out[change - 4_800..change]);
    let pause = db(loud(&out[change + 1_920..change + new - old - 480]) / before);
    let after = db(loud(&out[change + new - old + 1_440..]) / before);
    println!("pause {pause:.1} dB, after it {after:.1} dB");
    assert!(pause < -40.0, "the pause is at {pause} dB");
    assert!(after.abs() < 0.5, "after the pause: {after} dB");
    for l in how_late(&sound, &out, 19_000..24_200, 240) {
        if l.at + 240 <= change {
            assert_eq!(l.gap, old, "frame {}", l.at);
        } else if l.at >= change + new - old + 960 {
            assert_eq!(l.gap, new, "frame {}", l.at);
        }
    }
}

#[test]
fn a_time_that_keeps_moving_blends_at_most_every_100_ms() {
    let start = 28_800;
    let mut moves = wet();
    moves.insert(0, at(0, EchoBeats, 1.0));
    // From 0.5 s to 0.35 s in 0.5 s, a new number every 5 ms.
    for i in 1..=100_usize {
        moves.push(at(start + i * 240, EchoBeats, 1.0 - 0.003 * i as f32));
    }
    // The second pass comes after 2 * 0.35 s and is as unlike the first one as any other noise.
    let (sound, out) = noise_through(&moves, 1.5);
    let late = how_late(&sound, &out, 16_700..24_100, 480);
    let mut times: Vec<(usize, usize)> = Vec::new();
    for l in late.iter().filter(|l| l.like > 0.75) {
        if times.last().is_none_or(|t| t.1 != l.gap) {
            times.push((l.at, l.gap));
        }
    }
    println!("{times:?}");
    assert_eq!(times.first().map(|t| t.1), Some(24_000));
    assert_eq!(times.last().map(|t| t.1), Some(16_800), "it ends at the time of the hand");
    for w in times[1..].windows(2) {
        // A piece is 10 ms long, and a blend can hide one.
        assert!(w[1].0 + 1_440 >= w[0].0 + 4_800, "two blends within 100 ms: {w:?}");
        assert!(w[0].1.abs_diff(w[1].1) >= 95, "a blend for less than 2 ms: {w:?}");
    }
    assert!(times.len() > 3 && times.len() <= 8, "{} times in half a second", times.len());
}

#[test]
fn a_small_change_counts_after_half_a_second_of_rest() {
    let change = 28_800;
    let mut moves = wet();
    moves.insert(0, at(0, EchoBeats, 1.0));
    // 1 ms less.
    moves.push(at(change, EchoBeats, 0.998));
    let (sound, out) = noise_through(&moves, 1.5);
    for l in how_late(&sound, &out, 23_900..24_050, 480) {
        if l.at + 480 <= change + 24_000 {
            assert_eq!(l.gap, 24_000, "frame {}: too early", l.at);
        } else if l.at >= change + 24_000 + 1_440 {
            assert_eq!(l.gap, 23_952, "frame {}: too late", l.at);
        }
    }
}

/// All rates, or two of them on a small machine.
fn rates() -> Vec<u32> {
    if std::env::var("MIXER_FULL").is_ok_and(|v| v == "1") { RATES.to_vec() } else { vec![48_000, 96_000] }
}

#[test]
fn the_reverb_starts_after_about_5_ms() {
    for rate in RATES {
        let heard = reverb::answer(&mut Mixer::new(rate), 0.5, 0.1);
        for side in [0, 1] {
            let start = reverb::starts_ms(&reverb::side(&heard, side), rate);
            assert!((4.5..5.5).contains(&start), "{rate}: {start} ms");
        }
    }
}

struct Room {
    rate: u32,
    length: f64,
    heard: Vec<Frame>,
    sides: [Vec<f64>; 2],
}

fn rooms(rates: &[u32]) -> Vec<Room> {
    let mut rooms = Vec::new();
    for &rate in rates {
        for place in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let length = length(place);
            let heard = reverb::answer(&mut Mixer::new(rate), slide(place), length * 1.5 + 0.2);
            let sides = [reverb::side(&heard, 0), reverb::side(&heard, 1)];
            rooms.push(Room { rate, length, heard, sides });
        }
    }
    rooms
}

#[test]
fn the_reverb_lasts_as_long_as_asked_and_dies_evenly() {
    for r in rooms(&rates()) {
        for s in &r.sides {
            let time = |hz, from, to| reverb::time_to_60(s, hz, r.rate, from, to);
            let on = format!("{}, {:.2} s", r.rate, r.length);
            for hz in [500.0, 1_000.0, 2_000.0] {
                let t = time(hz, -5.0, -65.0);
                assert!((t / r.length - 1.0).abs() < 0.1, "{on}, {hz} Hz: {t}");
                let bent = time(hz, -35.0, -65.0) / time(hz, -5.0, -35.0);
                assert!((bent - 1.0).abs() < 0.15, "{on}, {hz} Hz: the late half is {bent} of the early one");
            }
            let high = time(8_000.0, -5.0, -65.0) / time(1_000.0, -5.0, -65.0);
            assert!((0.5..0.7).contains(&high), "{on}: 8 kHz lasts {high} of 1 kHz");
        }
    }
}

#[test]
fn the_reverb_is_dense_and_no_note_sticks_out() {
    for r in rooms(&rates()) {
        for (i, s) in r.sides.iter().enumerate() {
            let on = format!("{}, {:.2} s, side {i}", r.rate, r.length);
            let at_80 = reverb::density(s, 0.08, r.rate);
            assert!(at_80 >= 0.9, "{on}: density {at_80} at 80 ms");
            let (mean, lowest) = reverb::density_between(s, 0.08, r.length, r.rate);
            assert!(mean >= 0.9 && lowest > 0.6, "{on}: density {mean} on average, {lowest} at least");
            let time = reverb::time_to_60(s, 1_000.0, r.rate, -5.0, -65.0);
            let late = reverb::evened(s, 0.08, r.length, time, r.rate);
            let (note, hz) = reverb::loudest_note(&late, 300.0, 8_000.0, r.rate);
            assert!(note < 0.0, "{on}: {hz:.0} Hz is {note} dB against the notes around it");
        }
    }
}

#[test]
fn the_reverb_is_wide_and_as_loud_as_what_went_in() {
    for r in rooms(&rates()) {
        let on = format!("{}, {:.2} s", r.rate, r.length);
        let same = correlation(&r.heard).abs();
        assert!(same < 0.3, "{on}: left and right are {same} alike");
        for s in &r.sides {
            // The spec has no number for "as loud", so 2 dB is ours.
            let back = reverb::returns_db(s, 20.0, 20_000.0, r.rate);
            assert!(back.abs() < 2.0, "{on}: a steady noise comes back with {back} dB");
        }
    }
    // One room has too few notes down there to show a slope, so all of them count together.
    for rate in rates() {
        let rooms = rooms(&[rate]);
        let mean = |low, high| {
            let all: Vec<f64> = rooms
                .iter()
                .flat_map(|r| r.sides.iter())
                .map(|s| 10.0_f64.powf(reverb::returns_db(s, low, high, rate) / 10.0))
                .collect();
            10.0 * (all.iter().sum::<f64>() / all.len() as f64).log10()
        };
        // Three octaves, because single notes still move one octave by some dB.
        let slope = (mean(120.0, 240.0) - mean(15.0, 30.0)) / 3.0;
        println!("{rate}: {slope:.1} dB per octave under 250 Hz");
        assert!((slope - 12.0).abs() < 1.5, "{rate}: {slope} dB per octave under 250 Hz");
        if rate > 48_000 {
            let high = mean(22_000.0, 26_000.0) - mean(6_000.0, 8_000.0);
            println!("{rate}: {high:.1} dB an octave over 12 kHz");
            assert!(high < -10.0, "{rate}: {high} dB an octave over 12 kHz");
        }
    }
}
