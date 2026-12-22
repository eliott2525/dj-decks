//! Where a hand meets what tempo, key lock and loops do at the same moment: rules 29, 37, 50 and 51 together with rules
//! 57 to 70.

use deck_core::{
    Beats, Deck, Engine, Frame, Hand, LOOP_LONG_MS, Loaded, Press, SILENCE, Stamped, State, Status, Stretch, Track,
    Wheel, hand_volume,
};
use std::sync::Arc;

const R: u32 = 44_100;
/// 2 ms at that rate: the rise of a start.
const S: u64 = 88;
/// The blend of a jump, in output frames.
const B: u64 = (LOOP_LONG_MS * R as f64 / 1000.0) as u64;
const LEN: u64 = 40_000;
/// The loop, 6000 frames long.
const START: u64 = 3000;
const END: u64 = 9000;
const LOOP: f64 = (END - START) as f64;
const BLOCKS: [usize; 2] = [77, 5000];

/// A grain machine that gives back its material along the line.
struct Follow {
    before: Frame,
}

const HOP: usize = 64;
const REACH: usize = 1024;

impl Stretch for Follow {
    fn hop(&self) -> usize {
        HOP
    }
    fn reach(&self) -> usize {
        REACH
    }
    fn behind(&self) -> usize {
        HOP
    }
    fn lead(&self) -> usize {
        1
    }
    fn begin(&mut self) {
        self.before = SILENCE;
    }
    fn grain(&mut self, material: &[Frame], _moved: usize, out: &mut [Frame]) {
        let now = material[REACH];
        for (i, frame) in out.iter_mut().enumerate() {
            let part = i as f32 / HOP as f32;
            *frame = [0, 1].map(|side| self.before[side] * (1.0 - part) + now[side] * part);
        }
        self.before = now;
    }
}

fn follow(_rate: u32) -> Box<dyn Stretch> {
    Box::new(Follow { before: SILENCE })
}

/// The right side is the volume. The left side is the place, times the volume.
const SCALE: f64 = 32_768.0;

/// A deck that plays from output frame 0, with the presses and the reports of the hand waiting.
#[derive(Clone)]
struct Run {
    len: u64,
    tempo: f64,
    key_lock: bool,
    /// Each with its `at` and its `heard`.
    presses: Vec<(u64, u64, Press)>,
    /// Touch, `at`, the way in track frames, and whether the hand is on.
    hands: Vec<(u64, u64, f64, bool)>,
}

impl Run {
    fn new(tempo: f64, key_lock: bool) -> Run {
        Run { len: LEN, tempo, key_lock, presses: Vec::new(), hands: Vec::new() }
    }

    fn press(mut self, at: u64, heard: u64, press: Press) -> Run {
        self.presses.push((at, heard, press));
        self
    }

    /// Loop in and Loop out, heard on the beats at `start` and `end`. Loop out takes effect at `out`.
    fn looped(self, start: u64, end: u64, out: u64) -> Run {
        let run = self.press(0, 0, Press::Quantize(true)).press(start, start, Press::LoopIn);
        run.press(out, end, Press::LoopOut).press(out, end, Press::Quantize(false))
    }

    /// A hand that stays still from `on` to `off`.
    fn hold(self, on: u64, off: u64) -> Run {
        self.push(on, off, 0.0)
    }

    /// A hand that moves the track by `way` frames in the middle of its touch.
    fn push(mut self, on: u64, off: u64, way: f64) -> Run {
        let touch = self.hands.len() as u64 + 1;
        let third = (off - on) / 3;
        self.hands.push((touch, on, 0.0, true));
        if way != 0.0 {
            for k in 0..=20 {
                let x = k as f64 / 20.0;
                let at = on + third + (x * third as f64) as u64;
                self.hands.push((touch, at, way * x * x * (3.0 - 2.0 * x), true));
            }
        }
        self.hands.push((touch, off, way, false));
        self
    }

    /// The first output frame at a place, on the straight line.
    fn when(&self, place: u64) -> u64 {
        S + (place as f64 / (1.0 + self.tempo) - 1e-6).ceil() as u64
    }

    fn deck(&self) -> Engine {
        let frames: Vec<Frame> = (0..self.len).map(|p| [(p as f64 / SCALE) as f32, 1.0]).collect();
        let mut deck = Engine::with_key_lock(R, Some(follow));
        deck.set_loop_blend(LOOP_LONG_MS);
        deck.set_wheel(Wheel::JOG);
        let track = Track::from_frames(R, &frames);
        let load = Press::Load(Loaded { track, beats: Arc::new(Beats::new([START as f64, END as f64])) });
        let mut presses = vec![(0, 0, load), (0, 0, Press::Tempo(self.tempo)), (0, 0, Press::KeyLock(self.key_lock))];
        presses.push((0, 0, Press::Play));
        for (at, heard, press) in presses.into_iter().chain(self.presses.iter().cloned()) {
            assert!(deck.press(Stamped { press, at, heard }).is_ok());
        }
        for &(touch, at, way, on) in &self.hands {
            deck.hand(Hand { touch, at, gone: way / f64::from(R), on }).unwrap();
        }
        deck
    }

    /// Checks that the blocks change nothing, and gives the sound and the status of each output frame up to `end`.
    fn play(&self, end: u64, label: &str) -> (Vec<Frame>, Vec<Status>) {
        let mut deck = self.deck();
        let mut sound = vec![SILENCE; end as usize];
        let mut all = Vec::new();
        for frame in &mut sound {
            all.push(deck.status());
            deck.render(std::slice::from_mut(frame));
        }
        all.push(deck.status());
        for block in BLOCKS {
            let mut deck = self.deck();
            let mut other = vec![SILENCE; end as usize];
            let mut from = 0;
            for part in other.chunks_mut(block) {
                assert_eq!(deck.status(), all[from], "{label}: blocks of {block}");
                deck.render(part);
                from += part.len();
            }
            assert_eq!(deck.status(), all[from], "{label}: blocks of {block}");
            let differs = sound.iter().zip(&other).position(|(a, b)| a != b);
            assert_eq!(differs, None, "{label}: blocks of {block} sound otherwise");
        }
        (sound, all)
    }
}

/// The volume is the one of the hand at each frame, whatever blends go on, from output frame `from` on.
fn check_volume(sound: &[Frame], all: &[Status], from: u64, label: &str) {
    for (n, (frame, status)) in sound.iter().zip(all).enumerate().skip(from as usize) {
        let volume = if status.state == State::Playing || status.hand { hand_volume(status.speed) as f32 } else { 0.0 };
        assert!((frame[1] - volume).abs() < 4e-3, "{label}: at {n} the volume is {} and not {volume}", frame[1]);
    }
}

/// The place that sounds is the one that the deck reports, from output frame `from` on.
fn check_place(sound: &[Frame], all: &[Status], from: u64, label: &str) {
    for (n, (frame, status)) in sound.iter().zip(all).enumerate().skip(from as usize) {
        if frame[1] > 0.2 {
            let place = f64::from(frame[0]) / f64::from(frame[1]) * SCALE;
            assert!((place - status.position).abs() < 12.0, "{label}: at {n} {place} sounds, not {}", status.position);
        }
    }
}

/// The place never jumps between two frames, from output frame `from` on.
fn check_no_jump(all: &[Status], from: u64, label: &str) {
    for (n, two) in all.windows(2).enumerate().skip(from as usize) {
        let step = two[1].position - two[0].position;
        assert!(step.abs() < 20.0, "{label}: a jump of {step} at {n}");
    }
}

/// No blend over a loop is faster than one of 5 ms, from output frame `from` on. The steepest part
/// of a blend is 1.875 times as steep as a straight line. During two blends, one of 40 ms can add its part.
fn check_blends(sound: &[Frame], from: u64, label: &str) {
    let place = |frame: &Frame| (frame[1] > 0.2).then(|| f64::from(frame[0]) / f64::from(frame[1]) * SCALE);
    let most = 1.875 * LOOP * (1.0 / 220.0 + 1.0 / B as f64) + 3.0;
    for (n, two) in sound.windows(2).enumerate().skip(from as usize) {
        if let (Some(a), Some(b)) = (place(&two[0]), place(&two[1])) {
            assert!((b - a).abs() < most, "{label}: the sound goes from {a} to {b} at {n}");
        }
    }
}

const WAYS: [(f64, bool); 6] = [(0.0, false), (0.0, true), (0.08, false), (0.08, true), (-0.16, false), (-0.16, true)];

/// Two laps of a short loop, and an Exit that was heard on the lap before the blend that goes on. So its way back waits.
/// Gives the frame where the blend begins too.
fn waiting_exit(tempo: f64, key_lock: bool, len: u64) -> (Run, u64) {
    let mut run = Run::new(tempo, key_lock);
    run.len = len;
    let (start, end) = (run.when(START), run.when(END));
    let second = run.when(2 * END - START) - B;
    let run = run.looped(start, end, end + 10);
    let run = run.press(second + 200, end - 50, Press::LoopExit);
    (run, second)
}

/// Rules 29 and 69: a touch comes while a way back waits. No blend begins under the hand, so the track stays on its lap,
/// and what was heard counts as it was.
#[test]
fn a_touch_drops_a_way_back_that_waits() {
    for (tempo, key_lock) in WAYS {
        for after in [201, 700, B - 1] {
            let label = format!("tempo {tempo}, key lock {key_lock}, touch {after} into the blend");
            let (run, blend) = waiting_exit(tempo, key_lock, LEN);
            let touch = blend + after;
            let heard = blend + 201;
            let run = run.hold(touch, touch + 4000).press(touch + 3000, heard, Press::LoopIn);
            let end = touch + 12_000;
            let (sound, all) = run.play(end, &label);
            check_volume(&sound, &all, touch - 1000, &label);
            check_no_jump(&all, blend + B + 900, &label);
            check_place(&sound, &all, blend + B + 900, &label);
            let last = all[end as usize];
            assert_eq!((last.state, last.looping), (State::Playing, None), "{label}");
            // The new lap goes on, also when the hand came before its place was in the loop.
            let held = all[touch as usize + 2000].position;
            assert!((1000.0..4800.0).contains(&held), "{label}: held at {held}");
            assert_eq!(last.mark, Some(all[heard as usize].position.round() as u64), "{label}");
        }
        // One frame later the way back begins, and goes on under the hand.
        let label = format!("tempo {tempo}, key lock {key_lock}, touch at the end of the blend");
        let (run, blend) = waiting_exit(tempo, key_lock, LEN);
        let touch = blend + B;
        let run = run.hold(touch, touch + 4000);
        let (sound, all) = run.play(touch + 12_000, &label);
        check_volume(&sound, &all, touch - 1000, &label);
        let held = all[touch as usize + 2000].position;
        assert!((14_000.0..16_500.0).contains(&held), "{label}: held at {held}");
        check_no_jump(&all, touch + 2, &label);
        check_place(&sound, &all, touch + 900, &label);
    }
}

/// What makes the blend that a touch comes into.
#[derive(Debug, Clone, Copy)]
enum Blend {
    /// A jump that came in time, so a grain machine has it in its material.
    Jump,
    /// The same, and the touch comes before it.
    BeforeJump,
    /// The jump of a late Loop out.
    Late,
    /// An Exit in the middle of a jump.
    WayBack,
    /// Key lock goes off in the middle of a jump, or on.
    Switch,
}

/// Rules 69 and 70: a touch at any moment of any blend. Everything goes over to the hand at the volume of the hand, and
/// the laps of the blend stay what they were.
#[test]
fn a_touch_fits_into_every_blend_of_a_loop() {
    for (tempo, key_lock) in WAYS {
        for blend in [Blend::Jump, Blend::BeforeJump, Blend::Late, Blend::WayBack, Blend::Switch] {
            for after in [1, 230, 441, 900, B - 1, B] {
                let label = format!("tempo {tempo}, key lock {key_lock}, {blend:?}, touch after {after}");
                let run = Run::new(tempo, key_lock);
                let (start, end) = (run.when(START), run.when(END));
                let late = matches!(blend, Blend::Late);
                let out = if late { end + 500 } else { end };
                let run = run.looped(start, end, out);
                let first = out;
                let second = run.when(2 * END - START) - B;
                let begins = if late { first } else { second };
                let run = match blend {
                    Blend::WayBack => run.press(begins + 1, begins - 1, Press::LoopExit),
                    Blend::Switch => run.press(begins + 1, begins + 1, Press::KeyLock(!key_lock)),
                    _ => run,
                };
                let touch = if matches!(blend, Blend::BeforeJump) { begins - after } else { begins + after };
                let run = run.hold(touch, touch + 5000);
                let to = touch + 9000;
                let (sound, all) = run.play(to, &label);
                check_volume(&sound, &all, begins - 1000, &label);
                // While the hand is on, and after it, what sounds is where the deck says it is.
                let calm = (begins + B).max(touch + 441) + 10;
                check_place(&sound[..touch as usize + 5000], &all, calm, &label);
                check_no_jump(&all[..touch as usize + 5000], calm, &label);
                check_blends(&sound, begins - 1000, &label);
            }
        }
    }
}

/// Rule 69: the hand lets go just before the end of a loop, at it, and just after it. Before it, the loop stays on, and
/// the track goes round, although it passes the end while it still gets up to speed.
#[test]
fn a_release_just_before_the_end_of_a_loop() {
    for (tempo, key_lock) in WAYS {
        for from_end in [-300.0, -30.0, -1.0, 1.0, 30.0] {
            let label = format!("tempo {tempo}, key lock {key_lock}, let go {from_end} from the end");
            let run = Run::new(tempo, key_lock);
            let (start, end) = (run.when(START), run.when(END));
            let run = run.looped(start, end, end);
            let touch = end + 4000;
            // First without a way, to see where the hand has the track.
            let held = run.clone().hold(touch, touch + 9000).play(touch + 8000, &label).1[touch as usize + 7000];
            let off = touch + 9000;
            let run = run.push(touch, off, END as f64 + from_end - held.position);
            let to = off + 8000;
            let (sound, all) = run.play(to, &label);
            let at_release = all[off as usize].position;
            assert!((at_release - END as f64 - from_end).abs() < 0.01, "{label}: {at_release}");
            check_volume(&sound, &all, touch - 100, &label);
            let last = all[to as usize];
            if from_end < 0.0 {
                assert!(last.looping.is_some(), "{label}");
                assert!((START as f64..END as f64).contains(&last.position), "{label}: {}", last.position);
                // Two jumps in that time, and nothing else.
                let jumps: Vec<f64> = (all[off as usize..].windows(2).map(|two| two[1].position - two[0].position))
                    .filter(|step| step.abs() > 20.0)
                    .collect();
                assert!((1..=2).contains(&jumps.len()), "{label}: {jumps:?}");
                assert!(jumps.iter().all(|jump| (jump + LOOP).abs() < 3.0), "{label}: {jumps:?}");
            } else {
                assert_eq!((last.looping, last.mark), (None, None), "{label}");
                check_no_jump(&all, off, &label);
                check_place(&sound, &all, off + 1000, &label);
            }
            check_blends(&sound, touch, &label);
        }
    }
}

/// Rules 29 and 67: Loop out came late, so the deck has jumped. Then a hand comes, and an Exit that was heard before the
/// jump. Without the hand, the track would go back. Under it, it stays, and so does what was heard.
#[test]
fn an_exit_under_the_hand_after_a_late_loop_out_moves_nothing() {
    for (tempo, key_lock) in WAYS {
        for after in [100, 900, 3000] {
            let label = format!("tempo {tempo}, key lock {key_lock}, touch after {after}");
            let run = Run::new(tempo, key_lock);
            let (start, end) = (run.when(START), run.when(END));
            let out = end + 600;
            let run = run.looped(start, end, out);
            let touch = out + after;
            let exit = touch + 30;
            let run = run.hold(touch, touch + 6000);
            let to = touch + 14_000;
            let without = run.clone().play(to, &label);
            let run = run.press(exit, out - 10, Press::LoopExit);
            let (sound, all) = run.play(to, &label);
            // Up to the release, not one number is different.
            let off = touch as usize + 6000;
            assert_eq!(sound[..off], without.0[..off], "{label}");
            for n in exit as usize + 1..off {
                assert_eq!(all[n].position, without.1[n].position, "{label}: at {n}");
                assert_eq!(all[n].looping, None, "{label}");
            }
            check_volume(&sound, &all, out - 100, &label);
            check_no_jump(&all, out + B + 900, &label);
            check_place(&sound, &all, touch + B + 900, &label);
            assert_eq!(all[to as usize].state, State::Playing, "{label}");

            // A Cue for a moment before the jump, and one for a moment after it.
            for heard in [out - 10, out + 20] {
                let at = exit + 3000;
                let cue = run.clone().press(at, heard, Press::CueDown).play(at + 10, &label).1;
                let place = all[heard as usize].position.round() as u64;
                assert_eq!(cue[at as usize + 10].cue, place, "{label}: heard at {heard}");
            }
        }
    }
}

/// Rules 12, 13, 29 and 63: the lap that a waiting Exit goes back to is close to the end of the track, or past it. The
/// hand comes first, so the deck stays where it is, and pauses only when it is let go past the end.
#[test]
fn a_track_ends_under_the_hand_with_an_exit_waiting() {
    for (tempo, key_lock) in WAYS {
        for len in [14_900, 15_500, 16_500] {
            for way in [0.0, 17_000.0] {
                let label = format!("tempo {tempo}, key lock {key_lock}, {len} long, moved by {way}");
                let (run, blend) = waiting_exit(tempo, key_lock, len);
                let touch = blend + 600;
                let off = touch + 9000;
                let run = run.push(touch, off, way);
                let to = off + 20_000;
                let (_, all) = run.play(to, &label);
                let before = all[off as usize - 1];
                assert_eq!((before.state, before.hand), (State::Playing, true), "{label}");
                let last = all[to as usize];
                assert_eq!((last.state, last.position), (State::Paused, len as f64), "{label}");
                let ended = all.iter().position(|s| s.state == State::Paused && s.frame > touch).unwrap() as u64;
                if way > 0.0 {
                    assert_eq!(before.position, len as f64, "{label}");
                    // The hand had it past the end for a long time. What was heard then is the end.
                    assert!(ended < off + 3000, "{label}: paused only at {ended}");
                    let late = run.clone().press(ended + 20, off - 10, Press::Play).play(ended + 30, &label).1;
                    assert_eq!(late[ended as usize + 30].position, len as f64, "{label}");
                } else {
                    // It plays on from the lap that the hand took, to the end.
                    assert!(ended > off + 5000, "{label}: paused already at {ended}");
                    let late = run.clone().press(ended + 20, ended - 100, Press::Play).play(ended + 30, &label).1;
                    let heard = all[ended as usize - 100].position.round();
                    assert_eq!(late[ended as usize + 30].position, heard, "{label}");
                }
            }
        }
    }
}
