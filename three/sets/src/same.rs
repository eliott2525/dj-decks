//! The proof that the calculated deck is `deck-play`: both play the same lives, and every number has to be the same.
//!
//! With its pretended clock (`--to nowhere`) the player never sees the real time, so every bit must agree. What changes in real
//! time, and how a real set is compared all the same, stands in `replay/sent.rs`.

use crate::deck::{Deck, Shelf, Sound, moment};
use crate::dice::Dice;
use crate::plan::{self, Do, Life, Song, Step};
use crate::{PIECE, RATE, script, stick};
use deck_core::{Frame, SILENCE};
use mixer_core::Channel;
use std::fs::File;
use std::io::{BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Lives in which everything comes that a hand can do, most of it more often than anybody would. For tests: nobody would
/// want to listen to that.
pub fn wild(seed: u64, songs: usize, seconds: f64) -> (Vec<Song>, Life) {
    let mut dice = Dice::of(seed, "wild");
    let songs: Vec<Song> = (0..songs)
        .map(|n| Song {
            name: format!("song {n:02}"),
            seed: dice.number(),
            bpm: (dice.between(100.0, 140.0) * 100.0).round() / 100.0,
            first: dice.between(0.0, 1.0),
            seconds: dice.between(30.0, 90.0),
            on: Channel::A,
        })
        .collect();
    let at = dice.between(0.0, 4000.0);
    let until = at + seconds;
    let mut steps = Vec::new();
    let mut now = at + dice.between(0.0, 0.5);
    // Until when the top and the edge of the wheel are in use.
    let mut busy = [0.0; 2];
    steps.push(Step { at: now, what: Do::Play });
    let sizes = [1.0 / 32.0, 1.0 / 16.0, 0.125, 0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 8.0, 16.0];
    loop {
        // Mostly calm, and sometimes a lot at once.
        now += if dice.chance(0.2) { dice.between(0.0, 0.02) } else { dice.between(0.05, 1.2) };
        if now >= until - 0.1 {
            break;
        }
        let on = dice.chance(0.5);
        let hand = (dice.between(0.05, 2.0), dice.between(0.0, 300.0), dice.between(0.0, 6.0));
        let sign = if dice.chance(0.5) { 1.0 } else { -1.0 };
        let what = match dice.below(22) {
            0 => Do::Load(dice.below(songs.len())),
            1..=4 => Do::Play,
            5 => Do::CueDown,
            6 => Do::CueUp,
            7 => Do::LoopIn,
            8 => Do::LoopOut,
            9 => Do::LoopExit,
            10 => Do::LoopHalve,
            11 => Do::LoopDouble,
            12 => Do::Loop(*dice.one_of(&sizes)),
            13 => Do::Jump(sign * dice.one_of(&sizes)),
            14 => Do::Tempo(dice.between(-16.0, 16.0)),
            15 => Do::Tempo(dice.between(-3.0, 3.0)),
            16 => Do::Bend(if on { dice.between(-8.0, 8.0) } else { 0.0 }),
            17 => Do::Quantize(on),
            18 => Do::KeyLock(on),
            19 => Do::Slip(on),
            20 if now >= busy[0] => {
                busy[0] = now + hand.0 + 0.001;
                Do::Scratch(hand.0, hand.1, hand.2)
            }
            21 if now >= busy[1] => {
                busy[1] = now + hand.0 + 0.001;
                Do::Edge(hand.0, hand.1, hand.2)
            }
            _ => Do::Play,
        };
        steps.push(Step { at: now, what });
        if matches!(what, Do::Load(_)) {
            now = (now + dice.between(0.0, 0.5)).min(until);
            steps.push(Step { at: now, what: Do::Play });
        }
    }
    let first = dice.below(songs.len());
    (songs, Life { at, until, first, steps })
}

/// How many frames the player makes in this life. As it counts them itself.
pub fn total(life: &Life) -> u64 {
    ((script::length(life) as f64 / 1e9 * f64::from(RATE)).round() as u64).max(1)
}

/// The same number as in the report of the player: it changes when any bit changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hash(u64);

impl Default for Hash {
    fn default() -> Hash {
        Hash(0xCBF2_9CE4_8422_2325)
    }
}

impl Hash {
    pub fn sound(&mut self, sound: &[Frame]) {
        for [left, right] in sound {
            let bits = u64::from(left.to_bits()) << 32 | u64::from(right.to_bits());
            self.0 = (self.0 ^ bits).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
        }
    }

    pub fn text(self) -> String {
        format!("{:016x}", self.0)
    }
}

/// Where two sounds part.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    /// The first frame that isn't the same.
    pub frame: u64,
    /// What each of them has there.
    pub played: Frame,
    pub calculated: Frame,
    /// The last thing that a hand had done before.
    pub after: Option<Step>,
}

/// The sound that `--save` has written, piece by piece.
struct Saved(BufReader<File>);

impl Saved {
    fn open(path: &Path) -> Result<Saved, String> {
        let cant = |err| format!("can't read '{}': {err}", path.display());
        let mut file = BufReader::with_capacity(1 << 20, File::open(path).map_err(cant)?);
        file.read_exact(&mut [0; 44]).map_err(cant)?;
        Ok(Saved(file))
    }

    /// Says how many frames it got.
    fn read(&mut self, out: &mut [Frame]) -> usize {
        let mut bytes = [0; 4];
        for (at, frame) in out.iter_mut().enumerate() {
            for x in frame {
                if self.0.read_exact(&mut bytes).is_err() {
                    return at;
                }
                *x = f32::from_le_bytes(bytes);
            }
        }
        out.len()
    }
}

/// Plays the life once more in calculated time, and compares it with what the player has saved.
fn compare(life: &Life, songs: &[Song], saved: &Path) -> Result<(Hash, Option<Difference>), String> {
    let mut deck = Deck::new(life, Shelf::new(songs));
    let mut saved = Saved::open(saved)?;
    let (mut hash, mut found) = (Hash::default(), None);
    let (mut ours, mut theirs) = ([SILENCE; PIECE], [SILENCE; PIECE]);
    let total = total(life);
    let mut frame = 0;
    while frame < total {
        deck.piece(moment(frame), &mut ours);
        let count = (total - frame).min(PIECE as u64) as usize;
        hash.sound(&ours[..count]);
        let read = saved.read(&mut theirs[..count]);
        if found.is_none() {
            let bits = |frame: &Frame| frame.map(f32::to_bits);
            let same = (0..count).position(|at| at >= read || bits(&ours[at]) != bits(&theirs[at]));
            found = same.map(|at| {
                let seconds = life.at + (frame + at as u64) as f64 / f64::from(RATE);
                Difference {
                    frame: frame + at as u64,
                    played: theirs[at],
                    calculated: ours[at],
                    after: life.steps.iter().rev().find(|step| step.at <= seconds).copied(),
                }
            });
        }
        frame += count as u64;
    }
    Ok((hash, found))
}

/// What a run of the player needs.
#[derive(Debug, Clone)]
pub struct Player {
    pub program: PathBuf,
    /// Where the stick, the script, the sound and the report go.
    pub folder: PathBuf,
}

impl Player {
    /// Plays the life with the real program. Gives its report. The sound is in `sound.wav` then.
    fn play(&self, songs: &[Song], life: &Life) -> Result<serde_json::Value, String> {
        let at = |name: &str| self.folder.join(name);
        stick::write(&at("stick"), songs)?;
        let cant = |err| format!("can't work in '{}': {err}", self.folder.display());
        std::fs::write(at("script.txt"), script::write(life, songs)?).map_err(cant)?;
        let mut command = Command::new(&self.program);
        command.args([
            "run",
            "--to",
            "nowhere",
            "--runs",
            "1",
            "--block",
            &PIECE.to_string(),
            "--rate",
            &RATE.to_string(),
            "--stick",
        ]);
        command.arg(at("stick")).arg("--script").arg(at("script.txt"));
        command.arg("--save").arg(at("sound.wav")).arg("--json").arg(at("report.json"));
        let first = songs.get(life.first).ok_or("the first song isn't in the plan")?;
        let done = command.arg(&first.name).output();
        let done = done.map_err(|err| format!("can't start '{}': {err}", self.program.display()))?;
        // 1 only means that something was late.
        if !matches!(done.status.code(), Some(0 | 1)) {
            return Err(format!("the player ended with {}: {}", done.status, String::from_utf8_lossy(&done.stderr)));
        }
        let report = std::fs::read(at("report.json")).map_err(cant)?;
        serde_json::from_slice(&report).map_err(|err| format!("the report can't be read: {err}"))
    }

    /// Plays a life with the pretended clock and compares it. Gives the number of frames, all of them the same.
    /// `plant` moves one press of the calculated deck by a frame.
    pub fn same(&self, songs: &[Song], life: &Life, plant: bool) -> Result<u64, String> {
        let report = self.play(songs, life)?;
        let mut life = life.clone();
        if let Some(step) = life.steps.iter_mut().rev().find(|step| plant && step.what == Do::Play) {
            step.at += 1.0 / f64::from(RATE);
        }
        let life = &life;
        let (hash, found) = compare(life, songs, &self.folder.join("sound.wav"))?;
        if let Some(found) = found {
            return Err(format!("the first difference is at frame {}: {found:?}", found.frame));
        }
        // The report has the last word, because the sound was compared by a program of ours.
        let theirs = &report["sound"]["hash"];
        if theirs != &serde_json::json!(hash.text()) {
            return Err(format!("the player says {theirs}, and it is {}", hash.text()));
        }
        Ok(total(life))
    }
}

/// The value after `name=`.
fn value<'a>(words: &'a [String], name: &str) -> Option<&'a str> {
    words.iter().find_map(|word| word.strip_prefix(name)?.strip_prefix('='))
}

/// How many times faster than real time a calculated deck is. Ten minutes in which a lot happens.
fn speed() -> f64 {
    let (songs, life) = wild(1, 4, 600.0);
    let begun = std::time::Instant::now();
    let mut deck = Deck::new(&life, Shelf::new(&songs));
    let mut out = [SILENCE; PIECE];
    for frame in (0..total(&life)).step_by(PIECE) {
        deck.piece(moment(frame), &mut out);
        std::hint::black_box(&out);
    }
    600.0 / begun.elapsed().as_secs_f64()
}

/// The player that `three/set.py --build` made next to this program, or the installed one.
fn built() -> PathBuf {
    let checkout = std::env::current_exe().ok().and_then(|sets| Some(sets.ancestors().nth(5)?.to_path_buf()));
    let player = checkout.map(|checkout| checkout.join("engine/target/release/deck-play"));
    player.filter(|player| player.exists()).unwrap_or_else(|| "deck-play".into())
}

/// `sets same FOLDER [player=PROGRAM] [seed=1] [lives=10] [seconds=60]` plays lives with the real player, in which
/// everything happens, and compares them. With `minutes=`, and `trouble=` if you like, it plays the lives of such a plan.
/// `plant=1` moves one press of the calculated deck by one frame, to show that this is found.
pub fn word(words: &[String]) -> Result<bool, String> {
    let folder = PathBuf::from(words.first().filter(|word| !word.contains('=')).ok_or("it needs a folder")?);
    let number = |name: &str, usual: f64| {
        value(words, name).map_or(Ok(usual), |text| text.parse().map_err(|_| format!("'{name}' needs a number")))
    };
    let player = Player { program: value(words, "player").map_or_else(built, PathBuf::from), folder };
    let first = number("seed", 1.0)? as u64;
    let lives: Vec<(String, Vec<Song>, Life)> = if value(words, "minutes").is_some() {
        let ours = ["player=", "plant="];
        let words: Vec<String> =
            words[1..].iter().filter(|word| !ours.iter().any(|our| word.starts_with(our))).cloned().collect();
        let (plan, others) = plan::read(&words)?;
        if !others.is_empty() {
            return Err(format!("'same' doesn't know '{}'", others.join(" ")));
        }
        let named = |(on, lives): (Channel, &Vec<Life>)| {
            let songs = plan.songs.clone();
            let one = move |(n, life): (usize, Life)| (format!("life {} of {on:?}", n + 1), songs.clone(), life);
            lives.clone().into_iter().enumerate().map(one)
        };
        [Channel::A, Channel::B].into_iter().zip(&plan.lives).flat_map(named).collect()
    } else {
        let seconds = number("seconds", 60.0)?;
        let one = |seed| {
            let (songs, life) = wild(seed, 4, seconds);
            (format!("seed {seed}"), songs, life)
        };
        (first..first + number("lives", 10.0)? as u64).map(one).collect()
    };
    let plant = number("plant", 0.0)? != 0.0;
    let (mut right, mut frames) = (true, 0);
    for (name, songs, life) in &lives {
        match player.same(songs, life, plant) {
            Ok(count) => {
                frames += count;
                println!("yes {name}: {count} frames and {} steps, every bit is the same", life.steps.len());
            }
            Err(why) => {
                right = false;
                println!("NO  {name}: {why}");
            }
        }
    }
    if frames > 0 {
        println!("{frames} frames were the same");
        println!("one calculated deck plays {:.0} times as fast as in real time, with its songs", speed());
    }
    Ok(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wild_life_has_every_kind_of_step_and_the_player_would_take_it() {
        let mut kinds = std::collections::BTreeSet::new();
        for seed in 0..40 {
            let (songs, life) = wild(seed, 4, 60.0);
            script::write(&life, &songs).unwrap();
            let kind = |step: &Step| format!("{:?}", step.what).split('(').next().unwrap_or_default().to_string();
            kinds.extend(life.steps.iter().map(kind));
        }
        assert_eq!(kinds.len(), 18, "{kinds:?}");
    }
}
