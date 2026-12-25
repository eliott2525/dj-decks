//! The proof that the calculated deck is `deck-play`: both play the same lives, and every number has to be the same.
//!
//! With its pretended clock (`--to nowhere`) the player never sees the real time, so every bit must agree. With `--to clock` it
//! does. What can be off then, and by how much, is told by [`Stretch`]:
//!
//! - The player waits as long between a press and its effect as its card needs, and it measures that once, when it makes its
//!   first piece. When its thread woke up some microseconds late then, every press counts some frames earlier, all of them by
//!   the same number. Its first sound says how many that are, and with that number the calculated deck is the same again.
//! - A song needs some time to load, and its beats come even later. A press before that does something else.
//! - When a piece came too late, the player left out whole pieces. What a hand does afterwards comes sooner in the sound.

use crate::deck::{Deck, Shelf, Sound, moment};
use crate::dice::Dice;
use crate::plan::{self, Do, Life, Song, Step};
use crate::{PIECE, RATE, script, stick};
use deck_core::{Frame, SILENCE};
use deck_live::Nanos;
use mixer_core::Channel;
use std::fmt::Write as _;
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

/// Plays the life once more in calculated time, and compares it with what the player has saved. Every piece begins `late`.
fn compare(life: &Life, songs: &[Song], saved: &Path, late: Nanos) -> Result<(Hash, Option<Difference>), String> {
    let mut deck = Deck::new(life, Shelf::new(songs));
    let mut saved = Saved::open(saved)?;
    let (mut hash, mut found) = (Hash::default(), None);
    let (mut ours, mut theirs) = ([SILENCE; PIECE], [SILENCE; PIECE]);
    let total = total(life);
    let mut frame = 0;
    while frame < total {
        deck.piece(moment(frame) + late, &mut ours);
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
    fn play(&self, songs: &[Song], life: &Life, to: &str) -> Result<serde_json::Value, String> {
        let at = |name: &str| self.folder.join(name);
        stick::write(&at("stick"), songs)?;
        let cant = |err| format!("can't work in '{}': {err}", self.folder.display());
        std::fs::write(at("script.txt"), script::write(life, songs)?).map_err(cant)?;
        let mut command = Command::new(&self.program);
        command.args(["run", "--to", to, "--block", &PIECE.to_string(), "--rate", &RATE.to_string(), "--stick"]);
        command.arg(at("stick")).arg("--script").arg(at("script.txt"));
        command.arg("--save").arg(at("sound.wav")).arg("--json").arg(at("report.json"));
        if to == "nowhere" {
            command.args(["--runs", "1"]);
        }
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
        let report = self.play(songs, life, "nowhere")?;
        let mut life = life.clone();
        if let Some(step) = life.steps.iter_mut().rev().find(|step| plant && step.what == Do::Play) {
            step.at += 1.0 / f64::from(RATE);
        }
        let life = &life;
        let (hash, found) = compare(life, songs, &self.folder.join("sound.wav"), 0)?;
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

/// Some sound of the player that is the same as the calculated one, moved by some frames.
#[derive(Debug, Clone, PartialEq)]
pub struct Stretch {
    /// The first frame of the player, and how many are the same from there on.
    pub from: usize,
    pub count: usize,
    /// How many frames later the calculated deck does the same. `None` when it does something else.
    pub moved: Option<i64>,
    /// The last thing that a hand had done before.
    pub after: Option<Step>,
}

/// Two sounds are compared again after so many frames when nothing fits.
const LOOK: usize = 4800;
/// So many frames have to be the same, one after the other, before a move is believed.
const SURE: usize = 64;
/// The farthest move that is looked for: a tenth of a second.
const FARTHEST: i64 = 4800;

fn same_bits(a: &[Frame], b: &[Frame]) -> usize {
    a.iter().zip(b).take_while(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits)).count()
}

/// Cuts what the player made into stretches that are the same as something calculated.
pub fn stretches(life: &Life, played: &[Frame], calculated: &[Frame]) -> Vec<Stretch> {
    let mut found: Vec<Stretch> = Vec::new();
    let (mut from, mut moved) = (0, 0);
    let rest = |from: usize, moved: i64| -> &[Frame] {
        let at = from as i64 + moved;
        usize::try_from(at).ok().and_then(|at| calculated.get(at..)).unwrap_or_default()
    };
    while from < played.len() {
        let ahead = &played[from..];
        // Silence fits everywhere, so it says nothing about a move.
        let sounds = ahead.iter().take(SURE).any(|frame| *frame != SILENCE);
        let mut count = same_bits(ahead, rest(from, moved));
        if count < SURE.min(ahead.len()) && sounds {
            let near = (1..=FARTHEST).flat_map(|by| [moved - by, moved + by]);
            let other = near.map(|by| (same_bits(&ahead[..SURE.min(ahead.len())], rest(from, by)), by));
            if let Some((_, by)) = other.into_iter().find(|(count, _)| *count >= SURE) {
                moved = by;
                count = same_bits(ahead, rest(from, moved));
            }
        }
        let fits = count > 0;
        let count = if fits { count } else { LOOK.min(ahead.len()) };
        let seconds = life.at + from as f64 / f64::from(RATE);
        let moved_now = fits.then_some(moved);
        match found.last_mut() {
            Some(last) if last.moved == moved_now => last.count += count,
            _ => found.push(Stretch {
                from,
                count,
                moved: moved_now,
                after: life.steps.iter().rev().find(|step| step.at <= seconds).copied(),
            }),
        }
        from += count;
    }
    found
}

/// What a life in real time was, next to the calculated one.
#[derive(Debug, Clone)]
pub struct Compared {
    /// By how many frames every press counted earlier than with a thread that wakes up in time.
    pub earlier: i64,
    pub stretches: Vec<Stretch>,
    pub report: serde_json::Value,
}

impl Compared {
    /// Every bit is the same, and nothing is moved.
    pub fn is_same(&self) -> bool {
        self.stretches.iter().all(|stretch| stretch.moved == Some(0))
    }
}

impl Player {
    /// Plays a life in real time, and compares it.
    pub fn alike(&self, songs: &[Song], life: &Life) -> Result<Compared, String> {
        let report = self.play(songs, life, "clock")?;
        let mut played = vec![SILENCE; total(life) as usize];
        let read = Saved::open(&self.folder.join("sound.wav"))?.read(&mut played);
        played.truncate(read);
        let calculate = |late: Nanos| {
            let mut deck = Deck::new(life, Shelf::new(songs));
            let mut sound = vec![SILENCE; played.len().next_multiple_of(PIECE)];
            for (number, piece) in sound.chunks_mut(PIECE).enumerate() {
                deck.piece(moment((number * PIECE) as u64) + late, piece);
            }
            sound
        };
        let begins = |sound: &[Frame]| sound.iter().position(|frame| *frame != SILENCE).unwrap_or(0) as i64;
        let first = calculate(0);
        let earlier = begins(&first) - begins(&played);
        // A delay never grows, because no thread wakes up too early.
        let late = u64::try_from(earlier).unwrap_or(0);
        let calculated = if late == 0 { first } else { calculate(moment(late)) };
        Ok(Compared { earlier, stretches: stretches(life, &played, &calculated), report })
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

/// `sets same FOLDER [player=PROGRAM] [to=nowhere] [seed=1] [lives=10] [seconds=60]` plays lives with the real player, in which
/// everything happens, and compares them. With `minutes=`, and `trouble=` if you like, it plays the lives of such a plan.
/// With `to=clock` it plays them in real time, and says where the two part and how. `plant=1` moves one press of the
/// calculated deck by one frame, to show that this is found.
pub fn word(words: &[String]) -> Result<bool, String> {
    let folder = PathBuf::from(words.first().filter(|word| !word.contains('=')).ok_or("it needs a folder")?);
    let number = |name: &str, usual: f64| {
        value(words, name).map_or(Ok(usual), |text| text.parse().map_err(|_| format!("'{name}' needs a number")))
    };
    let player = Player { program: value(words, "player").map_or_else(built, PathBuf::from), folder };
    let first = number("seed", 1.0)? as u64;
    let lives: Vec<(String, Vec<Song>, Life)> = if value(words, "minutes").is_some() {
        let ours = ["player=", "to=", "plant="];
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
        if value(words, "to") == Some("clock") {
            let compared = player.alike(songs, life)?;
            right &= compared.is_same();
            println!("{} {name}: {} steps", if compared.is_same() { "yes" } else { "NO " }, life.steps.len());
            println!("{}", tell(life, &compared));
            continue;
        }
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

/// What came out of a comparison in real time, for a person.
fn tell(life: &Life, compared: &Compared) -> String {
    let report = &compared.report;
    let mut text = format!(
        "    Each press counts {} frames earlier than calculated. Late blocks {}, stood still {} ms, late presses {}.\n",
        compared.earlier, report["late"]["blocks"], report["late"]["stood_still_ms"], report["late"]["presses"]
    );
    for load in report["loads"].as_array().into_iter().flatten() {
        let _ = writeln!(
            text,
            "    A song was chosen at {} s, on the deck at {} s, and had its beats at {} s.",
            load["at"], load["on_deck_at"], load["beats_at"]
        );
    }
    let sum = |moved: fn(Option<i64>) -> bool| -> usize {
        compared.stretches.iter().filter(|stretch| moved(stretch.moved)).map(|stretch| stretch.count).sum()
    };
    let _ = writeln!(
        text,
        "    {} frames are the same, {} are the same but moved, {} are others.",
        sum(|moved| moved == Some(0)),
        sum(|moved| moved.is_some_and(|by| by != 0)),
        sum(|moved| moved.is_none())
    );
    for stretch in compared.stretches.iter().take(40).filter(|_| !compared.is_same()) {
        let how = match stretch.moved {
            Some(0) => "the same".to_string(),
            Some(by) => format!("the same, {by} frames later in the calculated one"),
            None => "something else".to_string(),
        };
        let after = stretch.after.map_or_else(String::new, |step| {
            let since = stretch.from as f64 - (step.at - life.at) * f64::from(RATE);
            format!(", {since:.0} frames after {:?} at {:.3} s", step.what, step.at - life.at)
        });
        let _ = writeln!(text, "    frame {}: {} frames are {how}{after}", stretch.from, stretch.count);
    }
    text.trim_end().into()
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

    #[test]
    fn a_press_that_was_moved_is_found() {
        let (_, life) = wild(1, 1, 60.0);
        let calculated: Vec<Frame> = (0..100_000).map(|i| [i as f32, 1.0]).collect();
        let mut played = calculated.clone();
        assert_eq!(stretches(&life, &played, &calculated).len(), 1);
        // From here on everything comes three frames earlier.
        played.drain(50_000..50_003);
        let found = stretches(&life, &played, &calculated);
        let moved: Vec<_> = found.iter().map(|one| (one.from, one.count, one.moved)).collect();
        assert_eq!(moved, [(0, 50_000, Some(0)), (50_000, 49_997, Some(3))]);
        played[70_000] = [0.5, 0.5];
        let found = stretches(&life, &played, &calculated);
        assert_eq!((found[1].count, found[2].from, found[2].moved), (20_000, 70_000, None));
    }
}
