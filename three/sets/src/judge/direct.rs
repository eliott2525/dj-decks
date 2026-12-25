//! The sound of the mixer without its code. The copies have the same code as the mixer that is tested, so they make the same
//! mistakes. Here the rules of `mixer/SPEC.md` are written again, for the moments at which they are easy: when the knobs of a
//! channel stand in the middle and nothing rings, the room is the sum of both channels, each times its volume, 1.5 ms later,
//! each side on its own output. The headphones follow in the same way.

use super::copies::{Head, is_off};
use super::{Found, at};
use mixer_core::{Channel, Control, Frame, SILENCE};
use mixer_live::Nanos;
use mixer_program::OUTS;

/// After a control has moved or the mixer was away, everything has arrived after this time: 30 ms for a slider, 15 more for
/// the EQ, or 50 until the outputs are open again.
const RESTS_MS: u64 = 60;
/// The longest time that an echo or a reverb rings, in seconds (rule 67).
const TAIL: u64 = 140;
/// One track has half of what the converter can play (rule 51).
const HEADROOM: f64 = 0.5;
/// A limiter that has done something lets a number out that is almost at its ceiling, and rests again 2.5 s later (rules 70
/// and 73). So nobody has to ask it.
const LIMITS: f32 = 0.88;
const LIMITER_MS: u64 = 2_600;
/// So far may a number be from the calculated one: the last digits of numbers with 24 bits.
const NEAR: f64 = 1e-6;
/// When nothing louder than the first one went in for a second, nothing louder than the second one may come out.
const SILENT: f32 = 1e-6;
const HUSH: f32 = 1e-3;

/// Where a control really stands (rule 2).
fn place(value: f32) -> f64 {
    ((f64::from(value) - 0.01) / 0.98).clamp(0.0, 1.0)
}

fn volume(value: f32) -> f64 {
    place(value).powi(2)
}

/// Rule 10.
fn clean(x: f32) -> f64 {
    if x.is_finite() { f64::from(x.clamp(-8.0, 8.0)) } else { 0.0 }
}

#[derive(Debug, Default)]
pub(super) struct Heard {
    pub found: Found,
    /// Frames that were compared: of the room, of the headphones, and those in which nothing went in.
    pub looked: [u64; 3],
}

#[derive(Debug)]
pub(super) struct Direct {
    rate: u64,
    frame: u64,
    stands: [f32; Control::ALL.len()],
    /// Since which frame each control is there.
    since: [u64; Control::ALL.len()],
    /// The first frame after the mixer was away.
    opened: u64,
    /// The last frame in which something went into an effect.
    wet: Option<u64>,
    /// The last frame in which the room or the headphones were as loud as a limiter lets them be.
    limited: [Option<u64>; 2],
    /// Since when the channels that are open are silent.
    silent: u64,
    /// The last 1.5 ms of each channel, and what came now behind it.
    sound: [Vec<Frame>; 2],
    delay: usize,
}

impl Direct {
    pub fn new(rate: u32) -> Direct {
        let delay = (f64::from(rate) * 0.0015).round() as usize;
        Direct {
            rate: u64::from(rate),
            frame: 0,
            stands: Control::ALL.map(|control| control.range().1),
            since: [0; Control::ALL.len()],
            opened: 0,
            wet: None,
            limited: [None; 2],
            silent: 0,
            sound: [vec![SILENCE; delay], vec![SILENCE; delay]],
            delay,
        }
    }

    fn is(&self, control: Control) -> f32 {
        self.stands[at(control)]
    }

    fn rests(&self, control: Control) -> bool {
        self.frame >= self.since[at(control)] + RESTS_MS * self.rate / 1000
    }

    /// All its knobs are in the middle, so nothing changes its sound before the slider.
    fn is_plain(&self, c: Channel) -> bool {
        [Control::Gain(c), Control::Low(c), Control::Mid(c), Control::High(c), Control::Filter(c)]
            .into_iter()
            .all(|knob| self.is(knob).abs() <= 0.02 && self.rests(knob))
    }

    /// How loud each channel is behind such a control, as far as that is known.
    fn volumes(&self, of: impl Fn(Channel) -> Control) -> Option<[f64; 2]> {
        let mut all = [0.0; 2];
        for (to, c) in all.iter_mut().zip(Channel::ALL) {
            let control = of(c);
            *to = if control.is_switch() {
                f64::from(u8::from(self.is(control) >= 0.5))
            } else {
                volume(self.is(control))
            };
            if !self.rests(control) || *to > 0.0 && !self.is_plain(c) {
                return None;
            }
        }
        Some(all)
    }

    /// One block of the card. `turns` are the controls that stand elsewhere since then.
    pub fn block(
        &mut self,
        head: Head,
        turns: &[(Control, f32)],
        sound: [&[Frame]; 2],
        out: &[f32],
        heard: &mut Heard,
    ) {
        let n = out.len() / OUTS;
        if head.again || head.stale {
            self.opened = self.frame + if head.stale { n as u64 } else { 0 };
        }
        for (control, value) in turns {
            (self.stands[at(*control)], self.since[at(*control)]) = (*value, self.frame);
        }
        for (all, new) in self.sound.iter_mut().zip(sound) {
            all.extend_from_slice(new);
        }
        self.look(head.now, n, out, heard);
        for all in &mut self.sound {
            all.drain(..n);
        }
        self.frame += n as u64;
    }

    fn look(&mut self, now: Nanos, n: usize, out: &[f32], heard: &mut Heard) {
        let goes_in = |c| {
            let sent =
                [Control::Echo(c), Control::Reverb(c)].into_iter().any(|to| self.is(to) >= 0.5 || !self.rests(to));
            sent && !(is_off(self.is(Control::Slider(c))) && self.rests(Control::Slider(c)))
        };
        if Channel::ALL.into_iter().any(goes_in) {
            self.wet = Some(self.frame);
        }
        let none = |amount| is_off(self.is(amount)) && self.rests(amount);
        let dry = self.wet.is_none_or(|wet| self.frame > wet + TAIL * self.rate)
            || none(Control::EchoAmount) && none(Control::ReverbAmount);

        let frames = out.as_chunks::<OUTS>().0;
        let peak = |from: usize| frames.iter().fold(0.0_f32, |peak, x| peak.max(x[from].abs()).max(x[from + 1].abs()));
        let peaks = [peak(0), peak(2)];
        for (limited, peak) in self.limited.iter_mut().zip(peaks) {
            if peak > LIMITS {
                *limited = Some(self.frame);
            }
        }
        let open = self.frame >= self.opened + RESTS_MS * self.rate / 1000;
        let free = self
            .limited
            .map(|limited| open && limited.is_none_or(|limited| self.frame > limited + LIMITER_MS * self.rate / 1000));

        // The channels that aren't shut, and whether anything comes from them.
        let shut = |c| is_off(self.is(Control::Slider(c))) && self.rests(Control::Slider(c));
        let loud = Channel::ALL
            .into_iter()
            .zip(&self.sound)
            .any(|(c, sound)| !shut(c) && sound.as_flattened().iter().any(|x| !x.is_finite() || x.abs() > SILENT));
        if loud || !dry || !open {
            self.silent = self.frame + n as u64;
        } else if self.frame > self.silent + self.rate {
            heard.looked[2] += n as u64;
            if peaks[0] > HUSH {
                heard.found.add(now, || format!("the room has {}, and nothing went in", peaks[0]));
            }
        }

        let room = self.volumes(Control::Slider).filter(|_| dry);
        let cue = self.volumes(Control::Cue);
        let main = self.rests(Control::Main).then(|| volume(self.is(Control::Main)));
        let phones = self.rests(Control::Phones).then(|| volume(self.is(Control::Phones)));
        let blend = self.rests(Control::Blend).then(|| place(self.is(Control::Blend)));
        let in_room = main.and_then(|main| if main == 0.0 { Some([0.0; 2]) } else { Some(room?.map(|x| x * main)) });
        let in_ears = match (phones, blend) {
            (Some(0.0), _) => Some([0.0; 2]),
            (Some(phones), Some(blend)) => {
                // A quarter circle (rule 41).
                let (r, c) = (blend * std::f64::consts::FRAC_PI_2).sin_cos();
                let (r, c) = if blend == 1.0 { (1.0, 0.0) } else { (r, c) };
                let part = |all: Option<[f64; 2]>, v: f64| {
                    if v == 0.0 { Some([0.0; 2]) } else { all.map(|x| x.map(|x| x * v)) }
                };
                part(cue, c).zip(part(room, r)).map(|(c, r)| [(c[0] + r[0]) * phones, (c[1] + r[1]) * phones])
            }
            _ => None,
        };
        for (i, volumes) in [in_room, in_ears].into_iter().enumerate() {
            let Some([a, b]) = volumes.filter(|_| free[i]) else { continue };
            heard.looked[i] += n as u64;
            // What a limiter would do to it can't be calculated so easily. It begins 1.5 ms before the number that needs it.
            let one = |frame: usize, side: usize| {
                let [x, y] = &self.sound;
                (clean(x[frame][side]) * a + clean(y[frame][side]) * b) * HEADROOM
            };
            let too_loud = (0..n + self.delay).any(|k| (0..2).any(|side| one(k, side).abs() > f64::from(LIMITS)));
            if too_loud {
                self.limited[i] = Some(self.frame);
                continue;
            }
            let wrong = frames.iter().enumerate().find_map(|(k, x)| {
                let side = (0..2).find(|side| {
                    let want = one(k, *side);
                    (f64::from(x[2 * i + side]) - want).abs() > NEAR * want.abs().max(1.0)
                })?;
                Some((k, 2 * i + side, x[2 * i + side], one(k, side)))
            });
            if let Some((k, side, got, want)) = wrong {
                let whose = ["the room", "the headphones"][i];
                heard.found.add(now, || format!("{whose}, output {} frame {k}: {got} in place of {want}", side + 1));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mixer_core::{Listen, Mixer, Move, Outputs};

    /// A real mixer with these knobs, spoiled by `spoil`. Gives what was found and how much was looked at.
    fn set(knobs: &[(Control, f32)], spoil: impl Fn(usize, &mut [f32])) -> Heard {
        let (mut mixer, mut outputs) = (Mixer::new(48_000), Outputs::new(48_000));
        let (mut direct, mut heard) = (Direct::new(48_000), Heard::default());
        let turns: Vec<_> = [(Control::Main, 0.9), (Control::Phones, 0.7), (Control::Slider(Channel::A), 0.8)]
            .into_iter()
            .chain(knobs.iter().copied())
            .collect();
        for block in 0..800 {
            let noise = |c: usize| -> Vec<Frame> {
                let one = |k: usize| ((block * 128 + k) as f32 * (0.031 + 0.017 * c as f32)).sin() * 0.6;
                (0..128).map(|k| [one(k), -0.5 * one(k + 9)]).collect()
            };
            let (a, b) = (noise(0), noise(1));
            let turns = if block == 0 { turns.as_slice() } else { &[] };
            for (control, value) in turns {
                mixer.turn(Move { control: *control, value: *value, at: 0 }).unwrap();
            }
            let (mut room, mut phones, mut out) = ([SILENCE; 128], [SILENCE; 128], [0.0; 128 * OUTS]);
            mixer.render([&a, &b], &mut room, &mut phones);
            outputs.write(Some(Listen::Separate), &room, &phones, &mut out, OUTS);
            spoil(block, &mut out);
            let head = Head { now: block as Nanos, frames: 128, turns: 0, again: false, stale: false };
            direct.block(head, turns, [&a, &b], &out, &mut heard);
        }
        heard
    }

    const CUE: [(Control, f32); 3] =
        [(Control::Slider(Channel::B), 0.3), (Control::Cue(Channel::B), 1.0), (Control::Blend, 0.4)];

    #[test]
    fn the_rules_give_what_the_mixer_makes() {
        for knobs in [&[][..], &CUE, &[(Control::Blend, 1.0)], &[(Control::Main, 0.0)]] {
            let heard = set(knobs, |_, _| ());
            assert_eq!(heard.found.count, 0, "{knobs:?}: {:?}", heard.found.first);
            assert!(heard.looked[0] > 90_000 && heard.looked[1] > 90_000, "{knobs:?}: {:?}", heard.looked);
        }
        // A knob that isn't in the middle, or an effect: nothing is said about the room.
        for knob in [(Control::Low(Channel::A), -0.5), (Control::EchoAmount, 0.5)] {
            let heard = set(&[knob, (Control::Echo(Channel::A), 1.0)], |_, _| ());
            assert_eq!((heard.found.count, heard.looked[0]), (0, 0), "{knob:?}");
        }
    }

    #[test]
    fn one_wrong_number_is_found() {
        type Spoil = dyn Fn(usize, &mut [f32]);
        let spoils: [&Spoil; 5] = [
            &|_, out| out.as_chunks_mut::<OUTS>().0.iter_mut().for_each(|x| x[1] = 0.0),
            &|_, out| out.as_chunks_mut::<OUTS>().0.iter_mut().for_each(|x| x.swap(2, 3)),
            &|_, out| out.as_chunks_mut::<OUTS>().0.iter_mut().for_each(|x| x[0] *= 0.99),
            &|_, out| out.rotate_left(OUTS),
            &|block, out| out[40] += if block == 500 { 1e-4 } else { 0.0 },
        ];
        for (i, spoil) in spoils.into_iter().enumerate() {
            assert!(set(&CUE, spoil).found.count > 0, "spoil {i}");
        }
        let hum = |_: usize, out: &mut [f32]| out[0] = 0.01;
        assert!(set(&[(Control::Slider(Channel::A), 0.0), (Control::High(Channel::B), 0.4)], hum).found.count > 0);
    }
}
