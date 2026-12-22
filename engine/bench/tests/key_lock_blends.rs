//! Loop presses long after Loop in, and stops in the middle of a blend of key lock, with the key lock of the app (rules 5,
//! 29, 31, 49, 50, 51 and 54). Nothing may click.

use deck_bench::run::{Blocks, Script, run};
use deck_bench::{measure, tracks};
use deck_core::{Beats, Engine, Frame, Loaded, Press, Track};
use std::f64::consts::PI;
use std::sync::Arc;

const CARD: u32 = 44_100;
const FILES: [u32; 2] = [44_100, 48_000];
const TEMPOS: [f64; 2] = [-0.06, 0.06];
/// The moments in a blend of 10 ms at which the tests press.
const IN_THE_BLEND: [f64; 4] = [1.0, 3.0, 5.0, 8.0];
/// Key lock begins its blend this long after it is switched on (rule 49).
const READY_MS: f64 = 60.0;
const PLAY_MS: f64 = 20.0;
/// The slow start of the track is over here.
const FROM_MS: f64 = 150.0;

fn ms(t: f64) -> u64 {
    (t * f64::from(CARD) / 1000.0).round() as u64
}

/// Low notes that come in and go out slowly, so only the engine can click.
fn low(rate: u32, len_ms: f64) -> Loaded {
    let len = (len_ms * f64::from(rate) / 1000.0) as usize;
    let mut sound: Vec<Frame> = tracks::low_notes(rate, len);
    let volume = |frames: usize, slow_ms: f64| {
        let part = (frames as f64 * 1000.0 / f64::from(rate) / slow_ms).min(1.0);
        (0.5 - 0.5 * (PI * part).cos()) as f32
    };
    for (i, frame) in sound.iter_mut().enumerate() {
        let gain = 0.8 * volume(i, 100.0) * volume(len - i, 40.0);
        *frame = frame.map(|side| side * gain);
    }
    let beats = Beats::steady(127.0, 0.5, rate, len as u64);
    Loaded { track: Track::from_frames(rate, &sound), beats: Arc::new(beats) }
}

/// A deck that plays `track` at `tempo`.
fn playing(track: &Loaded, tempo: f64, key_lock: bool, quantize: bool) -> Script {
    Script::new(0)
        .press(0, Press::Load(track.clone()))
        .press(0, Press::Quantize(quantize))
        .press(0, Press::KeyLock(key_lock))
        .press(0, Press::Tempo(tempo))
        .press(ms(PLAY_MS), Press::Play)
}

/// Keeps every click that is too loud, so that one run shows them all.
struct Clicks {
    worst: f64,
    loud: Vec<String>,
}

impl Clicks {
    fn new() -> Clicks {
        Clicks { worst: f64::NEG_INFINITY, loud: Vec::new() }
    }

    /// Runs `script` until `end` ms. `label` says what was pressed.
    fn listen(&mut self, mut script: Script, end: f64, label: &str) {
        script.frames = ms(end);
        let mut deck = Engine::with_key_lock(CARD, Some(stretch_own::make));
        let sound = run(&mut deck, &script, &Blocks::Same(256)).sound;
        let from = ms(FROM_MS) as usize;
        let click = measure::click(&sound[from..], CARD);
        self.worst = self.worst.max(click.db);
        if click.db.is_nan() || click.db >= -80.0 {
            let at = (from + click.frame) as f64 * 1000.0 / f64::from(CARD);
            self.loud.push(format!("{label}: {:.1} dB at {at:.1} ms", click.db));
        }
    }

    fn check(self) {
        println!("the loudest click: {:.1} dB", self.worst);
        assert!(self.loud.is_empty(), "{} clicks:\n{}", self.loud.len(), self.loud.join("\n"));
    }
}

/// Runs `test` for each file and tempo, all at the same time.
fn each_file_and_tempo(test: impl Fn(&Loaded, f64, &str, &mut Clicks) + Sync) {
    let test = &test;
    let mut all = Clicks::new();
    std::thread::scope(|threads| {
        let mut running = Vec::new();
        for rate in FILES {
            for tempo in TEMPOS {
                running.push(threads.spawn(move || {
                    let mut clicks = Clicks::new();
                    test(&low(rate, 4_000.0), tempo, &format!("{rate} Hz, tempo {tempo}"), &mut clicks);
                    clicks
                }));
            }
        }
        for thread in running {
            let clicks = thread.join().expect("the test ran");
            all.worst = all.worst.max(clicks.worst);
            all.loud.extend(clicks.loud);
        }
    });
    all.check();
}

/// Loop in half a second after the start, and Loop out up to half a beat too early or too late for its beat.
#[test]
fn a_late_loop_out_does_not_click() {
    each_file_and_tempo(|track, tempo, name, clicks| {
        for quantize in [true, false] {
            for step in 0..=36 {
                let out = 1_122.0 + f64::from(step) * 16.5;
                let script = playing(track, tempo, true, quantize)
                    .press(ms(522.0), Press::LoopIn)
                    .press(ms(out), Press::LoopOut);
                clicks.listen(script, out + 1_100.0, &format!("{name}, quantize {quantize}, Loop out at {out} ms"));
            }
        }
    });
}

/// The same loop, and then another press soon after Loop out.
#[test]
fn a_press_after_a_late_loop_out_does_not_click() {
    let second = low(CARD, 1_600.0);
    each_file_and_tempo(|track, tempo, name, clicks| {
        for out in [1_300.0, 1_342.0, 1_420.0, 1_500.0] {
            for gap in [2.0, 9.0, 25.0, 65.0, 130.0] {
                let at = ms(out + gap);
                for (what, press) in [
                    ("Exit", Press::LoopExit),
                    ("Cue", Press::CueDown),
                    ("Pause", Press::Play),
                    ("a new track", Press::Load(second.clone())),
                    ("key lock off", Press::KeyLock(false)),
                ] {
                    let script = playing(track, tempo, true, true)
                        .press(ms(522.0), Press::LoopIn)
                        .press(ms(out), Press::LoopOut)
                        .press(at, press);
                    clicks.listen(
                        script,
                        out + gap + 300.0,
                        &format!("{name}, Loop out at {out} ms, {what} after {gap} ms"),
                    );
                }
            }
        }
    });
}

/// A stop, or a new track, while direct reading and the grain machine blend. Both of them must fall.
#[test]
fn a_stop_in_a_blend_of_key_lock_does_not_click() {
    let second = low(CARD, 1_600.0);
    each_file_and_tempo(|track, tempo, name, clicks| {
        for on in [true, false] {
            let switch = 500.0;
            let blend = if on { switch + READY_MS } else { switch };
            for part in IN_THE_BLEND {
                for (what, press) in
                    [("Pause", Press::Play), ("Cue", Press::CueDown), ("a new track", Press::Load(second.clone()))]
                {
                    let script = playing(track, tempo, !on, false)
                        .press(ms(switch), Press::KeyLock(on))
                        .press(ms(blend + part), press);
                    clicks.listen(script, 800.0, &format!("{name}, key lock {on}, {what} {part} ms into the blend"));
                }
            }
        }
    });
}

/// The same in a loop, where the blend of key lock meets the first jump.
#[test]
fn a_press_in_a_blend_of_key_lock_in_a_loop_does_not_click() {
    let second = low(CARD, 1_600.0);
    each_file_and_tempo(|track, tempo, name, clicks| {
        // The loop of 300 ms was closed at its end, so its second jump is one lap later.
        let jump = 700.0 + 300.0;
        for on in [true, false] {
            for before in [12.0, 6.0, 0.0] {
                let blend = jump - before;
                let switch = if on { blend - READY_MS } else { blend };
                for part in [3.0, 8.0] {
                    for (what, press) in [
                        ("Exit", Press::LoopExit),
                        ("Pause", Press::Play),
                        ("Cue", Press::CueDown),
                        ("a new track", Press::Load(second.clone())),
                    ] {
                        let script = playing(track, tempo, !on, false)
                            .press(ms(400.0), Press::LoopIn)
                            .press(ms(700.0), Press::LoopOut)
                            .press(ms(switch), Press::KeyLock(on))
                            .press(ms(blend + part), press);
                        let label = format!(
                            "{name}, key lock {on}, blend {before} ms before the jump, {what} {part} ms into it"
                        );
                        clicks.listen(script, 1_300.0, &label);
                    }
                }
            }
        }
    });
}

/// The track ends while key lock blends. What key lock plays still falls (rule 54).
#[test]
fn a_track_that_ends_in_a_blend_of_key_lock_does_not_click() {
    let mut clicks = Clicks::new();
    for tempo in TEMPOS {
        let track = low(CARD, 600.0);
        let end = PLAY_MS + 2.0 + 600.0 / (1.0 + tempo);
        for on in [true, false] {
            for part in IN_THE_BLEND {
                let blend = end - part;
                let switch = if on { blend - READY_MS } else { blend };
                let script = playing(&track, tempo, !on, false).press(ms(switch), Press::KeyLock(on));
                let label = format!("tempo {tempo}, key lock {on}, the end {part} ms into the blend");
                clicks.listen(script, end + 150.0, &label);
            }
        }
    }
    clicks.check();
}
