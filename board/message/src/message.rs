use crate::Buttons;

/// Every message is exactly this long. It is also the most that one full-speed USB packet can hold.
pub const SIZE: usize = 64;
/// The first byte of every message, both ways. It goes up when a byte changes its meaning.
pub const VERSION: u8 = 1;
/// How many changes of the buttons each message repeats.
pub const KEPT: usize = 8;
/// The oldest age that fits, in microseconds: 16.7 seconds. An older change has no age any more.
pub const AGE_MAX: u32 = 0xff_fffe;
const NO_AGE: u32 = 0xff_ffff;
const NO_CHANGE: u32 = u32::MAX;

/// One button that went down or came up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    /// See [`Button::number`](crate::Button::number), or [`Key::number`](crate::mixer::Key::number) on the mixer's board. A
    /// number that whoever listens doesn't know is no fault.
    pub number: u8,
    pub down: bool,
    /// How long ago, in microseconds, counted back from [`Message::time`]. `None`: longer than [`AGE_MAX`].
    pub age: Option<u32>,
}

/// Single yes or no facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags(pub u8);

impl Flags {
    /// The hands were pretended by a program. A real board never sets this.
    pub const SIMULATED: u8 = 1;
    /// A wheel is connected, so its numbers mean something.
    pub const WHEEL: u8 = 2;
    /// The board started because its own program hung.
    pub const HUNG: u8 = 4;
    /// The board has heard nothing from the player for half a second.
    pub const ALONE: u8 = 8;

    pub fn has(self, flag: u8) -> bool {
        self.0 & flag != 0
    }
}

/// From the board to the player. All totals go round at their end, and only their difference counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Message {
    pub flags: Flags,
    /// Another number after each start of the board.
    pub boot: u16,
    /// Goes up by one with each message.
    pub number: u16,
    /// The last [`Orders::request`] that arrived, or 0.
    pub reply: u16,
    /// The clock of the board in microseconds. Everything in the message was true at this moment. It goes round after 71.6
    /// minutes.
    pub time: u32,
    /// How many times a button went down or came up since the board started.
    pub total: u32,
    /// What is down now.
    pub down: Buttons,
    /// The tempo slider, both of its tracks: 0 at the end that is joined to ground, 65,520 at the other.
    pub tempo: [u16; 2],
    /// Clicks of the Browse knob. Clockwise adds.
    pub browse: u16,
    /// How often a contact moved without a press: a worn button.
    pub ignored: u8,
    /// How often the Browse knob or the wheel made a step that can't be.
    pub bad_steps: u8,
    /// Steps of the wheel.
    pub wheel: u32,
    /// The last changes, the newest first.
    pub last: [Option<Change>; KEPT],
}

/// Why bytes are no message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreadable {
    Length(usize),
    Version(u8),
}

fn check(bytes: &[u8], size: usize) -> Result<(), Unreadable> {
    match bytes {
        _ if bytes.len() != size => Err(Unreadable::Length(bytes.len())),
        [VERSION, ..] => Ok(()),
        _ => Err(Unreadable::Version(bytes[0])),
    }
}

pub(crate) fn two(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

pub(crate) fn four(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

impl Message {
    pub fn write(&self) -> [u8; SIZE] {
        let mut out = [0; SIZE];
        out[0] = VERSION;
        out[1] = self.flags.0;
        out[2..4].copy_from_slice(&self.boot.to_le_bytes());
        out[4..6].copy_from_slice(&self.number.to_le_bytes());
        out[6..8].copy_from_slice(&self.reply.to_le_bytes());
        out[8..12].copy_from_slice(&self.time.to_le_bytes());
        out[12..16].copy_from_slice(&self.total.to_le_bytes());
        out[16..20].copy_from_slice(&self.down.0.to_le_bytes());
        out[20..22].copy_from_slice(&self.tempo[0].to_le_bytes());
        out[22..24].copy_from_slice(&self.tempo[1].to_le_bytes());
        out[24..26].copy_from_slice(&self.browse.to_le_bytes());
        out[26] = self.ignored;
        out[27] = self.bad_steps;
        out[28..32].copy_from_slice(&self.wheel.to_le_bytes());
        for (change, place) in self.last.iter().zip(out[32..].as_chunks_mut::<4>().0) {
            let four = change.map_or(NO_CHANGE, |c| {
                let age = c.age.filter(|age| *age <= AGE_MAX).unwrap_or(NO_AGE);
                u32::from(c.number & 31) | u32::from(c.down) << 7 | age << 8
            });
            *place = four.to_le_bytes();
        }
        out
    }

    pub fn read(bytes: &[u8]) -> Result<Message, Unreadable> {
        check(bytes, SIZE)?;
        let mut last = [None; KEPT];
        for (i, change) in last.iter_mut().enumerate() {
            let four = four(bytes, 32 + 4 * i);
            if four != NO_CHANGE {
                let age = four >> 8;
                *change = Some(Change {
                    number: four as u8 & 31,
                    down: four & 0x80 != 0,
                    age: (age != NO_AGE).then_some(age),
                });
            }
        }
        Ok(Message {
            flags: Flags(bytes[1]),
            boot: two(bytes, 2),
            number: two(bytes, 4),
            reply: two(bytes, 6),
            time: four(bytes, 8),
            total: four(bytes, 12),
            down: Buttons(four(bytes, 16)),
            tempo: [two(bytes, 20), two(bytes, 22)],
            browse: two(bytes, 24),
            ignored: bytes[26],
            bad_steps: bytes[27],
            wheel: four(bytes, 28),
            last,
        })
    }
}

/// From the player to the board. The lights show what the deck does, never what the finger did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Orders {
    /// A number that the board sends back at once, see [`Reader::ask`](crate::Reader::ask). 0 asks for nothing.
    pub request: u16,
    /// The light of each button that is on, by the number of the button.
    pub on: u16,
    /// The lights that blink. This counts more than `on`.
    pub blink: u16,
    /// No power for the chip that feels the hand. It learns what "no hand" is when the power comes back.
    pub touch_off: bool,
}

impl Orders {
    pub const SIZE: usize = 8;

    pub fn write(&self) -> [u8; Orders::SIZE] {
        let ([r0, r1], [o0, o1], [b0, b1]) =
            (self.request.to_le_bytes(), self.on.to_le_bytes(), self.blink.to_le_bytes());
        [VERSION, u8::from(self.touch_off), r0, r1, o0, o1, b0, b1]
    }

    pub fn read(bytes: &[u8]) -> Result<Orders, Unreadable> {
        check(bytes, Orders::SIZE)?;
        let touch_off = bytes[1] & 1 == 1;
        Ok(Orders { request: two(bytes, 2), on: two(bytes, 4), blink: two(bytes, 6), touch_off })
    }
}
