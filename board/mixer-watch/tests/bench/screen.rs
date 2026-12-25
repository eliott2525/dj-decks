//! A pretended display: it takes bytes as an SSD1309 does (data sheet, chapter 8 and 9), and keeps the dots.
use board_mixer_watch::{Byte, STRIPS, WIDTH};

pub struct Screen {
    pub dots: [[u8; WIDTH]; STRIPS],
    pub on: bool,
    pub contrast: u8,
    /// How often it was switched off.
    pub offs: usize,
    strip: usize,
    column: usize,
    message: Vec<Byte>,
}

impl Screen {
    /// What was in its memory before, nobody knows.
    pub fn new() -> Screen {
        Screen {
            dots: [[0xa5; WIDTH]; STRIPS],
            on: false,
            contrast: 0x7f,
            offs: 0,
            strip: 0,
            column: 0,
            message: Vec::new(),
        }
    }

    pub fn take(&mut self, byte: Byte) {
        self.message.push(byte);
        if !byte.last {
            return;
        }
        let message = std::mem::take(&mut self.message);
        assert!(message.iter().all(|one| one.dots == byte.dots), "words and dots in one message");
        if !byte.dots {
            return self.words(message.iter().map(|word| word.value));
        }
        for dots in message {
            self.dots[self.strip][self.column] = dots.value;
            // At the end of a strip it goes back to the first column of the same one.
            self.column = (self.column + 1) % WIDTH;
        }
    }

    fn words(&mut self, mut words: impl Iterator<Item = u8>) {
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
                0xae => (self.on, self.offs) = (false, self.offs + 1),
                0xaf => self.on = true,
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
