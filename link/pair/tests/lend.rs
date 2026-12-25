//! What the player with the stick gives, asked directly: only what its own library names, and never a write.
use deck_pair::lend::Lend;
use deck_pair::stand::{Made, Result, close_for_writing, fresh, tree, write_stick};
use deck_wire::{Here, No, PIECE, Shelf, What, Which};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

const SONG: Made = Made { id: 1, title: "Song", first: 0, seconds: 2, beats: true };
const OTHER: Made = Made { id: 2, title: "Other", first: 1_000_000, seconds: 2, beats: true };

fn folder(name: &str) -> Result<PathBuf> {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lend").join(name);
    fresh(&folder)?;
    Ok(folder)
}

/// Asks until the library is read.
fn here(lend: &Lend) -> Result<Here> {
    let begun = Instant::now();
    loop {
        match lend.here() {
            Ok(Some(here)) => return Ok(here),
            Err(No::Reading) if begun.elapsed() < Duration::from_secs(10) => sleep(Duration::from_millis(5)),
            other => return Err(format!("{other:?}").into()),
        }
    }
}

#[test]
fn strange_questions_give_nothing_and_change_nothing() -> Result<()> {
    let folder = folder("strange")?;
    let stick = folder.join("STICK");
    write_stick(&stick, &[SONG])?;
    fs::write(folder.join("PRIVATE"), "nobody asked the owner")?;
    // A stick can't have such a link, but a folder can.
    std::os::unix::fs::symlink(folder.join("PRIVATE"), stick.join("DECKS").join("LINK.1"))?;
    let before = tree(&stick)?;
    close_for_writing(&stick)?;
    let lend = Lend::new(stick.clone());
    let which = here(&lend)?.which;

    let long = "x".repeat(300);
    let names = ["", ".", "..", "../PRIVATE", "../../PRIVATE", "/etc/hostname", "a/b", "a\\b", "\0", "LINK.1", &long];
    for name in names {
        let what = What::Library(name.into());
        assert!(lend.length(which, &what).is_err(), "{name:?}");
        assert!(lend.read(which, &what, 0, PIECE).is_err(), "{name:?}");
    }
    for what in [What::Music([9; 16]), What::Wave([9; 16])] {
        assert_eq!(lend.read(which, &what, 0, 10), Err(No::Unknown));
    }
    assert_eq!(lend.check(which, [9; 16]), Err(No::Unknown));
    for wrong in [Which { number: which.number + 1, ..which }, Which { stick: which.stick ^ 1, ..which }] {
        assert_eq!(lend.files(wrong), Err(No::OtherStick));
        assert_eq!(lend.read(wrong, &What::Music([1; 16]), 0, 10), Err(No::OtherStick));
        assert_eq!(lend.check(wrong, [1; 16]), Err(No::OtherStick));
    }

    // 20,000 questions by chance, always the same ones. Nothing longer than was asked for, and nothing past the end.
    let mut seed = 20_u64;
    let mut chance = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    let files = lend.files(which)?;
    assert!(files.iter().all(|(name, _)| name != "LINK.1"), "{files:?}");
    for _ in 0..20_000 {
        let what = match chance(4) {
            0 => What::Library(files[chance(files.len() as u64) as usize].0.clone()),
            1 => What::Library((0..chance(6)).map(|_| char::from(chance(128) as u8)).collect()),
            2 => What::Music([chance(3) as u8; 16]),
            _ => What::Wave([chance(3) as u8; 16]),
        };
        let place = if chance(8) == 0 { u64::MAX - chance(3) } else { chance(1_000_000) };
        let count = chance(2000) as usize;
        if let Ok(length) = lend.length(which, &what) {
            // A place that no file can have can be an error, and never a wrong answer.
            if let Ok(bytes) = lend.read(which, &what, place, count) {
                assert_eq!(bytes.len() as u64, length.saturating_sub(place).min(count as u64), "{what:?} at {place}");
            }
        } else {
            assert!(lend.read(which, &what, place, count).is_err(), "{what:?}");
        }
    }
    let after = tree(&stick)?;
    assert!(before.iter().zip(&after).all(|(a, b)| (&a.0, a.1, a.2, &a.4) == (&b.0, b.1, b.2, &b.4)));
    assert_eq!(before.len(), after.len());
    Ok(fresh(&folder)?)
}

/// The number of an export decides, and not only the names. A file that is damaged is never called the right one.
#[test]
fn a_new_export_and_a_damaged_file_are_noticed() -> Result<()> {
    let folder = folder("changed")?;
    let stick = folder.join("STICK");
    write_stick(&stick, &[SONG])?;
    let lend = Lend::new(stick.clone());
    let first = here(&lend)?;
    let check = |which, id| -> Result<bool> {
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(10) {
            if let Some(same) = lend.check(which, id)? {
                return Ok(same);
            }
            sleep(Duration::from_millis(5));
        }
        Err("no answer".into())
    };
    assert!(check(first.which, [1; 16])?);

    write_stick(&stick, &[SONG, OTHER])?;
    let second = here(&lend)?;
    assert_ne!(first.which, second.which);
    assert_eq!(lend.read(first.which, &What::Music([1; 16]), 0, 10), Err(No::OtherStick));

    // One byte of the other song is wrong, and its length is right. This hand is the owner's, and not the lender's.
    let place = music(&stick, "Other")?;
    let mut wrong = fs::read(&place)?;
    let middle = wrong.len() / 2;
    wrong[middle] ^= 1;
    fs::write(&place, wrong)?;
    assert!(!check(second.which, [2; 16])?);
    assert!(check(second.which, [1; 16])?);
    Ok(fresh(&folder)?)
}

fn music(stick: &Path, title: &str) -> Result<PathBuf> {
    let is = |place: &Path| {
        place.extension().is_some_and(|ending| ending == "wav") && place.to_string_lossy().contains(title)
    };
    Ok(tree(stick)?
        .into_iter()
        .map(|one| one.0)
        .find(|place| is(place))
        .map(|place| stick.join(place))
        .ok_or("no file")?)
}

/// Two exports with the same two numbers and other songs, as after somebody has copied a whole stick.
#[test]
fn a_copy_of_a_stick_that_was_written_again_is_another_one() -> Result<()> {
    let folder = folder("twins")?;
    let (one, two) = (folder.join("ONE"), folder.join("TWO"));
    for (stick, title) in [(&one, "One"), (&two, "Two")] {
        fs::create_dir_all(stick)?;
        let mut library = decks_store::made_up::library(5, 10);
        library.songs[0].title = title.into();
        decks_store::publish(&decks_store::Ready::test_folder(stick)?, &library)?;
    }
    let (one, two) = (here(&Lend::new(one))?.which, here(&Lend::new(two))?.which);
    assert_eq!((one.stick, one.number), (two.stick, two.number));
    assert_ne!(one, two);
    Ok(fresh(&folder)?)
}

/// However many songs are asked for, one thread reads. It stops when nobody waits any more, also in the middle of a file.
/// And a file that isn't there is looked for once, and not each time.
#[test]
fn many_questions_about_whole_files_keep_one_thread_busy() -> Result<()> {
    let folder = folder("many")?;
    let stick = folder.join("STICK");
    fs::create_dir_all(&stick)?;
    let mut library = decks_store::made_up::library(5, 40);
    for song in &mut library.songs {
        // Files with nothing in them, that take no room on the disk. Reading one takes at least 10 seconds.
        song.size = 64 << 30;
        let place = decks_store::music(&stick, song);
        fs::create_dir_all(place.parent().ok_or("it is in a folder")?)?;
        fs::File::create(place)?.set_len(song.size)?;
    }
    decks_store::publish(&decks_store::Ready::test_folder(&stick)?, &library)?;
    let ids: Vec<_> = library.songs.iter().map(|song| song.id.0).collect();
    fs::remove_file(decks_store::music(&stick, &library.songs[0]))?;
    let lend = Lend::new(stick.clone());
    let which = here(&lend)?.which;

    let begun = Instant::now();
    while lend.check(which, ids[0]) != Err(No::Unknown) {
        assert!(begun.elapsed() < Duration::from_secs(10), "it isn't there");
        sleep(Duration::from_millis(5));
    }
    assert!((0..20).all(|_| lend.check(which, ids[0]) == Err(No::Unknown)), "it was looked for again");

    let threads = || -> Result<usize> {
        let mut many = 0;
        for thread in fs::read_dir("/proc/self/task")? {
            // One can end while this looks at it.
            let name = fs::read_to_string(thread?.path().join("comm")).unwrap_or_default();
            many += usize::from(name.starts_with("deck-lend-check"));
        }
        Ok(many)
    };
    let (mut most, begun) = (0, Instant::now());
    while begun.elapsed() < Duration::from_millis(500) {
        for id in &ids[1..] {
            assert_eq!(lend.check(which, *id), Ok(None));
        }
        most = most.max(threads()?);
    }
    // The other tests of this file run beside it, and have at most one each.
    assert!((1..=4).contains(&most), "{most} threads");
    let left = Instant::now();
    while threads()? > 0 {
        assert!(left.elapsed() < Duration::from_secs(4), "it still reads");
        sleep(Duration::from_millis(20));
    }
    Ok(fresh(&folder)?)
}
