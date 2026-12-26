//! The bytes of one file in memory. One thread puts them in, in the order in which the stick gives them, and the decoder
//! takes them out. Neither the decoder nor the checksum ever reads the stick itself.

use crate::Bytes;
use deck_core::Track;
use deck_decode::MediaSource;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

/// What is read at once. A smaller piece comes sooner, and a stick is slower with many small ones.
const BLOCK: usize = 1 << 18;
/// At most this much of a file is in memory: more than a WAV of 25 minutes. A longer file is read as fast as it is decoded.
pub const MOST: usize = 256 << 20;
/// So many blocks after the one that the decoder reads come before the rest of the file.
const AHEAD: usize = 8;
/// How many blocks behind the decoder stay when there is no more room, because it can go back a little.
const BEHIND: usize = 8;

type Block = Arc<Vec<u8>>;

#[derive(Debug)]
pub struct Memory {
    inside: Mutex<Inside>,
    changed: Condvar,
    /// The most blocks that are in memory.
    most: usize,
    /// The track that the decoder makes, and the most frames that it may have.
    track: OnceLock<(Weak<Track>, u64)>,
}

#[derive(Debug)]
struct Inside {
    blocks: Vec<Option<Block>>,
    /// How many are there.
    held: usize,
    /// Which ones the decoder has had.
    heard: Vec<bool>,
    /// The decoder waits for this one.
    wanted: Option<usize>,
    /// The decoder is here.
    place: usize,
    /// Why nothing more comes.
    broken: Option<(ErrorKind, String)>,
    /// That was because of the file or the stick.
    unreadable: bool,
    /// Somebody holds the [`crate::Load`].
    asked: bool,
    /// Nobody wants to hear it any more.
    stopped: bool,
    /// Something else needs the stick first.
    paused: bool,
    /// The decoder waits until there is room for the sound.
    full: bool,
    /// The thread that reads is at work, and somebody decodes.
    reading: bool,
    decoding: bool,
}

/// What the thread that reads does next.
enum Work {
    Fetch(usize),
    Add(Block),
    Over,
}

/// The first half of a BLAKE3 checksum.
fn half(sum: &blake3::Hasher) -> [u8; 16] {
    *sum.finalize().as_bytes().first_chunk().unwrap_or(&[0; 16])
}

/// Says that nothing more comes, also when the thread that reads stops with an error. Otherwise the decoder would wait.
struct Ends<'a>(&'a Memory);

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        self.0.fail(ErrorKind::Other, "nobody reads this file any more".into());
        let mut inside = self.0.inside();
        inside.reading = false;
        let _old = inside.tidy();
        // Freeing a long file takes some milliseconds, and nobody may wait for the lock in that time.
        drop(inside);
    }
}

impl Memory {
    pub fn new(most: usize) -> Memory {
        let inside = Inside {
            blocks: Vec::new(),
            held: 0,
            heard: Vec::new(),
            wanted: None,
            place: 0,
            broken: None,
            unreadable: false,
            asked: true,
            stopped: false,
            paused: false,
            full: false,
            reading: true,
            decoding: false,
        };
        let most = (most / BLOCK).max(BEHIND + 2);
        Memory { inside: Mutex::new(inside), changed: Condvar::new(), most, track: OnceLock::new() }
    }

    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, inside: MutexGuard<'a, Inside>) -> MutexGuard<'a, Inside> {
        self.changed.wait(inside).unwrap_or_else(PoisonError::into_inner)
    }

    /// The first reason counts.
    fn fail(&self, kind: ErrorKind, why: String) {
        self.inside().broken.get_or_insert((kind, why));
        self.changed.notify_all();
    }

    /// The file can't be read any more, or it has changed.
    fn fail_to_read(&self, kind: ErrorKind, why: String) {
        self.inside().unreadable = true;
        self.fail(kind, why);
    }

    /// Why the file couldn't be read to its end, if that is because of the file or the stick.
    pub fn unreadable(&self) -> Option<String> {
        let inside = self.inside();
        inside.broken.as_ref().filter(|_| inside.unreadable).map(|(_, why)| why.clone())
    }

    /// Nobody asks about this file any more. With `stop`, nobody wants to hear it either.
    pub fn let_go(&self, stop: bool) {
        let mut inside = self.inside();
        inside.asked = false;
        // Nobody can say any more that it goes on.
        inside.paused = false;
        inside.stopped |= stop;
        drop(inside);
        self.changed.notify_all();
        if stop {
            self.fail(ErrorKind::Other, "nobody wants more of this song".into());
        }
    }

    /// With `true`, nothing is read until `false` comes. What the stick gives already still arrives.
    pub fn pause(&self, paused: bool) {
        if std::mem::replace(&mut self.inside().paused, paused) != paused {
            self.changed.notify_all();
        }
    }

    /// With `true`, the decoder gets nothing until `false` comes. The stick goes on being read.
    pub fn hold(&self, full: bool) {
        self.inside().full = full;
        self.changed.notify_all();
    }

    /// Nobody wants to hear it any more.
    pub fn is_stopped(&self) -> bool {
        self.inside().stopped
    }

    /// The decoder gets nothing more once this track has more than so many frames. The track is only looked at, because
    /// whoever holds it wants to hear it.
    pub fn stop_at(&self, track: &Arc<Track>, frames: u64) {
        let _ = self.track.set((Arc::downgrade(track), frames));
    }

    fn is_too_long(&self) -> bool {
        self.track.get().is_some_and(|(track, most)| track.upgrade().is_some_and(|track| track.decoded() > *most))
    }

    /// The length of the file is known now. Gives what the decoder reads.
    pub fn open(self: &Arc<Self>, length: u64) -> Source {
        let mut inside = self.inside();
        inside.blocks = vec![None; usize::try_from(length.div_ceil(BLOCK as u64)).unwrap_or(0)];
        inside.heard = vec![false; inside.blocks.len()];
        inside.decoding = true;
        Source { memory: Arc::clone(self), length, place: 0, now: None }
    }

    /// Reads all of the file once, and gives its checksum: `None` when it couldn't be read to its end, or when nobody asks
    /// any more. What the decoder waits for comes first.
    pub fn read(&self, from: &mut impl Bytes, length: u64) -> Option<[u8; 16]> {
        let _ends = Ends(self);
        let count = self.inside().blocks.len();
        let mut sum = blake3::Hasher::new();
        // The checksum has all the blocks before this one.
        let mut next = 0;
        // The checksum of each block that was read, when some may have to be read a second time.
        let mut sums = vec![None; if count > self.most { count } else { 0 }];
        loop {
            match self.work(next) {
                Work::Over => return (next == count).then(|| half(&sum)),
                Work::Add(block) => {
                    sum.update(&block);
                    next += 1;
                }
                Work::Fetch(at) => match fetch(from, at, length) {
                    Ok(block) => {
                        if let Some(before) = sums.get_mut(at) {
                            // When it was dropped from memory, what comes now must be what the decoder and the checksum
                            // have seen.
                            let now = blake3::hash(&block);
                            if *before.get_or_insert(now) != now {
                                self.fail_to_read(
                                    ErrorKind::InvalidData,
                                    "the file has changed while it was read".into(),
                                );
                                continue;
                            }
                        }
                        let mut inside = self.inside();
                        inside.held += 1;
                        inside.blocks[at] = Some(Arc::new(block));
                        drop(inside);
                        self.changed.notify_all();
                    }
                    Err(err) => self.fail_to_read(err.kind(), err.to_string()),
                },
            }
        }
    }

    /// `next` is the first block that the checksum doesn't have.
    fn work(&self, next: usize) -> Work {
        let mut inside = self.inside();
        loop {
            if inside.broken.is_some() || !(inside.asked || inside.decoding) {
                return Work::Over;
            }
            if inside.paused {
                inside = self.wait(inside);
                continue;
            }
            if let Some(at) = inside.wanted
                && inside.blocks[at].is_none()
            {
                // It gets this one also when nothing can go. That only happens after it went back.
                if inside.held >= self.most {
                    inside.make_room(next);
                }
                return Work::Fetch(at);
            }
            match inside.blocks.get(next) {
                None if inside.may_come_back() => {
                    inside = self.wait(inside);
                    continue;
                }
                None => return Work::Over,
                Some(Some(block)) => return Work::Add(Arc::clone(block)),
                Some(None) => {}
            }
            if inside.held < self.most {
                return Work::Fetch(inside.soon().unwrap_or(next));
            }
            if inside.make_room(next) {
                return Work::Fetch(next);
            }
            // The decoder has to go on first.
            inside = self.wait(inside);
        }
    }
}

impl Inside {
    /// What the decoder most likely wants next. An M4A often has its table and its cover at the end, and the first sound
    /// waits for all of that. Reading on at the start meanwhile would make it twice as late.
    fn soon(&self) -> Option<usize> {
        let ahead = self.blocks.iter().enumerate().skip(self.place + 1).take(AHEAD);
        ahead.filter(|_| self.decoding).find(|(_, block)| block.is_none()).map(|(at, _)| at)
    }

    /// The decoder jumped over something that isn't in memory any more. It often looks at the end of a file first, and a long
    /// file can be read to its end before it is back at the start.
    fn may_come_back(&self) -> bool {
        self.decoding && self.blocks.iter().zip(&self.heard).any(|(block, heard)| block.is_none() && !heard)
    }

    /// Drops a block that the decoder has passed. If possible, one that the checksum has too. Otherwise the last one of
    /// them, because the checksum needs that one latest. It is read again then.
    fn make_room(&mut self, next: usize) -> bool {
        let passed = if self.decoding { self.place.saturating_sub(BEHIND) } else { self.blocks.len() };
        let (done, ahead) = self.blocks[..passed].split_at_mut(passed.min(next));
        let old = done.iter_mut().find(|block| block.is_some());
        let Some(old) = old.or_else(|| ahead.iter_mut().rev().find(|block| block.is_some())) else { return false };
        *old = None;
        self.held -= 1;
        true
    }

    /// The bytes have done their work when nobody reads and nobody decodes. Then this gives them, for whoever frees them.
    fn tidy(&mut self) -> Vec<Option<Block>> {
        if self.reading || self.decoding { Vec::new() } else { std::mem::take(&mut self.blocks) }
    }
}

/// One block of a file of this length. It is only shorter than the others at the end.
fn fetch(from: &mut impl Bytes, at: usize, length: u64) -> io::Result<Vec<u8>> {
    let start = at as u64 * BLOCK as u64;
    let mut block = vec![0; length.saturating_sub(start).min(BLOCK as u64) as usize];
    let mut there = 0;
    while there < block.len() {
        match from.read_at(start + there as u64, &mut block[there..]) {
            // The file has become shorter.
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(more) => there += more,
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
    }
    Ok(block)
}

/// What the decoder reads. It waits for what isn't there yet.
pub struct Source {
    memory: Arc<Memory>,
    length: u64,
    place: u64,
    /// The block that it reads now, so that it rarely needs the lock.
    now: Option<(usize, Block)>,
}

impl Source {
    fn block(&mut self, at: usize) -> io::Result<Block> {
        if let Some((now, block)) = &self.now
            && *now == at
        {
            return Ok(Arc::clone(block));
        }
        if self.memory.is_too_long() {
            self.memory.let_go(true);
        }
        let mut inside = self.memory.inside();
        inside.place = at;
        let block = loop {
            if inside.full && !inside.stopped {
                inside = self.memory.wait(inside);
                continue;
            }
            if let Some(block) = inside.blocks[at].as_ref().filter(|_| !inside.stopped) {
                break Arc::clone(block);
            }
            if let Some((kind, why)) = &inside.broken {
                return Err(io::Error::new(*kind, why.clone()));
            }
            inside.wanted = Some(at);
            self.memory.changed.notify_all();
            inside = self.memory.wait(inside);
        };
        inside.wanted = None;
        inside.heard[at] = true;
        drop(inside);
        // The reader may have waited for the decoder to go on.
        self.memory.changed.notify_all();
        self.now = Some((at, Arc::clone(&block)));
        Ok(block)
    }
}

impl Read for Source {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if self.place >= self.length || to.is_empty() {
            return Ok(0);
        }
        let block = self.block((self.place / BLOCK as u64) as usize)?;
        let rest = &block[(self.place % BLOCK as u64) as usize..];
        let count = rest.len().min(to.len());
        to[..count].copy_from_slice(&rest[..count]);
        self.place += count as u64;
        Ok(count)
    }
}

impl Seek for Source {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let place = match to {
            SeekFrom::Start(place) => Some(place),
            SeekFrom::End(by) => self.length.checked_add_signed(by),
            SeekFrom::Current(by) => self.place.checked_add_signed(by),
        };
        self.place = place.ok_or(ErrorKind::InvalidInput)?;
        Ok(self.place)
    }
}

impl MediaSource for Source {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.length)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let mut inside = self.memory.inside();
        inside.decoding = false;
        let _old = inside.tidy();
        drop(inside);
        self.memory.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::Duration;

    /// More than 40 blocks, with an end that is no whole one.
    const LENGTH: usize = 40 * BLOCK + 1234;
    const MOST: usize = 10;

    fn byte(place: usize) -> u8 {
        (place.wrapping_mul(0x9E37_79B9) >> 13) as u8
    }

    /// A long file, and what it sees of the memory while it is read.
    struct Long {
        memory: Arc<Memory>,
        most_held: Arc<AtomicUsize>,
        /// From this many readings on, each byte is another one.
        changes_after: Arc<AtomicUsize>,
        /// What nobody has asked for only comes when the decoder waits for something else, or when it has ended.
        in_step: bool,
        readings: usize,
    }

    impl Bytes for Long {
        fn length(&mut self) -> io::Result<u64> {
            Ok(LENGTH as u64)
        }

        fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize> {
            let goes_on = |inside: &Inside| {
                !inside.decoding || inside.wanted.is_some_and(|wanted| inside.blocks[wanted].is_none())
            };
            while self.in_step && !goes_on(&self.memory.inside()) {
                thread::sleep(Duration::from_micros(20));
            }
            self.most_held.fetch_max(self.memory.inside().held, Ordering::Relaxed);
            self.readings += 1;
            let other = u8::from(self.readings > self.changes_after.load(Ordering::Relaxed));
            let place = place as usize;
            for (at, to) in to.iter_mut().enumerate() {
                *to = byte(place + at) ^ other;
            }
            Ok(to.len())
        }
    }

    /// Reads a long file with little memory, while `decoder` does what it does.
    fn read(decoder: impl FnOnce(Source)) -> (Option<[u8; 16]>, usize) {
        read_so(Arc::new(AtomicUsize::new(usize::MAX)), false, decoder)
    }

    fn read_so(
        changes_after: Arc<AtomicUsize>,
        in_step: bool,
        decoder: impl FnOnce(Source),
    ) -> (Option<[u8; 16]>, usize) {
        let memory = Arc::new(Memory::new(MOST * BLOCK));
        let most_held = Arc::new(AtomicUsize::new(0));
        let mut long = Long {
            memory: Arc::clone(&memory),
            most_held: Arc::clone(&most_held),
            changes_after,
            in_step,
            readings: 0,
        };
        let source = memory.open(LENGTH as u64);
        let own = Arc::clone(&memory);
        let reader = thread::spawn(move || own.read(&mut long, LENGTH as u64));
        decoder(source);
        let sum = reader.join().unwrap();
        assert!(memory.inside().blocks.is_empty(), "the bytes stay in memory");
        (sum, most_held.load(Ordering::Relaxed))
    }

    #[track_caller]
    fn hears(source: &mut Source, from: usize, count: usize) {
        source.seek(SeekFrom::Start(from as u64)).unwrap();
        let mut heard = vec![0; count];
        source.read_exact(&mut heard).unwrap();
        assert!(heard.iter().enumerate().all(|(at, heard)| *heard == byte(from + at)), "other bytes from {from} on");
    }

    fn sum() -> Option<[u8; 16]> {
        let all: Vec<u8> = (0..LENGTH).map(byte).collect();
        let mut sum = blake3::Hasher::new();
        sum.update(&all);
        Some(half(&sum))
    }

    #[test]
    fn a_file_that_is_longer_than_the_memory_is_read_as_fast_as_it_is_decoded() {
        let (read, held) = read(|mut source| hears(&mut source, 0, LENGTH));
        assert_eq!(read, sum());
        assert!(held <= MOST, "{held} blocks were in memory");
    }

    #[test]
    fn what_was_dropped_is_read_again_and_must_be_the_same() {
        // Some files have at their end what the decoder needs first.
        let (read_all, held) = read(|mut source| {
            hears(&mut source, LENGTH - 5000, 5000);
            hears(&mut source, 0, 20 * BLOCK);
            hears(&mut source, 3 * BLOCK + 7, 100);
            hears(&mut source, 20 * BLOCK, LENGTH - 20 * BLOCK);
        });
        assert_eq!(read_all, sum());
        // After it went back, a few more, because those that come later are needed too.
        assert!(held <= MOST + BEHIND + 1, "{held} blocks were in memory");

        // Now the file is another one. Not all of these blocks are still in memory.
        let changes_after = Arc::new(AtomicUsize::new(usize::MAX));
        let (read_all, _) = read_so(Arc::clone(&changes_after), false, |mut source| {
            hears(&mut source, 0, 20 * BLOCK);
            changes_after.store(0, Ordering::Relaxed);
            let mut again = (0..20).map(|at| {
                source.seek(SeekFrom::Start(at * BLOCK as u64)).unwrap();
                source.read(&mut [0; 10])
            });
            let problem = again.find_map(Result::err).expect("another file");
            assert_eq!(problem.kind(), ErrorKind::InvalidData, "{problem}");
        });
        assert_eq!(read_all, None);
    }

    #[test]
    fn a_decoder_that_is_late_back_from_the_end_still_gets_the_start() {
        let (read, held) = read(|mut source| {
            hears(&mut source, LENGTH - 5000, 5000);
            // Long enough to read all of the file.
            thread::sleep(Duration::from_millis(500));
            hears(&mut source, 0, LENGTH);
        });
        assert_eq!(read, sum());
        assert!(held <= MOST + BEHIND + 1, "{held} blocks were in memory");
    }

    #[test]
    fn a_decoder_that_is_far_ahead_of_the_checksum_needs_no_more_memory() {
        // Some files have a long piece before their sound that the decoder jumps over. In step, the checksum can't catch
        // up, however busy the computer is: the decoder has heard block 40 when the checksum has 18 of the first 25.
        let ahead = |source: &mut Source| {
            hears(source, 0, 100);
            hears(source, 25 * BLOCK, LENGTH - 25 * BLOCK);
        };
        let changes_after = Arc::new(AtomicUsize::new(usize::MAX));
        let (read_all, held) = read_so(Arc::clone(&changes_after), true, |mut source| ahead(&mut source));
        assert_eq!(read_all, sum());
        assert!(held <= MOST, "{held} blocks were in memory");

        // Some of what the decoder has heard was dropped before the checksum had it. Now the file is another one.
        let (read_all, _) = read_so(Arc::clone(&changes_after), true, |mut source| {
            ahead(&mut source);
            changes_after.store(0, Ordering::Relaxed);
        });
        assert_eq!(read_all, None);
    }

    #[test]
    fn a_long_file_that_nobody_decodes_any_more_is_still_compared() {
        let (read, held) = read(|mut source| hears(&mut source, 0, 100));
        assert_eq!(read, sum());
        assert!(held <= MOST, "{held} blocks were in memory");
    }

    #[test]
    fn a_track_that_gets_longer_than_the_computer_can_hold_ends_there() {
        let (mut writer, track) = Track::new(44_100, None);
        let (read, _) = read(|mut source| {
            source.memory.stop_at(&track, 100_000);
            writer.push(&[deck_core::SILENCE; 90_000]).unwrap();
            hears(&mut source, 0, 5 * BLOCK);
            writer.push(&[deck_core::SILENCE; 90_000]).unwrap();
            assert!(source.read(&mut [0; 10]).is_err());
        });
        assert_eq!(read, None);
    }

    /// A slow stick that writes down which blocks it gave.
    struct Slow(Arc<Mutex<Vec<usize>>>);

    impl Bytes for Slow {
        fn length(&mut self) -> io::Result<u64> {
            Ok(LENGTH as u64)
        }

        fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize> {
            thread::sleep(Duration::from_millis(10));
            self.0.lock().unwrap().push(place as usize / BLOCK);
            to.iter_mut().enumerate().for_each(|(at, to)| *to = byte(place as usize + at));
            Ok(to.len())
        }
    }

    fn slow(decoder: impl FnOnce(Source, &Memory, &Mutex<Vec<usize>>)) {
        let (memory, given) = (Arc::new(Memory::new(100 * BLOCK)), Arc::<Mutex<Vec<usize>>>::default());
        let source = memory.open(LENGTH as u64);
        let (own, mut stick) = (Arc::clone(&memory), Slow(Arc::clone(&given)));
        let reading = thread::spawn(move || own.read(&mut stick, LENGTH as u64));
        decoder(source, &memory, &given);
        memory.let_go(true);
        reading.join().unwrap();
    }

    #[test]
    fn a_table_at_the_end_comes_without_the_start_in_between() {
        slow(|mut source, _, given| {
            hears(&mut source, 0, 100);
            hears(&mut source, 30 * BLOCK, 8 * BLOCK);
            let given = given.lock().unwrap().clone();
            // One was on its way when the decoder went to the end, and one more can be.
            let others = given.iter().filter(|at| !(30..38).contains(*at)).count();
            assert!(others <= 4, "{given:?}");
        });
    }

    #[test]
    fn a_pause_leaves_the_stick_alone_until_it_is_over() {
        slow(|mut source, memory, given| {
            hears(&mut source, 0, 2 * BLOCK);
            memory.pause(true);
            let before = given.lock().unwrap().len();
            thread::sleep(Duration::from_millis(250));
            // One can be on its way when the pause begins, and a busy computer may need long for it. Without a pause, more
            // than 20 would come.
            let more = given.lock().unwrap().len() - before;
            assert!(more <= 1, "{more}");
            memory.pause(false);
            hears(&mut source, 0, LENGTH);
        });
        // Whoever lets go of it leaves nobody waiting.
        slow(|_, memory, _| memory.pause(true));
    }
}
