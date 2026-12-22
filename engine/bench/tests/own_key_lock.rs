//! The whole deck with our own key lock, as the window uses it. How the machine sounds is judged by `stretch_lab`. This
//! file checks that deck and machine fit together: time, pitch, joins, blocks and speed.

use deck_bench::run::{Blocks, Recording, Script, run, slowest};
use deck_bench::{measure, tracks};
use deck_core::{Beats, Deck, Engine, Frame, Loaded, Press, Track, frames_in};
use std::sync::Arc;

const TEMPOS: [f64; 6] = [-0.16, -0.06, -0.01, 0.01, 0.06, 0.16];

fn deck(rate: u32) -> Box<dyn Deck> {
    Box::new(Engine::with_key_lock(rate, Some(stretch_own::make)))
}

/// Plays `sound` from frame 0 at `tempo`, with key lock on.
fn script(file: u32, sound: &[Frame], tempo: f64, frames: u64) -> Script {
    let loaded = Loaded { track: Track::from_frames(file, sound), beats: Arc::new(Beats::default()) };
    Script::new(frames)
        .press(0, Press::Load(loaded))
        .press(0, Press::KeyLock(true))
        .press(0, Press::Tempo(tempo))
        .press(0, Press::Play)
}

fn play(card: u32, script: &Script) -> Recording {
    run(deck(card).as_mut(), script, &Blocks::Same(256))
}

/// The target "Beat": within 1 ms with key lock, from the first kick on, also when file and card differ.
#[test]
fn every_kick_lands_on_the_beat() {
    for (file, card) in [(44_100, 44_100), (48_000, 48_000), (48_000, 44_100)] {
        let gap = f64::from(file) * 0.5;
        let beats: Vec<f64> = (1..12).map(|i| f64::from(i) * gap).collect();
        let sound = tracks::kicks(file, file as usize * 6, &beats);
        for tempo in TEMPOS {
            let step = f64::from(card) / f64::from(file) / (1.0 + tempo);
            let start = frames_in(deck_core::START_MS, card) as f64;
            let last = start + 6.0 * f64::from(file) * step;
            let heard = play(card, &script(file, &sound, tempo, last as u64)).sound;
            let found = measure::kicks(&heard, card, 1.0);
            assert_eq!(found.len(), beats.len(), "{file} on {card} at {tempo}");
            for (kick, beat) in found.iter().zip(&beats) {
                let off = (kick.at - start - beat * step) * 1000.0 / f64::from(card);
                assert!(off.abs() < 1.0, "{file} on {card} at {tempo}: the kick at {beat} is {off:.2} ms off");
            }
        }
    }
}

/// The target "Pitch and speed": within 1 cent, at the pitch of the file.
#[test]
fn a_note_keeps_its_pitch() {
    let rate = 44_100;
    let sound = tracks::note(rate, rate as usize * 4, 440.0, 0.5);
    for tempo in TEMPOS {
        let heard = play(rate, &script(rate, &sound, tempo, u64::from(rate) * 3)).sound;
        let hz = measure::pitch(&heard[rate as usize..], rate).expect("a clear note");
        let cents = 1200.0 * (hz / 440.0).log2();
        assert!(cents.abs() < 1.0, "{cents:.3} cents at {tempo}");
    }
}

/// Rules 50 to 54: over to key lock, back, a move of the tempo and a loop. None of them clicks above -80 dB, and the
/// size of the blocks changes nothing.
#[test]
fn nothing_clicks_and_blocks_change_nothing() {
    let rate = 44_100;
    let ms = |t: u64| t * u64::from(rate) / 1000;
    let mut sound = tracks::low_notes(rate, rate as usize * 6);
    // The file itself must not start in the middle of a note.
    for (i, frame) in sound.iter_mut().take(4410).enumerate() {
        *frame = frame.map(|side| side * (i as f32 / 4410.0).powi(3));
    }
    let script = script(rate, &sound, 0.06, ms(4000))
        .press(ms(600), Press::KeyLock(false))
        .press(ms(900), Press::KeyLock(true))
        .press(ms(1200), Press::Tempo(-0.08))
        .press(ms(1300), Press::Tempo(0.0))
        .press(ms(1600), Press::Tempo(0.03))
        .press(ms(1900), Press::LoopIn)
        .press(ms(2150), Press::LoopOut)
        .press(ms(3000), Press::LoopExit);
    let one = play(rate, &script);
    let from = ms(150) as usize;
    let click = measure::click(&one.sound[from..], rate);
    assert!(click.db < -80.0, "{:.1} dB at {} ms", click.db, (from + click.frame) * 1000 / rate as usize);
    for blocks in [Blocks::Same(64), Blocks::Same(512), Blocks::Cycle(vec![1, 127, 256, 33])] {
        let other = run(deck(rate).as_mut(), &script, &blocks);
        assert!(one.sound == other.sound, "{blocks:?} sounds different");
    }
}

/// The time target: 10% of the deadline for a block of 256. The worst case of key lock: a loop, with the tempo moving and
/// a stop and a start that need a second machine.
#[test]
fn the_slowest_block_keeps_the_time_target() {
    // GitHub's machines are shared, so their times mean nothing. The target is for the release build.
    if std::env::var_os("CI").is_some() || cfg!(debug_assertions) {
        return;
    }
    for (file, card) in [(44_100, 44_100), (96_000, 44_100), (96_000, 48_000)] {
        let ms = |t: u64| t * u64::from(card) / 1000;
        let sound = tracks::low_notes(file, file as usize * 4);
        let mut script = script(file, &sound, 0.16, ms(2500))
            .press(ms(500), Press::LoopIn)
            .press(ms(700), Press::LoopOut)
            .press(ms(1500), Press::Tempo(-0.16))
            .press(ms(1700), Press::Tempo(0.16));
        for i in 0..8 {
            script = script.press(ms(2000) + i * 20, Press::Play);
        }
        let worst = slowest(&|| deck(card), &script, 256, card, 9);
        println!("{file} on {card}: {:.1}% in block {}", worst.share * 100.0, worst.block);
        assert!(worst.share < 0.10, "{file} on {card}: {:.1}% in block {}", worst.share * 100.0, worst.block);
    }
}
