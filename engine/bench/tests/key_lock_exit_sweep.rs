//! Exit pressed all around the jump of a loop (rules 29 and 51), with the key lock of the app and without it: the kick at
//! the jump must stay on the beat, and as loud. `key_lock_presses.rs` listens for clicks at the same presses.

use deck_bench::run::{Blocks, Script, run};
use deck_bench::tracks;
use deck_core::{Beats, Engine, Frame, Loaded, Press, Track};
use std::sync::Arc;

/// The loop, in seconds: one beat at 125 BPM.
const START: f64 = 0.48;
const END: f64 = 0.96;
/// Between two presses, in ms.
const STEP: usize = 3;
/// The power of the 90 ms around a whole kick, on both sides together.
const KICK: f64 = 0.1;

struct Deck {
    rate: u32,
    tempo: f64,
    track: Arc<Track>,
    beats: Arc<Beats>,
}

impl Deck {
    /// A track with a kick at each of `places`, in seconds.
    fn new(rate: u32, tempo: f64, places: &[f64]) -> Deck {
        let frames = |places: &[f64]| places.iter().map(|place| place * f64::from(rate)).collect::<Vec<_>>();
        let track = Track::from_frames(rate, &tracks::kicks(rate, rate as usize * 2, &frames(places)));
        Deck { rate, tempo, track, beats: Arc::new(Beats::new(frames(&[START, END]))) }
    }

    fn at(&self, ms: f64) -> u64 {
        (ms * f64::from(self.rate) / 1000.0).round() as u64
    }

    /// When the loop jumps, in ms.
    fn jump(&self) -> f64 {
        2.0 + 1000.0 * END / (1.0 + self.tempo)
    }

    /// The sound from 10 ms before the jump to 80 ms after it, with an Exit `after` ms after the jump. What was heard at
    /// the press is `late` ms older.
    fn play(&self, key_lock: bool, after: f64, late: f64) -> Vec<Frame> {
        let (exit, start) = (self.jump() + after, 2.0 + 1000.0 * START / (1.0 + self.tempo));
        let script = Script::new(self.at(self.jump() + 80.0))
            .press(0, Press::Load(Loaded { track: self.track.clone(), beats: self.beats.clone() }))
            .press(0, Press::KeyLock(key_lock))
            .press(0, Press::Quantize(true))
            .press(0, Press::Tempo(self.tempo))
            .press(0, Press::Play)
            .press(self.at(start), Press::LoopIn)
            .press(self.at(self.jump() - 150.0), Press::LoopOut)
            .press_heard(self.at(exit), self.at(exit - late), Press::LoopExit);
        let mut deck = Engine::with_key_lock(self.rate, Some(stretch_own::make));
        run(&mut deck, &script, &Blocks::Same(256)).sound.split_off(self.at(self.jump() - 10.0) as usize)
    }

    /// How many ms after the jump a sound of [`Deck::play`] has its kick: where 5 ms of it look most like the beginning of a
    /// kick, which is what one hears as the beat. It looks 3 ms either way, because a later wave of the same kick can look
    /// alike too.
    fn late(&self, sound: &[Frame]) -> f64 {
        let kick = tracks::kicks(self.rate, self.at(5.0) as usize, &[0.0]);
        let alike = |from: usize| {
            let (mut both, mut all) = (0.0, 1e-12);
            for (heard, wanted) in sound[from..].iter().zip(&kick) {
                both += f64::from(heard[0] * wanted[0] + heard[1] * wanted[1]);
                all += f64::from(heard[0] * heard[0] + heard[1] * heard[1]);
            }
            both / all.sqrt()
        };
        let best = (self.at(7.0) as usize..self.at(13.0) as usize).max_by(|&a, &b| alike(a).total_cmp(&alike(b)));
        best.unwrap_or(0) as f64 * 1000.0 / f64::from(self.rate) - 10.0
    }
}

/// In dB. What is more than 20 dB below a kick counts as nothing: a jump that an Exit cancels can leave so little of one.
fn level(sound: &[Frame]) -> f64 {
    let sum: f64 = sound.iter().flatten().map(|side| f64::from(*side).powi(2)).sum();
    10.0 * (sum / sound.len() as f64 + KICK / 100.0).log10()
}

/// The latest kick in ms, and the biggest difference in level in dB, each with its press.
fn sweep(rate: u32, tempo: f64) -> [(f64, String); 2] {
    // A kick at both places, only after the loop, and only at its start. The last two lose a part of their kick, by rule
    // 29, but with key lock not more than without it.
    let drums = [vec![START, END], vec![END], vec![START]].map(|places| Deck::new(rate, tempo, &places));
    let mut worst = [(0.0, String::new()), (0.0, String::new())];
    for after in (-60..=30).step_by(STEP) {
        for late in [0.0, 12.0] {
            for (i, deck) in drums.iter().enumerate() {
                let [with, without] = [true, false].map(|on| deck.play(on, f64::from(after), late));
                let off = if i == 0 { deck.late(&with) } else { 0.0 };
                for (worst, new) in worst.iter_mut().zip([off, level(&with) - level(&without)]) {
                    if new.abs() > worst.0 {
                        *worst = (new.abs(), format!("{new:.2}, drums {i}, Exit at {after} ms, heard {late} before"));
                    }
                }
            }
        }
    }
    worst
}

#[test]
fn an_exit_around_the_jump_leaves_the_kick_on_the_beat() {
    let cases = [(44_100, -0.08), (44_100, 0.16), (96_000, 0.08)];
    let found: Vec<_> = std::thread::scope(|threads| {
        let jobs = cases.map(|(rate, tempo)| threads.spawn(move || (rate, tempo, sweep(rate, tempo))));
        jobs.into_iter().map(|job| job.join().expect("the sweep stopped")).collect()
    });
    for (rate, tempo, [ms, db]) in &found {
        println!("card {rate}, tempo {tempo}: ms {}; dB {}", ms.1, db.1);
    }
    for (rate, tempo, [ms, db]) in found {
        assert!(ms.0 < 1.0, "card {rate}, tempo {tempo}, ms: {}", ms.1);
        assert!(db.0 < 1.5, "card {rate}, tempo {tempo}, dB: {}", db.1);
    }
}
