//! The panel with a graphics card, a touch panel and a keyboard that exist only in the kernel. It needs `vkms`, `uinput` and
//! root, so it only runs when it is asked to, on a machine where nobody types: `.github/workflows/screen.yml` does it.
#![cfg(target_os = "linux")]

use deck_screen::turned::{Fit, Turn};
use evdev::{
    AbsInfo, AbsoluteAxisCode as Axis, AttributeSet, EventType, InputEvent, KeyCode as Code, PropType, UinputAbsSetup,
    uinput::VirtualDevice,
};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
    process::{Command, Stdio},
    thread::sleep,
    time::Duration,
};

const WIDE: i32 = 1024;
const HIGH: i32 = 768;

fn keyboard() -> VirtualDevice {
    let keys: AttributeSet<Code> = [Code::KEY_SPACE, Code::KEY_ENTER, Code::KEY_B, Code::KEY_4].into_iter().collect();
    VirtualDevice::builder().unwrap().name("test keyboard").with_keys(&keys).unwrap().build().unwrap()
}

fn panel() -> VirtualDevice {
    let axis = |axis, high| UinputAbsSetup::new(axis, AbsInfo::new(0, 0, high, 0, 0, 0));
    let touch: AttributeSet<Code> = [Code::BTN_TOUCH].into_iter().collect();
    let direct: AttributeSet<PropType> = [PropType::DIRECT].into_iter().collect();
    let builder = VirtualDevice::builder().unwrap().name("test panel").with_keys(&touch).unwrap();
    let builder = builder.with_properties(&direct).unwrap();
    [
        (Axis::ABS_MT_SLOT, 9),
        (Axis::ABS_MT_TRACKING_ID, 65535),
        (Axis::ABS_MT_POSITION_X, WIDE - 1),
        (Axis::ABS_MT_POSITION_Y, HIGH - 1),
    ]
    .into_iter()
    .fold(builder, |builder, (code, high)| builder.with_absolute_axis(&axis(code, high)).unwrap())
    .build()
    .unwrap()
}

fn tap(keyboard: &mut VirtualDevice, key: Code) {
    for value in [1, 0] {
        keyboard.emit(&[InputEvent::new(EventType::KEY.0, key.0, value)]).unwrap();
        sleep(Duration::from_millis(80));
    }
    sleep(Duration::from_millis(500));
}

/// Where this place of the picture is on the panel, from 0 to 1. `first` is what the program said about the panel.
fn on_the_panel(first: &str, turn: &str, x: f32, y: f32) -> (f64, f64) {
    let numbers: Vec<usize> = first.split([' ', ',']).filter_map(|word| word.parse().ok()).collect();
    let (wide, high) = (numbers[0], numbers[1]);
    let fit = Fit::new((wide, high), (1280.0, 720.0), Turn::from_degrees(turn).unwrap()).unwrap();
    let off = |(px, py): (usize, usize)| {
        let at = fit.steps(px as f64, py as f64);
        (at.0 - x).hypot(at.1 - y)
    };
    let all = (0..wide).step_by(4).flat_map(|px| (0..high).step_by(4).map(move |py| (px, py)));
    let (px, py) = all.min_by(|a, b| off(*a).total_cmp(&off(*b))).unwrap();
    (px as f64 / wide as f64, py as f64 / high as f64)
}

/// A finger at this place of the panel, from 0 to 1.
fn finger(panel: &mut VirtualDevice, x: f64, y: f64) {
    let say = |axis: Axis, value| InputEvent::new(EventType::ABSOLUTE.0, axis.0, value);
    let (x, y) = ((x * f64::from(WIDE)) as i32, (y * f64::from(HIGH)) as i32);
    let down = [
        say(Axis::ABS_MT_TRACKING_ID, 7),
        say(Axis::ABS_MT_POSITION_X, x),
        say(Axis::ABS_MT_POSITION_Y, y),
        InputEvent::new(EventType::KEY.0, Code::BTN_TOUCH.0, 1),
    ];
    panel.emit(&down).unwrap();
    sleep(Duration::from_millis(80));
    panel.emit(&[say(Axis::ABS_MT_TRACKING_ID, -1), InputEvent::new(EventType::KEY.0, Code::BTN_TOUCH.0, 0)]).unwrap();
    sleep(Duration::from_millis(500));
}

/// The threads of this program that read the button board. Two would give each press to the deck twice.
fn readers_of_the_board(program: u32) -> usize {
    let threads = std::fs::read_dir(format!("/proc/{program}/task")).unwrap().flatten();
    let names = threads.filter_map(|one| std::fs::read_to_string(one.path().join("comm")).ok());
    names.filter(|name| name.trim() == "buttons").count()
}

#[test]
#[ignore]
fn it_draws_and_hears_the_touch_and_the_keys() {
    let card = std::env::var("DECK_SCREEN_PANEL").expect("DECK_SCREEN_PANEL says which graphics card");
    let shots = std::env::var("SHOTS").unwrap_or_else(|_| ".".into());
    for (turn, name) in [("0", "panel.png"), ("90", "panel-turned.png")] {
        let (mut keyboard, mut panel) = (keyboard(), panel());
        let picture = Path::new(&shots).join(name);
        let mut program = Command::new(env!("CARGO_BIN_EXE_deck-screen"));
        program.args(["--panel", "--display", &card, "--turn", turn, "--songs", "500", "--close-after", "9"]);
        let mut program = program.arg(&picture).stdout(Stdio::piped()).spawn().unwrap();
        let mut said = BufReader::new(program.stdout.take().unwrap());
        let mut first = String::new();
        said.read_line(&mut first).unwrap();
        println!("{first}");
        sleep(Duration::from_millis(3000));
        // The list, its first song, and Play.
        tap(&mut keyboard, Code::KEY_B);
        tap(&mut keyboard, Code::KEY_ENTER);
        tap(&mut keyboard, Code::KEY_SPACE);
        // A touch on the track at the top opens the details (W12).
        let (x, y) = on_the_panel(&first, turn, 500.0, 45.0);
        finger(&mut panel, x, y);
        assert_eq!(readers_of_the_board(program.id()), 1);
        let mut rest = String::new();
        said.read_to_string(&mut rest).unwrap();
        println!("{rest}");
        let status = program.wait().unwrap();
        assert!(status.success(), "{status:?}");
        let told: Value = serde_json::from_str(rest.lines().last().unwrap()).unwrap();
        assert_eq!(told["deck"]["state"], "playing", "the keys work");
        assert_eq!(told["open"], "details", "the touch works");
        // It draws 60 a second at most, and this one shares a machine.
        assert!(told["pictures"].as_u64().unwrap() > 100, "{}", told["pictures"]);
        assert_eq!(told["panics"], 0);
        assert!(picture.is_file());
    }
}
