//! `Beats::nearest`, rule 18 of `engine/SPEC.md`: beats from the end of the track on don't exist, and exactly between two
//! beats the earlier one wins.

use deck_core::Beats;

/// The rule, written out: every beat before the end, one by one.
fn by_hand(beats: &[f64], place: f64, end: Option<u64>) -> Option<f64> {
    let inside: Vec<f64> = beats.iter().copied().filter(|b| end.is_none_or(|end| *b < end as f64)).collect();
    let (first, last) = match inside[..] {
        [] | [_] => return None,
        [first, .., last] => (first, last),
    };
    let half = if place < first {
        (inside[1] - first) / 2.0
    } else if place > last {
        (last - inside[inside.len() - 2]) / 2.0
    } else {
        f64::INFINITY
    };
    let mut best = first;
    for beat in inside {
        // Later beats must be closer by more than a thousandth of a frame.
        if (best - place).abs() - (beat - place).abs() > 1e-3 {
            best = beat;
        }
    }
    ((best - place).abs() <= half + 1e-3).then_some(best)
}

#[test]
fn a_beat_past_the_end_does_not_say_how_long_a_beat_is() {
    // With the beat at 9000 the last beat would last 7000 frames.
    let beats = Beats::new([1000.0, 2000.0, 9000.0]);
    assert_eq!(beats.nearest(2501.0, Some(9001)), Some(2000.0));
    assert_eq!(beats.nearest(2501.0, Some(9000)), None);
    assert_eq!(beats.nearest(2500.0, Some(9000)), Some(2000.0));
    // The same before the first one.
    let beats = Beats::new([1000.0, 2000.0]);
    assert_eq!(beats.nearest(500.0, Some(2001)), Some(1000.0));
    assert_eq!(beats.nearest(999.0, Some(2000)), None);
}

#[test]
fn an_unknown_end_counts_every_beat() {
    let beats = Beats::new([1000.0, 2000.0, 9000.0]);
    assert_eq!(beats.nearest(6000.0, None), Some(9000.0));
}

#[test]
fn an_end_before_every_beat_leaves_none() {
    let beats = Beats::new([1000.0, 2000.0]);
    for end in [0, 1, 1000, 1001] {
        assert_eq!(beats.nearest(1000.0, Some(end)), None, "end {end}");
    }
}

#[test]
fn halfway_is_the_earlier_beat_at_every_tempo() {
    for tenth in (600..2000).step_by(7) {
        let beats = Beats::steady(f64::from(tenth) / 10.0, 0.0213, 44_100, 60 * 44_100);
        for pair in beats.places().windows(2) {
            let middle = pair[0] + (pair[1] - pair[0]) / 2.0;
            assert_eq!(beats.nearest(middle, None), Some(pair[0]), "{} BPM, at {middle}", f64::from(tenth) / 10.0);
            assert_eq!(beats.nearest(middle + 0.01, None), Some(pair[1]));
        }
    }
}

#[test]
fn half_a_beat_outside_the_list_still_counts_at_every_tempo() {
    for tenth in (600..2000).step_by(7) {
        let beats = Beats::steady(f64::from(tenth) / 10.0, 0.9, 44_100, 60 * 44_100);
        let places = beats.places()[3..20].to_vec();
        let beats = Beats::new(places.clone());
        let half = (places[1] - places[0]) / 2.0;
        assert_eq!(beats.nearest(places[0] - half, None), Some(places[0]));
        assert_eq!(beats.nearest(places[0] - half - 0.01, None), None);
        let half = (places[16] - places[15]) / 2.0;
        assert_eq!(beats.nearest(places[16] + half, None), Some(places[16]));
        assert_eq!(beats.nearest(places[16] + half + 0.01, None), None);
    }
}

#[test]
fn random_lists_agree_with_the_rule_written_out() {
    let mut seed = 1_u64;
    let mut next = |below: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % below
    };
    for _ in 0..20_000 {
        // Quarters of a frame, so that ties are common and exact.
        let list: Vec<f64> = (0..next(7)).map(|_| next(400) as f64 / 4.0).collect();
        let beats = Beats::new(list.clone());
        let place = next(480) as f64 / 8.0 * 2.0 - 10.0;
        let end = (next(3) > 0).then(|| next(120));
        assert_eq!(
            beats.nearest(place, end),
            by_hand(beats.places(), place, end),
            "beats {:?}, place {place}, end {end:?}",
            beats.places()
        );
    }
}
