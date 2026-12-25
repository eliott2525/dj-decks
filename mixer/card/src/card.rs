//! What a sound card is to this program.

use crate::Nanos;
use crate::guard::Quiet;
use std::fmt;

/// How a card writes a number down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// 32 bits.
    S32,
    /// 24 bits in three bytes.
    S24,
}

impl Format {
    pub fn bytes(self) -> usize {
        match self {
            Format::S32 => 4,
            Format::S24 => 3,
        }
    }

    /// Writes the numbers as bytes, the lowest byte first. What can't be written is silence.
    pub fn write(self, from: Quiet<'_>, to: &mut [u8]) {
        for (to, x) in to.chunks_exact_mut(self.bytes()).zip(from.numbers()) {
            let x = f64::from(*x);
            match (self, to) {
                (Format::S32, [a, b, c, d]) => [*a, *b, *c, *d] = ((x * 2_147_483_648.0).round() as i32).to_le_bytes(),
                (Format::S24, [a, b, c]) => {
                    let [low, middle, high, _] = ((x * 8_388_608.0).round() as i32).to_le_bytes();
                    [*a, *b, *c] = [low, middle, high];
                }
                _ => (),
            }
        }
    }

    pub fn read(self, from: &[u8], to: &mut [f32]) {
        for (from, to) in from.chunks_exact(self.bytes()).zip(to) {
            *to = match *from {
                [a, b, c, d] => i32::from_le_bytes([a, b, c, d]) as f32 / 2_147_483_648.0,
                // One byte higher, so that the sign is where it belongs.
                [a, b, c] => i32::from_le_bytes([0, a, b, c]) as f32 / 2_147_483_648.0,
                _ => 0.0,
            };
        }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Format::S32 => "S32_LE",
            Format::S24 => "S24_3LE",
        })
    }
}

/// The card as it was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub name: String,
    /// The number of the maker and of the device, as Linux writes it. Empty when it isn't on USB.
    pub usb: String,
    pub ins: usize,
    pub outs: usize,
    /// Frames in one block, and how many blocks wait in the card. Both are the same for in and out.
    pub block: usize,
    pub blocks: usize,
    pub format: Format,
    /// Where the volume controls stand that Linux has for this card. They must not move on their own.
    pub volumes: Vec<String>,
    /// Not the card that this program is for. Every page then says so.
    pub other: bool,
}

impl Facts {
    /// Frames that wait in the card in front of a block that was just handed over.
    pub fn ahead(&self) -> usize {
        self.blocks.saturating_sub(1) * self.block
    }

    /// Frames in all blocks of the card together. A longer pause is a gap.
    pub fn buffer(&self) -> usize {
        self.blocks * self.block
    }
}

impl fmt::Display for Facts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { name, usb, ins, outs, block, blocks, format, .. } = self;
        let usb = if usb.is_empty() { "no USB number" } else { usb };
        write!(f, "{name} ({usb}), {ins} in and {outs} out, {format}, {blocks} blocks of {block}")
    }
}

/// Why a block didn't come or go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The driver reports a gap. The card starts again by itself, with silence.
    Gap,
    /// The card is gone.
    Gone,
}

/// One card with inputs and outputs that share a clock. It is used in turns: [`Card::read`], then [`Card::write`].
pub trait Card: Send {
    fn facts(&self) -> &Facts;

    /// Waits for the next block of the inputs, with all inputs of a frame next to each other. Says how many frames came.
    fn read(&mut self, input: &mut [f32]) -> Result<usize, Fault>;

    /// Hands over the next block of the outputs.
    fn write(&mut self, out: Quiet<'_>) -> Result<(), Fault>;

    /// After [`Fault::Gone`]: waits a moment and looks for the same card. It never takes another one.
    fn again(&mut self) -> bool;

    /// How many gaps the driver has reported: for the outputs, and for the inputs.
    fn gaps(&self) -> [u64; 2];

    /// A clock that never jumps back.
    fn now(&self) -> Nanos;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::Guard;

    #[test]
    fn both_formats_bring_back_what_went_in() {
        let mut guard = Guard::new();
        guard.open([true; 4]);
        for format in [Format::S32, Format::S24] {
            let sound = [0.1, -0.1, 0.0, 0.031_25, -1e-6, 0.05, -0.099_9, 1e-9];
            let (mut bytes, mut back) = (vec![0; 8 * format.bytes()], [0.0_f32; 8]);
            format.write(guard.pass(&mut sound.clone(), 4), &mut bytes);
            format.read(&bytes, &mut back);
            for (x, y) in sound.iter().zip(back) {
                assert!((x - y).abs() <= 0.6 / 8_388_608.0, "{format}: {x} came back as {y}");
            }
        }
        let mut full = [0.0; 1];
        Format::S24.read(&[0, 0, 0x80], &mut full);
        assert_eq!(full, [-1.0]);
    }
}
