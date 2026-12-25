//! `sets evening`: plays sets in calculated time and prints what the judge says.

use super::chaos::{self, How};
use super::{Hum, Night, Sound, play};
use crate::RATE;
use crate::deck::{Deck, Shelf};
use crate::faults::Fault;
use crate::plan::{Life, Plan, Trouble, What, Who};
use mixer_core::{Channel, Frame};
use mixer_live::Nanos;
use std::sync::Arc;
use std::time::Instant;

pub const HELP: &str = "\
sets table FILE...
  Puts together what 'sets evening ... --table' has printed for many sets: how long each kind of failure was heard.

sets evening [seed=1] [minutes=5] [trouble=worst] [often=60] [only=freeze:mixer] [fault=N] [sets=1] [--table] [--quick]
  Plays sets in which the hands and the failures do anything at any moment, with a calculated noise in place of music.
  With trouble=none, random:6, worst, crash:a and so on, it is the set of a DJ, with songs and with the real players.
  often=N is failures an hour, and 0 none. only=KIND breaks one thing again and again. fault=N plants one mistake, and
  fault=list names them. --table prints each failure. --quick uses four processors for one set.";

/// The words of a failure, such as `crash:A` or `card`.
fn what(text: &str) -> Option<What> {
    let (kind, who) = text.split_once(':').unwrap_or((text, ""));
    let channel = match who {
        "A" => Some(Channel::A),
        "B" => Some(Channel::B),
        _ => None,
    };
    let program = if who == "mixer" { Some(Who::Mixer) } else { channel.map(Who::Player) };
    match kind {
        "crash" => program.map(What::Crash),
        "freeze" => program.map(What::Freeze),
        "cable" => channel.map(What::Cable),
        "card" => Some(What::Card),
        "stalls" => Some(What::CardStalls),
        "hands" => Some(What::Hands),
        "busy" => Some(What::Busy),
        _ => None,
    }
}

/// One set of chaos.
pub fn one(seed: u64, seconds: f64, how: How, fault: Option<Fault>, quick: bool) -> Night {
    let plan = chaos::plan(seed, seconds, how);
    let sound = |name: u64| move |life: &Life| Hum::new(seed ^ name ^ life.at.to_bits(), 0.95);
    play(&plan, seed, fault, quick, [sound(1), sound(2 << 32)])
}

/// A deck whose stick is out at some times.
struct Player {
    deck: Deck,
    /// When the program started, and when the stick is out, in seconds of the set.
    at: f64,
    out: Vec<(f64, f64)>,
}

impl Sound for Player {
    fn piece(&mut self, now: Nanos, out: &mut [Frame]) {
        let set = self.at + now as f64 / 1e9;
        self.deck.stick_is_out(self.out.iter().any(|(from, to)| (*from..*to).contains(&set)));
        self.deck.piece(now, out);
    }
}

/// The set of a DJ, with the engine of the players.
pub fn dj(plan: &Plan, fault: Option<Fault>, quick: bool) -> Night {
    let shelf = Shelf::new(&plan.songs);
    let player = |c: Channel| {
        let shelf = Arc::clone(&shelf);
        let out = plan.failures.iter().filter(|failure| failure.what == What::Stick(c));
        let out: Vec<_> = out.map(|failure| (failure.at, failure.at + failure.lasts)).collect();
        move |life: &Life| Player { deck: Deck::new(life, Arc::clone(&shelf)), at: life.at, out: out.clone() }
    };
    play(plan, plan.seed, fault, quick, [player(Channel::A), player(Channel::B)])
}

pub fn run(args: &[String]) -> Result<bool, String> {
    let (mut seed, mut minutes, mut how, mut fault) = (1, 5.0, How::Often(60.0), None);
    let (mut sets, mut table, mut trouble) = (1, false, None);
    let mut quick = false;
    for arg in args {
        let bad = || format!("'{arg}' can't be understood\n\n{HELP}");
        match arg.split_once('=') {
            Some(("seed", text)) => seed = text.parse::<u64>().map_err(|_| bad())?,
            Some(("minutes", text)) => minutes = text.parse::<f64>().map_err(|_| bad())?,
            Some(("sets", text)) => sets = text.parse::<u64>().map_err(|_| bad())?,
            Some(("often", text)) => {
                let often = text.parse::<f64>().map_err(|_| bad())?;
                how = if often > 0.0 { How::Often(often) } else { How::Calm };
            }
            Some(("trouble", text)) => trouble = Some(text.parse::<Trouble>()?),
            Some(("only", text)) => how = How::Only(what(text).ok_or_else(bad)?),
            Some(("fault", "list")) => {
                for (i, (name, ..)) in Fault::ALL.iter().enumerate() {
                    println!("{i:3} {name}");
                }
                return Ok(true);
            }
            Some(("fault", text)) => {
                let place = text.parse::<usize>().map_err(|_| bad())?;
                fault = Some(Fault::ALL.get(place).ok_or_else(bad)?.1);
            }
            None if arg == "--table" => table = true,
            None if arg == "--quick" => quick = true,
            _ => return Err(bad()),
        }
    }
    let mut right = true;
    for seed in seed..seed + sets {
        let begun = Instant::now();
        let night = match trouble {
            Some(trouble) => dj(&Plan::make(seed, minutes, trouble), fault, quick),
            None => one(seed, minutes * 60.0, how, fault, quick),
        };
        let took = begun.elapsed().as_secs_f64();
        let is_right = night.verdict.is_right();
        right &= is_right;
        println!(
            "seed {seed}: {}, {:.0} times as fast as it plays",
            if is_right { "right" } else { "WRONG" },
            minutes * 60.0 / took
        );
        if sets == 1 || !is_right {
            print!("{}", night.verdict);
            println!("{:?}, at {RATE} frames per second", night.counts);
        }
        if table {
            print!("{}", night.verdict.table());
        }
    }
    Ok(right)
}
