//! What `three/set.py` writes into `events.jsonl` while a set runs, as the judge needs it.

use super::sent::Players;
use crate::judge::Judge;
use crate::plan::{Failure, What, Who};
use mixer_core::{Channel, Control};
use mixer_live::{Card, Nanos, Seen, State, View};
use serde_json::Value;
use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

/// The first mixer starts a little before the set, and the judge knows no moment before 0. So everything that it says is one
/// minute later than in the set.
pub const LATER: f64 = 60.0;

/// A moment of the set as the judge has it.
pub fn moment(seconds: f64) -> Nanos {
    ((seconds + LATER).max(0.0) * 1e9).round() as Nanos
}

/// The other way round.
pub fn seconds(moment: Nanos) -> f64 {
    moment as f64 / 1e9 - LATER
}

/// One life of the mixer.
#[derive(Debug, Clone, Default)]
pub struct Mixer {
    pub folder: String,
    pub starts: f64,
    /// When its clock was at 0. A mixer that crashes very soon has never said it.
    pub clock: Option<f64>,
    pub ends: Option<f64>,
}

/// Lines of a file that may still grow.
#[derive(Debug)]
struct Lines {
    file: BufReader<File>,
    line: String,
}

impl Lines {
    fn open(path: &Path) -> Result<Option<Lines>, String> {
        match File::open(path) {
            Ok(file) => Ok(Some(Lines { file: BufReader::new(file), line: String::new() })),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(format!("can't read '{}': {err}", path.display())),
        }
    }

    fn next(&mut self) -> Result<Option<Value>, String> {
        self.file.read_line(&mut self.line).map_err(|err| format!("can't read on: {err}"))?;
        if !self.line.ends_with('\n') {
            return Ok(None);
        }
        let value = serde_json::from_str(&self.line).map_err(|err| format!("'{}': {err}", self.line.trim()))?;
        self.line.clear();
        Ok(Some(value))
    }
}

/// What a person or somebody who looks does at one moment.
#[derive(Debug)]
enum Does {
    Turn(Control, f32),
    Look(Box<View>),
    /// This life of a player begins, counted from 1.
    Starts(Channel, usize),
    /// The stick of a player is out, or in again.
    Stick(Channel, bool),
}

/// Why a player may have been late: from, to.
#[derive(Debug)]
enum News {
    Stood(f64, f64),
    Busy(f64, f64),
    /// Only this player, and for how long at most.
    Waited(Channel, f64, f64, f64),
}

/// The system is asked so often how long each player had to wait, in seconds.
const ASKED: f64 = 0.02;

#[derive(Debug)]
pub struct Events {
    events: Lines,
    samples: Option<Lines>,
    /// The first line: how the mixers are started.
    pub set: Value,
    pub mixers: BTreeMap<u64, Mixer>,
    /// The set is over.
    pub over: bool,
    failures: Vec<Failure>,
    /// Begin and end of each failure, by its place in the plan.
    times: BTreeMap<usize, (f64, Option<f64>)>,
    /// They didn't happen, so they excuse nothing.
    never: Vec<usize>,
    next: VecDeque<(Nanos, Does)>,
    /// Why the set was stopped early.
    pub wrong: Vec<String>,
    /// What `sets plan` was asked for, if the plan says it, and the plan itself.
    pub words: Vec<String>,
    pub plan: Value,
    last: f64,
    /// When a processor of the computer stood still: from, to.
    stood: Vec<(f64, f64)>,
    /// What the players have to know about the computer, and haven't heard of yet.
    news: Vec<News>,
}

fn number(value: &Value, name: &str) -> Result<f64, String> {
    value[name].as_f64().ok_or_else(|| format!("'{name}' isn't a number in {value}"))
}

fn text<'a>(value: &'a Value, name: &str) -> Result<&'a str, String> {
    value[name].as_str().ok_or_else(|| format!("'{name}' isn't a word in {value}"))
}

fn failure(value: &Value) -> Result<Failure, String> {
    let who = value["who"].as_str();
    let channel = || match who {
        Some("A") => Ok(Channel::A),
        Some("B") => Ok(Channel::B),
        _ => Err(format!("no player in {value}")),
    };
    let program = || if who == Some("mixer") { Ok(Who::Mixer) } else { channel().map(Who::Player) };
    let what = match text(value, "what")? {
        "crash" => What::Crash(program()?),
        "freeze" => What::Freeze(program()?),
        "cable" => What::Cable(channel()?),
        "card" => What::Card,
        "card_stalls" => What::CardStalls,
        "hands" => What::Hands,
        "stick" => What::Stick(channel()?),
        "disk" => What::Disk,
        "busy" => What::Busy,
        other => return Err(format!("nobody knows the failure '{other}'")),
    };
    let moment = value["moment"].as_str().unwrap_or_default().to_string();
    Ok(Failure { at: number(value, "at")?, lasts: number(value, "lasts")?, what, moment })
}

/// What the mixer said about itself. The judge only wants to know the states.
fn view(look: &Value) -> Result<View, String> {
    let card = [Card::Waiting, Card::Running, Card::Gone].into_iter().find(|card| look["card"] == card.to_string());
    let states = [
        State::Unknown,
        State::NoInput,
        State::Refused,
        State::Never,
        State::Stopped,
        State::Late,
        State::Filling,
        State::Playing,
    ];
    let player = |i: usize| {
        let state = states.into_iter().find(|state| look["players"][i]["state"] == state.to_string());
        let state = state.ok_or_else(|| format!("no state of a player in {look}"))?;
        Ok::<_, String>(Seen {
            state,
            first: 0,
            quiet: [0.0; 2],
            reserve: 0.0,
            line: 0,
            ppm: 0.0,
            stops: 0,
            refused: 0,
        })
    };
    Ok(View {
        card: card.ok_or_else(|| format!("no card in {look}"))?,
        rate: crate::RATE,
        losses: 0,
        unfed: 0.0,
        outs: 4,
        players: [player(0)?, player(1)?],
        levels: None,
        full: [0; 4],
    })
}

impl Events {
    /// `None` when the first line isn't there yet.
    pub fn open(folder: &Path) -> Result<Option<Events>, String> {
        let Some(mut events) = Lines::open(&folder.join("events.jsonl"))? else { return Ok(None) };
        let Some(set) = events.next()? else { return Ok(None) };
        let plan = std::fs::read(folder.join("plan.json")).map_err(|err| format!("can't read the plan: {err}"))?;
        let plan: Value = serde_json::from_slice(&plan).map_err(|err| format!("the plan: {err}"))?;
        let words = plan["words"].as_array().into_iter().flatten();
        let words = words.filter_map(|word| word.as_str().map(String::from)).collect();
        let failures = plan["failures"].as_array().ok_or("the plan has no failures")?;
        Ok(Some(Events {
            events,
            samples: None,
            set,
            mixers: BTreeMap::new(),
            over: false,
            failures: failures.iter().map(failure).collect::<Result<_, _>>()?,
            times: BTreeMap::new(),
            never: Vec::new(),
            next: VecDeque::new(),
            wrong: Vec::new(),
            words,
            plan: plan.clone(),
            last: 0.0,
            stood: Vec::new(),
            news: Vec::new(),
        }))
    }

    /// Reads on, unless everything that happened until this moment is known. Whoever writes the events is always ahead of the
    /// files of the mixer, but not everything is written in its order.
    pub fn know(&mut self, until: Nanos) -> Result<(), String> {
        if self.over || self.last > seconds(until) + 1.0 { Ok(()) } else { self.read() }
    }

    /// Reads everything that is there now.
    pub fn read(&mut self) -> Result<(), String> {
        while let Some(event) = self.events.next()? {
            let at = number(&event, "at")?;
            self.last = self.last.max(at);
            let life = || event["life"].as_u64().ok_or_else(|| format!("no life in {event}"));
            let place =
                || event["failure"].as_u64().map(|i| i as usize).ok_or_else(|| format!("no failure in {event}"));
            match text(&event, "what")? {
                "starts" => {
                    let who = text(&event, "who")?;
                    if who == "mixer" {
                        let folder = text(&event, "folder")?.to_string();
                        self.mixers.insert(life()?, Mixer { folder, starts: at, ..Mixer::default() });
                    }
                    for channel in Channel::ALL.into_iter().filter(|c| who == format!("{c:?}")) {
                        self.next.push_back((moment(at), Does::Starts(channel, life()? as usize)));
                    }
                    // A crash is over when the program is started again.
                    let back = event["planned"].as_f64().unwrap_or(at);
                    for (i, times) in &mut self.times {
                        let crashed = match self.failures.get(*i).map(|f| f.what) {
                            Some(What::Crash(Who::Mixer)) => who == "mixer",
                            Some(What::Crash(Who::Player(c))) => who == format!("{c:?}"),
                            _ => false,
                        };
                        if crashed && times.1.is_none() {
                            times.1 = Some(back);
                        }
                    }
                }
                "clock" => {
                    let life = life()?;
                    let mixer = self.mixers.get_mut(&life).ok_or_else(|| format!("no mixer {life} was started"))?;
                    mixer.clock = Some(number(&event, "start")?);
                }
                "ends" if event["who"] == "mixer" => {
                    let life = life()?;
                    let mixer = self.mixers.get_mut(&life).ok_or_else(|| format!("no mixer {life} was started"))?;
                    mixer.ends = Some(at);
                }
                "turn" => {
                    let name = text(&event, "control")?;
                    let control = Control::ALL.into_iter().find(|control| format!("{control:?}") == name);
                    let control = control.ok_or_else(|| format!("there is no control '{name}'"))?;
                    let value = number(&event, "value")? as f32;
                    self.next.push_back((moment(at), Does::Turn(control, value)));
                }
                "seen" => self.next.push_back((moment(at), Does::Look(Box::new(view(&event["look"])?)))),
                "fails" => {
                    self.times.insert(place()?, (at, None));
                    self.stick(place()?, at, true);
                    if self.failures.get(place()?).is_some_and(|f| f.what == What::Busy) {
                        self.news.push(News::Busy(at, f64::INFINITY));
                    }
                }
                "stands" => {
                    let from = at - number(&event, "late")?;
                    self.news.push(News::Stood(from, at));
                    // Shorter ones cost neither a block nor a piece.
                    if at - from > 0.0024 {
                        self.stood.push((from, at));
                    }
                }
                "waits" => {
                    let (who, late) = (text(&event, "who")?, number(&event, "late")?);
                    for channel in Channel::ALL.into_iter().filter(|c| who == format!("{c:?}")) {
                        self.news.push(News::Waited(channel, at - ASKED - late, at, late));
                    }
                }
                "failed" if event["proof"] == false => self.never.push(place()?),
                "mended" => {
                    if let Some(times) = self.times.get_mut(&place()?) {
                        times.1 = Some(at);
                        if self.failures.get(place()?).is_some_and(|f| f.what == What::Busy) {
                            self.news.push(News::Busy(times.0, at));
                        }
                    }
                    self.stick(place()?, at, false);
                }
                "wrong" => self.wrong.push(text(&event, "why")?.to_string()),
                "end" => self.over = true,
                _ => (),
            }
        }
        Ok(())
    }

    fn stick(&mut self, failure: usize, at: f64, out: bool) {
        if let Some(What::Stick(channel)) = self.failures.get(failure).map(|f| f.what) {
            self.next.push_back((moment(at), Does::Stick(channel, out)));
        }
    }

    /// Tells the judge, and whoever knows the calculated decks, everything that was done until this moment of the judge.
    pub fn tell(&mut self, judge: &mut Judge, players: Option<&Players>, until: Nanos) {
        if let Some(players) = players {
            for news in self.news.drain(..) {
                match news {
                    News::Stood(from, to) => players.stood(from, to),
                    News::Busy(from, to) => players.busy(from, to),
                    News::Waited(channel, from, to, most) => players.waited(channel, from, to, most),
                }
            }
        }
        while let Some((at, does)) = self.next.pop_front_if(|(at, _)| *at <= until) {
            match does {
                Does::Turn(control, value) => judge.turn(control, value, at),
                Does::Look(view) => judge.says(at, &view),
                Does::Starts(channel, life) => {
                    judge.player_starts(channel, at);
                    players.inspect(|players| players.starts(channel, life, seconds(at)));
                }
                Does::Stick(channel, out) => {
                    players.inspect(|players| players.stick(channel, out, seconds(at)));
                }
            }
        }
    }

    /// Tells the judge which failures there were and when they really were, and how much memory the mixer had.
    pub fn finish(&mut self, folder: &Path, judge: &mut Judge, players: Option<&Players>) -> Result<(), String> {
        self.tell(judge, players, Nanos::MAX);
        judge.plays_until(moment(number(&self.set, "seconds")?));
        for (from, to) in self.stood.drain(..) {
            judge.stood(moment(from), moment(to));
        }
        for (i, (from, to)) in &self.times {
            let planned = self.failures.get(*i).ok_or_else(|| format!("failure {i} isn't in the plan"))?;
            if !self.never.contains(i) {
                let lasts = to.unwrap_or(self.last) - from;
                judge.failure(&Failure { at: from + LATER, lasts, ..planned.clone() });
            }
        }
        self.samples = Lines::open(&folder.join("samples.jsonl"))?;
        while let Some(sample) = self.samples.as_mut().map(Lines::next).transpose()?.flatten() {
            if sample["who"] == "mixer"
                && let Some(bytes) = sample["private"].as_u64()
            {
                judge.memory(moment(number(&sample, "at")?), bytes);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// The replay can be so far behind that it never waits for a block. It has to know of a restart before the pieces.
    #[test]
    fn what_was_written_since_is_read_before_anybody_hears_that_moment() {
        let folder = std::env::temp_dir().join(format!("sets-events-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("plan.json"), r#"{"failures": []}"#).unwrap();
        let path = folder.join("events.jsonl");
        std::fs::write(&path, "{\"at\": 0.0, \"what\": \"set\"}\n{\"at\": 5.0, \"what\": \"other\"}\n").unwrap();
        let mut events = Events::open(&folder).unwrap().unwrap();
        events.read().unwrap();
        let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(file, r#"{{"at": 7.0, "what": "starts", "who": "A", "life": 2}}"#).unwrap();
        events.know(moment(3.0)).unwrap();
        assert!(events.next.is_empty());
        events.know(moment(7.0)).unwrap();
        assert!(matches!(events.next.front(), Some((_, Does::Starts(Channel::A, 2)))));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
