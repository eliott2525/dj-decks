//! The whole way with files on a disk: a folder is read, a song is loaded and plays, and the folder goes away and comes back.
use deck_screen::{options::Options, robot::Robot};
use serde_json::Value;
use std::{ffi::OsString, fs, path::Path, time::Duration};

const RATE: u32 = 44_100;

/// A WAV with a click on each beat of 120 BPM.
fn write_wav(path: &Path, seconds: u32) {
    let frames = seconds * RATE;
    let mut bytes = Vec::with_capacity(44 + frames as usize * 4);
    bytes.extend(b"RIFF");
    bytes.extend((36 + frames * 4).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16_u32.to_le_bytes());
    bytes.extend([1, 0, 2, 0]);
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * 4).to_le_bytes());
    bytes.extend([4, 0, 16, 0]);
    bytes.extend(b"data");
    bytes.extend((frames * 4).to_le_bytes());
    for frame in 0..frames {
        let since = (frame % (RATE / 2)) as f32 / RATE as f32;
        let x = ((since * 60.0 * std::f32::consts::TAU).sin() * (-since * 20.0).exp() * 20_000.0) as i16;
        bytes.extend(x.to_le_bytes());
        bytes.extend(x.to_le_bytes());
    }
    fs::write(path, bytes).unwrap();
}

/// Asks for the state until it is as expected. The folder is looked at in real time.
fn until(robot: &mut Robot, what: &str, is: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..400 {
        robot.answer("wait 17");
        let state = robot.answer("state");
        if is(&state) {
            return state;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("{what} didn't come: {}", robot.answer("state"));
}

fn says(state: &Value, words: &str) -> bool {
    let said = state["said"].as_array().unwrap();
    said.iter().any(|said| said["text"].as_str().is_some_and(|text| text.contains(words)))
}

#[test]
fn a_folder_that_goes_and_comes_back() {
    let top = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("screen-folder-{}", std::process::id()));
    let (folder, away) = (top.join("Records"), top.join("Away"));
    fs::create_dir_all(&folder).unwrap();
    for (name, seconds) in [("Alpha.wav", 40), ("Bravo.wav", 30), ("Charlie.wav", 30)] {
        write_wav(&folder.join(name), seconds);
    }
    fs::write(folder.join("Damaged.flac"), b"this is no music").unwrap();

    let args = ["--robot", "--scale", "0.5", "--folder"].map(OsString::from);
    let options = Options::read(args.into_iter().chain([folder.clone().into()])).unwrap();
    let mut robot = Robot::new(&options).unwrap();
    let state = until(&mut robot, "the folder", |state| state["source"]["is"] == "ready");
    assert_eq!(state["source"]["name"], "Records");
    for order in ["tap browse", "wait 400", "tap knob", "wait 100", "tap play", "wait 1000"] {
        assert_eq!(robot.answer(order)["ok"], true);
    }
    let state = robot.answer("state");
    assert_eq!(
        (&state["deck"]["track"]["title"], &state["deck"]["state"]),
        (&"Alpha".into(), &"playing".into()),
        "{state}"
    );

    // The second song is chosen in the list when the folder goes.
    for order in ["tap browse", "wait 400", "turn 1", "wait 100"] {
        robot.answer(order);
    }
    assert_eq!(robot.answer("state")["list"]["song"]["title"], "Bravo");
    fs::rename(&folder, &away).unwrap();
    let state = until(&mut robot, "that it is gone", |state| state["source"]["is"] == "gone");
    assert_eq!(state["deck"]["state"], "playing", "the music goes on (D10)");
    robot.answer("wait 200");
    assert!(says(&robot.answer("state"), "The folder is gone"), "N3: {}", robot.answer("state")["said"]);
    fs::rename(&away, &folder).unwrap();
    let state = until(&mut robot, "that it is back", |state| state["source"]["is"] == "ready");
    assert_eq!((&state["list"]["song"]["title"], &state["deck"]["state"]), (&"Bravo".into(), &"playing".into()), "N4");
    assert_eq!(state["panics"], 0);
    drop(robot);
    fs::remove_dir_all(&top).unwrap();
}
