use crate::pins::WHEEL_COUNTS_BACKWARDS;

/// One turn of the wheel, in steps of the sensor: 14 bits.
pub const TURN: u16 = 1 << 14;
/// After this many looks in a row without an answer, there is no wheel: 5 ms.
const LOST: u8 = 50;
/// The total is the average of this many looks, because a single angle trembles by a few steps.
const COUNT: usize = 8;

/// The wheel: a sensor that says the angle, from 0 to 16,383. Here it becomes a total that never jumps.
#[derive(Debug, Clone, Default)]
pub struct Angle {
    last: Option<u16>,
    silent: u8,
    /// The totals after the last looks, the newest at `next - 1`.
    recent: [u32; COUNT],
    next: usize,
}

impl Angle {
    /// One look. `None`: the sensor didn't answer, or its answer was damaged.
    pub fn look(&mut self, angle: Option<u16>) {
        let Some(angle) = angle.map(|a| if WHEEL_COUNTS_BACKWARDS { TURN - a % TURN } else { a } % TURN) else {
            self.silent = (self.silent + 1).min(LOST);
            if self.silent == LOST {
                // It may turn while nobody sees it. That way is lost, and must not come as one big jump later.
                self.last = None;
            }
            return;
        };
        self.silent = 0;
        let newest = self.newest();
        match self.last.replace(angle) {
            Some(last) => {
                // The short way round. The long one would need thousands of turns a second.
                let steps = (angle.wrapping_sub(last) << 2) as i16 >> 2;
                self.recent[self.next] = newest.wrapping_add_signed(i32::from(steps));
                self.next = (self.next + 1) % COUNT;
            }
            // The total begins again where it was.
            None => self.recent = [self.total(); COUNT],
        }
    }

    pub fn is_there(&self) -> bool {
        self.last.is_some()
    }

    fn newest(&self) -> u32 {
        self.recent[(self.next + COUNT - 1) % COUNT]
    }

    /// Goes round at 2³².
    pub fn total(&self) -> u32 {
        let newest = self.newest();
        let ahead: i32 = self.recent.iter().map(|r| newest.wrapping_sub(*r) as i32).sum();
        newest.wrapping_add_signed(-((ahead + COUNT as i32 / 2) >> COUNT.ilog2()))
    }
}

/// The words that go to an AS5048A and come back. An AS5047P understands the same ones. It always answers the question
/// before.
#[derive(Debug, Clone, Default)]
pub struct Sensor {
    /// What it was asked last.
    asked: Asked,
    /// It says that it didn't understand something. It repeats that in each answer until its list of errors was read.
    upset: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Asked {
    #[default]
    Nothing,
    Angle,
    Errors,
}

impl Sensor {
    /// What to send now. While it goes out, the answer to the last question comes in.
    pub fn question(&self) -> u16 {
        // The upper bit makes the number of ones even, the next one means reading, and the rest is an address.
        if self.upset { 0x4001 } else { 0xffff }
    }

    /// The word that came in. Gives the angle, when it was one.
    pub fn answer(&mut self, word: u16) -> Option<u16> {
        let asked = core::mem::replace(&mut self.asked, if self.upset { Asked::Errors } else { Asked::Angle });
        let whole = word.count_ones().is_multiple_of(2);
        let error = whole && word & 0x4000 != 0;
        // Right after its errors were asked for, the answer still belongs to the question before that.
        self.upset = error && asked == Asked::Angle && !self.upset;
        (asked == Asked::Angle && whole && !error).then_some(word & 0x3fff)
    }
}
