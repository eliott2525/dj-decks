use deck_app::shape::{COLUMN, Shape};
use deck_core::{SILENCE, Track};

/// Shape::between promises zero where no frames were read. The last
/// short column ends at the end of the file.
#[test]
fn the_waveform_stops_at_the_end_of_a_short_last_column() {
    let mut samples = vec![SILENCE; COLUMN as usize];
    samples.push([-0.5, 1.0]);
    let track = Track::from_frames(48_000, &samples);
    let mut shape = Shape::new();
    let end = shape.update(&track, 512) as f64;
    assert_eq!(shape.between(end - 1.0, end), [-0.5, 1.0]);
    assert_eq!(shape.between(end, end + 200.0), SILENCE);
}

/// BeatsFile accepts every nonnegative finite first beat. Beats::steady
/// promises to extend it back to the start. At 120 BPM any whole second
/// is in phase with beat zero, even if converting it to frames overflows.
#[test]
fn a_finite_beat_time_keeps_the_grid() {
    let file = deck_app::beats_file::parse("bpm 120\nfirst 1e308").unwrap();
    let beats = deck_core::Beats::steady(file.bpm, file.first, 48_000, 48_000);
    assert_eq!(beats.places(), [0.0, 24_000.0, 48_000.0]);
}

/// "Press to sound" in the measurement table includes the 2 ms start
/// in rule 4. Measure it with a click at the very start of the track.
#[test]
fn the_copied_press_to_sound_time_includes_the_start() {
    use deck_app::helpers::{DiagInfo, format_diagnostics};
    use deck_core::{Engine, Loaded, Press};

    let (mut window, mut card) = deck_live::connect(Engine::new(48_000), 48_000);
    let load = Loaded { track: Track::from_frames(48_000, &[[1.0; 2]]), beats: Default::default() };
    let mut sound = [SILENCE; 960];
    for (i, block) in sound.chunks_mut(240).enumerate() {
        let now = i as u64 * 5_000_000;
        if i == 1 {
            window.press(Press::Load(load.clone()), now);
            window.press(Press::Play, now);
        }
        card.fill(block, Some(now + 5_000_000), || now);
    }
    // Output frame zero leaves at 5 ms, exactly when Play was pressed.
    let first = sound.iter().position(|f| *f != SILENCE).unwrap();
    assert_eq!(first, 624);
    let report = window.report(20_000_000);
    let info = DiagInfo::from_report(&report, "Test".into(), 48_000, 240, String::new(), String::new());
    let line = format_diagnostics(&info);
    assert!(line.contains(&format!("press to sound: {:.1} ms", first as f64 / 48.0)), "{line}");
}

/// The card can change its channel count. mix_to_output promises silence
/// on extra channels and the average on a single speaker.
#[test]
fn mono_and_eight_outputs_do_not_keep_old_samples() {
    use deck_app::helpers::mix_to_output;

    let input = [[1.0, -0.5], [-0.5, -1.0]];
    let mut mono = [f32::NAN; 2];
    let mut surround = [f32::NAN; 16];
    mix_to_output(&input, &mut mono, 1);
    mix_to_output(&input, &mut surround, 8);
    assert_eq!(mono, [0.25, -0.75]);
    for (pair, output) in input.iter().zip(surround.as_chunks::<8>().0) {
        assert_eq!(&output[..2], pair);
        assert_eq!(output[2..], [0.0; 6]);
    }
}
