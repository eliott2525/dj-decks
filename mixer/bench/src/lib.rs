//! The test bench of the mixer: it moves the controls from a script, keeps both sounds, and measures them. It needs no sound
//! card and runs faster than real time. What is measured, and the targets, are in `mixer/SPEC.md`, "How we measure".
//!
//! - [`Mix`]: anything that behaves like a mixer. The real one, or one with a known fault, to prove that a test can fail;
//! - [`play`]: runs a script in blocks of any size;
//! - [`signals`]: single notes, noise and impulses, made to be measured.

pub mod faults;
pub mod hands;
pub mod leaks;
pub mod measure;
pub mod report;
pub mod signals;

use mixer_core::{Control, Frame, Meters, Mixer, Move, SILENCE};

/// Anything that behaves like a mixer.
pub trait Mix {
    fn rate(&self) -> u32;
    fn delay(&self) -> usize;
    fn turn(&mut self, m: Move) -> Result<(), Move>;
    fn render(&mut self, sound: [&[Frame]; 2], room: &mut [Frame], phones: &mut [Frame]);
    fn meters(&self) -> Meters;
}

impl Mix for Mixer {
    fn rate(&self) -> u32 {
        Mixer::rate(self)
    }
    fn delay(&self) -> usize {
        Mixer::delay(self)
    }
    fn turn(&mut self, m: Move) -> Result<(), Move> {
        Mixer::turn(self, m)
    }
    fn render(&mut self, sound: [&[Frame]; 2], room: &mut [Frame], phones: &mut [Frame]) {
        Mixer::render(self, sound, room, phones);
    }
    fn meters(&self) -> Meters {
        Mixer::meters(self)
    }
}

/// What came out.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub room: Vec<Frame>,
    pub phones: Vec<Frame>,
}

/// A move at a frame.
pub fn at(frame: usize, control: Control, value: f32) -> Move {
    Move { control, value, at: frame as u64 }
}

/// Plays two inputs of the same length through a new mixer, while the script moves its controls. `moves` are in the order of
/// their moments. The blocks have the sizes of `blocks`, again and again. Each move is sent before the block in which it
/// falls, as a real hand would.
///
/// The mixer looks at its controls once per step, and a block that starts later in the same step can't change that step. So
/// a move is sent a whole step early. That makes the result the same for every block size.
pub fn play(mix: &mut impl Mix, moves: &[Move], sound: [&[Frame]; 2], blocks: &[usize]) -> Heard {
    let n = sound[0].len();
    assert_eq!(n, sound[1].len(), "both inputs have the same length");
    assert!(blocks.iter().any(|&b| b > 0), "some block has a size");
    let mut heard = Heard { room: vec![SILENCE; n], phones: vec![SILENCE; n] };
    let (mut done, mut next) = (0, 0);
    for &block in blocks.iter().cycle() {
        if done == n {
            break;
        }
        let end = (done + block).min(n);
        while let Some(&m) = moves.get(next) {
            // 64 frames is the longest step.
            if m.at > end as u64 + 64 || mix.turn(m).is_err() {
                break;
            }
            next += 1;
        }
        let (room, phones) = (&mut heard.room[done..end], &mut heard.phones[done..end]);
        mix.render([&sound[0][done..end], &sound[1][done..end]], room, phones);
        done = end;
    }
    heard
}
