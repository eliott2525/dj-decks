/// How long a key can tremble after a change, in microseconds: Cherry gives 5 ms for the switch.
pub const KEY: u32 = 5_000;
/// The same for the push of the Browse knob: ALPS gives 10 ms.
pub const KNOB: u32 = 10_000;
/// After a change was told comes a pause. It is over when nothing moved for the time above and this.
pub const REST: u32 = 5_000;
/// Outside the pause, a release must hold for this long without a break before it counts. During the pause, a release and
/// a press must both hold for as long as the contact can tremble: a shorter one can be a part of the trembling.
pub const SURE: u32 = 3_000;
/// A change began at most this long before the contact held still. Longer trembling belongs to something else.
pub const FIRST_SIGN: u32 = 5_000;
/// During the pause, trembling that is this far apart doesn't belong together.
pub const CLOSE_BY: u32 = 2_000;
/// Outside the pause, this many equal looks make a change.
const LOOKS: u8 = 3;

/// One switch, from a trembling piece of metal to "down" and "up".
#[derive(Debug, Clone)]
pub struct Contact {
    trembles: u32,
    /// What the player was told.
    down: bool,
    /// What the metal does, since when, and for how many looks.
    now_down: bool,
    since: u32,
    looks: u8,
    /// The first sign of a change that isn't sure yet.
    sign: Option<u32>,
    /// The last movement of the pause, while it lasts.
    pause_from: Option<u32>,
    /// The sign came during the pause, where trembling is normal.
    normal: bool,
}

/// What one look at a contact showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Nothing,
    /// It is sure now, and it began at this moment.
    Changed(u32),
    /// The metal moved, and it was no press and no release.
    Ignored,
}

impl Contact {
    /// `trembles` is [`KEY`] or [`KNOB`]. `down` is how it stands when the board starts. It may be in the middle of a
    /// movement, so it begins with a pause.
    pub fn new(trembles: u32, now: u32, down: bool) -> Contact {
        let pause_from = Some(now);
        Contact { trembles, down, now_down: down, since: now, looks: LOOKS, sign: None, pause_from, normal: false }
    }

    pub fn is_down(&self) -> bool {
        self.down
    }

    /// One look, at `now` in microseconds. The clock may go round.
    pub fn look(&mut self, now: u32, down: bool) -> Look {
        self.pause_from = self.pause_from.filter(|from| now.wrapping_sub(*from) < self.trembles + REST);
        if down != self.now_down {
            (self.now_down, self.since, self.looks) = (down, now, 0);
            // As long as it trembles, the pause goes on.
            self.pause_from = self.pause_from.map(|_| now);
        }
        self.looks = (self.looks + 1).min(LOOKS);
        let held = now.wrapping_sub(self.since);
        let far = if self.pause_from.is_some() { CLOSE_BY } else { FIRST_SIGN };
        if down == self.down {
            return match self.sign {
                Some(_) if held >= far => {
                    self.sign = None;
                    if self.normal { Look::Nothing } else { Look::Ignored }
                }
                _ => Look::Nothing,
            };
        }
        let sign = *self.sign.get_or_insert_with(|| {
            self.normal = self.pause_from.is_some();
            now
        });
        // A press outside the pause is told at once. A release can wait: a loose contact must not press Cue twice.
        let sure = match self.pause_from {
            Some(_) => self.trembles,
            None if down => 0,
            None => SURE,
        };
        if self.looks < LOOKS || held < sure {
            return Look::Nothing;
        }
        // The first sign, unless this contact has been trembling for longer than any real press does.
        let began = if self.since.wrapping_sub(sign) > FIRST_SIGN { self.since } else { sign };
        (self.down, self.sign, self.pause_from) = (down, None, Some(now));
        Look::Changed(began)
    }
}
