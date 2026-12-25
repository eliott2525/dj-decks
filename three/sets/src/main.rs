//! Each word is a program of its own. `three/README.md` says what they show.

use deck_sets::{evening, plan, replay, same, stick};
use std::process::ExitCode;

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let (word, rest) = words.split_first().map_or(("", &[][..]), |(word, rest)| (word.as_str(), rest));
    let done = match word {
        "plan" => show_plan(rest).map(|()| Some(true)),
        "stick" => stick::word(rest).map(|()| Some(true)),
        "same" => same::word(rest).map(Some),
        "replay" => replay::word(rest),
        "evening" => evening::word::run(rest).map(Some),
        "table" => evening::table::run(rest).map(Some),
        _ => Err(format!(
            "sets plan [seed=7] [minutes=120] [trouble=random:6] [json]\n\
             sets plan [seed=1] [minutes=120] [trouble=worst] count=100\n\
             sets stick [seed=7] [minutes=120] [trouble=random:6] FOLDER-A FOLDER-B\n\
             sets same FOLDER [player=PROGRAM] [seed=1] [lives=10] [seconds=60]\n\n\
             {}\n\n{}",
            evening::word::HELP,
            replay::HELP
        )),
    };
    match done {
        Ok(Some(true)) => ExitCode::SUCCESS,
        // What it looked at isn't right.
        Ok(Some(false)) => ExitCode::from(1),
        // Nothing is wrong, but nobody can say it of everything. `set.py` ends with the same number then.
        Ok(None) => ExitCode::from(3),
        Err(why) => {
            eprintln!("{why}");
            ExitCode::from(2)
        }
    }
}

/// The diary of a plan for a person, or all of it with `json`. With `count`, how often each thing fails at each moment in so
/// many plans.
fn show_plan(words: &[String]) -> Result<(), String> {
    use std::io::Write;
    let (seed, minutes, trouble, others) = plan::choose(words)?;
    let plan = |seed| plan::Plan::make(seed, minutes, trouble);
    let text = match others.iter().map(|word| word.split_once('=').unwrap_or((word, ""))).collect::<Vec<_>>()[..] {
        [] => plan(seed).text(),
        [("json", "")] => {
            let mut value = plan(seed).json()?;
            // With them, whoever has only the plan can make it again.
            value["words"] = words.iter().filter(|word| *word != "json").cloned().collect();
            value.to_string() + "\n"
        }
        [("count", many)] => {
            let many = many.parse().map_err(|_| "'count' needs a number, such as 'count=100'")?;
            plan::count::count(many, |number| plan(seed + number)).text()
        }
        _ => return Err(format!("'plan' doesn't know '{}'", others.join(" "))),
    };
    // Whoever reads only the beginning closes the pipe early.
    let _ = std::io::stdout().write_all(text.as_bytes());
    Ok(())
}
