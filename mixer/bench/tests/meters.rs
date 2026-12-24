//! The lights against rules 80 to 83 of `mixer/SPEC.md`.

use mixer_bench::measure::{db, frames, open_with};
use mixer_bench::{play, signals};
use mixer_core::{Channel, Control, Frame, Meters, Mixer};

use Control::*;

const A: Channel = Channel::A;

/// The lights after this sound went through channel A.
fn lights(places: &[(Control, f64)], sound: &[Frame]) -> Meters {
    let mut mix = Mixer::new(48_000);
    // First the controls find their places in silence, because a light would remember the way there.
    let quiet = signals::silence(4_800);
    play(&mut mix, &open_with(places), [&quiet, &quiet], &[64]);
    play(&mut mix, &[], [sound, &signals::silence(sound.len())], &[64]);
    mix.meters()
}

fn near(light: f32, wanted_db: f64, on: &str) {
    let there = db(f64::from(light));
    assert!((there - wanted_db).abs() < 0.1, "{on}: {there}, not {wanted_db}");
}

#[test]
fn the_light_of_a_channel_is_before_its_slider_and_after_its_knobs() {
    let note = signals::note(1_000.0, 1.0, 48_000, 24_000);
    let closed = lights(&[(Slider(A), 0.0)], &note);
    near(closed.channels[0], 0.0, "slider closed");
    assert_eq!((closed.room, closed.channels[1]), (0.0, 0.0));
    near(lights(&[(Slider(A), 0.0), (Gain(A), 1.0)], &note).channels[0], 9.0, "gain");
    near(lights(&[(Slider(A), 0.0), (Mid(A), 1.0)], &note).channels[0], 6.0, "EQ");
    // The edge is near 200 Hz, so 1 kHz is more than 20 dB down.
    let filtered = lights(&[(Slider(A), 0.0), (Filter(A), -0.85)], &note);
    assert!(filtered.channels[0] < 0.2, "the filter counts: {}", filtered.channels[0]);
    let louder = signals::note(1_000.0, 0.1, 48_000, 24_000);
    near(lights(&[], &louder).channels[0], -20.0, "a quiet note");
}

#[test]
fn the_light_of_the_room_is_after_the_main_volume_and_before_the_limiter() {
    let note = signals::note(1_000.0, 1.0, 48_000, 24_000);
    near(lights(&[], &note).room, 0.0, "one track");
    near(lights(&[(Main, 0.5)], &note).room, -12.04, "main volume at half");
    near(lights(&[(Phones, 0.5)], &note).phones, -12.04, "headphones volume at half");
    let loud = lights(&[], &signals::note(1_000.0, 4.0, 48_000, 24_000));
    near(loud.room, 12.04, "before the limiter");
    // The second light: 4.0 has to become 1.78.
    near(loud.room_held, 5.01 - 12.04, "what the limiter takes");
    near(loud.phones_held, 5.01 - 12.04, "and in the headphones");
}

#[test]
fn the_limiter_starts_at_5_db() {
    let held = |level: f64| lights(&[], &signals::note(1_000.0, level, 48_000, 24_000)).room_held;
    assert_eq!(held(1.77), 1.0, "+4.96 dB");
    assert!(held(1.80) < 1.0, "+5.1 dB");
}

#[test]
fn a_light_jumps_up_and_falls_by_20_db_in_1_7_seconds() {
    for rate in [44_100, 48_000, 96_000, 192_000] {
        let mut mix = Mixer::new(rate);
        let start = frames(0.05, rate).next_multiple_of(64);
        let silence = signals::silence(start);
        play(&mut mix, &open_with(&[]), [&silence, &silence], &[64]);
        assert_eq!(mix.meters().room, 0.0);
        let one = signals::impulse(1.0, 0, 64);
        play(&mut mix, &[], [&one, &silence[..64]], &[64]);
        near(mix.meters().room, 0.0, "at once");
        for part in 1..=4 {
            let quiet = signals::silence(frames(0.425, rate));
            play(&mut mix, &[], [&quiet, &quiet], &[64]);
            near(mix.meters().room, -5.0 * f64::from(part), "on the way down");
        }
    }
}
