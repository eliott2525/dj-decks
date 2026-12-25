use crate::{Check, Report};
use std::fmt::Write as _;

/// The worksheet: what to do, what the tool found, and what only a person can write down. Without a report, the place for
/// it stays empty.
pub fn sheet(results: &[(Check, Option<Report>)]) -> String {
    let mut out = String::from(TOP);
    for (n, (check, report)) in results.iter().enumerate() {
        let _ = writeln!(out, "\n## {}. {}\n", n + 1, check.title());
        let _ = writeln!(out, "**Do.** {}\n", check.todo());
        match report {
            Some(report) => {
                let _ = writeln!(out, "**The tool says,** from `{}.tape`:\n\n```text\n{report}```\n", check.name());
            }
            None => {
                let _ = writeln!(out, "**The tool says.** `wheel-check {}`\n", command(*check));
                for what in numbers(*check) {
                    let _ = writeln!(out, "- {what}: ________");
                }
                out.push('\n');
            }
        }
        out.push_str("**You write.**\n\n");
        for what in by_hand(*check) {
            let _ = writeln!(out, "- {what}: ________");
        }
    }
    out.push_str(END);
    out
}

fn command(check: Check) -> String {
    match check {
        Check::Look | Check::Rest => check.name().into(),
        Check::Turns(n) | Check::Back(n) | Check::Touch(n) | Check::Edge(n) | Check::Throw(n) => {
            format!("{} {n}", check.name())
        }
    }
}

/// What to copy from the report.
fn numbers(check: Check) -> &'static [&'static str] {
    match check {
        Check::Look => &[],
        Check::Rest => &["trembles by, in steps", "drift after a minute, in steps", "the least `still` that is enough"],
        Check::Turns(_) => &["counts up to the right, yes or no", "steps for one turn", "music for one turn, in s"],
        Check::Back(_) => &["off after the way there, in degrees", "off when it is back, in degrees"],
        Check::Touch(_) => &["touches that came", "shortest pause, in ms", "fastest gentle release"],
        Check::Edge(_) => &["touches that came, 0 is right", "music for all pushes, in ms"],
        Check::Throw(_) => &[
            "from 3 to 1.5 times the speed of a record, to the right, in s",
            "the same to the left, in s",
            "the slowest throw that you meant, also when it didn't count, to the right and to the left",
            "brakes evenly, yes or no",
        ],
    }
}

/// What no program can see.
fn by_hand(check: Check) -> &'static [&'static str] {
    match check {
        Check::Look => &[],
        Check::Rest => &[
            "the wheel stands on the table, or sits in the box",
            "drift after half an hour, with `wheel-check rest --for 1800`, in steps",
            "drift while loud music plays beside it, in steps",
        ],
        Check::Turns(_) => &["the tape is beside the mark by, in mm"],
        Check::Back(_) => &["the tape is beside the mark at the end by, in mm"],
        Check::Touch(_) => &[
            "touches that you made and that didn't come, with your whole hand",
            "the same with one finger",
            "the same with a dry and with a wet finger",
        ],
        Check::Edge(_) => &["the finger touched the metal top, yes or no"],
        Check::Throw(_) => &[
            "turns of the brake screw, counted out from the end",
            "the least weight that starts to turn the wheel, on a thread around its edge, in g",
            "the same weight on a CDJ, if there is one, in g",
            "a noise or a tight place",
        ],
    }
}

const TOP: &str = "# Worksheet for the wheel

One sheet for each setting of the brake. [The tool](README.md) measures, and you write down what it can't see. It never
says how the wheel should feel.

Date: ________  Wheel: ________  Program on the board: ________

Before you start: stick a strip of tape on the wheel, from the middle to the edge, and make a mark beside it on the box.
Close the player. When the tool asks for it, take your hands off the wheel, press Enter, and wait for `Go`.
";

const END: &str = "
## Your choice

Try it with music, in the player: `deck-screen --feel feel.txt`, with the file beside this sheet. The numbers below stand
in it, and nobody has measured them. Only your hand can say which are right.

- The brake: screw at ________. Too light, right, or too heavy: ________
- `turn`, seconds of music in one turn with the hand on top. A record has 1.8: ________
- `edge`, seconds of music in one turn at the edge. Now 0.09: ________
- `push`, how fast a release must be to count as a throw: ________ It counts from standing still, and also from the speed
  of the track. Beside a track that plays, a throw to the right needs 1 more. So `push` must lie above your fastest gentle
  release (4), below the slowest throw to the left that you meant (6), and 1 below the slowest one to the right.
- The touch comes early enough, yes or no: ________
";
