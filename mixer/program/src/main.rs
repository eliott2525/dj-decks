//! `deck-mixer` is the mixer as a program of its own. Two players come in, each through a socket, and a pretend card asks for
//! the sound of the room and of the headphones. Nothing is played: no real sound card is opened.
//! `three/README.md` says how to start it together with two players.
#![forbid(unsafe_code)]

#[cfg(unix)]
mod card;
#[cfg(unix)]
mod clock;
#[cfg(unix)]
mod hands;
#[cfg(unix)]
mod input;

const HELP: &str = "\
deck-mixer mixes two players that are programs of their own. It opens no sound card and plays nothing.

  deck-mixer --at FOLDER [options]

In FOLDER, which only you may open, it listens at three places: `a` and `b` for the players (deck-play --mixer FOLDER/a),
and `hands` for the controls. The card stays silent until somebody there has said where the controls are. It asks again
after it stood still. It ends when its input ends.

  --rate N       frames per second (48000)
  --block N      frames per block of the pretend card (128)
  --piece N      the longest piece that a player sends (256)
  --late N       how many frames later than usual a piece may come (480)
  --drift N      how much too fast the clock of the pretend card is, in millionths (0)
  --knobs        the board behind the real knobs turns the controls too, on Linux. For each control the last word counts
  --marks FILE   where the ends of the real knobs are: deck-knobs --measure FILE writes it. Without it, each is perfect
  --save FOLDER  keeps everything that comes in and goes out in files: src/tape.rs says how
";

/// Tells the person, or the log. The mixer plays on when nobody can read it, for example because the disk is full.
#[cfg(unix)]
fn say(line: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{line}");
}

#[cfg(not(unix))]
fn main() -> std::process::ExitCode {
    eprintln!("deck-mixer only runs on Linux and on a Mac.\n\n{HELP}");
    std::process::ExitCode::from(2)
}

#[cfg(unix)]
fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h" || arg == "help") {
        println!("{HELP}");
        return std::process::ExitCode::SUCCESS;
    }
    match program::run(args) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("deck-mixer: {why}");
            std::process::ExitCode::from(2)
        }
    }
}

#[cfg(unix)]
mod program {
    use crate::card::{Card, Tapes, Told};
    use crate::clock::Clock;
    use crate::hands::{Hands, Known, says};
    use crate::input::{Input, Line};
    use crate::say;
    use mixer_live::{Blocks, LiveMixer, Source, Watch, input};
    use mixer_panel::{Marks, Panel};
    use mixer_program::OUTS;
    use mixer_program::desk::Desk;
    use mixer_program::knobs::Link;
    #[cfg(target_os = "linux")]
    use mixer_program::knobs::follow;
    use mixer_program::receive::Receiver;
    use mixer_program::tape::Tape;
    use std::ffi::OsString;
    use std::fs::{File, TryLockError};
    use std::io::Read;
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    use std::os::unix::net::UnixListener;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    #[derive(Debug, PartialEq)]
    struct Options {
        at: PathBuf,
        rate: u32,
        block: usize,
        piece: usize,
        late: usize,
        drift: i32,
        save: Option<PathBuf>,
        knobs: bool,
        marks: Option<PathBuf>,
    }

    fn read(args: Vec<OsString>) -> Result<Options, String> {
        let (mut at, mut save, mut knobs, mut marks) = (None, None, false, None);
        let (mut rate, mut block, mut piece, mut late) = (48_000, 128, 256, 480);
        let mut drift = 0;
        let mut args = args.into_iter();
        while let Some(name) = args.next() {
            let name = name.to_string_lossy().into_owned();
            if name == "--knobs" {
                knobs = true;
                continue;
            }
            let value = args.next().ok_or_else(|| format!("'{name}' needs a value after it"))?;
            let number = |least: usize, most: usize| {
                let read = value.to_str().and_then(|text| text.parse().ok()).filter(|n| (least..=most).contains(n));
                read.ok_or_else(|| format!("'{name}' needs a whole number from {least} to {most}"))
            };
            match name.as_str() {
                "--at" => at = Some(PathBuf::from(&value)),
                "--save" => save = Some(PathBuf::from(&value)),
                "--marks" => marks = Some(PathBuf::from(&value)),
                "--rate" => rate = number(44_100, 192_000)?,
                "--block" => block = number(16, 4096)?,
                "--piece" => piece = number(1, 8192)?,
                "--late" => late = number(0, 48_000)?,
                "--drift" => {
                    let read =
                        value.to_str().and_then(|text| text.parse().ok()).filter(|n| (-10_000..=10_000).contains(n));
                    drift = read.ok_or("'--drift' needs a whole number from -10000 to 10000")?;
                }
                _ => return Err(format!("there is no option '{name}'")),
            }
        }
        let at = at.ok_or("it needs '--at' and a folder")?;
        if knobs && !cfg!(target_os = "linux") {
            return Err("'--knobs' only works on Linux".into());
        }
        if marks.is_some() && !knobs {
            return Err("'--marks' is about the real knobs, so it needs '--knobs' too".into());
        }
        Ok(Options { at, rate: rate as u32, block, piece, late, drift, save, knobs, marks })
    }

    /// Where the ends of the real knobs are.
    fn marks(path: Option<&Path>) -> Result<Marks, String> {
        let Some(path) = path else { return Ok(Marks::default()) };
        let shown = path.display();
        let text = std::fs::read_to_string(path).map_err(|err| format!("can't read '{shown}': {err}"))?;
        Marks::read(&text).map_err(|why| format!("'{shown}', {why}"))
    }

    /// Reads the board behind the knobs on a thread of its own.
    #[cfg(target_os = "linux")]
    fn follow_knobs(link: Link, clock: Clock) -> Result<(), String> {
        use board_cable::{Kind, Port};
        // Nobody may be reading the log. No hand waits for that, so its sentences have a thread of their own.
        let (to, from) = std::sync::mpsc::sync_channel::<String>(64);
        std::thread::spawn(move || from.iter().for_each(|line| say(&line)));
        let told = move |line: &str| drop(to.try_send(format!("Knobs: {line}.")));
        let run = move || follow(link, move || clock.now(), || Port::find(Kind::Knobs), told);
        std::thread::Builder::new().name("knobs".into()).spawn(run).map(drop).map_err(|err| format!("no thread: {err}"))
    }

    #[cfg(not(target_os = "linux"))]
    fn follow_knobs(_: Link, _: Clock) -> Result<(), String> {
        Err("'--knobs' only works on Linux".into())
    }

    /// Listens at a place that nobody else uses. What a mixer that crashed left there is taken away.
    fn open(path: &Path) -> Result<UnixListener, String> {
        let shown = path.display();
        if let Ok(about) = path.symlink_metadata() {
            if !about.file_type().is_socket() {
                return Err(format!("'{shown}' is there already, and it isn't a socket"));
            }
            std::fs::remove_file(path).map_err(|err| format!("can't take '{shown}' away: {err}"))?;
        }
        UnixListener::bind(path).map_err(|err| format!("can't listen at '{shown}': {err}"))
    }

    /// Only one mixer works in a folder. The lock ends with the program, also when it crashes.
    fn lock(folder: &Path) -> Result<File, String> {
        let shown = folder.display();
        let about = folder.metadata().map_err(|err| format!("can't open the folder '{shown}': {err}"))?;
        if !about.is_dir() || about.mode() & 0o077 != 0 {
            return Err(format!("'{shown}' has to be a folder that only you may open: chmod 700"));
        }
        let file = File::options().write(true).create(true).truncate(false).open(folder.join("lock"));
        let file = file.map_err(|err| format!("can't write in '{shown}': {err}"))?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(TryLockError::WouldBlock) => Err(format!("another mixer works in '{shown}'")),
            Err(TryLockError::Error(err)) => Err(format!("can't lock '{shown}': {err}")),
        }
    }

    pub fn run(args: Vec<OsString>) -> Result<(), String> {
        let o = read(args)?;
        let marks = marks(o.marks.as_deref())?;
        // A mixer without one of its threads would go on and be silent. It is better to end, and to be started again.
        let usual = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            usual(info);
            std::process::exit(101);
        }));
        let _lock = lock(&o.at)?;
        let clock = Clock::start();
        let not_saved = Arc::new(AtomicU64::new(0));
        let tape = |name: &str| {
            let path = o.save.as_ref().map(|folder| folder.join(name));
            let tape = path.map(|path| {
                Tape::start(&path, Arc::clone(&not_saved))
                    .map_err(|err| format!("can't write '{}': {err}", path.display()))
            });
            tape.transpose()
        };
        let blocks = Blocks { piece: o.piece, card: o.block, late: o.late };
        let lines = [Arc::new(Line::default()), Arc::new(Line::default())];
        let lost: [Arc<AtomicU64>; 2] = Default::default();
        let mut sources = Vec::new();
        let mut inputs = Vec::new();
        for ((name, line), lost) in ['a', 'b'].into_iter().zip(&lines).zip(&lost) {
            let (feed, inlet) = input(o.rate, blocks);
            sources.push(Source::Own(Box::new(inlet)));
            let (line, tape) = (Arc::clone(line), tape(&name.to_string())?);
            let (name_of_it, lost) = (name.to_ascii_uppercase(), Arc::clone(lost));
            let receiver = Receiver::new(feed);
            let input = Input { name: name_of_it, receiver, lost, longest: o.piece, line, clock, tape };
            inputs.push((input, open(&o.at.join(name.to_string()))?));
        }
        let sources: [Source; 2] = sources.try_into().map_err(|_| "a mixer has two players")?;
        let mixer = LiveMixer::new(o.rate, sources);
        let (shared, known, told) = (mixer.shared(), Arc::new(Known::default()), Arc::new(Told::default()));
        let hands = Hands {
            shared: Arc::clone(&shared),
            known: Arc::clone(&known),
            told: Arc::clone(&told),
            lines,
            not_saved: Arc::clone(&not_saved),
            clock,
        };
        let knobs = o.knobs.then(|| Link::new(Panel::new(marks), Arc::clone(&shared), Arc::clone(&known)));
        let tapes = match (tape("out")?, tape("desk")?, tape("turns")?) {
            (Some(out), Some(desk), Some(turns)) => Some(Tapes::new(out, desk, turns)),
            _ => None,
        };
        let card = Card {
            desk: Desk::new(mixer, clock.now()),
            shared: Arc::clone(&shared),
            known,
            told: Arc::clone(&told),
            clock,
            rate: o.rate,
            block: o.block,
            drift: o.drift,
            lost,
            tapes,
        };
        // The last place that opens. Whoever finds it finds the others too.
        let at_hands = open(&o.at.join("hands"))?;
        at_hands.set_nonblocking(true).map_err(|err| format!("can't listen for the controls: {err}"))?;

        say(&format!(
            "Mixer: {} frames per second, blocks of {}, {OUTS} outputs of a pretend card. Nothing is played.",
            o.rate, o.block
        ));
        for (input, at) in inputs {
            std::thread::spawn(move || input.listen(&at));
        }
        std::thread::spawn(move || hands.listen(&at_hands));
        std::thread::spawn(move || card.play());
        if let Some(link) = knobs {
            follow_knobs(link, clock)?;
        }
        // Says what changes, in the words of the mixer.
        std::thread::spawn(move || {
            let (mut watch, mut said) = (Watch::default(), Vec::new());
            loop {
                let open = told.open.load(Ordering::Relaxed);
                let says = says(&shared.look(&mut watch, clock.now()), open);
                for line in says.iter().filter(|line| !said.contains(*line)) {
                    say(line);
                }
                said = says;
                std::thread::sleep(Duration::from_millis(50));
            }
        });

        let mut nothing = [0; 64];
        while !matches!(std::io::stdin().read(&mut nothing), Ok(0) | Err(_)) {}
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn options(line: &str) -> Result<Options, String> {
            read(line.split_whitespace().map(OsString::from).collect())
        }

        #[test]
        fn options_are_read_and_mistakes_are_told() {
            let o = options("--at x --block 64 --save y --drift -90").unwrap();
            assert_eq!((o.at, o.block, o.piece, o.drift, o.save), ("x".into(), 64, 256, -90, Some("y".into())));
            for (line, says) in [
                ("", "--at"),
                ("--at", "'--at' needs a value"),
                ("--at x --rate 8000", "'--rate' needs a whole number"),
                ("--at x --loud 1", "no option '--loud'"),
                ("--at x --marks y", "needs '--knobs'"),
            ] {
                assert!(options(line).unwrap_err().contains(says), "{line}");
            }
        }

        #[test]
        #[cfg(target_os = "linux")]
        fn the_real_knobs_are_only_used_when_somebody_says_so() {
            assert!(!options("--at x").unwrap().knobs);
            let o = options("--knobs --at x --marks y").unwrap();
            assert_eq!((o.knobs, o.marks, o.at), (true, Some("y".into()), "x".into()));
        }

        #[test]
        fn one_folder_has_one_mixer_and_nobody_else_may_open_it() {
            use std::os::unix::fs::PermissionsExt;
            let folder = std::env::temp_dir().join(format!("deck-mixer-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let mode = |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
            mode(0o755);
            assert!(lock(&folder).unwrap_err().contains("chmod 700"));
            mode(0o700);
            let first = lock(&folder).unwrap();
            assert!(lock(&folder).unwrap_err().contains("another mixer"));
            drop(first);
            assert!(lock(&folder).is_ok());
            // A socket that was left behind goes away. A file doesn't.
            drop(open(&folder.join("a")).unwrap());
            assert!(open(&folder.join("a")).is_ok());
            std::fs::write(folder.join("b"), "mine").unwrap();
            assert!(open(&folder.join("b")).unwrap_err().contains("isn't a socket"));
            std::fs::remove_dir_all(&folder).unwrap();
        }
    }
}
