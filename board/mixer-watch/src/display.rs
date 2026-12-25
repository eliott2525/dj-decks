use board_message::mixer::{Choice, Orders};

/// The small display: 128 x 64 dots, with the chip SSD1309 and I2C. An SSD1306 understands the same words.
pub const WIDTH: usize = 128;
/// It takes its picture in 8 strips of 8 dots each. The lowest bit of a byte is the upper dot.
pub const STRIPS: usize = 8;
/// Its address on the bus.
pub const ADDRESS: u8 = 0x3c;
/// After its power came, it gets this long before the first word, in microseconds.
const WAKE: u32 = 100_000;
/// When it didn't answer, it is asked again after this long.
const AGAIN: u32 = 1_000_000;
/// A picture that stays for this long gets dark, because it would burn into the display: 10 minutes.
pub const TIRED: u32 = 600_000_000;
const BRIGHT: u8 = 0x7f;
const DIM: u8 = 0x08;

/// These bytes say what the next ones are.
const WORDS: u8 = 0x00;
const DOTS: u8 = 0x40;
/// What it needs once (SSD1309, chapter 9 and 10): off, 64 lines from the first one, strips one after the other, the picture
/// turned so that the flat cable points to the DJ, the wiring of the glass, and on.
const BEGIN: [u8; 20] = [
    WORDS, 0xae, 0xd5, 0xa0, 0xa8, 0x3f, 0xd3, 0x00, 0x40, 0x20, 0x02, 0xa1, 0xc8, 0xda, 0x12, 0xd9, 0x25, 0xa4, 0xa6,
    0xaf,
];

/// The beats in the order of [`Orders::beat`].
const BEATS: [&str; 8] = ["1/16", "1/8", "1/4", "1/2", "3/4", "1", "2", "4"];

/// Everything that the display shows. `None`: the mixer is silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Picture {
    choice: Choice,
    beat: u8,
    tempo: u16,
    time: u16,
}

/// One byte for the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Byte {
    pub value: u8,
    /// The message ends with it.
    pub last: bool,
}

/// Says byte by byte what goes to the display, so the chip never waits for the bus.
#[derive(Debug, Clone)]
pub struct Display {
    /// Not before this moment, once `wait` is set.
    from: u32,
    wait: Option<u32>,
    begun: bool,
    bright: Option<u8>,
    picture: Option<Option<Picture>>,
    changed: u32,
    tired: bool,
    /// One bit for each strip that isn't shown yet.
    open: u8,
    /// The strip whose dots come next, after its place was told.
    strip: Option<usize>,
    message: [u8; WIDTH + 1],
    size: usize,
    at: usize,
}

impl Default for Display {
    fn default() -> Display {
        Display {
            from: 0,
            wait: None,
            begun: false,
            bright: None,
            picture: None,
            changed: 0,
            tired: false,
            open: 0,
            strip: None,
            message: [0; WIDTH + 1],
            size: 0,
            at: 0,
        }
    }
}

impl Display {
    /// The next byte, if there is something to say. `told` is what the mixer said last, or `None` when it is silent.
    pub fn next(&mut self, now: u32, told: Option<&Orders>) -> Option<Byte> {
        let wait = *self.wait.get_or_insert_with(|| {
            self.from = now;
            WAKE
        });
        if wait > 0 {
            if now.wrapping_sub(self.from) < wait {
                return None;
            }
            self.wait = Some(0);
        }
        if self.at == self.size {
            self.more(now, told)?;
        }
        let value = *self.message.get(self.at)?;
        self.at += 1;
        Some(Byte { value, last: self.at == self.size })
    }

    /// It didn't answer. It may not be there, or may have lost its power, so everything begins again.
    pub fn failed(&mut self, now: u32) {
        *self = Display { from: now, wait: Some(AGAIN), ..Display::default() };
    }

    fn more(&mut self, now: u32, told: Option<&Orders>) -> Option<()> {
        if !self.begun {
            self.begun = true;
            return self.say(&BEGIN);
        }
        if let Some(strip) = self.strip.take() {
            self.message[0] = DOTS;
            let dots = draw(self.picture.flatten().as_ref(), strip);
            self.message[1..].copy_from_slice(&dots);
            (self.size, self.at) = (WIDTH + 1, 0);
            return Some(());
        }
        let picture = told.map(|o| Picture { choice: o.choice, beat: o.beat, tempo: o.tempo, time: o.time });
        if self.picture != Some(picture) {
            (self.picture, self.open, self.changed, self.tired) = (Some(picture), u8::MAX, now, false);
        }
        self.tired |= now.wrapping_sub(self.changed) >= TIRED;
        let bright = if self.tired { DIM } else { BRIGHT };
        if self.bright.replace(bright) != Some(bright) {
            return self.say(&[WORDS, 0x81, bright]);
        }
        let strip = self.open.trailing_zeros();
        if strip as usize >= STRIPS {
            return None;
        }
        self.open &= !(1 << strip);
        self.strip = Some(strip as usize);
        // The strip, and its first column in two halves.
        self.say(&[WORDS, 0xb0 | strip as u8, 0x00, 0x10])
    }

    fn say(&mut self, words: &[u8]) -> Option<()> {
        self.message.get_mut(..words.len())?.copy_from_slice(words);
        (self.size, self.at) = (words.len(), 0);
        Some(())
    }
}

/// One strip of the picture:
///
/// ```text
/// ECHO        128.0
/// 1/4   [1/2]   3/4
/// A          234 ms
/// ```
fn draw(picture: Option<&Picture>, strip: usize) -> [u8; WIDTH] {
    let mut paper = Paper { top: 8 * strip, dots: [0; WIDTH] };
    let Some(Picture { choice, beat, tempo, time }) = picture else {
        paper.write("NO MIXER", Side::Middle, 25, 2);
        return paper.dots;
    };
    paper.write(["", "ECHO", "REVERB"].get(usize::from(choice.effect)).unwrap_or(&"-"), Side::Left, 0, 2);
    if *tempo > 0 {
        paper.write(Number::new(*tempo, true).text(), Side::Right, 0, 2);
    }
    if let Some(i) = usize::from(*beat).checked_sub(1).filter(|i| *i < BEATS.len()) {
        paper.write(BEATS[i], Side::Middle, 25, 2);
        // The chosen one is dark on a bright field, between its neighbours.
        paper.turn(38..90, 21..43);
        paper.write(BEATS.get(i.wrapping_sub(1)).unwrap_or(&""), Side::Left, 28, 1);
        paper.write(BEATS.get(i + 1).unwrap_or(&""), Side::Right, 28, 1);
    }
    paper.write(["", "A", "B", "A+B"].get(usize::from(choice.channel)).unwrap_or(&"-"), Side::Left, 50, 2);
    if *time > 0 {
        let number = Number::new(*time, false);
        paper.write_before(number.text(), 26, 50);
        paper.write("ms", Side::Right, 50, 2);
    }
    paper.dots
}

#[derive(Clone, Copy)]
enum Side {
    Left,
    Middle,
    Right,
}

struct Paper {
    /// The first line of this strip in the whole picture.
    top: usize,
    dots: [u8; WIDTH],
}

impl Paper {
    /// `line` is the upper edge. Letters are 5 x 7 dots, `size` times as large.
    fn write(&mut self, text: &str, side: Side, line: usize, size: usize) {
        let free = WIDTH.saturating_sub(wide(text, size));
        let from = match side {
            Side::Left => 0,
            Side::Middle => free / 2,
            Side::Right => free,
        };
        self.put(text, from, line, size);
    }

    /// Large, at the right side, with room for so many dots behind it.
    fn write_before(&mut self, text: &str, room: usize, line: usize) {
        self.put(text, WIDTH.saturating_sub(wide(text, 2) + room), line, 2);
    }

    fn put(&mut self, text: &str, from: usize, line: usize, size: usize) {
        let mut left = from;
        for letter in text.bytes() {
            let (columns, shape) = shape(letter);
            for x in 0..columns * size {
                for y in self.top.max(line)..(self.top + 8).min(line + 7 * size) {
                    let dot = shape[(y - line) / size] >> (columns - 1 - x / size) & 1;
                    if let Some(column) = self.dots.get_mut(left + x) {
                        *column |= dot << (y - self.top);
                    }
                }
            }
            left += (columns + 1) * size;
        }
    }

    /// Bright becomes dark, and dark bright.
    fn turn(&mut self, columns: core::ops::Range<usize>, lines: core::ops::Range<usize>) {
        for y in self.top.max(lines.start)..(self.top + 8).min(lines.end) {
            for column in &mut self.dots[columns.clone()] {
                *column ^= 1 << (y - self.top);
            }
        }
    }
}

/// How many dots a text needs, without the gap behind it.
fn wide(text: &str, size: usize) -> usize {
    let all: usize = text.bytes().map(|letter| (shape(letter).0 + 1) * size).sum();
    all.saturating_sub(size)
}

/// A number as text, without memory from anywhere.
struct Number {
    digits: [u8; 6],
    from: usize,
}

impl Number {
    /// With `tenths`, the last digit stands behind a point.
    fn new(number: u16, tenths: bool) -> Number {
        let mut out = Number { digits: [b'0'; 6], from: 6 };
        let mut left = number;
        while left > 0 || out.from > if tenths { 3 } else { 5 } {
            out.from -= 1;
            if tenths && out.from == 4 {
                out.digits[4] = b'.';
                continue;
            }
            out.digits[out.from] = b'0' + (left % 10) as u8;
            left /= 10;
        }
        out
    }

    fn text(&self) -> &str {
        core::str::from_utf8(&self.digits[self.from..]).unwrap_or("")
    }
}

/// How many columns a letter has, and its lines from the top. The left dot is the highest bit of the columns.
#[rustfmt::skip]
const fn shape(letter: u8) -> (usize, [u8; 7]) {
    match letter {
        b'0' => (5, [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110]),
        b'1' => (5, [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
        b'2' => (5, [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111]),
        b'3' => (5, [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110]),
        b'4' => (5, [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010]),
        b'5' => (5, [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110]),
        b'6' => (5, [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110]),
        b'7' => (5, [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000]),
        b'8' => (5, [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110]),
        b'9' => (5, [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100]),
        b'A' => (5, [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
        b'B' => (5, [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110]),
        b'C' => (5, [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110]),
        b'E' => (5, [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111]),
        b'H' => (5, [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
        b'I' => (3, [0b111, 0b010, 0b010, 0b010, 0b010, 0b010, 0b111]),
        b'M' => (5, [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001]),
        b'N' => (5, [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001]),
        b'O' => (5, [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
        b'R' => (5, [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001]),
        b'V' => (5, [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100]),
        b'X' => (5, [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001]),
        b'm' => (5, [0, 0, 0b11010, 0b10101, 0b10101, 0b10101, 0b10101]),
        b's' => (5, [0, 0, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110]),
        b'/' => (4, [0b0001, 0b0001, 0b0010, 0b0010, 0b0100, 0b0100, 0b1000]),
        b'+' => (5, [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0]),
        b'-' => (5, [0, 0, 0, 0b11111, 0, 0, 0]),
        b'.' => (2, [0, 0, 0, 0, 0, 0b11, 0b11]),
        _ => (3, [0; 7]),
    }
}
