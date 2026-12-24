//! A stick that Linux really can't read any more, while its song plays or while it is being read. The disk is an image
//! file, and Linux itself gives the errors (`dm error`), as for a stick that is pulled out. While a song is being read,
//! each read takes 10 ms longer (`dm delay`), or every song would be in memory before anybody could pull anything. It
//! isn't USB: how long a real port takes to give an error, nobody can see here.
//!
//! It only runs on GitHub's machines, as root, on disks that it made itself.

#[allow(dead_code, reason = "The torture needs more of it")]
#[path = "../../torture/src/disk.rs"]
mod disk;

use deck_core::{Beats, Loaded, Press, Track};
use decks_endurance::deck::Pair;
use decks_endurance::dice::Dice;
use decks_endurance::songs::frames;
use decks_endurance::world::{Folder, Mac, Reader, correct};
use decks_store::{Notebook, Ready};
use decks_types::{Grid, What};
use disk::{Format, Lab, Loop, Mapped, Mounted, run};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum When {
    /// The song is whole in memory.
    Loaded,
    /// Once the song has begun to play, the disk can only be read up to a place in the middle of its file.
    InTheMiddle,
    /// At any moment since somebody wanted to open the song.
    AnyTime,
}

/// The deck stays this far from the place where the file can end, in seconds.
const SPARE: f64 = 1.0;

/// Linux forgets what it read from all disks.
fn forget() -> Result<(), String> {
    std::fs::write("/proc/sys/vm/drop_caches", "1").map_err(|err| err.to_string())
}

/// Gets the next table of a disk ready, so that it can change in a moment.
fn prepare(disk: &Mapped, table: &str) -> Result<(), String> {
    run("dmsetup", &["load", &disk.name, "--table", table]).map(drop)
}

/// Now the disk has the table of [`prepare`]. Nothing is saved before, and nobody waits for anything.
fn change_now(disk: &Mapped) -> Result<(), String> {
    run("dmsetup", &["resume", "--noflush", "--nolockfs", &disk.name]).map(drop)
}

/// Asks Linux for the place of a byte of a file (`FIGETBSZ` and `FIBMAP`). `filefrag` doesn't tell it for these disks.
const WHERE: &str = "\
import fcntl, struct, sys
file = open(sys.argv[1], 'rb')
ask = lambda what, number: struct.unpack('i', fcntl.ioctl(file, what, struct.pack('i', number)))[0]
size = ask(2, 0)
print(ask(1, int(sys.argv[2]) // size) * size // 512)";

/// The sector of the disk that holds this share of the file: 0.5 is its middle.
fn place_of(file: &Path, share: f64, image: &Path) -> Result<u64, String> {
    // Linux reads whole pages of 4096 bytes.
    let at = (std::fs::metadata(file).map_err(|err| err.to_string())?.len() as f64 * share) as u64 / 4096 * 4096;
    let sector: u64 = run("python3", &["-I", "-c", WHERE, file.to_str().unwrap(), &at.to_string()])?
        .parse()
        .map_err(|err| format!("no place on the disk: {err}"))?;
    // The same bytes must be there on the disk, or this test would cut something else.
    if sector_at(file, at)? != sector_at(image, sector * 512)? {
        return Err(format!("{} isn't at sector {sector}", file.display()));
    }
    Ok(sector)
}

fn sector_at(file: &Path, at: u64) -> Result<[u8; 512], String> {
    let read = || -> std::io::Result<[u8; 512]> {
        let mut bytes = [0; 512];
        let mut open = File::open(file)?;
        open.seek(SeekFrom::Start(at))?;
        open.read_exact(&mut bytes)?;
        Ok(bytes)
    };
    read().map_err(|err| format!("{}: {err}", file.display()))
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
    let slow = format!("0 {sectors} delay {device} 0 10");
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
    let (mut sound, mut while_reading) = (0.0, 0.0);
    // How much of each song was readable before the error and wasn't used.
    let mut unused: Vec<f64> = Vec::new();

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
                count("corrections that gave an error, and are there".into());
            }
            if shown != Some(truth[song]) {
                return Err(format!("round {round}: a grid is lost: {shown:?} and not {:?}", truth[song]));
            }
        }
        unsure = None;
        // What Linux still remembers isn't read from the disk.
        run("sync", &[])?;
        forget()?;
        // After that, nobody but the notebook itself makes sure that a correction is on the disk.
        let song = dice.below(mac.songs.len());
        if dice.often(0.5) {
            let grid = Grid { first: dice.between(0.0, 0.6), ..truth[song] };
            correct(&mut book, &ready(&place)?, mac.ids[song], grid)?;
            truth[song] = grid;
            count("corrections just before".into());
        }

        let name = &mac.songs[song].name;
        let file = decks_store::music(&place, reader.song(mac.ids[song])?.0);
        let share = dice.between(0.4, 0.95);
        // The disk gives about 15 MB in each second.
        let bytes = std::fs::metadata(&file).map_err(|err| err.to_string())?.len();
        let when = match round % 3 {
            0 => When::Loaded,
            // Of a small file, Linux has more than half in its memory before the song begins.
            1 if bytes > 500_000 => When::InTheMiddle,
            _ => When::AnyTime,
        };
        let wait = Duration::from_secs_f64(dice.between(0.0, 1.0) * bytes as f64 / 15e6);
        mapped.change(&slow);
        if when == When::InTheMiddle {
            let at = place_of(&file, share, &image)?;
            prepare(&mapped, &format!("0 {at} delay {device} 0 10\n{at} {} error", sectors - at))?;
        } else if when == When::AnyTime {
            prepare(&mapped, &error)?;
        }
        forget()?;
        let mut deck = Pair::new(48_000, 256);
        let beats = Arc::new(Beats::default());
        let memory = &mac.songs[song].sound;
        let rate = f64::from(memory.rate());
        let put_on = |deck: &mut Pair, real: Arc<Track>, twin: Arc<Track>| {
            let on = |track| Loaded { track, beats: Arc::clone(&beats) };
            deck.load(on(real), on(twin))?;
            deck.press(Press::Play)
        };
        let opened = std::thread::scope(|scope| {
            if when == When::AnyTime {
                let mapped = &mapped;
                scope.spawn(move || {
                    std::thread::sleep(wait);
                    change_now(mapped).unwrap();
                });
            }
            // The song goes on the deck at once, and plays while the rest of it is being read. The twin has all of it.
            let opened = match deck_decode::open(&file) {
                Ok(opened) => opened,
                Err(problem) => return Ok(Err(problem)),
            };
            if when == When::InTheMiddle {
                change_now(&mapped)?;
            }
            let track = Arc::clone(&opened.track);
            put_on(&mut deck, Arc::clone(&track), memory.another())?;
            while track.len().is_none() {
                // Not to the place where the file can end: there, the twin goes on.
                if track.decoded() as f64 > deck.status.position + SPARE * rate {
                    deck.play(0.05)?;
                } else {
                    std::thread::sleep(Duration::from_micros(100));
                }
            }
            let (track, outcome) = opened.wait();
            Ok::<_, String>(Ok((track, outcome, deck.seconds())))
        });
        let whole = match opened.map_err(|why| format!("round {round}, {name}, {when:?}: {why}"))? {
            Err(problem) if when == When::Loaded => return Err(format!("round {round}: {name}: {problem}")),
            Err(problem) => {
                count(format!("{when:?}: the song can't be opened: {problem}"));
                false
            }
            Ok((track, outcome, during)) => {
                let (got, right) = (frames(&track), frames(memory));
                let whole = got.len() == right.len();
                if got.len() > right.len() || got[..] != right[..got.len()] {
                    return Err(format!("round {round}: what was read of {name} before the end isn't the song"));
                }
                if outcome.damaged > 0 || !whole && !outcome.cut {
                    return Err(format!("round {round}: {name} is whole: {whole}, but the decoder says {outcome:?}"));
                }
                if whole != (when == When::Loaded) && when != When::AnyTime {
                    return Err(format!("round {round}, {when:?}: {name} is whole: {whole}"));
                }
                if when == When::InTheMiddle {
                    unused.push(share - got.len() as f64 / right.len() as f64);
                }
                count(format!("{when:?}: {}", if whole { "the whole song was read" } else { "a part of it was read" }));
                if !whole {
                    while_reading += during;
                }
                // The same track goes on after the error, on the same deck.
                let left = got.len() as f64 / rate - SPARE - deck.status.position / rate;
                if when == When::Loaded {
                    deck.play(0.5)?;
                } else {
                    deck.play(left.max(0.0))?;
                }
                if !whole {
                    // Its end, which the twin can only have now.
                    put_on(&mut deck, track, Track::from_frames(memory.rate(), &got))?;
                }
                whole
            }
        };

        // Now nothing of the disk can be read, whatever happened before. Sometimes a correction is being saved.
        let grid = Grid { first: dice.between(0.0, 0.6), ..truth[song] };
        if when == When::Loaded {
            prepare(&mapped, &error)?;
            let wait = Duration::from_secs_f64(dice.between(0.0, 0.3));
            let saved = std::thread::scope(|scope| {
                let mapped = &mapped;
                scope.spawn(move || {
                    std::thread::sleep(wait);
                    change_now(mapped).unwrap();
                });
                ready(&place).and_then(|ready| correct(&mut book, &ready, mac.ids[song], grid))
            });
            if saved.is_ok() {
                truth[song] = grid;
                count("corrections saved while the disk went".into());
            } else {
                unsure = Some((song, grid));
                count("corrections that gave an error while the disk went".into());
            }
        }
        mapped.change(&error);
        forget()?;
        count(format!("{when:?}: rounds"));
        if deck_decode::open(&file).is_ok() {
            return Err(format!("round {round}: a song was read from a disk that is gone"));
        }
        // What the player still knows of the stick must not help it to save.
        let known = &reader.library;
        let what = What::Grid(Some(Grid { first: 0.7, ..grid }));
        let saved = ready(&place).and_then(|ready| {
            let saved = book.correct(&ready, known, &reader.newer, mac.ids[song], what, known.decoder);
            saved.map_err(|problem| problem.to_string())
        });
        if saved.is_ok() {
            return Err(format!("round {round}: a correction was saved on a disk that is gone"));
        }
        count("corrections refused on a disk that is gone".into());

        // The rest of the song, to its end, and one second more.
        let left = deck.length().map_or(0.0, |length| length + 1.0 - deck.status.position / rate);
        deck.play(left.max(0.0)).map_err(|why| format!("round {round}, {name}, {when:?}: {why}"))?;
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
    text += &format!("  {while_reading:6.1} seconds played while a song was being read that the disk then cut\n");
    let far = unused.iter().map(|part| part.abs()).fold(0.0, f64::max);
    text += &format!("  at most {:.2}% of a song between the error and the end of its sound\n", far * 100.0);
    // A test in which nothing of this happened proves nothing.
    let some = |what: &str| counts.get(what).copied().unwrap_or(0) as u64;
    if rounds >= 30
        && (some("InTheMiddle: a part of it was read") < rounds / 6
            || some("AnyTime: a part of it was read") < rounds / 12
            || some("corrections saved while the disk went") == 0
            || some("corrections that gave an error while the disk went") == 0
            || some("whole songs played to the end without the disk") < rounds / 3
            || while_reading == 0.0)
    {
        return Err(format!("too little happened:\n{text}"));
    }
    if far > 0.02 {
        return Err(format!("the sound doesn't end where the disk did:\n{text}"));
    }
    Ok(text)
}
