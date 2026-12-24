//! cargo run -p board-tapes --bin uf2 PROGRAM board.uf2
use std::{env, fs, process::ExitCode};

fn main() -> ExitCode {
    let [from, to] = &env::args().skip(1).collect::<Vec<_>>()[..] else {
        eprintln!("uf2 PROGRAM FILE.uf2");
        return ExitCode::FAILURE;
    };
    let done = fs::read(from).map_err(|e| e.to_string()).and_then(|elf| {
        let file = board_tapes::uf2::uf2(&elf)?;
        fs::write(to, &file).map_err(|e| e.to_string())?;
        Ok(file.len())
    });
    match done {
        Ok(size) => println!("{to}: {} KB of program", (size / 512 - 1) / 4),
        Err(why) => {
            eprintln!("{from}: {why}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
