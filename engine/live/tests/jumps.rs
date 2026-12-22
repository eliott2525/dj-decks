//! What is heard goes over at the output frame of a jump, and never shows a place between the two (rules 72, 73 and 90).
//! A pretend deck that writes down where it is at each output frame, and a clock that the tests move.

use deck_core::{Deck, Frame, Hand, Loaded, Loop, Press, SILENCE, Stamped, State, Status};
use deck_live::connect;
use std::collections::VecDeque;
use std::sync::mpsc::{Sender, channel};

const RATE: u32 = 48_000;
const MS: u64 = 1_000_000;
/// 5 ms.
const BLOCK: usize = 240;
const BLOCKS: u64 = 60;
const CARD: u64 = 10 * MS;
const BEGIN: u64 = 1000 * MS;

#[derive(Clone, Copy)]
enum Move {
    /// To another place, by so many frames. A loop goes along.
    By(f64),
    Halve,
    /// The hand pulls the track back at half the speed.
    Touch,
    /// To the place where the deck would be without the hand.
    Return,
}

/// One track frame for each output frame, and one beat is 1,000 frames.
struct Jumper {
    frame: u64,
    place: f64,
    looping: Option<Loop>,
    hand: bool,
    ghost: f64,
    waiting: VecDeque<(u64, Move)>,
    /// The place at each output frame.
    places: Sender<f64>,
}

impl Jumper {
    fn go(&mut self, step: Move) {
        match (step, &mut self.looping) {
            (Move::By(way), on) => {
                self.place += way;
                if let Some(on) = on {
                    on.start = (on.start as f64 + way) as u64;
                }
            }
            (Move::Halve, Some(on)) => {
                on.length /= 2.0;
                while self.place >= on.end() {
                    self.place -= on.length;
                }
            }
            (Move::Halve, None) => {}
            (Move::Touch, _) => self.hand = true,
            (Move::Return, _) => {
                self.place = self.ghost;
                self.hand = false;
            }
        }
    }
}

impl Deck for Jumper {
    fn press(&mut self, stamped: Stamped) -> Result<(), Stamped> {
        let step = match stamped.press {
            Press::Jump(beats) => Move::By(beats * 1000.0),
            Press::LoopHalve => Move::Halve,
            _ => Move::By(0.0),
        };
        self.waiting.push_back((stamped.at, step));
        Ok(())
    }

    fn hand(&mut self, hand: Hand) -> Result<(), Hand> {
        self.waiting.push_back((hand.at, if hand.on { Move::Touch } else { Move::Return }));
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        for slot in out {
            *slot = SILENCE;
            while let Some((_, step)) = self.waiting.pop_front_if(|(at, _)| *at <= self.frame) {
                self.go(step);
            }
            self.places.send(self.place).unwrap();
            self.frame += 1;
            self.ghost += 1.0;
            self.place += if self.hand { -0.5 } else { 1.0 };
            if let Some(on) = self.looping
                && self.place >= on.end()
            {
                self.place -= on.length;
            }
        }
    }

    fn status(&self) -> Status {
        Status {
            frame: self.frame,
            state: State::Playing,
            track: 1,
            position: self.place,
            looping: self.looping,
            hand: self.hand,
            ..Status::default()
        }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, _rate: u32) {}
}

enum Do {
    Press(Press),
    Touch,
    Release,
}

/// Does each thing at its time, in microseconds, and compares what is heard with the place at each output frame. Gives
/// back how often the place moved by more than two frames at once.
fn check(looping: Option<Loop>, todo: Vec<(u64, Do)>) -> usize {
    let (places, places_rx) = channel();
    let deck =
        Jumper { frame: 0, place: 50_000.0, looping, hand: false, ghost: 50_000.0, waiting: VecDeque::new(), places };
    let (mut window, mut card) = connect(deck, RATE);
    let mut todo = VecDeque::from(todo);
    for block in 0..BLOCKS {
        let now = BEGIN + block * 5 * MS;
        while let Some((us, what)) = todo.pop_front_if(|(us, _)| BEGIN + *us * 1000 <= now) {
            let when = BEGIN + us * 1000;
            match what {
                Do::Press(press) => window.press(press, when),
                Do::Touch => window.hand(1, 0.0, true, when),
                Do::Release => window.hand(1, 0.0, false, when),
            }
        }
        card.fill(&mut [SILENCE; BLOCK], Some(now + CARD), || now);
    }
    assert!(todo.is_empty());

    let places: Vec<f64> = places_rx.try_iter().collect();
    assert_eq!(places.len(), BLOCKS as usize * BLOCK);
    for (frame, place) in places.iter().enumerate() {
        // The middle of the frame. A frame of a jump can be shown one frame early.
        let when = BEGIN + CARD + (frame as u64 * 2 + 1) * 1_000_000_000 / (2 * u64::from(RATE));
        let heard = window.report(when).heard.position;
        assert!((heard - place).abs() <= 1.01, "frame {frame}: {heard} is heard, and the deck was at {place}");
    }
    places.windows(2).filter(|pair| (pair[1] - pair[0]).abs() > 2.0).count()
}

fn jump(beats: f64) -> Do {
    Do::Press(Press::Jump(beats))
}

#[test]
fn a_jump_is_heard_at_its_own_frame_forwards_and_backwards() {
    // Small jumps look like normal playing to the window, and backwards ones like a loop.
    for beats in [16.0, 4.0, 0.03125, -0.03125, -4.0, -16.0] {
        for us in [100_000, 101_300, 104_979] {
            assert_eq!(check(None, vec![(us, jump(beats))]), 1, "{beats} beats at {us}");
        }
    }
}

#[test]
fn a_jump_in_a_loop_takes_the_loop_along_and_is_heard_at_its_own_frame() {
    let on = Loop { start: 50_000, length: 1000.0 };
    for beats in [4.0, 0.5, -0.5, -4.0] {
        // The laps begin about every 20.8 ms, so these times are before, near and after one.
        for us in (100_000..125_000).step_by(1_700) {
            assert!(check(Some(on), vec![(us, jump(beats))]) >= 13, "{beats} beats at {us}");
        }
    }
}

#[test]
fn a_loop_that_gets_half_its_size_is_heard_at_its_own_frame() {
    let on = Loop { start: 50_000, length: 2000.0 };
    for us in (100_000..145_000).step_by(2_300) {
        check(Some(on), vec![(us, Do::Press(Press::LoopHalve)), (us + 9_000, Do::Press(Press::LoopHalve))]);
    }
}

#[test]
fn the_return_of_slip_after_a_hand_is_heard_at_its_own_frame() {
    let moves = check(None, vec![(50_000, Do::Touch), (101_700, Do::Release)]);
    assert_eq!(moves, 1);
}

#[test]
fn several_jumps_in_one_block_are_each_heard() {
    let todo = [100_200, 100_900, 101_000, 103_000].into_iter().zip([4.0, -8.0, 1.0, 16.0]);
    assert_eq!(check(None, todo.map(|(us, beats)| (us, jump(beats))).collect()), 4);
}
