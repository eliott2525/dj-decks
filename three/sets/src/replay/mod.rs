//! Plays again what the real programs have kept: `sets replay FOLDER`.
//!
//! The folder is one that `deck-mixer --save` wrote, or the one of a whole set from `three/set.py`. In a set, each life of
//! the mixer has files of its own, and the judge hears everything that happened, as it does in a calculated evening.

pub mod events;
pub mod file;
pub mod life;
mod said;
pub mod sent;

use crate::judge::{Judge, Verdict};
use crate::plan::Plan;
use events::{Events, LATER, moment, seconds};
use life::{Ear, Life, Report, Setup, Step};
use mixer_core::{Channel, Frame};
use mixer_live::{Blocks, LiveMixer, Nanos};
use mixer_program::desk::Made;
use sent::{Players, Sent};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const HELP: &str = "\
sets replay FOLDER [--follow] [--keep] [--json] [seed=7 minutes=120 trouble=random:6] [rate=48000] [block=128] [piece=256] [late=480]
  Plays again what `deck-mixer --save FOLDER` or `three/set.py` kept, and compares every number that the card got.
  --follow reads behind the programs while they still run, and gives the room on the disk back. The sound is gone then.
  --keep leaves the sound there, also with --follow.
  Without the file 'out' of a mixer, as in what `three/set.py --tapes` keeps, it is only judged and ends with 3.
  With the words of its plan, a set is also compared with what the calculated decks play.
  The other numbers say how the mixer was started. A set knows them itself.";

/// How long it waits when there is nothing to do, and how long nothing may come for a folder that no set belongs to.
const NAP: Duration = Duration::from_millis(50);
const QUIET: Duration = Duration::from_secs(30);

/// Whether it reads behind programs that still run, and whether the room on the disk is given back then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    No,
    AndKeep,
    AndGive,
}

/// Everything that was found.
#[derive(Debug)]
pub struct Found {
    /// The name of the folder of each life, and what came out.
    pub lives: Vec<(String, Setup, Report)>,
    pub verdict: Option<Verdict>,
    /// The lives of the players next to the calculated ones, when the plan is known.
    pub sent: Vec<Sent>,
    /// Why the set was stopped early.
    pub wrong: Vec<String>,
    /// How long the replay took, in seconds.
    pub took: f64,
}

impl Found {
    /// `None` when nothing is wrong, but some life of a player or what the card got couldn't be compared.
    pub fn right(&self) -> Option<bool> {
        let right = !self.lives.is_empty()
            && self.lives.iter().all(|(_, setup, report)| report.is_right(*setup))
            && self.verdict.as_ref().is_none_or(Verdict::is_right)
            && self.sent.iter().all(|sent| sent.right() != Some(false))
            && self.wrong.is_empty();
        let compared = self.sent.iter().all(Sent::is_right) && self.lives.iter().all(|(_, _, life)| !life.without_out);
        if right && !compared { None } else { Some(right) }
    }
}

/// The judge, in the time of one mixer.
struct Listens<'a> {
    judge: &'a mut Judge,
    events: &'a mut Events,
    players: Option<&'a Players>,
    zero: Nanos,
    /// Why the events couldn't be read.
    bad: &'a mut Option<String>,
}

impl Listens<'_> {
    /// Everybody hears first what happened until this moment. The sound may be far behind what was read of the events, or
    /// ahead of it when the comparison needed minutes.
    fn hears(&mut self, now: Nanos) {
        if let Err(why) = self.events.know(self.zero + now) {
            self.bad.get_or_insert(why);
        }
        self.events.tell(self.judge, self.players, self.zero + now);
    }
}

impl Ear for Listens<'_> {
    fn connects(&mut self, channel: Channel, rate: u32, now: Nanos) {
        self.judge.connects(channel, rate, self.zero + now);
    }
    fn piece(&mut self, channel: Channel, number: u64, sound: &[Frame], now: Nanos) {
        self.judge.piece(channel, number, sound, self.zero + now);
    }
    fn sent(&mut self, channel: Channel, connection: u64, number: u64, sound: &[Frame], now: Nanos) {
        self.hears(now);
        self.judge.comes(channel, sound, self.zero + now);
        self.players.inspect(|players| players.piece(channel, connection, number, sound, seconds(self.zero + now)));
    }
    fn ends(&mut self, channel: Channel, now: Nanos) {
        self.judge.ends(channel, self.zero + now);
    }
    fn card_gone(&mut self, now: Nanos) {
        self.judge.card_gone(self.zero + now);
    }
    fn asks(&mut self, now: Nanos) {
        self.hears(now);
    }
    fn block(&mut self, number: u64, now: Nanos, made: Made, inside: &LiveMixer, out: &[f32]) {
        self.judge.block(number, self.zero + now, made, inside, out);
    }
}

/// One folder of a mixer, without a set around it. While it is followed, it ends when nothing has come for 30 s.
pub fn alone(folder: &Path, setup: Setup, follow: Follow) -> Result<Report, String> {
    let mut quiet = Instant::now();
    let mut life = loop {
        match Life::open(folder, setup, follow)? {
            Some(life) => break life,
            None if follow != Follow::No && quiet.elapsed() < QUIET => std::thread::sleep(NAP),
            None => return Err(format!("'{}' has no files of a mixer", folder.display())),
        }
    };
    loop {
        match life.step(follow == Follow::No || quiet.elapsed() > QUIET, &mut ())? {
            Step::Block => quiet = Instant::now(),
            Step::NotYet => std::thread::sleep(NAP),
            Step::End => return Ok(life.report),
        }
    }
}

fn set(folder: &Path, mut events: Events, words: &[String], follow: Follow) -> Result<Found, String> {
    let begun = Instant::now();
    let whole = |name: &str| events.set[name].as_u64().ok_or_else(|| format!("the set doesn't say '{name}'"));
    let blocks =
        Blocks { piece: whole("piece")? as usize, card: whole("block")? as usize, late: whole("late")? as usize };
    let setup = Setup { rate: whole("rate")? as u32, blocks };
    let mut judge = Judge::new(setup.rate, blocks);
    let words = if words.is_empty() { events.words.clone() } else { words.to_vec() };
    let players = if words.is_empty() { None } else { Some(Players::new(&the_plan(&words, &events.plan)?)) };
    let mut lives = Vec::new();
    for number in 1.. {
        // One mixer after the other, for as long as there are any.
        let (mixer, zero) = loop {
            events.read()?;
            // A mixer that ended before it said when its clock was at 0 was heard by nobody.
            let next = events.mixers.get(&number).cloned();
            let ended = follow == Follow::No || events.over || next.as_ref().is_some_and(|mixer| mixer.ends.is_some());
            match next {
                Some(mixer) if mixer.clock.is_some() || ended => {
                    let zero = moment(mixer.clock.unwrap_or(mixer.starts));
                    break (Some(mixer), zero);
                }
                None if ended => break (None, 0),
                _ => std::thread::sleep(NAP),
            }
        };
        let Some(mixer) = mixer else { break };
        let path = folder.join(&mixer.folder);
        let life = Life::open(&path, setup, follow)?;
        let mut life = life.ok_or_else(|| format!("'{}' has no files of a mixer", path.display()))?;
        events.tell(&mut judge, players.as_ref(), zero);
        judge.mixer_starts(zero);
        let mut over = follow == Follow::No;
        loop {
            let mut bad = None;
            let step = life.step(
                over,
                &mut Listens { judge: &mut judge, events: &mut events, players: players.as_ref(), zero, bad: &mut bad },
            )?;
            bad.map_or(Ok(()), Err)?;
            match step {
                Step::Block => (),
                Step::NotYet => {
                    std::thread::sleep(NAP);
                    events.read()?;
                    // Whoever has ended has written everything that it will ever write.
                    over = events.over || events.mixers.get(&number).is_some_and(|mixer| mixer.ends.is_some());
                }
                Step::End => break,
            }
        }
        let ends = events.mixers.get(&number).and_then(|mixer| mixer.ends).map_or(0, moment);
        let ends = ends.max(zero + life.report.until);
        events.tell(&mut judge, players.as_ref(), ends);
        judge.mixer_ends(ends);
        lives.push((mixer.folder, setup, life.report));
    }
    while !events.over && follow != Follow::No {
        std::thread::sleep(NAP);
        events.read()?;
    }
    if !events.over {
        events.wrong.push("the file 'events.jsonl' has no end".into());
    }
    events.finish(folder, &mut judge, players.as_ref())?;
    let (verdict, wrong) = (Some(judge.finish()), std::mem::take(&mut events.wrong));
    let sent = players.map_or(Ok(Vec::new()), Players::finish)?;
    Ok(Found { lives, verdict, sent, wrong, took: begun.elapsed().as_secs_f64() })
}

/// Makes the plan again from its words, and makes sure that it is the one of this set.
fn the_plan(words: &[String], kept: &Value) -> Result<Plan, String> {
    let (plan, others) = crate::plan::read(words)?;
    if !others.is_empty() {
        return Err(format!("a plan doesn't know '{}'", others.join(" ")));
    }
    let Value::Object(ours) = plan.json()? else { return Err("the plan is empty".into()) };
    // The diary is only for people, and it says the same in better words from time to time.
    match ours.iter().find(|(name, value)| *name != "diary" && kept[name] != **value) {
        None => Ok(plan),
        Some((name, _)) => Err(format!("'{}' isn't the plan of this set: its {name} are others", words.join(" "))),
    }
}

/// Plays a folder again, whichever of the two kinds it is. `words` are the ones of the plan, or none.
pub fn replay(folder: &Path, setup: Setup, words: &[String], follow: Follow) -> Result<Found, String> {
    let begun = Instant::now();
    loop {
        if let Some(events) = Events::open(folder)? {
            return set(folder, events, words, follow);
        }
        if folder.join("desk").exists() {
            let report = alone(folder, setup, follow)?;
            let name = folder.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            let lives = vec![(name, setup, report)];
            return Ok(Found {
                lives,
                verdict: None,
                sent: Vec::new(),
                wrong: Vec::new(),
                took: begun.elapsed().as_secs_f64(),
            });
        }
        if follow == Follow::No || begun.elapsed() > QUIET {
            return Err(format!("'{}' has neither 'events.jsonl' of a set nor 'desk' of a mixer", folder.display()));
        }
        std::thread::sleep(NAP);
    }
}

impl std::fmt::Display for Found {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut seconds = 0.0;
        for (name, setup, report) in &self.lives {
            let time = |frames: u64| frames as f64 / f64::from(setup.rate);
            let sound = time(report.frames);
            seconds += sound;
            let word = match report.is_right(*setup) {
                true if report.without_out => "?  ",
                true => "yes",
                false => "NO ",
            };
            writeln!(
                f,
                "{word} {name}: {} blocks, {sound:.1} s, {} of them open, {} and {} pieces",
                report.blocks, report.open, report.pieces[0], report.pieces[1]
            )?;
            if report.without_out {
                writeln!(f, "    not compared with what the card got, because the file 'out' isn't there")?;
            }
            if let Some(d) = &report.first {
                let at = d.now as f64 / 1e9;
                let (block, frame, output) = (d.block, d.frame, d.output);
                writeln!(
                    f,
                    "    {} blocks are different. The first is block {block}, at {at:.3} s:",
                    report.different
                )?;
                writeln!(f, "    frame {frame}, output {output} was {:e} and is {:e} now", d.kept, d.made)?;
                d.just.iter().try_for_each(|line| writeln!(f, "      {line}"))?;
            }
            if let Some(odd) = &report.first_odd {
                let at = odd.now as f64 / 1e9;
                writeln!(
                    f,
                    "    {} times the files don't fit together. First at block {}, at {at:.3} s:",
                    report.odd, odd.block
                )?;
                writeln!(f, "    {}", odd.why)?;
                odd.just.iter().try_for_each(|line| writeln!(f, "      {line}"))?;
            }
            if report.cut > 0 {
                let cut = time(report.cut * setup.blocks.card as u64);
                writeln!(
                    f,
                    "    the last {} blocks, {cut:.3} s, aren't in all files and can't be compared",
                    report.cut
                )?;
            }
            if report.rest > 1_000_000_000 {
                let rest = report.rest as f64 / 1e9;
                writeln!(f, "    after its last block, pieces came for {rest:.3} s that no card asked for")?;
            }
        }
        self.sent.iter().try_for_each(|sent| write!(f, "{sent}"))?;
        if let Some(verdict) = &self.verdict {
            writeln!(f, "\nWhat the judge says, whose clock is {LATER} s later than the one of the set:\n{verdict}")?;
            writeln!(f, "{}", verdict.table())?;
        }
        self.wrong.iter().try_for_each(|why| writeln!(f, "NO  the set was stopped early: {why}"))?;
        write!(f, "{seconds:.0} s of sound in {:.1} s, {:.0} times as fast", self.took, seconds / self.took.max(1e-9))
    }
}

impl Found {
    pub fn json(&self) -> Value {
        let life = |(name, setup, r): &(String, Setup, Report)| {
            json!({
                "folder": name, "right": r.is_right(*setup), "blocks": r.blocks, "open": r.open, "frames": r.frames,
                "pieces": r.pieces, "compared": !r.without_out, "different": r.different, "odd": r.odd, "cut": r.cut,
                "rest": r.rest as f64 / 1e9,
                "first": r.first.as_ref().map(|d| json!({
                    "block": d.block, "at": d.now as f64 / 1e9, "frame": d.frame, "output": d.output,
                    "kept": d.kept, "made": d.made, "just": d.just,
                })),
                "first_odd": r.first_odd.as_ref().map(|odd| json!({
                    "block": odd.block, "at": odd.now as f64 / 1e9, "why": odd.why, "just": odd.just,
                })),
            })
        };
        let judge = self.verdict.as_ref().map(|verdict| {
            let check = |c: &crate::judge::Check| {
                json!({
                    "what": c.what, "right": c.right, "measured": c.measured, "lasts": c.lasts,
                    "at": c.at.iter().map(|at| at - LATER).collect::<Vec<_>>(),
                })
            };
            json!({
                "right": verdict.is_right(), "later": LATER,
                "checks": verdict.checks.iter().map(check).collect::<Vec<_>>(), "table": verdict.table(),
            })
        });
        json!({
            "right": self.right(), "lives": self.lives.iter().map(life).collect::<Vec<_>>(), "judge": judge,
            "players": self.sent.iter().map(Sent::json).collect::<Vec<_>>(),
            "wrong": self.wrong, "took": self.took,
        })
    }
}

/// `sets replay ...`. Says whether everything was right, or `None` when nobody can say it.
pub fn word(words: &[String]) -> Result<Option<bool>, String> {
    let (mut folder, mut follow, mut keep, mut as_json, mut setup) = (None, false, false, false, Setup::default());
    let mut of_plan = Vec::new();
    for word in words {
        let bad = || format!("'replay' doesn't know '{word}'\n\n{HELP}");
        match word.split_once('=') {
            None if word == "--follow" => follow = true,
            None if word == "--keep" => keep = true,
            None if word == "--json" => as_json = true,
            None if folder.is_none() && !word.starts_with("--") => folder = Some(PathBuf::from(word)),
            Some(("seed" | "minutes" | "trouble", _)) => of_plan.push(word.clone()),
            Some((name, value)) => {
                let value = value.parse::<usize>().map_err(|_| bad())?;
                match name {
                    "rate" => setup.rate = value as u32,
                    "block" => setup.blocks.card = value,
                    "piece" => setup.blocks.piece = value,
                    "late" => setup.blocks.late = value,
                    _ => return Err(bad()),
                }
            }
            _ => return Err(bad()),
        }
    }
    let follow = match (follow, keep) {
        (false, _) => Follow::No,
        (true, true) => Follow::AndKeep,
        (true, false) => Follow::AndGive,
    };
    let found = replay(&folder.ok_or(HELP)?, setup, &of_plan, follow)?;
    if as_json {
        println!("{}", found.json());
    } else {
        println!("{found}");
    }
    Ok(found.right())
}
