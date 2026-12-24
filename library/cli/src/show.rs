//! What the owner reads: one line for each song, and one line that changes while something goes on.

use decks_home::Entry;
use decks_types::{AudioId, Grid, Key, Shown, Song, What};
use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Longer lists only show their beginning.
const FEW: usize = 20;
/// The command changes something, so it goes on when nobody reads what it says.
static WORKS: AtomicBool = AtomicBool::new(false);

pub fn this_works() {
    WORKS.store(true, Ordering::Relaxed);
}

/// Writes one line. When nobody reads any more, as in `decks-library list | head`, a command that only shows something
/// ends without a word.
pub fn say(text: impl std::fmt::Display) {
    if writeln!(std::io::stdout(), "{text}").is_err() && !WORKS.load(Ordering::Relaxed) {
        std::process::exit(0);
    }
}

/// A warning. It also gets through when the answer goes into a file.
pub fn warn(text: impl std::fmt::Display) {
    // There is nobody left to tell when this fails.
    let _ = writeln!(std::io::stderr(), "{text}");
}

/// Tags and names come from anywhere. A sign that moves the cursor or changes the colours must not reach the terminal.
pub fn clean(text: &str) -> String {
    text.chars().map(|sign| if sign.is_control() { ' ' } else { sign }).collect()
}

/// The beginning of a number that is enough to find a song.
pub fn short(id: AudioId) -> String {
    id.to_string()[..8].to_string()
}

pub fn name(song: &Song) -> String {
    match (song.artist.trim(), song.title.trim()) {
        ("", "") => "(a song without a name)".into(),
        ("", title) => clean(title),
        (artist, title) => clean(&format!("{artist} - {title}")),
    }
}

/// "6:12", or "1:02:03".
pub fn time(seconds: f64) -> String {
    let all = seconds.max(0.0).round() as u64;
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// In the units that a Mac shows.
pub fn size(bytes: u64) -> String {
    match bytes as f64 {
        b if b >= 1e9 => format!("{:.1} GB", b / 1e9),
        b if b >= 1e6 => format!("{:.0} MB", b / 1e6),
        b => format!("{:.0} KB", (b / 1e3).ceil()),
    }
}

/// "1 song", "2 songs".
pub fn count(number: usize, what: &str) -> String {
    format!("{number} {what}{}", if number == 1 { "" } else { "s" })
}

pub fn wheel(key: Key) -> String {
    let (number, letter) = key.wheel();
    format!("{number}{letter}")
}

pub fn grid(grid: Option<Grid>) -> String {
    match grid {
        Some(Grid { bpm, first, bar: true }) => format!("{bpm:.2} BPM, a bar begins at {first:.3} s"),
        Some(Grid { bpm, first, bar: false }) => {
            format!("{bpm:.2} BPM, a beat is at {first:.3} s, and nobody knows where the bars begin")
        }
        None => "no steady beat".into(),
    }
}

pub fn key(key: Option<Key>) -> String {
    key.map_or("no key".into(), |key| format!("{} ({key})", wheel(key)))
}

pub fn what(what: &What) -> String {
    match what {
        What::Grid(found) => grid(*found),
        What::Key(found) => key(*found),
        What::Found(_) => "use what the program finds".into(),
    }
}

/// `*` is the owner's word, and `?` is a doubt of the program.
fn mark(by_owner: bool, doubt: bool) -> char {
    match (by_owner, doubt) {
        (true, _) => '*',
        (_, true) => '?',
        _ => ' ',
    }
}

/// One song in a list.
pub fn line(song: &Song, shown: &Shown) -> String {
    let bpm = shown.grid.map_or("-".into(), |grid| format!("{:.2}", grid.bpm));
    format!(
        "{}  {bpm:>6}{}  {:>3}{}  {:>7}  {}",
        short(song.id),
        mark(shown.grid_by_owner, shown.beats_doubt),
        shown.key.map_or("-".into(), wheel),
        mark(shown.key_by_owner, shown.key_doubt),
        time(song.seconds),
        name(song)
    )
}

/// A song with something behind it.
pub fn noted(song: &Song, shown: &Shown, notes: &[String]) -> String {
    let notes = if notes.is_empty() { String::new() } else { format!("   [{}]", notes.join("; ")) };
    format!("{}{notes}", line(song, shown))
}

/// The beginning of a list of things that went wrong, or nothing when it is empty.
pub fn few(what: &str, thing: &str, mut all: Vec<String>) {
    let more = all.len().saturating_sub(FEW);
    if more > 0 {
        let number = count(all.len(), thing);
        all.truncate(FEW);
        list(&number, what, &all);
        return say(format!("    and {more} more"));
    }
    every(what, thing, all);
}

/// The whole list, for what nobody can look up later.
pub fn every(what: &str, thing: &str, all: Vec<String>) {
    list(&count(all.len(), thing), what, &all);
}

fn list(number: &str, what: &str, all: &[String]) {
    if !all.is_empty() {
        say(format!("  {number} {what}:"));
        all.iter().for_each(|one| say(format!("    {}", clean(one))));
    }
}

/// Why the owner should look at a song.
pub fn reasons(entry: &Entry) -> Vec<String> {
    let mut all = doubts(&entry.song, &entry.shown);
    for (name, why) in &entry.missing {
        if let Some(why) = why {
            all.push(format!("no {name}: {}", clean(why)));
        }
    }
    all
}

/// The reasons that are also known on a stick.
pub fn doubts(song: &Song, shown: &Shown) -> Vec<String> {
    let mut all = Vec::new();
    let mut add = |yes: bool, text: &str| all.extend(yes.then(|| text.to_string()));
    match shown.grid {
        None => add(shown.beats_doubt, "no steady beat found"),
        Some(grid) => {
            add(shown.beats_doubt, "the beats may be wrong");
            add(shown.bar_doubt && grid.bar, "the first beat of the bar may be wrong");
            add(shown.bar_doubt && !grid.bar, "the first beat of the bar isn't known");
        }
    }
    add(shown.grid_disagrees, "two devices disagree about the beats");
    add(shown.key_disagrees, "two devices disagree about the key");
    add(shown.grid_other_decoder, "you corrected the beats with an older version, so listen again");
    add(song.damage.cut, "the file stops too early");
    if song.damage.silent > 0.0 {
        all.push(format!("{:.1} s of the file are damaged, and silent", song.damage.silent));
    }
    all
}

/// One line that changes while something goes on. When nobody watches, it stays quiet.
pub struct Progress {
    watched: bool,
    last: Option<Instant>,
    start: Option<(Instant, u64)>,
}

impl Progress {
    pub fn new() -> Progress {
        Progress { watched: std::io::stderr().is_terminal(), last: None, start: None }
    }

    /// At most ten times a second.
    pub fn tell(&mut self, text: impl FnOnce() -> String) {
        if self.watched && self.last.is_none_or(|last| last.elapsed() > Duration::from_millis(100)) {
            // A longer line would begin a new one, and then it couldn't be written over.
            let text: String = clean(&text()).chars().take(78).collect();
            let _ = write!(std::io::stderr(), "\r\x1b[2K{text}").and_then(|()| std::io::stderr().flush());
            self.last = Some(Instant::now());
        }
    }

    /// How long it still takes, when the rest is as fast as what was done since the first call.
    pub fn left(&mut self, done: u64, of: u64) -> String {
        let (start, before) = *self.start.get_or_insert((Instant::now(), done));
        let (gone, now) = (start.elapsed().as_secs_f64(), done.saturating_sub(before));
        if gone < 10.0 || now == 0 {
            return String::new();
        }
        match gone / now as f64 * of.saturating_sub(done) as f64 / 60.0 {
            left if left < 1.0 => ", less than a minute left".into(),
            left if left < 90.0 => format!(", about {} left", count(left.ceil() as usize, "minute")),
            left => format!(", about {:.0} hours left", (left / 60.0).ceil()),
        }
    }

    /// Takes the line away.
    pub fn end(&mut self) {
        if self.last.take().is_some() {
            let _ = write!(std::io::stderr(), "\r\x1b[2K").and_then(|()| std::io::stderr().flush());
        }
        self.start = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_easy_to_read() {
        assert_eq!([time(372.4), time(59.6), time(3723.0)], ["6:12", "1:00", "1:02:03"]);
        assert_eq!([size(1), size(8_400_000), size(12_345_000_000)], ["1 KB", "8 MB", "12.3 GB"]);
        assert_eq!([count(1, "song"), count(0, "song")], ["1 song", "0 songs"]);
    }

    #[test]
    fn a_tag_cant_steer_the_terminal() {
        assert_eq!(clean("a\x1b[2Jb\nc\u{9b}d"), "a [2Jb c d");
    }
}
