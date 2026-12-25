//! One player as the judge knows it: what it has sent, and an input of the mixer that has never heard of the other player.

use super::{Found, Wrong};
use mixer_core::{Frame, SILENCE};
use mixer_live::{Blocks, Inlet, Nanos, State, input};
use mixer_program::receive::Receiver;
use std::collections::VecDeque;
use std::sync::OnceLock;

/// Frames that are remembered. More than the reserve of the mixer ever holds.
const RING: usize = 65_536;
/// Numbers around a place, on each side.
const HALF: usize = 24;
/// Places between two frames for which the weights of the numbers around them are known.
const PLACES: usize = 1024;
/// A sound fades in 2 ms at least (rule 106), so from one frame to the next its volume can't change by more than this.
const STEP: f32 = 0.03;
/// What is quieter than -40 dB makes no click that anybody hears when it stops.
const CLICK: f32 = 0.01;

/// After this time a sound that begins has risen (rule 106: 10 ms). It is counted in what was really played: on a busy
/// computer whole blocks are left out, and the sound doesn't rise in them.
const RISEN: f32 = 0.013;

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
    begun: bool,
    /// The number of the frame that must come next. Another one begins a new stream.
    expected: Option<u64>,
    /// How loud the last compared frame was, against what the player sent, and how many frames were compared since the sound began.
    volume: f32,
    heard: usize,
    /// How far the volume can have moved since then: what is nearly silent doesn't tell it.
    unsure: f32,
    sound: Vec<Frame>,
    /// The last frame of the block before.
    last: Frame,
    pub compared: u64,
    /// Room for the frames around the ones of a block.
    around: Vec<Frame>,
    wrong: Option<Wrong>,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Player({} frames)", self.count)
    }
}

/// How much each of the frames around a place counts: a sine divided by its angle, under a Kaiser window. The mixer has the
/// same rule (104), but this is written again, because the judge must not trust it.
fn weights(part: f64) -> [f32; 2 * HALF] {
    let bessel = |x: f64| {
        let (mut sum, mut one) = (1.0, 1.0);
        for k in 1..30 {
            one *= (x / 2.0 / f64::from(k)).powi(2);
            sum += one;
        }
        sum
    };
    std::array::from_fn(|i| {
        let x = i as f64 - (HALF as f64 - 1.0) - part;
        let angle = std::f64::consts::PI * x;
        let sine = if x.abs() < 1e-12 { 1.0 } else { angle.sin() / angle };
        let side = x / HALF as f64;
        let window = bessel(10.0 * (1.0 - side * side).max(0.0).sqrt()) / bessel(10.0);
        (sine * window) as f32
    })
}

/// The number between two frames, from the ones around it. The weights lie on a straight line between two places of the
/// table, which is right to 1 millionth.
fn between(around: &[Frame; 2 * HALF], part: f64) -> Frame {
    static TABLE: OnceLock<Vec<[f32; 2 * HALF]>> = OnceLock::new();
    let table = TABLE.get_or_init(|| (0..=PLACES).map(|k| weights(k as f64 / PLACES as f64)).collect());
    let place = part.clamp(0.0, 1.0) * PLACES as f64;
    let k = (place as usize).min(PLACES - 1);
    let (one, two, rest) = (&table[k], &table[k + 1], (place - k as f64) as f32);
    let mut sum = [0.0_f32; 2];
    for ((x, one), two) in around.iter().zip(one).zip(two) {
        let weight = one + (two - one) * rest;
        sum = [sum[0] + x[0] * weight, sum[1] + x[1] * weight];
    }
    sum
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
            begun: false,
            expected: None,
            volume: 0.0,
            heard: 0,
            unsure: 0.0,
            sound: Vec::new(),
            last: SILENCE,
            compared: 0,
            around: Vec::new(),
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
        self.receiver.piece(number, sound, told);
        // The judge counts for itself, and doesn't ask the receiver whether something is missing.
        if self.expected.is_some_and(|expected| expected != number) {
            self.begins();
        }
        self.expected = Some(number + sound.len() as u64);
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
        (self.begun, self.last) = (false, SILENCE);
    }

    /// How many frames of this player exist now, counted between two pieces as well.
    fn exists(&self, now: Nanos) -> Option<(f64, f64)> {
        let (count, moment) = self.mark?;
        let since = (now as f64 - moment as f64) * f64::from(self.rate) / 1e9;
        Some((count as f64 + since, since))
    }

    /// The card asks for a block. `got` is what the mixer had in this channel.
    pub fn block(&mut self, got: &[Frame], now: Nanos, bits: &mut Found, place: &mut Found, at: Nanos) -> Seen {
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
            self.begun = false;
        } else if !self.begun || ended {
            (self.begun, self.volume, self.heard, self.unsure) = (true, 0.0, 0, 0.0);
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
            let step = 1.0 + self.inlet.pace();
            if playing && !was {
                let begun = self.inlet.place() - n as f64 * step;
                seen.began = Some(exists - begun - line);
                self.compare(begun, step, got, place, at);
            } else if playing && !ended {
                seen.far = Some(exists - from - line);
                seen.faded = self.compare(from, step, got, place, at);
            }
            // Without a new piece for that long, there is nothing any more that could be heard.
            // On a busy computer the place that is read can be some milliseconds from where it should be. How far it may be is
            // asked elsewhere, so here the sound has to be loud at both places.
            let there = !(playing && was) || self.is_loud(from, n);
            seen.loud = since < line && self.is_loud(exists - line, n) && there;
        }
        seen
    }

    /// The frames around these places must have come one after the other. Two streams never touch each other: the old one
    /// ends, and the new one begins from silence.
    fn is_one_stream(&self, from: f64, to: f64, found: &mut Found, at: Nanos) -> bool {
        let first = (from as u64 + 1).saturating_sub(HALF as u64);
        let last = to as u64 + HALF as u64;
        let one = !self.streams.iter().any(|begins| (first + 1..last).contains(begins));
        if !one {
            found.add(at, || "what came before and after a hole, one behind the other".into());
        }
        one
    }

    /// Whether the numbers from a place on are the ones that the player has sent there. Says whether some are only quieter:
    /// the mixer fades when it finds so little in the reserve that the end is near (rule 106).
    fn compare(&mut self, from: f64, step: f64, got: &[Frame], found: &mut Found, at: Nanos) -> bool {
        let first = (from as u64 + 1).saturating_sub(HALF as u64);
        let last_place = from + (got.len() - 1) as f64 * step;
        let last = last_place as u64 + 1 + HALF as u64;
        if last > self.count || self.count - first > RING as u64 {
            found.add(at, || "a place that no piece has filled".into());
            return false;
        }
        if !self.is_one_stream(from, last_place, found, at) {
            return false;
        }
        let mut sound = std::mem::take(&mut self.around);
        sound.clear();
        sound.extend((first..last).map(|i| self.ring[i as usize % RING]));
        let mut faded = false;
        let mut wrong = None;
        let risen = self.heard as f32 > RISEN * self.rate as f32;
        self.heard += got.len();
        for (k, got) in got.iter().enumerate() {
            let place = from + k as f64 * step;
            let whole = place as u64;
            let begin = (whole + 1 - first) as usize - HALF.min(whole as usize + 1);
            let Some(around) = sound[begin..].first_chunk::<{ 2 * HALF }>() else { break };
            let peak = around.as_flattened().iter().fold(0.0_f32, |peak, x| peak.max(x.abs()));
            let want = between(around, place - whole as f64);
            // -70 dB. The rule allows -90 to -95.
            let most = 3e-4 * peak + 1e-7;
            self.unsure += STEP;
            let loud = usize::from(want[1].abs() > want[0].abs());
            let size = want[loud].abs();
            let right = if size > 8.0 * most {
                let (volume, error) = (got[loud] / want[loud], most / size);
                let is = (0..2).all(|i| (want[i] * volume - got[i]).abs() <= 2.0 * most);
                let near = (volume - self.volume).abs() <= self.unsure + 2.0 * error && volume <= 1.0 + error;
                (self.volume, self.unsure) = (volume.clamp(0.0, 1.0), 0.0);
                faded |= risen && volume < 1.0 - error;
                is && near
            } else {
                (0..2).all(|i| got[i].abs() <= want[i].abs() + most)
            };
            if !right {
                wrong = wrong.or(Some((k, *got, want)));
            }
        }
        self.compared += 1;
        self.around = sound;
        if let Some((k, got, want)) = wrong {
            found.add(at, || format!("frame {k}: {got:?} in place of {want:?}"));
        }
        faded && wrong.is_none()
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

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCKS: Blocks = Blocks { piece: 256, card: 128, late: 480 };

    fn sound(number: u64) -> Vec<Frame> {
        (number..number + 256).map(|k| [(k as f32 * 0.07).sin() * 0.5, (k as f32 * 0.013).cos() * 0.4]).collect()
    }

    /// A second of a player. `spoil` changes what the mixer had in each block, and `follows` says whether the receiver tells
    /// its reserve that pieces are missing.
    fn finds(jump: u64, spoil: impl Fn(usize, &mut [Frame])) -> u64 {
        finds_in(sound, 0..0, jump, spoil)
    }

    /// The same with another sound, and with blocks that a busy computer leaves out.
    fn finds_in(
        sound: impl Fn(u64) -> Vec<Frame>,
        left_out: std::ops::Range<u64>,
        jump: u64,
        spoil: impl Fn(usize, &mut [Frame]),
    ) -> u64 {
        let (feed, mut inlet) = input(48_000, BLOCKS);
        let mut mixer = Receiver::new(feed);
        let mut player = Player::new(48_000, BLOCKS, None);
        player.connects(48_000);
        mixer.begin(48_000).unwrap();
        let (mut bits, mut place) = (Found::default(), Found::default());
        for block in 0..400_u64 {
            let now = block * 128 * 1_000_000_000 / 48_000;
            if block.is_multiple_of(2) {
                let number = block * 128 + if block > 200 { jump } else { 0 };
                player.piece(number, &sound(number), now);
                mixer.piece(number, &sound(number), now);
            }
            if left_out.contains(&block) {
                continue;
            }
            let mut got = vec![SILENCE; 128];
            inlet.read(&mut got, now + 1000);
            spoil(block as usize, &mut got);
            player.block(&got, now + 1000, &mut bits, &mut place, now);
        }
        assert!(player.compared > 300, "{}", player.compared);
        place.count
    }

    #[test]
    fn each_number_is_compared() {
        assert_eq!(finds(0, |_, _| ()), 0);
        assert_eq!(finds(100_000, |_, _| ()), 0);
        // One frame of silence, one that is a little too loud, and a sudden step to half of the volume.
        assert!(
            finds(0, |block, got| if block == 301 {
                got[64] = SILENCE
            }) > 0
        );
        assert!(
            finds(0, |block, got| if block == 301 {
                got[9][1] += 0.001
            }) > 0
        );
        assert!(
            finds(0, |block, got| if block == 301 {
                got.iter_mut().for_each(|x| *x = x.map(|x| x * 0.5))
            }) > 0
        );
    }

    /// The volume rises only in what is really played, and it can't be seen while the player sends silence.
    #[test]
    fn a_sound_may_rise_unseen() {
        for first in 6..16 {
            for blocks in 1..5 {
                assert_eq!(finds_in(sound, first..first + blocks, 0, |_, _| ()), 0, "{first} {blocks}");
            }
        }
        for loud in (0..12_800).step_by(321) {
            let late = |number: u64| {
                let mut all = sound(number);
                all.iter_mut().zip(number..).filter(|(_, k)| *k < loud).for_each(|(x, _)| *x = SILENCE);
                all
            };
            assert_eq!(finds_in(late, 0..0, 0, |_, _| ()), 0, "{loud}");
        }
    }

    /// Whoever reads on over a hole joins two sounds that don't belong together, and every number of it was really sent.
    #[test]
    fn two_streams_never_touch() {
        let mut player = Player::new(48_000, BLOCKS, None);
        player.connects(48_000);
        for number in [0, 256, 512, 5120, 5376, 5632] {
            player.piece(number, &sound(number), number);
        }
        let mut found = Found::default();
        assert!(player.is_one_stream(100.0, 700.0, &mut found, 0));
        assert!(player.is_one_stream(800.0, 1000.0, &mut found, 0));
        assert!(!player.is_one_stream(700.0, 828.0, &mut found, 0));
        assert_eq!(found.count, 1);
    }
}
