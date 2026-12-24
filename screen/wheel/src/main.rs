//! `wheel-check`: reads the command line, records or replays, prints what was found, and keeps it.
use board_tapes::{Line, Tape};
use deck_board::{Feel, Micros};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};
use wheel_check::{Check, Mark, PLAYS, Report, Watch, pretend, sheet, still_enough};

const HELP: &str = "\
Measures the wheel of the button board. It never changes the board or the player.

  wheel-check CHECK [NUMBER] [OPTIONS]

  look            shows what the wheel does, until you press Enter
  rest            nobody touches the wheel, for a minute
  turns [1]       whole turns to the right, with a strip of tape at a mark
  back [10]       turns to the right, and as many back
  touch [10]      a hand comes down on the top and leaves, without turning
  edge [10]       pushes at the edge, without touching the top
  throw [10]      throws, and the wheel runs out
  all             all of them but `look`, and the worksheet filled in

  sheet           prints the empty worksheet
  pretend FOLDER  writes recordings of pretended hands, to try this without a wheel

  --tape PATH     measures a recording again, without a board. For `all`: a folder with rest.tape, turns.tape ...
                  What is missing there stays empty in the worksheet
  --feel FILE     the numbers that the player uses, as for deck-screen. Without it, the first values
  --to FOLDER     keeps the recordings and the results here. Without it: wheel-results, and nothing with --tape.
                  `all` always makes a new folder: wheel-results, wheel-results-2 ...
  --for SECONDS   ends by itself, without Enter

It ends with 1 when something is wrong, and with 2 when it couldn't measure.
";

#[derive(Debug, Default)]
struct Options {
    what: String,
    /// What comes after it: a number, or a folder.
    more: Option<String>,
    tape: Option<PathBuf>,
    feel: Option<PathBuf>,
    to: Option<PathBuf>,
    /// Only a real board needs it.
    #[cfg_attr(not(target_os = "linux"), expect(dead_code))]
    lasts: Option<f64>,
}

impl Options {
    fn read(words: impl Iterator<Item = String>) -> Result<Options, String> {
        let mut options = Options::default();
        let mut words = words.peekable();
        while let Some(word) = words.next() {
            let mut value = || words.next().ok_or(format!("{word} needs something behind it"));
            match word.as_str() {
                "--tape" => options.tape = Some(value()?.into()),
                "--feel" => options.feel = Some(value()?.into()),
                "--to" => options.to = Some(value()?.into()),
                "--for" => {
                    let seconds = value()?.parse().ok().filter(|seconds| (0.1..=86_400.0).contains(seconds));
                    options.lasts = Some(seconds.ok_or("--for needs a number of seconds, from 0.1 to 86400")?);
                }
                "--help" | "-h" => options.what = "help".into(),
                _ if word.starts_with('-') => return Err(format!("nothing is called {word}. See --help")),
                _ if options.what.is_empty() => options.what = word,
                _ if options.more.is_none() => options.more = Some(word),
                _ => return Err(format!("too much: {word}. See --help")),
            }
        }
        Ok(options)
    }

    fn all(&self) -> bool {
        self.what == "all"
    }

    fn number(&self) -> Result<Option<u32>, String> {
        let Some(more) = &self.more else { return Ok(None) };
        let number = more.parse().ok().filter(|number| (1..=1000).contains(number));
        number.map(Some).ok_or(format!("{more} is no number from 1 to 1000"))
    }
}

fn main() -> ExitCode {
    match Options::read(std::env::args().skip(1)).and_then(|options| start(&options)) {
        Ok(Mark::Wrong) => ExitCode::from(1),
        Ok(_) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("wheel-check: {why}");
            ExitCode::from(2)
        }
    }
}

fn start(options: &Options) -> Result<Mark, String> {
    match options.what.as_str() {
        "" | "help" => print!("{HELP}"),
        "sheet" => print!("{}", sheet(&Check::ALL.map(|check| (check, None)))),
        "pretend" => {
            let folder = options.more.as_ref().ok_or("pretend needs a folder")?;
            for check in Check::ALL {
                let path = keep(Path::new(folder), check.name(), "tape", &pretend::tape(check).write())?;
                println!("{}", path.display());
            }
        }
        what => {
            let feel = feel(options.feel.as_deref())?;
            let checks = if options.all() {
                Check::ALL.to_vec()
            } else {
                let check = Check::read(what, options.number()?);
                vec![check.ok_or(format!("nothing is called {what}. See --help"))?]
            };
            return match &options.tape {
                Some(path) => replay(options, &checks, path, &feel),
                None => live(options, &checks, &feel),
            };
        }
    }
    Ok(Mark::Fact)
}

/// The numbers of the player, from the same file that `deck-screen --feel` takes.
fn feel(file: Option<&Path>) -> Result<Feel, String> {
    let Some(file) = file else { return Ok(Feel::default()) };
    Feel::read(&read(file)?).map_err(|why| format!("{}: {why}", file.display()))
}

fn read(file: &Path) -> Result<String, String> {
    fs::read_to_string(file).map_err(|err| format!("can't read {}: {err}", file.display()))
}

/// A check, and what was measured. `None`: there is no recording.
type Done = (Check, Option<Measured>);

struct Measured {
    /// The file with the recording.
    tape: PathBuf,
    lines: Vec<(Micros, Line)>,
    report: Report,
}

fn replay(options: &Options, checks: &[Check], path: &Path, feel: &Feel) -> Result<Mark, String> {
    let mut all: Vec<Done> = Vec::new();
    for check in checks {
        let file = if options.all() { path.join(check.name()).with_extension("tape") } else { path.into() };
        if options.all() && !file.exists() {
            println!("{}\nThere is no {}.\n", check.title(), file.display());
            all.push((*check, None));
            continue;
        }
        let tape = Tape::read(&read(&file)?).map_err(|why| format!("{}: {why}", file.display()))?;
        let report = check.report(&tape.lines, feel);
        println!("{report}");
        all.push((*check, Some(Measured { tape: file, lines: tape.lines, report })));
    }
    if all.iter().all(|(_, done)| done.is_none()) {
        return Err(format!("no recording is in {}", path.display()));
    }
    match &options.to {
        Some(folder) => finish(options, &room(options, folder)?, &all, feel),
        None => Ok(worst(&all)),
    }
}

#[cfg(target_os = "linux")]
fn live(options: &Options, checks: &[Check], feel: &Feel) -> Result<Mark, String> {
    use std::{sync::mpsc::channel, thread};
    use wheel_check::live::Live;

    let (to, keys) = channel();
    thread::spawn(move || {
        for line in std::io::stdin().lines() {
            let Ok(line) = line else { return };
            if to.send(line).is_err() {
                return;
            }
        }
    });
    let mut board = Live::find(keys)?;
    // A folder that nobody may write into is found before anything is measured.
    let folder = room(options, options.to.as_deref().unwrap_or(Path::new("wheel-results")))?;
    let mut all: Vec<Done> = Vec::new();
    let mut failed = None;
    for check in checks {
        // After something that went wrong, the rest of the worksheet stays empty.
        let mut done = None;
        if failed.is_none() {
            match measure(options, *check, &mut board, &folder, feel) {
                Ok(measured) => done = Some(measured),
                Err(why) => failed = Some(why),
            }
        }
        all.push((*check, done));
    }
    if all.iter().any(|(_, done)| done.is_some()) {
        let worst = finish(options, &folder, &all, feel)?;
        return failed.map_or(Ok(worst), Err);
    }
    Err(failed.unwrap_or("nothing was measured".into()))
}

/// One check at the board, as often as the person wants.
#[cfg(target_os = "linux")]
fn measure(
    options: &Options,
    check: Check,
    board: &mut wheel_check::live::Live,
    folder: &Path,
    feel: &Feel,
) -> Result<Measured, String> {
    use std::time::Duration;
    use wheel_check::live::Screen;

    let lasts = options.lasts.or(check.lasts().map(|seconds| seconds as f64)).map(Duration::from_secs_f64);
    loop {
        println!("\n{}\n{}\nHands off the wheel, and press Enter.", check.title(), check.todo());
        board.enter()?;
        match lasts {
            Some(lasts) => println!("It begins with Go, and ends by itself after {} s.", lasts.as_secs_f64()),
            None => println!("Begin when it says Go. Press Enter when you are ready."),
        }
        let screen = Screen::start();
        let lines = board.record(feel, lasts, |line| screen.show(line));
        drop(screen);
        let lines = lines?;
        let report = check.report(&lines, feel);
        println!("\n\n{report}");
        let tape = Tape { title: check.title().into(), about: check.todo(), simulated: report.simulated, lines };
        let path = keep(folder, check.name(), "tape", &tape.write())?;
        println!("The recording is in {}.", path.display());
        if options.all() {
            println!("Press Enter to go on, or write `again` and press Enter.");
            if board.enter()?.trim() == "again" {
                // The good one gets the name that `all --tape` looks for.
                put_away(&path, folder, check)?;
                continue;
            }
        }
        return Ok(Measured { tape: path, lines: tape.lines, report });
    }
}

#[cfg(target_os = "linux")]
fn put_away(path: &Path, folder: &Path, check: Check) -> Result<(), String> {
    let old = keep(folder, &format!("{}-not-used", check.name()), "tape", "")?;
    fs::rename(path, &old).map_err(|err| format!("can't rename {}: {err}", path.display()))
}

#[cfg(not(target_os = "linux"))]
fn live(_: &Options, _: &[Check], _: &Feel) -> Result<Mark, String> {
    Err("a real board can only be read on Linux. A recording can be read here too: --tape PATH".into())
}

fn worst(all: &[Done]) -> Mark {
    all.iter().filter_map(|(_, done)| done.as_ref()).map(|done| done.report.worst()).max().unwrap_or(Mark::Fact)
}

/// Keeps what was found. After `all`, that is the worksheet and the numbers for the player.
fn finish(options: &Options, folder: &Path, all: &[Done], feel: &Feel) -> Result<Mark, String> {
    let mut kept = Vec::new();
    if options.all() {
        kept.push(keep(folder, "feel", "txt", &measured(all, feel))?);
        let report = |done: &Option<Measured>| done.as_ref().map(|done| done.report.clone());
        let results: Vec<_> = all.iter().map(|(check, done)| (*check, report(done))).collect();
        kept.push(keep(folder, "worksheet", "md", &sheet(&results))?);
    } else {
        for done in all.iter().filter_map(|(_, done)| done.as_ref()) {
            // Beside its recording: turns-2.txt belongs to turns-2.tape.
            let name = done.tape.file_stem().unwrap_or("result".as_ref()).to_string_lossy();
            kept.push(keep(folder, &name, "txt", &done.report.to_string())?);
        }
    }
    for path in kept {
        println!("Written: {}", path.display());
    }
    Ok(worst(all))
}

/// The file for `deck-screen --feel`. Only `still` can come from a measurement, and only when the one of now is too small.
/// How many steps a turn has is a fact of the sensor, and the rest is for a hand to choose.
fn measured(all: &[Done], feel: &Feel) -> String {
    let mut feel = *feel;
    let mut text = String::from("# For deck-screen --feel.");
    if all.iter().filter_map(|(_, done)| done.as_ref()).any(|done| done.report.simulated) {
        text += " SIMULATED hands. Not for a real wheel.";
    }
    let rest = all.iter().find(|(check, _)| *check == Check::Rest).and_then(|(_, done)| done.as_ref());
    let least = rest.and_then(|done| still_enough(&Watch::tape(&done.lines, feel, PLAYS))).map(f64::from);
    text += &match least {
        Some(least) if least > feel.still => {
            feel.still = least + 1.0;
            format!("\n# `still` was measured: {least} is enough, and 1 more to be sure.\n")
        }
        Some(least) => format!("\n# `still` was checked: {least} is enough, so it stays.\n"),
        None => "\n# `still` could not be measured, so it stays.\n".into(),
    };
    text + "# All other numbers are those from before. Nobody measured them.\n" + &feel.write()
}

/// The folder for the results. `all` gets a new one, so that its files belong together.
fn room(options: &Options, folder: &Path) -> Result<PathBuf, String> {
    let wrong = |err| format!("can't write into {}: {err}", folder.display());
    if !options.all() {
        fs::create_dir_all(folder).map_err(wrong)?;
        let trial = folder.join(".wheel-check");
        fs::write(&trial, "").and_then(|()| fs::remove_file(&trial)).map_err(wrong)?;
        return Ok(folder.into());
    }
    if let Some(above) = folder.parent() {
        fs::create_dir_all(above).map_err(wrong)?;
    }
    let mut path = folder.to_path_buf();
    for n in 2.. {
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                let mut name = folder.file_name().unwrap_or("results".as_ref()).to_os_string();
                name.push(format!("-{n}"));
                path = folder.with_file_name(name);
            }
            Err(err) => return Err(wrong(err)),
        }
    }
    unreachable!("some number is free")
}

/// Writes a new file, and never over an old one: `rest.tape`, then `rest-2.tape`.
fn keep(folder: &Path, name: &str, end: &str, text: &str) -> Result<PathBuf, String> {
    let wrong = |err| format!("can't write into {}: {err}", folder.display());
    fs::create_dir_all(folder).map_err(wrong)?;
    for n in 1.. {
        let name = if n == 1 { format!("{name}.{end}") } else { format!("{name}-{n}.{end}") };
        let path = folder.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(text.as_bytes()).map_err(wrong)?;
                return Ok(path);
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
            Err(err) => return Err(wrong(err)),
        }
    }
    unreachable!("some number is free")
}
