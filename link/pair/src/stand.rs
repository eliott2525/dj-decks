//! For tests, and to show it: makes a stick, starts two players, and is the cable between them. The cable is two pairs of
//! sockets with this program in the middle. No port is opened, and nothing leaves this computer.

use crate::DECKS;
use deck_bench::tracks::places;
use deck_core::Track;
use decks_store::Ready;
use decks_types::{AudioId, Damage, Grid, Library, Playlist, Song};
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
use serde_json::Value;
use std::error::Error;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufRead, BufReader, IoSlice, Read, Write};
use std::mem::MaybeUninit;
use std::net::Shutdown;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{self, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub const RATE: u32 = 48_000;
/// Bytes of a second of these files: two numbers of 4 bytes for each frame.
pub const SECOND: u64 = RATE as u64 * 8;
/// Frames of one beat at 120 BPM.
pub const BEAT: u64 = RATE as u64 / 2;

/// A song that is no music: each frame says its own place, from `first` on.
#[derive(Debug, Clone, Copy)]
pub struct Made {
    /// The number that the library knows it by.
    pub id: u8,
    pub title: &'static str,
    pub first: u64,
    pub seconds: u32,
    /// Whether the library knows its beats: 120 a minute.
    pub beats: bool,
}

impl Made {
    pub fn frames(&self) -> u64 {
        u64::from(self.seconds) * u64::from(RATE)
    }

    fn file(&self) -> Vec<u8> {
        let sound = places(self.first, self.frames() as usize);
        let bytes = sound.len() as u32 * 8;
        let mut file = b"RIFF".to_vec();
        file.extend((36 + bytes).to_le_bytes());
        // Two channels of numbers with a point, in 32 bits.
        file.extend(b"WAVEfmt \x10\0\0\0\x03\0\x02\0");
        file.extend([RATE, RATE * 8].iter().flat_map(|n| n.to_le_bytes()));
        file.extend(b"\x08\0\x20\0data");
        file.extend(bytes.to_le_bytes());
        file.extend(sound.as_flattened().iter().flat_map(|n| n.to_le_bytes()));
        file
    }
}

/// Writes these songs to a folder with the code of the Mac app, and one playlist. A folder that was written before
/// is brought up to date.
pub fn write_stick(top: &Path, songs: &[Made]) -> Result<()> {
    let from = top.with_extension("music");
    fs::create_dir_all(top)?;
    fs::create_dir_all(&from)?;
    let mut library = Library { decoder: 1, ..Library::default() };
    let mut files = Vec::new();
    for made in songs {
        let file = from.join(format!("{}.wav", made.title));
        fs::write(&file, made.file())?;
        files.push(file);
        library.songs.push(Song {
            id: AudioId([made.id; 16]),
            place: String::new(),
            size: 0,
            sum: [0; 16],
            title: made.title.into(),
            artist: "No music".into(),
            album: String::new(),
            genre: String::new(),
            seconds: f64::from(made.seconds),
            found_grid: made.beats.then_some(Grid { bpm: 120.0, first: 0.0, bar: true }),
            beats_doubt: false,
            bar_doubt: false,
            found_key: None,
            key_doubt: false,
            damage: Damage::default(),
            added: 20_000,
        });
    }
    library.playlists.push(Playlist { name: "Tonight".into(), songs: (0..songs.len() as u32).collect() });
    let wave = |id: AudioId| {
        let made = songs.iter().find(|made| made.id == id.0[0])?;
        let track = Track::from_frames(RATE, &places(made.first, made.frames() as usize));
        Some(decks_wave::draw(&track).to_bytes())
    };
    let load = decks_store::Load { library, files, wave: &wave, still: &|_, _| true, last: 0 };
    let filled = decks_store::fill(&Ready::test_folder(top)?, &load, &AtomicBool::new(false), &mut |_| {})?;
    if !filled.failed.is_empty() || filled.missing > 0 || filled.stopped {
        return Err(format!("the stick wasn't written: {:?}, {} bytes missing", filled.failed, filled.missing).into());
    }
    fs::remove_dir_all(&from)?;
    Ok(())
}

/// Each file and folder: its place, its length, when it was changed, who may do what, and the checksum of its bytes.
pub type Tree = Vec<(PathBuf, u64, SystemTime, u32, String)>;

/// Everything about a folder that a writer would change.
pub fn tree(top: &Path) -> io::Result<Tree> {
    let mut all = Vec::new();
    walk(top, &mut |path, about| {
        let sum = if about.is_file() { blake3::hash(&fs::read(path)?).to_string() } else { String::new() };
        let place = path.strip_prefix(top).unwrap_or(path).to_path_buf();
        all.push((place, about.len(), about.modified()?, about.permissions().mode(), sum));
        Ok(())
    })?;
    all.sort();
    Ok(all)
}

/// The folder last, so that it can be closed for writing.
fn walk(path: &Path, each: &mut dyn FnMut(&Path, &fs::Metadata) -> io::Result<()>) -> io::Result<()> {
    let about = path.symlink_metadata()?;
    if about.is_dir() {
        for entry in fs::read_dir(path)? {
            walk(&entry?.path(), each)?;
        }
    }
    each(path, &about)
}

/// From now on, nobody can write in this folder: not this program, and none that it starts.
pub fn close_for_writing(top: &Path) -> io::Result<()> {
    walk(top, &mut |path, about| {
        fs::set_permissions(path, fs::Permissions::from_mode(if about.is_dir() { 0o555 } else { 0o444 }))
    })
}

/// An empty folder for a test, also when the last one left closed folders there.
pub fn fresh(folder: &Path) -> io::Result<()> {
    if folder.exists() {
        // A folder must be open before it can be looked into.
        fn open(path: &Path) -> io::Result<()> {
            if path.symlink_metadata()?.is_dir() {
                fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
                for entry in fs::read_dir(path)? {
                    open(&entry?.path())?;
                }
            }
            Ok(())
        }
        open(folder)?;
        fs::remove_dir_all(folder)?;
    }
    fs::create_dir_all(folder)
}

/// A player in a program of its own.
pub struct Child {
    process: process::Child,
    control: UnixStream,
    answers: BufReader<ChildStdout>,
}

impl Child {
    /// `args` as in `deck-pair player`.
    pub fn start<S: AsRef<OsStr>>(program: &Path, args: &[S]) -> Result<Child> {
        let (control, its) = UnixStream::pair()?;
        let mut command = Command::new(program);
        command.arg("player").args(args).stdin(Stdio::from(OwnedFd::from(its))).stdout(Stdio::piped());
        let mut process = command.spawn()?;
        let answers = BufReader::new(process.stdout.take().ok_or("the player has no output")?);
        Ok(Child { process, control, answers })
    }

    /// Tells it one thing, and waits until that is done.
    pub fn say(&mut self, line: &str) -> Result<Value> {
        self.control.write_all(format!("{line}\n").as_bytes())?;
        self.answer(line)
    }

    fn answer(&mut self, to: &str) -> Result<Value> {
        let mut line = String::new();
        self.answers.read_line(&mut line)?;
        let answer: Value = serde_json::from_str(&line).map_err(|err| format!("no answer to '{to}': {err}"))?;
        match answer["error"].as_str() {
            Some(why) => Err(format!("'{to}': {why}").into()),
            None => Ok(answer),
        }
    }

    pub fn state(&mut self) -> Result<Value> {
        self.say("state")
    }

    /// Gives it one end of a new cable.
    fn plug(&mut self, end: UnixStream) -> Result<()> {
        let ends = [end.as_fd()];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut beside = SendAncillaryBuffer::new(&mut space);
        if !beside.push(SendAncillaryMessage::ScmRights(&ends)) {
            return Err("there is no room for the end of a cable".into());
        }
        sendmsg(&self.control, &[IoSlice::new(b"cable\n")], &mut beside, SendFlags::empty())?;
        self.answer("cable").map(drop)
    }

    /// Its power goes: it can't say goodbye.
    pub fn kill(mut self) -> io::Result<()> {
        self.process.kill()?;
        self.process.wait().map(drop)
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// How a cable goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    /// Both sides hear at once that it is closed, as when the other program ends.
    Closed,
    /// Nothing comes any more, and nobody says so, as when somebody pulls the cable out.
    Silent,
}

/// A cable between two players. Dropping it closes it.
pub struct Cable(Arc<Wire>);

struct Wire {
    ends: [UnixStream; 2],
    /// Bytes a second to the player without a stick. 0 is as fast as it goes.
    speed: u64,
    /// Bytes that went to that player, and after how many the cable goes.
    passed: AtomicU64,
    limit: AtomicU64,
    then: AtomicBool,
    silent: AtomicBool,
    cut: AtomicBool,
}

impl Cable {
    pub fn between(lender: &mut Child, borrower: &mut Child, speed: u64) -> Result<Cable> {
        let ((near_a, far_a), (near_b, far_b)) = (UnixStream::pair()?, UnixStream::pair()?);
        let wire = Arc::new(Wire {
            ends: [near_a.try_clone()?, near_b.try_clone()?],
            speed,
            passed: AtomicU64::new(0),
            limit: AtomicU64::new(u64::MAX),
            then: AtomicBool::new(false),
            silent: AtomicBool::new(false),
            cut: AtomicBool::new(false),
        });
        let (there, back) = (wire.clone(), wire.clone());
        let (from_a, to_b) = (near_a.try_clone()?, near_b.try_clone()?);
        thread::Builder::new().name("cable to B".into()).spawn(move || there.carry(from_a, to_b, true))?;
        thread::Builder::new().name("cable to A".into()).spawn(move || back.carry(near_b, near_a, false))?;
        lender.plug(far_a)?;
        borrower.plug(far_b)?;
        Ok(Cable(wire))
    }

    pub fn cut(&self, how: Cut) {
        self.0.cut(how);
    }

    /// The cable goes when so many bytes more went to the player without a stick, also in the middle of an answer.
    pub fn cut_after(&self, bytes: u64, how: Cut) {
        self.0.then.store(how == Cut::Silent, SeqCst);
        self.0.limit.store(self.0.passed.load(SeqCst) + bytes, SeqCst);
    }

    pub fn is_cut(&self) -> bool {
        self.0.cut.load(SeqCst)
    }

    /// Bytes that went to the player without a stick.
    pub fn passed(&self) -> u64 {
        self.0.passed.load(SeqCst)
    }
}

impl Drop for Cable {
    fn drop(&mut self) {
        self.0.cut(Cut::Closed);
    }
}

impl Wire {
    fn cut(&self, how: Cut) {
        match how {
            Cut::Silent => self.silent.store(true, SeqCst),
            // It fails when it is closed already.
            Cut::Closed => self.ends.iter().for_each(|end| drop(end.shutdown(Shutdown::Both))),
        }
        self.cut.store(true, SeqCst);
    }

    /// Carries one direction, until one side closes it. `counts`: this is the way to the player without a stick.
    fn carry(&self, mut from: UnixStream, mut to: UnixStream, counts: bool) {
        let mut piece = [0; 16 << 10];
        let mut free = Instant::now();
        while let Ok(more) = from.read(&mut piece)
            && more > 0
        {
            // Nobody hears it any more, and nobody hears that either.
            if self.silent.load(SeqCst) {
                continue;
            }
            let mut goes = more as u64;
            if counts {
                goes = goes.min(self.limit.load(SeqCst).saturating_sub(self.passed.load(SeqCst)));
                if self.speed > 0 {
                    free = free.max(Instant::now()) + Duration::from_secs_f64(goes as f64 / self.speed as f64);
                    thread::sleep(free.saturating_duration_since(Instant::now()));
                }
                self.passed.fetch_add(goes, SeqCst);
            }
            if to.write_all(&piece[..goes as usize]).is_err() {
                break;
            }
            if goes < more as u64 {
                self.cut(if self.then.load(SeqCst) { Cut::Silent } else { Cut::Closed });
            }
        }
        self.cut(Cut::Closed);
    }
}

/// Asks again and again, until `is` says yes. Gives the last state.
pub fn until(player: &mut Child, most: Duration, what: &str, is: impl Fn(&Value) -> bool) -> Result<Value> {
    let end = Instant::now() + most;
    loop {
        let state = player.state()?;
        if is(&state) {
            return Ok(state);
        }
        if Instant::now() > end {
            let (deck, pair) = (&state["deck"], &state["pair"]);
            return Err(format!("it took too long until {what}: {} {deck} {pair}", state["source"]).into());
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Whether this happened on the player without a stick.
pub fn noted(state: &Value, what: &str) -> bool {
    state["pair"]["journal"].as_array().is_some_and(|all| all.iter().any(|one| one[1].as_str() == Some(what)))
}

/// Shows the whole thing once, in half a minute: the cable is pulled out while a song is still coming.
pub fn story(program: &Path, folder: &Path) -> Result<()> {
    if folder.exists() {
        return Err(format!("{} is there already. Choose a new folder.", folder.display()).into());
    }
    let (stick, copies) = (folder.join("STICK"), folder.join("copies"));
    let long = Made { id: 1, title: "Long", first: 0, seconds: 24, beats: true };
    write_stick(&stick, &[long])?;
    let before = tree(&stick)?;
    println!("One song of 24 seconds is on the stick of player A. {} files in {DECKS}.", before.len());
    let number = |number| -> &OsStr { OsStr::new(number) };
    let mut a = Child::start(
        program,
        &[number("--number"), number("1"), number("--stick"), stick.as_ref(), number("--lends")],
    )?;
    let mut b = Child::start(program, &[number("--number"), number("2"), number("--copies"), copies.as_ref()])?;
    let soon = Duration::from_secs(20);

    let cable = Cable::between(&mut a, &mut b, 2_000_000)?;
    until(&mut b, soon, "the list is there", |state| state["source"]["is"] == "ready")?;
    println!("The cable is in. Player B shows the list of player A, and loads the song.");
    cable.cut_after(10 * SECOND, Cut::Silent);
    b.say("load Long")?;
    until(&mut b, soon, "the song is on the deck", |state| state["deck"]["state"] == "paused")?;
    b.say("tap play")?;
    let state =
        until(&mut b, soon, "the screen says that A doesn't answer", |state| state["source"]["is"] == "silent")?;
    println!(
        "The cable was pulled out. B plays at {} s, and has {} s of the song.",
        state["deck"]["place"], state["deck"]["read"]
    );
    let state = until(&mut b, soon, "the loop is on", |state| !state["deck"]["loop"].is_null())?;
    println!("Near the end of that, B went into a loop of {} beats.", state["deck"]["loop"]["beats"]);
    thread::sleep(Duration::from_secs(3));
    let cable = Cable::between(&mut a, &mut b, 2_000_000)?;
    until(&mut b, soon, "the rest is there", |state| noted(state, "read 1: Same") && noted(state, "end 1: whole"))?;
    println!("The cable is in again. The rest came, and the checksum over all bytes is right.");
    b.say("tap loop-out")?;
    until(&mut b, soon, "the song is over", |state| state["deck"]["state"] == "paused")?;
    println!("B left the loop and played to the end. What was heard: {}", b.say("heard")?);
    println!("{} MB went through the last cable.", cable.passed() / 1_000_000);
    if tree(&stick)? != before {
        return Err("the stick has changed".into());
    }
    println!("Nothing on the stick has changed.");
    Ok(())
}
