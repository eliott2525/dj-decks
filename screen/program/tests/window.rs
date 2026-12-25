//! The window, with keys and a mouse from a pretend display. It needs one where nobody works, so it only runs when it is
//! asked to: `xvfb-run -a -s '-screen 0 1600x1200x24' cargo test -p deck-screen --test window -- --ignored`
#![cfg(target_os = "linux")]

use serde_json::Value;
use std::{
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        xproto::{
            BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ConnectionExt, InputFocus, KEY_PRESS_EVENT, KEY_RELEASE_EVENT,
            MOTION_NOTIFY_EVENT, Window,
        },
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
};

/// The numbers of these keys on Linux.
const ENTER: u8 = 36;
const B: u8 = 56;
const M: u8 = 58;
const SPACE: u8 = 65;

struct Hands {
    to: RustConnection,
    root: Window,
    window: Window,
}

impl Hands {
    fn send(&self, kind: u8, detail: u8, x: i16, y: i16) {
        self.to.xtest_fake_input(kind, detail, 0, self.root, x, y, 0).unwrap().check().unwrap();
        sleep(Duration::from_millis(80));
    }

    fn tap(&self, key: u8) {
        self.send(KEY_PRESS_EVENT, key, 0, 0);
        self.send(KEY_RELEASE_EVENT, key, 0, 0);
        sleep(Duration::from_millis(500));
    }

    /// Clicks on this place of the picture, in steps.
    fn click(&self, x: f64, y: f64) {
        let size = self.to.get_geometry(self.window).unwrap().reply().unwrap();
        let at = self.to.translate_coordinates(self.window, self.root, 0, 0).unwrap().reply().unwrap();
        let (wide, high) = (f64::from(size.width), f64::from(size.height));
        let scale = (wide / 1280.0).min(high / 984.0);
        let place = |from: i16, all: f64, steps: f64, at: f64| from + ((all - steps * scale) / 2.0 + at * scale) as i16;
        let (x, y) = (place(at.dst_x, wide, 1280.0, x), place(at.dst_y, high, 984.0, y));
        self.send(MOTION_NOTIFY_EVENT, 0, x, y);
        self.send(BUTTON_PRESS_EVENT, 1, x, y);
        self.send(BUTTON_RELEASE_EVENT, 1, x, y);
        sleep(Duration::from_millis(500));
    }

    fn focus(&self, on: Window) {
        self.to.set_input_focus(InputFocus::PARENT, on, x11rb::CURRENT_TIME).unwrap().check().unwrap();
        sleep(Duration::from_millis(200));
    }
}

#[test]
#[ignore]
fn it_hears_the_keys_and_the_mouse_and_lets_go_without_the_keyboard() {
    let (to, screen) = x11rb::connect(None).expect("a display");
    let root = to.setup().roots[screen].root;
    let picture = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("window.png");
    let mut program = Command::new(env!("CARGO_BIN_EXE_deck-screen"));
    // It mustn't write into the settings of whoever runs this.
    program.env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"));
    let program = program.args(["--songs", "500", "--close-after", "9"]).arg(&picture).stdout(Stdio::piped());
    let program = program.spawn().unwrap();
    let since = Instant::now();
    let window = loop {
        assert!(since.elapsed().as_secs() < 5, "no window came");
        sleep(Duration::from_millis(50));
        let all = to.query_tree(root).unwrap().reply().unwrap().children;
        let big = |window: &Window| {
            let size = to.get_geometry(*window).unwrap().reply();
            let seen = to.get_window_attributes(*window).unwrap().reply();
            size.is_ok_and(|size| size.width > 300) && seen.is_ok_and(|seen| u8::from(seen.map_state) == 2)
        };
        if let Some(window) = all.into_iter().find(big) {
            break window;
        }
    };
    let hands = Hands { to, root, window };
    hands.focus(window);
    sleep(Duration::from_millis(300));
    // The list, its first song, and Play.
    hands.tap(B);
    hands.tap(ENTER);
    hands.tap(SPACE);
    // The key "4 beat" below the screen.
    hands.click(665.0, 884.0);
    // Push on is held when the window loses the keyboard. The music mustn't stay faster.
    hands.send(KEY_PRESS_EVENT, M, 0, 0);
    hands.focus(root);
    hands.send(KEY_RELEASE_EVENT, M, 0, 0);

    let output = program.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "{:?} {said}", output.status);
    let told: Value = serde_json::from_str(said.lines().last().unwrap()).unwrap();
    println!("{} pictures in {} s", told["pictures"], told["seconds"]);
    assert_eq!(told["deck"]["state"], "playing", "the keys work: {told}");
    assert_eq!(told["deck"]["loop"]["beats"], 4.0, "the mouse works");
    assert_eq!(told["deck"]["speed"], 1.0, "it let go");
    assert_eq!(told["panics"], 0);
    assert!(told["pictures"].as_u64().unwrap() > 100, "{}", told["pictures"]);
    assert!(picture.is_file());
}
