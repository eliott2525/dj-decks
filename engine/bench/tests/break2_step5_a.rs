//! The second attack on step 5, half A: loop sizes, beat jumps and the nudge, with key lock (rules 71 to 86).
mod jump_reference;

use deck_bench::run::{Blocks, Script, run};
use deck_bench::{measure, tracks};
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

/// The row "Beat" again, inside a loop of 1/16: each lap has its kick where the deck counts it. From 1/8 on, that is so.
#[test]
fn a_small_loop_keeps_its_rhythm_with_key_lock() {
    let kicks = Kicks::new(48_000, 48_000, 0.484);
    let mut found = Vec::new();
    for tempo in [0.02, 0.06, -0.06] {
        for size in [0.125, 0.0625] {
            let on = kicks.when(kicks.beats[4] + 480.0, tempo) as u64;
            let script = kicks.playing(on + 72_000, tempo, true).press(on, Press::LoopBeats(size));
            let out = run(&mut *with_key_lock(48_000), &script, &Blocks::Same(64));
            let last = out.blocks.last().unwrap();
            let lap = size * 0.484 * 48_000.0 / (1.0 + tempo);
            // The kick is at the start of the loop.
            let kick = script.frames as f64 - (last.status.position - kicks.beats[4]) / (1.0 + tempo);
            // The stretched sound is there after 120 ms.
            let from = on as usize + 5760;
            let worst = measure::kicks(&out.sound[from..from + 48_000], 48_000, 1.0)
                .iter()
                .filter(|found| found.db > -6.0)
                .map(|found| (found.at + from as f64 - kick) / lap)
                .map(|laps| (laps - laps.round()).abs() * lap / 48.0)
                .fold(0.0, f64::max);
            if worst > 1.0 {
                found.push(format!("tempo {tempo}, a loop of {size}: up to {worst:.2} ms"));
            }
        }
    }
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}
