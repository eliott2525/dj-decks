//! `card-check`: proves with two cables that the mixer's sound card is connected right, before anything loud is heard.

use mixer_card::card::{BLOCK, BLOCKS, may_ask};
use mixer_card::checks::{Bench, Id, Plan, Report};
use mixer_card::desk::{Calculated, Desk};
use mixer_card::log::Log;
use mixer_card::mistakes::ALL;
use mixer_card::person::Person;
use mixer_card::pretend::{PretendCard, PretendPerson};
use mixer_card::wav::{NAMES, NOTES, Tape};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const HELP: &str = "\
card-check: is the Behringer UMC404HD connected right, before anything loud is heard?

  card-check                    all checks, one after the other. It asks before each sound
  card-check --hours 2          the same, and the card runs alone for 2 hours, and each cable is pulled 20 times
  card-check --check 3          only this check: 1 to 10, or mixer. Can be given more than once
  card-check --notes FOLDER     writes the notes that the players need for checks 7 to 10
  card-check --pretend          a pretended card and a pretended person. Opens nothing and plays nothing
  card-check --pretend 7        the same, with mistake number 7
  card-check --mistakes         the list of mistakes, and which check finds each

  --log FILE       where the log goes. Otherwise a new file in the folder card-check of your home
  --sound FILE     also writes what the card played and heard into a sound file (.wav, 2 MB for each second)
  --block 128      frames in one block, 16 to 1024. A card that takes another number is refused
  --blocks 3       how many blocks the card has, for the outputs and for the inputs
  --other OUT IN   ANOTHER card, by its ALSA names (hw:...). Only for a test of this program

To stop at any moment, also while a note plays: type stop, or press Ctrl-C.

It ends with 0 when every check says yes, with 1 after a NO, and with 2 when it couldn't begin or wasn't finished.";

#[derive(Default)]
struct Options {
    checks: Vec<Id>,
    hours: Option<f64>,
    notes: Option<PathBuf>,
    pretend: Option<usize>,
    mistakes: bool,
    log: Option<PathBuf>,
    sound: Option<PathBuf>,
    block: usize,
    blocks: usize,
    other: Option<[String; 2]>,
    help: bool,
}

fn options(all: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut all = all.peekable();
    let mut o = Options { block: BLOCK, blocks: BLOCKS, ..Options::default() };
    while let Some(word) = all.next() {
        let mut value = || all.next().ok_or(format!("Something is missing after {word}"));
        let number = |x: String| x.parse::<usize>().map_err(|_| format!("{x} isn't a number"));
        match word.as_str() {
            "--check" => {
                let name = value()?;
                let id = Id::ALL.into_iter().find(|c| c.name() == name).ok_or(format!("There is no check {name}"))?;
                o.checks.extend(id.with_after());
            }
            "--hours" => {
                let hours = value()?;
                let hours: f64 = hours.parse().map_err(|_| format!("{hours} isn't a number"))?;
                if !(0.0..=48.0).contains(&hours) {
                    return Err("Between 0 and 48 hours".into());
                }
                o.hours = Some(hours);
            }
            "--notes" => o.notes = Some(value()?.into()),
            "--log" => o.log = Some(value()?.into()),
            "--sound" => o.sound = Some(value()?.into()),
            "--block" => o.block = number(value()?)?,
            "--blocks" => o.blocks = number(value()?)?,
            "--other" => o.other = Some([value()?, value()?]),
            "--mistakes" => o.mistakes = true,
            "--pretend" => {
                let which = all.next_if(|x| !x.starts_with("--")).map_or(Ok(0), number)?;
                if which > ALL.len() {
                    return Err(format!("There are {} mistakes", ALL.len()));
                }
                o.pretend = Some(which);
            }
            "--help" | "-h" => o.help = true,
            _ => return Err(format!("{word} isn't known. See --help")),
        }
    }
    may_ask(o.block, o.blocks)?;
    Ok(o)
}

fn mistakes() {
    for (i, m) in ALL.iter().enumerate() {
        let found: Vec<_> = m.found.iter().map(|id| id.name()).collect();
        let found = if found.is_empty() { "NO PROGRAM CAN FIND IT".into() } else { found.join(", ") };
        let seen = m.seen.map(|id| format!(", and by eye in check {}", id.name())).unwrap_or_default();
        println!("{:>3}  {:<62} {found}{seen}", i + 1, m.name);
    }
}

fn notes(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for file in NOTES.iter().flatten() {
        file.write(folder)?;
        println!("{}", folder.join(file.name).display());
    }
    println!(
        "\nFiles with an a are for player A, and those with a b for player B. The first ones are as loud as a file can be."
    );
    Ok(())
}

/// A new file: an old log is never written over.
fn log_file(wanted: Option<&Path>) -> std::io::Result<(File, PathBuf)> {
    if let Some(path) = wanted {
        return Ok((File::create_new(path)?, path.into()));
    }
    // Not in the current folder: that may be a public repo, and the log has what somebody typed.
    let home = std::env::var_os("HOME").ok_or(std::io::Error::other("there is no home folder. See --log"))?;
    let folder = Path::new(&home).join("card-check");
    std::fs::create_dir_all(&folder)?;
    for n in 1..10_000 {
        let path = folder.join(if n == 1 { "card-check.log".into() } else { format!("card-check-{n}.log") });
        match File::create_new(&path) {
            Ok(file) => return Ok((file, path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("there are too many logs here"))
}

fn check(o: &Options, desk: &mut dyn Desk, person: &mut dyn Person) -> Result<Report, String> {
    let (file, path) = log_file(o.log.as_deref()).map_err(|e| format!("The log can't be written: {e}"))?;
    println!("The log: {}", path.display());
    let mut log = Log::new(Box::new(file));
    let tape = o.sound.as_ref().map(|path| {
        println!("The sound file: {} ({NAMES})", path.display());
        Tape::new(path).map_err(|e| format!("The sound file can't be written: {e}"))
    });
    let checks = if o.checks.is_empty() { Id::everything() } else { o.checks.clone() };
    let plan = o.hours.map_or(Plan::short(checks.clone()), |hours| Plan::long(checks, hours));
    Ok(Bench::new(desk, person, &mut log, tape.transpose()?).run(&plan))
}

#[cfg(all(feature = "alsa", target_os = "linux"))]
fn real(o: &Options) -> Result<Report, String> {
    use mixer_card::desk::Threaded;
    use mixer_card::person::Terminal;
    use mixer_card::real::{FIRST, RealCard, Which, catch_signals, first, is_name};
    use std::sync::atomic::Ordering;
    let which = match &o.other {
        None => Which::Ours,
        Some([out, into]) if is_name(out) && is_name(into) => {
            println!("NOT THE REAL CARD. This only tests the program, and says nothing about a UMC404HD.");
            Which::Other { out: out.clone(), into: into.clone() }
        }
        Some(_) => return Err("The names of the other card begin with hw:".into()),
    };
    let card = RealCard::open(which, o.block, o.blocks)?;
    let stop = Arc::new(AtomicBool::new(false));
    let (signal, to) = (catch_signals(), stop.clone());
    std::thread::spawn(move || {
        while !signal() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        to.store(true, Ordering::Release);
    });
    let mut desk =
        Threaded::new(Box::new(card), stop.clone(), first).map_err(|e| format!("No thread for the card: {e}"))?;
    std::thread::sleep(std::time::Duration::from_millis(50));
    if !FIRST.load(Ordering::Acquire) {
        println!(
            "Linux doesn't serve this program first, because this user may not ask for it. It works, and a gap is more likely."
        );
    }
    check(o, &mut desk, &mut Terminal::new(stop))
}

#[cfg(not(all(feature = "alsa", target_os = "linux")))]
fn real(_: &Options) -> Result<Report, String> {
    Err("This program was built without the part for a real card. On Linux, with libasound2-dev: cargo run --release -p \
         mixer-card --features alsa. Without a card, see --pretend"
        .into())
}

fn pretend(o: &Options, which: usize) -> Result<Report, String> {
    let (card, table) = PretendCard::new(o.block, o.blocks);
    let mistake = which.checked_sub(1).and_then(|i| ALL.get(i)).copied();
    println!("NOT A REAL CARD. The card and the person are pretended, and nothing is opened or heard.");
    if let Some(mistake) = &mistake {
        println!("The mistake: {}. The person doesn't notice it.", mistake.name);
    }
    let mut person = PretendPerson::new(table, mistake);
    (person.talks, person.looks) = (true, false);
    check(o, &mut Calculated::new(Box::new(card), Arc::new(AtomicBool::new(false))), &mut person)
}

fn main() -> ExitCode {
    let o = match options(std::env::args().skip(1)) {
        Ok(o) => o,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::from(2);
        }
    };
    if o.help {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if o.mistakes {
        mistakes();
        return ExitCode::SUCCESS;
    }
    if let Some(folder) = &o.notes {
        return match notes(folder) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("The notes can't be written: {e}");
                ExitCode::from(2)
            }
        };
    }
    let report = match o.pretend {
        Some(which) => pretend(&o, which),
        None => real(&o),
    };
    match report {
        Ok(report) if report.no().is_some() => ExitCode::FAILURE,
        Ok(report) if report.all_yes() => {
            println!(
                "\nEvery check says yes. That isn't a permission to listen: nobody has measured yet how loud PHONES gets."
            );
            ExitCode::SUCCESS
        }
        Ok(_) => {
            println!("\nNo check says NO, and not every check was done.");
            ExitCode::from(2)
        }
        Err(why) => {
            eprintln!("{why}");
            ExitCode::from(2)
        }
    }
}
