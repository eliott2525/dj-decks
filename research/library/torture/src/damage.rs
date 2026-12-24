//! Damages the files of a stick, and counts how often that is noticed. This needs no disk of its own.

use crate::Options;
use crate::dice::Dice;
use crate::judge::which;
use crate::ways::{self, Way};
use crate::work::{Known, Series, Step};
use library_store::Problem;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

type Files = BTreeMap<String, Vec<u8>>;

fn files(folder: &Path) -> Files {
    let all = fs::read_dir(folder).unwrap().map(|file| file.unwrap());
    all.map(|file| (file.file_name().to_string_lossy().into_owned(), fs::read(file.path()).unwrap())).collect()
}

const KINDS: [&str; 8] =
    ["1 bit", "8 bytes", "cut", "longer", "zeros, 4 KB", "zeros, 128 KB", "missing", "from another age"];

/// One damaged content of this file, or `None` when it is missing. `old` are its contents from before.
fn damaged(dice: &mut Dice, kind: &str, content: &[u8], old: &[Vec<u8>]) -> Option<Vec<u8>> {
    let mut wrong = content.to_vec();
    let mut zeros = |size: usize| {
        let at = dice.below(content.len().div_ceil(size)) * size;
        let end = (at + size).min(content.len());
        wrong[at.min(end)..end].fill(0);
    };
    match kind {
        "zeros, 4 KB" => zeros(4096),
        "zeros, 128 KB" => zeros(128 << 10),
        "1 bit" if !content.is_empty() => wrong[dice.below(content.len())] ^= 1 << dice.below(8),
        "8 bytes" if !content.is_empty() => (0..8).for_each(|_| wrong[dice.below(content.len())] = dice.next() as u8),
        "cut" => wrong.truncate(dice.below(content.len())),
        "longer" => (0..=dice.below(5000)).for_each(|_| wrong.push(dice.next() as u8)),
        "from another age" if !old.is_empty() => return Some(old[dice.below(old.len())].clone()),
        "missing" => return None,
        _ => {}
    }
    Some(wrong)
}

struct Damage<'a> {
    way: &'a Way,
    series: &'a Series,
    stick: PathBuf,
}

impl Damage<'_> {
    fn put(&self, name: &str, content: Option<&Vec<u8>>) {
        let path = self.stick.join("DECKS").join(name);
        match content {
            Some(content) => fs::write(path, content).unwrap(),
            None => fs::remove_file(path).unwrap(),
        }
    }

    fn library(&self, last: usize) -> &'static str {
        match catch_unwind(AssertUnwindSafe(|| self.way.shelf.read(&self.stick))) {
            Err(_) => "PANIC",
            Ok(Err(Problem::Nothing)) => "says that there is nothing",
            Ok(Err(_)) => "says damaged",
            Ok(Ok(read)) => match (which(&read.library, &self.series.libraries), read.older) {
                (None, _) => "WRONG: never published",
                (Some(at), false) if at == last => "right",
                (Some(at), true) if at == last => "right, with a warning",
                (Some(_), true) => "an older one, and it says so",
                (Some(_), false) => "WRONG: an older one, without a word",
            },
        }
    }

    fn corrections(&self, expect: &crate::work::Expect) -> &'static str {
        match catch_unwind(AssertUnwindSafe(|| self.way.notes.read(&self.stick))) {
            Err(_) => "PANIC",
            Ok(Err(_)) => "an error",
            Ok(Ok(now)) => {
                let made = |c| self.series.steps.iter().any(|step| matches!(step, Step::Add(one) if one == c));
                let all = expect.must.iter().all(|c| now.all.contains(c));
                match (now.all.iter().all(made), all, now.damaged > 0) {
                    (false, ..) => "WRONG: never made",
                    (_, true, false) => "right",
                    (_, true, true) => "right, with a warning",
                    (_, false, true) => "some are lost, and it says so",
                    (_, false, false) => "WRONG: some are lost, without a word",
                }
            }
        }
    }
}

pub fn damage(options: &Options) -> bool {
    let (way, series) = (ways::way(options.way()), options.series());
    let stick = std::env::temp_dir().join(format!("library-torture-damage-{}", std::process::id()));
    let _ = fs::remove_dir_all(&stick);
    fs::create_dir_all(&stick).unwrap();
    let mut ages: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
    for step in &series.steps {
        series.take(&way, step, &stick).unwrap();
        for (name, content) in files(&stick.join("DECKS")) {
            let all = ages.entry(name).or_default();
            if all.last() != Some(&content) {
                all.push(content);
            }
        }
    }
    let expect = series.expect(&Known::default(), 0, series.steps.len(), false);
    let last = expect.last.unwrap();
    let test = Damage { way: &way, series: &series, stick };
    let whole = files(&test.stick.join("DECKS"));
    assert_eq!((test.library(last), test.corrections(&expect)), ("right", "right"));

    let (mut dice, rounds) = (Dice(options.number("seed", 1) as u64), options.number("rounds", 300));
    let mut result: BTreeMap<(&str, &str, &str), BTreeMap<&str, usize>> = BTreeMap::new();
    let of_notes = |name: &str| name.len() == 11 && name.as_bytes()[8] == b'.';
    // Which files give a wrong answer together.
    let mut wrong = BTreeSet::new();
    let names: Vec<(&String, bool)> = whole.keys().map(|name| (name, of_notes(name))).collect();
    let mut one = |what: &'static str, kind: &'static str, hurt: &[&String], dice: &mut Dice| {
        let mut changed = false;
        for name in hurt {
            let old: Vec<Vec<u8>> = ages[*name].iter().filter(|old| **old != whole[*name]).cloned().collect();
            let hurt = damaged(dice, kind, &whole[*name], &old);
            changed |= hurt.as_ref() != Some(&whole[*name]);
            test.put(name, hurt.as_ref());
        }
        if changed {
            let notes = of_notes(hurt[0]);
            let seen = if notes { test.corrections(&expect) } else { test.library(last) };
            let part = if notes { "corrections" } else { "library" };
            *result.entry((part, what, kind)).or_default().entry(seen).or_default() += 1;
            if seen.contains("WRONG") {
                wrong.insert(format!("{kind}, {hurt:?}: {seen}"));
            }
        }
        hurt.iter().for_each(|name| test.put(name, Some(&whole[*name])));
    };
    for kind in KINDS {
        for (name, _) in &names {
            (0..if kind == "missing" { 1 } else { rounds }).for_each(|_| one("one file", kind, &[name], &mut dice));
        }
        // Two files of the same kind at once.
        for notes in [false, true] {
            let same: Vec<&String> = names.iter().filter(|(_, is)| *is == notes).map(|(name, _)| *name).collect();
            let pairs = same.iter().enumerate().flat_map(|(i, a)| same[i + 1..].iter().map(move |b| [*a, *b]));
            // Those of two players have nothing to do with each other.
            for pair in pairs.filter(|[a, b]| !notes || a[..8] == b[..8]) {
                (0..if kind == "missing" { 1 } else { rounds }).for_each(|_| one("two files", kind, &pair, &mut dice));
            }
        }
    }
    assert_eq!((test.library(last), test.corrections(&expect)), ("right", "right"));
    fs::remove_dir_all(&test.stick).unwrap();

    println!("| {}, {} files | damage | what `read` gives |", options.way(), whole.len());
    let mut good = true;
    for ((part, what, kind), all) in &result {
        let text: Vec<String> = all.iter().map(|(what, count)| format!("{what}: {count}")).collect();
        println!("| {part}, {what} | {kind} | {} |", text.join("; "));
        // Rule 28 speaks of one file. What two damaged files do is only counted.
        let bad = |key: &str| key.contains("WRONG") || *part == "library" && key == "right, with a warning";
        good &= !all.keys().any(|key| *key == "PANIC" || *what == "one file" && bad(key));
    }
    wrong.iter().take(40).for_each(|text| println!("    {text}"));
    good || options.way() != "own-copies"
}

/// Some files can't be read while a library is published and a correction added, and can be read again later. That is
/// what a short read error does. It is made with the rights of the files (only writing), so it can't run as root.
pub fn unread(options: &Options) -> bool {
    let (way, series) = (ways::way(options.way()), options.series());
    let stick = std::env::temp_dir().join(format!("library-torture-unread-{}", std::process::id()));
    let mut result: BTreeMap<(&str, String), Vec<String>> = BTreeMap::new();
    let mut good = true;
    // All steps before the last `publish`, `add` or `clear`, and then that one with files that can't be read.
    for what in ["`publish`", "`add`", "`clear`"] {
        let of_part = |step: &Step| match step {
            Step::Publish(_) => what == "`publish`",
            Step::Add(_) => what == "`add`",
            Step::Clear(..) => what == "`clear`",
            _ => false,
        };
        let notes = what != "`publish`";
        let last = series.steps.iter().rposition(of_part).unwrap();
        let start = || {
            let _ = fs::remove_dir_all(&stick);
            fs::create_dir_all(&stick).unwrap();
            series.steps[..last].iter().for_each(|step| series.take(&way, step, &stick).unwrap());
            files(&stick.join("DECKS"))
        };
        let player = match &series.steps[last] {
            Step::Add(correction) => format!("{:08X}.", correction.by.0),
            Step::Clear(device, _) => format!("{:08X}.", device.0),
            _ => String::new(),
        };
        let is_note = |name: &str| name.len() == 11 && name.as_bytes()[8] == b'.';
        let names: Vec<String> =
            start().into_keys().filter(|name| is_note(name) == notes && name.starts_with(&player)).collect();
        for mask in 1..1_usize << names.len() {
            let hurt: Vec<&String> =
                names.iter().enumerate().filter(|(i, _)| mask >> i & 1 == 1).map(|(_, n)| n).collect();
            let before = start();
            let rights = |mode| {
                for name in &hurt {
                    fs::set_permissions(stick.join("DECKS").join(name), fs::Permissions::from_mode(mode)).unwrap();
                }
            };
            rights(0o200);
            assert!(
                fs::read(stick.join("DECKS").join(hurt[0])).is_err(),
                "root can read everything: run it without sudo"
            );
            let done = series.take(&way, &series.steps[last], &stick);
            rights(0o600);
            let expect = series.expect(&Known::default(), 0, last + usize::from(done.is_ok()), done.is_err());
            let test = Damage { way: &way, series: &series, stick: stick.clone() };
            let seen = if notes { test.corrections(&expect) } else { test.library(expect.last.unwrap()) };
            let after = files(&stick.join("DECKS"));
            let changed: Vec<&String> = before.keys().filter(|name| before.get(*name) != after.get(*name)).collect();
            // Rule 27b: an error, and nothing is written.
            good &= done.is_err() && changed.is_empty() && seen == "right";
            let said = if done.is_ok() { "says Ok" } else { "gives an error" };
            result
                .entry((what, format!("{said}, later `read` gives: {seen}")))
                .or_default()
                .push(format!("{hurt:?} (wrote {changed:?})"));
        }
    }
    fs::remove_dir_all(&stick).unwrap();
    for ((what, text), cases) in &result {
        println!("| {}, {what} | {} | {text} |", options.way(), cases.len());
        cases.iter().for_each(|case| println!("    {case}"));
    }
    good || options.way() != "own-copies"
}
