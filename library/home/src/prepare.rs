//! Runs the missing analyses, and writes down each answer as soon as it is there (rules A2 to A9).

use crate::home::ids;
use crate::{Home, Problem, Report, Step};
use decks_analyse::{Analyser, Answer, Job, News, Pace, run_at};
use decks_types::{AudioId, Damage};
use rusqlite::{Transaction, params};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;

/// A song that was worked on at so many deaths of the program in a row counts as failed (rule A4).
const DEATHS: u32 = 3;

/// What a run has to do.
struct Work {
    jobs: Vec<Job>,
    /// How many songs are there at all.
    all: usize,
    /// What the owner sees while a song is worked on.
    names: HashMap<AudioId, String>,
}

/// What is known about the songs while a run goes on.
struct Progress<'a> {
    analysers: &'a [&'a dyn Analyser],
    report: Report,
    /// Songs that are finished, or were stopped (`false`). They are written down together with the next change.
    ended: Vec<(AudioId, bool)>,
    not_now: HashSet<AudioId>,
}

impl Home {
    /// Makes each answer that is missing or has an older version, on `threads` songs at once. `tell` hears how many
    /// songs are done, how many there are, and the name of the last one. It returns soon after `stop` becomes true, and
    /// the next run goes on.
    pub fn prepare(
        &mut self,
        analysers: &[&dyn Analyser],
        threads: usize,
        stop: &AtomicBool,
        tell: &mut dyn FnMut(usize, usize, &str),
    ) -> Result<Report, Problem> {
        let steady = Pace { songs: &|| usize::MAX, first: &Vec::new };
        self.prepare_at(analysers, threads, &steady, stop, &mut |step| tell(step.done, step.all, step.name))
    }

    /// The same at a pace that can change on the way (rule A12), and `tell` also hears which song is finished.
    pub fn prepare_at(
        &mut self,
        analysers: &[&dyn Analyser],
        threads: usize,
        pace: &Pace,
        stop: &AtomicBool,
        tell: &mut dyn FnMut(Step),
    ) -> Result<Report, Problem> {
        let _busy = self.busy()?;
        self.backup_if_due()?;
        self.repair_waves()?;
        self.count_deaths()?;
        let mut progress =
            Progress { analysers, report: Report::default(), ended: Vec::new(), not_now: HashSet::new() };
        let Work { jobs, all, names } = self.missing(analysers, &mut progress.report)?;
        let already = all - jobs.len();
        let mut done = 0;
        tell(Step { done: already, all, name: "", song: None });

        let result = run_at(&jobs, analysers, threads, pace, stop, &mut |news| {
            let finished = if let News::Ended(id, true) = news { Some(id) } else { None };
            self.hear(news, &mut progress)?;
            if let Some(id) = finished {
                done += 1;
                let name = names.get(&id).map_or("", |name| name);
                tell(Step { done: already + done, all, name, song: Some(id) });
            }
            Ok(())
        });
        // The program is still alive, so no song that was stopped was the reason for a death. When this can't be saved
        // either, the first problem is the one to tell.
        let clean = self.write().and_then(|change| {
            write_ended(&change, &mut progress)?;
            change.execute("DELETE FROM begun", [])?;
            Ok(change.commit()?)
        });
        result.and(clean)?;
        progress.report.stopped = done < jobs.len();
        Ok(progress.report)
    }

    /// The next run tries everything again that failed.
    pub fn forget_failures(&mut self) -> Result<(), Problem> {
        self.backup_if_due()?;
        let change = self.write()?;
        change.execute("DELETE FROM failures", [])?;
        Ok(change.commit()?)
    }

    /// Songs that are still written down as begun were worked on when the last program died. We have `Busy`, so nobody
    /// works on them now.
    fn count_deaths(&mut self) -> Result<(), Problem> {
        if ids(&self.db, "SELECT id FROM begun")?.is_empty() {
            return Ok(());
        }
        let change = self.write()?;
        // In a row: this death had nothing to do with the others. But they stay suspects, and run alone.
        change.execute("UPDATE suspects SET deaths = 0 WHERE id NOT IN (SELECT id FROM begun)", [])?;
        change.execute(
            "INSERT INTO suspects SELECT id, 1 FROM begun WHERE true ON CONFLICT (id) DO UPDATE SET deaths = deaths + 1",
            [],
        )?;
        change.execute("DELETE FROM begun", [])?;
        Ok(change.commit()?)
    }

    /// The songs that a run with this analyser has to work on, the oldest first. Nobody needs to open the AI model to
    /// ask for them.
    pub fn waiting(&self, name: &str, version: u32) -> Result<Vec<AudioId>, Problem> {
        let (answered, failures, files) = (self.answered(None)?, self.failures()?, self.files()?);
        let mut rows = self.db.prepare("SELECT id FROM songs ORDER BY nr")?;
        let songs = rows.query_map([], |row| Ok(AudioId(row.get(0)?)))?.collect::<Result<Vec<_>, _>>()?;
        let waits = |id: &AudioId| {
            let whose = (*id, name.to_string());
            files.contains_key(id) && !tried(&answered, &whose, version) && !tried(&failures, &whose, version)
        };
        Ok(songs.into_iter().filter(waits).collect())
    }

    /// The version of each analyser that failed.
    fn failures(&self) -> Result<HashMap<(AudioId, String), u32>, Problem> {
        let mut rows = self.db.prepare("SELECT id, name, version FROM failures WHERE decoder = ?")?;
        let rows = rows.query_map([self.decoder], |row| Ok(((AudioId(row.get(0)?), row.get(1)?), row.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn suspects(&self) -> Result<HashMap<AudioId, u32>, Problem> {
        let mut rows = self.db.prepare("SELECT id, deaths FROM suspects")?;
        let rows = rows.query_map([], |row| Ok((AudioId(row.get(0)?), row.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The songs that need work.
    fn missing(&mut self, analysers: &[&dyn Analyser], report: &mut Report) -> Result<Work, Problem> {
        let decoder = self.decoder;
        let (answered, mut files) = (self.answered(None)?, self.files()?);
        let (failures, suspects) = (self.failures()?, self.suspects()?);

        let mut work = Work { jobs: Vec::new(), all: files.len(), names: HashMap::new() };
        let mut rows = self.db.prepare("SELECT id, seconds, title, artist FROM songs ORDER BY nr")?;
        let mut songs = rows.query([])?;
        while let Some(row) = songs.next()? {
            let id = AudioId(row.get(0)?);
            let Some(files) = files.remove(&id) else { continue };
            let mut missing = Vec::new();
            for (which, analyser) in analysers.iter().enumerate() {
                let (whose, version) = ((id, analyser.name().to_string()), analyser.version());
                if tried(&answered, &whose, version) {
                    report.kept += 1;
                } else if !tried(&failures, &whose, version) {
                    missing.push(which);
                }
            }
            if !missing.is_empty() {
                let (title, artist): (String, String) = (row.get(2)?, row.get(3)?);
                work.names.insert(id, if artist.is_empty() { title } else { format!("{artist} - {title}") });
                let alone = suspects.contains_key(&id);
                work.jobs.push(Job { id, files, seconds: row.get(1)?, missing, alone });
            }
        }

        drop(songs);
        drop(rows);

        // The suspects come last. Among them, the one with the most deaths comes first: when it is the culprit, it is
        // found out before another one can end its row.
        work.jobs.sort_by_key(|job| suspects.get(&job.id).map(|deaths| u32::MAX - deaths));
        let deadly = |job: &Job| suspects.get(&job.id).is_some_and(|deaths| *deaths >= DEATHS);
        let (failed, jobs): (Vec<Job>, Vec<Job>) = work.jobs.into_iter().partition(deadly);
        work.jobs = jobs;
        if !failed.is_empty() {
            let change = self.write()?;
            for job in failed {
                for which in job.missing {
                    let why = format!("The program broke off {DEATHS} times in a row while it worked on this song.");
                    fail(&change, job.id, analysers[which], decoder, &why)?;
                    report.failed.push((job.id, analysers[which].name().into(), why));
                }
                // When it is tried again one day, it starts from 0, but still alone.
                change.execute("UPDATE suspects SET deaths = 0 WHERE id = ?", [job.id.0])?;
            }
            change.commit()?;
        }
        Ok(work)
    }

    /// Writes down one piece of news.
    fn hear(&mut self, news: News, progress: &mut Progress) -> Result<(), Problem> {
        let decoder = self.decoder;
        match news {
            News::Begun(id) => {
                let change = self.write()?;
                write_ended(&change, progress)?;
                change.execute("INSERT OR IGNORE INTO begun VALUES (?)", [id.0])?;
                change.commit()?;
            }
            News::Unpacked(id, damage) => {
                let sql = "SELECT silent, cut FROM songs WHERE id = ?";
                let old = self
                    .db
                    .prepare_cached(sql)?
                    .query_row([id.0], |row| Ok(Damage { silent: row.get(0)?, cut: row.get(1)? }))?;
                if old != damage {
                    let change = self.write()?;
                    let sql = "UPDATE songs SET silent = ?, cut = ? WHERE id = ?";
                    change.execute(sql, params![damage.silent, damage.cut, id.0])?;
                    change.commit()?;
                }
                if damage.any() {
                    progress.report.damaged.push((id, damage));
                }
            }
            News::Answer(id, which, result) => {
                let by = progress.analysers[which];
                let result = result.and_then(possible);
                if let Ok(Answer::Wave(bytes)) = &result {
                    self.save_wave(id, by.version(), bytes)?;
                }
                let change = self.write()?;
                write_ended(&change, progress)?;
                match &result {
                    Ok(answer) => save(&change, id, by, decoder, answer)?,
                    // An answer of an older version stays, and still counts.
                    Err(why) => fail(&change, id, by, decoder, why)?,
                }
                change.commit()?;
                match result {
                    Ok(_) => progress.report.done.push((id, by.name().into())),
                    Err(why) => progress.report.failed.push((id, by.name().into(), why)),
                }
            }
            News::NotNow(id, why) => {
                progress.not_now.insert(id);
                progress.report.not_now.push((id, why));
            }
            News::Ended(id, finished) => progress.ended.push((id, finished)),
        }
        Ok(())
    }
}

/// Whether this version of the analyser, or a newer one, is in the list for this song. So a run without the AI model never
/// tries again what failed with it (rules A3 and A9).
fn tried(versions: &HashMap<(AudioId, String), u32>, whose: &(AudioId, String), version: u32) -> bool {
    versions.get(whose).is_some_and(|there| *there >= version)
}

/// These songs aren't worked on any more. One that is finished is no suspect either.
fn write_ended(change: &Transaction, progress: &mut Progress) -> rusqlite::Result<()> {
    for (id, finished) in progress.ended.drain(..) {
        change.prepare_cached("DELETE FROM begun WHERE id = ?")?.execute([id.0])?;
        if finished && !progress.not_now.contains(&id) {
            change.prepare_cached("DELETE FROM suspects WHERE id = ?")?.execute([id.0])?;
        }
    }
    Ok(())
}

/// No deck could use anything else, and SQLite would make "nothing" out of a number that is none.
fn possible(answer: Answer) -> Result<Answer, String> {
    match answer {
        Answer::Grid { grid: Some(grid), .. } if !grid.possible() => {
            Err("The analysis found an impossible tempo.".into())
        }
        Answer::Key { key: Some(key), .. } if key.tonic >= 12 => Err("The analysis found an impossible key.".into()),
        answer => Ok(answer),
    }
}

fn fail(change: &Transaction, id: AudioId, by: &dyn Analyser, decoder: u32, why: &str) -> rusqlite::Result<()> {
    let sql = "INSERT OR REPLACE INTO failures VALUES (?, ?, ?, ?, ?)";
    change.execute(sql, params![id.0, by.name(), by.version(), decoder, why]).map(drop)
}

/// Saves one answer in the place of the older ones, and forgets why it once failed.
fn save(change: &Transaction, id: AudioId, by: &dyn Analyser, decoder: u32, answer: &Answer) -> rusqlite::Result<()> {
    let (kind, doubt, bar_doubt, grid, key) = match answer {
        Answer::Grid { grid, beats_doubt, bar_doubt } => ("grid", *beats_doubt, *bar_doubt, *grid, None),
        Answer::Key { key, doubt } => ("key", *doubt, false, None, *key),
        Answer::Wave(_) => ("wave", false, false, None, None),
    };
    let sql = "DELETE FROM failures WHERE id = ? AND name = ? AND version <= ?";
    change.execute(sql, params![id.0, by.name(), by.version()])?;
    // One of a better version from another decoder stays, although it doesn't count now: it had the AI model (rule A9).
    let sql = "DELETE FROM answers WHERE id = ? AND name = ? AND version <= ?";
    change.execute(sql, params![id.0, by.name(), by.version()])?;
    change
        .prepare_cached("INSERT OR REPLACE INTO answers VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")?
        .execute(params![
            id.0,
            by.name(),
            by.version(),
            decoder,
            kind,
            doubt,
            bar_doubt,
            grid.map(|g| g.bpm),
            grid.map(|g| g.first),
            grid.map(|g| g.bar),
            key.map(|k| k.tonic),
            key.map(|k| k.minor),
        ])
        .map(drop)
}
