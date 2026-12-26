use crate::message::{four, two};
use crate::{Change, Flags, SIZE, Unreadable};

/// The first byte of every message, both ways: the mixer's board, version 1. The button board of the player says 1 there, so
/// neither can be taken for the other.
pub const KIND: u8 = 0x81;
/// How many changes of the buttons each message repeats.
pub const KEPT: usize = 6;
/// How many knobs and sliders there are.
pub const KNOBS: usize = 16;
/// A knob stands somewhere from 0, the left end or the bottom, to this place.
pub const PLACES: u16 = 4095;
/// The oldest age that fits, in microseconds: 16.7 seconds.
pub const AGE_MAX: u32 = 0x7_fffd * AGE_STEP;
const AGE_STEP: u32 = 32;
const NO_AGE: u32 = 0x7_fffe;
const NO_CHANGE: u32 = 0xff_ffff;

/// Everything that gives a voltage: knobs with two ends, and the sliders. The numbers go over the cable, so they never change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Knob {
    GainA = 0,
    HighA = 1,
    MidA = 2,
    LowA = 3,
    FilterA = 4,
    SliderA = 5,
    GainB = 6,
    HighB = 7,
    MidB = 8,
    LowB = 9,
    FilterB = 10,
    SliderB = 11,
    /// The volume of the room.
    Main = 12,
    /// What the headphones play: Cue at the left end, the room at the right end.
    Blend = 13,
    /// The volume of the headphones.
    Phones = 14,
    /// `LEVEL/DEPTH` of the effect.
    Amount = 15,
}

impl Knob {
    pub const ALL: [Knob; KNOBS] = {
        use Knob::*;
        [
            GainA, HighA, MidA, LowA, FilterA, SliderA, GainB, HighB, MidB, LowB, FilterB, SliderB, Main, Blend,
            Phones, Amount,
        ]
    };

    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn from_number(number: u8) -> Option<Knob> {
        Knob::ALL.get(usize::from(number)).copied()
    }

    /// As it is written on the panel, with its channel.
    pub fn name(self) -> &'static str {
        match self {
            Knob::GainA => "Gain A",
            Knob::HighA => "High A",
            Knob::MidA => "Mid A",
            Knob::LowA => "Low A",
            Knob::FilterA => "Filter A",
            Knob::SliderA => "Slider A",
            Knob::GainB => "Gain B",
            Knob::HighB => "High B",
            Knob::MidB => "Mid B",
            Knob::LowB => "Low B",
            Knob::FilterB => "Filter B",
            Knob::SliderB => "Slider B",
            Knob::Main => "Main volume",
            Knob::Blend => "Blend",
            Knob::Phones => "Headphones",
            Knob::Amount => "LEVEL/DEPTH",
        }
    }
}

/// Everything that is down or up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Key {
    CueA = 0,
    CueB = 1,
    /// `ON/OFF` of the effect.
    Effect = 2,
    Tap = 3,
    /// `BEAT ◀`
    Shorter = 4,
    /// `BEAT ▶`
    Longer = 5,
    /// The TIME knob, pushed. Only if it can be.
    Time = 6,
}

impl Key {
    pub const ALL: [Key; 7] = [Key::CueA, Key::CueB, Key::Effect, Key::Tap, Key::Shorter, Key::Longer, Key::Time];

    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn from_number(number: u8) -> Option<Key> {
        Key::ALL.into_iter().find(|key| key.number() == number)
    }

    /// As it is written on the panel.
    pub fn name(self) -> &'static str {
        match self {
            Key::CueA => "Cue A",
            Key::CueB => "Cue B",
            Key::Effect => "ON/OFF",
            Key::Tap => "TAP",
            Key::Shorter => "BEAT <",
            Key::Longer => "BEAT >",
            Key::Time => "TIME",
        }
    }
}

/// Where the two turning switches stand, counted from 1 at the left end. 0: the board doesn't know, or there is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Choice {
    /// Which effect: 1 is the echo, 2 the reverb.
    pub effect: u8,
    /// Which channel: 1 is A, 2 is B, 3 is both.
    pub channel: u8,
}

/// From the board to the mixer. All totals go round at their end, and only their difference counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Message {
    /// [`Flags::SIMULATED`], [`Flags::HUNG`] and [`Flags::ALONE`] as on the button board. [`Flags::WHEEL`] says here that
    /// the converter answers, so the places of the knobs mean something.
    pub flags: Flags,
    /// Another number after each start of the board.
    pub boot: u16,
    /// Goes up by one with each message.
    pub number: u16,
    /// The last [`Orders::request`] that arrived, or 0.
    pub reply: u16,
    /// The clock of the board in microseconds. Everything in the message was true at this moment.
    pub time: u32,
    /// How many times a button went down or came up since the board started.
    pub total: u32,
    /// What is down now, one bit for each [`Key`].
    pub down: u16,
    /// Clicks of the TIME knob, which has no ends. Clockwise adds.
    pub turns: u16,
    /// Where each [`Knob`] stands, from 0 to [`PLACES`].
    pub places: [u16; KNOBS],
    /// How often a contact moved without a press, or the TIME knob made a step that can't be.
    pub ignored: u8,
    pub choice: Choice,
    /// The last changes, the newest first. Their ages go over the cable in steps of 32 µs, and none is above [`AGE_MAX`].
    pub last: [Option<Change>; KEPT],
}

fn check(bytes: &[u8], size: usize) -> Result<(), Unreadable> {
    match bytes {
        _ if bytes.len() != size => Err(Unreadable::Length(bytes.len())),
        [KIND, ..] => Ok(()),
        _ => Err(Unreadable::Version(bytes[0])),
    }
}

impl Message {
    pub fn write(&self) -> [u8; SIZE] {
        let mut out = [0; SIZE];
        out[0] = KIND;
        out[1] = self.flags.0;
        out[2..4].copy_from_slice(&self.boot.to_le_bytes());
        out[4..6].copy_from_slice(&self.number.to_le_bytes());
        out[6..8].copy_from_slice(&self.reply.to_le_bytes());
        out[8..12].copy_from_slice(&self.time.to_le_bytes());
        out[12..16].copy_from_slice(&self.total.to_le_bytes());
        out[16..18].copy_from_slice(&self.down.to_le_bytes());
        out[18..20].copy_from_slice(&self.turns.to_le_bytes());
        // Two places fill three bytes, the lower bits first.
        for (pair, to) in self.places.as_chunks::<2>().0.iter().zip(out[20..44].as_chunks_mut::<3>().0) {
            let both = u32::from(pair[0].min(PLACES)) | u32::from(pair[1].min(PLACES)) << 12;
            to.copy_from_slice(&both.to_le_bytes()[..3]);
        }
        out[44] = self.ignored;
        out[45] = self.choice.effect & 15 | self.choice.channel << 4;
        for (change, to) in self.last.iter().zip(out[46..].as_chunks_mut::<3>().0) {
            let three = change.map_or(NO_CHANGE, |c| {
                let age = c.age.filter(|age| *age <= AGE_MAX).map_or(NO_AGE, |age| age / AGE_STEP);
                u32::from(c.number & 15) | u32::from(c.down) << 4 | age << 5
            });
            to.copy_from_slice(&three.to_le_bytes()[..3]);
        }
        out
    }

    pub fn read(bytes: &[u8]) -> Result<Message, Unreadable> {
        check(bytes, SIZE)?;
        let three = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], 0]);
        let mut places = [0; KNOBS];
        for (i, pair) in places.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let both = three(20 + 3 * i);
            *pair = [both as u16 & PLACES, (both >> 12) as u16];
        }
        let mut last = [None; KEPT];
        for (i, change) in last.iter_mut().enumerate() {
            let three = three(46 + 3 * i);
            if three != NO_CHANGE {
                let age = three >> 5;
                *change = Some(Change {
                    number: three as u8 & 15,
                    down: three & 16 != 0,
                    age: (age < NO_AGE).then_some(age * AGE_STEP),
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
            down: two(bytes, 16),
            turns: two(bytes, 18),
            places,
            ignored: bytes[44],
            choice: Choice { effect: bytes[45] & 15, channel: bytes[45] >> 4 },
            last,
        })
    }
}

/// How loud something is, for a column of lights: half decibels above -60 dB. 0 is dark, 120 is 0 dB, the loudest peak of
/// one track with everything in the middle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord)]
pub struct Level(pub u8);

/// From the mixer to the board: what the lights and the small display show. The board only shows it, and never decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Orders {
    /// A number that the board sends back at once. 0 asks for nothing.
    pub request: u16,
    /// The light of each button that is on, by [`Key::number`].
    pub on: u16,
    /// The lights that blink. This counts more than `on`.
    pub blink: u16,
    /// Channel A and B before their sliders, then the left and the right side of the room.
    pub levels: [Level; 4],
    /// How much the limiter of the room takes away, in half decibels.
    pub held: u8,
    /// Which effect and which channel, as in [`Choice`].
    pub choice: Choice,
    /// The place of the echo time in the list of beats, counted from 1. 0 is a time beside the beats, or an effect without.
    pub beat: u8,
    /// The tempo in tenths of a beat per minute.
    pub tempo: u16,
    /// The time of the effect in milliseconds.
    pub time: u16,
}

impl Orders {
    pub const SIZE: usize = 20;

    pub fn write(&self) -> [u8; Orders::SIZE] {
        let mut out = [0; Orders::SIZE];
        out[0] = KIND;
        out[2..4].copy_from_slice(&self.request.to_le_bytes());
        out[4..6].copy_from_slice(&self.on.to_le_bytes());
        out[6..8].copy_from_slice(&self.blink.to_le_bytes());
        out[8..12].copy_from_slice(&self.levels.map(|level| level.0));
        out[12] = self.held;
        out[13] = self.choice.effect & 15 | self.choice.channel << 4;
        out[14] = self.beat;
        out[16..18].copy_from_slice(&self.tempo.to_le_bytes());
        out[18..20].copy_from_slice(&self.time.to_le_bytes());
        out
    }

    pub fn read(bytes: &[u8]) -> Result<Orders, Unreadable> {
        check(bytes, Orders::SIZE)?;
        Ok(Orders {
            request: two(bytes, 2),
            on: two(bytes, 4),
            blink: two(bytes, 6),
            levels: [bytes[8], bytes[9], bytes[10], bytes[11]].map(Level),
            held: bytes[12],
            choice: Choice { effect: bytes[13] & 15, channel: bytes[13] >> 4 },
            beat: bytes[14],
            tempo: two(bytes, 16),
            time: two(bytes, 18),
        })
    }
}
