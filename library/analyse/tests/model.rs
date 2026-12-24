//! Rule A6 and A9 with the real AI model. They need its file: `DECKS_MODEL=/place/of/beat_this.onnx cargo test ...`.

mod common;

use common::{job, music, put, wav};
use decks_analyse::{Analyser, Answer, News, beats, run};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn model() -> Option<Box<dyn Analyser>> {
    let Some(file) = std::env::var_os("DECKS_MODEL") else {
        println!("Skipped: DECKS_MODEL doesn't say where the AI model is.");
        return None;
    };
    Some(beats(Some(file.as_ref()), 2).unwrap())
}

#[test]
fn the_model_finds_the_first_beat_of_the_bar() {
    let Some(beats) = model() else { return };
    let folder = common::folder("model");
    let file = put(&folder, "music.wav", &wav(44_100, &music(44_100, 60.0, 124.0, 0.7), &[], &[]));
    let mut answers = Vec::new();
    let mut tell = |news| {
        if let News::Answer(_, _, answer) = news {
            answers.push(answer.unwrap());
        }
        Ok::<_, ()>(())
    };
    run(&[job(&file, 1)], &[&*beats], 1, &AtomicBool::new(false), &mut tell).unwrap();
    let [Answer::Grid { grid: Some(grid), beats_doubt, bar_doubt }] = answers[..] else { panic!("{answers:?}") };
    println!("{answers:?}");
    assert!((grid.bpm - 124.0).abs() < 0.02 && grid.bar && !beats_doubt && !bar_doubt);
    let bar = 4.0 * 60.0 / 124.0;
    let off = (grid.first - 0.7).rem_euclid(bar);
    assert!(off.min(bar - off) < 0.02, "{off}");
    assert!(beats.version() > decks_analyse::beats(None, 1).unwrap().version());
}

/// It takes at most a few seconds, also in the middle of the model.
#[test]
fn the_model_stops_soon() {
    let Some(beats) = model() else { return };
    let folder = common::folder("model stop");
    let file = put(&folder, "music.wav", &wav(44_100, &music(44_100, 400.0, 124.0, 0.7), &[], &[]));
    let stop = AtomicBool::new(false);
    let mut news = Vec::new();
    let time = std::thread::scope(|scope| {
        let stopper = scope.spawn(|| {
            std::thread::sleep(Duration::from_secs(3));
            stop.store(true, Ordering::Relaxed);
            Instant::now()
        });
        let mut tell = |new| {
            news.push(new);
            Ok::<_, ()>(())
        };
        run(&[job(&file, 1)], &[&*beats], 1, &stop, &mut tell).unwrap();
        Instant::now() - stopper.join().unwrap()
    });
    println!("It stopped after {time:?}.");
    assert!(matches!(news[..], [News::Begun(_), News::Unpacked(..), News::Ended(_, false)]), "{news:?}");
    assert!(time < Duration::from_secs(3), "{time:?}");
}
