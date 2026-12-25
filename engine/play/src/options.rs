//! Reads the command line. Each error says what to write instead.

use crate::script::{LONGEST, number, short};
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

/// Where the sound goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum To {
    Nowhere,
    Clock,
    Card,
}

impl To {
    pub fn name(self) -> &'static str {
        match self {
            To::Nowhere => "nowhere",
            To::Clock => "clock",
            To::Card => "card",
        }
    }
}

/// Whether this program can play to a real card.
pub const CARD: bool = cfg!(all(feature = "card", target_os = "linux"));

pub const NO_CARD: &str = "this deck-play was built without real sound cards. Build it on Linux with \
    'cargo build --release -p deck-play --features card', or use '--to clock'";

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub to: To,
    pub card: Option<String>,
    pub rate: u32,
    pub block: u32,
    /// A built-in script or a file. `None` for the keyboard.
    pub script: Option<OsString>,
    pub seconds: Option<f64>,
    pub runs: u32,
    pub bpm: Option<f64>,
    pub first: Option<f64>,
    /// Look for the beats of a track without any, while it plays. The deck gets them after so many seconds at the
    /// earliest.
    pub find: Option<f64>,
    pub busy: u32,
    pub priority: u32,
    pub save: Option<PathBuf>,
    /// Where the mixer listens, which is a program of its own.
    pub mixer: Option<PathBuf>,
    /// `-` is the output.
    pub json: Option<PathBuf>,
    pub keyboard: Option<PathBuf>,
    /// The top folder of a stick that the Mac has written. Then `track` says which song.
    pub stick: Option<PathBuf>,
    pub track: OsString,
}

impl Options {
    /// Whether the JSON goes to the output. Then the text goes to the error output.
    pub fn json_to_output(&self) -> bool {
        self.json.as_deref().is_some_and(|path| path.as_os_str() == "-")
    }

    /// `keys` is true for the command `keys`, and false for `run`.
    pub fn read(keys: bool, args: impl IntoIterator<Item = OsString>) -> Result<Options, String> {
        let args: Vec<OsString> = args.into_iter().collect();
        // With it, several words say which song it is. Without it, each word too many is a mistake at once.
        let mut before_dashes = args.iter().map(|arg| arg.to_string_lossy()).take_while(|arg| arg != "--");
        let with_stick = before_dashes.any(|arg| arg == "--stick" || arg.starts_with("--stick="));
        let mut args = args.into_iter();
        let (mut to, mut runs, mut priority) = (None, None, None);
        let mut tracks: Vec<OsString> = Vec::new();
        let mut only_tracks = false;
        let mut o = Options {
            to: To::Nowhere,
            card: None,
            rate: 48_000,
            block: 256,
            script: None,
            seconds: None,
            runs: 1,
            bpm: None,
            first: None,
            find: None,
            busy: 0,
            priority: 0,
            save: None,
            mixer: None,
            json: None,
            keyboard: None,
            stick: None,
            track: OsString::new(),
        };

        while let Some(arg) = args.next() {
            let text = arg.to_str().unwrap_or_default();
            if !only_tracks && text == "--" {
                only_tracks = true;
                continue;
            }
            // "-" is for 'Artist - Title' of a song on a stick.
            if only_tracks || !text.starts_with('-') || (with_stick && text == "-") {
                if !with_stick && !tracks.is_empty() {
                    return Err(format!(
                        "there are two tracks, and '{}' is the second one",
                        short(&arg.to_string_lossy())
                    ));
                }
                tracks.push(arg);
                continue;
            }
            // Both '--rate 48000' and '--rate=48000'.
            let (name, joined) = match text.split_once('=') {
                Some((name, value)) => (name, Some(OsString::from(value))),
                None => (text, None),
            };
            if !KNOWN.contains(&name) {
                return Err(format!("there is no option '{}'", short(name)));
            }
            let value = joined
                .or_else(|| args.next())
                .filter(|value| !value.is_empty() && !value.to_string_lossy().starts_with("--"))
                .ok_or_else(|| format!("'{name}' needs a value after it"))?;
            match name {
                "--to" => {
                    to = Some(match value.to_str() {
                        Some("nowhere") => To::Nowhere,
                        Some("clock") => To::Clock,
                        Some("card") => To::Card,
                        _ => return Err("'--to' can be nowhere, clock or card".into()),
                    });
                }
                "--card" => o.card = Some(value.to_string_lossy().into_owned()),
                "--rate" => o.rate = whole(name, &value, 8000, 192_000)?,
                "--block" => o.block = whole(name, &value, 1, 8192)?,
                "--script" if keys => return Err("'--script' only works with 'run'".into()),
                "--script" => o.script = Some(value),
                "--seconds" => o.seconds = Some(real(name, &value, 0.001, LONGEST)?),
                "--runs" => runs = Some(whole(name, &value, 1, 100)?),
                "--bpm" => o.bpm = Some(real(name, &value, 1.0, 1000.0)?),
                "--first" => o.first = Some(real(name, &value, 0.0, LONGEST)?),
                "--beats" => o.find = beats(&value)?,
                "--busy" => o.busy = whole(name, &value, 0, 64)?,
                "--priority" => priority = Some(whole(name, &value, 0, 95)?),
                "--save" if value == "-" => return Err("'--save' needs the name of a file".into()),
                "--save" => o.save = Some(value.into()),
                "--mixer" => o.mixer = Some(value.into()),
                "--json" => o.json = Some(value.into()),
                "--stick" => o.stick = Some(value.into()),
                "--keyboard" if !keys => return Err("'--keyboard' only works with 'keys'".into()),
                _ => o.keyboard = Some(value.into()),
            }
        }

        if o.block * 4 > o.rate {
            return Err(format!(
                "a block of {} at {} Hz lasts longer than a quarter of a second. Use a smaller '--block'",
                o.block, o.rate
            ));
        }
        o.track = match (&o.stick, &tracks[..]) {
            (None, []) => return Err("it needs a track: a music file, or 'made-up'".into()),
            (Some(_), []) => {
                return Err("it needs a song of the stick: the start of its number, or words of its name".into());
            }
            _ => tracks.join(OsStr::new(" ")),
        };
        o.to = to.unwrap_or(match (keys, CARD) {
            (false, _) => To::Nowhere,
            (true, true) => To::Card,
            (true, false) => To::Clock,
        });
        if keys && o.to == To::Nowhere {
            return Err("the keyboard needs real time. Use '--to clock' or '--to card'".into());
        }
        if o.to == To::Card && !CARD {
            return Err(NO_CARD.into());
        }
        if o.card.is_some() && o.to != To::Card {
            return Err("'--card' only works with '--to card'".into());
        }
        // On the pretend clock of `nowhere`, the sound comes as fast as the processor can, and no mixer can take that.
        if o.mixer.is_some() && o.to != To::Clock {
            return Err("'--mixer' only works with '--to clock'".into());
        }
        if o.to != To::Nowhere && runs.is_some_and(|runs| runs > 1) {
            return Err("'--runs' only works with '--to nowhere'".into());
        }
        o.runs = runs.unwrap_or(if o.to == To::Nowhere { 3 } else { 1 });
        o.priority = priority.unwrap_or(if o.to == To::Nowhere { 0 } else { 70 });
        if !keys {
            o.script.get_or_insert_with(|| "everything".into());
        }
        Ok(o)
    }
}

const KNOWN: [&str; 17] = [
    "--to",
    "--card",
    "--rate",
    "--block",
    "--script",
    "--seconds",
    "--runs",
    "--bpm",
    "--first",
    "--beats",
    "--busy",
    "--priority",
    "--save",
    "--mixer",
    "--json",
    "--keyboard",
    "--stick",
];

/// `known`, `find`, or `find:SECONDS`.
fn beats(value: &OsStr) -> Result<Option<f64>, String> {
    let text = value.to_str().unwrap_or_default();
    match text.strip_prefix("find") {
        Some("") => Ok(Some(0.0)),
        Some(rest) if rest.starts_with(':') => real("--beats find:", OsStr::new(&rest[1..]), 0.0, LONGEST).map(Some),
        None if text == "known" => Ok(None),
        _ => Err("'--beats' can be known, find, or find:SECONDS".into()),
    }
}

fn whole(name: &str, value: &OsStr, least: u32, most: u32) -> Result<u32, String> {
    let read = value.to_str().and_then(|text| text.parse().ok()).filter(|n| (least..=most).contains(n));
    read.ok_or_else(|| format!("'{name}' needs a whole number from {least} to {most}"))
}

fn real(name: &str, value: &OsStr, least: f64, most: f64) -> Result<f64, String> {
    let read = value.to_str().and_then(number).filter(|n| (least..=most).contains(n));
    read.ok_or_else(|| format!("'{name}' needs a number from {least} to {most}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(keys: bool, line: &str) -> Result<Options, String> {
        Options::read(keys, line.split_whitespace().map(OsString::from))
    }

    #[test]
    fn defaults_depend_on_where_the_sound_goes() {
        let run = read(false, "made-up").unwrap();
        assert_eq!((run.to, run.runs, run.priority, run.rate, run.block), (To::Nowhere, 3, 0, 48_000, 256));
        assert_eq!(run.script.unwrap(), "everything");
        let clock = read(false, "--to clock made-up").unwrap();
        assert_eq!((clock.to, clock.runs, clock.priority), (To::Clock, 1, 70));
        assert_eq!(read(true, "made-up").unwrap().to, if CARD { To::Card } else { To::Clock });
    }

    #[test]
    fn values_with_and_without_an_equals_sign() {
        assert!(read(false, "--block 2000 --rate 8000 made-up").is_ok());
        let o = read(false, "--rate=44100 --json - --script=- --seconds 0.5 -- --odd-name").unwrap();
        assert!(o.json_to_output());
        assert_eq!((o.rate, o.seconds, o.track.to_str()), (44_100, Some(0.5), Some("--odd-name")));
    }

    #[test]
    fn a_song_on_a_stick_can_have_several_words() {
        let o = read(false, "night --stick /media/deck --rate 44100 drive").unwrap();
        assert_eq!((o.stick, o.track.to_str()), (Some("/media/deck".into()), Some("night drive")));
        assert_eq!(read(false, "--stick /media/deck artist - title").unwrap().track, "artist - title");
        assert_eq!(read(false, "made-up").unwrap().stick, None);
    }

    #[test]
    fn beats_are_only_looked_for_when_somebody_asks() {
        let find = |line: &str| read(false, line).unwrap().find;
        assert_eq!((find("made-up"), find("--beats known made-up")), (None, None));
        assert_eq!((find("--beats find made-up"), find("--beats=find:2.5 made-up")), (Some(0.0), Some(2.5)));
    }

    /// As before `--stick` came.
    #[test]
    fn without_a_stick_the_first_mistake_is_told_first() {
        for (line, says) in [
            ("a b --rate 5", "two tracks, and 'b'"),
            ("a --rate 5 b", "'--rate' needs"),
            ("a - --loud", "no option '-'"),
            ("a -- --stick x", "two tracks, and '--stick'"),
        ] {
            let told = read(false, line).unwrap_err();
            assert!(told.contains(says), "{line}: {told}");
        }
    }

    #[test]
    fn mistakes_are_told() {
        for line in [
            "",
            "a b",
            "--loud made-up",
            "-x made-up",
            "-",
            "made-up -",
            "made-up --rate",
            "made-up --block --rate 48000",
            "made-up --rate 7999",
            "made-up --rate 1e4",
            "made-up --block 0",
            "made-up --block -1",
            "made-up --block 2001 --rate 8000",
            "made-up --seconds nan",
            "made-up --seconds inf",
            "made-up --seconds 0",
            "made-up --bpm 0",
            "made-up --runs 0",
            "made-up --runs 101",
            "made-up --busy 65",
            "made-up --priority 96",
            "made-up --to space",
            "made-up --to clock --runs 2",
            "made-up --card x",
            "made-up --mixer a",
            "made-up --to card --mixer a",
            "made-up --beats",
            "made-up --beats now",
            "made-up --beats finder",
            "made-up --beats find:",
            "made-up --beats find:-1",
            "made-up --beats find:nan",
            "made-up --beats find:86401",
            "made-up --keyboard x",
            "made-up --save -",
            "made-up --save=",
            "made-up --stick",
            "--stick /media/deck",
        ] {
            assert!(read(false, line).is_err(), "{line}");
        }
        assert!(read(true, "made-up --to nowhere").is_err());
        assert!(read(true, "made-up --script plain").is_err());
    }
}
