//! Counting in beats, rules 71, 75 and 78 of `engine/SPEC.md`: `Beats::place`, `number`, `nearest_number` and
//! `jump_number`, against a slow list of every point that is written out beat by beat.

use deck_core::Beats;

/// A thousandth of a frame: closer than that is the same place.
const SAME: f64 = 1e-3;
const SMALL: [f64; 5] = [0.5, 0.25, 0.125, 0.0625, 0.03125];

/// The rule for places, written out: walk from beat to beat, and go on with the first or the last gap.
fn place_by_hand(beats: &[f64], end: Option<u64>, number: f64) -> Option<f64> {
    let inside: Vec<f64> = beats.iter().copied().filter(|b| end.is_none_or(|end| *b <= end as f64 + SAME)).collect();
    let [first, second, ..] = inside[..] else { return None };
    let [.., before, last] = inside[..] else { return None };
    let top = inside.len() as f64 - 1.0;
    Some(if number < 0.0 {
        first + number * (second - first)
    } else if number >= top {
        last + (number - top) * (last - before)
    } else {
        let i = number.floor() as usize;
        inside[i] * (1.0 - number.fract()) + inside[i + 1] * number.fract()
    })
}

/// Every point where a loop of `size` beats can begin, around the list: its number and its place.
fn points(beats: &[f64], end: Option<u64>, size: f64) -> Vec<(f64, f64)> {
    let step = if SMALL.contains(&size) { size } else { 1.0 };
    let count = ((beats.len() + 40) as f64 / step) as i64;
    let numbers = (-(20.0 / step) as i64..count).map(|i| i as f64 * step);
    numbers.filter_map(|number| Some((number, place_by_hand(beats, end, number)?))).collect()
}

/// Numbers that look random and are always the same.
struct Dice(u64);

impl Dice {
    fn draw(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z >> 11) as f64 / (1u64 << 53) as f64
    }

    fn between(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * self.draw()
    }
}

/// Steady beats, a drummer, and a list where one beat can last fifty times another.
fn lists() -> Vec<Vec<f64>> {
    let mut dice = Dice(7);
    let mut all = vec![vec![0.0, 1.0], vec![0.0, 24_000.0], vec![5000.25, 5100.5, 90_000.0]];
    for (spread, count) in [(0.0, 40), (0.03, 40), (0.98, 40), (0.98, 3), (0.5, 7)] {
        for _ in 0..8 {
            let gap = dice.between(5000.0, 40_000.0);
            let mut at = dice.between(0.0, 30_000.0);
            let mut list = Vec::new();
            for _ in 0..count {
                list.push(at);
                at += gap * (1.0 + spread * dice.between(-1.0, 1.0));
            }
            all.push(list);
        }
    }
    all
}

/// No end, one far away, one in the middle of the list, and the last beat on the very end.
fn ends(list: &[f64]) -> Vec<Option<u64>> {
    let last = list[list.len() - 1];
    vec![None, Some(last as u64 + 100_000), Some((list[0] + last) as u64 / 2), Some(last.ceil() as u64)]
}

/// Places in the list and up to ten beats outside it.
fn places(dice: &mut Dice, list: &[f64]) -> Vec<f64> {
    let last = list[list.len() - 1];
    let mut all: Vec<f64> = (0..60).map(|_| dice.between(-20_000.0, last + 40_000.0)).collect();
    all.extend(list.iter().flat_map(|beat| [*beat, beat - 0.002, beat + 0.002, beat.round()]));
    all
}

#[test]
fn a_place_is_the_same_as_by_hand() {
    let mut dice = Dice(1);
    for list in lists() {
        let beats = Beats::new(list.iter().copied());
        for end in ends(&list) {
            for _ in 0..100 {
                let number = dice.between(-15.0, list.len() as f64 + 15.0);
                for number in [number, number.round(), (number * 32.0).round() / 32.0] {
                    let (got, wanted) = (beats.place(number, end), place_by_hand(&list, end, number));
                    match (got, wanted) {
                        (Some(got), Some(wanted)) => {
                            assert!((got - wanted).abs() < 1e-7, "{number} is at {got} and not {wanted}, {end:?}");
                        }
                        _ => assert_eq!(got, wanted, "{number} with {end:?}"),
                    }
                }
            }
        }
    }
}

#[test]
fn every_beat_of_the_list_comes_out_exactly() {
    for list in lists() {
        let beats = Beats::new(list.iter().copied());
        for (i, beat) in list.iter().enumerate() {
            assert_eq!(beats.place(i as f64, None), Some(*beat));
            assert_eq!(beats.number(*beat, None), Some(i as f64));
        }
    }
}

#[test]
fn the_number_is_the_way_back() {
    let mut dice = Dice(2);
    for list in lists() {
        let beats = Beats::new(list.iter().copied());
        for end in ends(&list) {
            for place in places(&mut dice, &list) {
                let Some(number) = beats.number(place, end) else {
                    assert_eq!(beats.place(0.0, end), None);
                    continue;
                };
                let back = place_by_hand(&list, end, number).unwrap();
                assert!((back - place).abs() < SAME + 1e-6, "{place} is number {number}, which is at {back}, {end:?}");
            }
        }
    }
}

#[test]
fn a_thousandth_of_a_frame_is_nothing_and_two_are_something() {
    for list in lists().into_iter().filter(|list| list[1] - list[0] > 10.0) {
        let beats = Beats::new(list.iter().copied());
        for (i, beat) in list.iter().enumerate() {
            for off in [-0.0009, 0.0009] {
                assert_eq!(beats.number(beat + off, None), Some(i as f64), "{off} beside {beat}");
            }
            for off in [-0.0012, 0.0012] {
                let number = beats.number(beat + off, None).unwrap();
                assert!(number != i as f64 && (number - i as f64) * off > 0.0, "{off} beside {beat} is {number}");
            }
        }
    }
}

#[test]
fn numbers_never_go_back() {
    for list in lists().into_iter().filter(|list| list[1] - list[0] > 10.0) {
        let beats = Beats::new(list.iter().copied());
        for beat in &list {
            let mut before = f64::NEG_INFINITY;
            for i in -400..=400 {
                let number = beats.number(beat + f64::from(i) * 1e-5, None).unwrap();
                assert!(number >= before, "{before} and then {number} near {beat}");
                before = number;
            }
        }
    }
}

#[test]
fn beats_after_the_end_do_not_exist_and_one_on_it_does() {
    let beats = Beats::new([0.0, 100.0, 250.0, 1000.0]);
    // The last gap that counts is 150.
    assert_eq!(beats.place(3.0, Some(999)), Some(400.0));
    assert_eq!(beats.number(400.0, Some(999)), Some(3.0));
    assert_eq!(beats.place(3.0, Some(1000)), Some(1000.0));
    // To a thousandth of a frame.
    let beats = Beats::new([0.0, 100.0, 250.0, 1000.0009]);
    assert_eq!(beats.place(3.0, Some(1000)), Some(1000.0009));
    let beats = Beats::new([0.0, 100.0, 250.0, 1000.0011]);
    assert_eq!(beats.place(3.0, Some(1000)), Some(400.0));
    // Fewer than two are left.
    for end in [0, 50, 99] {
        assert_eq!(beats.place(0.0, Some(end)), None);
        assert_eq!(beats.number(0.0, Some(end)), None);
        assert_eq!(beats.nearest_number(0.0, 1.0, Some(end)), None);
        assert_eq!(beats.jump_number(0.0, 1.0, Some(end)), None);
    }
    assert_eq!(beats.place(1.0, Some(100)), Some(100.0));
}

#[test]
fn what_is_not_a_number_has_no_place() {
    let beats = Beats::new([0.0, 100.0]);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(beats.place(bad, None), None);
        assert_eq!(beats.number(bad, None), None);
        assert_eq!(beats.nearest_number(bad, 1.0, None), None);
        assert_eq!(beats.jump_number(bad, 1.0, None), None);
    }
}

/// Rule 75: the nearest point, and the earlier one when it is exactly between two.
#[test]
fn the_nearest_point_is_the_same_as_by_hand() {
    let mut dice = Dice(3);
    for list in lists().into_iter().filter(|list| list[1] - list[0] > 10.0) {
        let beats = Beats::new(list.iter().copied());
        for end in ends(&list) {
            for size in SMALL.into_iter().chain([1.0, 0.75, 1.5, 4.0, 64.0]) {
                let points = points(&list, end, size);
                let mut places = places(&mut dice, &list);
                // Exactly between two points, and a hair beside it.
                let middles = points.windows(2).step_by(7).map(|two| (two[0].1 + two[1].1) / 2.0);
                places.extend(middles.flat_map(|middle| [middle, middle + 0.01, middle - 0.01]));
                let (Some(low), Some(high)) = (points.first(), points.last()) else { continue };
                for place in places.into_iter().filter(|place| (low.1..high.1).contains(place)) {
                    let mut best: Option<(f64, f64)> = None;
                    for point in &points {
                        let closer = |best: (f64, f64)| (best.1 - place).abs() - (point.1 - place).abs() > SAME;
                        if best.is_none_or(closer) {
                            best = Some(*point);
                        }
                    }
                    let got = beats.nearest_number(place, size, end);
                    assert!(got == best.map(|best| best.0), "{place} for {size}: {got:?}, not {best:?}, {end:?}");
                }
            }
        }
    }
}

/// Between the first and the last beat, whole beats must give the same answer as quantize (rule 18).
#[test]
fn the_nearest_whole_beat_is_the_one_of_quantize() {
    let mut dice = Dice(4);
    for list in lists() {
        let beats = Beats::new(list.iter().copied());
        for place in places(&mut dice, &list) {
            if (list[0]..=list[list.len() - 1]).contains(&place) {
                let number = beats.nearest_number(place, 1.0, None).unwrap();
                assert_eq!(beats.place(number, None), beats.nearest(place, None), "at {place}");
            }
        }
    }
}

/// Rule 78: the next point, and the one before as long as less than a quarter of the way has gone.
#[test]
fn a_jump_counts_from_the_same_point_as_by_hand() {
    let mut dice = Dice(5);
    for list in lists().into_iter().filter(|list| list.windows(2).all(|two| two[1] - two[0] > 700.0)) {
        let beats = Beats::new(list.iter().copied());
        for end in ends(&list) {
            for size in SMALL.into_iter().chain([1.0, 0.75, 3.0, 64.0]) {
                let points = points(&list, end, size);
                let mut places = places(&mut dice, &list);
                let quarters = points.windows(2).step_by(5).map(|two| two[0].1 + (two[1].1 - two[0].1) / 4.0);
                places.extend(quarters.flat_map(|quarter| [quarter + 0.01, quarter - 0.01]));
                let Some(low) = points.first() else { continue };
                for place in places.into_iter().filter(|place| *place >= low.1) {
                    let Some(two) = points.windows(2).find(|two| place < two[1].1 - SAME) else { continue };
                    let gone = place - two[0].1;
                    let wanted = if gone < (two[1].1 - two[0].1) / 4.0 { two[0].0 } else { two[1].0 };
                    assert_eq!(beats.jump_number(place, size, end), Some(wanted), "{place} for {size}, {end:?}");
                }
            }
        }
    }
}

/// The reason for rule 78: whatever the beats are, the kick that comes next keeps its time, and none sounds twice.
#[test]
fn the_next_kick_keeps_its_time() {
    let mut dice = Dice(6);
    for list in lists().into_iter().filter(|list| list.len() > 12) {
        let beats = Beats::new(list.iter().copied());
        for _ in 0..200 {
            let place = dice.between(list[4], list[list.len() - 6]);
            let jump = dice.between(-4.0, 5.0).floor();
            let from = beats.jump_number(place, jump.abs().max(1.0), None).unwrap();
            let to = place + beats.place(from + jump, None).unwrap() - beats.place(from, None).unwrap();
            let next = |place: f64| list.iter().find(|beat| **beat > place).unwrap() - place;
            let i = list.iter().rposition(|beat| *beat <= place).unwrap();
            if from > i as f64 {
                let same_gap = beats.place(from + jump, None).unwrap() - to;
                assert!((same_gap - next(place)).abs() < 1e-6, "the next kick after {place} moves");
            } else {
                assert!(to >= beats.place(from + jump, None).unwrap() - 1e-6, "the kick before {place} sounds twice");
            }
        }
    }
}
