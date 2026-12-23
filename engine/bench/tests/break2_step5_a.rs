//! The second attack on step 5, half A: loop sizes, beat jumps and the nudge, with key lock (rules 71 to 86).
mod jump_reference;

use deck_bench::run::{Blocks, Script, run};
use deck_bench::tracks;
use deck_core::{Beats, Press, Track};
use jump_reference::tools::*;
use std::sync::Arc;

/// Kicks with equal gaps, and nothing between them.
struct Kicks {
    file: u32,
    card: u32,
    beats: Vec<f64>,
    track: Arc<Track>,
}

impl Kicks {
    fn new(file: u32, card: u32, gap: f64) -> Kicks {
        let beats: Vec<f64> = (0..14).map(|i| (0.0503 + gap * f64::from(i)) * f64::from(file)).collect();
        let frames = ((gap * 14.0 + 0.1) * f64::from(file)) as usize;
        let track = Track::from_frames(file, &tracks::kicks(file, frames, &beats));
        Kicks { file, card, beats, track }
    }

    fn playing(&self, frames: u64, tempo: f64, key_lock: bool) -> Script {
        Script::new(frames)
            .press(0, load_track(self.track.clone(), Beats::new(self.beats.iter().copied())))
            .press(0, Press::KeyLock(key_lock))
            .press(0, Press::Tempo(tempo))
            .press(0, Press::Quantize(true))
            .press(0, Press::Play)
    }

    /// The output frame at which a deck that just plays comes to `place`.
    fn when(&self, place: f64, tempo: f64) -> f64 {
        let step = (1.0 + tempo) * f64::from(self.file) / f64::from(self.card);
        f64::from(self.card) * 0.002 + place / step
    }

    /// How late the first kick after an Exit is with key lock, against the same script without it, in milliseconds. The
    /// loop of `size` beats begins at the output frame `on`, in the silence before a kick. Without key lock, each kick is
    /// exactly in time.
    fn late_after_exit(&self, tempo: f64, size: f64, on: u64, exit: u64) -> f64 {
        let kick = |key_lock| {
            let script = self
                .playing(exit + u64::from(self.card) / 5, tempo, key_lock)
                .press(on, Press::LoopBeats(size))
                .press(exit, Press::LoopExit);
            let sound = run(&mut *with_key_lock(self.card), &script, &Blocks::Same(64)).sound;
            sound[on as usize..].iter().position(|frame| frame[0].abs() > 0.1).map_or(f64::INFINITY, |at| at as f64)
        };
        (kick(true) - kick(false)) * 1000.0 / f64::from(self.card)
    }
}

/// The row "Beat": 1 ms with key lock. Here the Exit comes 20 to 70 ms after a small loop has begun, so the machine that got
/// ready begins again. The natural sound goes on meanwhile, and it was only on its line where the blend into the loop ended.
#[test]
fn the_kick_after_a_quick_exit_is_in_time_with_key_lock() {
    let mut found = Vec::new();
    for (file, card, gap) in [(48_000, 48_000, 0.484), (44_100, 44_100, 0.484), (44_100, 96_000, 0.3448)] {
        let kicks = Kicks::new(file, card, gap);
        for tempo in [0.03, 0.06, -0.06, 0.16, -0.16] {
            for size in [0.0625, 0.03125] {
                let on = kicks.when(kicks.beats[5] - 0.1 * gap * f64::from(file), tempo) as u64;
                for after in [20, 30, 40, 50, 60, 70] {
                    let late = kicks.late_after_exit(tempo, size, on, on + after * u64::from(card) / 1000);
                    if late.abs() > 1.0 {
                        found.push(format!(
                            "{file} on {card} Hz, tempo {tempo}, loop of {size}, Exit after {after} ms: {late:.2} ms"
                        ));
                    }
                }
            }
        }
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

/// The output frames at which the sound gets loud again, to an eighth of a millisecond: 1 ms that is at least half as loud as
/// the loudest ones, after one that is five times softer than those. Only the changes from frame to frame count, so the click
/// of the kick does. `measure::kicks` isn't made for laps shorter than 80 ms.
fn attacks(sound: &[[f32; 2]], card: u32) -> Vec<f64> {
    let (wide, step) = (card as usize / 1000, card as usize / 8000);
    let changes: Vec<f64> = sound.windows(2).map(|two| f64::from(two[1][0] - two[0][0]).powi(2)).collect();
    let loud: Vec<f64> = changes.windows(wide).step_by(step).map(|ms| ms.iter().sum::<f64>().sqrt()).collect();
    let mut sorted = loud.clone();
    sorted.sort_by(f64::total_cmp);
    let top = sorted[sorted.len() * 995 / 1000];
    let (mut soft, mut found) = (true, Vec::<usize>::new());
    for (i, now) in loud.iter().enumerate() {
        // The end of a kick trembles, so nothing counts for 35 ms after an attack.
        if soft && *now > 0.5 * top && found.last().is_none_or(|last| i > last + 280) {
            found.push(i);
        }
        soft = *now < 0.2 * top || soft && *now <= 0.5 * top;
    }
    found.into_iter().map(|i| (i * step) as f64).collect()
}

/// The row "Beat" again, inside small loops, and the known limit of rule 51. Laps of 50 ms and more keep the rhythm: each kick
/// comes where the deck without key lock plays it, also when the loop was halved from a longer one. Shorter laps don't, but
/// after them the rhythm is there again, from the next kick on.
#[test]
fn a_small_loop_keeps_its_rhythm_with_key_lock() {
    let mut found = Vec::new();
    for (file, card, gap) in [(48_000, 48_000, 0.484), (44_100, 44_100, 0.42), (44_100, 96_000, 0.4)] {
        let kicks = Kicks::new(file, card, gap);
        let ms = |ms: f64| (ms * f64::from(card) / 1000.0) as u64;
        for tempo in [0.02, 0.06, 0.16, -0.06, -0.16] {
            // The kick is at the start of the loop, or in it.
            for early in [0.0, 0.0625] {
                let on = kicks.when(kicks.beats[4] - early * gap * f64::from(file), tempo) as u64 + ms(5.0);
                let then = on + ms(150.0);
                for (name, presses) in [
                    ("1/8", vec![(on, Press::LoopBeats(0.125))]),
                    ("1/4", vec![(on, Press::LoopBeats(0.25))]),
                    ("1/4 halved", vec![(on, Press::LoopBeats(0.25)), (then, Press::LoopHalve)]),
                    ("1/16 doubled", vec![(on, Press::LoopBeats(0.0625)), (then, Press::LoopDouble)]),
                    ("1/16 to 1/2", vec![(on, Press::LoopBeats(0.0625)), (then, Press::LoopBeats(0.5))]),
                    ("1/16 and Exit", vec![(on, Press::LoopBeats(0.0625)), (then, Press::LoopExit)]),
                    ("1/32 and Exit", vec![(on, Press::LoopBeats(0.03125)), (then, Press::LoopExit)]),
                ] {
                    // From the last press on, and a blend later.
                    let from = presses.last().map_or(on, |last| last.0) + ms(10.0);
                    let sound = |key_lock| {
                        let mut script = kicks.playing(from + ms(1300.0), tempo, key_lock);
                        for (at, press) in presses.clone() {
                            script = script.press(at, press);
                        }
                        attacks(
                            &run(&mut *with_key_lock(card), &script, &Blocks::Same(64)).sound[from as usize..],
                            card,
                        )
                    };
                    let (locked, wanted) = (sound(true), sound(false));
                    assert!(!wanted.is_empty(), "{name}: there is nothing to hear");
                    let worst = wanted
                        .iter()
                        .map(|at| locked.iter().map(|got| (got - at).abs()).fold(f64::INFINITY, f64::min))
                        .fold(0.0, f64::max);
                    let worst = worst * 1000.0 / f64::from(card);
                    if worst > 1.0 {
                        found.push(format!(
                            "{card} Hz, a beat of {gap} s, tempo {tempo}, {name}, {early} before the kick: {worst:.2} ms"
                        ));
                    }
                }
            }
        }
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}
