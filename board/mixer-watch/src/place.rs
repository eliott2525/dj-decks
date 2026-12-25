use board_message::mixer::PLACES;

/// So many of the converter's 4,096 codes are cut off at each end, because a real knob stops before its end. Bourns allows
/// 1% for the PTV09 and the PTA, which is 41. The converter adds at most 8.
pub const CUT: u16 = 61;
/// At rest, a measurement counts for one part in this many. That is an average over about 50 ms.
pub const SLOW: i32 = 64;
/// How far the measurements may lie beside the place, in codes, before that is a movement and not noise.
pub const CALM: i32 = 4;
/// This many codes further, a measurement counts whole.
const FULL: i32 = 8;
/// What is told changes when the place lies this far beside it: one and a half steps.
pub const BAND: i32 = 3 * ONE / 2;

/// So many measurements after its last change, what is told becomes the nearest step once more: 100 ms. Without this it could
/// stand at the edge of the band, and noise would push it over minutes later.
pub const REST: u8 = 250;

/// One code of the converter, and one step of what is told.
const ONE: i32 = 1 << 10;
/// What is left between the ends becomes the whole way again.
const STRETCH: i64 = ((PLACES as i64) << 20) / (PLACES - 2 * CUT) as i64 + 1;

/// Where one knob stands. A knob at rest gets a long average, so that its noise is no news. As soon as the measurements lie
/// beside the average on one side, they count more, and in a fast movement each one counts whole.
#[derive(Debug, Clone, Default)]
pub struct Place {
    before: [u16; 2],
    /// How many measurements there were, up to [`SLOW`].
    seen: i32,
    /// The average, in parts of a code.
    at: i32,
    /// How far the last few measurements lay beside it.
    beside: i32,
    told: u16,
    /// How many measurements are left until it is at rest.
    rest: u8,
}

impl Place {
    /// One measurement, from 0 to 4,095.
    pub fn look(&mut self, code: u16) {
        if self.seen == 0 {
            (self.before, self.at) = ([code; 2], i32::from(code) * ONE);
            (self.told, self.rest) = (nearest(stretched(self.at)), REST);
        }
        // The middle one of three: a single wrong measurement never counts.
        let [a, b] = self.before;
        self.before = [b, code];
        let middle = a.max(b).min(code).max(a.min(b));
        self.seen = (self.seen + 1).min(SLOW);

        let far = i32::from(middle) * ONE - self.at;
        self.beside += (far - self.beside) / 4;
        let faster = (self.beside.abs() - CALM * ONE).clamp(0, FULL * ONE);
        let slowly = far / self.seen;
        // Both parts together are never more than the whole way.
        let left = far - slowly;
        self.at += slowly + (i64::from(left) * i64::from(faster) / i64::from(FULL * ONE)) as i32;

        let place = stretched(self.at);
        // The ends are told exactly, and everything else only when it is a real difference.
        let end = place == 0 || place == i32::from(PLACES) * ONE;
        if end || (place - i32::from(self.told) * ONE).abs() >= BAND {
            let before = core::mem::replace(&mut self.told, nearest(place));
            if self.told != before {
                self.rest = REST;
            }
        } else if self.rest > 0 {
            self.rest -= 1;
            if self.rest == 0 {
                self.told = nearest(place);
            }
        }
    }

    pub fn told(&self) -> u16 {
        self.told
    }
}

/// From a code to a place, without the ends that a real knob doesn't reach. Both in parts of 1,024.
fn stretched(at: i32) -> i32 {
    let at = (at - i32::from(CUT) * ONE).max(0);
    ((i64::from(at) * STRETCH) >> 20).min(i64::from(PLACES) * i64::from(ONE)) as i32
}

fn nearest(place: i32) -> u16 {
    ((place + ONE / 2) / ONE) as u16
}
