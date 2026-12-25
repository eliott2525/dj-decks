//! `deck-screen`: reads the command line and starts the window, the panel, the robot or the bench.
use deck_screen::{
    bench,
    options::{Mode, Options, help},
    robot::Robot,
    window,
};
use std::process::ExitCode;

fn main() -> ExitCode {
    deck_shelf::give_songs_back();
    let result = Options::read(std::env::args_os().skip(1)).and_then(|options| match options.mode {
        Mode::Help => {
            print!("{}", help());
            Ok(())
        }
        Mode::Bench => bench::run(&options),
        Mode::Robot => {
            let mut robot = Robot::new(&options)?;
            robot.run(std::io::stdin().lock(), std::io::stdout().lock()).map_err(|err| format!("no more orders: {err}"))
        }
        Mode::Any if window::has_desktop() => window::run(options),
        Mode::Any | Mode::Panel => panel(&options),
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("deck-screen: {why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(target_os = "linux")]
fn panel(options: &Options) -> Result<(), String> {
    deck_screen::panel::run(options)
}

#[cfg(not(target_os = "linux"))]
fn panel(_: &Options) -> Result<(), String> {
    Err("--panel only works on Linux".into())
}
