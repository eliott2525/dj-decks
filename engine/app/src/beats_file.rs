//! The small text file next to a track, that says where its beats are.
//!
//! ```text
//! bpm 124.5
//! first 0.35
//! bar 4
//! not sure: beats
//! not sure: bar
//! ```
//!
//! The last three lines are optional. `bar 4` says that `first` is the first beat of a bar, and that a bar has 4 beats.
//! `not sure` says that the deck found this but has doubts, and that nobody has looked at it yet.
//!
//! A comment above them says when the beats come from the deck, and whether the AI model has listened to the track.
//! Without it, they come from the owner.

use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

/// Maximum accepted first beat time, in seconds (24 hours).
pub const MAX_FIRST_SECONDS: f64 = 86_400.0;

/// Beats in a bar.
pub const BAR: f64 = 4.0;

/// Who the beats come from. A search never replaces the ones of the owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// Typed, corrected or accepted by hand.
    Owner,
    /// Found by the deck, but the AI model has never listened to this track.
    Deck,
    /// Found by the deck, and the AI model has listened to this track. It may not know the first beat of the bar.
    DeckAndModel,
}

/// The comments that say so in the file. Older versions wrote the first one, up to the first point.
const BY_DECK: &str = "Found by the deck. If you change something here, take this line out.";
const BY_BOTH: &str = "Found by the deck and the AI model.";

/// A steady tempo: how fast, and the time of the first beat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeatsFile {
    /// Beats per minute, from 1 to 1000.
    pub bpm: f64,
    /// Where a beat is, in seconds from the start of the track. From 0 to 86400 (24 hours).
    pub first: f64,
    /// True when `first` is the first beat of a bar of 4. Otherwise it can be any beat, and nobody knows where the bars
    /// start.
    pub bar: bool,
    /// The deck found these beats, but it isn't sure, and nobody has looked at them yet.
    pub doubt_beats: bool,
    /// The same for the first beat of the bar.
    pub doubt_bar: bool,
    pub by: By,
}

impl BeatsFile {
    /// Beats of the owner, without bars, and without a doubt.
    pub const fn new(bpm: f64, first: f64) -> BeatsFile {
        BeatsFile { bpm, first, bar: false, doubt_beats: false, doubt_bar: false, by: By::Owner }
    }

    /// True when the beat at this time, in seconds, is the first one of a bar.
    pub fn starts_bar(&self, time: f64) -> bool {
        let beat = ((time - self.first) * self.bpm / 60.0).round();
        self.bar && beat.rem_euclid(BAR) == 0.0
    }
}

/// Where the file of a track is: in the same folder, with the whole name of the track and `.beats.txt` behind it.
/// `Song.mp3` has `Song.mp3.beats.txt`, and `Song.flac` has another one.
pub fn path_for(track: &Path) -> PathBuf {
    let mut path = track.as_os_str().to_os_string();
    path.push(".beats.txt");
    path.into()
}

/// Where older versions wrote it: `Song.mp3` had `Song.beats.txt`.
fn old_path_for(track: &Path) -> PathBuf {
    let mut name = track.file_stem().unwrap_or_default().to_os_string();
    name.push(".beats.txt");
    track.with_file_name(name)
}

/// Reads the beats of a track, also from a file with the old name when there is no new one. `None` when there is no
/// file at all. The error says in which file, and what to do.
pub fn read(track: &Path) -> Result<Option<BeatsFile>, String> {
    for path in [path_for(track), old_path_for(track)] {
        let name = path.file_name().unwrap_or_default().display();
        match std::fs::read_to_string(&path) {
            Ok(text) => return parse(&text).map(Some).map_err(|err| format!("There is a mistake in {name}: {err}.")),
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(format!("Could not read {name}: {err}.")),
        }
    }
    Ok(None)
}

/// Writes the file of a track. It first writes a new file and then gives it the right name. So a crash or a full disk
/// never leaves half a file, and the old one stays until the new one is complete.
pub fn save(track: &Path, text: &str) -> Result<(), String> {
    let path = path_for(track);
    let mut new = path.clone().into_os_string();
    new.push(".new");
    let write = || {
        let mut file = File::create(&new)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&new, &path)
    };
    write().map_err(|err| {
        let _ = std::fs::remove_file(&new);
        format!("Could not save {}: {err}.", path.file_name().unwrap_or_default().display())
    })
}

/// Reads what the owner wrote. People write these by hand, so it accepts lines in any order, empty lines, comments
/// after `#`, capital letters, spaces anywhere around a word, `:` or `=` between the name and the number, a comma instead
/// of the point, and the line ends of any computer. A name that comes twice or that we don't know, a missing line and a
/// number out of its limits are errors. The error says which line and what to write instead, in plain English.
pub fn parse(text: &str) -> Result<BeatsFile, String> {
    // Strip a UTF-8 BOM if a text editor wrote one at the start.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // Normalize CRLF and lone CR so line endings from any computer give accurate line numbers.
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");

    let mut bpm: Option<f64> = None;
    let mut first: Option<f64> = None;
    let mut bar = false;
    let (mut doubt_beats, mut doubt_bar) = (false, false);
    let mut by = By::Owner;

    for (idx, raw_line) in normalized.split('\n').enumerate() {
        let line_no = idx + 1;
        let (without_comment, comment) = raw_line.split_once('#').unwrap_or((raw_line, ""));
        if comment.trim() == BY_BOTH {
            by = By::DeckAndModel;
        } else if comment.trim().starts_with("Found by the deck.") {
            by = By::Deck;
        }
        let line = without_comment.trim();
        if line.is_empty() {
            continue;
        }

        // People may leave out what isn't sure. Then it is the beats.
        let lower = line.to_ascii_lowercase();
        if let Some(what) = lower.strip_prefix("not sure") {
            match what.trim_start_matches([' ', '\t', ':', '=']) {
                "" | "beats" => doubt_beats = true,
                "bar" => doubt_bar = true,
                _ => return Err(format!("line {line_no}: write 'not sure: beats' or 'not sure: bar'")),
            }
            continue;
        }

        let (key, value) = split_key_value(line, line_no)?;
        match key.to_ascii_lowercase().as_str() {
            "bpm" => {
                if bpm.is_some() {
                    return Err(format!(
                        "line {line_no}: 'bpm' is written more than once; keep only one line like 'bpm 124.5'"
                    ));
                }
                let parsed = parse_number(value).ok_or_else(|| {
                    format!("line {line_no}: expected a number for bpm between 1 and 1000; write e.g. 'bpm 124.5'")
                })?;
                if !(1.0..=1000.0).contains(&parsed) {
                    return Err(format!("line {line_no}: bpm must be between 1 and 1000; write e.g. 'bpm 124.5'"));
                }
                bpm = Some(parsed);
            }
            "first" => {
                if first.is_some() {
                    return Err(format!(
                        "line {line_no}: 'first' is written more than once; keep only one line like 'first 0.35'"
                    ));
                }
                let parsed = parse_number(value).ok_or_else(|| {
                    format!(
                        "line {line_no}: expected a number in seconds for first (0 or more); write e.g. 'first 0.35'"
                    )
                })?;
                if parsed < 0.0 {
                    return Err(format!("line {line_no}: first beat time cannot be below 0; write e.g. 'first 0.35'"));
                }
                if parsed > MAX_FIRST_SECONDS {
                    return Err(format!(
                        "line {line_no}: first beat time is too large (must be at most 86400 seconds); write e.g. 'first 0.35'"
                    ));
                }
                // Avoid storing -0.0 when someone writes "-0".
                first = Some(if parsed == 0.0 { 0.0 } else { parsed });
            }
            "bar" => {
                if bar {
                    return Err(format!(
                        "line {line_no}: 'bar' is written more than once; keep only one line like 'bar 4'"
                    ));
                }
                if parse_number(value) != Some(BAR) {
                    return Err(format!("line {line_no}: a bar can only have 4 beats for now; write 'bar 4'"));
                }
                bar = true;
            }
            _ => {
                return Err(format!(
                    "line {line_no}: unknown word '{key}'; write 'bpm <number>', 'first <seconds>' or 'bar 4'"
                ));
            }
        }
    }

    match (bpm, first) {
        (Some(bpm), Some(first)) => Ok(BeatsFile { bpm, first, bar, doubt_beats, doubt_bar, by }),
        (None, None) => Err("missing 'bpm' and 'first' lines; write 'bpm 124.5' and 'first 0.35'".into()),
        (None, Some(_)) => Err("missing 'bpm' line; add a line like 'bpm 124.5'".into()),
        (Some(_), None) => Err("missing 'first' line; add a line like 'first 0.35'".into()),
    }
}

/// The text of the file. [`parse`] gives back exactly the same numbers.
pub fn write(beats: &BeatsFile) -> String {
    let first = if beats.first == 0.0 { 0.0 } else { beats.first };
    let line = |on: bool, text: &'static str| if on { text } else { "" };
    let bar = line(beats.bar, "bar 4\n");
    let doubt_beats = line(beats.doubt_beats, "not sure: beats\n");
    let doubt_bar = line(beats.doubt_bar, "not sure: bar\n");
    let by = match beats.by {
        By::Owner => String::new(),
        By::Deck => format!("# {BY_DECK}\n"),
        By::DeckAndModel => format!("# {BY_BOTH}\n"),
    };
    format!("{by}bpm {}\nfirst {first}\n{bar}{doubt_beats}{doubt_bar}", beats.bpm)
}

fn split_key_value(line: &str, line_no: usize) -> Result<(&str, &str), String> {
    let key_end = line.find(|c: char| c.is_whitespace() || c == ':' || c == '=').unwrap_or(line.len());
    let key = &line[..key_end];
    if key.is_empty() {
        return Err(format!("line {line_no}: missing name before value; write 'bpm 124.5' or 'first 0.35'"));
    }

    let rest = line[key_end..].trim_start();
    if rest.is_empty() {
        return Err(format!("line {line_no}: missing number after '{key}'; write 'bpm 124.5' or 'first 0.35'"));
    }

    let value = if let Some(after) = rest.strip_prefix(':').or_else(|| rest.strip_prefix('=')) {
        after.trim()
    } else {
        rest.trim()
    };

    if value.is_empty() {
        return Err(format!("line {line_no}: missing number after '{key}'; write 'bpm 124.5' or 'first 0.35'"));
    }
    Ok((key, value))
}

/// Parses a single finite decimal number, accepting a comma as decimal separator.
pub(crate) fn parse_number(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = if trimmed.contains(',') { trimmed.replace(',', ".") } else { trimmed.to_string() };
    let value: f64 = normalized.parse().ok()?;
    value.is_finite().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_track_has_its_own_file() {
        assert_eq!(path_for(Path::new("Song.mp3")), PathBuf::from("Song.mp3.beats.txt"));
        assert_eq!(path_for(Path::new("/music/a.b - c.flac")), PathBuf::from("/music/a.b - c.flac.beats.txt"));
        assert_eq!(path_for(Path::new("no_ext")), PathBuf::from("no_ext.beats.txt"));
        assert_eq!(old_path_for(Path::new("Song.mp3")), PathBuf::from("Song.beats.txt"));
        assert_eq!(old_path_for(Path::new("/music/a.b - c.flac")), PathBuf::from("/music/a.b - c.beats.txt"));
        assert_eq!(old_path_for(Path::new("/dir/.hidden")), PathBuf::from("/dir/.hidden.beats.txt"));
    }

    #[test]
    fn a_doubt_stays_in_the_file() {
        for (beats, bar) in [(true, false), (false, true), (true, true)] {
            let found = BeatsFile { bar: true, doubt_beats: beats, doubt_bar: bar, ..BeatsFile::new(120.0, 0.5) };
            assert_eq!(parse(&write(&found)), Ok(found));
        }
        let by_hand = parse("NOT SURE\nbpm 120\nfirst 0").unwrap();
        assert!(by_hand.doubt_beats && !by_hand.doubt_bar);
        assert!(parse("bpm 120\nfirst 0\nnot sure: tempo").unwrap_err().contains("line 3"));
    }

    #[test]
    fn the_file_says_who_the_beats_come_from() {
        for by in [By::Owner, By::Deck, By::DeckAndModel] {
            let beats = BeatsFile { by, ..BeatsFile::new(120.0, 0.5) };
            assert_eq!(parse(&write(&beats)), Ok(beats));
        }
        // An older version wrote this, and only this for beats of the owner.
        assert_eq!(parse("# Found by the deck.\r\nbpm 120\r\nfirst 0.5\r\n").unwrap().by, By::Deck);
        assert_eq!(parse("bpm 120\nfirst 0.5\n").unwrap().by, By::Owner);
    }

    #[test]
    fn parse_accepts_flexible_human_input() {
        let text = "\u{feff}\r\n  # track beats\r\n  FIRST : 0,35 # downbeat\r\n\r\nBPM = 124,5  \r\n";
        let bf = parse(text).unwrap();
        assert_eq!(bf, BeatsFile::new(124.5, 0.35));

        // Old Mac CR-only line endings.
        let cr_only = "bpm 128\rfirst 0";
        assert_eq!(parse(cr_only).unwrap(), BeatsFile::new(128.0, 0.0));

        // Compact separators without spaces.
        assert_eq!(parse("bpm:120\nfirst=1.25").unwrap(), BeatsFile::new(120.0, 1.25));
    }

    #[test]
    fn parse_rejects_errors_with_line_numbers() {
        let err = parse("bpm 120\nbpm 125\nfirst 0\n").unwrap_err();
        assert!(err.contains("line 2"), "{err}");

        let err = parse("tempo 120\nfirst 0\n").unwrap_err();
        assert!(err.contains("line 1"), "{err}");

        let err = parse("bpm 120\nfirst 0\nbar 3\n").unwrap_err();
        assert!(err.contains("line 3") && err.contains("bar 4"), "{err}");

        let err = parse("bpm 0.5\nfirst 0\n").unwrap_err();
        assert!(err.contains("line 1"), "{err}");

        let err = parse("bpm 1001\nfirst 0\n").unwrap_err();
        assert!(err.contains("line 1"), "{err}");

        let err = parse("bpm 120\nfirst -0.1\n").unwrap_err();
        assert!(err.contains("line 2"), "{err}");

        let err = parse("bpm 120\nfirst 1e308\n").unwrap_err();
        assert!(err.contains("line 2") && err.contains("86400"), "{err}");

        let err = parse("bpm NaN\nfirst 0\n").unwrap_err();
        assert!(err.contains("line 1"), "{err}");

        let err = parse("bpm 120\n").unwrap_err();
        assert!(err.contains("first"), "{err}");

        let err = parse("first 0.5\n").unwrap_err();
        assert!(err.contains("bpm"), "{err}");

        let err = parse("  # empty\n").unwrap_err();
        assert!(err.contains("bpm") && err.contains("first"), "{err}");

        let err = parse("bpm := 120\nfirst 0\n").unwrap_err();
        assert!(err.contains("line 1"), "{err}");
    }

    #[test]
    fn every_fourth_beat_starts_a_bar_also_before_the_first_one() {
        let beats = BeatsFile { bar: true, ..BeatsFile::new(120.0, 3.1) };
        let starts: Vec<f64> = (0..10).map(|n| 0.1 + 0.5 * f64::from(n)).filter(|t| beats.starts_bar(*t)).collect();
        assert_eq!(starts, [1.1, 3.1]);
        assert!(!BeatsFile { bar: false, ..beats }.starts_bar(3.1));
    }

    #[test]
    fn write_round_trips_exact_numbers() {
        let cases = [
            BeatsFile::new(1.0, 0.0),
            BeatsFile::new(124.5, 0.35),
            BeatsFile { bar: true, ..BeatsFile::new(124.5, 0.35) },
            BeatsFile::new(1000.0, 123.456_789_012_345),
            BeatsFile::new(127.999_999_999_999_99, 0.000_000_123),
        ];
        for bf in cases {
            let text = write(&bf);
            let parsed = parse(&text).unwrap();
            assert_eq!(parsed.bpm.to_bits(), bf.bpm.to_bits());
            assert_eq!(parsed.first.to_bits(), bf.first.to_bits());
            assert_eq!(parsed.bar, bf.bar);
        }
    }
}
