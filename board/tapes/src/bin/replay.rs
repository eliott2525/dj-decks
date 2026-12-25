//! Plays a tape and says what the player must do:
//!   cargo run -p board-tapes --bin replay recordings/nine-unseen.tape
use std::{env, fs, process::ExitCode};

use board_message::{News, Reader};
use board_tapes::{Tape, play, story};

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
        let mut reader = Reader::new();
        play(&tape.lines, &mut reader, &mut |at, news| {
            let late = match news {
                News::Down { at: made, .. } | News::Up { at: made, .. } if at - made >= 5_000 => {
                    format!("   (made {:.0} ms earlier)", (at - made) as f64 / 1000.0)
                }
                _ => String::new(),
            };
            println!("{:>8.1} ms   {}{late}", at as f64 / 1000.0, story(&news));
        });
        let counts = reader.counts();
        println!(
            "\n{} messages, {} lost. {} changes done, {} of them from a later message. Overruns: {}. Board gone: {}.",
            counts.messages, counts.messages_lost, counts.changes, counts.recovered, counts.missed, counts.gone
        );
    }
    ExitCode::SUCCESS
}
