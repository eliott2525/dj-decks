//! Plays a tape and says what the player must do, or the mixer if the tape is from its board:
//!   cargo run -p board-tapes --bin replay recordings/nine-unseen.tape
use std::{env, fs, process::ExitCode};

use board_tapes::Tape;

fn main() -> ExitCode {
    let files: Vec<String> = env::args().skip(1).collect();
    if files.is_empty() {
        eprintln!("replay FILE.tape ...");
        return ExitCode::FAILURE;
    }
    for file in files {
        let tape = fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|text| Tape::read(&text));
        let tape = match tape {
            Ok(tape) => tape,
            Err(why) => {
                eprintln!("{file}: {why}");
                return ExitCode::FAILURE;
            }
        };
        let hands = if tape.simulated { "SIMULATED hands, no real board" } else { "a real board" };
        println!("\n{}\n{}\n[{hands}]\n", tape.title, tape.about);
        let (all, counts) = tape.tell();
        for told in all {
            let late = match told.made {
                Some(made) if told.at - made >= 5_000 => {
                    format!("   (made {:.0} ms earlier)", (told.at - made) as f64 / 1000.0)
                }
                _ => String::new(),
            };
            println!("{:>8.1} ms   {}{late}", told.at as f64 / 1000.0, told.story);
        }
        println!(
            "\n{} messages, {} lost. {} changes done, {} of them from a later message. Overruns: {}. Board gone: {}.",
            counts.messages, counts.messages_lost, counts.changes, counts.recovered, counts.missed, counts.gone
        );
    }
    ExitCode::SUCCESS
}
