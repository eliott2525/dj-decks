//! The moving waveform (rules W1 to W8), looked at pixel by pixel.
mod common;
use common::*;
use deck_core::Loop;
use deck_look::{Bars, Input, Scene, theme};
use deck_paint::Colour;
use decks_wave::Wave;
use std::sync::Arc;

/// Where the waveform stands: between the marks at its edges.
const ROWS: std::ops::Range<usize> = 205..427;
const MIDDLE: usize = 316;
const RED_ROW: usize = 190;

fn rgb(c: Colour) -> [u8; 3] {
    [c.r, c.g, c.b]
}

fn is_ground(h: &Hands, x: usize) -> bool {
    ROWS.clone().all(|y| h.pixel(x, y) == rgb(theme::GROUND))
}

fn near(a: [u8; 3], b: Colour, most: u8) -> bool {
    a.iter().zip(rgb(b)).all(|(a, b)| a.abs_diff(b) <= most)
}

/// Columns of this row that are nearly of this colour, as the middle of each run of them.
fn runs(h: &Hands, y: usize, colour: Colour) -> Vec<usize> {
    let on: Vec<usize> = (0..1280).filter(|x| near(h.pixel(*x, y), colour, 60)).collect();
    on.chunk_by(|a, b| b - a <= 1).map(|run| (run[0] + run[run.len() - 1]) / 2).collect()
}

/// Seconds of the track for one pixel, when 33 seconds are across the screen.
const PIXEL: f64 = 33.0 / 1280.0;

#[test]
fn a_picture_one_pixel_further_is_the_same_picture_moved_by_one_pixel() {
    let looped = |seconds: f64| {
        let mut scene = at(&track(), seconds);
        scene.deck.status.looping = Some(Loop { start: 101 * u64::from(RATE), length: 3.3 * f64::from(RATE) });
        scene
    };
    for (zoom, pixel) in [(0, PIXEL), (-1, 48.0 / 1280.0), (3, 12.0 / 1280.0), (8, 2.0 / 1280.0)] {
        let (mut a, mut b) = (Hands::new(), Hands::new());
        for h in [&mut a, &mut b] {
            h.input(&looped(100.0), Input::Turn { steps: zoom, rate: 0.0 });
        }
        for i in 0..20 {
            // Any place, also between two pixels.
            let seconds = 100.0 + f64::from(i) * 0.137;
            let mut one = looped(seconds);
            one.now += 2_000_000_000;
            let mut two = looped(seconds + pixel);
            two.now = one.now;
            for (h, moment) in [(&mut a, &one), (&mut b, &two)] {
                h.draw(&looped(seconds));
                h.draw(moment);
            }
            for y in 182..450 {
                // Not at the edges, and not at the line of now, which stands still.
                for x in (4..630).chain(652..1275) {
                    let (p, q) = (a.pixel(x, y), b.pixel(x - 1, y));
                    let most = p.iter().zip(q).map(|(p, q)| p.abs_diff(q)).max().unwrap();
                    assert!(most <= 3, "{p:?} {q:?} at {x}, {y}, zoom {zoom}, {seconds}");
                }
            }
        }
    }
}

#[test]
fn it_does_not_tremble_between_two_pixels() {
    let light = |h: &Hands| -> f64 {
        ROWS.flat_map(|y| (20..600).map(move |x| (x, y))).map(|(x, y)| f64::from(h.pixel(x, y)[1])).sum()
    };
    let mut h = Hands::new();
    let mut all = Vec::new();
    for i in 0..16 {
        h.draw(&at(&track(), 100.0 + f64::from(i) * PIXEL / 8.0));
        all.push(light(&h));
    }
    // Two pixels of sound come in on the right and go out on the left. Nothing else changes.
    let (low, high) = (all.iter().copied().fold(f64::MAX, f64::min), all.iter().copied().fold(0.0, f64::max));
    assert!((high - low) / high < 0.005, "{low} {high}");
}

#[test]
fn the_picture_is_one_stretch_with_now_in_the_middle_and_nothing_outside_the_track() {
    let mut h = Hands::new();
    h.draw(&at(&track(), 3.0));
    let start = 640 - (3.0 / PIXEL) as usize;
    assert!((0..start - 1).all(|x| is_ground(&h, x)));
    assert!((start + 2..1280).step_by(7).all(|x| !is_ground(&h, x) || x.abs_diff(640) < 6));
    assert_eq!(h.pixel(640, MIDDLE), rgb(theme::HEAD));
    h.draw(&at(&track(), 238.0));
    let end = 640 + (2.0 / PIXEL) as usize;
    assert!((end + 2..1280).all(|x| is_ground(&h, x)));
    assert!(!is_ground(&h, end - 3));
}

#[test]
fn what_was_not_read_yet_is_empty_and_the_whole_track_keeps_its_width() {
    let whole = |h: &Hands| -> Vec<bool> {
        (128..1150).map(|x| (615..688).any(|y| h.pixel(x, y) != rgb(theme::GROUND))).collect()
    };
    let half = with(&at(&track(), 100.0), |on| Arc::make_mut(on.wave.as_mut().unwrap()).columns.truncate(105 * 150));
    let mut h = Hands::new();
    h.draw(&half);
    let read = 640 + (5.0 / PIXEL) as usize;
    assert!(!is_ground(&h, read - 3));
    assert!((read + 2..1280).all(|x| is_ground(&h, x)));
    let part = whole(&h);
    let edge = 1022 * 105 / 240;
    assert!(part[..edge - 1].iter().all(|x| *x) && part[edge + 2..].iter().all(|x| !x));
    // The marks of the beats don't need the sound.
    assert!(runs(&h, RED_ROW, theme::FIRST).iter().any(|x| *x > read + 50));
    h.draw(&at(&track(), 100.0));
    assert!(whole(&h).iter().all(|x| *x));
}

/// How bright this part of the picture is.
fn light(h: &Hands, x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> f64 {
    y.flat_map(|y| x.clone().map(move |x| (x, y))).map(|(x, y)| f64::from(h.pixel(x, y)[1])).sum()
}

#[test]
fn a_prepared_song_shows_where_the_part_ends_that_is_there() {
    let whole = at(&track(), 100.0);
    let part = with(&whole, |on| on.read = 105 * u64::from(RATE));
    let (mut a, mut b) = (Hands::new(), Hands::new());
    a.draw(&whole);
    b.draw(&part);
    // In both waveforms, what is there looks as always, and the rest is much darker.
    let (large, small) = (640 + (5.0 / PIXEL) as usize, 128 + 1022 * 105 / 240);
    for (edge, right, rows) in [(large, 1280, ROWS), (small, 1150, 611..690)] {
        let same = |x: usize| rows.clone().all(|y| a.pixel(x, y) == b.pixel(x, y));
        assert!((128..edge - 3).all(same), "{edge}");
        let (before, after) = (light(&a, edge + 3..right, rows.clone()), light(&b, edge + 3..right, rows.clone()));
        assert!(after < before * 0.6 && after > 0.0, "{edge}: {before} {after}");
        // The edge itself is an upright line.
        assert!(
            rows.clone().filter(|y| (edge - 3..edge + 3).any(|x| b.pixel(x, *y)[0] > 150)).count() > rows.len() / 2
        );
    }
    // The line under the whole track ends there too.
    let line = |h: &Hands, x: usize| (690..705).any(|y| h.pixel(x, y)[0] > 150);
    assert!(line(&b, small - 10) && !line(&b, small + 10) && line(&a, small + 10));
    // When all of it is there, nothing is left of that. A file can be a little shorter than it says.
    b.draw(&with(&whole, |on| on.read = on.frames - u64::from(RATE) / 4));
    assert!(ROWS.chain(600..710).all(|y| (0..1280).all(|x| a.pixel(x, y) == b.pixel(x, y))));
}

#[test]
fn the_end_of_the_part_that_is_there_does_not_flicker() {
    // It stands still in the track, and moves with it: a picture one pixel further is the same one, moved.
    let scene = |seconds: f64| with(&at(&track(), seconds), |on| on.read = (105.37 * f64::from(RATE)) as u64);
    let (mut a, mut b) = (Hands::new(), Hands::new());
    for i in 0..40 {
        let seconds = 100.0 + f64::from(i) * 0.0137;
        a.draw(&scene(seconds));
        b.draw(&scene(seconds + PIXEL));
        for y in 182..450 {
            for x in 660..1275 {
                let most = a.pixel(x, y).iter().zip(b.pixel(x - 1, y)).map(|(p, q)| p.abs_diff(q)).max().unwrap();
                assert!(most <= 3, "{x}, {y}, {seconds}");
            }
        }
    }
    // And while more of it comes, it only goes to the right.
    let mut last = f64::MIN;
    for i in 0..60 {
        a.draw(&with(&at(&track(), 100.0), |on| on.read = 103 * u64::from(RATE) + i * u64::from(RATE) / 30));
        let now = light(&a, 700..1280, ROWS);
        assert!(now > last - 1500.0, "{i}: {last} {now}");
        last = now;
    }
}

#[test]
fn every_fourth_mark_is_red_and_the_others_are_white() {
    let mut h = Hands::new();
    h.draw(&at(&track(), 100.3));
    let red = runs(&h, RED_ROW, theme::FIRST);
    // A bar is 2 seconds. The first of one is at 100.
    let first = 640 - (0.3 / PIXEL).round() as usize;
    assert!(red.iter().any(|x| x.abs_diff(first) <= 1), "{red:?} {first}");
    // 1280 steps are 16.5 bars.
    assert!((16..=17).contains(&red.len()), "{red:?}");
    assert!(red.windows(2).all(|two| (two[1] - two[0]).abs_diff((2.0 / PIXEL) as usize) <= 1), "{red:?}");
    // The same at the lower edge.
    assert_eq!(runs(&h, 443, theme::FIRST), red);
}

#[test]
fn without_bars_all_marks_are_white_and_without_beats_there_are_none() {
    let mut h = Hands::new();
    let scene = at(&track(), 100.3);
    let white = |h: &Hands| (0..1280).filter(|x| h.pixel(*x, 185)[2] > 60 && x.abs_diff(640) > 5).count();
    h.draw(&with(&scene, |on| on.bars = on.bars.take().map(|bars| Bars { first: None, ..bars })));
    assert_eq!(runs(&h, RED_ROW, theme::FIRST), []);
    assert!(white(&h) > 100);
    h.draw(&with(&scene, |on| on.bars = None));
    assert_eq!((white(&h), runs(&h, RED_ROW, theme::FIRST).len()), (0, 0));
}

#[test]
fn from_far_away_the_white_marks_go() {
    let fast = |on: &mut deck_look::OnDeck| {
        let beats = deck_core::Beats::steady(260.0, 0.0, RATE, on.frames);
        on.bars = Some(Bars { beats: Arc::new(beats), first: Some(0) });
        on.song.bpm = Some(260.0);
    };
    let mut h = Hands::new();
    let mut scene = with(&at(&track(), 100.0), fast);
    h.input(&scene, Input::Turn { steps: -5, rate: 0.0 });
    h.draw(&scene);
    scene.now += 3_000_000_000;
    h.draw(&scene);
    let brightest = (0..620).filter(|x| h.pixel(*x, 185)[2] > 80).map(|x| h.pixel(x, 185)[2]).max();
    assert!(brightest.is_none_or(|b| b < 90), "{brightest:?}");
    assert!(runs(&h, RED_ROW, theme::FIRST).len() > 40);
}

/// Left and right edge of what is coloured by a loop, on a row above most of the sound.
fn zone(h: &Hands) -> Option<(usize, usize)> {
    let orange = |x: &usize| {
        let [r, _, b] = h.pixel(*x, 206);
        r > b.saturating_add(15)
    };
    Some(((0..1280).find(orange)?, (0..1280).rev().find(orange)?))
}

#[test]
fn a_loop_is_one_zone_where_it_lies_and_the_picture_goes_back_with_the_sound() {
    let looped = |seconds: f64| {
        let mut scene = at(&track(), seconds);
        scene.deck.status.looping = Some(Loop { start: 100 * u64::from(RATE), length: 4.0 * f64::from(RATE) });
        scene.deck.status.loop_beats = Some(8.0);
        scene
    };
    let mut h = Hands::new();
    // Just before its end, and just after the way back.
    for seconds in [103.99, 100.01] {
        h.draw(&looped(seconds));
        let (from, to) = zone(&h).unwrap();
        let x = |place: f64| (640.0 + (place - seconds) / PIXEL) as usize;
        // Its last or first pixels can lie under the line of now.
        assert!(from.abs_diff(x(100.0)) <= 8 && to.abs_diff(x(104.0)) <= 8, "{from} {to} at {seconds}");
        // What comes after it stays in view.
        assert!(!is_ground(&h, x(104.0) + 30));
        assert!(h.says("8"));
    }
    h.draw(&at(&track(), 101.0));
    assert_eq!(zone(&h), None);
}

#[test]
fn after_loop_in_the_loop_that_loop_out_would_make_is_paler() {
    let marked = |seconds: f64, quantize: bool| {
        let mut scene = at(&track(), seconds);
        scene.deck.status.mark = Some(100 * u64::from(RATE));
        scene.deck.status.quantize = quantize;
        scene
    };
    let x = |place: f64, now: f64| (640.0 + (place - now) / PIXEL) as usize;
    let mut h = Hands::new();
    // At least one beat, and then the number of beats that ends nearest to now.
    for (now, end) in [(100.0, 100.5), (100.7, 100.5), (100.8, 101.0), (104.1, 104.0)] {
        h.draw(&marked(now, true));
        let (from, to) = zone(&h).unwrap();
        assert!(from.abs_diff(x(100.0, now)) <= 8 && to.abs_diff(x(end, now)) <= 8, "{from} {to} at {now}");
    }
    assert!(h.says("8"));
    let pale = h.pixel(x(102.0, 104.1), 206);
    let mut on = marked(104.1, true);
    on.deck.status.looping = Some(Loop { start: 100 * u64::from(RATE), length: 4.0 * f64::from(RATE) });
    h.draw(&on);
    assert!(h.pixel(x(102.0, 104.1), 206)[0] > pale[0].saturating_add(10));
    // Without quantize it ends where you are.
    h.draw(&marked(104.1, false));
    assert!(zone(&h).unwrap().1.abs_diff(640) <= 8);
}

#[test]
fn numbers_under_it_say_how_many_beats_it_is_to_there() {
    let mut h = Hands::new();
    h.draw(&at(&track(), 100.3));
    for (beats, seconds) in [("8", 4.0), ("16", 8.0)] {
        let place = h.paint.said().iter().find(|s| s.text == beats && s.at.y > 450.0).unwrap().at.middle().0;
        assert!((f64::from(place) - 640.0 - seconds / PIXEL).abs() < 1.0, "{beats} {place}");
    }
}

#[test]
fn any_number_can_be_drawn() {
    let odd = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, 0.0, 1e300, 1e-300, 1e9];
    let mut h = Hands::new();
    let check = |h: &mut Hands, mut scene: Scene| {
        for _ in 0..2 {
            scene.now += 1;
            h.draw(&scene);
        }
    };
    for x in odd {
        let scene = at(&track(), 100.0);
        let changes: [&dyn Fn(&mut Scene); 10] = [
            &|s| s.deck.place = x,
            &|s| s.deck.status.tempo = x,
            &|s| s.deck.status.ghost = Some(x),
            &|s| s.deck.jump = x,
            &|s| s.deck.status.loop_beats = Some(x),
            &|s| s.deck.status.looping = Some(Loop { start: 4_000_000, length: x }),
            &|s| s.deck.status.mark = Some(x as u64),
            &|s| s.deck.status.cue = x as u64,
            &|s| *s = with(s, |on| on.song.bpm = Some(x)),
            &|s| {
                s.other = Some(deck_look::Other { player: 2, beat: x, bpm: x, key: None, playing: true, master: true });
            },
        ];
        for change in changes {
            let mut scene = scene.clone();
            scene.deck.status.looping = Some(Loop { start: 4_000_000, length: 88_200.0 });
            change(&mut scene);
            check(&mut h, scene);
        }
    }
    let empty: [fn(&mut deck_look::OnDeck); 7] = [
        |on| on.rate = 0,
        |on| on.frames = 0,
        |on| (on.frames, on.read) = (0, 0),
        |on| (on.frames, on.read) = (u64::MAX, u64::MAX),
        |on| on.rate = 1,
        |on| on.wave = Some(Arc::new(Wave { rate: 0, frames: 0, columns: Vec::new() })),
        |on| on.bars = Some(Bars { beats: Arc::new(deck_core::Beats::new([5.0])), first: Some(9) }),
    ];
    for change in empty {
        check(&mut h, with(&at(&track(), 100.0), change));
    }
    for (wide, high, scale) in [(1280.0, 720.0, 0.01), (1280.0, 720.0, 0.73), (1280.0, 720.0, 2.0), (40.0, 30.0, 1.0)] {
        h.paint.resize(wide, high, scale);
        check(&mut h, at(&track(), 100.0));
    }
}

#[test]
fn a_loop_that_is_shorter_than_the_line_of_now_is_wide_can_still_be_seen() {
    let mut scene = at(&track(), 100.0);
    let mut h = Hands::new();
    h.draw(&scene);
    let around = |h: &Hands| (636..645).filter(|x| near(h.pixel(*x, MIDDLE), theme::GROUND, 20)).count();
    let dark = around(&h);
    // 1/32 of a beat to 1/4 of a beat, with now in the middle of it.
    for beats in [0.03125, 0.0625, 0.125, 0.25] {
        let long = beats * 0.5 * f64::from(RATE);
        scene.deck.status.looping = Some(Loop { start: (scene.deck.place - long / 2.0) as u64, length: long });
        h.draw(&scene);
        assert!(around(&h) < dark, "{beats}");
    }
}
