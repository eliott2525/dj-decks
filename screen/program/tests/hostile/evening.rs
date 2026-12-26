//! An evening of a DJ: 60 songs, one after the other, each with everything a transition needs. After each move the deck must
//! have done exactly that.
use crate::hands::{Dice, seeds};
use crate::robot::{Robot, Seen};

struct Evening {
    robot: Robot,
    dice: Dice,
}

impl Evening {
    fn new(seed: u64) -> Evening {
        let mut robot = Robot::start(&["--songs", "300", "--scale", "0.1"]);
        robot.wait(200);
        Evening { robot, dice: Dice::new(seed) }
    }

    fn all(&mut self, orders: &[&str]) {
        self.robot.all(orders);
    }

    fn check(&self, yes: bool, what: &str, seen: &Seen) {
        assert!(yes, "{what}\n{}\n{}", seen.at("/deck"), self.robot.story());
    }

    /// Finds a song in one of the ways there are, and loads it.
    fn load(&mut self) {
        self.robot.lists();
        match self.dice.roll(4) {
            0 => {
                let kind = self.dice.one(&["Track", "Added", "Matching"]);
                self.robot.kind(kind);
                self.robot.wait(350);
            }
            1 => {
                let kind = self.dice.one(&["Artist", "BPM", "Key", "Playlist"]);
                self.robot.kind(kind);
                if self.robot.state().yes("/list/naming") {
                    self.all(&["wait 350", "tap knob", "wait 350"]);
                }
            }
            2 => {
                self.robot.search("no");
                self.all(&["wait 350"]);
            }
            _ => {}
        }
        let steps = self.dice.roll(25) as i64 - 8;
        self.all(&[&format!("turn {steps} 12"), "wait 100"]);
        let seen = self.robot.state();
        let Some(song) = seen.song() else {
            // An empty list: the DJ takes another one.
            self.robot.say("tap waveform");
            return self.load();
        };
        let (plays, load) = (seen.plays(), seen.at("/deck/load").as_i64().unwrap_or(0));
        if plays {
            self.all(&["down knob", "wait 400", "up knob", "wait 350"]);
            let seen = self.robot.state();
            self.check(seen.asks(), "a playing deck asks", &seen);
            self.all(&["tap knob", "wait 200"]);
        } else {
            self.all(&["tap knob", "wait 200"]);
        }
        let seen = self.robot.state();
        self.check(seen.track() == Some(song), "the chosen song is on the deck", &seen);
        self.check(seen.count("/deck/load") == load + 1, "it was loaded once", &seen);
        self.check(seen.screen() == "wave", "and the waveform is on the screen", &seen);
        self.check(seen.text("/deck/state") == "paused" && seen.place() == 0.0, "it waits on its first frame", &seen);
        self.check(seen.loop_beats().is_none() && !seen.yes("/deck/slip"), "without a loop and without slip", &seen);
    }

    fn deck(&mut self) -> Seen {
        self.robot.deck()
    }

    fn song(&mut self) {
        self.load();
        // The switches stay as they are from song to song.
        let tempo = (self.dice.roll(161) as f64 - 80.0) / 10.0;
        self.all(&[&format!("tempo {tempo}"), "wait 50"]);
        let seen = self.deck();
        self.check((seen.number("/deck/tempo") - tempo / 100.0).abs() < 1e-6, "the tempo", &seen);

        // Starts, and finds the first kick of the next bar for the cue point.
        self.all(&["tap play", "wait 2300", "tap play", "wait 150"]);
        let seen = self.deck();
        self.check(!seen.plays(), "Play pauses", &seen);
        self.all(&["tap cue", "wait 150"]);
        let seen = self.deck();
        let beat = seen.beat();
        self.check((beat - beat.round()).abs() < 0.01, "Cue with quantize is on a beat", &seen);
        self.check((seen.number("/deck/cue") - seen.place()).abs() < 0.001, "and the deck stands there", &seen);
        let cue = seen.place();
        // Tries it in the headphones.
        self.all(&["down cue", "wait 700"]);
        let seen = self.deck();
        self.check(seen.text("/deck/state") == "previewing" && seen.place() > cue + 0.5, "Cue plays while held", &seen);
        self.all(&["up cue", "wait 150"]);
        let seen = self.deck();
        self.check(seen.text("/deck/state") == "paused" && seen.place() == cue, "and goes back", &seen);

        // Plays on from a held Cue.
        self.all(&["down cue", "wait 200", "down play", "wait 60", "up cue", "up play", "wait 1000"]);
        let seen = self.deck();
        self.check(seen.plays() && seen.place() > cue + 0.9, "Play during Cue keeps it playing", &seen);

        for _ in 0..4 {
            match self.dice.roll(6) {
                0 => self.auto_loop(),
                1 => self.own_loop(),
                2 => self.jump(),
                3 => self.scratch(),
                4 => self.slip(),
                _ => self.push(),
            }
        }
        // It plays on to nearly its end, sometimes.
        let ms = self.dice.one(&[300, 3000, 8000]);
        self.robot.wait(ms);
        if self.dice.often(30) {
            self.all(&["tap play", "wait 150"]);
        }
        self.robot.state();
    }

    fn auto_loop(&mut self) {
        let four = self.dice.often(50);
        self.all(&[if four { "tap four" } else { "tap eight" }, "wait 200"]);
        let seen = self.deck();
        let mut beats = if four { 4.0 } else { 8.0 };
        self.check(seen.loop_beats() == Some(beats), "an automatic loop", &seen);
        let start = seen.number("/deck/loop/start");
        for _ in 0..self.dice.roll(6) {
            let half = self.dice.often(60);
            self.all(&[if half { "tap four" } else { "tap eight" }, "wait 180"]);
            // From 1/32 to 64 beats.
            beats = (beats * if half { 0.5 } else { 2.0 }).clamp(0.03125, 64.0);
            let seen = self.deck();
            self.check(seen.loop_beats() == Some(beats), "half or double", &seen);
            self.check(seen.number("/deck/loop/start") == start, "the start stays", &seen);
        }
        self.robot.wait(2500);
        let seen = self.deck();
        let inside = seen.place() >= start - 0.001 && seen.place() <= seen.number("/deck/loop/end") + 0.001;
        self.check(inside, "it stays in the loop", &seen);
        self.all(&["tap loop-out", "wait 200"]);
        let seen = self.deck();
        self.check(seen.plays() && seen.loop_beats().is_none(), "Exit leaves it", &seen);
    }

    fn own_loop(&mut self) {
        self.all(&["tap loop-in", "wait 1900", "tap loop-out", "wait 700"]);
        let seen = self.deck();
        let beats = seen.loop_beats();
        let whole = beats.is_some_and(|beats| beats >= 1.0 && beats.fract() == 0.0);
        self.check(whole, "Loop in and out with quantize give whole beats", &seen);
        self.check(
            (seen.number("/deck/cue") - seen.number("/deck/loop/start")).abs() < 0.001,
            "Loop in sets the cue point (manual, page 51)",
            &seen,
        );
        self.all(&["tap jump-ahead", "wait 200"]);
        let moved = self.deck();
        let far = moved.number("/deck/loop/start_beat") - seen.number("/deck/loop/start_beat");
        self.check((far - seen.number("/deck/jump")).abs() < 0.01, "a jump takes the loop along (page 62)", &moved);
        self.all(&["tap loop-out", "wait 200"]);
        let seen = self.deck();
        self.check(seen.loop_beats().is_none(), "Exit leaves it", &seen);
    }

    fn jump(&mut self) {
        let by = self.dice.one(&["1", "4", "16", "-1", "-4"]);
        let before = self.deck();
        self.all(&[&format!("jump {by}"), "wait 200"]);
        let after = self.deck();
        // The made-up songs without a BPM have beats all the same, at 120.
        let bpm = after.at("/deck/track/bpm").as_f64().unwrap_or(120.0) * (1.0 + after.number("/deck/tempo"));
        let far = after.beat() - before.beat() - (after.time() - before.time()) * bpm / 60.0;
        self.check((far - by.parse::<f64>().expect("a number")).abs() < 0.03, "a jump keeps the beat", &after);
    }

    fn scratch(&mut self) {
        if self.dice.often(50) {
            self.all(&["board plug", "wait 1200"]);
        }
        let _ = self.robot.ask("board plug");
        self.all(&["wait 1200", "board down hand", "board wheel 0", "wait 300"]);
        let stood = self.deck().place();
        self.robot.wait(300);
        let seen = self.deck();
        self.check(seen.yes("/deck/hand") && (seen.place() - stood).abs() < 0.002, "a hand holds the record", &seen);
        for _ in 0..3 {
            self.all(&["board wheel -1.5 80", "wait 60", "board wheel 1.5 80", "wait 60"]);
        }
        self.all(&["board wheel 0 50", "wait 100", "board up hand", "wait 500"]);
        let before = self.deck();
        self.robot.wait(1000);
        let seen = self.deck();
        self.check(!seen.yes("/deck/hand") && seen.plays(), "the record plays on", &seen);
        let speed = seen.place() - before.place() - (1.0 + seen.number("/deck/tempo"));
        self.check(speed.abs() < 0.003, "at its own tempo", &seen);
    }

    fn slip(&mut self) {
        let before = self.deck();
        self.all(&["tap slip", "wait 100", "tap four", "wait 3300", "tap loop-out", "wait 300"]);
        let after = self.deck();
        let speed = 1.0 + after.number("/deck/tempo");
        let far = after.place() - before.place() - (after.time() - before.time()) * speed;
        self.check(after.yes("/deck/slip"), "slip is on", &after);
        self.check(far.abs() < 0.01, "after slip the track is where it would have been (page 64)", &after);
        self.all(&["tap slip", "wait 100"]);
        let seen = self.deck();
        self.check(!seen.yes("/deck/slip") && seen.plays(), "slip is off", &seen);
    }

    fn push(&mut self) {
        self.all(&["down push-on", "wait 1000", "up push-on", "wait 200"]);
        let seen = self.deck();
        let off = seen.number("/deck/speed") - 1.0 - seen.number("/deck/tempo");
        self.check(off.abs() < 1e-4, "a push ends when the hand goes", &seen);
        self.all(&["tap key-lock", "wait 100", "tap key-lock", "wait 100"]);
    }
}

#[test]
fn sixty_songs_in_a_row() {
    for seed in seeds(1) {
        eprintln!("seed {seed}");
        let mut evening = Evening::new(seed);
        for _ in 0..60 {
            evening.song();
        }
        let seen = evening.robot.state();
        let sound = seen.at("/sound").clone();
        for count in ["late_blocks", "late_presses", "missing_frames"] {
            assert_eq!(sound[count], 0, "{sound}");
        }
        assert_eq!(seen.at("/deck/load"), 60);
    }
}
