//! Everything that a hand can turn, slide or press.

/// The two inputs. A player is plugged into each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Channel {
    A,
    B,
}

impl Channel {
    pub const ALL: [Channel; 2] = [Channel::A, Channel::B];
}

/// A control of the mixer. [`Control::range`] says which numbers it takes. A knob with a middle goes from -1 to 1, a
/// slider and a knob without a middle from 0 to 1, and a switch is 0 or 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Control {
    /// How loud a track enters the mixer. Knob with a middle.
    Gain(Channel),
    /// The bass. Knob with a middle.
    Low(Channel),
    /// The middle sounds. Knob with a middle.
    Mid(Channel),
    /// The treble. Knob with a middle.
    High(Channel),
    /// Left takes the treble away, right takes the bass away. Knob with a middle.
    Filter(Channel),
    /// How loud a channel is in the room.
    Slider(Channel),
    /// Puts a channel in the headphones. Switch.
    Cue(Channel),
    /// Sends a channel into the echo. Switch.
    Echo(Channel),
    /// Sends a channel into the reverb. Switch.
    Reverb(Channel),
    /// What the headphones play: 0 is the cued channels, 1 is the room.
    Blend,
    /// The volume of the headphones.
    Phones,
    /// The volume of the room.
    Main,
    /// How much echo.
    EchoAmount,
    /// The time between two echoes, in beats: from 1/16 to 4.
    EchoBeats,
    /// How much reverb.
    ReverbAmount,
    /// How long the reverb rings.
    ReverbLength,
    /// The speed of the music in beats per minute: from 40 to 250. It only sets the time of the echo.
    Tempo,
    /// A setting: how strongly the filter lifts the sounds at its edge.
    Resonance,
    /// A setting: 1 when the three EQ knobs remove their part completely at the left end, 0 when they stop at -26 dB.
    Kill,
}

/// How many controls there are.
pub(crate) const COUNT: usize = 28;

impl Control {
    /// All of them.
    pub const ALL: [Control; COUNT] = {
        use Channel::{A, B};
        use Control::*;
        [
            Gain(A),
            Gain(B),
            Low(A),
            Low(B),
            Mid(A),
            Mid(B),
            High(A),
            High(B),
            Filter(A),
            Filter(B),
            Slider(A),
            Slider(B),
            Cue(A),
            Cue(B),
            Echo(A),
            Echo(B),
            Reverb(A),
            Reverb(B),
            Blend,
            Phones,
            Main,
            EchoAmount,
            EchoBeats,
            ReverbAmount,
            ReverbLength,
            Tempo,
            Resonance,
            Kill,
        ]
    };

    /// Its place in [`Control::ALL`].
    pub(crate) fn number(self) -> usize {
        use Control::*;
        let of = |c: Channel| usize::from(c == Channel::B);
        match self {
            Gain(c) => of(c),
            Low(c) => 2 + of(c),
            Mid(c) => 4 + of(c),
            High(c) => 6 + of(c),
            Filter(c) => 8 + of(c),
            Slider(c) => 10 + of(c),
            Cue(c) => 12 + of(c),
            Echo(c) => 14 + of(c),
            Reverb(c) => 16 + of(c),
            Blend => 18,
            Phones => 19,
            Main => 20,
            EchoAmount => 21,
            EchoBeats => 22,
            ReverbAmount => 23,
            ReverbLength => 24,
            Tempo => 25,
            Resonance => 26,
            Kill => 27,
        }
    }

    /// The lowest number, the number that a new mixer starts with, and the highest one. A new mixer is silent: the sliders
    /// and all volumes start at 0.
    pub fn range(self) -> (f32, f32, f32) {
        use Control::*;
        match self {
            Gain(_) | Low(_) | Mid(_) | High(_) | Filter(_) => (-1.0, 0.0, 1.0),
            Slider(_) | Cue(_) | Echo(_) | Reverb(_) => (0.0, 0.0, 1.0),
            Blend | Phones | Main | EchoAmount | ReverbAmount => (0.0, 0.0, 1.0),
            ReverbLength => (0.0, 0.5, 1.0),
            Resonance => (0.0, 0.4, 1.0),
            Kill => (0.0, 1.0, 1.0),
            EchoBeats => (0.0625, 0.5, 4.0),
            Tempo => (40.0, 120.0, 250.0),
        }
    }

    /// Whether it only knows on and off. Everything from 0.5 is on.
    pub fn is_switch(self) -> bool {
        use Control::*;
        matches!(self, Cue(_) | Echo(_) | Reverb(_) | Kill)
    }

    /// The number as the mixer uses it: inside the range, or nothing when it isn't a number at all.
    pub(crate) fn clean(self, value: f32) -> Option<f64> {
        let (lowest, _, highest) = self.range();
        if value.is_nan() {
            return None;
        }
        let v = f64::from(value.clamp(lowest, highest));
        Some(if self.is_switch() { f64::from(u8::from(v >= 0.5)) } else { v })
    }
}

/// A control stands somewhere else from now on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Move {
    pub control: Control,
    pub value: f32,
    /// The output frame from which it counts. The mixer looks at its controls once per step, so it takes effect at the first
    /// step that starts at this frame or later. A moment that has passed counts from the next step.
    pub at: u64,
}

/// How many moves can wait in the mixer. One more is given back, and the sender tries again later.
pub const ROOM: usize = 256;

/// The moves that wait, in the order in which they came.
#[derive(Debug, Clone)]
pub(crate) struct Waiting {
    moves: [Option<Move>; ROOM],
    first: usize,
    count: usize,
}

impl Waiting {
    pub(crate) fn new() -> Self {
        Self { moves: [None; ROOM], first: 0, count: 0 }
    }

    pub(crate) fn add(&mut self, m: Move) -> Result<(), Move> {
        if self.count == ROOM {
            return Err(m);
        }
        let place = (self.first + self.count) % ROOM;
        if let Some(slot) = self.moves.get_mut(place) {
            *slot = Some(m);
            self.count += 1;
        }
        Ok(())
    }

    /// The first one that waits, when its moment has come. A move never overtakes one that was sent before it.
    pub(crate) fn due(&mut self, now: u64) -> Option<Move> {
        if self.count == 0 {
            return None;
        }
        let m = (*self.moves.get(self.first)?)?;
        if m.at > now {
            return None;
        }
        self.first = (self.first + 1) % ROOM;
        self.count -= 1;
        Some(m)
    }
}

/// A hand never finds the middle or the end of a knob exactly, and a worn knob shakes a little. So 2% on each side of the
/// middle count as the middle, and the last 1% as the end.
const MIDDLE: f64 = 0.02;
const END: f64 = 0.01;

/// Where a knob with a middle stands: -1, 0 and 1 are exact.
pub(crate) fn knob(v: f64) -> f64 {
    let far = ((v.abs() - MIDDLE) / (1.0 - MIDDLE - END)).clamp(0.0, 1.0);
    if v < 0.0 { -far } else { far }
}

/// Where a slider or a knob without a middle stands: 0 and 1 are exact.
pub(crate) fn slide(v: f64) -> f64 {
    ((v - END) / (1.0 - 2.0 * END)).clamp(0.0, 1.0)
}

/// The volume of a slider: the square of its place. Halfway is -12 dB.
pub(crate) fn taper(place: f64) -> f64 {
    place * place
}

/// The fourth root of the volume that a knob with a middle gives, from nothing over unchanged to `most` dB.
///
/// Halfway to the left is -12 dB. To the right, each part of the way adds the same number of dB. Both sides meet in the
/// middle with the same slope. The fourth root, because the EQ has four steps and each takes one root.
pub(crate) fn root(place: f64, most: f64) -> f64 {
    if place > 0.0 {
        return crate::math::from_db(place * most * 0.25);
    }
    let x = 1.0 + place;
    // The slope of the right side, in the middle: most dB per way, over 4 roots, as a factor.
    let slope = most * 0.25 * 0.115_129_254_649_702_3;
    x * (1.0 + (1.0 - slope) * (1.0 - x))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_control_is_in_the_list_once_and_starts_inside_its_range() {
        for (i, c) in Control::ALL.iter().enumerate() {
            assert_eq!(c.number(), i);
            let (low, start, high) = c.range();
            assert!(low <= start && start <= high && low < high);
        }
    }

    #[test]
    fn the_middle_and_the_ends_are_exact() {
        assert_eq!([-1.0, -0.99, -0.02, 0.0, 0.02, 0.99, 1.0].map(knob), [-1.0, -1.0, 0.0, 0.0, 0.0, 1.0, 1.0]);
        assert_eq!([0.0, 0.01, 0.99, 1.0].map(slide), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!((root(-1.0, 6.0), root(0.0, 6.0)), (0.0, 1.0));
        assert!((root(1.0, 6.0).powi(4) - 1.995_262).abs() < 1e-5);
        assert!((80.0 * root(-0.5, 6.0).log10() + 12.1).abs() < 0.1);
    }

    #[test]
    fn a_full_queue_gives_the_move_back() {
        let mut w = Waiting::new();
        let m = |at| Move { control: Control::Main, value: 1.0, at };
        for i in 0..ROOM as u64 {
            assert!(w.add(m(i)).is_ok());
        }
        assert_eq!(w.add(m(9)), Err(m(9)));
        assert_eq!(w.due(0), Some(m(0)));
        assert_eq!(w.due(0), None);
        assert!(w.add(m(300)).is_ok());
    }
}
