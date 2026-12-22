//! The length of the blend at the jump of a loop is a setting (rules 29 and 31 of the spec). The two laps are added up
//! here, frame by frame, and the engine must give exactly that.

use deck_bench::tracks;
use deck_core::{
    Beats, Deck, Engine, Frame, LOOP_MS, Loaded, Loop, Press, START_MS, Stamped, Track, blend_at, frames_in,
};

const LENGTHS: [f64; 6] = [5.0, 10.0, 12.5, 15.0, 20.0, 40.0];
const RATES: [u32; 2] = [44_100, 48_000];
const START: u64 = 10_000;

fn blend_frames(ms: f64, rate: u32) -> u64 {
    (ms * f64::from(rate) / 1000.0).floor() as u64
}

/// The track is played from its start, so track frame `p` of the straight track sounds at output frame `p + rise`.
fn rise(rate: u32) -> u64 {
    frames_in(START_MS, rate)
}

struct Script {
    rate: u32,
    presses: Vec<Stamped>,
    /// New lengths, each set just before an output frame.
    lengths: Vec<(u64, f64)>,
    frames: u64,
}

impl Script {
    /// A loop from `START` that lasts `length`, turned on by [`Script::pressed`].
    fn new(rate: u32, length: f64, frames: u64) -> Script {
        let track = Track::from_frames(rate, &tracks::places(0, 200_000));
        let beats = Beats::new([START as f64, START as f64 + length]).into();
        let mut script = Script { rate, presses: Vec::new(), lengths: Vec::new(), frames };
        script.press(0, Press::Load(Loaded { track, beats }));
        script.press(0, Press::Quantize(true));
        script.press(0, Press::Play);
        script.press(rise(rate) + START, Press::LoopIn);
        script.press(rise(rate) + START + Script::pressed(length), Press::LoopOut);
        script
    }

    /// Loop out is pressed just after the middle of the loop, and quantize moves it to the end.
    fn pressed(length: f64) -> u64 {
        (length * 0.505) as u64
    }

    fn press(&mut self, at: u64, press: Press) {
        self.presses.push(Stamped { press, at, heard: at });
    }

    fn play(&self, deck: &mut Engine, block: usize) -> Vec<Frame> {
        for press in &self.presses {
            let mut press = press.clone();
            if let Press::Load(loaded) = &mut press.press {
                loaded.track = loaded.track.another();
            }
            deck.press(press).unwrap();
        }
        let mut out = vec![[f32::NAN; 2]; self.frames as usize];
        let mut done = 0;
        while done < out.len() {
            for (_, ms) in self.lengths.iter().filter(|(at, _)| *at == done as u64) {
                deck.set_loop_blend(*ms);
            }
            let next = self.lengths.iter().map(|(at, _)| *at as usize).filter(|at| *at > done).min();
            let end = (done + block).min(out.len()).min(next.unwrap_or(usize::MAX));
            deck.render(&mut out[done..end]);
            done = end;
        }
        out
    }

    /// Plays it in blocks of several sizes, which must all give the same sound.
    fn sound(&self) -> Vec<Frame> {
        let sound = self.play(&mut Engine::new(self.rate), 256);
        for block in [1, 127, 4096] {
            assert!(self.play(&mut Engine::new(self.rate), block) == sound, "blocks of {block}");
        }
        sound
    }
}

fn mix(old: u64, new: u64, i: u64, frames: u64) -> Frame {
    let [falls, rises] = blend_at(i as usize, frames as usize);
    let (old, new) = (tracks::places(old, 1)[0], tracks::places(new, 1)[0]);
    [old[0] * falls + new[0] * rises, old[1] * falls + new[1] * rises]
}

/// In a very short loop, Loop out comes after the blend should have begun. The first blend then has only what is left,
/// which is still more than 5 ms here.
fn first_blend(frames: u64, on: Loop) -> u64 {
    frames.min(on.behind(1) - Script::pressed(on.length))
}

/// What must sound at straight place `p`. `blends[n]` is the length of the blend before lap `n + 1`.
fn wanted(p: u64, on: Loop, blends: &[u64]) -> Frame {
    let lap = (0..).take_while(|k| on.start + on.behind(*k) <= p).last().unwrap_or(0);
    let jump = on.start + on.behind(lap + 1);
    let frames = blends[lap as usize];
    if p + frames < jump {
        return tracks::places(p - on.behind(lap), 1)[0];
    }
    mix(p - on.behind(lap), p - on.behind(lap + 1), p + frames - jump, frames)
}

fn check(sound: &[Frame], rate: u32, places: std::ops::Range<u64>, wanted: impl Fn(u64) -> Frame) {
    for p in places {
        let got = sound[(p + rise(rate)) as usize];
        assert_eq!(got.map(f32::to_bits), wanted(p).map(f32::to_bits), "place {p} at {rate} Hz");
    }
}

#[test]
fn each_length_is_the_sum_of_the_two_laps() {
    // A fraction, so the laps are not all as long.
    let on = Loop { start: START, length: 9_000.37 };
    for rate in RATES {
        for ms in LENGTHS {
            let mut script = Script::new(rate, on.length, 48_000);
            script.lengths.push((0, ms));
            let frames = blend_frames(ms, rate);
            check(&script.sound(), rate, 0..47_000, |p| wanted(p, on, &[frames; 6]));
        }
    }
}

#[test]
fn without_a_call_nothing_changes() {
    for rate in RATES {
        let mut script = Script::new(rate, 9_000.37, 48_000);
        let before = script.sound();
        script.lengths.push((0, LOOP_MS));
        assert!(script.sound() == before);
        script.lengths[0].1 = 20.0;
        assert!(script.sound() != before);
    }
}

#[test]
fn a_change_counts_for_the_next_jump() {
    let on = Loop { start: START, length: 9_000.37 };
    for rate in RATES {
        let mut script = Script::new(rate, on.length, 60_000);
        let middle = |lap: u64| rise(rate) + on.start + on.behind(lap) + 4_000;
        script.lengths = vec![(middle(1), 40.0), (middle(2), 5.0), (middle(3), 20.0), (middle(3) + 9, 15.0)];
        let blends = [LOOP_MS, 40.0, 5.0, 15.0, 15.0, 15.0].map(|ms| blend_frames(ms, rate));
        check(&script.sound(), rate, 0..59_000, |p| wanted(p, on, &blends));
    }
}

#[test]
fn a_blend_that_has_begun_keeps_its_length() {
    let on = Loop { start: START, length: 9_000.37 };
    for rate in RATES {
        let full = blend_frames(40.0, rate);
        let jump = |lap: u64| rise(rate) + on.start + on.behind(lap);
        for into in [1, full / 2, full - 1] {
            let mut script = Script::new(rate, on.length, 48_000);
            script.lengths = vec![(0, 40.0), (jump(1) - full + into, 5.0), (jump(3) - 3, 40.0)];
            let short = blend_frames(5.0, rate);
            check(&script.sound(), rate, 0..47_000, |p| wanted(p, on, &[full, short, short, full, full]));
        }
    }
}

/// When the longer blend should have begun already, it begins at once and still ends at the jump.
#[test]
fn a_longer_blend_that_comes_late_still_ends_at_the_jump() {
    let on = Loop { start: START, length: 9_000.37 };
    for rate in RATES {
        let short = blend_frames(5.0, rate);
        for left in [short, short + 1, 1_000] {
            let mut script = Script::new(rate, on.length, 30_000);
            script.lengths = vec![(0, 5.0), (rise(rate) + on.start + on.behind(1) - left, 40.0)];
            let blends = [left, blend_frames(40.0, rate), blend_frames(40.0, rate)];
            check(&script.sound(), rate, 0..29_000, |p| wanted(p, on, &blends));
        }
    }
}

#[test]
fn a_short_loop_still_blends_over_at_most_half_of_it() {
    for rate in RATES {
        for length in [500.0, 700.5, 1_500.0] {
            let on = Loop { start: START, length };
            for ms in LENGTHS {
                let mut script = Script::new(rate, length, 16_000);
                script.lengths.push((0, ms));
                let frames = blend_frames(ms, rate).min((length / 2.0).floor() as u64);
                let mut blends = [frames; 32];
                blends[0] = first_blend(frames, on);
                check(&script.sound(), rate, 0..15_000, |p| wanted(p, on, &blends));
            }
        }
    }
}

/// Exit just after a jump, while the lap before it was still heard: the way back is a blend of the length set by then.
#[test]
fn the_way_back_after_an_exit_has_the_length() {
    let on = Loop { start: START, length: 9_000.0 };
    for rate in RATES {
        for ms in LENGTHS {
            let mut script = Script::new(rate, on.length, 48_000);
            let jump = START + on.behind(1);
            let exit = jump + 100;
            script.lengths.push((rise(rate) + START + 100, ms));
            let at = rise(rate) + exit;
            script.presses.push(Stamped { press: Press::LoopExit, at, heard: at - 400 });
            // After the Exit it doesn't change this blend any more.
            script.lengths.push((at + 1, if ms == 40.0 { 5.0 } else { 40.0 }));
            let frames = blend_frames(ms, rate);
            check(&script.sound(), rate, 0..47_000, |p| {
                if p < exit { wanted(p, on, &[frames; 2]) } else { mix(p - on.behind(1), p, p - exit, frames) }
            });
        }
    }
}

/// Exit during a blend, while the lap two before was still heard: the way back waits for the end of that blend, so a
/// length that is set in the meantime counts for it.
#[test]
fn a_way_back_that_waits_takes_the_newest_length() {
    // (length of the loop, new setting, how long the way back lasts in milliseconds or half the loop)
    for (length, ms) in [(4_000.0, 10.0), (4_000.0, 40.0), (1_000.0, 5.0), (1_000.0, 40.0)] {
        let on = Loop { start: START, length };
        for rate in RATES {
            let first = blend_frames(20.0, rate).min(length as u64 / 2);
            let mut script = Script::new(rate, length, 48_000);
            script.lengths.push((0, 20.0));
            // In the blend from lap 1 to lap 2, with lap 0 still heard.
            let jump = START + on.behind(2);
            let exit = jump - 50;
            let at = rise(rate) + exit;
            script.presses.push(Stamped { press: Press::LoopExit, at, heard: at - length as u64 });
            script.lengths.push((at + 10, ms));
            let back = blend_frames(ms, rate).min(length as u64 / 2);
            check(&script.sound(), rate, 0..47_000, |p| {
                if p < jump {
                    wanted(p, on, &[first_blend(first, on), first, first])
                } else {
                    mix(p - on.behind(2), p, p - jump, back)
                }
            });
        }
    }
}

#[test]
fn a_value_outside_counts_as_the_nearest_and_no_number_does_nothing() {
    let sound = |values: &[f64]| {
        let mut script = Script::new(44_100, 9_000.0, 30_000);
        script.lengths = values.iter().map(|ms| (0, *ms)).collect();
        script.sound()
    };
    let (short, middle, long) = (sound(&[5.0]), sound(&[15.0]), sound(&[40.0]));
    for low in [4.9, 0.0, -20.0, f64::MIN, f64::NEG_INFINITY] {
        assert!(sound(&[low]) == short, "{low}");
    }
    for high in [40.1, 1e9, f64::MAX, f64::INFINITY] {
        assert!(sound(&[15.0, high]) == long, "{high}");
    }
    assert!(sound(&[15.0, f64::NAN]) == middle);
    assert!(sound(&[f64::NAN]) == sound(&[LOOP_MS]));
}

#[test]
fn it_stays_with_a_new_track_and_another_card() {
    let on = Loop { start: START, length: 9_000.37 };
    for (before, rate) in [(44_100, 44_100), (44_100, 48_000), (48_000, 44_100)] {
        let mut deck = Engine::new(before);
        deck.set_loop_blend(10.0);
        Script::new(before, 5_000.0, 30_000).play(&mut deck, 256);
        if rate != before {
            deck.set_rate(rate);
        }
        let mut script = Script::new(rate, on.length, 48_000);
        for press in &mut script.presses {
            press.at += 30_000;
            press.heard += 30_000;
        }
        // Without a loop: the old track falls while the new one starts.
        let sound = script.play(&mut deck, 256);
        let settled = frames_in(20.0, rate);
        check(&sound, rate, settled..47_000, |p| wanted(p, on, &[blend_frames(10.0, rate); 6]));
    }
}

#[test]
fn nothing_is_reserved_while_it_plays() {
    let mut deck = Engine::new(44_100);
    let script = Script::new(44_100, 9_000.37, 0);
    for press in script.presses {
        deck.press(press).unwrap();
    }
    let mut out = [[0.0; 2]; 128];
    for n in 0..400 {
        deck_bench::guard::forbid(|| {
            deck.set_loop_blend(LENGTHS[n % LENGTHS.len()]);
            deck.render(&mut out);
        });
    }
    assert!(deck.status().looping.is_some());
}
