//! Finds the beats of many tracks, and prints how far off the answers are:
//!
//!   cargo run --release -p bar-finder --example exam -- random 0 100
//!   cargo run --release -p bar-finder --example exam -- hard tuning 0 20 --kind PluckedBass --table before.tsv
//!   cargo run --release -p bar-finder --example exam -- files FOLDER --model beat_this.onnx --keep heard
//!   cargo run --release -p bar-finder --example exam -- compare before.tsv after.tsv
//!
//! `random` is made-up dance music at a steady tempo. `live` is made-up people who play without a click, where the
//! right answer is that there is no steady tempo. `hard` is made-up music that is difficult on purpose, of each kind or
//! of one `--kind`. It is `tuning` or `held-out`: whoever changes the finder never looks at the second one. The two
//! numbers are the first seed and the one after the last. Each seed is another track.
//!
//! `files` takes the sound files in a folder. What is known about `Song.wav` is in `Song.wav.truth.txt` next to it.
//! Without that file, the answer is only printed.
//!
//! With `--model`, the AI model helps. `--keep` is a folder for what it heard, so that a second exam doesn't have to
//! listen again. `--listen` only fills that folder. `--threads` is how many tracks at once. `--table` writes one line
//! for each track, and `compare` shows what changed between two such tables.

#[path = "../../beat-finder/tests/hard/mod.rs"]
mod hard;
#[path = "../../beat-finder/tests/made_up/mod.rs"]
mod made_up;
#[path = "../../beat-finder/tests/truth/mod.rs"]
mod truth;

use bar_finder::Model;
use beat_finder::{Found, Heard, find_with};
use deck_core::Track;
use hard::{Kind, Split};
use made_up::{MadeUp, Recipe};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use truth::{Fault, First, Grade, Truth, Verdict};

/// One question of the exam.
enum Task {
    Random(u64),
    Live(u64),
    Hard(Kind, Split, u64),
    File(PathBuf),
}

struct Answer {
    group: String,
    name: String,
    about: String,
    found: Option<Found>,
    /// Without a truth, nobody can judge.
    verdict: Option<Verdict>,
    seconds: f64,
}

#[derive(Default)]
struct Options {
    model: Option<Model>,
    keep: Option<PathBuf>,
    listen: bool,
}

fn main() {
    let mut words = Vec::new();
    let (mut options, mut threads, mut kind, mut table) = (Options::default(), 4, None, None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => {
                let file = args.next().expect("--model needs a file");
                options.model = Some(Model::open(Path::new(&file)).expect("the model can't be read"));
            }
            "--keep" => options.keep = args.next().map(PathBuf::from),
            "--listen" => options.listen = true,
            "--threads" => threads = args.next().and_then(|n| n.parse().ok()).unwrap_or(4),
            "--kind" => kind = args.next(),
            "--table" => table = args.next(),
            _ => words.push(arg),
        }
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    if let ["compare", before, after] = words[..] {
        return compare(before, after);
    }
    let tasks = tasks(&words, kind.as_deref()).unwrap_or_else(|| {
        eprintln!("Say random, live, hard tuning or hard held-out and two numbers, or files and a folder.");
        std::process::exit(1);
    });
    if let Some(folder) = &options.keep {
        std::fs::create_dir_all(folder).expect("the folder can't be made");
    }

    let next = AtomicUsize::new(0);
    let answers = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(task) = tasks.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Some(answer) = one(task, &options) {
                        println!("{}", line(&answer));
                        answers.lock().unwrap().push(answer);
                    }
                }
            });
        }
    });
    let mut answers = answers.into_inner().unwrap();
    answers.sort_by(|a, b| (&a.group, &a.name).cmp(&(&b.group, &b.name)));
    if let Some(file) = table {
        let lines: String = answers.iter().map(row).collect();
        std::fs::write(file, lines).expect("the table can't be written");
    }
    sum_up(&answers);
}

fn tasks(words: &[&str], kind: Option<&str>) -> Option<Vec<Task>> {
    let seeds = |from: &str, to: &str| Some(from.parse::<u64>().ok()?..to.parse::<u64>().ok()?);
    Some(match *words {
        ["random", from, to] => seeds(from, to)?.map(Task::Random).collect(),
        ["live", from, to] => seeds(from, to)?.map(Task::Live).collect(),
        ["hard", split, from, to] => {
            let split = match split {
                "tuning" => Split::Tuning,
                "held-out" => Split::HeldOut,
                _ => return None,
            };
            let kinds: Vec<Kind> =
                Kind::ALL.into_iter().filter(|k| kind.is_none_or(|name| format!("{k:?}") == name)).collect();
            let seeds = seeds(from, to)?;
            seeds
                .flat_map(|seed| kinds.iter().map(move |kind| Task::Hard(*kind, split, seed)).collect::<Vec<_>>())
                .collect()
        }
        ["files", folder] => {
            let entries = std::fs::read_dir(folder).expect("the folder can't be read");
            let mut files: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
            files.retain(|p| p.is_file() && p.extension().is_none_or(|e| e != "txt"));
            files.sort();
            files.into_iter().map(Task::File).collect()
        }
        _ => return None,
    })
}

fn one(task: &Task, options: &Options) -> Option<Answer> {
    let made = |recipe: &Recipe| {
        let MadeUp { track, beats, hit } = made_up::make(recipe);
        let steady = (recipe.wander == 0.0 && recipe.human_ms == 0.0).then_some(recipe.bpm);
        let bars = beats.iter().copied().step_by(4).collect();
        let about = format!("{:?} at {:.3}, attack {} ms", recipe.style, recipe.bpm, recipe.attack_ms);
        (track, Some(Truth { steady, beats, exact: 0.0, kicks: hit, bars }), about)
    };
    let (group, name, (track, truth, about)) = match task {
        Task::Random(seed) => ("random".into(), format!("random-{seed}"), made(&Recipe::random(*seed))),
        Task::Live(seed) => ("live".into(), format!("live-{seed}"), made(&Recipe::live(*seed))),
        Task::Hard(kind, split, seed) => {
            let hard = hard::make(*kind, *split, *seed);
            let split = if *split == Split::Tuning { "tuning" } else { "held" };
            (format!("{kind:?}"), format!("{split}-{kind:?}-{seed}"), (hard.track, Some(hard.truth), hard.about))
        }
        Task::File(file) => {
            let name = file.file_name()?.to_string_lossy().into_owned();
            let truth = std::fs::read_to_string(format!("{}.truth.txt", file.display())).ok();
            let truth = truth.map(|text| Truth::parse(&text).unwrap_or_else(|err| panic!("{name}: {err}")));
            let track = deck_decode::open(file).ok()?.wait().0;
            ("files".into(), name, (track, truth, String::new()))
        }
    };
    let start = Instant::now();
    let heard = hear(&track, options, &name);
    let found = if options.listen { None } else { find_with(&track, heard.as_ref()) };
    let seconds = start.elapsed().as_secs_f64();
    let verdict = truth.filter(|_| !options.listen).map(|truth| truth.judge(found.as_ref()));
    Some(Answer { group, name, about, found, verdict, seconds })
}

/// What the model hears, from the folder if it is already there.
fn hear(track: &Arc<Track>, options: &Options, name: &str) -> Option<Heard> {
    let file = options.keep.as_ref().map(|folder| folder.join(format!("{name}.heard")));
    if let Some(bytes) = file.as_ref().and_then(|file| std::fs::read(file).ok()) {
        let all: Vec<f32> = bytes.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let (beat, first) = all.split_at(all.len() / 2);
        return Some(Heard { rate: bar_finder::PER_SECOND, beat: beat.into(), first: first.into() });
    }
    let heard = options.model.as_ref()?.listen(track, &AtomicBool::new(false)).expect("the model can't listen")?;
    if let Some(file) = file {
        let bytes: Vec<u8> = heard.beat.iter().chain(&heard.first).flat_map(|x| x.to_le_bytes()).collect();
        std::fs::write(file, bytes).expect("what was heard can't be saved");
    }
    Some(heard)
}

fn line(answer: &Answer) -> String {
    let found = answer.found.map_or("no steady tempo".into(), |f| {
        format!("{:.4} BPM, a beat at {:.4} s, sure {:.2}, bar {:?}", f.bpm, f.first, f.sure, f.bar)
    });
    let verdict = answer
        .verdict
        .map_or(String::new(), |v| format!(" -> {:?} by {:.1} ms, first beat {:?}", v.grade, v.off_ms, v.first));
    format!("{} ({}): {found}{verdict}, in {:.2} s", answer.name, answer.about, answer.seconds)
}

/// One line of the table: group, name, grade, sure, distance in ms, first beat, tempo, how sure, seconds, about.
fn row(answer: &Answer) -> String {
    let (grade, sure, off, first) = answer.verdict.map_or(("?".into(), false, f64::NAN, "?".into()), |v| {
        (format!("{:?}", v.grade), v.sure, v.off_ms, format!("{:?}", v.first))
    });
    let (bpm, number) = answer.found.map_or((f64::NAN, f64::NAN), |f| (f.bpm, f.sure));
    format!(
        "{}\t{}\t{grade}\t{}\t{off:.1}\t{first}\t{bpm:.4}\t{number:.3}\t{:.3}\t{}\n",
        answer.group,
        answer.name,
        if sure { "sure" } else { "doubt" },
        answer.seconds,
        answer.about
    )
}

fn sum_up(answers: &[Answer]) {
    let mut groups: BTreeMap<&str, Vec<&Answer>> = BTreeMap::new();
    for answer in answers {
        groups.entry(&answer.group).or_default().push(answer);
    }
    println!("SUM wrong and sure is the worst column. \"half\" counts grids halfway between the beats, sure or not.");
    println!(
        "SUM {:<12} {:>6} | {:>5} {:>5} {:>4} {:>5} {:>7} | {:>10} {:>11} {:>5} {:>5} | first beat: sure right/wrong, doubt right/wrong, silent",
        "group", "tracks", "right", "+sure", "late", "tempo", "refused", "wrong+sure", "wrong+doubt", "half", "none"
    );
    let all: Vec<&Answer> = answers.iter().collect();
    for (name, list) in groups.iter().map(|(name, list)| (*name, list)).chain([("all", &all)]) {
        let count = |test: &dyn Fn(Verdict) -> bool| list.iter().filter_map(|a| a.verdict).filter(|v| test(*v)).count();
        let wrong = |v: Verdict| matches!(v.grade, Grade::Wrong(_));
        let first = |first: First| count(&|v| matches!(v.grade, Grade::Right | Grade::Late) && v.first == first);
        println!(
            "SUM {name:<12} {:>6} | {:>5} {:>5} {:>4} {:>5} {:>7} | {:>10} {:>11} {:>5} {:>5} | {} / {}, {} / {}, {}",
            list.len(),
            count(&|v| v.grade == Grade::Right),
            count(&|v| v.grade == Grade::Right && v.sure),
            count(&|v| v.grade == Grade::Late),
            count(&|v| v.grade == Grade::TempoOnly),
            count(&|v| v.grade == Grade::Refused),
            count(&|v| wrong(v) && v.sure),
            count(&|v| wrong(v) && !v.sure),
            count(&|v| v.grade == Grade::Wrong(Fault::HalfBeat)),
            count(&|v| v.grade == Grade::Nothing),
            first(First::SureRight),
            first(First::SureWrong),
            first(First::UnsureRight),
            first(First::UnsureWrong),
            first(First::Silent),
        );
    }
    // The check of the Mac app looks for this line.
    let first = |first: First| {
        let good = answers.iter().filter_map(|a| a.verdict).filter(|v| matches!(v.grade, Grade::Right | Grade::Late));
        good.filter(|v| v.first == first).count()
    };
    println!(
        "SUM first beat, with a good grid: sure {} right {} wrong, not sure {} right {} wrong, {} other",
        first(First::SureRight),
        first(First::SureWrong),
        first(First::UnsureRight),
        first(First::UnsureWrong),
        first(First::Silent),
    );
    println!("SUM the slowest took {:.2} s", answers.iter().map(|a| a.seconds).fold(0.0, f64::max));
}

/// How good a line of a table is, from 0. Wrong without a doubt is the worst, and no answer is better than a wrong one.
fn worth(grade: &str, sure: bool) -> u8 {
    match (grade, sure) {
        (g, true) if g.starts_with("Wrong") => 0,
        (g, false) if g.starts_with("Wrong") => 1,
        ("Nothing", _) => 2,
        ("Late", _) => 3,
        ("Right" | "TempoOnly", false) => 4,
        _ => 5,
    }
}

/// Prints each track whose answer changed, and counts the better and the worse ones.
fn compare(before: &str, after: &str) {
    type Table = BTreeMap<String, Vec<String>>;
    let read = |file: &str| -> Table {
        let text = std::fs::read_to_string(file).unwrap_or_else(|err| panic!("{file}: {err}"));
        let lines = text.lines().map(|l| l.split('\t').map(String::from).collect::<Vec<_>>());
        lines.filter(|l| l.len() >= 6).map(|l| (l[1].clone(), l)).collect()
    };
    let (before, after) = (read(before), read(after));
    let worth = |l: &[String]| worth(&l[2], l[3] == "sure");
    // The first beat has a scale of its own: wrong without a doubt, wrong, nothing, right with a doubt, right.
    let first = |l: &[String]| match l[5].as_str() {
        "SureWrong" => 0,
        "UnsureWrong" => 1,
        "UnsureRight" => 3,
        "SureRight" => 4,
        _ => 2,
    };
    let mut sums: BTreeMap<&str, [usize; 5]> = BTreeMap::new();
    for (name, old) in &before {
        let Some(new) = after.get(name) else { continue };
        let sum = sums.entry(&old[0]).or_default();
        sum[0] += 1;
        let (a, b) = (worth(old), worth(new));
        sum[1] += usize::from(b > a);
        sum[2] += usize::from(b < a);
        // Only where both grids are good, a first beat can be compared.
        let (c, d) = if a.min(b) >= 3 { (first(old), first(new)) } else { (0, 0) };
        sum[3] += usize::from(d > c);
        sum[4] += usize::from(d < c);
        if a != b || c != d {
            let show = |l: &[String]| format!("{} {} {} ms, first {}", l[2], l[3], l[4], l[5]);
            let word = if b < a || (a == b && d < c) { "WORSE " } else { "better" };
            println!("{word} {name}: {} -> {}  [{}]", show(old), show(new), old.last().unwrap());
        }
    }
    println!(
        "SUM {:<12} {:>6} {:>6} {:>5} | first beat {:>6} {:>5}",
        "group", "both", "better", "worse", "better", "worse"
    );
    for (group, [both, better, worse, first_better, first_worse]) in &sums {
        println!("SUM {group:<12} {both:>6} {better:>6} {worse:>5} | first beat {first_better:>6} {first_worse:>5}");
    }
}
