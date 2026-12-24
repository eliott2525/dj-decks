//! A folder of music that nobody prepared (rules F2 and F3). The songs come with the names of their files at once, and
//! their tags follow.

use crate::shared::guarded;
use crate::tags;
use crate::visit::Visit;
use deck_catalogue::{Catalogue, Playlist, Song, SongId};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

const MOST_FILES: usize = 100_000;
const DEEPEST: usize = 32;
/// Other files are looked at too, one after the other, and a folder can have any number of them.
const MOST_ENTRIES: usize = 2_000_000;
/// A name is cut here.
const LONGEST: usize = 500;
/// The endings of files that the decoder may know. What is inside decides later.
const MUSIC: [&str; 9] = ["mp3", "m4a", "mp4", "aac", "flac", "wav", "wave", "aif", "aiff"];

/// A name for the screen: in one line, without signs that nobody sees or that turn the direction of the text around.
pub fn tidy(text: &str) -> String {
    let hidden = |sign: &char| matches!(*sign, '\u{ad}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    // Far more than is needed, and never all of a tag with a million letters.
    let seen = text.trim_start().chars().take(4 * LONGEST).filter(|sign| !hidden(sign));
    let plain: String = seen.map(|sign| if sign.is_control() { ' ' } else { sign }).collect();
    let mut plain: String = plain.trim().chars().take(LONGEST).collect();
    plain.truncate(plain.trim_end().len());
    plain
}

/// Tells the screen about more songs now and then. Sorting all of them again takes a moment, so it is done less often the
/// longer that takes.
struct Teller<'a> {
    visit: &'a Visit,
    last: Instant,
    wait: Duration,
}

impl Teller<'_> {
    fn tell(&mut self, all: &All, whole: bool) {
        if !whole && self.last.elapsed() < self.wait {
            return;
        }
        let begun = Instant::now();
        let songs = Catalogue::new(self.visit.with_found(all.songs.clone()), all.playlists.clone());
        self.visit.songs(songs, all.files.iter().map(|file| (file.clone(), None)).collect(), whole);
        self.wait = (10 * begun.elapsed()).max(Duration::from_millis(400));
        self.last = Instant::now();
    }
}

#[derive(Default)]
struct All {
    songs: Vec<Song>,
    files: Vec<PathBuf>,
    /// Each folder with music in it, below the one that was opened, is one, as in our Mac app.
    playlists: Vec<Playlist>,
}

pub fn read(visit: &Visit) -> Result<(), String> {
    let mut all = All::default();
    let mut teller = Teller { visit, last: Instant::now(), wait: Duration::from_millis(150) };
    let mut entries = 0;
    let mut folders = vec![(visit.top.clone(), String::new(), 0)];
    while let Some((folder, name, depth)) = folders.pop() {
        if visit.over() {
            return Ok(());
        }
        let inside = match std::fs::read_dir(&folder) {
            Ok(inside) => inside,
            Err(err) if depth == 0 => return Err(format!("The folder can't be read: {err}.")),
            Err(_) => continue,
        };
        let mut inside: Vec<_> = inside.flatten().take(MOST_ENTRIES - entries).collect();
        entries += inside.len();
        inside.sort_by_key(|entry| entry.file_name());
        let from = all.files.len();
        let mut below = Vec::new();
        for entry in inside {
            let (path, own) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
            // Hidden, also the small files that macOS puts next to each file on a stick.
            if own.starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() && depth < DEEPEST {
                let name = if name.is_empty() { tidy(&own) } else { format!("{name} / {}", tidy(&own)) };
                below.push((path, name, depth + 1));
            } else if is_music(&path) && (kind.is_file() || kind.is_symlink() && path.is_file()) {
                if all.files.len() >= MOST_FILES {
                    folders.clear();
                    below.clear();
                    break;
                }
                all.songs.push(Song { title: file_name(&path), ..Song::default() });
                all.files.push(path);
            }
        }
        if depth > 0 && all.files.len() > from {
            all.playlists.push(Playlist { name, songs: (from as SongId..all.files.len() as SongId).collect() });
        }
        // The last one is read next.
        folders.extend(below.into_iter().rev());
        teller.tell(&all, false);
    }

    teller.wait = Duration::ZERO;
    teller.tell(&all, false);
    for at in 0..all.files.len() {
        if visit.over() {
            return Ok(());
        }
        visit.shared.track_first();
        let (Some(file), Some(song)) = (all.files.get(at), all.songs.get_mut(at)) else { continue };
        if let Some(tags) = guarded(|| tags::read(file)).flatten() {
            tags.write_into(song);
        }
        song.added = days(file);
        teller.tell(&all, false);
    }
    teller.tell(&all, true);
    Ok(())
}

fn is_music(path: &Path) -> bool {
    path.extension().is_some_and(|ending| MUSIC.contains(&ending.to_string_lossy().to_lowercase().as_str()))
}

fn file_name(path: &Path) -> String {
    let name = tidy(&path.file_stem().unwrap_or_default().to_string_lossy());
    if name.is_empty() { "Song".into() } else { name }
}

/// The day on which the file was last written. Nobody else knows when it was added.
fn days(file: &Path) -> Option<u32> {
    let written = std::fs::metadata(file).ok()?.modified().ok()?;
    u32::try_from(written.duration_since(UNIX_EPOCH).ok()?.as_secs() / 86_400).ok()
}
