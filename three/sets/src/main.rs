//! Each word is a program of its own. `three/README.md` says what they show.

use deck_sets::plan;
use std::process::ExitCode;

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let (word, rest) = words.split_first().map_or(("", &[][..]), |(word, rest)| (word.as_str(), rest));
    let done = match word {
        "plan" => show_plan(rest),
        _ => Err("sets plan [seed=7] [minutes=120] [trouble=random:6] [json]".into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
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
        ["json"] => plan.json()?.to_string() + "\n",
        _ => return Err(format!("'plan' doesn't know '{}'", others.join(" "))),
    };
    // Whoever reads only the beginning closes the pipe early.
    let _ = std::io::stdout().write_all(text.as_bytes());
    Ok(())
}
