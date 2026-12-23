//! Runs the missing analyses on many songs at once.
//!
//! Each worker thread takes one song, decodes it once, and runs every missing analyser on it. Only the thread that
//! called [`Master::prepare`] writes to the file, and it writes each answer as soon as it hears of it.

use crate::master::{path, save, usable, write};
use crate::{Analyser, Answer, Master, Problem, Report, identify};
use deck_core::Track;
use library_types::AudioId;
use rusqlite::params;
use std::any::Any;
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

/// Decoded sound that may be in memory at the same time, in bytes. Eight songs of 6 minutes fit. A mix of 2 hours is
/// larger than this, so it waits until it is alone.
const MEMORY: u64 = 1 << 30;
/// Bytes for each second of decoded sound. Most files have fewer than 48,000 frames of 8 bytes.
const PER_SECOND: f64 = 48_000.0 * 8.0;

/// One song with missing answers.
struct Job {
    id: AudioId,
    files: Vec<PathBuf>,
    seconds: f64,
    /// Places in the list of analysers.
    missing: Vec<usize>,
}

/// The version of the analyser and the number of the decoder, for each song and analyser.
type Versions = HashMap<(AudioId, String), (u32, u32)>;

/// What a worker says.
enum News {
    /// An answer, or why there is none. It counts until the analyser or the decoder changes.
    Result(AudioId, usize, Result<Answer, String>),
    /// The file is gone, or is another one now. Nothing is written down, so the next run tries again.
    NotNow(AudioId, usize, String),
    /// This song is finished.
    Song,
}

impl Master {
    /// Makes each answer that is missing or has an older version, on `threads` songs at once. `tell` hears how many
    /// songs are done, and how many there are. It returns soon after `stop` becomes true, and the next run goes on.
    /// Only the analysers that run at that moment are waited for.
    pub fn prepare(
        &mut self,
        analysers: &[&dyn Analyser],
        threads: usize,
        stop: &AtomicBool,
        tell: &mut dyn FnMut(usize, usize),
    ) -> Result<Report, Problem> {
        let mut report = Report::default();
        let (jobs, all) = self.missing(analysers, &mut report)?;
        let already = all - jobs.len();
        let mut done = 0;
        tell(already, all);

        let (next, memory) = (AtomicUsize::new(0), Memory::default());
        std::thread::scope(|scope| {
            let (send, news) = sync_channel(threads.max(1));
            for _ in 0..threads.max(1).min(jobs.len()) {
                let send = send.clone();
                scope.spawn(|| {
                    let send = send;
                    while !stop.load(Ordering::Relaxed) {
                        let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) else { return };
                        // Nobody listens any more when writing has failed.
                        if work(job, analysers, stop, &memory, &send).is_none() {
                            return;
                        }
                    }
                });
            }
            drop(send);
            // The loop owns `news`. When it ends early, the workers notice it at their next answer.
            for new in news {
                match new {
                    News::Result(id, which, result) => {
                        let name = analysers[which].name();
                        match self.save_result(id, analysers[which], &result) {
                            Ok(()) => {}
                            Err(problem) => {
                                // Don't let the others work for hours for nothing.
                                next.store(jobs.len(), Ordering::Relaxed);
                                return Err(problem);
                            }
                        }
                        match result {
                            Ok(_) => report.done.push((id, name.into())),
                            Err(why) => report.failed.push((id, name.into(), why)),
                        }
                    }
                    News::NotNow(id, which, why) => report.failed.push((id, analysers[which].name().into(), why)),
                    News::Song => {
                        done += 1;
                        tell(already + done, all);
                    }
                }
            }
            Ok(())
        })?;
        report.stopped = done < jobs.len();
        Ok(report)
    }

    /// The songs that need work, and how many songs are there at all.
    fn missing(&self, analysers: &[&dyn Analyser], report: &mut Report) -> Result<(Vec<Job>, usize), Problem> {
        let known = |table: &str| -> Result<Versions, Problem> {
            let mut rows = self.db.prepare(&format!("SELECT id, name, version, decoder FROM {table}"))?;
            let rows = rows.query_map([], |row| {
                Ok(((AudioId(row.get(0)?), row.get::<_, String>(1)?), (row.get(2)?, row.get(3)?)))
            })?;
            Ok(rows.collect::<Result<_, _>>()?)
        };
        let (answers, failures) = (known("answers")?, known("failures")?);
        let mut songs: Vec<Job> = Vec::new();
        let mut rows = self.db.prepare(
            "SELECT s.id, f.path, s.seconds FROM songs s JOIN files f ON f.id = s.id WHERE f.there ORDER BY s.nr, f.nr",
        )?;
        let mut rows = rows.query([])?;
        while let Some(row) = rows.next()? {
            let (id, file) = (AudioId(row.get(0)?), path(row, 1)?);
            match songs.last_mut() {
                Some(song) if song.id == id => song.files.push(file),
                _ => songs.push(Job { id, files: vec![file], seconds: row.get(2)?, missing: Vec::new() }),
            }
        }
        let all = songs.len();
        for song in &mut songs {
            for (which, analyser) in analysers.iter().enumerate() {
                let (whose, version) = ((song.id, analyser.name().to_string()), analyser.version());
                if answers.get(&whose).is_some_and(|&(v, decoder)| v >= version && decoder == self.decoder) {
                    report.kept += 1;
                } else if failures.get(&whose) != Some(&(version, self.decoder)) {
                    song.missing.push(which);
                }
            }
        }
        songs.retain(|song| !song.missing.is_empty());
        Ok((songs, all))
    }

    fn save_result(&mut self, id: AudioId, by: &dyn Analyser, result: &Result<Answer, String>) -> Result<(), Problem> {
        let (name, version, decoder) = (by.name(), by.version(), self.decoder);
        let change = write(&mut self.db)?;
        match result {
            Ok(answer) => save(&change, id, (name, version, decoder), answer)?,
            // An answer of an older version stays, and still counts.
            Err(why) => {
                let sql = "INSERT OR REPLACE INTO failures VALUES (?, ?, ?, ?, ?)";
                change.execute(sql, params![id.0, name, version, decoder, why])?;
            }
        }
        Ok(change.commit()?)
    }
}

/// Decodes one song and runs what is missing. `None` when nobody listens any more.
fn work(
    job: &Job,
    analysers: &[&dyn Analyser],
    stop: &AtomicBool,
    memory: &Memory,
    news: &SyncSender<News>,
) -> Option<()> {
    let Some(_room) = memory.wait_for((job.seconds * PER_SECOND) as u64, stop) else { return Some(()) };
    let track = match load(job, stop) {
        Loaded::Track(track) => track,
        Loaded::Stopped => return Some(()),
        Loaded::Broken(why) => {
            for &which in &job.missing {
                news.send(News::Result(job.id, which, Err(why.clone()))).ok()?;
            }
            return news.send(News::Song).ok();
        }
        Loaded::NotNow(why) => {
            for &which in &job.missing {
                news.send(News::NotNow(job.id, which, why.clone())).ok()?;
            }
            return news.send(News::Song).ok();
        }
    };
    for &which in &job.missing {
        if stop.load(Ordering::Relaxed) {
            return Some(());
        }
        let result = catch_unwind(AssertUnwindSafe(|| analysers[which].run(&track)))
            .unwrap_or_else(|panic| Err(format!("The analysis broke off: {}", said(panic.as_ref()))));
        let result = result.and_then(|answer| match answer {
            Answer::Grid { grid, .. } if !usable(&grid) => Err("The analysis found an impossible tempo.".into()),
            answer => Ok(answer),
        });
        news.send(News::Result(job.id, which, result)).ok()?;
    }
    news.send(News::Song).ok()
}

/// The text of a panic.
fn said(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<String>().cloned();
    text.or_else(|| panic.downcast_ref::<&str>().map(|text| text.to_string())).unwrap_or("no reason given".into())
}

enum Loaded {
    Track(Arc<Track>),
    /// The decoder can't read it, and won't the next time.
    Broken(String),
    NotNow(String),
    Stopped,
}

/// Decodes the first file that still holds this song.
fn load(job: &Job, stop: &AtomicBool) -> Loaded {
    for file in &job.files {
        let Some(before) = stamp(file) else { continue };
        let result = match deck_decode::open(file) {
            Ok(decoding) => {
                while decoding.outcome().is_none() {
                    if stop.load(Ordering::Relaxed) {
                        // Dropping it stops the decoder.
                        return Loaded::Stopped;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                Loaded::Track(decoding.wait().0)
            }
            Err(deck_decode::Problem::Unreadable(why)) => Loaded::NotNow(format!("The file can't be read: {why}.")),
            Err(problem) => Loaded::Broken(format!("The sound can't be unpacked: {problem}.")),
        };
        // Somebody may have replaced the file since the last look, or while we read it. Its answers would belong to
        // another song, and nobody would ever notice.
        if identify(file).is_ok_and(|now| now.id == job.id) && stamp(file) == Some(before) {
            return result;
        }
    }
    Loaded::NotNow("The file is gone or has changed. Look through the folder again.".into())
}

/// The size of a file, and when it was last changed. When both are the same, we take it for the same file.
pub(crate) fn stamp(file: &Path) -> Option<(i64, i64)> {
    let about = std::fs::metadata(file).ok()?;
    Some((about.size() as i64, about.mtime().wrapping_mul(1_000_000_000).wrapping_add(about.mtime_nsec())))
}

/// Counts the decoded sound in memory, and lets songs wait.
#[derive(Default)]
struct Memory {
    used: Mutex<u64>,
    less: Condvar,
}

/// A part of the memory. Dropping it gives it back.
struct Room<'a>(&'a Memory, u64);

impl Memory {
    /// Waits until this much fits, or until nothing else is there. `None` when `stop` became true.
    fn wait_for(&self, bytes: u64, stop: &AtomicBool) -> Option<Room<'_>> {
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        while *used > 0 && *used + bytes > MEMORY {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let wait = self.less.wait_timeout(used, Duration::from_millis(50));
            used = wait.unwrap_or_else(PoisonError::into_inner).0;
        }
        *used += bytes;
        Some(Room(self, bytes))
    }
}

impl Drop for Room<'_> {
    fn drop(&mut self) {
        *self.0.used.lock().unwrap_or_else(PoisonError::into_inner) -= self.1;
        self.0.less.notify_all();
    }
}
