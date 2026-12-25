//! Rule 26a against rule 26 of `engine/SPEC.md`: after any presses, a deck whose card kept the engine goes on like one
//! whose card gave it back.
use deck_core::{Beats, Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, State, Status, Track};
use std::sync::Arc;

struct Dice(u64);

impl Dice {
    fn throw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.throw() % n
    }
}

fn play(deck: &mut Engine, frames: usize) -> Vec<Frame> {
    let mut out = vec![SILENCE; frames];
    deck.render(&mut out);
    out
}

fn press(deck: &mut Engine, press: Press) {
    let at = deck.status().frame;
    deck.press(Stamped { press, at, heard: at }).expect("room");
}

fn any(dice: &mut Dice) -> Press {
    let beats = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0];
    let size = beats[dice.below(6) as usize];
    match dice.below(22) {
        0..=4 => Press::Play,
        5 | 6 => Press::CueDown,
        7 | 8 => Press::CueUp,
        9 => Press::Quantize(dice.below(2) == 0),
        10 => Press::LoopIn,
        11 => Press::LoopOut,
        12 => Press::LoopExit,
        13 => Press::Tempo(dice.below(320) as f64 / 1000.0 - 0.16),
        14 => Press::KeyLock(dice.below(2) == 0),
        15 | 16 => Press::LoopBeats(size),
        17 => Press::LoopHalve,
        18 => Press::LoopDouble,
        19 => Press::Jump(if dice.below(2) == 0 { size } else { -size }),
        _ => Press::Slip(dice.below(3) != 0),
    }
}

/// What differs, in words. Places may be `far` frames from each other, and as far from a whole loop.
fn differs(a: &Status, b: &Status, far: f64) -> Option<String> {
    let near = |x: f64, y: f64| {
        let d = (x - y).abs();
        d <= far || a.looping.is_some_and(|lp| (d - lp.length).abs() <= far)
    };
    let ghost = match (a.ghost, b.ghost) {
        (Some(x), Some(y)) => near(x, y),
        (None, None) => true,
        _ => false,
    };
    let what = [
        ("state", a.state == b.state),
        ("cue", a.cue.abs_diff(b.cue) <= far as u64 && (far > 1.0 || a.cue == b.cue)),
        ("mark", a.mark.is_some() == b.mark.is_some()),
        (
            "loop",
            match (a.looping, b.looping) {
                (Some(x), Some(y)) => x.start.abs_diff(y.start) <= far as u64 && (x.length - y.length).abs() < 0.01,
                (None, None) => true,
                _ => false,
            },
        ),
        ("beats of the loop", a.loop_beats == b.loop_beats),
        ("switches", (a.quantize, a.key_lock, a.slip, a.tempo) == (b.quantize, b.key_lock, b.slip, b.tempo)),
        ("place", near(a.position, b.position)),
        ("ghost", ghost),
    ];
    what.iter().find(|(_, same)| !same).map(|(what, _)| (*what).to_string())
}

/// Whether nobody can know from a status where Play starts (rule 26a): the deck is paused in a loop, and either its ghost is
/// inside, or the loop got its size after it was turned on.
fn is_unknown(was: &Status, resized: bool) -> bool {
    was.state == State::Paused
        && was.looping.is_some_and(|lp| {
            was.ghost.is_some_and(|ghost| resized || ghost >= lp.start as f64 && ghost < lp.start as f64 + lp.length)
        })
}

#[test]
fn a_deck_whose_card_broke_goes_on_as_with_another_card() {
    let mut compared = 0;
    for seed in 0..240 {
        let mut dice = Dice(seed);
        let file = [44_100, 48_000][dice.below(2) as usize];
        let rates = [44_100, 48_000, 96_000];
        let (rate, next) = (rates[dice.below(3) as usize], rates[dice.below(3) as usize]);
        let frames: Vec<Frame> = (0..30 * file).map(|n| [(n % 9973) as f32 / 20_000.0; 2]).collect();
        let beats = (0..60).map(|beat| f64::from(beat) * f64::from(file) / 2.03 + 100.4);
        let on = Loaded { track: Track::from_frames(file, &frames), beats: Arc::new(Beats::new(beats)) };
        let mut old = Engine::with_key_lock_state(rate, None, true);
        press(&mut old, Press::Load(on.clone()));
        play(&mut old, 64);
        let (mut script, mut resized) = (Vec::new(), false);
        let mut go = |old: &mut Engine, what: Press, frames: u64| {
            script.push(format!("{what:?}"));
            let before = old.status().looping;
            press(old, what);
            play(old, frames as usize);
            let now = old.status().looping;
            resized = now.is_some() && (resized || before.is_some_and(|lp| Some(lp.length) != now.map(|lp| lp.length)));
        };
        for _ in 0..2 + dice.below(12) {
            // Long enough that every start, fall and glide is over.
            let (what, frames) = (any(&mut dice), 4000 + dice.below(30_000));
            go(&mut old, what, frames);
        }
        // Half of them break in the middle of something short.
        let in_the_middle = seed % 2 == 0;
        if in_the_middle {
            let (what, frames) = (any(&mut dice), 1 + dice.below(600));
            go(&mut old, what, frames);
        }
        let was = old.status();
        if is_unknown(&was, resized) {
            continue;
        }
        compared += 1;
        let mut new = Engine::with_key_lock_state(next, None, true);
        new.take_over(Some(on), &was, 0.0);
        old.set_rate(next);
        for step in 0..6 {
            // A lap can carry another fraction, and each lap adds one. A start that was rising has its 2 ms again or not.
            let far = 2.0 + 3.0 * f64::from(step) + if in_the_middle { 96.0 } else { 0.0 };
            let (a, b) = (old.status(), new.status());
            if let Some(what) = differs(&a, &b, far) {
                panic!("{what}, seed {seed}, {script:?}\n was {was:?}\n old {a:?}\n new {b:?}");
            }
            let what = any(&mut dice);
            script.push(format!("then {what:?}"));
            let frames = 4000 + dice.below(9000) as usize;
            for deck in [&mut old, &mut new] {
                press(deck, what.clone());
                play(deck, frames);
            }
        }
    }
    println!("{compared} compared");
    assert!(compared > 200);
}
