//! `sets table`: many sets in one table. It reads what `sets evening ... --table` has printed, so the sets may have been
//! played on many computers.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// All failures of one kind. Times are in milliseconds.
#[derive(Debug, Default)]
struct Kind {
    count: usize,
    lasts: Vec<f64>,
    said: Vec<f64>,
    back: Vec<f64>,
    gap: Vec<f64>,
    lost: f64,
    moved: f64,
    /// What the other player lost at most.
    other: Option<f64>,
}

/// What many sets have in common.
#[derive(Debug, Default)]
pub struct Table {
    right: usize,
    wrong: Vec<String>,
    kinds: BTreeMap<String, Kind>,
}

/// A number with its unit behind it, or a line when there is none.
fn number<'a>(words: &mut impl Iterator<Item = &'a str>) -> Option<Option<f64>> {
    match words.next()? {
        "-" => Some(None),
        text => {
            let number = text.parse().ok()?;
            words.next()?;
            Some(Some(number))
        }
    }
}

/// `Crash(Player(A))` is a crash of a player, whichever one it was.
fn kind(what: &str) -> String {
    let who = if what.contains("Mixer") {
        " of the mixer"
    } else if what.contains("(A)") || what.contains("(B)") {
        " of a player"
    } else {
        ""
    };
    format!("{}{who}", what.split('(').next().unwrap_or(what))
}

/// The one in the middle and the largest.
fn middle_and_most(all: &mut [f64]) -> String {
    all.sort_by(f64::total_cmp);
    match (all.get(all.len() / 2), all.last()) {
        (Some(middle), Some(most)) => format!("{middle:.0} / {most:.0}"),
        _ => "-".into(),
    }
}

impl Table {
    /// Adds everything that one file says. Lines that are something else are left out.
    pub fn read(&mut self, text: &str) {
        for line in text.lines() {
            if let Some(set) = line.strip_prefix("seed ") {
                if set.contains(": right") {
                    self.right += 1;
                } else {
                    self.wrong.push(line.into());
                }
            }
            self.failure(line);
        }
    }

    fn failure(&mut self, line: &str) -> Option<()> {
        let mut words = line.split_whitespace();
        // `1:02:03.456`
        words.next().filter(|when| when.split(':').count() == 3 && when.starts_with(|c: char| c.is_ascii_digit()))?;
        let lasts: f64 = words.next()?.parse().ok()?;
        let what = words.next()?;
        let [said, back, gap, lost, moved] =
            [number(&mut words)?, number(&mut words)?, number(&mut words)?, number(&mut words)?, number(&mut words)?];
        // Older sets didn't say it.
        let other = number(&mut words).flatten();
        let kind = self.kinds.entry(kind(what)).or_default();
        kind.other = other.map_or(kind.other, |other| Some(kind.other.unwrap_or(0.0).max(other)));
        kind.count += 1;
        kind.lasts.push(lasts * 1000.0);
        kind.said.extend(said);
        kind.back.extend(back);
        kind.gap.extend(gap);
        kind.lost += lost.unwrap_or(0.0);
        kind.moved = moved.map_or(kind.moved, |moved| kind.moved.max(moved.abs()));
        Some(())
    }

    pub fn is_right(&self) -> bool {
        self.wrong.is_empty() && self.right > 0
    }

    pub fn text(mut self) -> String {
        let mut text = format!("{} sets, {} of them wrong\n", self.right + self.wrong.len(), self.wrong.len());
        for line in &self.wrong {
            let _ = writeln!(text, "{line}");
        }
        let _ = writeln!(
            text,
            "In milliseconds: the one in the middle / the worst one. 'back' counts from the end of the failure.\n\
             {:22}{:>6}{:>16}{:>12}{:>12}{:>18}{:>16}{:>14}{:>18}",
            "failure",
            "times",
            "lasts",
            "said",
            "back",
            "room silent",
            "room lost, s",
            "delay moved",
            "other lost, most"
        );
        for (name, kind) in &mut self.kinds {
            let _ = writeln!(
                text,
                "{name:22}{:>6}{:>16}{:>12}{:>12}{:>18}{:>16.1}{:>14.1}{:>18}",
                kind.count,
                middle_and_most(&mut kind.lasts),
                middle_and_most(&mut kind.said),
                middle_and_most(&mut kind.back),
                middle_and_most(&mut kind.gap),
                kind.lost / 1000.0,
                kind.moved,
                kind.other.map_or("-".into(), |other| format!("{other:.0}"))
            );
        }
        text
    }
}

pub fn run(files: &[String]) -> Result<bool, String> {
    if files.is_empty() {
        return Err("sets table FILE...".into());
    }
    let mut table = Table::default();
    for file in files {
        table.read(&std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?);
    }
    let right = table.is_right();
    print!("{}", table.text());
    Ok(right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::judge::{Recovery, Verdict};
    use crate::plan::{Failure, What, Who};
    use mixer_core::Channel;

    /// What the judge prints can be read again, also where something is missing.
    #[test]
    fn it_reads_what_the_judge_prints() {
        let one = |c, said, gap| Recovery {
            failure: Failure { at: 3723.4, lasts: 2.5, what: What::Crash(Who::Player(c)), moment: "any".into() },
            said,
            back: Some(0.031),
            gap,
            lost: gap,
            delay: said.map(|_| -0.5),
            other: Some(0.004),
        };
        let failures =
            vec![one(Channel::A, Some(0.05), 2.6), one(Channel::B, None, 0.4), one(Channel::B, Some(0.07), 0.0)];
        let mut table = Table::default();
        table.read(&format!("seed 5: right, 9 times as fast\n{}", Verdict { checks: Vec::new(), failures }.table()));
        assert!(table.is_right());
        let kind = &table.kinds["Crash of a player"];
        assert_eq!((kind.count, kind.said.len(), kind.back.len(), kind.gap.len()), (3, 2, 3, 3));
        assert!((kind.lost - 3000.0).abs() < 1.0 && kind.moved == 0.5 && kind.other == Some(4.0), "{kind:?}");
        table.read("seed 6: WRONG, 9 times as fast");
        assert!(!table.is_right());
        assert!(table.text().starts_with("2 sets, 1 of them wrong"));
    }
}
