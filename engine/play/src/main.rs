//! Plays a track without a window, and measures it. `README.md` says what each command does.
#![deny(unsafe_code)]

mod clock;
mod compare;
mod feeder;
mod grid;
mod hash;
mod keys;
mod machine;
mod measure;
mod music;
mod nowhere;
mod options;
mod os;
mod outputs;
mod play;
mod plug;
mod report;
mod script;
mod search;
mod songs;
mod sound;
mod stick;
mod times;
mod wav;

#[cfg(all(feature = "card", target_os = "linux"))]
mod card;

// The window's own keys and file of beats, so that both do the same.
#[allow(dead_code, reason = "The window needs more of it")]
#[path = "../../app/src/beats_file.rs"]
mod beats_file;
#[allow(dead_code, reason = "The window needs more of it")]
#[path = "../../app/src/buttons.rs"]
mod buttons;

use options::Options;
use report::say;
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

const HELP: &str = "\
deck-play plays a track on the engine without a window, and measures it.

  deck-play run  [options] TRACK             plays a script and reports
  deck-play keys [options] TRACK             plays with the keyboard, and reports at the end
  deck-play run  --stick STICK [options] SONG   plays a song from a stick that the Mac has written, and so does keys
  deck-play load [--cold] [--stick STICK] SONG...   measures how soon songs can play, without playing them
  deck-play find STICK [WORDS]               lists the songs on such a stick
  deck-play compare BEFORE.json AFTER.json   puts two reports next to each other
  deck-play diff A.wav B.wav                 compares two sounds that --save wrote
  deck-play scripts [NAME]                   lists the built-in scripts, or prints one
  deck-play cards                            lists the sound cards

TRACK is a music file, or made-up for a track that the tool makes itself. made-up:SECONDS sets its length.
STICK is the folder with DECKS in it. SONG is the start of a song's number, or words that only one song has.

  --to nowhere|clock|card  where the sound goes (run: nowhere)
  --card NAME              which card, a part of its name is enough
  --rate N                 frames per second (48000)
  --block N                frames per block (256)
  --script NAME|FILE       a built-in script or a file, - for the input (everything)
  --seconds N              play this long (once through the script)
  --runs N                 only nowhere: play it N times and keep the fastest times (3)
  --bpm N --first S        the beats: N per minute, the first one at S seconds
  --beats known|find       find: look for the beats of a track without any, while it plays (known)
  --busy N                 N threads that keep the processor busy (0)
  --priority N             ask for a real-time priority, 0 doesn't ask (nowhere: 0, else 70)
  --save FILE.wav          write the sound
  --mixer SOCKET           only clock: also send the sound to the mixer that listens there
  --json FILE              write the report as JSON, - for the output
  --keyboard DEVICE        only keys: a keyboard such as /dev/input/event3

run ends with 0 when all was well, 1 when something was late, missing or broken, and 2 when it couldn't run.
Everything else is in engine/play/README.md.
";

fn cards() -> Result<bool, String> {
    #[cfg(all(feature = "card", target_os = "linux"))]
    {
        let cards = card::list()?;
        let lines: String = cards.iter().map(|(id, name)| format!("{id:<40} {name}\n")).collect();
        say(false, if lines.is_empty() { "This computer has no sound card.\n" } else { &lines });
        Ok(true)
    }
    #[cfg(not(all(feature = "card", target_os = "linux")))]
    Err(options::NO_CARD.into())
}

fn scripts(name: Option<&OsString>) -> Result<bool, String> {
    let Some(name) = name else {
        let lines: String = script::BUILT_IN.iter().map(|(name, what, _)| format!("{name:<12} {what}\n")).collect();
        say(false, &lines);
        return Ok(true);
    };
    let (.., text) = script::BUILT_IN
        .iter()
        .find(|(known, ..)| name == *known)
        .ok_or_else(|| format!("there is no built-in script '{}'. 'deck-play scripts' lists them", name.display()))?;
    say(false, text);
    Ok(true)
}

/// `Ok` says whether all was well.
fn run(args: Vec<OsString>) -> Result<bool, String> {
    let mut args = args.into_iter();
    let command = args.next().unwrap_or_default();
    let rest: Vec<OsString> = args.collect();
    if ["help", "--help", "-h"].iter().any(|help| command == *help)
        || rest.iter().take_while(|arg| *arg != "--").any(|arg| arg == "--help" || arg == "-h")
    {
        say(false, HELP);
        return Ok(true);
    }
    match (command.to_str().unwrap_or_default(), rest.as_slice()) {
        ("run", _) => play::play(&Options::read(false, rest)?, false),
        ("keys", _) => play::play(&Options::read(true, rest)?, true),
        ("load", _) => measure::load(rest),
        ("find", [top, words @ ..]) => {
            let words: Vec<_> = words.iter().map(|word| word.to_string_lossy()).collect();
            say(false, &stick::find(Path::new(top), &words.join(" "))?);
            Ok(true)
        }
        ("find", []) => Err("'find' needs the folder of a stick, and then words of a song".into()),
        ("compare", [before, after]) => compare::reports(Path::new(before), Path::new(after)).map(|()| true),
        ("compare", _) => Err("'compare' needs two reports: BEFORE.json AFTER.json".into()),
        ("diff", [a, b]) => compare::sounds(Path::new(a), Path::new(b)),
        ("diff", _) => Err("'diff' needs two sounds: A.wav B.wav".into()),
        ("scripts", []) => scripts(None),
        ("scripts", [name]) => scripts(Some(name)),
        ("cards", []) => cards(),
        ("scripts" | "cards", _) => Err("there is too much behind the command. 'deck-play help' explains it".into()),
        ("", _) => {
            Err("it needs a command: run, keys, load, find, compare, diff, scripts or cards. 'deck-play help' explains them"
                .into())
        }
        _ => Err(format!(
            "there is no command '{}'. 'deck-play help' lists them",
            script::short(&command.to_string_lossy())
        )),
    }
}

fn main() -> ExitCode {
    deck_load::give_songs_back();
    sound::hide_guard_messages();
    match run(std::env::args_os().skip(1).collect()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(why) => {
            say(true, &format!("deck-play: {why}\n"));
            ExitCode::from(2)
        }
    }
}
