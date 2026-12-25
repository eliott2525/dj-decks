//! Each word is a program of its own. `three/README.md` says what they show.

use deck_sets::{evening, plan, replay, same, stick};
use std::process::ExitCode;

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let (word, rest) = words.split_first().map_or(("", &[][..]), |(word, rest)| (word.as_str(), rest));
    let done = match word {
        "plan" => show_plan(rest).map(|()| true),
        "stick" => stick::word(rest).map(|()| true),
        "same" => same::word(rest),
        "replay" => replay::word(rest),
        "evening" => evening::word::run(rest),
        "table" => evening::table::run(rest),
        _ => Err(format!(
            "sets plan [seed=7] [minutes=120] [trouble=random:6] [json]\n\
             sets stick [seed=7] [minutes=120] [trouble=random:6] FOLDER-A FOLDER-B\n\
             sets same FOLDER [player=PROGRAM] [to=nowhere] [seed=1] [lives=10] [seconds=60]\n\n\
             {}\n\n{}",
            evening::word::HELP,
            replay::HELP
        )),
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        // What it looked at isn't right.
        Ok(false) => ExitCode::from(1),
        Err(why) => {
            eprintln!("{why}");
            ExitCode::from(2)
        }
    }
}

/// The diary of a plan for a person, or all of it with `json`.
fn show_plan(words: &[String]) -> Result<(), String> {
    use std::io::Write;
    let (plan, others) = plan::read(words)?;
    let text = match others.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => plan.text(),
        ["json"] => {
            let mut value = plan.json()?;
            // With them, whoever has only the plan can make it again.
            value["words"] = words.iter().filter(|word| *word != "json").cloned().collect();
            value.to_string() + "\n"
        }
        _ => return Err(format!("'plan' doesn't know '{}'", others.join(" "))),
    };
    // Whoever reads only the beginning closes the pipe early.
    let _ = std::io::stdout().write_all(text.as_bytes());
    Ok(())
}
