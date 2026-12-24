//! Pretended hands on a pretended wheel, to try this program before a wheel exists. The hands are made up. The board's
//! rules and its messages are the real ones.
use crate::Check;
use board_message::Button::Hand;
use board_tapes::{Stage, Tape};
use deck_board::Micros;

const MS: Micros = 1000;
/// Steps a second with which one turn takes exactly 0.4 seconds. The pretended wheel goes in thousandths of a step for each
/// look, so this one has no rest.
const TURNS: i32 = 40_960;
const TURN: Micros = 400 * MS;
/// Normal speeds that a pretended brake takes away in each second: from 3 to 1.5 in 0.17 seconds, as on a CDJ.
const BRAKE: f64 = 1.5 / 0.17;

/// Steps a second for a wheel at so many normal speeds.
pub fn speed(normal: f64) -> i32 {
    (normal / 1.8 * 16_384.0).round() as i32
}

/// The wheel runs out from this speed. Says when it stands still.
pub fn runs_out(stage: &mut Stage, from: f64, brake: f64, at: Micros) -> Micros {
    let long = (from.abs() / brake * 1000.0) as Micros;
    for ms in 0..long {
        let left = 1.0 - ms as f64 / long as f64;
        stage.spin(speed(from * left), at + ms * MS);
    }
    stage.spin(0, at + long * MS);
    at + long * MS
}

/// A recording of what [`Check::todo`] asks for.
pub fn tape(check: Check) -> Tape {
    let mut stage = Stage::new(14);
    stage.wheel(true, 0);
    let mut at = 150 * MS;
    let about = match check {
        Check::Look => {
            stage.contact(Hand, true, at, 0);
            at = turns(&mut stage, 1, at + 50 * MS) + 50 * MS;
            stage.contact(Hand, false, at, 0);
            "One turn to the right, under the hand."
        }
        Check::Rest => {
            at += 35_000 * MS;
            "Nobody touches the wheel for 35 seconds."
        }
        Check::Turns(n) => {
            stage.contact(Hand, true, at, 0);
            at = turns(&mut stage, n, at + 50 * MS) + 50 * MS;
            stage.contact(Hand, false, at, 0);
            "Whole turns to the right under the hand, of 16,384 steps each, at 2.5 turns a second."
        }
        Check::Back(n) => {
            stage.contact(Hand, true, at, 0);
            at = turns(&mut stage, n, at + 50 * MS) + 100 * MS;
            stage.spin(-TURNS, at);
            at += u64::from(n) * TURN;
            stage.spin(0, at);
            at += 50 * MS;
            stage.contact(Hand, false, at, 0);
            "Whole turns to the right, and as many back."
        }
        Check::Touch(n) => {
            for _ in 0..n {
                stage.contact(Hand, true, at, 0);
                stage.contact(Hand, false, at + 300 * MS, 0);
                at += 600 * MS;
            }
            "A hand lies on the top for 300 ms, and is away for 300 ms."
        }
        Check::Edge(n) => {
            for i in 0..n {
                let push = if i % 2 == 0 { 2.0 } else { -2.0 };
                stage.spin(speed(push), at);
                at = runs_out(&mut stage, push, BRAKE, at + 100 * MS) + 200 * MS;
            }
            "Pushes at the edge, to the right and to the left in turn. No hand on the top."
        }
        Check::Throw(n) => {
            for i in 0..n {
                let throw = if i % 2 == 0 { 5.0 } else { -5.0 };
                stage.contact(Hand, true, at, 0);
                stage.spin(speed(throw), at + 100 * MS);
                stage.contact(Hand, false, at + 200 * MS, 0);
                at = runs_out(&mut stage, throw, BRAKE, at + 200 * MS) + 300 * MS;
            }
            "Throws at 5 times the normal speed, to the right and to the left in turn, with a brake that rubs evenly."
        }
    };
    stage.run(at + 150 * MS);
    stage.finish(check.title(), about)
}

/// So many turns to the right. Says when they are over.
fn turns(stage: &mut Stage, many: u32, at: Micros) -> Micros {
    stage.spin(TURNS, at);
    let end = at + u64::from(many) * TURN;
    stage.spin(0, end);
    end
}
