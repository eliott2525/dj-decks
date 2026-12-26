//! How soon a song of a stick is there when the program with the screen loads it. `engine/play/loading-on-images.sh` uses
//! this, also with the shelf of an older version.
//!
//! ```sh
//! shelf_times write TOP FILE...                 # a stick with these files, as our Mac app writes it
//! shelf_times load stick|folder TOP SONG        # loads one of them, and writes what happened as one line of JSON
//! shelf_times load stick|folder TOP SONG OTHER  # the same, half a second after OTHER could be heard
//! ```
//!
//! It loads one song and ends, so the numbers about memory and reading are for this song and the list. When the list is
//! there, it runs the command in `SHELF_COLD`, which makes the computer forget what it has read.

use deck_catalogue::{News, Source};
use deck_core::Track;
use deck_shelf::{Place, Shelf, Step, Told};
use decks_store::{Load, Ready};
use decks_types::{AudioId, Damage, Grid, Library, Song};
use std::collections::HashMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const LOOK: Duration = Duration::from_micros(500);
const PATIENCE: Duration = Duration::from_secs(60);

fn main() -> Result<(), Box<dyn Error>> {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    match all[..] {
        ["write", top, ref files @ ..] if !files.is_empty() => write(Path::new(top), files),
        ["load", "stick", top, song, ref other @ ..] => load(Place::Stick(top.into()), song, other.first()),
        ["load", "folder", top, song, ref other @ ..] => load(Place::Folder(top.into()), song, other.first()),
        _ => Err("say: write TOP FILE..., or: load stick|folder TOP SONG [OTHER]".into()),
    }
}

/// 120 beats per minute are "found" in each file, with a beat at 0.
fn write(top: &Path, files: &[&str]) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(top)?;
    let (mut songs, mut waves) = (Vec::new(), HashMap::new());
    for (number, file) in (1..).zip(files) {
        let id = AudioId([number; 16]);
        let track = deck_decode::open(Path::new(file))?.wait().0;
        waves.insert(id, decks_wave::draw(&track).to_bytes());
        songs.push(Song {
            id,
            place: String::new(),
            size: 0,
            sum: [0; 16],
            title: Path::new(file).file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            artist: "Nobody".into(),
            album: String::new(),
            genre: String::new(),
            seconds: track.decoded() as f64 / f64::from(track.rate()),
            found_grid: Some(Grid { bpm: 120.0, first: 0.0, bar: true }),
            beats_doubt: false,
            bar_doubt: false,
            found_key: None,
            key_doubt: false,
            damage: Damage::default(),
            added: 0,
        });
    }
    let load = Load {
        library: Library { decoder: 1, songs, ..Library::default() },
        files: files.iter().map(PathBuf::from).collect(),
        wave: &|id| waves.get(&id).cloned(),
        still: &|_, _| true,
        last: 0,
    };
    let filled = decks_store::fill(&Ready::test_folder(top)?, &load, &AtomicBool::new(false), &mut |_| {})?;
    if filled.failed.is_empty() { Ok(()) } else { Err(format!("not copied: {:?}", filled.failed).into()) }
}

fn load(place: Place, title: &str, other: Option<&&str>) -> Result<(), Box<dyn Error>> {
    let mut shelf = Shelf::new(Some(place), || {});
    let (mut songs, mut ready) = (None, false);
    let begun = Instant::now();
    while !(ready && shelf.quiet()) {
        for told in shelf.told() {
            match told {
                Told::News(News::Songs(new)) => songs = Some(new),
                Told::News(News::Source(source)) => ready = matches!(source, Source::Ready { .. }),
                _ => {}
            }
        }
        if begun.elapsed() > PATIENCE {
            return Err("the list never came".into());
        }
        std::thread::sleep(LOOK);
    }
    let songs = songs.ok_or("no songs")?;
    let find = |title: &str| {
        let at = songs.songs().iter().position(|song| song.title == title);
        at.and_then(|at| u32::try_from(at).ok()).ok_or("no such song")
    };
    let song = find(title)?;
    if let Some(cold) = std::env::var_os("SHELF_COLD")
        && !std::process::Command::new("sh").arg("-c").arg(cold).status()?.success()
    {
        return Err("it can't forget what it has read".into());
    }
    if let Some(other) = other {
        shelf.load(find(other)?);
        while !shelf.told().iter().any(|told| matches!(told, Told::Load { step: Step::Open(_), .. })) {
            std::thread::sleep(LOOK);
        }
        std::thread::sleep(Duration::from_millis(500));
        shelf.told();
    }

    let mut times: Vec<(&str, f64)> = Vec::new();
    let (mut whole, mut track) = (false, None);
    // Only the first time of each counts.
    let mut note = |what, begun: Instant| {
        if times.iter().all(|(other, _)| *other != what) {
            times.push((what, begun.elapsed().as_secs_f64() * 1000.0));
        }
    };
    let (asked, given) = reading();
    let begun = Instant::now();
    let own = shelf.load(song);
    loop {
        // In this order: what was told before it became quiet is taken below.
        let quiet = shelf.quiet();
        for told in shelf.told() {
            let Told::Load { step, ticket } = told else { continue };
            if ticket != own {
                continue;
            }
            match step {
                Step::Open(open) => {
                    note("first_sound_ms", begun);
                    track = Some(open.track.clone());
                    [("wave_ms", open.wave.is_some()), ("cover_ms", open.cover.is_some())]
                        .into_iter()
                        .chain([("beats_ms", open.beats.is_some())])
                        .filter(|(_, there)| *there)
                        .for_each(|(what, _)| note(what, begun));
                }
                Step::Wave(_) => note("wave_ms", begun),
                Step::Cover(_) => note("cover_ms", begun),
                Step::Beats { .. } => note("beats_ms", begun),
                Step::End { whole: is } => {
                    whole = is;
                    note("whole_ms", begun);
                }
                Step::Refused { why } => return Err(format!("refused: {why}").into()),
                // Not by name: `loading.yml` also builds this with the shelf of an older version, which has fewer steps.
                _ => {}
            }
        }
        if quiet {
            break;
        }
        if begun.elapsed() > PATIENCE {
            return Err("it never ended".into());
        }
        std::thread::sleep(LOOK);
    }
    let (asked_now, given_now) = reading();
    let peak = number("/proc/self/status", "VmHWM:") / 1000.0 * 1.024;
    let times: String = times.iter().map(|(what, ms)| format!("\"{what}\": {ms:.1}, ")).collect();
    println!(
        "{{\"song\": \"{title}\", \"whole\": {whole}, {times}\"asked_mb\": {:.1}, \"disk_mb\": {:.1}, \"peak_mb\": {peak:.0}, \"sound\": \"{}\"}}",
        (asked_now - asked) / 1e6,
        (given_now - given) / 1e6,
        sum(track.as_deref().ok_or("it never opened")?),
    );
    Ok(())
}

/// Another sound has another one, also when a single bit of it is different.
fn sum(track: &Track) -> String {
    let mut sum = blake3::Hasher::new();
    let mut piece = [[0.0_f32; 2]; 4096];
    for start in (0..track.decoded()).step_by(piece.len()) {
        track.read(start as i64, &mut piece);
        piece.as_flattened().iter().for_each(|sample| {
            sum.update(&sample.to_le_bytes());
        });
    }
    format!("{} frames, {}", track.decoded(), &sum.finalize().to_hex()[..16])
}

/// How many bytes this program has asked for so far, and how many the disk gave.
fn reading() -> (f64, f64) {
    (number("/proc/self/io", "rchar:"), number("/proc/self/io", "read_bytes:"))
}

/// 0 where the computer doesn't say.
fn number(file: &str, name: &str) -> f64 {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let line = text.lines().find_map(|line| line.strip_prefix(name));
    line.and_then(|line| line.split_whitespace().next()?.parse().ok()).unwrap_or(0.0)
}
