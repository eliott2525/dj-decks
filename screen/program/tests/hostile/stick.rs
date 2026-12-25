//! A stick that hangs, or is pulled out, at each moment. `stick.c` plays the stick, between the program and Linux.
#![cfg(target_os = "linux")]
use crate::hands::{Dice, seeds};
use crate::robot::Seen;
use crate::sounds::{folder, put, wav};
use crate::wired::Wired;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// The library that stands between the program and the files.
fn between() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let out = folder("between").join("stick.so");
        let from = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/hostile/stick.c");
        let done = Command::new("cc").args(["-shared", "-fPIC", "-O1", "-o"]).arg(&out).args([from, "-ldl"]).status();
        assert!(done.expect("a C compiler").success());
        out
    })
}

struct Stick {
    robot: Wired,
    hangs: PathBuf,
    gone: PathBuf,
}

impl Stick {
    /// Songs of a minute, on the real clock: the shelf lives in real time too.
    fn new(name: &str) -> Stick {
        let top = folder(name);
        let dir = top.join("Records");
        for n in 0..4 {
            put(&dir, &format!("song {n}.wav"), &wav(60.0));
        }
        let (hangs, gone) = (top.join("hangs"), top.join("gone"));
        let mut program = Command::new(env!("CARGO_BIN_EXE_deck-screen"));
        program.args(["--robot", "--clock", "real", "--folder"]).arg(&dir);
        program.env("LD_PRELOAD", between()).env("STICK_DIR", &dir);
        program.env("STICK_HANGS", &hangs).env("STICK_GONE", &gone);
        let robot = Wired::start(program);
        Stick { robot, hangs, gone }
    }

    fn hang(&self, yes: bool) {
        switch(&self.hangs, yes);
    }

    fn pull(&self, yes: bool) {
        switch(&self.gone, yes);
    }

    /// Looks until it is so, for this many seconds.
    fn until(&mut self, what: &str, seconds: f64, is: impl Fn(&Seen) -> bool) -> Seen {
        let from = self.robot.state().time();
        loop {
            let seen = self.robot.state();
            if is(&seen) {
                return seen;
            }
            let story = || format!("{}\n{:?}\n{}", seen.at("/deck"), seen.texts(), self.robot.story());
            assert!(seen.time() - from < seconds, "after {seconds} s: {what}\n{}", story());
            self.robot.wait(50);
        }
    }

    fn ready(&mut self) {
        self.until("the songs are there", 15.0, |seen| seen.text("/source/is") == "ready");
        self.robot.lists();
    }

    /// Pushes the knob for this row of the list.
    fn choose(&mut self, steps: i32) {
        self.robot.lists();
        self.robot.all(&[&format!("turn {steps}"), "wait 50"]);
        let plays = self.robot.state().plays();
        if plays {
            self.robot.all(&["down knob", "wait 420", "up knob", "wait 380"]);
        }
        self.robot.say("tap knob");
    }

    /// Late blocks aren't counted here: on a rented computer that does other things too, there are always some.
    fn sound_is_whole(&mut self) {
        let seen = self.robot.deck();
        assert_eq!(seen.at("/sound")["missing_frames"], 0, "{}\n{}", seen.at("/sound"), self.robot.story());
    }
}

impl Drop for Stick {
    fn drop(&mut self) {
        // Its threads can end.
        switch(&self.hangs, false);
    }
}

fn switch(file: &Path, on: bool) {
    if on {
        fs::write(file, b"").expect("a file");
    } else {
        let _ = fs::remove_file(file);
    }
}

/// N3, D3, D10: pulled out at a moment between the choice of a song and the end of its reading, while another one plays.
/// The screen must not say `Loading` for ever, the music goes on, and the next evening begins when the stick is back.
#[test]
fn pulled_out_while_a_song_comes() {
    for seed in seeds(8) {
        eprintln!("seed {seed}");
        let mut dice = Dice::new(seed);
        let mut stick = Stick::new("pulled_while");
        stick.ready();
        stick.choose(0);
        stick.until("the first song is there", 10.0, |seen| seen.track().is_some() && seen.at("/coming").is_null());
        stick.robot.all(&["wait 1500", "tap play", "wait 300"]);
        stick.choose(1);
        let ms = dice.one(&[0, 1, 5, 20, 40, 80, 150, 400]);
        stick.robot.wait(ms);
        stick.pull(true);
        let seen = stick.until("the screen says that it is gone", 4.0, |seen| seen.text("/source/is") == "gone");
        // The old song plays, or the new one landed, whole or in part.
        let old = seen.plays();
        let seen = stick.until("nothing is said to be loading", 5.0, |seen| seen.at("/coming").is_null());
        assert_eq!(seen.plays(), old, "{}", stick.robot.story());
        stick.robot.all(&["tap waveform", "wait 100"]);
        let before = stick.robot.state().plays();
        stick.robot.all(&["tap play", "wait 200"]);
        assert_ne!(stick.robot.state().plays(), before, "Play works\n{}", stick.robot.story());
        stick.pull(false);
        stick.until("it is back", 6.0, |seen| seen.text("/source/is") == "ready");
        if stick.robot.state().plays() {
            stick.robot.all(&["tap play", "wait 200"]);
        }
        let load = stick.robot.state().count("/deck/load");
        stick.choose(-1);
        stick.until("a song loads again", 10.0, |seen| seen.count("/deck/load") > load);
        stick.sound_is_whole();
    }
}

/// A stick that hangs for 5 seconds at each moment, and then goes on as if nothing had happened.
#[test]
fn it_hangs_for_five_seconds_and_goes_on() {
    for seed in seeds(6) {
        eprintln!("seed {seed}");
        let mut dice = Dice::new(seed);
        let mut stick = Stick::new("hangs");
        let ms = dice.one(&[0, 10, 60, 200]);
        if dice.often(30) {
            // During the reading of the folder.
            stick.robot.wait(ms);
            stick.hang(true);
            stick.robot.all(&["wait 300", "tap browse", "wait 4700"]);
            assert_eq!(stick.robot.state().screen(), "browse");
            stick.hang(false);
        }
        stick.ready();
        stick.choose(0);
        stick.robot.wait(ms);
        stick.hang(true);
        // The hand asks for music meanwhile.
        stick.robot.all(&["wait 500", "tap play", "wait 4500"]);
        stick.hang(false);
        // When the song was there before the stick hung, the deck may have played all it had, and stopped there (D10). The
        // same with a made-up clock: `on_its_way::a_stick_that_hangs_while_the_first_seconds_play`.
        stick.robot.wait(300);
        let seen = stick.robot.state();
        if seen.track().is_some() && !seen.plays() && seen.place() > 0.0 {
            eprintln!("it stopped at {}", seen.place());
            stick.robot.say("tap play");
        }
        let seen = stick.until("the song is there and plays", 10.0, |seen| seen.track().is_some() && seen.plays());
        assert!(seen.at("/coming").is_null());
        stick.until("all of it was read", 20.0, |seen| seen.number("/deck/read") >= seen.number("/deck/length") - 0.01);
        assert_eq!(stick.robot.state().text("/source/is"), "ready", "it was never gone\n{}", stick.robot.story());
        stick.sound_is_whole();
    }
}

/// D4: a song is on its way from a stick that hangs, and the deck is empty. Another song must be possible, and the hands
/// must not be locked in.
#[test]
fn a_stick_that_hangs_and_is_pulled_lets_the_dj_go_on() {
    let mut stick = Stick::new("hangs_then_goes");
    stick.ready();
    stick.hang(true);
    stick.choose(0);
    stick.robot.all(&["wait 3000", "tap browse", "wait 300"]);
    assert_eq!(stick.robot.state().screen(), "browse");
    stick.pull(true);
    stick.until("the screen says that it is gone", 6.0, |seen| seen.text("/source/is") == "gone");
    stick.until("nothing is said to be loading", 6.0, |seen| seen.at("/coming").is_null());
    stick.hang(false);
    stick.pull(false);
    stick.until("it is back", 6.0, |seen| seen.text("/source/is") == "ready");
    stick.choose(0);
    stick.until("the song is there", 10.0, |seen| seen.track().is_some());
}

/// A stick that never answers again. The DJ puts in another one, and that one must work: its songs come and one plays.
#[test]
fn another_stick_works_while_the_first_one_hangs_for_ever() {
    for during_the_load in [true, false] {
        let mut stick = Stick::new("hangs_for_ever");
        let other = folder("the_other_stick");
        put(&other, "other.wav", &wav(30.0));
        stick.ready();
        if during_the_load {
            stick.choose(0);
            stick.until("the first song is there", 10.0, |seen| seen.track().is_some() && seen.at("/coming").is_null());
            stick.robot.all(&["tap play", "wait 200"]);
            stick.hang(true);
            stick.choose(2);
            stick.robot.wait(700);
            assert!(stick.robot.state().plays(), "the music goes on\n{}", stick.robot.story());
        } else {
            stick.hang(true);
            stick.robot.wait(700);
        }
        stick.robot.say(&format!("folder {}", other.display()));
        stick.until("the other stick is read", 5.0, |seen| {
            seen.text("/source/is") == "ready" && seen.count("/source/songs") == 1
        });
        let load = stick.robot.state().at("/deck/load").as_i64().unwrap_or(0);
        stick.choose(0);
        let landed = |seen: &Seen| seen.at("/deck/load").as_i64().unwrap_or(0) > load;
        stick.until("the song of the other stick is there", 10.0, landed);
        stick.robot.all(&["tap play", "wait 500"]);
        let seen = stick.robot.state();
        assert!(seen.plays() && seen.text("/deck/track/title") == "other", "{}", seen.at("/deck"));
    }
}

/// N3: pulled out while the folder is read, and put back, many times.
#[test]
fn pulled_out_while_the_folder_is_read() {
    for seed in seeds(8) {
        let mut dice = Dice::new(seed);
        let mut stick = Stick::new("reading");
        for _ in 0..4 {
            let (ms, away) = (dice.one(&[0, 3, 10, 30, 100, 400]), dice.one(&[10, 100, 350, 900]));
            stick.robot.wait(ms);
            stick.pull(true);
            stick.robot.wait(away);
            stick.pull(false);
        }
        stick.until("all songs are there", 10.0, |seen| {
            seen.text("/source/is") == "ready" && seen.count("/source/songs") == 4
        });
    }
}
