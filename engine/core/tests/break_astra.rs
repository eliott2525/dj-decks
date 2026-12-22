use deck_core::{Beats, CHUNK, SILENCE, Track};

/// Beats::steady covers the whole track and Beats::nearest includes a beat on the end.
/// At 130 BPM the 130th interval ends exactly one minute after beat zero.
#[test]
fn quantize_can_reach_the_last_beat_at_both_rates() {
    let ends = [44_100, 48_000].map(|rate| {
        let end = 60 * u64::from(rate);
        let grid = Beats::steady(130.0, 0.0, rate, end);
        grid.nearest(end as f64, Some(end))
    });
    assert_eq!(ends, [Some(2_646_000.0), Some(2_880_000.0)]);
}

/// Beats::nearest gives a tie to the earlier beat. At 110 BPM, three seconds
/// is exactly five and a half beats from zero, even with fractional frame positions.
#[test]
fn quantize_breaks_a_tie_on_a_fractional_grid() {
    let grid = Beats::steady(110.0, 0.0, 44_100, 200_000);
    let at = 132_300.0;
    assert_eq!(grid.nearest(at, None), Some(grid.places()[5]));
    assert_eq!(grid.nearest(at + 1.0, None), Some(grid.places()[6]));
}

/// A decoder can announce a short file and keep writing. The last partial
/// chunk only stops counting as missing when it becomes readable.
#[test]
fn a_reader_can_cross_a_false_end_before_and_after_finish() {
    let (mut writer, track) = Track::new(96_000, Some(1));
    let frame = [f32::from_bits(1), -0.0];
    writer.push(&vec![frame; CHUNK + 1]).unwrap();
    let mut out = [[1.0; 2]; 3];
    assert_eq!(track.read(CHUNK as i64 - 1, &mut out), 2);
    assert_eq!(out.map(|f| f.map(f32::to_bits)), [frame, SILENCE, SILENCE].map(|f| f.map(f32::to_bits)));
    writer.finish();
    assert_eq!(track.read(CHUNK as i64 - 1, &mut out), 0);
    assert_eq!(out.map(|f| f.map(f32::to_bits)), [frame, frame, SILENCE].map(|f| f.map(f32::to_bits)));
    assert_eq!(track.expected_len(), Some(CHUNK as u64 + 1));
}
