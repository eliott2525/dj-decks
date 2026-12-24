//! Tests of the harder made-up tracks themselves. None of them asks the finder for an answer.

mod hard;
mod truth;

use beat_finder::{Bar, Found};
use deck_core::{Frame, Track};
use hard::plan::{self, Groove};
use hard::{Hard, Kind, Split, make};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;
use truth::{First, Grade, Truth};

const SPLITS: [Split; 2] = [Split::Tuning, Split::HeldOut];

fn frames(track: &Track) -> Vec<Frame> {
    let mut all = vec![[0.0; 2]; track.len().unwrap() as usize];
    assert_eq!(track.read(0, &mut all), 0);
    all
}

/// Tracks of these kinds in both worlds, on four threads. The test gets a name, the kind, the track, and how many seconds
/// it took to make.
fn each(seeds: std::ops::Range<u64>, kinds: &[Kind], test: impl Fn(&str, Kind, Hard, f64) + Sync) {
    let mut tasks = Vec::new();
    for seed in seeds {
        for split in SPLITS {
            tasks.extend(kinds.iter().map(|kind| (*kind, split, seed)));
        }
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some((kind, split, seed)) = tasks.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let start = Instant::now();
                    let hard = make(*kind, *split, *seed);
                    let took = start.elapsed().as_secs_f64();
                    test(&format!("{split:?}-{kind:?}-{seed}"), *kind, hard, took);
                }
            });
        }
    });
}

/// How much louder it gets at each millisecond from 40 ms before to 40 ms after the times: the average over all times.
/// A soft and a loud beat count the same.
///
/// With `high`, it listens to the change from one number to the next, where high sounds count more. A deep bass can be as
/// loud as the kick and hide its lowest part, but not its attack. Without it, all sounds count. It compares 10 ms with the 10 ms before, or the waves of a bass
/// would look like something that gets louder.
fn rise(sound: &[Frame], rate: f64, times: &[f64], high: bool) -> Vec<f64> {
    let mut change = vec![0.0; sound.len()];
    for (to, w) in change[1..].iter_mut().zip(sound.windows(2)) {
        let last = if high { w[0][0] + w[0][1] } else { 0.0 };
        *to = f64::from(w[1][0] + w[1][1] - last).powi(2);
    }
    let ms = |from: f64| {
        let start = ((from * rate).round().max(0.0) as usize).min(sound.len());
        let end = (start + (rate / 1000.0) as usize).min(sound.len());
        change[start..end].iter().sum::<f64>()
    };
    let mut sum = vec![0.0; 81];
    let times: Vec<f64> = times.iter().copied().filter(|t| *t > 0.1).collect();
    for time in &times {
        let loud: Vec<f64> = (-50..51).map(|n| ms(time + f64::from(n) / 1000.0)).collect();
        let all = loud.iter().sum::<f64>() + 1e-12;
        for (i, sum) in sum.iter_mut().enumerate() {
            let before = loud[i..i + 10].iter().sum::<f64>();
            let after = loud[i + 10..i + 20].iter().sum::<f64>();
            *sum += (after - before) / all / times.len() as f64;
        }
    }
    sum
}

#[test]
fn the_same_seed_gives_the_same_track() {
    for split in SPLITS {
        let (a, b) = (make(Kind::PluckedBass, split, 3), make(Kind::PluckedBass, split, 3));
        assert_eq!(a.about, b.about);
        assert_eq!(a.truth, b.truth);
        assert!(frames(&a.track) == frames(&b.track));
        assert!(make(Kind::PluckedBass, split, 4).truth != a.truth);
    }
}

/// Checks many more tracks, and prints their numbers: `cargo test -p beat-finder --test hard_tracks look -- --ignored --nocapture`.
/// `HARD_SEEDS` is how many of each kind, and `HARD_WAVS` is a folder where the sound goes, with its truth.
#[test]
#[ignore = "it takes a minute, and is for a change of the generator"]
fn look() {
    let first = std::env::var("HARD_FROM").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    let seeds = std::env::var("HARD_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(3);
    let folder = std::env::var("HARD_WAVS").ok();
    each(first..first + seeds, &Kind::ALL, |name, kind, hard, took| {
        let sound = frames(&hard.track);
        let rate = f64::from(hard.track.rate());
        let rise = rise(&sound, rate, &hard.truth.kicks, true);
        let best = (0..rise.len()).max_by(|a, b| rise[*a].total_cmp(&rise[*b])).unwrap() as i64 - 40;
        println!(
            "{name}: {:.0} s, {} beats, {} kicks, steepest {best} ms after them, made in {took:.2} s, {}",
            sound.len() as f64 / rate,
            hard.truth.beats.len(),
            hard.truth.kicks.len(),
            hard.about
        );
        if let Some(folder) = &folder {
            let file = format!("{folder}/{name}.wav");
            write_wav(&file, hard.track.rate(), &sound);
            std::fs::write(format!("{file}.truth.txt"), hard.truth.write()).unwrap();
        }
        check(name, kind, &hard);
    });
}

fn write_wav(file: &str, rate: u32, sound: &[Frame]) {
    let bytes = sound.len() as u32 * 4;
    let mut out = std::io::BufWriter::new(std::fs::File::create(file).unwrap());
    let numbers = [16, 0x0002_0001, rate, rate * 4, 0x0010_0004];
    out.write_all(b"RIFF").unwrap();
    out.write_all(&(36 + bytes).to_le_bytes()).unwrap();
    out.write_all(b"WAVEfmt ").unwrap();
    for n in numbers {
        out.write_all(&n.to_le_bytes()).unwrap();
    }
    out.write_all(b"data").unwrap();
    out.write_all(&bytes.to_le_bytes()).unwrap();
    for x in sound.iter().flatten() {
        out.write_all(&((x * 32767.0) as i16).to_le_bytes()).unwrap();
    }
}

fn lines(g: &Groove) -> [&'static str; 6] {
    [g.kick, g.snare, g.hat, g.open, g.shake, g.perc]
}

#[test]
fn the_patterns_are_whole_bars() {
    for split in SPLITS {
        let world = plan::world(split);
        for g in world.grooves.iter().chain(world.broken) {
            for (i, line) in lines(g).into_iter().enumerate() {
                assert!(matches!(line.len(), 0 | 16 | 32), "{:?}: {line}", g.genre);
                let letters = if i == 5 { ".abc" } else { ".-oxX" };
                assert!(line.chars().all(|c| letters.contains(c)), "{:?}: {line}", g.genre);
            }
        }
        for line in world.fills.iter().flatten() {
            assert_eq!(line.len(), 16, "{line}");
        }
    }
}

/// The tempo that the description says.
fn stated(about: &str) -> f64 {
    about.split(" at ").nth(1).and_then(|s| s.split(',').next()).and_then(|s| s.parse().ok()).expect("a tempo")
}

/// How many ms the beats are from the nearest line, at the best place of a grid with this gap.
fn off_grid(beats: &[f64], gap: f64) -> f64 {
    let mut places: Vec<f64> = beats.iter().map(|t| (t / gap).rem_euclid(1.0)).collect();
    places.sort_by(f64::total_cmp);
    // The widest empty part of the circle. The beats are in the rest of it.
    let around = places[0] + 1.0 - places[places.len() - 1];
    let empty = places.windows(2).map(|w| w[1] - w[0]).fold(around, f64::max);
    500.0 * gap * (1.0 - empty)
}

#[test]
fn the_tracks_and_their_truth_are_right() {
    each(0..2, &Kind::ALL, |name, kind, hard, _| check(name, kind, &hard));
    // These two have the most different ways to be hard, one for each seed.
    each(2..7, &[Kind::Cut, Kind::FirstBeat], |name, kind, hard, _| check(name, kind, &hard));
}

fn check(name: &str, kind: Kind, Hard { track, truth, about }: &Hard) {
    let name = format!("{name} ({about})");
    let sound = frames(track);
    let rate = f64::from(track.rate());
    let seconds = sound.len() as f64 / rate;

    // The sound.
    assert!((100.0..=260.0).contains(&seconds), "{name}: {seconds} s");
    let peak = sound.iter().flatten().fold(0.0_f32, |a, x| a.max(x.abs()));
    assert!(sound.iter().flatten().all(|x| x.is_finite()), "{name}");
    assert!((0.2..=1.0).contains(&peak), "{name}: peak {peak}");

    // The beats.
    let bpm = stated(about);
    let gap = 60.0 / bpm;
    assert_eq!(truth.exact, 0.0);
    for list in [&truth.beats, &truth.kicks, &truth.bars] {
        assert!(list.is_sorted() && !list.is_empty(), "{name}");
        assert!(list[0] >= 0.0 && *list.last().unwrap() <= seconds, "{name}");
    }
    let on_a_beat = |time: &f64| truth.beats.iter().any(|b| (b - time).abs() < 0.000_05);
    assert!(truth.kicks.iter().all(on_a_beat), "{name}: a kick isn't on a beat");
    assert!(truth.bars.iter().all(on_a_beat), "{name}: a bar doesn't start on a beat");
    match truth.steady {
        Some(steady) => {
            assert_eq!(steady, bpm, "{name}");
            assert!(off_grid(&truth.beats, gap) < 0.1, "{name}");
            let apart = truth.beats.windows(2).map(|w| w[1] - w[0]);
            assert!(apart.into_iter().all(|x| (x - gap).abs() < 0.0001), "{name}: beats are missing");
        }
        None => {
            assert_eq!(kind, Kind::Cut, "{name}");
            // No grid fits, also not one that is a little faster or slower, or twice as fast when
            // the tempo is so slow that people would count that way.
            let best = (-600..=600)
                .flat_map(|n| {
                    [1.0, if bpm < 95.0 { 2.0 } else { 1.0 }].map(|times| gap / times * (1.0 + f64::from(n) * 2e-5))
                })
                .map(|gap| off_grid(&truth.beats, gap))
                .fold(f64::INFINITY, f64::min);
            assert!(best > 10.0, "{name}: a grid fits to {best:.1} ms");
        }
    }

    // The bars. A short one is only in the two kinds that say so.
    let odd = truth.bars.windows(2).filter(|w| ((w[1] - w[0]) / gap - 4.0).abs() > 0.001).count();
    let may = matches!(kind, Kind::Cut) || (kind == Kind::FirstBeat && about.contains("beats"));
    assert!(may || odd == 0, "{name}: {odd} bars don't have 4 beats");
    if about.contains("so the bars move") || about.contains("a bar of") || about.contains("bars of 2") {
        assert!(odd > 0 && truth.steady.is_some(), "{name}");
    }

    // The kind.
    let longest = truth.kicks.windows(2).map(|w| (w[1] - w[0]) / gap).fold(0.0, f64::max);
    let end = (truth.beats.last().unwrap() - truth.kicks.last().unwrap()) / gap;
    if kind == Kind::Missing && !about.contains("silence") {
        assert!(longest.max(end).max(truth.kicks[0] / gap) >= 31.0, "{name}: {longest} beats without a kick");
    }

    // On average, the sound gets louder where the truth says that a kick or a snare starts.
    let near = |rise: &[f64]| rise[36..=52].iter().copied().fold(f64::MIN, f64::max);
    let high = rise(&sound, rate, &truth.kicks, true);
    let here = near(&high);
    if matches!(kind, Kind::Easy | Kind::DrumAndBass | Kind::Syncopated) {
        let most = high.iter().copied().fold(f64::MIN, f64::max);
        assert!(here >= most, "{name}: it gets louder somewhere else: {high:.2?}");
    }
    // A loud hat that fades out can hide it in the high sounds, and then the low ones show it.
    let here = here.max(near(&rise(&sound, rate, &truth.kicks, false)));
    assert!(here > 0.02, "{name}: it doesn't get louder at the kicks: {here:.3}");
}

#[test]
fn the_two_worlds_are_different() {
    let (a, b) = (plan::world(Split::Tuning), plan::world(Split::HeldOut));
    let all = |w: &plan::World| w.grooves.iter().chain(w.broken).map(lines).collect::<Vec<_>>();
    assert!(all(a).iter().all(|g| !all(b).contains(g)), "a groove is in both");
    for kind in Kind::ALL {
        for seed in 0..40 {
            let [x, y] = [(a, Split::Tuning), (b, Split::HeldOut)].map(|(w, s)| plan::Plan::new(w, kind, s, seed));
            assert_ne!((x.genre, x.bpm.to_bits(), x.lead.to_bits()), (y.genre, y.bpm.to_bits(), y.lead.to_bits()));
        }
    }
    // The same genre and the same dice, and yet other drums.
    use plan::Genre::*;
    for genre in [House, Techno, DrumAndBass, HipHop, Disco] {
        let [x, y] = [a, b].map(|w| (w.kit)(&mut hard::tools::Dice::new(&[5]), genre, 44_100.0));
        for (x, y) in [(&x.kick, &y.kick), (&x.snare, &y.snare), (&x.hat, &y.hat)] {
            let size = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>().sqrt();
            let same = x.iter().zip(y.iter()).map(|(x, y)| x * y).sum::<f32>() / size(x) / size(y);
            assert!(same.abs() < 0.97, "{genre:?}: a drum is the same in both: {same}");
        }
    }
}

/// Each drum starts at its first number, or the truth would be too early.
#[test]
fn the_drums_start_at_once() {
    use plan::Genre::*;
    for split in SPLITS {
        for genre in [House, DeepHouse, Techno, Garage, DrumAndBass, HipHop, Disco, Hardcore] {
            for seed in 0..6 {
                let kit = (plan::world(split).kit)(&mut hard::tools::Dice::new(&[seed]), genre, 44_100.0);
                for (name, sound) in [("kick", &kit.kick), ("snare", &kit.snare)] {
                    let start = sound.iter().position(|x| *x != 0.0).unwrap();
                    assert!(start <= 2, "{split:?} {genre:?} {seed}: the {name} starts at {start}");
                    // A tenth of its full volume, within 5 ms.
                    let heard = sound.iter().position(|x| x.abs() > 0.1).unwrap() as f64 / 44.1;
                    assert!(heard < 5.0, "{split:?} {genre:?} {seed}: the {name} is heard after {heard:.1} ms");
                }
            }
        }
    }
}

/// At half the tempo, the judge leaves out the beats without a line. It may never leave out all of them.
#[test]
fn the_judge_sees_lines_between_the_beats() {
    let times = |gap: f64| (0..200).map(|i| f64::from(i) * gap).collect::<Vec<f64>>();
    let found = |bpm, first| Found { bpm, first, sure: 1.0, bar: Bar::Sure };
    let fast = Truth { steady: Some(240.0), beats: times(0.25), kicks: times(0.25), ..Truth::default() };
    for first in [0.0, 0.25] {
        assert_eq!(fast.judge(Some(&found(120.0, first))).grade, Grade::Right, "{first}");
    }
    for truth in [fast.clone(), Truth { kicks: Vec::new(), ..fast.clone() }, Truth { beats: Vec::new(), ..fast }] {
        let verdict = truth.judge(Some(&found(120.0, 0.125)));
        assert!(matches!(verdict.grade, Grade::Wrong(_)), "{verdict:?}");
    }
    let one = Truth { steady: Some(240.0), beats: vec![0.25], ..Truth::default() };
    assert_eq!(one.judge(Some(&found(120.0, 0.0))).grade, Grade::TempoOnly);

    // At twice the tempo, each bar has two strong lines. A first line on the third beat gives the same ones.
    let slow = Truth { steady: Some(60.0), beats: times(1.0), bars: times(4.0), ..Truth::default() };
    for (first, right) in [(0.0, First::SureRight), (2.0, First::SureRight), (1.0, First::SureWrong)] {
        assert_eq!(slow.judge(Some(&found(120.0, first))).first, right, "{first}");
    }
}
