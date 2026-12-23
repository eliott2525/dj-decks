//! Finds the beats of many tracks, and prints how far off the answers are:
//!
//!   cargo run --release -p bar-finder --example exam -- random 0 100
//!   cargo run --release -p bar-finder --example exam -- music FOLDER --model beat_this_small.onnx --keep heard
//!
//! `random` is made-up dance music at a steady tempo. `live` is made-up people who play without a click, where the
//! right answer is that there is no steady tempo. Their two numbers are the first seed and the one after the last. Each
//! seed is another track. `music` prints the answers for the files in a folder. With `--model`, the AI model helps.
//! `--keep` is a folder for what it heard, so that a second exam doesn't have to listen again. `--threads` is how many
//! tracks at once.

#[path = "../../beat-finder/tests/made_up/mod.rs"]
mod made_up;

use bar_finder::Model;
use beat_finder::{Bar, Found, Heard, find_with};
use deck_core::Track;
use made_up::{MadeUp, Recipe, make};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// One question of the exam.
enum Task {
    Random(u64),
    Live(u64),
    Music(PathBuf),
}

/// How good an answer is.
#[derive(Clone, Copy, PartialEq)]
enum Grade {
    Right,
    /// Less than 10 ms off.
    Late,
    Wrong,
    Nothing,
}

struct Answer {
    grade: Option<Grade>,
    found: Option<Found>,
    /// Whether the grid starts on the first beat of a bar.
    first: bool,
    seconds: f64,
    text: String,
}

fn main() {
    let mut words = Vec::new();
    let (mut model, mut keep, mut threads) = (None, None, 4);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => model = args.next(),
            "--keep" => keep = args.next().map(PathBuf::from),
            "--threads" => threads = args.next().and_then(|n| n.parse().ok()).unwrap_or(4),
            _ => words.push(arg),
        }
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let seeds = |from: &str, to: &str| from.parse::<u64>().ok().zip(to.parse::<u64>().ok()).map(|(a, b)| a..b);
    let tasks: Vec<Task> = match words[..] {
        ["random", from, to] => seeds(from, to).into_iter().flatten().map(Task::Random).collect(),
        ["live", from, to] => seeds(from, to).into_iter().flatten().map(Task::Live).collect(),
        ["music", folder] => {
            let entries = std::fs::read_dir(folder).expect("the folder can't be read");
            let mut files: Vec<PathBuf> =
                entries.filter_map(|e| Some(e.ok()?.path())).filter(|p| p.is_file()).collect();
            files.sort();
            files.into_iter().map(Task::Music).collect()
        }
        _ => {
            eprintln!("Say random or live and two numbers, or music and a folder.");
            std::process::exit(1);
        }
    };
    let model = model.map(|file| Model::open(Path::new(&file)).expect("the model can't be read"));
    if let Some(folder) = &keep {
        std::fs::create_dir_all(folder).expect("the folder can't be made");
    }

    let next = AtomicUsize::new(0);
    let answers = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(task) = tasks.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Some(answer) = one(task, model.as_ref(), keep.as_deref()) {
                        println!("{}", line(&answer));
                        answers.lock().unwrap().push(answer);
                    }
                }
            });
        }
    });
    sum_up(&answers.into_inner().unwrap());
}

fn one(task: &Task, model: Option<&Model>, keep: Option<&Path>) -> Option<Answer> {
    let (name, recipe) = match task {
        Task::Random(seed) => (format!("random-{seed}"), Some(Recipe::random(*seed))),
        Task::Live(seed) => (format!("live-{seed}"), Some(Recipe::live(*seed))),
        Task::Music(file) => (file.file_name()?.to_string_lossy().into_owned(), None),
    };
    let made = recipe.as_ref().map(make);
    let track = match (&made, task) {
        (Some(made), _) => Arc::clone(&made.track),
        (None, Task::Music(file)) => deck_decode::open(file).ok()?.wait().0,
        _ => return None,
    };
    let start = Instant::now();
    let heard = hear(&track, model, keep.map(|folder| folder.join(format!("{name}.heard"))));
    let found = find_with(&track, heard.as_ref());
    let seconds = start.elapsed().as_secs_f64();
    let mut answer = Answer { grade: None, found, first: false, seconds, text: name };
    if let (Some(made), Some(recipe)) = (made, recipe) {
        answer.text += &format!(" ({:?} at {:.3}, attack {} ms)", recipe.style, recipe.bpm, recipe.attack_ms);
        judge(&mut answer, &made, &recipe);
    }
    Some(answer)
}

/// What the model hears, from the folder if it is already there.
fn hear(track: &Track, model: Option<&Model>, file: Option<PathBuf>) -> Option<Heard> {
    if let Some(bytes) = file.as_ref().and_then(|file| std::fs::read(file).ok()) {
        let all: Vec<f32> = bytes.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let (beat, first) = all.split_at(all.len() / 2);
        return Some(Heard { rate: bar_finder::PER_SECOND, beat: beat.into(), first: first.into() });
    }
    let heard = model?.listen(track, &AtomicBool::new(false)).expect("the model can't listen")?;
    if let Some(file) = file {
        let bytes: Vec<u8> = heard.beat.iter().chain(&heard.first).flat_map(|x| x.to_le_bytes()).collect();
        std::fs::write(file, bytes).expect("what was heard can't be saved");
    }
    Some(heard)
}

fn judge(answer: &mut Answer, made: &MadeUp, recipe: &Recipe) {
    let Some(found) = answer.found else {
        answer.grade = Some(Grade::Nothing);
        return;
    };
    let off = |time: f64| {
        let gap = 60.0 / found.bpm;
        let beat = ((time - found.first) / gap).round();
        (found.first + beat * gap - time) * 1000.0
    };
    // The kicks and snares on a beat, and the very last beat of the track.
    let all = made.hit.iter().chain(made.beats.last()).map(|t| off(*t));
    let worst = all.fold(0.0_f64, |a, b| if b.abs() > a.abs() { b } else { a });
    answer.text += &format!(", worst {worst:.1} ms");
    answer.grade = Some(match worst.abs() {
        x if x < 5.0 => Grade::Right,
        x if x < 10.0 => Grade::Late,
        _ => Grade::Wrong,
    });
    let beat = ((found.first - recipe.first) * recipe.bpm / 60.0).round() as i64;
    answer.first = beat.rem_euclid(4) == 0;
}

fn line(answer: &Answer) -> String {
    let found = answer.found.map_or("no steady tempo".into(), |f| {
        format!("{:.4} BPM, a beat at {:.4} s, sure {:.2}, bar {:?}", f.bpm, f.first, f.sure, f.bar)
    });
    let first = if answer.grade.is_some() && !answer.first { " (not the first beat)" } else { "" };
    format!("{}: {found}{first}, in {:.2} s", answer.text, answer.seconds)
}

fn sum_up(answers: &[Answer]) {
    let count = |test: &dyn Fn(&Answer) -> bool| answers.iter().filter(|a| test(a)).count();
    let is = |a: &Answer, grade: Grade| a.grade == Some(grade);
    let sure = |a: &Answer| a.found.is_some_and(|f| f.sure >= 0.8);
    println!(
        "SUM {} tracks: {} right ({} sure), {} late, {} wrong and sure, {} wrong and not sure, {} no tempo",
        answers.len(),
        count(&|a| is(a, Grade::Right)),
        count(&|a| is(a, Grade::Right) && sure(a)),
        count(&|a| is(a, Grade::Late)),
        count(&|a| is(a, Grade::Wrong) && sure(a)),
        count(&|a| is(a, Grade::Wrong) && !sure(a)),
        count(&|a| a.found.is_none()),
    );
    let good = |a: &Answer| is(a, Grade::Right) || is(a, Grade::Late);
    let bar = |a: &Answer, bar: Bar| good(a) && a.found.is_some_and(|f| f.bar == bar);
    println!(
        "SUM first beat, with a good grid: sure {} right {} wrong, not sure {} right {} wrong, {} other",
        count(&|a| bar(a, Bar::Sure) && a.first),
        count(&|a| bar(a, Bar::Sure) && !a.first),
        count(&|a| bar(a, Bar::Unsure) && a.first),
        count(&|a| bar(a, Bar::Unsure) && !a.first),
        count(&|a| good(a) && !bar(a, Bar::Sure) && !bar(a, Bar::Unsure)),
    );
    println!("SUM the slowest took {:.2} s", answers.iter().map(|a| a.seconds).fold(0.0, f64::max));
}
