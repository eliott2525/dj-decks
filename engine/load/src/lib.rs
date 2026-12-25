//! The one way to bring a song from a stick to the deck.
//!
//! - The song can play as soon as its first second is decoded. The rest comes while it plays.
//! - The file is read once, from its start to its end, by one thread. The decoder and the checksum get the same bytes. So
//!   nobody can say "this is the right file" about other bytes than the ones that are heard, also when the file or the
//!   stick was exchanged in the meantime.
//! - The stick is only needed until the last byte was read. Decoding can take longer, and goes on without it.
//! - A song that doesn't fit into the memory is refused, also when it lies about its length.
//! - Whoever asks never waits. [`Load::turn`] gives what has happened since the last time.
//!
//! A program that loads more than a few songs calls [`give_songs_back`] first.
//!
//! The rules are D2 to D9 and D12 of `screen/SPEC.md`, for each program that has a deck.
#![deny(unsafe_code)]

mod memory;
#[allow(unsafe_code)]
mod os;
mod room;

use deck_core::Track;
use deck_decode::{Decoding, Outcome};
use memory::{Memory, Source};
pub use os::give_songs_back;
use room::Room;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

/// How often the first second is looked for.
const LOOK: Duration = Duration::from_micros(2500);

/// So long a song waits for room in the memory. Looking for the beats of an hour of music takes some seconds.
const PATIENCE: Duration = Duration::from_secs(60);

/// No song has more bytes than this, and a damaged disk can say any length.
const LONGEST: u64 = 16 << 30;

/// What the library says about a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expected {
    /// Its length in bytes.
    pub size: u64,
    /// The first half of its BLAKE3 checksum.
    pub sum: [u8; 16],
}

/// Whether the bytes that were read are the expected ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identity {
    /// All of them. Only then does what the library says belong to this sound.
    Same,
    /// It is another file, or a damaged one.
    Other,
    /// Nobody can say. The file couldn't be read to its end, or nobody said what to expect.
    Unknown,
}

/// What happens to a song. `Open` or `Refused` comes once, and only `NoRoom` can come before it. Then `Read` always follows,
/// once. After `Open`, `End` comes too, before or after `Read`.
#[derive(Debug, Clone)]
pub enum Step {
    /// With `true`, it waits, because the songs before it still fill the memory. With `false`, that is over. The stick and the
    /// file aren't to blame.
    NoRoom(bool),
    /// The first second is there, or all that is in the file if that is less: it can go on the deck.
    Open(Arc<Track>),
    /// It can't be played. The text is for the owner, in plain English. What was on the deck stays there.
    Refused(String),
    /// From here on, the stick isn't needed for this song. `sum` as in [`Expected`]: `None` when the file couldn't be read
    /// to its end.
    Read { identity: Identity, sum: Option<[u8; 16]> },
    /// The whole song is decoded, or as much of it as there is.
    End(Outcome),
}

/// A step, and how long after the choice of the song it happened.
#[derive(Debug, Clone)]
pub struct Told {
    pub after: Duration,
    pub step: Step,
}

/// The bytes of a file, wherever they are. Each call may take as long as a slow stick needs. A `File` is one.
pub trait Bytes: Send + 'static {
    fn length(&mut self) -> io::Result<u64>;
    /// Reads some bytes from this place on, and says how many. 0 is the end of the file.
    fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize>;
}

impl Bytes for File {
    fn length(&mut self) -> io::Result<u64> {
        Ok(self.metadata()?.len())
    }

    fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize> {
        self.seek(SeekFrom::Start(place))?;
        self.read(to)
    }
}

/// A song that is being loaded.
///
/// Dropping it before it has told about `Open` stops everything. After that, the song goes on being read for as long as
/// somebody holds the track. [`Load::stop`] stops it also then.
#[derive(Debug)]
pub struct Load {
    begun: Instant,
    steps: Receiver<Told>,
    memory: Arc<Memory>,
    /// `Open` or `Refused` was told.
    begins: bool,
    open: bool,
    /// `Read` came before the song could be played, and waits.
    early: Option<Told>,
    /// `Read` and `End` were told.
    read: bool,
    ended: bool,
}

/// Tells the steps of one song, from any of its threads.
#[derive(Clone)]
struct Teller {
    begun: Instant,
    steps: Sender<Told>,
}

impl Teller {
    fn tell(&self, step: Step) {
        // Nobody listens any more when the load was dropped.
        let _ = self.steps.send(Told { after: self.begun.elapsed(), step });
    }
}

impl Load {
    /// Starts to load a file, at the moment in which somebody has chosen the song. It doesn't even open the file here,
    /// because a stick can take long for that too.
    pub fn start(file: &Path, expected: Option<Expected>) -> Load {
        let file = file.to_path_buf();
        let open = move || {
            // Opening a pipe would wait for somebody who writes into it.
            if !std::fs::metadata(&file)?.is_file() {
                return Err(io::Error::other("it isn't an ordinary file"));
            }
            File::open(file)
        };
        Load::from(open, expected)
    }

    /// The same with bytes that come from somewhere else. `open` runs on the thread that reads.
    pub fn from<B: Bytes>(open: impl FnOnce() -> io::Result<B> + Send + 'static, expected: Option<Expected>) -> Load {
        Load::with_memory(open, expected, Memory::new(memory::MOST), Room::here())
    }

    fn with_memory<B: Bytes>(
        open: impl FnOnce() -> io::Result<B> + Send + 'static,
        expected: Option<Expected>,
        memory: Memory,
        // What else is in the memory of the computer.
        room: Arc<Room>,
    ) -> Load {
        let (begun, memory) = (Instant::now(), Arc::new(memory));
        let (steps, told) = channel();
        let teller = Teller { begun, steps };
        let (own, on_thread) = (Arc::clone(&memory), teller.clone());
        let reading = std::thread::Builder::new().name("deck-load".into());
        if let Err(err) = reading.spawn(move || read(open, expected, room, &own, &on_thread)) {
            teller.tell(Step::Refused(format!("the computer has no room for more work: {err}")));
            teller.tell(Step::Read { identity: Identity::Unknown, sum: None });
        }
        Load { begun, steps: told, memory, begins: false, open: false, early: None, read: false, ended: false }
    }

    /// The moment in which somebody chose the song.
    pub fn begun(&self) -> Instant {
        self.begun
    }

    /// Nobody will hear this song any more, also when somebody still holds its track for a moment. The stick is free for
    /// the next one. What is decoded already stays in the track.
    pub fn stop(self) {
        self.memory.let_go(true);
    }

    /// With `true`, the stick is free for something that has to come first, until `false` comes. The song goes on with
    /// what was read before.
    pub fn pause(&self, paused: bool) {
        self.memory.pause(paused);
    }

    /// The next step, if it has happened. It never waits.
    pub fn turn(&mut self) -> Option<Told> {
        if self.begins
            && let Some(early) = self.early.take()
        {
            return Some(early);
        }
        loop {
            let told = match self.steps.try_recv() {
                Ok(told) => told,
                Err(TryRecvError::Empty) => return None,
                // All threads are gone. One that stopped with an error has said nothing.
                Err(TryRecvError::Disconnected) => Told { after: self.begun.elapsed(), step: self.unsaid()? },
            };
            match told.step {
                Step::NoRoom(_) => {}
                Step::Open(_) | Step::Refused(_) => {
                    self.begins = true;
                    self.open = matches!(told.step, Step::Open(_));
                }
                Step::Read { .. } => {
                    self.read = true;
                    if !self.begins {
                        // Then the song is about to open.
                        self.early = Some(told);
                        continue;
                    }
                }
                Step::End(_) => self.ended = true,
            }
            return Some(told);
        }
    }

    /// The next step that nobody will say any more.
    fn unsaid(&self) -> Option<Step> {
        if !self.begins {
            Some(Step::Refused("the file stopped the program that reads it".into()))
        } else if !self.read {
            Some(Step::Read { identity: Identity::Unknown, sum: None })
        } else if self.open && !self.ended {
            Some(Step::End(Outcome { cut: true, ..Outcome::default() }))
        } else {
            None
        }
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        self.memory.let_go(!self.open);
    }
}

/// The thread that reads the stick. Nobody else touches the file.
fn read<B: Bytes>(
    open: impl FnOnce() -> io::Result<B>,
    expected: Option<Expected>,
    room: Arc<Room>,
    memory: &Arc<Memory>,
    teller: &Teller,
) {
    let unknown = Step::Read { identity: Identity::Unknown, sum: None };
    let opened = open().and_then(|mut bytes| Ok((bytes.length()?, bytes)));
    let (length, mut bytes) = match opened {
        Ok(opened) => opened,
        Err(err) => {
            teller.tell(Step::Refused(deck_decode::Problem::Unreadable(err.to_string()).to_string()));
            teller.tell(unknown);
            return;
        }
    };
    if length > LONGEST {
        teller.tell(Step::Refused(format!("it says that it has {} GB, and no song has that much", length >> 30)));
        teller.tell(unknown);
        return;
    }
    let source = memory.open(length);
    let (own, on_thread, compare) = (Arc::clone(memory), teller.clone(), expected.is_some());
    let decoding = std::thread::Builder::new().name("deck-load-open".into());
    if let Err(err) = decoding.spawn(move || decode(source, length, compare, &room, &own, &on_thread)) {
        teller.tell(Step::Refused(format!("the computer has no room for more work: {err}")));
        teller.tell(unknown);
        return;
    }
    let sum = memory.read(&mut bytes, length);
    // The file is closed before anybody hears that the stick isn't needed.
    drop(bytes);
    let identity = match (sum, expected) {
        (Some(sum), Some(expected)) if (length, sum) == (expected.size, expected.sum) => Identity::Same,
        (Some(_), Some(_)) => Identity::Other,
        _ => Identity::Unknown,
    };
    teller.tell(Step::Read { identity, sum });
}

/// The thread that waits for the decoder. It holds the track only until it was told. `length` is that of the file, and
/// `compare` when somebody has said what to expect.
fn decode(mut source: Source, length: u64, compare: bool, room: &Room, memory: &Memory, teller: &Teller) {
    let refuse = |why: String| {
        teller.tell(Step::Refused(why));
        // Then the rest of the file says nothing that anybody asked for, and the stick is free for the next song.
        if !compare {
            memory.let_go(true);
        }
    };
    let mut start = [0; room::START];
    // An error comes to the decoder too.
    let there = source.read(&mut start).and_then(|there| source.seek(SeekFrom::Start(0)).map(|_| there)).unwrap_or(0);
    let decoding: Decoding = match deck_decode::open_from(source) {
        Ok(decoding) => decoding,
        Err(problem) => return refuse(problem.to_string()),
    };
    let track = Arc::clone(&decoding.track);
    let frames = match room::needs(&track, decoding.guessed, length, &start[..there], room) {
        Ok(frames) => frames,
        Err(why) => return refuse(why),
    };
    if !waits_for_room(room, &track, frames, memory, teller) {
        return refuse("the songs before it still fill the memory of this computer".into());
    }
    while decoding.outcome().is_none() && track.decoded() < u64::from(track.rate()) {
        std::thread::sleep(LOOK);
    }
    // The stick was pulled out before the first second was there. Such a piece must not end a song that plays.
    if track.decoded() < u64::from(track.rate())
        && decoding.outcome().is_some_and(|outcome| outcome.cut)
        && let Some(why) = memory.unreadable()
    {
        return refuse(deck_decode::Problem::Unreadable(why).to_string());
    }
    // A file can say another length than it has.
    memory.stop_at(&track, room.most_frames());
    teller.tell(Step::Open(track));
    let outcome = decoding.wait_without_track();
    teller.tell(Step::End(outcome));
}

/// Songs that left the deck can still fill the memory, and a computer without any stops the program. So this one waits
/// until they are gone, and what is on the deck plays on. Gives `false` when that takes too long.
fn waits_for_room(room: &Room, track: &Arc<Track>, frames: u64, memory: &Memory, teller: &Teller) -> bool {
    let begun = Instant::now();
    let mut told = false;
    while !room.takes(track, frames) {
        if memory.is_stopped() {
            return true;
        }
        if begun.elapsed() > PATIENCE {
            memory.let_go(true);
            return false;
        }
        if !std::mem::replace(&mut told, true) {
            teller.tell(Step::NoRoom(true));
        }
        memory.hold(true);
        std::thread::sleep(LOOK);
    }
    memory.hold(false);
    if told {
        teller.tell(Step::NoRoom(false));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Wav(Vec<u8>);

    impl Bytes for Wav {
        fn length(&mut self) -> io::Result<u64> {
            Ok(self.0.len() as u64)
        }

        fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize> {
            let rest = self.0.get(place as usize..).unwrap_or_default();
            let count = rest.len().min(to.len());
            to[..count].copy_from_slice(&rest[..count]);
            Ok(count)
        }
    }

    /// Starts to load 10 seconds of music.
    fn song(says_its_length: bool, room: &Arc<Room>) -> Load {
        let bytes = 10 * 44_100 * 4_u32;
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x44\xac\0\0\x10\xb1\x02\0\x04\0\x10\0data".to_vec();
        wav.extend(if says_its_length { bytes.to_le_bytes() } else { [0; 4] });
        wav.resize(wav.len() + bytes as usize, 1);
        Load::with_memory(move || Ok(Wav(wav)), None, Memory::new(memory::MOST), Arc::clone(room))
    }

    /// An MP3 that doesn't say its length: 3 seconds of silence with 32 kilobits a second, and `loud` seconds with 320. An empty
    /// frame is silent, so nobody has to pack anything.
    fn quiet_at_first(loud: usize) -> Vec<u8> {
        let frame = |bits: u8, bytes: usize| {
            let mut frame = vec![0xff, 0xfb, bits << 4, 0x64];
            frame.resize(bytes, 0);
            frame
        };
        // Each has 1152 samples.
        let many = |seconds: usize| seconds * 44_100 / 1152;
        [frame(1, 104).repeat(many(3)), frame(14, 1044).repeat(many(loud))].concat()
    }

    fn step(load: &mut Load) -> Step {
        loop {
            match load.turn() {
                Some(told) => return told.step,
                None => std::thread::sleep(LOOK),
            }
        }
    }

    fn track(load: &mut Load) -> Arc<Track> {
        match step(load) {
            Step::Open(track) => track,
            other => panic!("{other:?}"),
        }
    }

    /// The first step on a computer with so many bytes.
    fn first(says_its_length: bool, computer: u64) -> Step {
        step(&mut song(says_its_length, &Arc::new(Room::new(computer))))
    }

    #[test]
    fn a_song_that_doesnt_fit_never_opens() {
        // In memory, it takes 3.5 MB, and it may take a third.
        for says_its_length in [true, false] {
            assert!(matches!(first(says_its_length, 12_000_000), Step::Open(_)), "{says_its_length}");
            assert!(matches!(first(says_its_length, 10_000_000), Step::Refused(_)), "{says_its_length}");
        }
    }

    /// By its first sound, it would last ten times as long as it does.
    #[test]
    fn a_song_whose_length_is_a_guess_opens_and_has_its_own_length_at_the_end() {
        let file = quiet_at_first(20);
        let with = |memory: u64| {
            let (file, room) = (file.clone(), Arc::new(Room::new(memory)));
            Load::with_memory(move || Ok(Wav(file)), None, Memory::new(memory::MOST), room)
        };
        // 23 seconds take 8 MB, and it may take a third.
        let mut load = with(30_000_000);
        let track = track(&mut load);
        let seconds = |frames: u64| frames / 44_100;
        // The guess is gone once the song was read to its end, and a fast computer is there before anybody can look.
        let guess = track.expected_len();
        assert!(guess.is_some_and(|guess| seconds(guess) > 100) || track.len().is_some(), "{guess:?}");
        while !matches!(step(&mut load), Step::End(Outcome { cut: false, .. })) {}
        assert_eq!(track.len().map(seconds), Some(22));
        // Also with the most that an MP3 packs into a second, this one is too long.
        let Step::Refused(why) = step(&mut with(15_000_000)) else { panic!("it has no room") };
        assert!(why.contains("minutes long"), "{why}");
    }

    #[test]
    fn a_song_waits_until_the_one_before_the_last_is_gone() {
        for says_its_length in [true, false] {
            // Two of them fit into two thirds.
            let room = Arc::new(Room::new(12_000_000));
            let (mut first, mut second) = (song(says_its_length, &room), song(says_its_length, &room));
            let (off_the_deck, on_the_deck) = (track(&mut first), track(&mut second));
            let waits = |load: &mut Load| {
                assert!(matches!(step(load), Step::NoRoom(true)), "it says why nothing comes");
                for _ in 0..80 {
                    assert!(load.turn().is_none(), "there is no room for it");
                    std::thread::sleep(LOOK);
                }
            };
            let mut third = song(says_its_length, &room);
            waits(&mut third);
            // Somebody chooses another one, and that one waits too.
            drop(third);
            let mut fourth = song(says_its_length, &room);
            waits(&mut fourth);
            drop(off_the_deck);
            assert!(matches!(step(&mut fourth), Step::NoRoom(false)));
            let coming = track(&mut fourth);
            // It waited, and has lost nothing.
            while !matches!(step(&mut fourth), Step::End(_)) {}
            assert_eq!((coming.len(), on_the_deck.len()), (Some(441_000), Some(441_000)));
        }
    }
}
