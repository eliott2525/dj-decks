//! The last step before a sound card: which of the two sounds goes out where.

use crate::{Frame, SILENCE};
use std::iter;

/// What goes out of a card. The rules are 90 to 95 of the spec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listen {
    /// What an audience would hear, on outputs 1 and 2. The headphones mix goes nowhere.
    Room,
    /// The headphones mix on outputs 1 and 2, in place of the room.
    Phones,
    /// The headphones mix in the left ear and the room in the right one, each in mono. As the MONO SPLIT switch of a DJM.
    /// It is still one stereo output: speakers on it play both.
    Split,
    /// The room on outputs 1 and 2, the headphones mix on 3 and 4.
    Separate,
}

/// The four ways out: the room, the headphones mix and the split on 1 and 2, and the headphones mix on 3 and 4. 1 is open.
type Ways = [f32; 4];

/// Which ways a card with this many outputs has. With four or more, 1 and 2 belong to the room. With fewer, one stereo
/// output is shared by everybody who is connected to it.
fn ways(channels: usize) -> Ways {
    match channels {
        0 => [0.0, 0.0, 0.0, 0.0],
        1 => [1.0, 1.0, 0.0, 0.0],
        2 | 3 => [1.0, 1.0, 1.0, 0.0],
        _ => [1.0, 0.0, 0.0, 1.0],
    }
}

impl Listen {
    pub const ALL: [Listen; 4] = [Listen::Room, Listen::Phones, Listen::Split, Listen::Separate];

    fn ways(self) -> Ways {
        match self {
            Listen::Room => [1.0, 0.0, 0.0, 0.0],
            Listen::Phones => [0.0, 1.0, 0.0, 0.0],
            Listen::Split => [0.0, 0.0, 1.0, 0.0],
            Listen::Separate => [1.0, 0.0, 0.0, 1.0],
        }
    }

    /// Whether a card with this many outputs can do it.
    pub fn fits(self, channels: usize) -> bool {
        self.ways().iter().zip(ways(channels)).all(|(wish, has)| *wish <= has)
    }

    /// Whether the headphones mix takes the place of the room, so that speakers on the same output would play it.
    pub fn shares(self) -> bool {
        matches!(self, Listen::Phones | Listen::Split)
    }
}

/// Puts the room and the headphones mix on the outputs of a card. A way opens and closes in 10 ms, so a switch never
/// clicks. At rest it is exactly 0 or 1, and a closed one adds nothing: not one bit of the headphones is then in the room.
#[derive(Clone, Debug)]
pub struct Outputs {
    now: Ways,
    step: f32,
}

/// Nothing louder than full volume, and nothing that isn't a number.
fn protect(n: f32) -> f32 {
    if n.is_finite() { n.clamp(-1.0, 1.0) } else { 0.0 }
}

fn mono(frame: &Frame) -> f32 {
    0.5 * (frame[0] + frame[1])
}

impl Outputs {
    /// Closed, so the first sound rises.
    pub fn new(rate: u32) -> Self {
        Self { now: ways(0), step: 100.0 / rate.max(1) as f32 }
    }

    /// Closes every way at once. For a card that went away, and for everything after which nobody knows what is connected.
    pub fn close(&mut self) {
        self.now = ways(0);
    }

    /// Writes the same number of frames as `room` and `phones` have into `out`, with `channels` numbers for each. What is
    /// left of `out` becomes silence. `None` lets the sound fall. What this card can't do becomes the room alone, from
    /// the first number on.
    pub fn write(
        &mut self,
        listen: Option<Listen>,
        room: &[Frame],
        phones: &[Frame],
        out: &mut [f32],
        channels: usize,
    ) {
        out.fill(0.0);
        if channels == 0 {
            return;
        }
        // A way that this card doesn't have is closed at once, also when it was open on the card before.
        for (now, has) in self.now.iter_mut().zip(ways(channels)) {
            *now = now.min(has);
        }
        let to = match listen {
            Some(listen) if listen.fits(channels) => listen.ways(),
            Some(_) => Listen::Room.ways(),
            None => ways(0),
        };
        let phones = phones.iter().chain(iter::repeat(&SILENCE));
        for ((out, room), phones) in out.chunks_exact_mut(channels).zip(room).zip(phones) {
            for (now, to) in self.now.iter_mut().zip(to) {
                *now = if *now < to { (*now + self.step).min(to) } else { (*now - self.step).max(to) };
            }
            let [r, p, s, apart] = self.now;
            let mut main = SILENCE;
            for (way, sound) in [(r, *room), (p, *phones), (s, [mono(phones), mono(room)])] {
                // Not even a number that isn't a number gets through a closed way.
                if way > 0.0 {
                    main = [main[0] + sound[0] * way, main[1] + sound[1] * way];
                }
            }
            let apart = if apart > 0.0 { phones.map(|n| n * apart) } else { SILENCE };
            match out {
                [one] => *one = protect(mono(&main)),
                more => {
                    for (to, n) in more.iter_mut().zip([main[0], main[1], apart[0], apart[1]]) {
                        *to = protect(n);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    /// 10 ms, and a frame for rounding.
    const RISE: usize = 481;

    fn noise(seed: u32, frames: usize) -> Vec<Frame> {
        let mut s = seed;
        let mut next = || {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 8) as f32 / 16_777_216.0 - 0.5
        };
        (0..frames).map(|_| [next(), next()]).collect()
    }

    fn write(it: &mut Outputs, listen: Option<Listen>, phones: &[Frame], channels: usize) -> Vec<f32> {
        // Whatever isn't written stays loud.
        let mut out = vec![1.0; phones.len() * channels];
        it.write(listen, &noise(1, phones.len()), phones, &mut out, channels);
        out
    }

    fn channel(out: &[f32], channels: usize, at: usize) -> Vec<f32> {
        out.iter().skip(at).step_by(channels).copied().collect()
    }

    #[test]
    fn each_sound_is_on_its_own_outputs() {
        let (n, room, phones) = (2 * RISE, noise(1, 2 * RISE), noise(2, 2 * RISE));
        for channels in 1..=16 {
            for listen in Listen::ALL {
                let out = write(&mut Outputs::new(RATE), Some(listen), &phones, channels);
                let got = |at| channel(&out, channels, at)[RISE..].to_vec();
                let side = |sound: &[Frame], at: usize| sound[RISE..].iter().map(|f| f[at]).collect::<Vec<_>>();
                let both = |sound: &[Frame]| sound[RISE..].iter().map(mono).collect::<Vec<_>>();
                let heard = if listen.fits(channels) { listen } else { Listen::Room };
                if channels == 1 {
                    assert_eq!(got(0), both(if heard == Listen::Phones { &phones } else { &room }));
                    continue;
                }
                let main = match heard {
                    Listen::Room | Listen::Separate => [side(&room, 0), side(&room, 1)],
                    Listen::Phones => [side(&phones, 0), side(&phones, 1)],
                    Listen::Split => [both(&phones), both(&room)],
                };
                assert_eq!([got(0), got(1)], main, "{listen:?} on {channels}");
                for at in 2..channels {
                    let want =
                        if heard == Listen::Separate && at < 4 { side(&phones, at - 2) } else { vec![0.0; n - RISE] };
                    assert_eq!(got(at), want, "{listen:?}, output {} of {channels}", at + 1);
                }
            }
        }
    }

    /// Twins with other headphones. Whatever a card with four outputs or more is asked for, and whatever it was before,
    /// outputs 1 and 2 can't tell them apart. The same for every card that is asked for the room, from the first number on
    /// when it is a new one.
    #[test]
    fn the_room_never_changes_with_the_headphones() {
        let wishes = Listen::ALL.map(Some).into_iter().chain([None]);
        for (before, after) in wishes.clone().flat_map(|a| wishes.clone().map(move |b| (a, b))) {
            for (old, new) in (0..=6).flat_map(|a| (4..=9).map(move |b| (a, b))) {
                let twins = [noise(2, 700), vec![[f32::NAN, f32::INFINITY]; 700]].map(|phones| {
                    let mut it = Outputs::new(RATE);
                    write(&mut it, before, &phones, old);
                    let out = write(&mut it, after, &phones, new);
                    [channel(&out, new, 0), channel(&out, new, 1)]
                });
                assert_eq!(twins[0], twins[1], "{before:?} on {old}, then {after:?} on {new}");
            }
        }
        for channels in 1..=9 {
            let twins = [2, 3].map(|seed| {
                let mut it = Outputs::new(RATE);
                write(&mut it, Some(Listen::Phones), &noise(seed, 700), 2);
                it.close();
                write(&mut it, Some(Listen::Room), &noise(seed, 700), channels)
            });
            assert_eq!(twins[0], twins[1], "{channels}");
        }
    }

    #[test]
    fn a_switch_takes_ten_milliseconds_and_has_no_step() {
        let ones = vec![[0.5, 0.5]; 700];
        let mut it = Outputs::new(RATE);
        let mut last = 0.0;
        for listen in [Some(Listen::Room), Some(Listen::Phones), Some(Listen::Room), None, Some(Listen::Phones), None] {
            let mut out = vec![0.0; 1400];
            it.write(listen, &ones, &ones, &mut out, 2);
            for n in channel(&out, 2, 0) {
                assert!((n - last).abs() < 0.0022, "{last} to {n}");
                last = n;
            }
            assert_eq!(last, if listen.is_some() { 0.5 } else { 0.0 });
        }
    }

    #[test]
    fn odd_blocks_and_numbers() {
        for channels in 0..=9 {
            for frames in [0, 1, 7] {
                let mut out = vec![1.0; 9 * 9 + 5];
                let sound = vec![[f32::NAN, 9.0]; frames];
                Outputs { now: ways(channels), step: 1.0 }.write(
                    Some(Listen::Separate),
                    &sound,
                    &sound[..frames / 2],
                    &mut out,
                    channels,
                );
                assert!(out.iter().all(|n| (0.0..=1.0).contains(n)));
                assert!(out.iter().skip(frames * channels).all(|n| *n == 0.0));
            }
        }
    }
}
