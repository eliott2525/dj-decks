//! Where the music and the waveforms are on a stick, and which names they get there: rules S1, S11 and S12.
//!
//! Each file is in one of 256 folders, named after the first two signs of the id. In FAT32, a folder is a list that is
//! read from its start, and a long name takes up to ten entries of it. One folder can't hold more than 65,536 entries.
//! With 50,000 songs, each of the 256 folders has about 200 files and 2,000 entries.

use decks_stick::FOLDER;
use decks_types::{AudioId, Song};
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

pub const MUSIC: &str = "MUSIC";
pub const WAVES: &str = "WAVES";
/// A waveform has two possible places. A new drawing of a song goes to the free one, and only then the old one is taken
/// away. So a power cut leaves one of them whole.
const WAVE_ENDINGS: [&str; 2] = ["WVF", "WV2"];

/// The artist and the title take at most this many bytes. So the whole name has less than 150, and it can also be copied
/// to all other kinds of disks. A long artist leaves room for the title.
const TEXT: usize = 120;
const ARTIST: usize = 50;

/// Windows keeps these names for itself.
const KEPT: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];

/// Where the music of a song goes, inside `DECKS`: `MUSIC/3F/Artist - Title [3fa9c04d].mp3`. `file` is the one on the
/// Mac, and gives the ending. `copy` is 1, or more when another song has this place already.
pub fn music(song: &Song, file: &Path, copy: u32) -> String {
    let id = song.id.to_string();
    let artist = clean(&song.artist, ARTIST);
    let title = clean(&song.title, TEXT - if artist.is_empty() { 0 } else { artist.len() + 3 });
    let text = match (artist.is_empty(), title.is_empty()) {
        (false, false) => format!("{artist} - {title}"),
        (true, true) => "Song".to_string(),
        _ => artist + &title,
    };
    let start = if is_kept(&text) { "_" } else { "" };
    let number = if copy > 1 { format!("-{copy}") } else { String::new() };
    let ending = file.extension().map(|ending| ending.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let ending: String = ending.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
    let ending = if ending.is_empty() { "audio" } else { &ending };
    format!("{MUSIC}/{}/{start}{text} [{}{number}].{ending}", folder(&id), &id[..8])
}

/// The two places that the waveform of a song can have, inside `DECKS`.
pub fn waves(id: AudioId) -> [String; 2] {
    let id = id.to_string();
    WAVE_ENDINGS.map(|ending| format!("{WAVES}/{}/{id}.{ending}", folder(&id)))
}

fn folder(id: &str) -> String {
    id[..2].to_ascii_uppercase()
}

/// The place in a library, from the top of the stick.
pub fn from_top(inside: &str) -> String {
    format!("{FOLDER}/{inside}")
}

/// Two names with the same key are the same file. FAT32 and exFAT don't tell large and small letters apart, and a Mac
/// can give a name back with its accents written in another way.
pub fn key(place: &str) -> String {
    place.nfc().flat_map(char::to_lowercase).collect()
}

/// The key of a place that a library has. `None` when it is outside of our folder, so it isn't ours.
pub fn key_from_top(place: &str) -> Option<String> {
    key(place).strip_prefix(&key(&from_top(""))).map(str::to_string)
}

/// Whether we could have written this file. Nothing else is ever taken away.
pub fn is_ours(kind: &str, folder: &str, name: &str) -> bool {
    let name: String = name.nfc().collect();
    let hex = |text: &str| text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let Some((stem, ending)) = name.rsplit_once('.') else { return false };
    let id = if kind == WAVES {
        if !WAVE_ENDINGS.contains(&ending) || stem.len() != 32 {
            return false;
        }
        stem
    } else {
        let Some((text, tag)) = stem.strip_suffix(']').and_then(|stem| stem.rsplit_once(" [")) else { return false };
        let (id, number) = tag.split_once('-').unwrap_or((tag, "2"));
        let number_fits = number.parse::<u32>().is_ok_and(|parsed| parsed > 1 && parsed.to_string() == number);
        let ending_fits =
            (1..=8).contains(&ending.len()) && ending.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if id.len() != 8 || !number_fits || !ending_fits || text.is_empty() || clean(text, TEXT + 1) != text {
            return false;
        }
        id
    };
    hex(id) && folder.len() == 2 && id.get(..2).is_some_and(|start| start.eq_ignore_ascii_case(folder))
}

/// Tags can hold anything. This gives a text without the signs that FAT32, exFAT, macOS or Linux refuse, with at most
/// this many bytes, without dots and spaces at its ends, and with accents written in one way (NFC).
fn clean(text: &str, most: usize) -> String {
    let mut clean = String::new();
    for sign in text.nfc() {
        let sign = match sign {
            c if c.is_whitespace() => ' ',
            // Signs that nobody sees, and signs that turn the direction of a text around.
            '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' => {
                continue;
            }
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            // macOS uses this private range for the signs above.
            '\u{e000}'..='\u{f8ff}' | '\u{fff0}'..='\u{ffff}' => '_',
            // Linux can refuse signs that take two units of UTF-16, like emojis. It depends on how the disk is mounted.
            '\u{10000}'.. => '_',
            c if c.is_control() => '_',
            c => c,
        };
        if clean.len() + sign.len_utf8() > most {
            break;
        }
        if sign != ' ' || !clean.ends_with(' ') {
            clean.push(sign);
        }
    }
    // A name that starts with a dot is hidden, and the end is only for looks: more always comes after it.
    clean.trim_matches([' ', '.']).to_string()
}

fn is_kept(text: &str) -> bool {
    let start = text.split('.').next().unwrap_or(text).trim_end().to_lowercase();
    let numbered = start.strip_prefix("com").or(start.strip_prefix("lpt"));
    KEPT.contains(&start.as_str())
        || numbered.is_some_and(|rest| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up;

    fn named(artist: &str, title: &str, file: &str) -> String {
        let song = Song {
            id: AudioId([0x3f; 16]),
            artist: artist.into(),
            title: title.into(),
            ..made_up::library(1, 1).songs.remove(0)
        };
        music(&song, Path::new(file), 1)
    }

    /// Rule S12.
    #[test]
    fn names_that_every_disk_takes() {
        for (artist, title, file, wanted) in [
            ("Zorvane", "One", "x.MP3", "Zorvane - One [3f3f3f3f].mp3"),
            ("", "One", "x.flac", "One [3f3f3f3f].flac"),
            ("Zorvane", "", "x.wav", "Zorvane [3f3f3f3f].wav"),
            ("", "...", "noending", "Song [3f3f3f3f].audio"),
            ("AC/DC", "Who? \"Me\": <a|b>*\\", "x.mp3", "AC_DC - Who_ _Me__ _a_b___ [3f3f3f3f].mp3"),
            ("../..", "../../etc/passwd", "x.mp3", "_ - _.._etc_passwd [3f3f3f3f].mp3"),
            ("", "CON", "x.mp3", "_CON [3f3f3f3f].mp3"),
            ("", "nul.txt", "x.mp3", "_nul.txt [3f3f3f3f].mp3"),
            ("", "Com7.x", "x.mp3", "_Com7.x [3f3f3f3f].mp3"),
            ("", "Compact", "x.mp3", "Compact [3f3f3f3f].mp3"),
            (" .E\u{301}te\u{301}. ", "a\u{0}b\n  c\u{a0}d. ", "x.mp3", "Été - a_b c d [3f3f3f3f].mp3"),
            ("\u{202e}x\u{feff}", "🎧 \u{f022}", "x.m/p:3", "x - _ _ [3f3f3f3f].audio"),
        ] {
            let place = named(artist, title, file);
            assert_eq!(place, format!("MUSIC/3F/{wanted}"));
            assert!(is_ours(MUSIC, "3f", place.rsplit('/').next().unwrap()), "{place}");
        }
    }

    /// Rule S12, with every sign of Unicode and with very long names.
    #[test]
    fn any_sign_in_a_tag() {
        let all: Vec<char> = (0..=0x3_ffff).filter_map(char::from_u32).collect();
        for signs in all.chunks(7) {
            let text: String = signs.iter().collect();
            for (artist, title) in [(text.as_str(), ""), ("", text.as_str()), (&text.repeat(90), &text.repeat(90))] {
                let place = named(artist, title, "x.mp3");
                let name = place.strip_prefix("MUSIC/3F/").unwrap();
                assert!(name.len() < 150 && name.nfc().eq(name.chars()), "{name}");
                let refused = |c: char| "\\/:*?\"<>|".contains(c) || c.is_control() || c.len_utf16() > 1;
                assert!(!name.contains(refused) && !name.starts_with([' ', '.']), "{name}");
                assert!(is_ours(MUSIC, "3F", name), "{name}");
                // As a Mac can give it back.
                assert!(is_ours(MUSIC, "3F", &name.nfd().collect::<String>()), "{name}");
            }
        }
    }

    /// Rule S10: only names with exactly our form are taken away.
    #[test]
    fn what_is_ours() {
        for (kind, folder, name, wanted) in [
            (MUSIC, "3F", "A - B [3f000000].mp3", true),
            (MUSIC, "3F", "A - B [3f000000-2].mp3", true),
            (MUSIC, "3F", "A - B [3f000000-12].mp3", true),
            (MUSIC, "3F", "A - B [3f000000-1].mp3", false),
            (MUSIC, "3F", "A - B [3f000000-02].mp3", false),
            (MUSIC, "3F", "A - B [3f000000-+2].mp3", false),
            (MUSIC, "3F", "A - B [3F000000].mp3", false),
            (MUSIC, "3F", "A - B [3f00000].mp3", false),
            (MUSIC, "3E", "A - B [3f000000].mp3", false),
            (MUSIC, "3F", "._A - B [3f000000].mp3", false),
            (MUSIC, "3F", "A - B.mp3", false),
            (MUSIC, "3F", "A - B [3f000000].mp3.part", false),
            (MUSIC, "3F", "A - B [3f000000].MP3", false),
            (MUSIC, "3F", " [3f000000].mp3", false),
            (MUSIC, "3F", "A - B [3f000000] .mp3", false),
            (WAVES, "3F", "3f3f3f3f3f3f3f3f3f3f3f3f3f3f3f3f.WVF", true),
            (WAVES, "3F", "3f3f3f3f3f3f3f3f3f3f3f3f3f3f3f3f.WV2", true),
            (WAVES, "3F", "3f3f3f3f3f3f3f3f3f3f3f3f3f3f3f3f.TXT", false),
            (WAVES, "00", "3f3f3f3f3f3f3f3f3f3f3f3f3f3f3f3f.WVF", false),
            (WAVES, "3F", "A - B [3f000000].mp3", false),
        ] {
            assert_eq!(is_ours(kind, folder, name), wanted, "{name}");
        }
    }

    #[test]
    fn large_letters_and_accents_make_no_other_file() {
        assert_eq!(key("MUSIC/3F/ÉTÉ.mp3"), key("music/3f/e\u{301}te\u{301}.MP3"));
        assert_eq!(key_from_top("DECKS/MUSIC/x"), Some("music/x".into()));
        assert_eq!(key_from_top("Music/x"), None);
    }
}
