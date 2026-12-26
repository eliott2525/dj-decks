use board_message::mixer::{Key, Level};

/// 64 lights, one bit for each: 8 x the number of the chip in the chain, plus its output. Two chips make one column and one
/// light more. The columns stand in the order of [`Orders::levels`](board_message::mixer::Orders::levels).
///
/// How many lights a column has. Copied from the DJM-A9, as the dB of each one.
pub const COLUMN: u32 = 15;
/// The lowest light of A and B, in dB: -30 to +12.
pub const STRIP_FROM: i16 = -30;
/// The lowest light of the room: -33 to +9.
pub const ROOM_FROM: i16 = -33;
/// From one light to the next, in dB.
pub const STEP: i16 = 3;
/// The light that says that the limiter of the room works.
pub const LIMITER: u32 = 63;

/// The light of a button, if it has one.
pub(crate) const fn light(key: Key) -> Option<u32> {
    match key {
        Key::CueA => Some(15),
        Key::CueB => Some(31),
        Key::Effect => Some(47),
        _ => None,
    }
}

/// The lights of the four columns. One is on when it is at least as loud as the light says.
pub fn columns(levels: [Level; 4]) -> u64 {
    let mut lights = 0;
    for (i, level) in levels.iter().enumerate() {
        let from = if i < 2 { STRIP_FROM } else { ROOM_FROM };
        // Half decibels above the lowest light.
        let above = i16::from(level.0) - 2 * (60 + from);
        if above >= 0 {
            let on = (above / (2 * STEP) + 1).unsigned_abs().min(COLUMN as u16);
            lights |= ((1 << on) - 1) << (16 * i);
        }
    }
    lights
}
