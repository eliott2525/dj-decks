//! One player as the judge knows it: what it has sent, and an input of the mixer that has never heard of the other player.

use super::{Found, Wrong};
use mixer_core::{Frame, SILENCE};
use mixer_live::{Blocks, Inlet, Nanos, State, input};
use mixer_program::receive::Receiver;
use std::collections::VecDeque;

/// Frames that are remembered. More than the reserve of the mixer ever holds.
const RING: usize = 65_536;
/// Numbers around a place, on each side.
const HALF: usize = 24;
/// Between how many blocks the sound itself is compared.
const EVERY: u64 = 7;
/// What is quieter than -40 dB makes no click that anybody hears when it stops.
const CLICK: f32 = 0.01;
/// After this time a sound that begins has risen (rule 106: 10 ms).
const RISEN: Nanos = 13_000_000;

/// What one block of the card found in one channel.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Seen {
    pub playing: bool,
    /// Frames at the end of the block in which the player isn't heard, because its sound ended or hasn't begun.
    pub missing: usize,
    /// The sound ended in this block.
    pub ended: bool,
    /// It began to fade, because its end was near, and then more came.
    pub faded: bool,
    /// The sound began in this block, and its delay was so far from where it should be, in frames.
    pub began: Option<f64>,
    /// How far the delay is from where it should be, in frames. Only while the sound goes on.
    pub far: Option<f64>,
    /// The player has sent something louder than -80 dB that should be heard about now, everywhere in this block.
    pub loud: bool,
}

/// How late the pieces of one life come, in frames: the least of each second. It only changes with the clock of the player.
#[derive(Debug, Clone, Default)]
pub(super) struct Pulse {
    begun: Nanos,
    least: f64,
    /// The second before: when it began, and its least. It is long ago when no pieces came in between.
    before: Option<(Nanos, f64)>,
}

pub(super) struct Player {
    rate: u32,
    receiver: Receiver,
    inlet: Box<Inlet>,
    /// By their count since the mixer started, as in its own reserve.
    ring: Vec<Frame>,
    count: u64,
    /// The count and the moment of the last piece, on the clock of the mixer.
    mark: Option<(u64, Nanos)>,
    /// With which count each connection or jump began. The newest one is last.
    streams: VecDeque<u64>,
    pub connected: bool,
    begun: Option<Nanos>,
    blocks: u64,
    sound: Vec<Frame>,
    /// The last frame of the block before.
    last: Frame,
    pub compared: u64,
    wrong: Option<Wrong>,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Player({} frames)", self.count)
    }
}

/// The number between two frames, from the ones around it: a sine divided by its angle, under a Kaiser window. The mixer
/// has the same rule (104), but this is written again, because the judge must not trust it.
fn between(around: &[Frame], part: f64) -> Frame {
    let bessel = |x: f64| {
        let (mut sum, mut one) = (1.0, 1.0);
        for k in 1..30 {
            one *= (x / 2.0 / f64::from(k)).powi(2);
            sum += one;
        }
        sum
    };
    let mut sum = [0.0; 2];
    for (i, frame) in around.iter().enumerate() {
        let x = i as f64 - (HALF as f64 - 1.0) - part;
        let angle = std::f64::consts::PI * x;
        let sine = if x.abs() < 1e-12 { 1.0 } else { angle.sin() / angle };
        let side = x / HALF as f64;
        let window = bessel(10.0 * (1.0 - side * side).max(0.0).sqrt()) / bessel(10.0);
        for (to, x) in sum.iter_mut().zip(frame) {
            *to += f64::from(*x) * sine * window;
        }
    }
    sum.map(|x| x as f32)
}

/// What the mixer makes of a number that comes in (rule 10).
fn clean(x: f32) -> f32 {
    if x.is_finite() { x.clamp(-mixer_core::LOUDEST, mixer_core::LOUDEST) } else { 0.0 }
}

impl Player {
    pub fn new(rate: u32, blocks: Blocks, wrong: Option<Wrong>) -> Player {
        let (feed, inlet) = input(rate, blocks);
        Player {
            rate,
            receiver: Receiver::new(feed),
            inlet: Box::new(inlet),
            ring: vec![SILENCE; RING],
            count: 0,
            mark: None,
            streams: VecDeque::from([0]),
            connected: false,
            begun: None,
            blocks: 0,
            sound: Vec::new(),
            last: SILENCE,
            compared: 0,
            wrong,
        }
    }

    pub fn connects(&mut self, rate: u32) {
        self.connected = self.receiver.begin(rate).is_ok();
        self.begins();
    }

    fn begins(&mut self) {
        if self.streams.back() != Some(&self.count) {
            self.streams.push_back(self.count);
        }
        if self.streams.len() > 64 {
            self.streams.pop_front();
        }
    }

    pub fn ends(&mut self) {
        self.receiver.end();
        self.connected = false;
    }

    /// `now` is on the clock of the mixer.
    pub fn piece(&mut self, number: u64, sound: &[Frame], now: Nanos) {
        let lost = self.receiver.lost();
        let told = self.wrong.as_mut().map_or(now, |wrong| wrong.moment(now, sound.len()));
        if self.receiver.piece(number, sound, told) {
            self.begins();
        }
        if self.receiver.lost() != lost {
            self.begins();
            return;
        }
        for frame in sound {
            self.ring[self.count as usize % RING] = frame.map(clean);
            self.count += 1;
        }
        self.mark = Some((self.count, now));
    }

    /// The card was away, and what is in the reserve is old.
    pub fn rest(&mut self) {
        self.inlet.rest();
        (self.begun, self.last) = (None, SILENCE);
    }

    /// How many frames of this player exist now, counted between two pieces as well.
    fn exists(&self, now: Nanos) -> Option<(f64, f64)> {
        let (count, moment) = self.mark?;
        let since = (now as f64 - moment as f64) * f64::from(self.rate) / 1e9;
        Some((count as f64 + since, since))
    }

    /// The card asks for a block. `got` is what the mixer had in this channel.
    pub fn block(&mut self, got: &[Frame], now: Nanos, bits: &mut Found, place: &mut Found, at: Nanos) -> Seen {
        self.blocks += 1;
        let n = got.len();
        let (was, stops) = (self.inlet.state(now) == State::Playing, self.inlet.stops());
        let from = self.inlet.place();
        self.sound.resize(n, SILENCE);
        self.inlet.read(&mut self.sound, now);
        let same = |(x, y): (&Frame, &Frame)| x[0].to_bits() == y[0].to_bits() && x[1].to_bits() == y[1].to_bits();
        if !self.sound.iter().zip(got).all(same) {
            let frame = self.sound.iter().zip(got).position(|pair| !same(pair)).unwrap_or(0);
            bits.add(at, || format!("frame {frame}: {:?} in place of {:?}", got[frame], self.sound[frame]));
        }
        let playing = self.inlet.state(now) == State::Playing;
        let ended = self.inlet.stops() != stops;
        if !playing {
            self.begun = None;
        } else if self.begun.is_none() || ended {
            self.begun = Some(now);
        }
        if ended || playing != was {
            // A sound that begins or ends does it so quietly that nothing clicks (rule 106).
            let mut before = self.last;
            for frame in got {
                let loud = |x: Frame| x[0].abs().max(x[1].abs());
                if (*frame == SILENCE) != (before == SILENCE) && loud(*frame).max(loud(before)) > CLICK {
                    place.add(at, || format!("from {before:?} to {frame:?} at once"));
                }
                before = *frame;
            }
        }
        self.last = got.last().copied().unwrap_or(SILENCE);
        let mut seen = Seen { playing, ended, ..Seen::default() };
        if !playing {
            seen.missing = got.iter().rev().take_while(|frame| **frame == SILENCE).count();
        }
        let line = self.inlet.line() as f64;
        if let Some((exists, since)) = self.exists(now) {
            if playing && !was {
                let begun = self.inlet.place() - n as f64 * (1.0 + self.inlet.pace());
                seen.began = Some(exists - begun - line);
            }
            if playing && was && !ended {
                seen.far = Some(exists - from - line);
                let risen = self.begun.is_some_and(|begun| now.saturating_sub(begun) > RISEN);
                if risen && self.blocks.is_multiple_of(EVERY) {
                    seen.faded = self.compare(from, got[0], place, at);
                }
            }
            // Without a new piece for that long, there is nothing any more that could be heard.
            // On a busy computer the place that is read can be some milliseconds from where it should be. How far it may be is
            // asked elsewhere, so here the sound has to be loud at both places.
            let there = !(playing && was) || self.is_loud(from, n);
            seen.loud = since < line && self.is_loud(exists - line, n) && there;
        }
        seen
    }

    /// Whether the numbers at a place are the ones that the player has sent there. Says whether they are only quieter: the
    /// mixer fades when it finds so little in the reserve that the end is near (rule 106).
    fn compare(&mut self, from: f64, got: Frame, found: &mut Found, at: Nanos) -> bool {
        let whole = from as u64;
        let first = (whole + 1).saturating_sub(HALF as u64);
        if first + (2 * HALF) as u64 > self.count || self.count - first > RING as u64 {
            found.add(at, || "a place that no piece has filled".into());
            return false;
        }
        let around: [Frame; 2 * HALF] = std::array::from_fn(|i| self.ring[(first as usize + i) % RING]);
        let peak = around.as_flattened().iter().fold(0.0_f32, |peak, x| peak.max(x.abs()));
        if peak == 0.0 {
            return false;
        }
        self.compared += 1;
        let want = between(&around, from - whole as f64);
        // -70 dB. The rule allows -90 to -95.
        let most = 3e-4 * peak + 1e-7;
        let is = |volume: f32| (0..2).all(|i| (want[i] * volume - got[i]).abs() <= most);
        if is(1.0) {
            return false;
        }
        let loud = usize::from(want[1].abs() > want[0].abs());
        let volume = got[loud] / want[loud];
        let faded = (0.0..1.0).contains(&volume) && is(volume);
        if !faded {
            found.add(at, || format!("{got:?} in place of {want:?}"));
        }
        faded
    }

    /// Whether every millisecond of what should be heard about now has something louder than -80 dB.
    fn is_loud(&self, from: f64, frames: usize) -> bool {
        let begin = self.streams.back().copied().unwrap_or(0) as f64;
        // The reserve fills first, and the sound rises.
        if from < begin + 48.0 {
            return false;
        }
        let from = from as u64 - 48;
        let to = (from + 96 + frames as u64).min(self.count);
        if to <= from || self.count - from > RING as u64 {
            return false;
        }
        let mut quiet = 0;
        for i in from..to {
            let [l, r] = self.ring[i as usize % RING];
            quiet = if l.abs().max(r.abs()) < 1e-4 { quiet + 1 } else { 0 };
            if quiet >= 48 {
                return false;
            }
        }
        true
    }
}

impl Pulse {
    /// A piece that ends with frame `end` was there at `now`. Gives by how many frames the player has fallen behind, or run
    /// ahead, since the second before, and when that second began.
    pub fn see(&mut self, end: u64, now: Nanos, rate: u32) -> Option<(f64, Nanos)> {
        let late = now as f64 * f64::from(rate) / 1e9 - end as f64;
        if self.begun == 0 {
            (self.begun, self.least) = (now, late);
        }
        self.least = self.least.min(late);
        if now.saturating_sub(self.begun) < 1_000_000_000 {
            return None;
        }
        let moved = self.before.map(|(since, least)| (self.least - least, since));
        (self.begun, self.before, self.least) = (now, Some((self.begun, self.least)), late);
        moved
    }
}
