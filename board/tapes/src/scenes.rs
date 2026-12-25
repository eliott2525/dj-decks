use board_message::Button::{self, *};

use crate::{Stage, Tape};

/// A tape with the name of its file.
pub struct Scene {
    pub name: &'static str,
    pub tape: Tape,
}

const MS: u64 = 1000;

/// Short names for what follows: a press with a contact that trembles like a new keyboard switch.
fn tap(stage: &mut Stage, button: Button, at: u64, held: u64) {
    stage.contact(button, true, at, 1_600);
    stage.contact(button, false, at + held, 1_600);
}

/// Many fingers at once, from 108 ms on. All of them have come up again before 170 ms.
fn flurry(stage: &mut Stage, buttons: &[Button]) {
    for (i, button) in buttons.iter().enumerate() {
        tap(stage, *button, (108 + 4 * i as u64) * MS, 40 * MS);
    }
}

/// All tapes, always the same. `cargo run -p board-tapes --bin make-tapes` writes them down.
pub fn scenes() -> Vec<Scene> {
    let mut all = Vec::new();
    let mut add = |name, title, about, until: u64, make: &dyn Fn(&mut Stage)| {
        let mut stage = Stage::new(all.len() as u64 + 1);
        make(&mut stage);
        stage.run(until);
        all.push(Scene { name, tape: stage.finish(title, about) });
    };

    add("play-tap", "A tap on Play", "Held for 90 ms.", 300 * MS, &|s| tap(s, Play, 100 * MS, 90 * MS));

    add("cue-held", "Cue is held for half a second", "Then the finger lets go.", 800 * MS, &|s| {
        tap(s, Cue, 100 * MS, 500 * MS);
    });

    add(
        "cue-then-play",
        "Cue is held, Play goes down, and Cue comes up",
        "The player must see them in this order, 40 ms apart.",
        400 * MS,
        &|s| {
            tap(s, Cue, 100 * MS, 140 * MS);
            tap(s, Play, 200 * MS, 80 * MS);
        },
    );

    add(
        "loop-keys",
        "All loop keys, one after the other",
        "Loop in, Loop out, 4 beat, 8 beat, Loop out as Exit, 4 beat, 8 beat.",
        1_000 * MS,
        &|s| {
            for (i, key) in [LoopIn, LoopOut, Four, Eight, LoopOut, Four, Eight].into_iter().enumerate() {
                tap(s, key, (100 + 120 * i as u64) * MS, 60 * MS);
            }
        },
    );

    add(
        "browse",
        "The Browse knob: 5 clicks on, 3 back, 12 fast, and a push",
        "Slow is one turn a second, fast is four.",
        1_300 * MS,
        &|s| {
            s.browse(5, 100 * MS, 42 * MS);
            s.browse(-3, 400 * MS, 42 * MS);
            s.browse(12, 700 * MS, 10_400);
            tap(s, Knob, 1_000 * MS, 100 * MS);
        },
    );

    add("tempo", "The tempo slider goes from the middle to one end", "In 300 ms, then it rests.", 600 * MS, &|s| {
        for i in 0..=100u64 {
            let place = (2048 + 2047 * i / 100) as u16;
            s.slide([place; 2], 100 * MS + i * 3 * MS);
        }
    });

    add(
        "eight-unseen",
        "Four buttons are tapped while nothing arrives for 80 ms",
        "Eight changes. The next message repeats all of them, so each one is done once, in its order.",
        400 * MS,
        &|s| {
            s.lose(100 * MS, 180 * MS);
            flurry(s, &[Play, LoopIn, LoopOut, Knob]);
        },
    );

    add(
        "nine-unseen",
        "Cue is held, then nine changes while nothing arrives for 80 ms",
        "Cue comes up, then four buttons are tapped. The first change is lost. Cue is let go, no tap is done, and an error shows.",
        500 * MS,
        &|s| {
            s.contact(Cue, true, 70 * MS, 1_600);
            s.lose(100 * MS, 180 * MS);
            s.contact(Cue, false, 104 * MS, 1_600);
            flurry(s, &[Play, LoopIn, LoopOut, Knob]);
            tap(s, Play, 300 * MS, 80 * MS);
        },
    );

    add(
        "ten-unseen",
        "Five buttons are tapped while nothing arrives for 80 ms",
        "All buttons are up before and after, but ten changes went by. That must show too.",
        400 * MS,
        &|s| {
            s.lose(100 * MS, 180 * MS);
            flurry(s, &[Play, LoopIn, LoopOut, Knob, Four]);
        },
    );

    add(
        "long-silence",
        "Cue is held, then nothing arrives for half a second",
        "Cue is let go after 100 ms. Meanwhile it really comes up, and Play is tapped four times. No Play is done, and an error shows.",
        800 * MS,
        &|s| {
            s.contact(Cue, true, 70 * MS, 1_600);
            s.lose(100 * MS, 600 * MS);
            s.contact(Cue, false, 220 * MS, 1_600);
            for i in 0..4 {
                tap(s, Play, (250 + 80 * i) * MS, 45 * MS);
            }
        },
    );

    add(
        "cable-out-while-cue",
        "Cue is held, and the cable comes out",
        "The player lets Cue go. The cable comes back with Cue still held: it does nothing until the finger let go once.",
        1_600 * MS,
        &|s| {
            s.contact(Cue, true, 100 * MS, 1_600);
            // Without the cable the board has no power.
            s.unplug(400 * MS);
            s.hang(400 * MS);
            s.start(700 * MS, 0x3c4d);
            s.plug(705 * MS);
            s.contact(Cue, false, 1_000 * MS, 1_600);
            tap(s, Cue, 1_300 * MS, 100 * MS);
        },
    );

    add(
        "board-hangs",
        "Cue is held, and the board says nothing any more",
        "After 100 ms the player lets Cue go. Then the board starts again by itself.",
        900 * MS,
        &|s| {
            s.contact(Cue, true, 100 * MS, 1_600);
            s.hang(300 * MS);
            s.start(500 * MS, 0x5e6f);
            s.contact(Cue, false, 700 * MS, 1_600);
        },
    );

    add(
        "board-restarts",
        "Play and Cue are held, and the board starts again at once",
        "The player lets both go. The tempo slider has moved by 0.5 mm, and the tempo stays.",
        700 * MS,
        &|s| {
            s.contact(Cue, true, 100 * MS, 1_600);
            s.contact(Play, true, 150 * MS, 1_600);
            s.start(300 * MS, 0x7a8b);
            s.slide([2068; 2], 301 * MS);
            s.contact(Play, false, 500 * MS, 1_600);
            s.contact(Cue, false, 520 * MS, 1_600);
        },
    );

    add(
        "clocks-go-round",
        "The board's clock and its count of changes go round",
        "The clock does that every 71.6 minutes. Two taps on Play lie on both sides.",
        500 * MS,
        &|s| {
            s.begin_at(u32::MAX - 249_999, u32::MAX - 1);
            tap(s, Play, 100 * MS, 80 * MS);
            tap(s, Play, 240 * MS, 60 * MS);
        },
    );

    add(
        "wheel",
        "A hand touches the wheel, turns it on and back, and lets go",
        "Made-up numbers for the wheel of team 01: 16,384 steps for one turn.",
        700 * MS,
        &|s| {
            s.wheel(true, 0);
            s.contact(Hand, true, 100 * MS, 0);
            s.spin(16_384, 150 * MS);
            s.spin(-24_000, 300 * MS);
            s.spin(0, 450 * MS);
            s.contact(Hand, false, 550 * MS, 0);
        },
    );

    add(
        "wheel-lost",
        "The sensor of the wheel comes loose with a hand on it",
        "The hand is let go, and an error shows. Play still works.",
        600 * MS,
        &|s| {
            s.wheel(true, 0);
            s.contact(Hand, true, 100 * MS, 0);
            s.spin(8_000, 150 * MS);
            s.wheel(false, 300 * MS);
            tap(s, Play, 400 * MS, 80 * MS);
        },
    );

    // The scenes of the mixer's board go here, with a `Stage` of its own on top of its real rules. Everything behind this
    // line already takes a tape of either board. Until then `tests/mixer.rs` has a small board made by hand.
    all
}
