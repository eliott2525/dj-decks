//! Finds the song that the owner means, and reads what they say about it.

use crate::args::Args;
use crate::show::{noted, short};
use decks_home::Entry;
use decks_store::search::{Ask, Memory, Sort};
use decks_sync::Problem;
use decks_types::{AudioId, Field, Grid, Key, Library, Shown, Song, What};
use std::collections::BTreeSet;
use std::path::Path;

/// A search in what the Mac has.
pub fn memory(entries: &[Entry]) -> Result<Memory, Problem> {
    let songs: Vec<Song> = entries.iter().map(|entry| entry.song.clone()).collect();
    let shown: Vec<Shown> = entries.iter().map(|entry| entry.shown).collect();
    Ok(Memory::new(&Library { songs, ..Library::default() }, &shown)?)
}

/// Whether this can be the beginning of the number of a song.
fn is_number(said: &str) -> bool {
    said.len() >= 4 && said.bytes().all(|sign| sign.is_ascii_hexdigit())
}

/// The song that is meant by the beginning of its number, by the place of its file, or by words that fit only this one.
pub fn find<'a>(entries: &'a [Entry], said: &str) -> Result<&'a Entry, Problem> {
    let number = said.to_lowercase();
    let mut fit: Vec<&Entry> = Vec::new();
    let is_number = is_number(said);
    if is_number {
        fit = entries.iter().filter(|entry| entry.song.id.to_string().starts_with(&number)).collect();
    }
    if fit.is_empty()
        && let Ok(file) = Path::new(said).canonicalize()
    {
        fit = entries.iter().filter(|entry| entry.files.contains(&file)).collect();
        if fit.is_empty() && file.is_file() {
            return Err(Problem(format!("{said} isn't in the library. Look through its folder first.")));
        }
    }
    // "1999" can be a title, and at the same time the beginning of the number of another song. Then the owner says which.
    if (fit.is_empty() || is_number) && !decks_store::words(said).is_empty() {
        let ask = Ask { words: said.into(), limit: entries.len(), ..Ask::default() };
        for at in memory(entries)?.find(&ask).songs {
            let entry = &entries[at as usize];
            if !fit.iter().any(|other| other.song.id == entry.song.id) {
                fit.push(entry);
            }
        }
    }
    match fit[..] {
        [] => Err(Problem(no_song(said))),
        [one] => Ok(one),
        _ => {
            let mut text = format!("{} songs fit \"{said}\". Type the number of the one that you mean:", fit.len());
            for entry in fit.iter().take(10) {
                // Two songs can have the same first 8 signs.
                let twins = fit.iter().filter(|other| short(other.song.id) == short(entry.song.id)).count() > 1;
                let gone = entry.files.is_empty().then(|| "its file is gone".into());
                let whole = (twins || is_number).then(|| entry.song.id.to_string());
                let notes: Vec<String> = gone.into_iter().chain(whole).collect();
                text += &format!("\n  {}", noted(&entry.song, &entry.shown, &notes));
            }
            if fit.len() > 10 {
                text += "\n  ...";
            }
            Err(Problem(text))
        }
    }
}

/// The same in the list of disagreements. That can be about a song that this Mac never saw, and then only the number says
/// which one it is.
pub fn find_or_unknown(entries: &[Entry], ids: &BTreeSet<AudioId>, said: &str) -> Result<AudioId, Problem> {
    let number = said.to_lowercase();
    let known: BTreeSet<AudioId> = entries.iter().map(|entry| entry.song.id).collect();
    let mut unknown = ids.difference(&known).filter(|id| is_number(said) && id.to_string().starts_with(&number));
    let Some(id) = unknown.next() else { return Ok(find(entries, said)?.song.id) };
    if unknown.next().is_some() || !matches!(find(entries, said), Err(Problem(none)) if none == no_song(said)) {
        return Err(Problem(format!(
            "More than one song fits \"{said}\". Type more of its number: {id}, for example."
        )));
    }
    Ok(*id)
}

fn no_song(said: &str) -> String {
    format!("No song fits \"{said}\".")
}

/// The playlist with this name. Large and small letters are the same, when that is enough to know which one is meant.
pub fn playlist<'a, T>(lists: &'a [T], name: &str, of: impl Fn(&T) -> &str) -> Result<&'a T, Problem> {
    let same = |list: &&T| of(list).to_lowercase() == name.to_lowercase();
    let found = lists.iter().find(|list| of(list) == name).or_else(|| {
        let mut same = lists.iter().filter(same);
        same.next().filter(|_| same.next().is_none())
    });
    found.ok_or_else(|| Problem(format!("There is no playlist \"{name}\". Type `decks-library playlists`.")))
}

/// What to look for, from the options of `list` and `find`.
pub fn ask(args: &Args, words: &[String]) -> Result<Ask, Problem> {
    let bpm = args.get("bpm").map(|text| {
        let number = |text: &str| text.trim().parse::<f64>().ok().filter(|bpm| bpm.is_finite() && *bpm > 0.0);
        let range = match text.split_once('-') {
            Some((slow, fast)) => number(slow).zip(number(fast)).filter(|(slow, fast)| slow <= fast),
            // 128 also means 128.4: that is what a player shows without its decimals.
            None => number(text).map(|bpm| (bpm - 0.5, bpm + 0.5)),
        };
        range.ok_or_else(|| Problem(format!("--bpm needs a tempo like 128, or two like 120-128, and not {text}.")))
    });
    let sort = match args.get("sort") {
        None | Some("artist") => Sort::Artist,
        Some("title") => Sort::Title,
        Some("bpm") => Sort::Bpm,
        Some("added") => Sort::Added,
        Some(other) => return Err(Problem(format!("--sort can be artist, title, bpm or added, and not {other}."))),
    };
    Ok(Ask {
        words: words.join(" "),
        bpm: bpm.transpose()?,
        goes_with: args.get("goes-with").map(key).transpose()?,
        needs_a_look: false,
        sort,
        skip: 0,
        limit: args.number("limit")?.unwrap_or(usize::MAX),
    })
}

fn key(text: &str) -> Result<Key, Problem> {
    Key::parse(text).ok_or_else(|| Problem(format!("\"{text}\" is no key. Type 8A, Am or F#, for example.")))
}

fn field(text: &str) -> Result<Field, Problem> {
    match text {
        "beats" => Ok(Field::Grid),
        "key" => Ok(Field::Key),
        _ => Err(Problem(format!("Type `beats` or `key`, and not {text}."))),
    }
}

/// The options that say something about the beats.
const BEATS: [&str; 8] = ["bpm", "half", "double", "first", "beat", "move", "next-beat", "no-beat"];
pub const ALL: [&str; 12] =
    ["bpm", "half", "double", "first", "beat", "move", "next-beat", "no-beat", "key", "found", "right", "from"];

/// One thing that the owner says. When its beats were only heard with the decoder of an older correction, it has the
/// number of the song with that one (rule C8).
pub type Said = (What, Option<AudioId>);

/// What the owner says about this song. `other` finds the song that is meant with `--from`.
pub fn said<'a>(
    args: &Args,
    entry: &Entry,
    other: impl Fn(&str) -> Result<&'a Entry, Problem>,
) -> Result<Vec<Said>, Problem> {
    let shown = &entry.shown;
    let mut all: Vec<Said> = Vec::new();
    if BEATS.iter().any(|name| args.has(name)) {
        // Whoever gives a place for the beats has heard them now.
        let heard = ["first", "beat", "move", "no-beat"].iter().any(|name| args.has(name));
        all.push((What::Grid(beats(args, shown.grid)?), (!heard).then_some(entry.song.id)));
    }
    if let Some(text) = args.get("key") {
        all.push((What::Key(if text == "none" { None } else { Some(key(text)?) }), None));
    }
    for text in args.every("found") {
        all.push((What::Found(field(&text)?), None));
    }
    for text in args.every("right") {
        let (what, by_owner) = match field(&text)? {
            Field::Grid => (What::Grid(shown.grid), shown.grid_by_owner),
            Field::Key => (What::Key(shown.key), shown.key_by_owner),
        };
        // Without an answer, "no steady beat" would become the owner's word.
        if !by_owner && entry.missing.iter().any(|(name, _)| *name == text) {
            return Err(Problem(format!(
                "The {text} of this song weren't found yet, so nothing is shown that can be right. Type: decks-library \
                 prepare"
            )));
        }
        all.push((what, None));
    }
    if let Some(text) = args.get("from") {
        let other = other(text)?;
        let from = other.shown;
        if !from.grid_by_owner && !from.key_by_owner {
            return Err(Problem("You never corrected that other song, so there is nothing to copy.".into()));
        }
        if from.grid_disagrees || from.key_disagrees {
            return Err(Problem(
                "Two devices said different things about that other song. Choose there first: decks-library disagreements"
                    .into(),
            ));
        }
        all.extend(from.grid_by_owner.then_some((What::Grid(from.grid), Some(other.song.id))));
        all.extend(from.key_by_owner.then_some((What::Key(from.key), None)));
    }
    if all.is_empty() {
        return Err(Problem("Say what is wrong, for example --bpm 128. Type `decks-library help`.".into()));
    }
    for (at, one) in all.iter().enumerate() {
        if all[..at].iter().any(|before| before.0.field() == one.0.field()) {
            return Err(Problem("Two of these options say something about the same thing. Use one of them.".into()));
        }
    }
    Ok(all)
}

/// The new grid, made from the one that is shown now.
fn beats(args: &Args, now: Option<Grid>) -> Result<Option<Grid>, Problem> {
    let together = |some: &[&str]| some.iter().filter(|name| args.has(name)).count();
    let given = together(&BEATS);
    if args.has("no-beat") {
        return if given == 1 { Ok(None) } else { Err(Problem("--no-beat can't stand with another one.".into())) };
    }
    if together(&["bpm", "half", "double"]) > 1 || together(&["first", "beat", "move", "next-beat"]) > 1 {
        return Err(Problem("Give one new tempo at most, and one new place for the beats at most.".into()));
    }
    // A new song needs a tempo and a place. With a grid, one of them is enough.
    let bpm = match (args.number::<f64>("bpm")?, now) {
        (Some(bpm), _) => bpm,
        (None, Some(now)) if args.has("half") => now.bpm / 2.0,
        (None, Some(now)) if args.has("double") => now.bpm * 2.0,
        (None, Some(now)) => now.bpm,
        (None, None) => return Err(Problem("This song has no tempo yet. Add --bpm.".into())),
    };
    if !(1.0..=1000.0).contains(&bpm) {
        return Err(Problem(format!("The tempo must be from 1 to 1000, and not {bpm}.")));
    }
    let beat = 60.0 / bpm;
    let (mut first, bar) = match (args.number::<f64>("first")?, args.number::<f64>("beat")?, now) {
        (Some(first), ..) => (first, true),
        (_, Some(beat), _) => (beat, false),
        (_, _, Some(now)) => match args.number::<f64>("move")? {
            Some(ms) => (now.first + ms / 1000.0, now.bar),
            None if args.has("next-beat") => (now.first + beat, true),
            None => (now.first, now.bar),
        },
        _ => return Err(Problem("This song has no beats yet. Add the time of a beat: --first or --beat.".into())),
    };
    if !first.is_finite() || first < 0.0 && !args.has("move") {
        return Err(Problem("A beat can't be before the start of the song.".into()));
    }
    // The same beats, counted from the first one after the start. A step of a whole bar keeps the bars.
    if first < 0.0 {
        first = first.rem_euclid(if bar { 4.0 * beat } else { beat });
    }
    Ok(Some(Grid { bpm, first, bar }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u8, artist: &str, grid: Option<Grid>) -> Entry {
        let nothing = Song {
            id: AudioId([id; 16]),
            place: String::new(),
            size: 0,
            sum: [0; 16],
            title: "Song".into(),
            artist: artist.into(),
            album: String::new(),
            genre: String::new(),
            seconds: 100.0,
            found_grid: grid,
            beats_doubt: false,
            bar_doubt: false,
            found_key: None,
            key_doubt: false,
            damage: Default::default(),
            added: 0,
        };
        let shown = nothing.shown(|_| None, 1);
        Entry { shown, song: nothing, files: Vec::new(), missing: Vec::new(), beats_version: 0 }
    }

    fn correct(options: &str, now: Option<Grid>) -> Result<Vec<What>, Problem> {
        let args = Args::read(format!("correct x {options}").split(' ').map(String::from))?;
        let all = said(&args, &entry(1, "A", now), |_| Err(Problem("no".into())))?;
        Ok(all.into_iter().map(|(what, _)| what).collect())
    }

    fn grid(bpm: f64, first: f64, bar: bool) -> Result<Vec<What>, Problem> {
        Ok(vec![What::Grid(Some(Grid { bpm, first, bar }))])
    }

    #[test]
    fn beats_can_be_corrected_in_each_way() {
        let now = Some(Grid { bpm: 120.0, first: 0.25, bar: false });
        assert_eq!(correct("--bpm 121", now), grid(121.0, 0.25, false));
        assert_eq!(correct("--half", now), grid(60.0, 0.25, false));
        assert_eq!(correct("--double", now), grid(240.0, 0.25, false));
        assert_eq!(correct("--first 1.5", now), grid(120.0, 1.5, true));
        assert_eq!(correct("--beat 1.5 --bpm 100", now), grid(100.0, 1.5, false));
        assert_eq!(correct("--next-beat", now), grid(120.0, 0.75, true));
        assert_eq!(correct("--move 250", now), grid(120.0, 0.5, false));
        assert_eq!(correct("--move -500", now), grid(120.0, 0.25, false));
        assert_eq!(correct("--no-beat", now), Ok(vec![What::Grid(None)]));
        assert_eq!(correct("--right beats", now), grid(120.0, 0.25, false));
        assert_eq!(correct("--bpm 128 --first 0", None), grid(128.0, 0.0, true));
        // With bars, a step before the start goes on by a whole bar of 2 seconds.
        assert_eq!(correct("--move -500", Some(Grid { bpm: 120.0, first: 0.25, bar: true })), grid(120.0, 1.75, true));
    }

    #[test]
    fn a_word_that_says_nothing_or_too_much_is_refused() {
        let now = Some(Grid { bpm: 120.0, first: 0.25, bar: false });
        for wrong in [
            "",
            "--bpm 0",
            "--bpm x",
            "--bpm NaN",
            "--first -1",
            "--first inf",
            "--half --double",
            "--first 1 --beat 1",
            "--no-beat --bpm 3",
            "--key 13A",
            "--key 8A --found key",
            "--right all",
        ] {
            assert!(correct(wrong, now).is_err(), "{wrong}");
        }
        for wrong in ["--bpm 128", "--first 1", "--half"] {
            assert!(correct(wrong, None).is_err(), "{wrong} without a grid");
        }
        assert_eq!(correct("--key 8A --bpm 121", now).unwrap().len(), 2);
        assert_eq!(correct("--key none", now), Ok(vec![What::Key(None)]));
    }

    #[test]
    fn right_needs_an_answer() {
        let mut song = entry(1, "A", None);
        song.missing = vec![("beats".into(), None), ("key".into(), Some("damaged".into()))];
        for (field, by_owner) in [("beats", true), ("beats", false), ("key", true), ("key", false)] {
            (song.shown.grid_by_owner, song.shown.key_by_owner) = (by_owner, by_owner);
            let args = Args::read(["correct", "x", "--right", field].map(String::from)).unwrap();
            assert_eq!(said(&args, &song, |_| Err(Problem("no".into()))).is_ok(), by_owner, "{field}");
        }
    }

    /// Rule C8: only a place for the beats says that the owner has heard them with this decoder.
    #[test]
    fn the_decoder_of_the_old_beats_stays_until_they_are_heard_again() {
        let song = entry(1, "A", Some(Grid { bpm: 120.0, first: 0.25, bar: true }));
        for (options, keeps) in [
            ("--half", true),
            ("--bpm 121", true),
            ("--next-beat", true),
            ("--first 1", false),
            ("--bpm 121 --beat 1", false),
            ("--move 5", false),
            ("--right beats", false),
            ("--no-beat", false),
        ] {
            let args = Args::read(format!("correct x {options}").split(' ').map(String::from)).unwrap();
            let all = said(&args, &song, |_| Err(Problem("no".into()))).unwrap();
            assert_eq!(all[0].1, keeps.then_some(song.song.id), "{options}");
        }
    }

    #[test]
    fn a_song_is_found_by_number_or_words() {
        let entries = [entry(0xab, "Alpha", None), entry(0xac, "Beta", None)];
        assert_eq!(find(&entries, "abab").unwrap().song.artist, "Alpha");
        assert_eq!(find(&entries, "BETA song").unwrap().song.artist, "Beta");
        assert!(find(&entries, "song").unwrap_err().0.starts_with("2 songs fit"));
        assert!(find(&entries, "gamma").is_err());
        assert!(find(&entries, "?").is_err());
        // The number of one song is the name of another.
        let entries = [entry(0xab, "Alpha", None), entry(0xac, "ABAB", None)];
        assert!(find(&entries, "abab").unwrap_err().0.starts_with("2 songs fit"));
        assert_eq!(find(&entries, &"ab".repeat(16)).unwrap().song.artist, "Alpha");
    }
}
