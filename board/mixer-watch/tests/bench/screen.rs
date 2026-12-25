//! A pretended display: it takes the bytes of the bus as an SSD1309 does (data sheet, chapter 8 and 9), and keeps the dots.
use board_mixer_watch::{Byte, STRIPS, WIDTH};

pub struct Screen {
    pub dots: [[u8; WIDTH]; STRIPS],
    pub on: bool,
    pub contrast: u8,
    strip: usize,
    column: usize,
    message: Vec<u8>,
}

impl Screen {
    /// What was in its memory before, nobody knows.
    pub fn new() -> Screen {
        Screen { dots: [[0xa5; WIDTH]; STRIPS], on: false, contrast: 0x7f, strip: 0, column: 0, message: Vec::new() }
    }

    pub fn take(&mut self, byte: Byte) {
        self.message.push(byte.value);
        if !byte.last {
            return;
        }
        let message = std::mem::take(&mut self.message);
        match message[0] {
            0x40 => {
                for dots in &message[1..] {
                    self.dots[self.strip][self.column] = *dots;
                    // At the end of a strip it goes back to the first column of the same one.
                    self.column = (self.column + 1) % WIDTH;
                }
            }
            0x00 => self.words(&message[1..]),
            other => panic!("{other:#x} says neither words nor dots"),
        }
    }

    fn words(&mut self, words: &[u8]) {
        let mut words = words.iter().copied();
        while let Some(word) = words.next() {
            let mut value = || words.next().expect("a word without its value");
            match word {
                0x00..=0x0f => self.column = self.column & 0xf0 | usize::from(word),
                0x10..=0x17 => self.column = self.column & 0x0f | usize::from(word & 7) << 4,
                0x20 => assert_eq!(value(), 2, "one strip after the other"),
                0x40 | 0xa1 | 0xa4 | 0xa6 | 0xc8 => {}
                0x81 => self.contrast = value(),
                0xa8 => assert_eq!(value(), 63),
                0xd3 => assert_eq!(value(), 0),
                0xd5 | 0xd9 | 0xda => _ = value(),
                0xae | 0xaf => self.on = word == 0xaf,
                0xb0..=0xb7 => self.strip = usize::from(word & 7),
                other => panic!("a word that isn't in the data sheet: {other:#x}"),
            }
        }
    }

    /// 64 lines of 128 letters.
    pub fn picture(&self) -> String {
        let line = |y: usize| -> String {
            self.dots[y / 8].iter().map(|column| if column >> (y % 8) & 1 == 1 { '#' } else { '.' }).collect()
        };
        (0..8 * STRIPS).map(|y| line(y) + "\n").collect()
    }
}
