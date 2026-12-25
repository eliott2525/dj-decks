//! Puts one song in memory: opens it, and brings its waveform, its cover and its beats when they are there. Each of these
//! has a thread of its own, so the sound waits for none of them (rules D3 and D5 to D9).

use crate::draw::Drawing;
use crate::prepared::{self, Found};
use crate::shared::{Shared, guarded, thread};
use crate::tags;
use crate::visit::{Item, Visit};
use crate::{Opened, Step, Ticket};
use deck_catalogue::{Cover, Square};
use deck_core::{Frame, Track};
use deck_decode::Outcome;
use decks_wave::Wave;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// When the sound is there, what is nearly ready may still come along: then the screen changes once, and not three times.
const GRACE: Duration = Duration::from_millis(40);
const LOOK: Duration = Duration::from_millis(5);
/// A growing waveform is shown at most this often.
const PIECES: Duration = Duration::from_millis(100);
/// From here on, the finder is sure. The Mac and `deck-play` have the same number.
const SURE: f64 = 0.8;
/// Samples a second that a music file can have. A damaged one can say 4 billion.
const RATES: std::ops::RangeInclusive<u32> = 4_000..=768_000;
/// The two sizes of a cover, in pixels.
const SIDES: [usize; 2] = [640, 96];

pub struct Loading {
    shared: Arc<Shared>,
    ticket: Ticket,
    finished: AtomicBool,
}

/// An answer that comes from another thread.
struct Later<T>(Option<Receiver<Option<T>>>);

impl<T: Send + 'static> Later<T> {
    /// `None` when `work` stops with an error, too.
    fn new(name: &str, work: impl FnOnce() -> Option<T> + Send + 'static) -> Later<T> {
        let (give, answer) = sync_channel(1);
        let runs = thread(name, move || {
            let _ = give.send(guarded(work).flatten());
        });
        Later(runs.then_some(answer))
    }

    fn never() -> Later<T> {
        Later(None)
    }

    fn done(&self) -> bool {
        self.0.is_none()
    }

    /// The answer, once.
    fn get(&mut self, until: Instant) -> Option<T> {
        match self.0.as_ref()?.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Err(RecvTimeoutError::Timeout) => None,
            answer => {
                self.0 = None;
                answer.ok().flatten()
            }
        }
    }
}

pub fn cover(file: &Path) -> Option<Cover> {
    let mut squares = decks_cover::read(file, &SIDES)?.into_iter().map(|square| {
        let side = u16::try_from(square.side).ok()?;
        Some(Square { side, rgba: square.rgba.into() })
    });
    Some(Cover { big: squares.next()??, small: squares.next()?? })
}

impl Loading {
    pub fn start(shared: Arc<Shared>, ticket: Ticket, item: Item, visit: Arc<Visit>) -> Arc<Loading> {
        let load = Arc::new(Loading { shared, ticket, finished: AtomicBool::new(false) });
        let own = load.clone();
        let runs = thread("deck-shelf-load", move || {
            let mut open = false;
            if guarded(|| own.run(item, &visit, &mut open)).is_none() {
                if open {
                    own.tell(Step::End { whole: false });
                } else {
                    own.shared.refuse(own.ticket, "The file stopped the program that reads it.".into());
                }
            }
            own.finished.store(true, SeqCst);
        });
        if !runs {
            load.shared.refuse(ticket, "The computer has no room for more work.".into());
            load.finished.store(true, SeqCst);
        }
        load
    }

    /// It has nothing more to tell.
    pub fn over(&self) -> bool {
        self.finished.load(SeqCst) || !self.wanted()
    }

    fn wanted(&self) -> bool {
        self.shared.wanted(self.ticket)
    }

    fn tell(&self, step: Step) -> bool {
        self.shared.step(self.ticket, step)
    }

    fn run(self: &Arc<Self>, item: Item, visit: &Arc<Visit>, open: &mut bool) {
        // Somebody who runs through a list and pushes the knob each time gets here fifty times.
        if !self.wanted() {
            return;
        }
        let Item { id, file, mut song, known } = item;
        let file: Arc<Path> = file.into();
        // With another length, it is another file, and what the library says belongs to other sound.
        let prepared = known.clone().filter(|known| known.may_be(&file));

        let mut wave: Later<Wave> = match prepared.clone() {
            Some(known) => {
                let top = visit.top.clone();
                Later::new("deck-shelf-wave", move || prepared::wave(&top, &known))
            }
            None => Later::never(),
        };
        let mut named = match known {
            Some(_) => Later::never(),
            None => {
                let file = file.clone();
                Later::new("deck-shelf-tags", move || tags::read(&file))
            }
        };
        let kept = visit.kept(id);
        let mut art = match kept {
            Some(_) => Later::never(),
            None => {
                let (file, visit) = (file.clone(), visit.clone());
                Later::new("deck-shelf-cover", move || {
                    let cover = guarded(|| cover(&file)).flatten();
                    visit.keep(id, cover.clone());
                    cover
                })
            }
        };

        let decoding = match deck_decode::open(&file) {
            Ok(decoding) => decoding,
            Err(problem) => return self.shared.refuse(self.ticket, problem.to_string()),
        };
        let track = decoding.track.clone();
        if let Some(why) = too_much(&track, &file) {
            return self.shared.refuse(self.ticket, why);
        }
        while decoding.outcome().is_none() && track.decoded() < u64::from(track.rate()) {
            if !self.wanted() {
                return;
            }
            std::thread::sleep(LOOK / 2);
        }

        // It reads the same bytes as the decoder, which are in memory then. So it only begins now.
        let mut same: Later<bool> = match prepared.clone() {
            Some(known) => {
                let (load, file) = (self.clone(), file.clone());
                Later::new("deck-shelf-check", move || Some(known.is(&file, || load.wanted())))
            }
            None => Later::never(),
        };
        let says = track.expected_len().map_or(0.0, |frames| frames as f64 / f64::from(track.rate()));
        let seconds = if prepared.is_some() { song.seconds.max(says) } else { says };
        let frames = (seconds * f64::from(track.rate())).ceil() as u64;
        let known_beats =
            |sure: Option<bool>| prepared.as_ref().filter(|_| sure == Some(true))?.beats(track.rate(), frames);

        let until = Instant::now() + GRACE;
        let mut sure = same.get(until);
        let found = known_beats(sure);
        let first_wave = wave.get(until);
        if let Some(tags) = named.get(until) {
            tags.write_into(&mut song);
        }
        if song.seconds <= 0.0 {
            song.seconds = says;
        }
        let mut has_wave = first_wave.is_some();
        let opened = Opened {
            track: track.clone(),
            song,
            cover: kept.flatten().or_else(|| art.get(until)),
            first: found.as_ref().and_then(|found| found.first),
            beats: found.map(|found| found.beats),
            wave: first_wave.map(Arc::new),
        };
        *open = self.tell(Step::Open(opened));
        if !*open {
            return;
        }

        let mut drawing = Drawing::default();
        let mut drew = Instant::now();
        let mut ended: Option<Outcome> = None;
        // All that comes while the rest is read.
        while ended.is_none() || !(wave.done() && art.done() && same.done()) {
            if !self.wanted() {
                return;
            }
            let now = Instant::now();
            if let Some(wave) = wave.get(now) {
                has_wave = true;
                self.tell(Step::Wave(Arc::new(wave)));
            }
            if let Some(cover) = art.get(now) {
                self.tell(Step::Cover(cover));
            }
            if let Some(answer) = same.get(now) {
                sure = Some(answer);
                known_beats(sure).into_iter().for_each(|found| self.beats(found));
            }
            if ended.is_none()
                && let Some(outcome) = decoding.outcome()
            {
                self.tell(Step::End { whole: outcome == Outcome::default() });
                ended = Some(outcome);
            }
            if !has_wave
                && wave.done()
                && ended.is_none()
                && drew.elapsed() >= PIECES
                && let Some(wave) = drawing.more(&track)
            {
                self.tell(Step::Wave(Arc::new(wave)));
                drew = Instant::now();
            }
            std::thread::sleep(LOOK);
        }
        if sure == Some(true) && has_wave && !prepared.is_some_and(|known| known.nobody_looked()) {
            return;
        }

        // Nobody prepared this sound.
        if !(sure == Some(true) && has_wave) {
            let wave = decks_wave::draw(&track);
            visit.drew(id, &wave);
            if !self.tell(Step::Wave(Arc::new(wave))) {
                return;
            }
        }
        if (sure != Some(true) || known.is_some_and(|known| known.nobody_looked()))
            && let Some(found) = find(&track)
        {
            let bpm = found.bpm;
            self.beats(found);
            visit.found(id, bpm);
        }
    }

    fn beats(&self, Found { bpm, beats, first }: Found) {
        self.tell(Step::Beats { bpm, beats, first });
    }
}

/// Why this track can't be held in memory, where all of a track is while it plays (rule D12).
fn too_much(track: &Track, file: &Path) -> Option<String> {
    let rate = track.rate();
    if !RATES.contains(&rate) {
        return Some(format!("It says that it has {rate} samples a second."));
    }
    let frames = track.expected_len().unwrap_or_else(|| {
        // Nothing says how long it is. An MP3 or AAC has at least about 16 kB a second, and FLAC half of what it packs.
        let mut begins = [0; 4];
        let flac = File::open(file).and_then(|mut file| file.read_exact(&mut begins)).is_ok() && begins == *b"fLaC";
        let a_second = if flac { u64::from(rate) * 2 } else { 16_000 };
        file.metadata().map_or(0, |about| about.len()) / a_second * u64::from(rate)
    });
    let bytes = frames.saturating_mul(size_of::<Frame>() as u64);
    // The track before it is there too for a moment, and the rest of the program and the computer need the third part.
    (bytes > memory() / 3).then(|| {
        let minutes = frames / u64::from(rate) / 60;
        format!("It is {minutes} minutes long, and this computer has no room for that.")
    })
}

/// The memory of this computer, in bytes.
fn memory() -> u64 {
    static MEMORY: OnceLock<u64> = OnceLock::new();
    /// As much as our player has, when the computer doesn't say.
    const USUAL: u64 = 4 << 30;
    *MEMORY.get_or_init(|| {
        let said = if cfg!(target_os = "macos") {
            let asked = std::process::Command::new("/usr/sbin/sysctl").args(["-n", "hw.memsize"]).output();
            asked.ok().and_then(|told| String::from_utf8(told.stdout).ok()?.trim().parse().ok())
        } else {
            std::fs::read_to_string("/proc/meminfo").ok().and_then(|told| {
                let kilobytes = told.lines().find_map(|line| line.strip_prefix("MemTotal:"))?;
                kilobytes.trim().trim_end_matches("kB").trim().parse::<u64>().ok()?.checked_mul(1024)
            })
        };
        said.filter(|bytes| *bytes > 0).unwrap_or(USUAL)
    })
}

/// Looks for the beats, as `deck-play` does. Without the model that listens, nobody knows where the bars begin.
fn find(track: &Track) -> Option<Found> {
    let found = beat_finder::find(track).filter(|found| found.sure >= SURE)?;
    Found::new(found.bpm, found.first.max(0.0), false, track.rate(), track.decoded())
}
