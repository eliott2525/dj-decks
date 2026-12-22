//! Prints what was found.

use crate::Player;
use crate::lines::{GROUPS, LINES, Line, find};
use crate::tasks::Found;

/// The tempos that DJs use, and the rest. The first ones count three times as much in the overall view.
const ZONES: [(&str, f64); 3] = [("to 8%", 3.0), ("16%", 1.0), ("", 3.0)];

fn zone(found: &Found) -> usize {
    match found.percent {
        Some(percent) if percent.abs() <= 8.0 => 0,
        Some(_) => 1,
        None => 2,
    }
}

/// The worst number of a player on a line.
fn worst(line: &Line, zone_wanted: usize, player: &Player, found: &[Found]) -> Option<f64> {
    found
        .iter()
        .filter(|f| f.line == line.name && f.player == player.name && zone(f) == zone_wanted)
        .map(|f| f.value)
        .max_by(|a, b| line.badness(*a).total_cmp(&line.badness(*b)))
}

fn number(value: f64) -> String {
    if value.is_nan() {
        "none".into()
    } else if value.is_infinite() {
        "endless".into()
    } else if value.abs() >= 100.0 || value == value.round() {
        format!("{value:.0}")
    } else if value.abs() >= 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    }
}

/// The names of the best candidates. Numbers that nobody can tell apart are equal.
fn winners(line: &Line, players: &[Player], numbers: &[Option<f64>]) -> Vec<&'static str> {
    let compared: Vec<(&'static str, f64)> = players
        .iter()
        .zip(numbers)
        .filter(|(player, _)| player.candidate)
        .filter_map(|(player, number)| Some((player.name, line.badness((*number)?).max(line.fine))))
        .collect();
    let best = compared.iter().map(|(_, number)| *number).fold(f64::INFINITY, f64::min);
    compared.iter().filter(|(_, number)| *number <= best + line.same).map(|(name, _)| *name).collect()
}

/// Every number, for a closer look.
pub fn everything(players: &[Player], found: &[Found]) {
    for line in LINES {
        for player in players {
            for f in found.iter().filter(|f| f.line == line.name && f.player == player.name) {
                let percent = f.percent.map_or(String::new(), |percent| format!("{percent:+}%"));
                println!(
                    "{:36} {:12} {percent:>6} {:>6} {:>8} {:3} {}",
                    line.name,
                    player.name,
                    f.rate,
                    number(f.value),
                    line.unit,
                    f.piece
                );
            }
        }
    }
    println!();
}

/// Two questions that one number for all tempos and sounds can't answer.
pub fn closer(players: &[Player], found: &[Found]) {
    let mut percents: Vec<f64> = found.iter().filter_map(|f| f.percent).collect();
    percents.sort_by(f64::total_cmp);
    percents.dedup();
    println!("Tempo by tempo (the worst of both rates)\n");
    for name in [
        "noise: louder by",
        "full mix: louder by",
        "full mix: highs louder by",
        "kick: heard 1 to 5 ms before it",
        "kick: heard 5 to 20 ms before it",
        "kick: heard 20 to 40 ms before it",
    ] {
        let columns: Vec<String> = percents.iter().map(|percent| format!("{percent:+}%")).collect();
        let cell = |player: &Player, i: usize| {
            pick(name, player, found, |f| f.percent.is_some_and(|percent| percent == percents[i]))
        };
        rows(name, &columns, players, cell);
    }
    println!("Held sounds, one by one (the worst up to 8%)\n");
    let mut pieces: Vec<&str> = Vec::new();
    for f in found.iter().filter(|f| !f.piece.is_empty()) {
        if !pieces.contains(&f.piece) {
            pieces.push(f.piece);
        }
    }
    pieces.sort_unstable();
    for name in ["held sounds: level moves by", "held sounds: added between notes", "held sounds: roughness"] {
        let columns: Vec<String> = pieces.iter().map(|piece| piece.to_string()).collect();
        let cell = |player: &Player, i: usize| pick(name, player, found, |f| f.piece == pieces[i] && zone(f) == 0);
        rows(name, &columns, players, cell);
    }
}

/// The worst number on a line among those that fit.
fn pick(name: &str, player: &Player, found: &[Found], fits: impl Fn(&Found) -> bool) -> Option<f64> {
    let line = find(name);
    let all = found.iter().filter(|f| f.line == name && f.player == player.name && fits(f)).map(|f| f.value);
    all.max_by(|a, b| line.badness(*a).total_cmp(&line.badness(*b)))
}

fn rows(name: &str, columns: &[String], players: &[Player], cell: impl Fn(&Player, usize) -> Option<f64>) {
    print!("{:36}", format!("{name}, {}", find(name).unit));
    columns.iter().for_each(|column| print!(" {column:>8}"));
    println!();
    for player in players {
        let numbers: Vec<Option<f64>> = (0..columns.len()).map(|i| cell(player, i)).collect();
        if numbers.iter().any(Option::is_some) {
            print!("    {:32}", player.name);
            numbers.iter().for_each(|value| print!(" {:>8}", value.map_or("-".into(), number)));
            println!();
        }
    }
    println!();
}

pub fn print(players: &[Player], found: &[Found]) {
    let candidates = players.iter().filter(|p| p.candidate).count();
    println!(
        "Each number is the worst one found. `!` misses the target. The winner is chosen among the candidates only:"
    );
    println!("`simple`, `no key lock` and `perfect` show what the numbers mean.\n");
    print!("{:36} {:6} {:6}", "", "tempo", "unit");
    for player in players {
        print!(" {:>11}", player.name);
    }
    println!("  winner");
    let mut wins = vec![0; players.len()];
    // For each group and player: the sum of the faults, and of their weights.
    let mut faults = vec![[(0.0, 0.0); GROUPS.len()]; players.len()];
    let mut missed: Vec<Vec<String>> = vec![Vec::new(); players.len()];
    for (group, (title, _)) in GROUPS.iter().enumerate() {
        println!("\n{title}");
        for line in LINES.iter().filter(|line| line.group == group) {
            for (zone, (label, weight)) in ZONES.iter().enumerate() {
                let numbers: Vec<Option<f64>> = players.iter().map(|p| worst(line, zone, p, found)).collect();
                if numbers.iter().all(Option::is_none) {
                    continue;
                }
                print!("{:36} {label:6} {:6}", line.name, line.unit);
                for (i, value) in numbers.iter().enumerate() {
                    let text = value.map_or("-".into(), |value| {
                        let over = line.badness(value) > line.target;
                        if over {
                            missed[i].push(format!("{} {label}", line.name).trim().to_string());
                        }
                        format!("{}{}", number(value), if over { "!" } else { "" })
                    });
                    print!(" {text:>11}");
                    if let Some(value) = value {
                        let (sum, weights) = &mut faults[i][group];
                        *sum += weight * line.counts * line.fault(*value);
                        *weights += weight * line.counts;
                    }
                }
                let best = winners(line, players, &numbers);
                if candidates > 1 && best.len() == candidates {
                    println!("  equal");
                } else {
                    println!("  {}", best.join(", "));
                    for (i, player) in players.iter().enumerate() {
                        wins[i] += usize::from(best.contains(&player.name));
                    }
                }
            }
        }
    }
    overall(players, &faults, &wins, &missed);
}

fn overall(players: &[Player], faults: &[[(f64, f64); GROUPS.len()]], wins: &[usize], missed: &[Vec<String>]) {
    println!("\nOverall: how much goes wrong, from 0 (nobody hears it) to 100 (anybody hears it, everywhere)\n");
    print!("{:28} {:>6}", "", "counts");
    for player in players {
        print!(" {:>11}", player.name);
    }
    println!();
    let share = |(sum, weights): (f64, f64)| if weights > 0.0 { Some(100.0 * sum / weights) } else { None };
    let mut totals = vec![(0.0, 0.0); players.len()];
    for (group, (title, counts)) in GROUPS.iter().enumerate() {
        print!("{title:28} {counts:>5}%");
        for (i, faults) in faults.iter().enumerate() {
            let value = share(faults[group]);
            print!(" {:>11}", value.map_or("-".into(), |v| format!("{v:.0}")));
            if let Some(value) = value {
                totals[i].0 += counts * value / 100.0;
                totals[i].1 += counts;
            }
        }
        println!();
    }
    print!("{:35}", "All together");
    for total in &totals {
        print!(" {:>11}", share(*total).map_or("-".into(), |v| format!("{v:.1}")));
    }
    print!("\n{:35}", "Lines won");
    for (player, wins) in players.iter().zip(wins) {
        print!(" {:>11}", if player.candidate { wins.to_string() } else { "-".into() });
    }
    print!("\n{:35}", "Targets missed");
    for missed in missed {
        print!(" {:>11}", missed.len());
    }
    println!("\n");
    let mut order: Vec<(f64, usize)> = (0..players.len())
        .filter(|&i| players[i].candidate)
        .filter_map(|i| share(totals[i]).map(|total| (total, i)))
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (place, (total, i)) in order.iter().enumerate() {
        let missed = &missed[*i];
        let targets =
            if missed.is_empty() { "all targets reached".into() } else { format!("misses {}", missed.join("; ")) };
        println!("{}. {} ({total:.1}): {targets}", place + 1, players[*i].name);
    }
    if let [(first, _), (second, _), ..] = order[..]
        && second - first < 2.0
    {
        println!("The first two are too close for these numbers. Let the blind test decide (--clips FOLDER).");
    }
}
