/// A turning switch stands somewhere when it held for this long, in microseconds.
pub const HOLD: u32 = 20_000;
/// Between two of its places it says the old one, but not for longer than this: then its wire is broken.
pub const NOWHERE: u32 = 1_000_000;
/// How far the voltage may be from what it should be, in codes. The worst resistors make 30, and two places lie at least
/// 590 apart.
pub const NEAR: u16 = 150;

/// The most places that a switch can have.
pub const MOST: usize = 8;

/// The code of a place, counted from 0. The resistors from ground to 3.3 V are 1 kΩ, then 2 kΩ between two places, and
/// 1 kΩ. 47 kΩ from the wire to ground pull it to 0 where the switch touches nothing.
pub const fn nominal(place: u8, places: u8) -> u16 {
    let (below, all, pull) = (1000 * (2 * place as u64 + 1), 2000 * places as u64, 47_000);
    // The two resistors to ground side by side, against the ones above.
    let to_ground = below * pull / (below + pull);
    (4096 * to_ground / (to_ground + all - below)) as u16
}

/// A switch with several places, on one wire.
#[derive(Debug, Clone)]
pub struct Switch {
    places: u8,
    /// The code of each place. The chip would need long for these divisions.
    codes: [u16; MOST],
    /// Counted from 1. 0: not known.
    told: u8,
    /// Where it seems to stand, and since when.
    seems: u8,
    since: Option<u32>,
}

impl Switch {
    /// With at most [`MOST`] places.
    pub const fn new(places: u8) -> Switch {
        assert!(places as usize <= MOST);
        let (mut codes, mut i) = ([0; MOST], 0);
        while i < places {
            codes[i as usize] = nominal(i, places);
            i += 1;
        }
        Switch { places, codes, told: 0, seems: 0, since: None }
    }

    /// One measurement, at `now` in microseconds. The clock may go round.
    pub fn look(&mut self, now: u32, code: u16) {
        let mut places = (1..=self.places).zip(self.codes);
        let seems = places.find(|(_, right)| right.abs_diff(code) <= NEAR).map_or(0, |(place, _)| place);
        let since = *self.since.get_or_insert(now);
        if seems != self.seems {
            (self.seems, self.since) = (seems, Some(now));
        } else if now.wrapping_sub(since) >= if seems == 0 { NOWHERE } else { HOLD } {
            self.told = seems;
        }
    }

    /// Counted from 1. 0: the board doesn't know.
    pub fn told(&self) -> u8 {
        self.told
    }
}
