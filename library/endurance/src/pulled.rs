//! A stick that Linux really can't read any more, while its song plays or while it is being read. The disk is an image
//! file, and Linux itself gives the errors (`dm error`), as for a stick that is pulled out. It isn't USB: how long a real
//! port takes to give an error, nobody can see here.
//!
//! It only runs on GitHub's machines, as root, on disks that it made itself.

#[allow(dead_code, reason = "The torture needs more of it")]
#[path = "../../torture/src/disk.rs"]
mod disk;

use deck_core::{Beats, Loaded, Press, Track};
use deck_decode::Outcome;
use decks_endurance::deck::Pair;
use decks_endurance::dice::Dice;
use decks_endurance::songs::frames;
use decks_endurance::world::{Folder, Mac, Reader, correct};
use decks_store::{Notebook, Ready};
use decks_types::Grid;
use disk::{Format, Lab, Loop, Mapped, Mounted, run};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum When {
    /// The song is whole in memory.
    Loaded,
    /// The disk can be read up to a place in the middle of the song.
    InTheMiddle,
    /// At any moment since the song was opened.
    AnyTime,
}

/// The sector of the disk that holds this share of the file: 0.5 is its middle.
fn place_of(file: &Path, share: f64) -> Result<u64, String> {
    let text = run("filefrag", &["-b512", "-v", file.to_str().unwrap()])?;
    // "   0:        0..    8191:      16384..     24575:   8192:             last,eof"
    let mut pieces = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split(':').map(str::trim).collect();
        if let [number, _, on_disk, count, ..] = parts[..]
            && number.parse::<u32>().is_ok()
        {
            let first = on_disk.split("..").next().and_then(|first| first.trim().parse::<u64>().ok());
            pieces.push((first.ok_or(line)?, count.parse::<u64>().map_err(|_| line)?));
        }
    }
    let all: u64 = pieces.iter().map(|(_, count)| count).sum();
    let mut left = (all as f64 * share) as u64;
    for (first, count) in pieces {
        if left < count {
            return Ok(first + left);
        }
        left -= count;
    }
    Err(format!("{} isn't on the disk: {text}", file.display()))
}

pub fn pulled(format: &str, seed: u64, rounds: u64) -> Result<String, String> {
    let format = if format == "exfat" { Format::Exfat } else { Format::Fat32 };
    let lab = Lab::new();
    let world = Folder(lab.file("world"));
    let mut mac = Mac::new(&world, seed, 60.0);
    let image = lab.file("disk");
    disk::empty(&image, disk::SIZE);
    disk::format(&image, format);
    let data = Loop::new(&image);
    let (device, sectors) = (data.device.clone(), data.sectors());
    let (good, error) = (format!("0 {sectors} linear {device} 0"), format!("0 {sectors} error"));
    let mapped = Mapped::new("playing", &[&data], &good);
    let place = lab.place("stick");
    let ready = |place: &Path| Ready::test_folder(place).map_err(|problem| problem.0);
    let mut book = Notebook::open(&lab.file("player")).map_err(|problem| problem.to_string())?;
    let mut truth: Vec<Grid> = mac.songs.iter().map(|song| song.grid).collect();
    // A correction that gave an error. It can be there or not, but nothing between the two.
    let mut unsure: Option<(usize, Grid)> = None;
    let mut dice = Dice::new(seed);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut count = |what: String| *counts.entry(what).or_default() += 1;
    let (mut sound, mut lengths) = (0.0, Vec::new());

    for round in 0..rounds {
        let stick = Mounted::mapped(&mapped, &place, format)?;
        if round % 8 == 0 {
            mac.write(ready(&place)?)?;
        }
        let reader = Reader::new(&place).map_err(|why| format!("round {round}: {why}\n{}", disk::kernel()))?;
        for (song, id) in mac.ids.iter().enumerate() {
            let shown = reader.song(*id)?.1.grid;
            if let Some((_, grid)) = unsure.filter(|(one, grid)| *one == song && shown == Some(*grid)) {
                truth[song] = grid;
            }
            if shown != Some(truth[song]) {
                return Err(format!("round {round}: a grid is lost: {shown:?} and not {:?}", truth[song]));
            }
        }
        unsure = None;
        let song = dice.below(mac.songs.len());
        if dice.often(0.5) {
            let grid = Grid { first: dice.between(0.0, 0.6), ..truth[song] };
            correct(&mut book, &ready(&place)?, mac.ids[song], grid)?;
            truth[song] = grid;
            count("corrections just before".into());
        }
        // What Linux still remembers isn't read from the disk.
        run("sync", &[])?;
        std::fs::write("/proc/sys/vm/drop_caches", "1").map_err(|err| err.to_string())?;

        let file = decks_store::music(&place, reader.song(mac.ids[song])?.0);
        let when = [When::Loaded, When::InTheMiddle, When::AnyTime][round as usize % 3];
        let share = dice.between(0.05, 0.95);
        if when == When::InTheMiddle {
            let at = place_of(&file, share)?;
            mapped.change(&format!("0 {at} linear {device} 0\n{at} {} error", sectors - at));
        }
        let mut deck = Pair::new(48_000, 256);
        let beats = Arc::new(Beats::default());
        let memory = &mac.songs[song].sound;
        let put_on = |deck: &mut Pair, real: Arc<Track>, twin: Arc<Track>| {
            let on = |track| Loaded { track, beats: Arc::clone(&beats) };
            deck.load(on(real), on(twin))?;
            deck.press(Press::Play)
        };
        // Everything at once: no waiting may be hidden by the order of a test.
        let opened = std::thread::scope(|scope| {
            if when == When::AnyTime {
                let wait = Duration::from_secs_f64(dice.between(0.0, 0.15));
                let (mapped, error) = (&mapped, &error);
                scope.spawn(move || {
                    std::thread::sleep(wait);
                    mapped.change(error);
                });
            }
            deck_decode::open(&file)
        });
        let whole = match opened {
            Err(problem) => {
                count(format!("{when:?}: the song can't be opened: {problem}"));
                false
            }
            Ok(opened) if when == When::Loaded => {
                put_on(&mut deck, Arc::clone(&opened.track), memory.another())?;
                deck.play(0.5)?;
                let (_, outcome) = opened.wait();
                if outcome != Outcome::default() {
                    return Err(format!("round {round}: a good song is damaged: {outcome:?}"));
                }
                true
            }
            Ok(opened) => {
                let (track, outcome) = opened.wait();
                let (got, right) = (frames(&track), frames(memory));
                let whole = got.len() == right.len();
                if got[..] != right[..got.len()] {
                    return Err(format!("round {round}: what was read before the end isn't the song"));
                }
                if outcome.damaged > 0 || !whole && !outcome.cut {
                    // An MP3 without a table doesn't say how long it is, but the disk gave an error.
                    return Err(format!(
                        "round {round}: {} ends early, and that isn't told: {outcome:?}",
                        mac.songs[song].name
                    ));
                }
                let part = got.len() as f64 / right.len() as f64;
                if when == When::InTheMiddle {
                    lengths.push(share - part);
                }
                put_on(&mut deck, track, Track::from_frames(memory.rate(), &got))?;
                count(format!(
                    "{when:?}: {}",
                    if whole { "the whole song was there" } else { "the part before it plays" }
                ));
                whole
            }
        };
        // Now nothing of the disk can be read, whatever happened before.
        mapped.change(&error);
        std::fs::write("/proc/sys/vm/drop_caches", "1").map_err(|err| err.to_string())?;
        count(format!("{when:?}: rounds"));
        let grid = Grid { first: dice.between(0.0, 0.6), ..truth[song] };
        let from_disk = (Reader::new(&place).is_ok(), deck_decode::open(&file).is_ok());
        if from_disk.1 {
            return Err(format!("round {round}: a song was read from a disk that is gone"));
        }
        if from_disk.0 {
            count("the library was still in the memory of Linux".into());
        }
        let device = Ready::test_folder(&place).map_err(|problem| problem.0);
        match device.and_then(|ready| {
            let library = reader.library.clone();
            book.correct(
                &ready,
                &library,
                &reader.newer,
                mac.ids[song],
                decks_types::What::Grid(Some(grid)),
                library.decoder,
            )
            .map_err(|problem| problem.to_string())
        }) {
            Ok(_) => return Err(format!("round {round}: a correction was saved on a disk that is gone")),
            Err(_) => unsure = Some((song, grid)),
        }
        count("corrections refused on a disk that is gone".into());

        // The rest of the song, to its end, and one second more.
        let left = deck.length().map_or(0.0, |length| length + 1.0 - deck.seconds());
        deck.play(left.max(0.0))?;
        if deck.is_playing() {
            return Err(format!("round {round}: the deck doesn't stop at the end: {:?}", deck.status));
        }
        if whole {
            count("whole songs played to the end without the disk".into());
        }
        sound += deck.sounding_seconds();
        drop(stick);
        mapped.again(&good);
        // The player repairs a stick before it writes on it (rule S4).
        let repaired = mapped.repair(format);
        if !repaired.is_empty() {
            return Err(format!("round {round}: the disk can't be repaired: {repaired}"));
        }
    }
    let mut text = format!("Disk {}, {rounds} rounds, {:.1} minutes of sound compared:\n", format.name(), sound / 60.0);
    counts.iter().for_each(|(what, count)| text += &format!("  {count:6} {what}\n"));
    let most = lengths.iter().copied().fold(0.0, f64::max);
    text += &format!("  before the error, at most {:.2}% of a song was readable and wasn't used\n", most * 100.0);
    Ok(text)
}
