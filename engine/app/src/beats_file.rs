//! The small text file next to a track, that says where its beats are.
//!
//! ```text
//! bpm 124.5
//! first 0.35
//! bar 4
//! ```
//!
//! The last line is optional. It says that `first` is the first beat of a bar, and that a bar has 4 beats.

use std::path::{Path, PathBuf};

/// Maximum accepted first beat time, in seconds (24 hours).
pub const MAX_FIRST_SECONDS: f64 = 86_400.0;

/// Beats in a bar.
pub const BAR: f64 = 4.0;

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
}

impl BeatsFile {
    /// True when the beat at this time, in seconds, is the first one of a bar.
    pub fn starts_bar(&self, time: f64) -> bool {
        let beat = ((time - self.first) * self.bpm / 60.0).round();
        self.bar && beat.rem_euclid(BAR) == 0.0
    }
}

/// Where the file of a track is: in the same folder, with the same name and `.beats.txt` instead of the extension.
/// `Song.mp3` has `Song.beats.txt`.
pub fn path_for(track: &Path) -> PathBuf {
    let Some(stem) = track.file_stem() else {
        return track.to_path_buf();
    };
    let mut name = stem.to_os_string();
    name.push(".beats.txt");
    match track.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(name),
        _ => PathBuf::from(name),
    }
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

    for (idx, raw_line) in normalized.split('\n').enumerate() {
        let line_no = idx + 1;
        let without_comment = match raw_line.split_once('#') {
            Some((before, _)) => before,
            None => raw_line,
        };
        let line = without_comment.trim();
        if line.is_empty() {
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
        (Some(bpm), Some(first)) => Ok(BeatsFile { bpm, first, bar }),
        (None, None) => Err("missing 'bpm' and 'first' lines; write 'bpm 124.5' and 'first 0.35'".into()),
        (None, Some(_)) => Err("missing 'bpm' line; add a line like 'bpm 124.5'".into()),
        (Some(_), None) => Err("missing 'first' line; add a line like 'first 0.35'".into()),
    }
}

/// The text of the file. [`parse`] gives back exactly the same numbers.
pub fn write(beats: &BeatsFile) -> String {
    let first = if beats.first == 0.0 { 0.0 } else { beats.first };
    let bar = if beats.bar { "bar 4\n" } else { "" };
    format!("bpm {}\nfirst {first}\n{bar}", beats.bpm)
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
    fn path_for_replaces_extension_and_keeps_folder() {
        assert_eq!(path_for(Path::new("Song.mp3")), PathBuf::from("Song.beats.txt"));
        assert_eq!(path_for(Path::new("/music/Artist - Song.flac")), PathBuf::from("/music/Artist - Song.beats.txt"));
        assert_eq!(path_for(Path::new("a.b.c.wav")), PathBuf::from("a.b.c.beats.txt"));
        assert_eq!(path_for(Path::new("no_ext")), PathBuf::from("no_ext.beats.txt"));
        assert_eq!(path_for(Path::new("/dir/.hidden")), PathBuf::from("/dir/.hidden.beats.txt"));
    }

    #[test]
    fn parse_accepts_flexible_human_input() {
        let text = "\u{feff}\r\n  # track beats\r\n  FIRST : 0,35 # downbeat\r\n\r\nBPM = 124,5  \r\n";
        let bf = parse(text).unwrap();
        assert_eq!(bf, BeatsFile { bpm: 124.5, first: 0.35, bar: false });

        // Old Mac CR-only line endings.
        let cr_only = "bpm 128\rfirst 0";
        assert_eq!(parse(cr_only).unwrap(), BeatsFile { bpm: 128.0, first: 0.0, bar: false });

        // Compact separators without spaces.
        assert_eq!(parse("bpm:120\nfirst=1.25").unwrap(), BeatsFile { bpm: 120.0, first: 1.25, bar: false });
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
        let beats = BeatsFile { bpm: 120.0, first: 3.1, bar: true };
        let starts: Vec<f64> = (0..10).map(|n| 0.1 + 0.5 * f64::from(n)).filter(|t| beats.starts_bar(*t)).collect();
        assert_eq!(starts, [1.1, 3.1]);
        assert!(!BeatsFile { bar: false, ..beats }.starts_bar(3.1));
    }

    #[test]
    fn write_round_trips_exact_numbers() {
        let cases = [
            BeatsFile { bpm: 1.0, first: 0.0, bar: false },
            BeatsFile { bpm: 124.5, first: 0.35, bar: false },
            BeatsFile { bpm: 124.5, first: 0.35, bar: true },
            BeatsFile { bpm: 1000.0, first: 123.456_789_012_345, bar: false },
            BeatsFile { bpm: 127.999_999_999_999_99, first: 0.000_000_123, bar: false },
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
