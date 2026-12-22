//! Prints what was found.

use crate::Player;
use deck_bench::measure::stretch::second::{Case, LINES, Observation, PARTS, Seen, Zone, score};

pub fn number(value: f64) -> String {
    match value.abs() {
        size if size.is_nan() => "none".into(),
        size if size >= 100.0 || size == 0.0 => format!("{value:.0}"),
        size if size >= 10.0 => format!("{value:.1}"),
        _ => format!("{value:.2}"),
    }
}

pub fn table(players: &[&dyn Player], results: &[Vec<Seen>]) {
    let head: String = players.iter().map(|p| format!("{:>13}", p.name())).collect();
    println!("{:44} {:7} {:>12}{head}", "", "tempo", "limit");
    for (part, (name, weight)) in PARTS.iter().enumerate() {
        println!("\n{name} ({weight}%)");
        for (i, line) in LINES.iter().enumerate().filter(|(_, line)| line.part == part) {
            for zone in Zone::ALL {
                let find = |seen: &Vec<Seen>| seen.iter().find(|s| s.line == i && s.zone == zone).copied();
                let numbers: Vec<Option<Seen>> = results.iter().map(find).collect();
                if numbers.iter().all(Option::is_none) {
                    continue;
                }
                let tempo = match zone {
                    Zone::Near => "to 8%",
                    Zone::Far => "to 16%",
                };
                // The tempo moves in one part, and the last one has no tempo.
                let tempo = if part != 6 && part + 1 < PARTS.len() { tempo } else { "" };
                let cell = |seen: &Option<Seen>| match seen {
                    Some(seen) => format!("{:>12}{}", number(seen.value), if seen.passes() { " " } else { "!" }),
                    None => format!("{:>12} ", "-"),
                };
                let cells: String = numbers.iter().map(cell).collect();
                println!("{:44} {tempo:7} {:>6} {:5}{cells}", line.name, line.limit, line.unit);
            }
        }
    }
    println!("\nScore: 0 when nothing is heard, 100 when all of it is as bad as it can get");
    let scores: Vec<_> = results.iter().map(|seen| score(seen)).collect();
    for (part, (name, weight)) in PARTS.iter().enumerate() {
        let cells: String = scores
            .iter()
            .map(|(parts, _)| parts[part].map_or(format!("{:>12} ", "-"), |fault| format!("{fault:>12.1} ")))
            .collect();
        println!("{name:44} {weight:>13}% {:4}{cells}", "");
    }
    let all: String = scores.iter().map(|(_, all)| format!("{all:>12.1} ")).collect();
    println!("{:63}{all}", "All together");
    let failed = |seen: &Vec<Seen>| seen.iter().filter(|seen| !seen.passes()).count();
    let all: String = results.iter().map(|seen| format!("{:>12} ", failed(seen))).collect();
    println!("{:63}{all}", format!("Limits broken, of {}", results.iter().map(Vec::len).max().unwrap_or(0)));

    let machines = || players.iter().zip(&scores).filter(|(p, _)| p.machine().is_some());
    if machines().count() > 1 {
        println!("\nBest machine of each part");
        for (part, (name, _)) in PARTS.iter().enumerate() {
            let mut order: Vec<(f64, &str)> =
                machines().filter_map(|(player, (parts, _))| Some((parts[part]?, player.name()))).collect();
            order.sort_by(|a, b| a.0.total_cmp(&b.0));
            // Less than 2 points is a matter of the seed.
            let best: Vec<&str> = order.iter().filter(|o| o.0 <= order[0].0 + 2.0).map(|o| o.1).collect();
            println!("{name:44} {}", best.join(", "));
        }
    }
}

/// Where a machine fails: for each line above its limit, the worst songs and what sounded there.
pub fn cases(name: &str, found: &[(Case, Observation)], seen: &[Seen]) {
    println!("Where {name} fails\n");
    for seen in seen.iter().filter(|seen| !seen.passes()) {
        let line = &LINES[seen.line];
        println!("{}: {} {} (limit {})", line.name, number(seen.value), line.unit, line.limit);
        let badness = |o: &Observation| if line.limit < 0.0 { o.value } else { o.value.abs() };
        let mut worst: Vec<_> = found.iter().filter(|(_, o)| o.line == seen.line && o.zone == seen.zone).collect();
        worst.sort_by(|(_, a), (_, b)| badness(b).total_cmp(&badness(a)));
        for (case, o) in worst.into_iter().take(8) {
            let tempo = case.percent.map_or("a tempo that moves".into(), |percent| format!("{percent:+}%"));
            let song = format!("{:?}, song {}, {tempo}, {} Hz", case.part, case.which, case.rate);
            println!("    {:>8}  {song}: {}", number(o.value), o.what);
        }
    }
    println!();
}
