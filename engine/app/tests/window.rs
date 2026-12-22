use deck_app::beats_file::{BeatsFile, parse, path_for, write};
use deck_app::buttons::{Buttons, Key};
use deck_app::protect;
use deck_app::shape::{COLUMN, Shape};
use deck_core::{CHUNK, Press, SILENCE, Track};
use std::path::Path;

#[test]
fn the_card_gets_finite_sound_and_keeps_each_in_range_bit() {
    protect(&mut []);
    let mut out = [
        [0.0, -0.0],
        [-1.0, 1.0],
        [f32::from_bits(1), -0.123456],
        [1.01, -8.0],
        [-f32::MAX, f32::MAX],
        [f32::NAN, f32::INFINITY],
        [f32::NEG_INFINITY, 0.75],
    ];
    let before = out;
    protect(&mut out);
    for (old, new) in before.into_iter().flatten().zip(out.into_iter().flatten()) {
        assert!(new.abs() <= 1.0);
        if old.is_finite() {
            assert_eq!(new.to_bits(), old.clamp(-1.0, 1.0).to_bits());
        }
    }
}

#[test]
fn holding_several_keys_never_repeats_a_press_or_loses_a_release() {
    let mut keys = Buttons::new();
    assert!(!keys.quantize());
    for key in [Key::C, Key::Space, Key::Q] {
        assert!(keys.up(key).is_none());
    }
    assert!(matches!(keys.down(Key::C), Some(Press::CueDown)));
    assert!(matches!(keys.down(Key::Space), Some(Press::Play)));
    assert!(matches!(keys.down(Key::Q), Some(Press::Quantize(true))));
    for key in [Key::Q, Key::Space, Key::C] {
        assert!(keys.down(key).is_none());
    }
    assert!(keys.quantize());
    assert!(keys.up(Key::Space).is_none());
    assert!(keys.up(Key::Q).is_none());
    assert!(matches!(keys.down(Key::Space), Some(Press::Play)));
    assert!(matches!(keys.up(Key::C), Some(Press::CueUp)));
    assert!(keys.up(Key::C).is_none());
    assert!(matches!(keys.down(Key::Q), Some(Press::Quantize(false))));
    assert!(!keys.quantize());
}

#[test]
fn losing_focus_releases_cue_once_and_keeps_the_quantize_setting() {
    let mut keys = Buttons::default();
    assert!(keys.focus_lost().is_none());
    for key in [Key::Space, Key::C, Key::Q] {
        assert!(keys.down(key).is_some());
    }
    assert!(matches!(keys.focus_lost(), Some(Press::CueUp)));
    assert!(keys.focus_lost().is_none());
    assert!(keys.up(Key::C).is_none());
    assert!(keys.quantize());
    assert!(matches!(keys.down(Key::C), Some(Press::CueDown)));
    assert!(matches!(keys.down(Key::Space), Some(Press::Play)));
    assert!(matches!(keys.down(Key::Q), Some(Press::Quantize(false))));
}

#[test]
fn the_beats_file_keeps_the_folder_accents_spaces_and_earlier_dots() {
    for name in ["Été 1.2.MP3", "Été 1.2.m4a"] {
        let folder = Path::new("Ma musique/Édits.2026");
        assert_eq!(path_for(&folder.join(name)), folder.join("Été 1.2.beats.txt"));
    }
    assert_eq!(path_for(Path::new("Song")), Path::new("Song.beats.txt"));
}

#[test]
fn a_handwritten_file_accepts_french_decimals_comments_and_any_line_ending() {
    for end in ["\r", "\n", "\r\n"] {
        let text = [" # début", " FiRst\t= 0,35# secondes", "", "\tBPM :124,5  # tempo", " "].join(end);
        assert_eq!(parse(&text).unwrap(), BeatsFile { bpm: 124.5, first: 0.35 });
    }
    assert_eq!(parse("bpm 1\nfirst 0").unwrap(), BeatsFile { bpm: 1.0, first: 0.0 });
    assert_eq!(parse("bpm=1000\nfirst:2.5").unwrap(), BeatsFile { bpm: 1000.0, first: 2.5 });
}

#[test]
fn writing_and_reading_preserves_even_the_last_decimal() {
    for beats in [
        BeatsFile { bpm: 124.12345678901234, first: 0.00000000000123 },
        BeatsFile { bpm: 1.0, first: 86_400.0 },
        BeatsFile { bpm: 1000.0, first: f64::from_bits(1) },
    ] {
        assert_eq!(parse(&write(&beats)).unwrap(), beats);
    }
}

#[test]
fn an_error_points_to_the_bad_line_even_after_comments_and_blank_lines() {
    for bad in
        ["tempo 120", "FIRST 3", "bpm 0.999", "bpm 1000.1", "bpm", "bpm 120 121", "bpm 1,2.3", "bpm NaN", "bpm inf"]
    {
        let error = parse(&format!("# title\r\n\r\nfirst 1\r\n{bad}")).unwrap_err();
        assert!(error.split(|c: char| !c.is_ascii_digit()).any(|n| n == "4"), "{bad}: {error}");
        assert!(error.contains(' '), "{bad}: {error}");
    }
    for text in [
        "",
        "# bpm 120",
        "first 1",
        "bpm 125",
        "bpm 1\nBPM 2\nfirst 0",
        "bpm 100\nfirst -1",
        "bpm 100\nfirst NaN",
        "bpm 100\nfirst inf",
    ] {
        assert!(!parse(text).unwrap_err().trim().is_empty(), "{text}");
    }
}

#[test]
fn columns_wait_for_the_decoder_and_remember_frames_between_small_budgets() {
    let (mut writer, track) = Track::new(48000, Some(99_999));
    let mut shape = Shape::new();
    let mut frames = vec![[0.25, 0.5]; CHUNK];
    frames[0][1] = 0.125;
    frames[COLUMN as usize - 1][0] = 0.75;
    writer.push(&frames[..CHUNK - 1]).unwrap();
    assert_eq!(shape.update(&track, u64::MAX), 0);
    assert_eq!(shape.between(0.0, 10.0), SILENCE);
    writer.push(&frames[CHUNK - 1..]).unwrap();
    assert_eq!(shape.update(&track, 0), 0);
    assert_eq!(shape.update(&track, COLUMN - 1), COLUMN - 1);
    assert!(shape.columns().is_empty());
    assert_eq!(shape.update(&track, 1), 1);
    assert_eq!(shape.columns(), [[0.125, 0.75]]);
    assert_eq!(shape.update(&track, CHUNK as u64), CHUNK as u64 - COLUMN);
    assert_eq!(shape.update(&track, 1), 0);
    writer.push(&[[-0.75, -0.5], [-0.25, -0.875]]).unwrap();
    writer.finish();
    assert_eq!(shape.update(&track, 1), 1);
    assert_eq!(shape.columns().len(), CHUNK / COLUMN as usize);
    assert_eq!(shape.update(&track, u64::MAX), 1);
    assert_eq!(shape.columns().last(), Some(&[-0.875, -0.25]));
    assert_eq!(shape.update(&track, 42), 0);
    assert_eq!(shape.between(CHUNK as f64, CHUNK as f64 + 2.0), [-0.875, -0.25]);
}

#[test]
fn a_range_uses_both_sides_of_every_column_it_crosses() {
    let mut shape = Shape::default();
    let width = COLUMN as usize;
    let mut frames = vec![SILENCE; 257 * width];
    for (i, chunk) in frames.chunks_exact_mut(width).enumerate() {
        let peak = ((i * 37) % 257) as f32 / 256.0;
        chunk[0][i % 2] = -peak;
        chunk[width - 1][1 - i % 2] = 1.0 - peak;
    }
    let track = Track::from_frames(44100, &frames);
    assert_eq!(shape.update(&track, u64::MAX), frames.len() as u64);
    for start in 0..257 {
        let mut expected = SILENCE;
        for end in start..257 {
            let chunk = &frames[end * width..(end + 1) * width];
            for &n in chunk.iter().flatten() {
                expected = [expected[0].min(n), expected[1].max(n)];
            }
            let from = (start * width) as f64 + 7.5;
            let to = (end * width) as f64 + 24.5;
            assert_eq!(shape.between(from, to), expected, "{start} through {end}");
        }
    }
    assert_eq!(shape.between(-512.0, -1.0), SILENCE);
    assert_eq!(shape.between(1e8, 2e8), SILENCE);
}

#[test]
fn empty_and_one_frame_tracks_need_no_padding() {
    for frames in [&[][..], &[[0.5, 0.125]][..]] {
        let mut shape = Shape::new();
        let track = Track::from_frames(48000, frames);
        assert_eq!(shape.update(&track, 1), frames.len() as u64);
        assert_eq!(shape.columns().len(), frames.len());
        assert_eq!(shape.between(0.0, 1.0), if frames.is_empty() { SILENCE } else { [0.125, 0.5] });
    }
}

#[test]
fn a_three_hour_track_only_draws_the_requested_piece() {
    let frames = 3 * 3600 * 48000;
    let piece = vec![[0.125, -0.5]; CHUNK];
    let track = Track::repeating(48000, &piece, frames / CHUNK);
    let mut shape = Shape::new();
    assert_eq!(shape.update(&track, 3 * COLUMN + 10), 3 * COLUMN + 10);
    assert_eq!(shape.columns(), [[-0.5, 0.125]; 3]);
    assert_eq!(shape.between(0.0, frames as f64), [-0.5, 0.125]);
    assert_eq!(shape.between(1_000_000.0, frames as f64), SILENCE);
}
