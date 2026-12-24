//! Two tracks in, the room and the headphones out.

use crate::control::{COUNT, Waiting, knob, root, slide, taper};
use crate::echo::Echo;
use crate::eq::Eq;
use crate::filter::Filter;
use crate::follow::{Follow, Ramp};
use crate::limiter::Limiter;
use crate::math::sin_cos;
use crate::meter::{Meters, Peak};
use crate::reverb::Reverb;
use crate::{Channel, Control, Frame, LONGEST_STEP, Move, SILENCE, Wide, step_frames};

/// One track at full volume leaves the mixer at half of what the converter can play. So two of them fit, one on top of the
/// other, and the limiter has nothing to do. Times one half changes no digit of a number.
pub const HEADROOM: f32 = 0.5;

/// The loudest number that the mixer takes from a player: 18 dB over full volume. The same as in the engine.
pub const LOUDEST: f32 = 8.0;

/// Numbers below -400 dB become 0, as in the engine: a processor calculates them very slowly.
pub const QUIETEST: f32 = 1e-20;

/// The time of the followers behind each hand, in milliseconds. See [`Follow::new`].
const HAND_MS: f64 = 1.5;

/// The highest gain of the first knob, and of the three EQ knobs, in dB.
const GAIN_MOST: f64 = 9.0;
const EQ_MOST: f64 = 6.0;

/// The fourth root of -26 dB: where the EQ knobs end when they don't kill.
const EQ_LEAST: f64 = 0.473_151_258_961_481_7;

/// The longest time between two echoes, in seconds.
pub(crate) const LONGEST_ECHO: f64 = 4.0;

type Block = [Wide; LONGEST_STEP];

/// One channel.
#[derive(Debug, Clone)]
struct Strip {
    gain: Ramp,
    eq: Eq,
    filter: Filter,
    slider: Ramp,
    /// What is left of the channel itself in the room while it is in an effect that is turned far up.
    dry: Ramp,
    cue: Ramp,
    echo: Ramp,
    reverb: Ramp,
    peak: Peak,
}

/// The mixer. It makes the sound for one block after the other and never waits, locks, or reserves memory while it does.
#[derive(Debug, Clone)]
pub struct Mixer {
    rate: u32,
    step: usize,
    /// Frames that are left in this step.
    left: usize,
    frame: u64,
    waiting: Waiting,
    hands: [Follow; COUNT],
    strips: [Strip; 2],
    echo: Echo,
    echo_level: Ramp,
    reverb: Reverb,
    reverb_level: Ramp,
    main: Ramp,
    /// How loud the cued channels and the room are in the headphones.
    ears: [Ramp; 2],
    room_peak: Peak,
    phones_peak: Peak,
    room_limiter: Limiter,
    phones_limiter: Limiter,
    missing: u64,
}

fn add(to: &mut [Wide], from: &[Wide], volume: &mut Ramp) {
    for (t, f) in to.iter_mut().zip(from) {
        let v = volume.next();
        *t = [t[0] + f[0] * v, t[1] + f[1] * v];
    }
}

/// The first `frames` frames.
fn cut(block: &mut Block, frames: usize) -> &mut [Wide] {
    block.get_mut(..frames).unwrap_or_default()
}

fn clean(n: f32) -> f64 {
    if n.is_finite() && n.abs() >= QUIETEST { f64::from(n.clamp(-LOUDEST, LOUDEST)) } else { 0.0 }
}

/// A number for the converter. Adding 0 turns "minus zero" into plain zero, so silence always has the same bits.
fn number(n: f64) -> f32 {
    n as f32 + 0.0
}

impl Mixer {
    /// A silent mixer for a sound card of this rate, from 44,100 to 192,000. All memory is reserved here.
    pub fn new(rate: u32) -> Self {
        let rate = rate.clamp(44_100, 192_000);
        let step = step_frames(rate);
        let seconds = step as f64 / f64::from(rate);
        let strip = || Strip {
            gain: Ramp::at(1.0),
            eq: Eq::new(rate),
            filter: Filter::new(rate),
            slider: Ramp::default(),
            dry: Ramp::at(1.0),
            cue: Ramp::default(),
            echo: Ramp::default(),
            reverb: Ramp::default(),
            peak: Peak::new(seconds),
        };
        Self {
            rate,
            step,
            left: 0,
            frame: 0,
            waiting: Waiting::new(),
            hands: Control::ALL.map(|c| {
                let start = f64::from(c.range().1);
                Follow::new(place(c, start), HAND_MS, seconds)
            }),
            strips: [strip(), strip()],
            echo: Echo::new(rate),
            echo_level: Ramp::default(),
            reverb: Reverb::new(rate),
            reverb_level: Ramp::default(),
            main: Ramp::default(),
            ears: [Ramp::default(); 2],
            room_peak: Peak::new(seconds),
            phones_peak: Peak::new(seconds),
            room_limiter: Limiter::new(rate),
            phones_limiter: Limiter::new(rate),
            missing: 0,
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// How many frames the mixer has made. The next one has this number.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// How many frames later than its input the sound comes out. It is the same for the room and the headphones.
    pub fn delay(&self) -> usize {
        self.room_limiter.delay()
    }

    /// Moves a control. A number outside its range becomes the nearest one inside, and something that isn't a number is
    /// ignored. Gives the move back when too many are waiting.
    ///
    /// A move waits for one second at most. Moves happen in the order in which they were sent, so one with a wrong moment
    /// would otherwise stop all later ones, and no slider could be closed any more.
    pub fn turn(&mut self, m: Move) -> Result<(), Move> {
        let last = self.frame.saturating_add(u64::from(self.rate));
        self.waiting.add(Move { at: m.at.min(last), ..m }).map_err(|_| m)
    }

    /// How loud it is now.
    pub fn meters(&self) -> Meters {
        let [a, b] = &self.strips;
        Meters {
            channels: [a.peak.now(), b.peak.now()],
            room: self.room_peak.now(),
            phones: self.phones_peak.now(),
            room_held: self.room_limiter.held(),
            phones_held: self.phones_limiter.held(),
            missing: self.missing,
        }
    }

    /// Makes the next `room.len()` frames from the same number of frames of each input. Where an input is too short, it is
    /// silent, and the missing frames are counted. `phones` normally has the same length as `room`.
    pub fn render(&mut self, sound: [&[Frame]; 2], room: &mut [Frame], phones: &mut [Frame]) {
        let frames = room.len();
        self.missing += sound.iter().map(|s| frames.saturating_sub(s.len()) as u64).sum::<u64>();
        for out in phones.iter_mut().skip(frames) {
            *out = SILENCE;
        }
        let mut done = 0;
        while done < frames {
            if self.left == 0 {
                self.start_step();
            }
            let n = self.left.min(frames - done);
            let from = sound.map(|s| s.get(done..).unwrap_or_default());
            let (mut to_room, mut to_phones) = ([[0.0; 2]; LONGEST_STEP], [[0.0; 2]; LONGEST_STEP]);
            self.piece(from, cut(&mut to_room, n), cut(&mut to_phones, n));
            for (out, x) in room.iter_mut().skip(done).zip(cut(&mut to_room, n)) {
                *out = x.map(number);
            }
            for (out, x) in phones.iter_mut().take(frames).skip(done).zip(cut(&mut to_phones, n)) {
                *out = x.map(number);
            }
            done += n;
            self.left -= n;
            self.frame += n as u64;
        }
    }

    /// Looks at all controls and says where each volume must be at the end of the step.
    fn start_step(&mut self) {
        let n = self.step;
        self.left = n;
        while let Some(m) = self.waiting.due(self.frame) {
            if let (Some(value), Some(h)) = (m.control.clean(m.value), self.hands.get_mut(m.control.number())) {
                // The echo blends to a new time by itself (rule 65), and a smooth way there would only make it wait.
                match m.control {
                    Control::EchoBeats | Control::Tempo => h.jump(value),
                    c => h.go(place(c, value)),
                }
            }
        }
        let mut now = [0.0; COUNT];
        for (at, h) in now.iter_mut().zip(&mut self.hands) {
            *at = h.step();
        }
        let at = |c: Control| now.get(c.number()).copied().unwrap_or_default();

        let resonance = at(Control::Resonance);
        let least = (1.0 - at(Control::Kill)) * EQ_LEAST;
        let eq = |c: Control| {
            let r = root(at(c), EQ_MOST);
            if r < 1.0 { least + (1.0 - least) * r } else { r }
        };
        // Up to the middle an effect is added, and beyond it the sound itself goes away.
        let level = |amount: f64| (taper((2.0 * amount).min(1.0)), taper((2.0 - 2.0 * amount).min(1.0)));
        let (echo, echo_dry) = level(at(Control::EchoAmount));
        let (reverb, reverb_dry) = level(at(Control::ReverbAmount));
        for (strip, c) in self.strips.iter_mut().zip(Channel::ALL) {
            let gain = root(at(Control::Gain(c)), GAIN_MOST);
            strip.gain.aim(gain * gain * gain * gain, n);
            strip.eq.step(eq(Control::Low(c)), eq(Control::Mid(c)), eq(Control::High(c)), n);
            strip.filter.step(at(Control::Filter(c)), resonance, n);
            strip.slider.aim(taper(at(Control::Slider(c))), n);
            strip.cue.aim(at(Control::Cue(c)), n);
            let (to_echo, to_reverb) = (at(Control::Echo(c)), at(Control::Reverb(c)));
            strip.echo.aim(to_echo, n);
            strip.reverb.aim(to_reverb, n);
            strip.dry.aim((1.0 - to_echo * (1.0 - echo_dry)) * (1.0 - to_reverb * (1.0 - reverb_dry)), n);
            strip.peak.step();
        }
        self.echo_level.aim(echo, n);
        self.reverb_level.aim(reverb, n);
        self.main.aim(taper(at(Control::Main)), n);
        let phones = taper(at(Control::Phones));
        let (in_room, in_cue) = match at(Control::Blend) {
            b if b <= 0.0 => (0.0, 1.0),
            b if b >= 1.0 => (1.0, 0.0),
            b => sin_cos(b * std::f64::consts::FRAC_PI_2),
        };
        let [cue, room] = &mut self.ears;
        cue.aim(phones * in_cue, n);
        room.aim(phones * in_room, n);
        self.room_peak.step();
        self.phones_peak.step();
        self.room_limiter.step();
        self.phones_limiter.step();

        let mut seconds = at(Control::EchoBeats) * 60.0 / at(Control::Tempo);
        while seconds > LONGEST_ECHO {
            seconds *= 0.5;
        }
        self.echo.step(seconds, n);
        self.reverb.step(at(Control::ReverbLength), n);
    }

    /// Makes up to one step of sound. Both outputs start as silence and have the same length.
    fn piece(&mut self, sound: [&[Frame]; 2], room: &mut [Wide], phones: &mut [Wide]) {
        let n = room.len();
        let (mut echo, mut reverb) = ([[0.0; 2]; LONGEST_STEP], [[0.0; 2]; LONGEST_STEP]);
        for (strip, sound) in self.strips.iter_mut().zip(sound) {
            let mut block = [[0.0; 2]; LONGEST_STEP];
            for (x, s) in cut(&mut block, n).iter_mut().zip(sound) {
                *x = [clean(s[0]), clean(s[1])];
            }
            let block = cut(&mut block, n);
            for x in block.iter_mut() {
                let v = strip.gain.next();
                *x = [x[0] * v, x[1] * v];
            }
            strip.eq.run(block);
            strip.filter.run(block);
            strip.peak.see(block);
            add(phones, block, &mut strip.cue);
            for x in block.iter_mut() {
                let v = strip.slider.next();
                *x = [x[0] * v, x[1] * v];
            }
            add(cut(&mut echo, n), block, &mut strip.echo);
            add(cut(&mut reverb, n), block, &mut strip.reverb);
            add(room, block, &mut strip.dry);
        }
        self.echo.run(cut(&mut echo, n));
        self.reverb.run(cut(&mut reverb, n));
        add(room, cut(&mut echo, n), &mut self.echo_level);
        add(room, cut(&mut reverb, n), &mut self.reverb_level);

        let [cue, from_room] = &mut self.ears;
        for (p, r) in phones.iter_mut().zip(room.iter()) {
            let (c, v) = (cue.next(), from_room.next());
            *p = [p[0] * c + r[0] * v, p[1] * c + r[1] * v];
        }
        for r in room.iter_mut() {
            let v = self.main.next();
            *r = [r[0] * v, r[1] * v];
        }
        self.room_peak.see(room);
        self.phones_peak.see(phones);
        for x in room.iter_mut().chain(phones.iter_mut()) {
            *x = [x[0] * f64::from(HEADROOM), x[1] * f64::from(HEADROOM)];
        }
        self.room_limiter.run(room);
        self.phones_limiter.run(phones);
    }
}

/// Where a control really stands, without the last bits that a hand can't aim at.
fn place(c: Control, value: f64) -> f64 {
    use Control::*;
    match c {
        Gain(_) | Low(_) | Mid(_) | High(_) | Filter(_) => knob(value),
        Slider(_) | Blend | Phones | Main | EchoAmount | ReverbAmount | ReverbLength => slide(value),
        Cue(_) | Echo(_) | Reverb(_) | EchoBeats | Tempo | Resonance | Kill => value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(seed: u64, n: usize) -> Vec<Frame> {
        let mut s = seed;
        let mut next = move || {
            s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((s >> 40) as f32 / 8_388_608.0 - 1.0) * 0.99
        };
        (0..n).map(|_| [next(), next()]).collect()
    }

    fn turn(m: &mut Mixer, control: Control, value: f32) {
        assert!(m.turn(Move { control, value, at: 0 }).is_ok());
    }

    #[test]
    fn a_track_alone_goes_through_in_every_bit() {
        for rate in [44_100, 48_000, 96_000, 192_000] {
            let mut m = Mixer::new(rate);
            turn(&mut m, Control::Slider(Channel::A), 1.0);
            turn(&mut m, Control::Main, 1.0);
            let n = rate as usize / 2;
            let (a, b) = (noise(1, n), noise(2, n));
            let (mut room, mut phones) = (vec![SILENCE; n], vec![SILENCE; n]);
            m.render([&a, &b], &mut room, &mut phones);
            // The controls arrive within 30 ms.
            let from = rate as usize * 3 / 100;
            for i in from..n - m.delay() {
                assert_eq!(room[i + m.delay()], a[i].map(|x| x * HEADROOM), "frame {i} at {rate}");
            }
            assert!(phones.iter().all(|&p| p == SILENCE));
        }
    }

    #[test]
    fn the_next_track_is_in_the_headphones_and_not_in_the_room() {
        let mut m = Mixer::new(48_000);
        turn(&mut m, Control::Main, 1.0);
        turn(&mut m, Control::Phones, 1.0);
        turn(&mut m, Control::Cue(Channel::B), 1.0);
        let n = 48_000;
        let b = noise(3, n);
        let (mut room, mut phones) = (vec![SILENCE; n], vec![SILENCE; n]);
        m.render([&vec![SILENCE; n], &b], &mut room, &mut phones);
        assert!(room.iter().all(|&r| r == SILENCE));
        assert!((2_000..40_000).all(|i| phones[i + m.delay()] == b[i].map(|x| x * HEADROOM)));
    }
}
