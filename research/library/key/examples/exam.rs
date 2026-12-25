//! How often the key is right, on a folder of music where people wrote down the key.
//!
//!     exam FOLDER LIST [--threads N] [--answers FILE] [--rules]
//!     exam --sums FILE [FILE ...] [--answers FILE] [--candidate]
//!
//! LIST has a line for each track: the name of the file without its ending, a tab, and the key ("Am", "D# minor").
//! `--answers` writes our answer for each track. `--rules` also measures rules 2, 3 and 4 of SPEC.md on these tracks,
//! with new versions of them that are quieter, delayed, out of tune, or one semitone higher.
//!
//! `--sums` needs no music: it judges the numbers that `sums.rs` wrote. They have four decimals, so a key can differ when
//! two keys are nearly equal. `--candidate` judges them with version 2, an experiment that the library doesn't use.

mod candidate;

use deck_core::{Frame, SILENCE, Track};
use library_key::notes::{Heard, Notes};
use library_key::{FoundKey, SURE, find, judge};
use library_types::Key;
use std::collections::HashMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Another version of the same track, and the semitones by which its key must differ.
type Change = (&'static str, u8, fn(&Track) -> Arc<Track>);

const CHANGES: [Change; 9] = [
    ("half the volume", 0, |t| changed(t, 0, |f| f.map(|x| 0.5 * x))),
    ("3.21 s of silence before it", 0, |t| changed(t, (3.21 * f64::from(t.rate())) as usize, |f| f)),
    ("calculated anew at 48 kHz", 0, |t| resampled(t, 48_000, 1.0)),
    ("calculated anew at 96 kHz", 0, |t| resampled(t, 96_000, 1.0)),
    ("20 cents higher", 0, |t| resampled(t, t.rate(), (0.2_f64 / 12.0).exp2())),
    ("20 cents lower", 0, |t| resampled(t, t.rate(), (-0.2_f64 / 12.0).exp2())),
    ("40 cents higher", 0, |t| resampled(t, t.rate(), (0.4_f64 / 12.0).exp2())),
    ("40 cents lower", 0, |t| resampled(t, t.rate(), (-0.4_f64 / 12.0).exp2())),
    ("one semitone higher", 1, |t| resampled(t, t.rate(), (1.0_f64 / 12.0).exp2())),
];

struct Answer {
    name: String,
    right: Key,
    ours: Option<FoundKey>,
    sure: bool,
    seconds: f64,
    changed: Vec<Option<FoundKey>>,
}

fn main() {
    let mut words = Vec::new();
    let (mut threads, mut answers, mut rules, mut sums, mut candidate) = (1, None, false, false, false);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--threads" => threads = args.next().and_then(|n| n.parse().ok()).expect("--threads N"),
            "--answers" => answers = Some(args.next().expect("--answers FILE")),
            "--rules" => rules = true,
            "--sums" => sums = true,
            "--candidate" => candidate = true,
            _ => words.push(arg),
        }
    }
    assert!(!(sums && (rules || words.is_empty())), "exam --sums FILE [FILE ...] [--answers FILE] [--candidate]");
    assert!(sums || !candidate, "--candidate needs --sums");
    let mut done = if sums { from_sums(&words, candidate) } else { from_music(&words, threads, rules) };
    done.sort_by(|a, b| a.name.cmp(&b.name));

    let title = ["tracks", "right", "fifth", "relative", "parallel", "other", "no key", "score"];
    println!("{:9}{}", "", title.map(|word| format!("{word:>10}")).concat());
    println!("all      {}", count(done.iter()));
    println!("major    {}", count(done.iter().filter(|a| !a.right.minor)));
    println!("minor    {}", count(done.iter().filter(|a| a.right.minor)));
    println!("sure     {}", count(done.iter().filter(|a| a.sure)));
    println!("not sure {}", count(done.iter().filter(|a| !a.sure)));
    let mut times: Vec<f64> = done.iter().map(|a| a.seconds).collect();
    times.sort_by(f64::total_cmp);
    if let (Some(slowest), sum, false) = (times.last(), times.iter().sum::<f64>(), sums) {
        println!("seconds for each track, without reading the file: {:.3} on average, {slowest:.3} at most", {
            sum / times.len() as f64
        });
    }
    for (i, (what, up, _)) in CHANGES.iter().enumerate().filter(|_| rules) {
        let wanted = |a: &Answer| a.ours.map(|f| Key::new(f.key.tonic + up, f.key.minor));
        let same = |a: &&Answer| a.changed[i].map(|f| f.key) == wanted(a);
        let (sure, all_sure) = (done.iter().filter(|a| a.sure), done.iter().filter(|a| a.sure).count());
        println!(
            "{what}: {} of {} follow, {} of {all_sure} sure ones",
            done.iter().filter(same).count(),
            done.len(),
            { sure.filter(same).count() }
        );
    }
    if let Some(file) = answers {
        let mut text = String::new();
        for a in &done {
            let (key, sure) = a.ours.map_or(("-".to_owned(), 0.0), |f| (f.key.to_string(), f.sure));
            writeln!(text, "{}\t{}\t{key}\t{sure:.3}\t{:.3}", a.name, a.right, a.seconds)
                .expect("a String never fails");
        }
        std::fs::write(file, text).expect("the answers");
    }
}

fn from_music(words: &[String], threads: usize, rules: bool) -> Vec<Answer> {
    let [folder, list] = words else { panic!("exam FOLDER LIST [--threads N] [--answers FILE] [--rules]") };

    let files: HashMap<String, PathBuf> = std::fs::read_dir(folder)
        .expect("the folder")
        .map(|entry| entry.expect("an entry").path())
        .filter_map(|path| Some((path.file_stem()?.to_str()?.to_owned(), path)))
        .collect();
    let list = std::fs::read_to_string(list).expect("the list");
    let known: Vec<(&str, Key)> = list
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(name, key)| (name, Key::parse(key).unwrap_or_else(|| panic!("{name} has no key: {key}"))))
        .collect();
    let here: Vec<_> = known.iter().filter_map(|(name, key)| Some((*name, *key, files.get(*name)?))).collect();
    println!("{} tracks in the list, {} of them in the folder", known.len(), here.len());

    let (next, done) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some((name, right, path)) = here.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let answer = ask(name, *right, path, rules);
                    done.lock().expect("no thread failed").push(answer);
                }
            });
        }
    });
    done.into_inner().expect("no thread failed")
}

/// Each line has the name, the number of the tonic, 1 for minor, how many clear tones, and 84 numbers.
fn from_sums(files: &[String], candidate: bool) -> Vec<Answer> {
    let text: String = files.iter().map(|file| std::fs::read_to_string(file).expect("the numbers")).collect();
    let answer = |line: &str| {
        let words: Vec<&str> = line.split('\t').collect();
        let numbers: Vec<f64> = words[1..].iter().map(|n| n.parse().expect("a number")).collect();
        assert_eq!(numbers.len(), 3 + 84, "{}", words[0]);
        assert!(
            (0..12).any(|tonic| f64::from(tonic) == numbers[0]) && [0.0, 1.0].contains(&numbers[1]),
            "{}",
            words[0]
        );
        let mut notes = Notes::default();
        notes.as_flattened_mut().copy_from_slice(&numbers[3..]);
        let heard = Heard { notes, clear: numbers[2] };
        let (ours, limit) = if candidate { (candidate::judge(&heard), candidate::SURE) } else { (judge(&heard), SURE) };
        Answer {
            name: words[0].to_owned(),
            right: Key::new(numbers[0] as u8, numbers[1] == 1.0),
            ours,
            sure: ours.is_some_and(|found| found.sure >= limit),
            seconds: 0.0,
            changed: Vec::new(),
        }
    };
    text.lines().map(answer).collect()
}

fn ask(name: &str, right: Key, path: &Path, rules: bool) -> Answer {
    let (track, _) = deck_decode::open(path).unwrap_or_else(|e| panic!("{name}: {e:?}")).wait();
    let start = Instant::now();
    let ours = find(&track);
    let seconds = start.elapsed().as_secs_f64();
    let changed = CHANGES.iter().filter(|_| rules).map(|(_, _, change)| find(&change(&track))).collect();
    let sure = ours.is_some_and(|found| found.sure >= SURE);
    Answer { name: name.to_owned(), right, ours, sure, seconds, changed }
}

/// The usual score of the MIREX contest, and how the answers divide.
fn count<'a>(answers: impl Iterator<Item = &'a Answer>) -> String {
    let (mut kinds, mut all) = ([0; 6], 0);
    for a in answers {
        all += 1;
        kinds[a.ours.map_or(5, |found| kind(found.key, a.right))] += 1;
    }
    let part = |n: f64| format!("{:9.1}%", 100.0 * n / f64::from(all.max(1)));
    let points = [1.0, 0.5, 0.3, 0.2, 0.0, 0.0];
    let score = kinds.iter().zip(points).map(|(n, p)| f64::from(*n) * p).sum::<f64>();
    format!("{all:10}{}{}", kinds.map(|n| part(f64::from(n))).concat(), part(score))
}

/// 0 is right, 1 a fifth above or below, 2 the relative key, 3 the parallel key, 4 another one.
fn kind(ours: Key, right: Key) -> usize {
    let up = (ours.tonic + 12 - right.tonic) % 12;
    match (ours.minor == right.minor, up) {
        (true, 0) => 0,
        (true, 5 | 7) => 1,
        (false, 9) if ours.minor => 2,
        (false, 3) if right.minor => 2,
        (false, 0) => 3,
        _ => 4,
    }
}

fn frames(track: &Track) -> Vec<Frame> {
    let mut frames = vec![SILENCE; track.decoded() as usize];
    track.read(0, &mut frames);
    frames
}

fn changed(track: &Track, silent: usize, change: fn(Frame) -> Frame) -> Arc<Track> {
    let mut out = vec![SILENCE; silent];
    out.extend(frames(track).into_iter().map(change));
    Track::from_frames(track.rate(), &out)
}

/// The same sound at another rate, or played faster. Each new number is calculated from 32 old ones, with a sinc under
/// a cosine window. When it is played faster, sounds above 20 kHz fold back. They are far above the notes.
fn resampled(track: &Track, rate: u32, faster: f64) -> Arc<Track> {
    let old = frames(track);
    let step = f64::from(track.rate()) / f64::from(rate) * faster;
    let new: Vec<Frame> = (0..(old.len() as f64 / step) as usize)
        .map(|i| {
            let place = i as f64 * step;
            let first = place.floor() as isize - 15;
            let mut sum = [0.0; 2];
            for k in first..first + 32 {
                let Some(frame) = usize::try_from(k).ok().and_then(|k| old.get(k)) else { continue };
                let x = std::f64::consts::PI * (place - k as f64);
                let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
                let weight = (sinc * (x / 32.0).cos().powi(2)) as f32;
                sum = [sum[0] + weight * frame[0], sum[1] + weight * frame[1]];
            }
            sum
        })
        .collect();
    Track::from_frames(rate, &new)
}
