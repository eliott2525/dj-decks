//! The rules of `Beats`, from its doc comments.

use deck_core::Beats;

const RATE: u32 = 44_100;

fn assert_equal_gaps(beats: &Beats, gap: f64) {
    for pair in beats.places().windows(2) {
        assert!((pair[1] - pair[0] - gap).abs() < 1e-5, "a gap of {} instead of {gap}", pair[1] - pair[0]);
    }
}

#[test]
fn places_are_sorted_and_each_one_is_kept_once() {
    let beats = Beats::new([300.0, 100.5, 200.0, 100.5, 0.0, 300.0]);
    assert_eq!(beats.places(), [0.0, 100.5, 200.0, 300.0]);
}

#[test]
fn places_before_the_start_or_not_finite_are_dropped() {
    let bad = [f64::NAN, -f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, -f64::MIN_POSITIVE, f64::MIN];
    assert_eq!(Beats::new(bad).places(), [0.0; 0]);
    assert_eq!(Beats::new(bad.into_iter().chain([7.0, 3.0])).places(), [3.0, 7.0]);
}

#[test]
fn zero_and_minus_zero_are_the_same_place() {
    assert_eq!(Beats::new([0.0, -0.0, 0.0]).places().len(), 1);
}

#[test]
fn very_large_places_are_kept() {
    assert_eq!(Beats::new([f64::MAX, 1.0]).places(), [1.0, f64::MAX]);
}

#[test]
fn an_empty_list_has_no_nearest_beat() {
    let beats = Beats::new([]);
    assert_eq!(beats, Beats::default());
    for place in [0.0, 1e9, f64::NAN, f64::INFINITY] {
        assert_eq!(beats.nearest(place, None), None);
        assert_eq!(beats.nearest(place, Some(0)), None);
        assert_eq!(beats.nearest(place, Some(u64::MAX)), None);
    }
}

#[test]
fn the_nearest_beat_is_the_closest_one() {
    let beats = Beats::new([100.0, 200.0, 400.0]);
    for (place, nearest) in [
        (50.0, 100.0),
        (99.0, 100.0),
        (100.0, 100.0),
        (149.9, 100.0),
        (150.1, 200.0),
        (200.0, 200.0),
        (299.0, 200.0),
        (301.0, 400.0),
        (400.0, 400.0),
        (500.0, 400.0),
    ] {
        assert_eq!(beats.nearest(place, None), Some(nearest), "at {place}");
    }
}

#[test]
fn exactly_between_two_beats_the_earlier_one_wins() {
    let beats = Beats::new([100.0, 200.0, 400.0]);
    assert_eq!(beats.nearest(150.0, None), Some(100.0));
    assert_eq!(beats.nearest(300.0, None), Some(200.0));
    assert_eq!(beats.nearest(150.01, None), Some(200.0));
}

#[test]
fn a_beat_on_the_end_or_after_it_does_not_count() {
    let beats = Beats::new([100.0, 200.0, 400.0]);
    assert_eq!(beats.nearest(390.0, Some(401)), Some(400.0));
    assert_eq!(beats.nearest(390.0, Some(400)), None);
    // Without the one at 400 the last beat lasts 100 frames, so half a beat ends at 250.
    assert_eq!(beats.nearest(250.0, Some(400)), Some(200.0));
    assert_eq!(beats.nearest(290.0, Some(400)), None);
    assert_eq!(beats.nearest(100.0, Some(200)), None);
    assert_eq!(beats.nearest(100.0, Some(0)), None);
    assert_eq!(beats.nearest(390.0, Some(u64::MAX)), Some(400.0));
}

#[test]
fn a_place_more_than_half_a_beat_outside_the_list_has_no_beat() {
    let beats = Beats::new([100.0, 200.0, 220.0]);
    for place in [49.0, -1.0, 231.0, f64::INFINITY, f64::MAX, f64::NEG_INFINITY, f64::MIN] {
        assert_eq!(beats.nearest(place, None), None, "at {place}");
    }
    assert_eq!(Beats::new([100.0]).nearest(100.0, None), None);
}

#[test]
fn a_place_that_is_not_a_number_never_panics_and_never_invents_a_beat() {
    let beats = Beats::new([100.0, 200.0]);
    for end in [None, Some(0), Some(150), Some(u64::MAX)] {
        let found = beats.nearest(f64::NAN, end);
        assert!(found.is_none_or(|b| beats.places().contains(&b) && end.is_none_or(|e| b <= e as f64)));
    }
}

#[test]
fn a_steady_tempo_has_equal_gaps_from_the_start_to_the_end() {
    let frames = 60 * u64::from(RATE);
    let beats = Beats::steady(120.0, 0.0, RATE, frames - 1);
    assert_eq!(beats.places().len(), 120);
    for (i, place) in beats.places().iter().enumerate() {
        assert_eq!(*place, i as f64 * 22_050.0);
    }
}

#[test]
fn a_steady_tempo_goes_back_from_the_given_beat_to_the_start() {
    let gap = 22_050.0;
    let frames = 60 * u64::from(RATE);
    // The same beats, whichever one of them is given: in the track, before its start or after its end.
    for first in [0.125, 0.625, 30.125, -0.375, -1000.375, 100_000.125] {
        let beats = Beats::steady(120.0, first, RATE, frames);
        assert_eq!(beats.places().len(), 120, "from {first} s");
        assert!((beats.places()[0] - 0.125 * f64::from(RATE)).abs() < 1e-3, "from {first} s");
        assert_equal_gaps(&beats, gap);
    }
}

#[test]
fn the_given_beat_is_in_the_list() {
    for bpm in [1.0, 60.0, 87.31, 127.98, 128.0, 174.0, 1000.0] {
        for first in [0.0, 0.0213, 1.7, 59.9] {
            let beats = Beats::steady(bpm, first, RATE, 120 * u64::from(RATE));
            let wanted = first * f64::from(RATE);
            let nearest = beats.nearest(wanted, None).unwrap();
            assert!((nearest - wanted).abs() < 1e-5, "{bpm} BPM, {first} s: {nearest} instead of {wanted}");
        }
    }
}

#[test]
fn a_steady_tempo_covers_the_track_and_stays_inside_it() {
    for bpm in [1.0, 87.31, 127.98, 1000.0] {
        for first in [0.0, 0.0213, 33.3] {
            let frames = 60 * u64::from(RATE) + 12_345;
            let gap = 60.0 / bpm * f64::from(RATE);
            let beats = Beats::steady(bpm, first, RATE, frames);
            let (Some(start), Some(end)) = (beats.places().first(), beats.places().last()) else {
                panic!("no beats at {bpm} BPM");
            };
            assert!((0.0..=gap).contains(start), "the first beat is at {start}, with gaps of {gap}");
            assert!(*end <= frames as f64 && *end >= frames as f64 - gap, "the last beat is at {end} of {frames}");
            assert_equal_gaps(&beats, gap);
        }
    }
}

#[test]
fn a_steady_tempo_does_not_drift_over_six_hours() {
    let frames = deck_core::MAX_FRAMES;
    let beats = Beats::steady(127.98, 0.5, RATE, frames);
    let gap = 60.0 / 127.98 * f64::from(RATE);
    let start = beats.places()[0];
    let last = beats.places().len() - 1;
    assert!((beats.places()[last] - (start + last as f64 * gap)).abs() < 1e-4);
    assert!((beats.places()[last] - frames as f64).abs() <= gap);
}

/// The beat file of a track may name any beat. When one of the others falls on the very start of the track, rounding
/// must not lose it: it is the first beat of the music.
#[test]
fn a_beat_on_the_very_start_is_never_lost_by_rounding() {
    let mut lost = Vec::new();
    for tenth in 600..2000 {
        let bpm = f64::from(tenth) / 10.0;
        for beat in [1, 4, 16, 33] {
            let first = f64::from(beat) * 60.0 / bpm;
            let beats = Beats::steady(bpm, first, RATE, 60 * u64::from(RATE));
            if beats.places()[0] > 1.0 {
                lost.push((bpm, beat));
            }
        }
    }
    assert!(lost.is_empty(), "lost {} times out of 5600, first at (BPM, beat given) {:?}", lost.len(), lost[0]);
}

#[test]
fn a_tempo_out_of_range_gives_no_beats() {
    for bpm in [0.0, -0.0, -120.0, 1.0_f64.next_down(), 1000.0_f64.next_up(), f64::MAX, f64::INFINITY, f64::NAN] {
        assert_eq!(Beats::steady(bpm, 0.0, RATE, 1_000_000), Beats::default(), "{bpm} BPM");
    }
}

#[test]
fn a_first_beat_that_is_not_finite_gives_no_beats() {
    for first in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(Beats::steady(120.0, first, RATE, 1_000_000), Beats::default());
    }
}

#[test]
fn extreme_first_beats_and_rates_never_give_a_place_out_of_the_track() {
    for first in [f64::MIN, -1e300, -1e-300, 1e-300, 1e15, 1e300, f64::MAX] {
        for rate in [0, 1, 44_100, u32::MAX] {
            let beats = Beats::steady(120.0, first, rate, 10_000);
            assert!(beats.places().iter().all(|p| (0.0..=10_000.0).contains(p)), "{first} s at {rate} Hz");
        }
    }
}
