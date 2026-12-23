use deck_core::{CHUNK, Deck, Engine, Frame, Hand, Loaded, Press, SILENCE, Stamped, Track, Wheel};
use std::f64::consts::TAU;
use std::sync::Arc;
use std::time::Instant;

const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

fn press(deck: &mut Engine, at: u64, press: Press) {
    deck.press(Stamped { at, heard: at, press }).unwrap();
}

fn load(deck: &mut Engine, track: Arc<Track>) {
    press(deck, deck.status().frame, Press::Load(Loaded { track, beats: Default::default() }));
}

// Project a Hann-windowed signal onto the frequency at which a false note would land.
fn level(out: &[Frame], card: u32, hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, f) in out.iter().enumerate() {
        let x = TAU * i as f64;
        let y = f64::from(f[0]) * (1.0 - (x / out.len() as f64).cos());
        let (s, c) = (x * hz / f64::from(card)).sin_cos();
        re += y * c;
        im += y * s;
    }
    20.0 * (2.0 * re.hypot(im) / out.len() as f64).log10()
}

/// Rule 62. Check the folded tone or the image of the file tone where it can be heard.
/// The second channel carries a 1 kHz reference. Above 8x only report the result.
#[test]
#[allow(clippy::disallowed_macros)]
fn false_notes_across_rates() {
    let mut worst = [-200.0_f64; 2];
    let mut count = 0;
    for card in RATES {
        let mut d = Engine::new(card);
        d.set_wheel(Wheel::JOG);
        for file in RATES {
            for v in [
                0.125_f64, 0.25, 0.5, 0.75, 0.95, 1.0, 1.1, 1.25, 1.5, 2.0, 2.45, 3.0, 4.0, 6.0, 7.9, 8.0, 8.5, 9.0,
                10.0, 12.0, 14.0, 15.0, 16.0,
            ] {
                let rate = f64::from(file);
                let out = f64::from(card);
                let (note, alias) = if out - 19_900.0 < 0.499 * rate * v {
                    ((out - 19_900.0) / v, 19_900.0)
                } else if rate * v * 0.52 < 20_000.0 {
                    (0.48 * rate, 0.52 * rate * v)
                } else {
                    continue;
                };
                let n = ((0.045 * v + 0.030) * rate) as usize;
                let data: Vec<_> = (0..n)
                    .map(|k| {
                        let a = TAU * k as f64 / rate;
                        [(a * note).sin() as f32, (a * 1000.0 / v).sin() as f32]
                    })
                    .collect();
                let track = Track::from_frames(file, &data);
                for speed in [v, -v] {
                    count += 1;
                    load(&mut d, track.clone());
                    let at = d.status().frame;
                    let first = if speed < 0.0 { 0.015 + 0.045 * v } else { 0.015 };
                    for ms in 0..=44 {
                        let t = (ms * u64::from(card) + 500) / 1000;
                        d.hand(Hand { touch: count, at: at + t, gone: first + speed * t as f64 / out, on: true })
                            .unwrap();
                    }
                    let mut buf = vec![SILENCE; card as usize * 44 / 1000];
                    d.render(&mut buf);
                    while d.take_back().is_some() {}
                    let sound = &buf[card as usize * 14 / 1000..];
                    let db = level(sound, card, alias);
                    let index = usize::from(v > 8.0);
                    worst[index] = worst[index].max(db);
                    if (0.6..=8.0).contains(&v) {
                        assert!(sound.iter().any(|f| f[1].abs() > 0.9), "{file}/{card} {speed}x");
                    }
                }
            }
        }
    }
    eprintln!("{count} tones. Through 8x and above 8x, in dB {worst:?}");
    assert!(worst[0] < -60.0);
}

#[test]
#[ignore = "measure in release mode on a quiet machine"]
#[allow(clippy::disallowed_macros, clippy::disallowed_methods)]
fn slowest_wheel_blocks() {
    for card in RATES {
        for file in RATES {
            let piece: Vec<_> = (0..CHUNK).map(|i| [(i as f32 * 0.017).sin(); 2]).collect();
            let track = Track::repeating(file, &piece, 128);
            let mut d = Engine::new(card);
            d.set_wheel(Wheel::JOG);
            let mut touch = 0;
            let mut times = vec![];
            // As in the report, use the best of five runs of each block to reduce clock noise.
            for dense in [false, true] {
                let mut best = [u128::MAX; 36];
                for _ in 0..5 {
                    load(&mut d, track.clone());
                    d.render(&mut [SILENCE; 2048]);
                    let t = d.status().frame;
                    press(&mut d, t, Press::Play);
                    let mut out = [SILENCE; 256];
                    let mut next = 0u64;
                    touch += 1;
                    for (i, min) in best.iter_mut().enumerate() {
                        let start = Instant::now();
                        while next < (i as u64 + 1) * 256 {
                            // Alternate touch and release at every frame. Each pair advances 15 frames of
                            // music. The deck also moves on its own for half the time, giving 8x in all.
                            let on = !dense || next.is_multiple_of(2);
                            let way = if !dense {
                                8.0 * next as f64
                            } else if on {
                                0.0
                            } else {
                                15.0
                            };
                            d.hand(Hand { touch, at: t + next, gone: way / f64::from(card), on }).unwrap();
                            if !on {
                                touch += 1;
                            }
                            next += if dense { 1 } else { u64::from(card) / 1000 };
                        }
                        d.render(&mut out);
                        *min = (*min).min(start.elapsed().as_nanos());
                        std::hint::black_box(out);
                        let _ = d.take_back();
                    }
                }
                let slow = *best.iter().max().unwrap() as f64;
                times.push(slow * f64::from(card) / (256.0 * 1e7));
            }
            eprintln!("{file} to {card}, 1 ms reports and alternating touches {times:.2?}%");
        }
    }
}

/// Rules 57 to 59. Each gesture moves exactly 3 ms after a stopped hand,
/// or another way after a release at 1x. The hand takes longer to come to rest, in 20 ms, so the track goes
/// further by half of the extra time. And the deck's own speed comes back over those same 20 ms, `gap` later,
/// instead of over 10 ms at once. So the deck is late by `gap` and half of the other 10 ms.
#[test]
fn hundred_scratches() {
    for wheel in [Wheel::JOG, Wheel::TRACKPAD] {
        let step = if wheel == Wheel::JOG { 48 } else { 384 };
        let extra = ((20.0 - wheel.smooth) / 2.0 * 48.0 - (wheel.gap + 5.0) * 48.0) as isize;
        for gliding in [false, true] {
            let mut d = Engine::new(48_000);
            d.set_wheel(wheel);
            let mut track = vec![SILENCE; 240_000];
            let after = 100 * (44 * 48 + 144 + if gliding { extra } else { 0 }) as usize;
            track[after + 4800] = [1.0; 2];
            load(&mut d, Track::from_frames(48_000, &track));
            press(&mut d, 0, Press::Play);
            // The hand is there for 124 of the 168 ms. The rest is enough for all of a release.
            let mut block = vec![SILENCE; 168 * 48];
            for i in 0..100u64 {
                let t = i * block.len() as u64 + 960;
                for k in (0..=124 * 48u64).step_by(step) {
                    let s = k as f64 / 48_000.0;
                    let gone = if gliding && k >= 92 * 48 {
                        0.003 + s - 0.124
                    } else if k < 92 * 48 {
                        let x = s / 0.092;
                        0.015 * (1.0 - (TAU * x).cos()) + x * if gliding { -0.029 } else { 0.003 }
                    } else {
                        0.003
                    };
                    d.hand(Hand { touch: i + 1, at: t + k, gone, on: true }).unwrap();
                }
                d.hand(Hand { touch: i + 1, at: t + 124 * 48, gone: 0.003, on: false }).unwrap();
                d.render(&mut block);
            }
            d.render(&mut block);
            let peak = block.iter().enumerate().max_by(|a, b| a.1[0].total_cmp(&b.1[0])).unwrap();
            assert_eq!(peak.0, 4800 + 96, "{wheel:?} {gliding} {:?}", d.status());
            assert!(peak.1[0] > 0.99);
        }
    }
}

/// Rules 57, 63 and sound rule 5. A new touch on the very frame
/// a paused deck comes to rest must start at the same place in any block.
#[test]
fn grab_on_the_first_frame_of_rest() {
    let track = Track::from_frames(48_000, &vec![[0.5; 2]; 24_000]);
    let run = |block| {
        let mut d = Engine::new(48_000);
        d.set_wheel(Wheel::JOG);
        load(&mut d, track.clone());
        for i in 0..=60 {
            d.hand(Hand { touch: 1, at: i * 48, gone: -(i as f64) / 1000.0, on: i < 60 }).unwrap();
        }
        let rest = 60 * 48 + 72 + 960;
        for i in 0..=100 {
            d.hand(Hand { touch: 2, at: rest + i * 48, gone: i as f64 / 1000.0, on: true }).unwrap();
        }
        let mut out = vec![SILENCE; 9600];
        for part in out.chunks_mut(block) {
            d.render(part);
        }
        (d.status().position, out)
    };
    let a = run(1);
    let b = run(256);
    let changed = a.1.iter().zip(&b.1).filter(|(x, y)| x != y).count();
    assert_eq!(a.0, b.0, "{changed} different stereo frames");
    assert_eq!(changed, 0);
}

/// Rule 68 keeps the speed while the old track falls. Compare the cost of the same
/// movement before and after the load. Report time separately from pass or fail.
#[test]
#[ignore = "measure in release mode on a quiet machine"]
#[allow(clippy::disallowed_macros, clippy::disallowed_methods)]
fn replace_a_spinning_track() {
    for rate in [44_100, 48_000] {
        let track = Track::repeating(192_000, &vec![[1.0; 2]; CHUNK], 24);
        for speed in [8.0, 11.0, 12.0, 13.0, 14.0] {
            let mut best = [u128::MAX; 2];
            let mut d = Engine::new(rate);
            d.set_wheel(Wheel::JOG);
            for touch in 1..=5 {
                let t = d.status().frame;
                load(&mut d, track.clone());
                let step = u64::from(rate) / 1000;
                for at in (0..4096u64).step_by(step as usize) {
                    d.hand(Hand { touch, at: t + at, gone: speed * at as f64 / f64::from(rate), on: true }).unwrap();
                }
                d.render(&mut [SILENCE; 3840]);
                while d.take_back().is_some() {}
                for (i, b) in best.iter_mut().enumerate() {
                    if i == 1 {
                        load(&mut d, track.clone());
                    }
                    let mut buf = [SILENCE; 256];
                    let start = Instant::now();
                    d.render(&mut buf);
                    *b = (*b).min(start.elapsed().as_nanos());
                    assert!(buf[0][0] > 0.0);
                }
                d.render(&mut [SILENCE; 512]);
            }
            eprintln!("{rate} {speed}x: {:?} us", best.map(|n| n / 1000));
        }
    }
}

/// Rules 55 to 58. Integrate the reported straight lines directly, including
/// lost reports, duplicate times and late batches. Both channels are needed
/// to recover the place while the volume changes.
#[test]
fn noisy_turns_follow_the_reports() {
    let source: Vec<_> = (0..48000).map(|k| [k as f32 / 48_000.0, 1.0]).collect();
    let track = Track::from_frames(48_000, &source);
    for (wheel, step, tick) in [(Wheel::JOG, 1, 1.8 / 9728.0), (Wheel::TRACKPAD, 8, 0.00005)] {
        let mut d = Engine::new(48_000);
        d.set_wheel(wheel);
        load(&mut d, track.clone());
        let mut points = vec![];
        let mut sound = vec![SILENCE; 800 * 48];
        let mut from = 0;
        for i in (0..800).step_by(step) {
            let j = i / step;
            if j % 17 == 3 {
                continue;
            }
            let t = TAU * i as f64 / 1000.0;
            let gone = 0.25 + 0.030 * (1.0 - (4.0 * t).cos()) + 0.0015 * (17.0 * t).sin();
            let gone = (gone / tick + 0.13 * (j as f64 * 1.35).sin()).round() * tick;
            let burst = j % 23 == 5;
            let to = 48 * if burst { i + step } else { i };
            d.render(&mut sound[from..to]);
            from = to;
            let hand = Hand { touch: 1, at: (i * 48) as u64, gone, on: true };
            d.hand(hand).unwrap();
            if j % 7 == 3 {
                d.hand(hand).unwrap();
            }
            if points.last().is_some_and(|&(t, _)| t == to) {
                points.pop();
            }
            points.push((to, gone));
        }
        d.render(&mut sound[from..]);
        let mut checked = 0;
        for k in (48 * 64..48 * 780).step_by(43) {
            let [l, r] = sound[k];
            if r < 0.05 {
                continue;
            }
            let mut average = 0.0;
            for j in 0..128 {
                let x = (j as f64 + 0.5) / 128.0;
                let t = k as f64 - 48.0 * (wheel.gap + x * wheel.smooth);
                let idx = points.partition_point(|&(a, _)| (a as f64) <= t);
                let (a, y) = points[idx - 1];
                let (b, z) = points[idx];
                let width = ((b - a) as f64).min(48.0 * wheel.gap);
                let line = z + (y - z) * ((b as f64 - t) / width).min(1.0);
                average += line * 30.0 * x * x * (1.0 - x) * (1.0 - x) / 128.0;
            }
            let error = (average - f64::from(l / r)) * 48_000.0;
            assert!(error.abs() < 1.0, "{wheel:?} frame {k} off by {error}");
            checked += 1;
        }
        assert!(checked > 450);
    }
}

/// Rule 62 and HAND_FAST. A constant speed should produce a single note.
/// A 48 kHz file crosses filter boundaries at exactly 0.875x and 1x.
/// Stay clear of the wanted tone and check the same bins just to either side of each speed.
#[test]
fn steady_speed_on_a_filter_boundary() {
    let mut failures = Vec::new();
    for (speed, note, bins) in [
        (0.875, 22_800.0, [19_765, 9_950]),
        (-0.875, 22_800.0, [19_765, 11_500]),
        (1.0, 23_500.0, [19_500, 6_500]),
        (-1.0, 23_500.0, [19_005, 7_500]),
    ] {
        let source: Vec<_> = (0..72_000)
            .map(|i| {
                let t = TAU * note * i as f64 / 48_000.0;
                [t.sin() as f32, t.cos() as f32]
            })
            .collect();
        let track = Track::from_frames(48_000, &source);
        for v in [speed - 1e-8, speed, speed + 1e-8] {
            let mut d = Engine::new(48_000);
            d.set_wheel(Wheel::JOG);
            load(&mut d, track.clone());
            for k in 0..=240 {
                d.hand(Hand { touch: 1, at: k * 48, gone: 1.0 + v * k as f64 / 1000.0, on: true }).unwrap();
            }
            let mut out = vec![SILENCE; 240 * 48];
            d.render(&mut out);
            for hz in bins {
                let db = level(&out[40 * 48..], 48_000, f64::from(hz));
                if db >= -60.0 {
                    failures.push((v, hz, db));
                }
            }
        }
    }
    assert!(failures.is_empty(), "speed, frequency and dB {failures:?}");
}
