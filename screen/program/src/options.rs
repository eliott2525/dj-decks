//! Reads the command line. Each error says what to write instead.
use crate::turned::Turn;
use deck_controls::Button;
use deck_shelf::Place;
use std::{ffi::OsString, path::PathBuf};

pub const HELP: &str = "\
deck-screen: the screen of the DJ player, with the real engine behind it.

  deck-screen                    a window, or the panel when there is no desktop. Finds a stick by itself
  deck-screen --stick PATH       a stick, or a folder that our Mac app exported
  deck-screen --folder PATH      music that nobody prepared
  deck-screen --panel            fills the panel, without a desktop and without the drawn controls (Linux)
  deck-screen --robot            no screen and no sound card: reads orders, one a line, and answers each with a line of JSON
  deck-screen bench              times the drawing on this machine

Options
  --turn 0|90|180|270            with --panel: turns the picture clockwise. Without it, a quarter turn when the panel is
                                 higher than wide
  --display PATH                 with --panel: draws on this graphics card, such as /dev/dri/card1
  --feel FILE                    the numbers of the wheel and the tempo slider of the button board, see screen/SPEC.md
  --wait                         with --panel: without a screen, looks for one again each second, in place of ending
  --card NAME                    plays on the sound card with this in its name. 'auto' takes a USB card, or else another one,
                                 and never the sound of a screen (Linux). The panel does that without being told
  --clock steps|real             with --robot: time only passes in 'wait' and the same orders give the same answers (steps,
                                 the default), or the real time counts, and a pretend card asks for blocks of 5.3 ms
  --slow                         with --robot --clock steps: 'wait' doesn't wait for the stick
  --body                         with --robot: the picture has the drawn controls of the window too, and places count from its
                                 corner: the screen begins 64 steps down
  --scale NUMBER                 with --robot or bench: this many pixels for one step (1)
  --today DAYS                   with --robot: days since 1 January 1970, for when songs were added
  --fonts                        with --robot: also uses the fonts of this computer
  --songs NUMBER                 this many made-up songs, in place of a stick. Without it, the bench takes 5000

Keys
  Space Play    C Cue    I Loop in    O Loop out, Exit    4 and 8 loops    Left Right Jump    N M Push back, on
  Up Down the knob    Enter push it    B Browse    F Search    W Escape Waveform    Backspace Back
  K Key lock    Q Quantize    S Slip    - + Tempo, with Shift ten times as much    R Tempo 0
  Cmd-O or Ctrl-O, or a folder dropped on the window: another source of music. Ctrl-C ends it on the panel

Orders of the robot
  down NAME, up NAME, tap NAME   a button: BUTTONS
  turn STEPS [RATE]              the knob, with this many steps a second
  touch down|move|up X Y         a finger on the screen, in steps: 0 to 1280 and 0 to 720
  finger X Y                     down and up, 60 ms apart
  scroll X Y DOWN                two fingers on a trackpad, with --body
  tempo PERCENT                  the slider
  loop BEATS, jump BEATS         as a key of the two rows, wherever the screen is
  wait MS                        lets time pass, with pictures and sound
  stick PATH, folder PATH, pull  puts a source in, or takes it away
  card gone|there                the sound card is missing, or it's back
  other NUMBER BEAT BPM KEY playing|paused [master], other none
                                 what the other player does
  state                          what is on the screen and on the deck
  deck                           only what is on the deck. It doesn't wait for the drawing
  picture FILE                   writes the picture as a PNG
  board plug|unplug|hang|start   a pretended button board, with pretended hands. Its rules and its messages are the real ones
  board down|up|tap NAME         a button on it, or hand: a hand on top of the wheel
  board turn CLICKS [RATE]       its Browse knob, with this many clicks a second (25)
  board tempo PLACE              its slider, from 0 to 100
  board wheel SPEED [MS]         its wheel gets to this many turns a second, in so many milliseconds (0)
  board wheel off|on             the sensor of its wheel doesn't answer, or does
  tape FILE                      plays a recording of a button board, from board/recordings
  freeze MS                      the drawing stands still for this long, while everything else goes on
  quit                           the end of the input does it too
";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// A window, or the panel without a desktop.
    #[default]
    Any,
    Panel,
    Robot,
    Bench,
    Help,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub mode: Mode,
    pub place: Option<Place>,
    pub turn: Option<Turn>,
    pub display: Option<PathBuf>,
    /// The panel waits for a screen.
    pub wait: bool,
    pub card: Option<String>,
    /// The numbers of the wheel and the slider of the button board.
    pub feel: Option<PathBuf>,
    /// The robot lives on the real clock.
    pub real: bool,
    pub slow: bool,
    pub body: bool,
    pub scale: f32,
    pub today: Option<u32>,
    pub fonts: bool,
    /// Made-up songs in place of a source.
    pub songs: Option<usize>,
    /// Closes the window by itself after so many seconds, and writes its last picture. For the test on a Mac.
    pub close: Option<(f64, PathBuf)>,
    /// Buttons that the window taps by itself, for the same test.
    pub taps: Vec<Button>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            mode: Mode::Any,
            place: None,
            turn: None,
            display: None,
            wait: false,
            card: None,
            feel: None,
            real: false,
            slow: false,
            body: false,
            scale: 1.0,
            today: None,
            fonts: false,
            songs: None,
            close: None,
            taps: Vec::new(),
        }
    }
}

impl Options {
    pub fn read(args: impl IntoIterator<Item = OsString>) -> Result<Options, String> {
        let mut o = Options::default();
        let mut args = args.into_iter();
        // Only with these: the first option that asks for something else is a mistake.
        let mut only: Vec<(&str, &[Mode])> = Vec::new();
        while let Some(arg) = args.next() {
            let whole = arg.to_string_lossy().into_owned();
            // Both '--turn 90' and '--turn=90'.
            let (name, joined) = match whole.split_once('=') {
                Some((name, value)) if name.starts_with("--") => (name.to_owned(), Some(OsString::from(value))),
                _ => (whole.clone(), None),
            };
            let mut value = |what: &str| -> Result<OsString, String> {
                joined.clone().or_else(|| args.next()).ok_or_else(|| format!("write {what} after {name}"))
            };
            let text = |value: OsString| value.to_string_lossy().into_owned();
            match name.as_str() {
                "bench" => mode(&mut o, Mode::Bench)?,
                "--panel" => mode(&mut o, Mode::Panel)?,
                "--robot" => mode(&mut o, Mode::Robot)?,
                "--help" | "-h" | "help" => return Ok(Options { mode: Mode::Help, ..Options::default() }),
                "--stick" | "--folder" => {
                    let path = PathBuf::from(value("a path")?);
                    if o.place.is_some() {
                        return Err("there can be only one --stick or --folder".into());
                    }
                    o.place = Some(if name == "--stick" { Place::Stick(path) } else { Place::Folder(path) });
                }
                "--turn" => {
                    let turn = text(value("0, 90, 180 or 270")?);
                    o.turn = Some(Turn::from_degrees(&turn).ok_or("--turn can be 0, 90, 180 or 270")?);
                    only.push(("--turn", &[Mode::Panel, Mode::Any]));
                }
                "--display" => {
                    o.display = Some(PathBuf::from(value("a path")?));
                    only.push(("--display", &[Mode::Panel]));
                }
                "--wait" => {
                    o.wait = true;
                    only.push(("--wait", &[Mode::Panel]));
                }
                "--card" => {
                    o.card = Some(text(value("a part of the name of a sound card")?));
                    only.push(("--card", &[Mode::Panel, Mode::Any]));
                }
                "--feel" => {
                    o.feel = Some(PathBuf::from(value("a file")?));
                    only.push(("--feel", &[Mode::Panel, Mode::Any, Mode::Robot]));
                }
                "--clock" => {
                    o.real = match text(value("steps or real")?).as_str() {
                        "steps" => false,
                        "real" => true,
                        _ => return Err("--clock can be steps or real".into()),
                    };
                    only.push(("--clock", &[Mode::Robot]));
                }
                "--slow" => {
                    o.slow = true;
                    only.push(("--slow", &[Mode::Robot]));
                }
                "--body" => {
                    o.body = true;
                    only.push(("--body", &[Mode::Robot, Mode::Bench]));
                }
                "--fonts" => {
                    o.fonts = true;
                    only.push(("--fonts", &[Mode::Robot]));
                }
                "--scale" => {
                    let scale = text(value("a number")?);
                    let scale: Option<f32> = scale.parse().ok().filter(|scale| (0.1..=8.0).contains(scale));
                    o.scale = scale.ok_or("--scale can be 0.1 to 8")?;
                    only.push(("--scale", &[Mode::Robot, Mode::Bench]));
                }
                "--today" => {
                    let days = text(value("a number of days")?);
                    o.today = Some(days.parse().map_err(|_| "--today is a number of days, such as 20000")?);
                    only.push(("--today", &[Mode::Robot]));
                }
                "--songs" => {
                    let songs = text(value("a number")?);
                    let songs: Option<usize> = songs.parse().ok().filter(|songs| (1..=1_000_000).contains(songs));
                    o.songs = Some(songs.ok_or("--songs can be 1 to 1000000")?);
                }
                // These two are not in the help: they are for the test on a Mac.
                "--tap" => {
                    let names = text(value("the names of buttons, with commas")?);
                    let taps = names.split(',').map(Button::from_name).collect::<Option<Vec<Button>>>();
                    o.taps = taps.ok_or("--tap is one or more names of buttons, such as browse,knob,play")?;
                    only.push(("--tap", &[Mode::Any]));
                }
                "--close-after" => {
                    let seconds = text(value("seconds")?);
                    let seconds: Option<f64> = seconds.parse().ok().filter(|x| (0.0..=600.0).contains(x));
                    let picture = PathBuf::from(args.next().ok_or("write a file for the picture after the seconds")?);
                    o.close = Some((seconds.ok_or("--close-after can be 0 to 600")?, picture));
                }
                // A Mac adds this when it starts an app for the first time.
                _ if name.starts_with("-psn_") => {}
                _ => return Err(format!("'{whole}' means nothing here. 'deck-screen --help' says what does")),
            }
        }
        if o.songs.is_some() && o.place.is_some() {
            return Err("--songs takes the place of --stick and --folder".into());
        }
        match only.into_iter().find(|(_, modes)| !modes.contains(&o.mode)) {
            Some((name, modes)) if modes.contains(&Mode::Robot) && modes.contains(&Mode::Bench) => {
                Err(format!("{name} only works with --robot or bench"))
            }
            Some((name, modes)) => Err(match modes[0] {
                Mode::Robot => format!("{name} only works with --robot"),
                Mode::Panel if modes.len() == 1 => format!("{name} only works with --panel"),
                _ if modes.contains(&Mode::Robot) => format!("{name} doesn't work with bench"),
                _ => format!("{name} doesn't work with --robot or bench"),
            }),
            None => Ok(o),
        }
    }
}

fn mode(o: &mut Options, mode: Mode) -> Result<(), String> {
    if o.mode != Mode::Any {
        return Err("--panel, --robot and bench don't go together".into());
    }
    o.mode = mode;
    Ok(())
}

pub fn help() -> String {
    let names: Vec<&str> = deck_controls::Button::ALL.iter().map(|button| button.name()).collect();
    let lines: Vec<String> = names.chunks(9).map(|names| names.join(", ")).collect();
    HELP.replace("BUTTONS", &lines.join(&format!(",\n{:33}", "")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &str) -> Result<Options, String> {
        Options::read(args.split_whitespace().map(OsString::from))
    }

    #[test]
    fn it_reads_what_the_help_says() {
        assert_eq!(read(""), Ok(Options::default()));
        assert_eq!(read("--panel --turn=90").map(|o| (o.mode, o.turn)), Ok((Mode::Panel, Some(Turn::Quarter))));
        assert_eq!(read("--panel --wait").map(|o| (o.wait, o.card)), Ok((true, None)));
        let robot = read("--robot --clock real --stick /a --scale 2").expect("fine");
        assert!(robot.real && robot.scale == 2.0 && robot.place == Some(Place::Stick("/a".into())));
        assert_eq!(read("bench --songs 50000").map(|o| o.songs), Ok(Some(50_000)));
        assert_eq!(read("--robot --help").map(|o| o.mode), Ok(Mode::Help));
        assert!(help().contains("jump-ahead"));
    }

    #[test]
    fn a_mistake_says_what_to_write() {
        for (args, part) in [
            ("--turn 45 --panel", "0, 90, 180 or 270"),
            ("--robot --panel", "don't go together"),
            ("--wait", "only works with --panel"),
            ("--stick", "write a path"),
            ("--stick a --folder b", "only one"),
            ("--clock real", "only works with --robot"),
            ("--robot --card x", "doesn't work with"),
            ("--songs 0", "1 to 1000000"),
            ("song.flac", "--help"),
            ("--robot --scale NaN", "0.1 to 8"),
            ("--tap browse,nothing", "browse,knob,play"),
            ("--robot --tap play", "doesn't work with"),
            ("bench --feel a", "doesn't work with bench"),
            ("--feel", "write a file"),
        ] {
            let why = read(args).expect_err(args);
            assert!(why.contains(part), "{args}: {why}");
        }
    }
}
