//! Damages the files of a stick, and counts how often that is noticed. This needs no disk of its own.

use crate::Options;
use crate::day::{Day, Step, Story, World};
use crate::dice::Dice;
use crate::judge::{self, Class, Expect, FALSE_ALARM, New, Seen};
use crate::ways;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use decks_stick::Ready;

type Files = BTreeMap<String, Vec<u8>>;

/// The files of our folder, without the music and the waveforms.
fn files(stick: &Path) -> Files {
    let Ok(all) = fs::read_dir(stick.join("DECKS")) else { return Files::new() };
    let all = all.map(|file| file.unwrap()).filter(|file| file.file_type().unwrap().is_file());
    all.map(|file| (file.file_name().to_string_lossy().into_owned(), fs::read(file.path()).unwrap())).collect()
}

/// A folder on the computer that goes away at the end.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        let folder = Folder(std::env::temp_dir().join(format!("decks-torture-damage-{}", std::process::id())));
        fs::create_dir_all(folder.0.join("stick")).unwrap();
        folder
    }

    fn stick(&self) -> PathBuf {
        self.0.join("stick")
    }

    fn put(&self, name: &str, content: Option<&Vec<u8>>) {
        let path = self.stick().join("DECKS").join(name);
        match content {
            Some(content) => fs::write(path, content).unwrap(),
            None => fs::remove_file(path).unwrap(),
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const KINDS: [&str; 8] =
    ["1 bit", "8 bytes", "cut", "longer", "zeros, 4 KB", "zeros, 128 KB", "missing", "from another age"];

/// One damaged content of this file, or `None` when it is missing. `old` are its contents from before.
fn damaged(dice: &mut Dice, kind: &str, content: &[u8], old: &[Vec<u8>]) -> Option<Vec<u8>> {
    let mut wrong = content.to_vec();
    let mut zeros = |size: usize| {
        let at = dice.below(content.len().div_ceil(size).max(1)) * size;
        let end = (at + size).min(content.len());
        wrong[at.min(end)..end].fill(0);
    };
    match kind {
        "zeros, 4 KB" => zeros(4096),
        "zeros, 128 KB" => zeros(128 << 10),
        "1 bit" if !content.is_empty() => wrong[dice.below(content.len())] ^= 1 << dice.below(8),
        "8 bytes" if !content.is_empty() => (0..8).for_each(|_| wrong[dice.below(content.len())] = dice.next() as u8),
        "cut" if !content.is_empty() => wrong.truncate(dice.below(content.len())),
        "longer" => (0..=dice.below(5000)).for_each(|_| wrong.push(dice.next() as u8)),
        "from another age" if !old.is_empty() => return Some(old[dice.below(old.len())].clone()),
        "missing" => return None,
        _ => {}
    }
    Some(wrong)
}

fn is_library(name: &str) -> bool {
    name.starts_with("LIB")
}

/// Says in short what a damaged stick gave, and whether that is allowed after damage to one file.
fn verdict(story: &Story, seen: &Seen) -> (String, bool) {
    let (library, older) = match &seen.library {
        (Class::Broken, text) if text.ends_with("and it says so") => {
            let published = seen.read.as_ref().is_some_and(|read| story.libraries.contains(read));
            (if published { "an older one, and it says so" } else { "WRONG: never published" }, true)
        }
        (Class::Broken, text) if text.starts_with("no library") => ("says damaged", false),
        (Class::Broken, text) => (text.as_str(), false),
        (_, text) if text == FALSE_ALARM => ("right, with a warning", false),
        _ => ("right", true),
    };
    let (music, notes) = (&seen.music, &seen.corrections);
    let good = older && !library.starts_with("WRONG") && music.0 == Class::Right && notes.0 < Class::Broken;
    let part = |name: &str, one: &(Class, String)| match one.0 {
        Class::Right => String::new(),
        _ => format!("; {name}: {}", one.1),
    };
    (format!("library: {library}{}{}", part("music", music), part("corrections", notes)), good)
}

/// S8, S10, N1 and N3: after each step of the day, one file is damaged. Whatever `read` gives then was published once,
/// the music that it names is there, and no correction is lost.
pub fn damage(options: &Options) -> bool {
    let (way, folder) = (ways::way(options.way()), Folder::new());
    let (seed, rounds) = (options.number("seed", 1) as u64, options.number("rounds", 4));
    let day = Day::new(seed, &folder.0.join("music"));
    let mut story = Story::new(&day, &*way, World::new(), &folder.0.join("books"));
    let (mut dice, mut ages) = (Dice(seed), BTreeMap::<String, Vec<Vec<u8>>>::new());
    let mut result: BTreeMap<(&str, &str, String), (usize, bool, String)> = BTreeMap::new();
    let mut good = true;
    for (number, step) in day.steps.iter().enumerate() {
        story.step(&Ready::test_folder(&folder.stick()).unwrap()).unwrap();
        let whole = files(&folder.stick());
        for (name, content) in &whole {
            let all = ages.entry(name.clone()).or_default();
            if all.last() != Some(content) {
                all.push(content.clone());
            }
        }
        let last = story.now.library.map(|at| &story.libraries[at]);
        let expect = Expect { last, new: New::No, must: &story.now.must, trying: None, unfinished: false };
        let look = || judge::look(&day, &*way, &folder.stick(), &expect);
        assert_eq!(look().worst(), Class::Right, "{:?}", look().all());
        for (kind, name) in KINDS.iter().flat_map(|kind| whole.keys().map(move |name| (*kind, name))) {
            let old: Vec<Vec<u8>> = ages[name].iter().filter(|old| **old != whole[name]).cloned().collect();
            for _ in 0..if kind == "missing" { 1 } else { rounds } {
                let hurt = damaged(&mut dice, kind, &whole[name], &old);
                if hurt.as_ref() == Some(&whole[name]) {
                    continue;
                }
                folder.put(name, hurt.as_ref());
                let (text, mut allowed) = verdict(&story, &look());
                let part = if is_library(name) { "library" } else { "corrections" };
                // The very first library has no older one behind it. And an old file of corrections is a good file:
                // nothing on the stick says that there was a newer one, but the player has two of them.
                allowed |= is_library(name) && story.libraries.len() == 1 && text.starts_with("library: says damaged");
                let place = format!("step {number} ({step:?}), {name}");
                result.entry((part, kind, text)).or_insert((0, allowed, place)).0 += 1;
                good &= allowed;
            }
            folder.put(name, Some(&whole[name]));
        }
    }
    println!("| {}, seed {seed} | damage to one file | how often | what is read then |", options.way());
    for ((part, kind, text), (count, allowed, place)) in &result {
        let more = if *allowed { String::new() } else { format!(" NOT ALLOWED, first after {place}") };
        println!("| {part} | {kind} | {count} | {text}{more} |");
    }
    good == ways::is_right(options.way())
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for file in fs::read_dir(from).unwrap().map(|file| file.unwrap()) {
        let to = to.join(file.file_name());
        if file.file_type().unwrap().is_dir() { copy(&file.path(), &to) } else { drop(fs::copy(file.path(), to)) }
    }
}

/// S9: some files can't be read while the Mac or a player writes, and can be read again later. That is what a short read
/// error does. It is made with the rights of the files, so it can't run as root.
///
/// With a library that can't be read, `fill` writes nothing. With a file of a player that can't be read, this player
/// writes nothing. But the Mac goes on: `corrections::read` gives what the other files of that player have. Then the
/// file must stay as it is, and nothing may be lost.
pub fn unread(options: &Options) -> bool {
    let (way, folder) = (ways::way(options.way()), Folder::new());
    let day = Day::new(options.number("seed", 1) as u64, &folder.0.join("music"));
    let mut story = Story::new(&day, &*way, World::new(), &folder.0.join("books"));
    let (mut good, mut result) = (true, BTreeMap::<(String, String), usize>::new());
    for step in &day.steps {
        let whole = files(&folder.stick());
        let (part, names): (_, Vec<&String>) = match step {
            Step::Fill { .. } => ("fill", whole.keys().collect()),
            Step::Correct { player, .. } => {
                let of = format!("{:08X}.", crate::day::device(*player).0);
                ("correct", whole.keys().filter(|name| name.starts_with(&of)).collect())
            }
        };
        // Each file, two files of the same kind, and all of them.
        let mut cases: Vec<Vec<&String>> = names.iter().map(|name| vec![*name]).collect();
        for (at, one) in names.iter().enumerate() {
            cases.extend(names[at + 1..].iter().filter(|other| other[..8] == one[..8]).map(|other| vec![*one, *other]));
        }
        cases.push(names);
        for hurt in cases.into_iter().filter(|hurt| !hurt.is_empty()) {
            // On a copy of the stick, because the day goes on without this.
            let stick = folder.0.join("copy");
            let _ = fs::remove_dir_all(&stick);
            copy(&folder.stick(), &stick);
            let rights = |mode| {
                for name in &hurt {
                    fs::set_permissions(stick.join("DECKS").join(name), fs::Permissions::from_mode(mode)).unwrap();
                }
            };
            rights(0o200);
            let hidden = fs::read(stick.join("DECKS").join(hurt[0])).is_err();
            assert!(hidden, "root can read everything: run it without sudo");
            let library = story.now.library.map(|at| story.libraries[at].clone());
            let mut other = Story::new(&day, &*way, story.world_now(), &folder.0.join("copy-books"));
            other = other.goes_on(&story.now, &Seen { read: library, ..Seen::only(Class::Right, String::new()) });
            let done = other.step(&Ready::test_folder(&stick).unwrap());
            rights(0o600);

            let after = files(&stick);
            let (same, untouched) = (after == whole, hurt.iter().all(|name| after.get(*name) == whole.get(*name)));
            let last = other.now.library.map(|at| &other.libraries[at]);
            let expect =
                Expect { last, new: New::No, must: &other.now.must, trying: other.now.trying, unfinished: false };
            let seen = judge::look(&day, &*way, &stick, &expect);
            let may_go_on = part == "fill" && !hurt.iter().any(|name| is_library(name));
            let allowed = untouched && seen.worst() == Class::Right && (may_go_on || done.is_err() && same);
            good &= allowed;

            let said = if let Err(text) = &done { text } else { "Ok" };
            let wrote = match (same, untouched) {
                (true, _) => "nothing was written",
                (false, true) => "the hidden files are untouched",
                (false, false) => "A HIDDEN FILE WAS WRITTEN",
            };
            let lost =
                if seen.worst() == Class::Right { "nothing is lost".into() } else { format!("{:?}", seen.all()) };
            let more = if allowed { "" } else { ". NOT ALLOWED" };
            let of = |library| hurt.iter().filter(|name| is_library(name) == library).count();
            let what = format!("{part}, hidden: {} of the library, {} of players", of(true), of(false));
            *result.entry((what, format!("{said}, {wrote}, {lost}{more}"))).or_default() += 1;
        }
        story.step(&Ready::test_folder(&folder.stick()).unwrap()).unwrap();
    }
    for ((what, text), count) in &result {
        println!("| {}, {what} | {count} | {text} |", options.way());
    }
    good
}
