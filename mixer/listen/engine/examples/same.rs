//! The other half of `mixer/listen/check.js`: plays the same noise and the same moves through the mixer as this computer
//! compiles it, and prints the fingerprint of both outputs. The page must give the same one.
//!
//! The first line holds the names of all controls in their order.

use mixer_core::Control;
use mixer_listen::{block, controls, make, meters, range, render, turn};

/// The same simple row of numbers as in check.js.
struct Row(u32);

impl Row {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0) / 4_294_967_296.0
    }
}

fn play(rate: u32) -> u32 {
    let sound = make(rate);
    let (room, mut row, mut print) = (block(), Row(rate), 2_166_136_261_u32);
    // SAFETY: `make` reserved four pieces of `block()` frames, and nothing else in this program touches them meanwhile.
    let sound = unsafe { std::slice::from_raw_parts_mut(sound, 8 * room) };
    for control in [10, 11, 12, 13, 18, 19, 20] {
        turn(control, 0.8, 0.0);
    }
    for i in 0..(5 * rate as usize / 100) {
        let n = [128, 1, 77, 194][i % 4];
        for x in &mut sound[..4 * room] {
            *x = (row.next() * 2.0 - 1.0) as f32;
        }
        if i % 3 == 0 {
            let control = (row.next() * controls() as f64) as usize;
            let (low, high) = (range(control, 0), range(control, 2));
            turn(control, (low + (high - low) * row.next()) as f32, 0.0);
        }
        render(n);
        for out in [2, 3] {
            for x in &sound[2 * room * out..2 * room * out + 2 * n] {
                print = (print ^ x.to_bits()).wrapping_mul(16_777_619);
            }
        }
    }
    // SAFETY: `meters` gives 8 numbers that stay where they are until its next call.
    let lights = unsafe { std::slice::from_raw_parts(meters(), 8) };
    assert_eq!(lights[7] as usize, (f64::from(rate) * 0.0015).round() as usize);
    print
}

fn main() {
    println!("{}", Control::ALL.map(|c| format!("{c:?}")).join(" "));
    for rate in [44_100, 48_000, 96_000] {
        println!("{rate} {}", play(rate));
    }
}
