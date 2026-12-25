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

/// What is asked of a card: three blocks of 128 frames, for the outputs and for the inputs. With two, the card has only one
/// block of time when this program is late.
pub const BLOCK: usize = 128;
pub const BLOCKS: usize = 3;

/// Our mixer reads its knobs once in each block, and with longer blocks they are heard as steps: rule 123 of
/// `../SPEC.md`, measured there with 256 and 512 frames.
pub const LONGEST: usize = 256;

/// Whether such blocks may be asked for. `ours` is the real card; another one, for a test, may have longer blocks.
pub fn may_ask(block: usize, blocks: usize, ours: bool) -> Result<(), String> {
    let longest = if ours { LONGEST } else { 1024 };
    if (16..=longest).contains(&block) && (2..=16).contains(&blocks) {
        return Ok(());
    }
    let why = if ours { ". Our mixer isn't made for longer blocks" } else { "" };
    Err(format!("A block has 16 to {longest} frames, and there are 2 to 16 of them{why}"))
}

/// Whether one direction of a card took what was asked. A card may round it, and then nothing is played: with other blocks the
/// inputs and the outputs run apart, or the mixer is heard in steps.
pub fn took(way: &str, asked: [usize; 3], got: [usize; 3]) -> Result<(), String> {
    if asked == got {
        return Ok(());
    }
    let say = |[rate, block, all]: [usize; 3]| {
        format!("{rate} frames per second, {block} frames in a block and {all} in all blocks together")
    };
    Err(format!(
        "The {way} of the card would run with {}. Asked for were {}. Nothing is played. Another size may fit: see --block and \
         --blocks",
        say(got),
        say(asked)
    ))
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
    fn longer_blocks_than_the_mixer_is_made_for_are_not_asked_of_the_real_card() {
        assert_eq!(may_ask(BLOCK, BLOCKS, true), Ok(()));
        assert_eq!(may_ask(LONGEST, 2, true), Ok(()));
        for (block, blocks) in [(LONGEST + 1, 3), (512, 3), (15, 3), (0, 3), (128, 1), (128, 17)] {
            assert!(may_ask(block, blocks, true).is_err(), "{blocks} blocks of {block}");
        }
        assert_eq!((may_ask(512, 6, false), may_ask(1025, 6, false).is_err()), (Ok(()), true));
    }

    #[test]
    fn a_card_that_takes_other_blocks_than_asked_is_refused_with_both_numbers() {
        let asked = [48_000, 128, 384];
        assert_eq!(took("outputs", asked, asked), Ok(()));
        for (got, words) in [
            ([48_000, 144, 432], "144 frames in a block and 432 in all"),
            ([48_000, 128, 512], "128 frames in a block and 512 in all"),
            ([48_000, 256, 384], "256 frames in a block and 384 in all"),
            ([44_100, 128, 384], "44100 frames per second"),
            ([0, 0, 0], "0 frames in a block"),
        ] {
            let error = took("outputs", asked, got).unwrap_err();
            assert!(error.contains(words) && error.contains("128 frames in a block and 384 in all"), "{error}");
        }
    }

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
