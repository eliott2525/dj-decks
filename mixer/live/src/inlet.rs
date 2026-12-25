//! One player with a clock of its own, seen from the mixer.

use crate::between::{Between, HALF, TAPS};
use crate::pace::Pace;
use crate::reserve::{Feed, Look, Reserve};
use crate::view::State;
use crate::{Nanos, nanos};
use mixer_core::{Frame, SILENCE};
use std::sync::Arc;

/// The longest part that is made in one go.
const PART: usize = 4096;

/// How long the last sound of a player that goes away fades.
const FADE_MS: u32 = 2;

/// How long the first sound of a player that comes takes to rise.
const RISE_MS: u32 = 10;

/// For this long after a start, a reserve that is much too full starts again at its line. See [`Inlet::jump`].
const FRESH_MS: u32 = 200;

/// The fewest frames that there is room for, so that a card may ask for up to 4,096 at once.
const ROOM: usize = 16_384;

/// After this time without a piece, the player counts as gone.
const LATE: Nanos = 100_000_000;

/// How large the pieces of a player and the blocks of the mixer's card are, in frames. They decide the delay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blocks {
    /// The longest piece that the player sends in one go.
    pub piece: usize,
    /// The longest block that the mixer's card asks for. When a longer one comes, the reserve grows with it, up to 4,096.
    pub card: usize,
    /// How much later than usual a piece may come before the player starts to fade.
    pub late: usize,
}

impl Default for Blocks {
    /// 128 frames for both, and 1 ms.
    fn default() -> Self {
        Self { piece: 128, card: 128, late: 48 }
    }
}

impl Blocks {
    /// How much of a player is kept in reserve, in frames. Every sound waits that long.
    ///
    /// One piece, because the next one may only just be on its way. One block, because the card takes that at once. Half of
    /// the numbers around a place, because they come after it. The last fade. And what may come late.
    pub fn line(self, rate: u32) -> usize {
        self.piece + self.card + HALF + fade(rate) + self.late
    }
}

fn fade(rate: u32) -> usize {
    (rate * FADE_MS / 1000) as usize
}

/// From 0 to 1, so smoothly that a short fade makes no click. Exactly 1 at 1.
fn soft(x: f64) -> f64 {
    x * x * x * (10.0 - x * (15.0 - 6.0 * x))
}

/// The mixer's end of a player. It belongs to the callback of the mixer's card.
#[derive(Debug)]
pub struct Inlet {
    reserve: Arc<Reserve>,
    between: Between,
    pace: Pace,
    rate: u32,
    blocks: Blocks,
    line: usize,
    /// The place that is read now: a frame, and a part of the way to the next one.
    at: u64,
    part: f64,
    /// The first frame that may be used.
    from: u64,
    /// The start of the stream and the end of what had arrived, as they were at the last look.
    start: u64,
    seen: u64,
    /// The last sound ends here, because what comes after it belongs to another stream or another place.
    end: Option<u64>,
    /// From 0 to 1. It falls to 0 in the last 2 ms that there are.
    volume: f64,
    playing: bool,
    /// The sound ends only to go on at another place: the reserve isn't where it should be, but nothing is missing.
    jump: bool,
    /// Frames since the first start after the player was gone.
    age: u64,
    /// The sound ended, and no piece has come since.
    gap: bool,
    /// How far the reserve is above its line.
    far: f64,
    /// Whether something has ever come, and when the last piece was noticed.
    came: bool,
    news: Nanos,
    open: bool,
    refused: u32,
    stops: u64,
    window: Vec<Frame>,
}

/// Makes the two ends of one player. All memory is reserved here.
pub fn input(rate: u32, blocks: Blocks) -> (Feed, Inlet) {
    let line = blocks.line(rate);
    let room = (4 * line).max(ROOM).next_power_of_two();
    let reserve = Arc::new(Reserve::new(room));
    let inlet = Inlet {
        reserve: reserve.clone(),
        between: Between::new(),
        pace: Pace::default(),
        rate,
        blocks,
        line,
        at: 0,
        part: 0.0,
        from: 0,
        start: 0,
        seen: 0,
        end: None,
        volume: 0.0,
        playing: false,
        jump: false,
        age: 0,
        gap: false,
        far: 0.0,
        came: false,
        news: 0,
        open: false,
        refused: 0,
        stops: 0,
        window: vec![SILENCE; PART + PART / 256 + TAPS],
    };
    (Feed { reserve, rate, at: 0 }, inlet)
}

impl Inlet {
    /// The next frames of this player, at the pace of the mixer's card. What isn't there is silence: it never waits.
    pub fn read(&mut self, out: &mut [Frame], now: Nanos) {
        if out.len() > self.blocks.card {
            // Otherwise there would never be enough for a whole block, and the player would stay silent.
            self.blocks.card = out.len();
            self.line = self.blocks.line(self.rate);
            self.jump = self.playing && self.end.is_none();
        }
        let mut done = 0;
        for out in out.chunks_mut(PART) {
            self.read_part(out, now + nanos(done, self.rate));
            done += out.len();
        }
    }

    fn read_part(&mut self, out: &mut [Frame], now: Nanos) {
        let look = self.reserve.look();
        (self.open, self.refused) = (look.open, look.refused);
        if look.written != self.seen {
            (self.came, self.gap) = (true, false);
            self.news = now;
        }
        if look.start != self.start {
            // The old stream ends where it was at the last look, at the latest. That is always enough for the fade.
            if self.playing && self.end.is_none() {
                self.end = Some(look.start.min(self.seen));
                self.jump = false;
            }
            self.start = look.start;
        }
        self.seen = look.written;
        if !self.playing {
            self.begin(&look, now, out.len());
        }
        let made = if self.playing { self.play(&look, now, out) } else { 0 };
        for x in out.iter_mut().skip(made) {
            *x = SILENCE;
        }
        self.reserve.release(if self.playing { (self.at + 1).saturating_sub(HALF as u64) } else { self.from });
    }

    /// Starts to play when the reserve is at its line. So the delay is the same after each return.
    fn begin(&mut self, look: &Look, now: Nanos, frames: usize) {
        let (half, line) = (HALF as u64, self.line as u64);
        self.from = self.from.max(self.start).max(look.written.saturating_sub(line + 2 * half));
        let (count, since) = look.sent(now, self.rate);
        // An old piece says nothing about where the player is now.
        if since.abs() > self.line as f64 {
            return;
        }
        let place = count + since - self.line as f64;
        if place < (self.from + half) as f64 {
            return;
        }
        let at = place as u64;
        if look.written < at + half + (frames + fade(self.rate)) as u64 {
            return;
        }
        (self.at, self.part, self.volume, self.end, self.playing) = (at, place - at as f64, 0.0, None, true);
        self.pace.begin();
    }

    /// Plays until the block is full or the sound ends. Says how many frames it made.
    fn play(&mut self, look: &Look, now: Nanos, out: &mut [Frame]) -> usize {
        let line = self.line as f64;
        let fade = fade(self.rate);
        let (count, since) = look.sent(now, self.rate);
        self.far = count + since.clamp(-line, line) - (self.at as f64 + self.part) - line;
        // The card stood still for a while and the reserve is much too full, or what had come late came one after the other
        // while it began. Correcting that with the speed would take seconds, so it fades out and starts again at the line.
        let fresh = self.age < u64::from(self.rate * FRESH_MS / 1000);
        self.jump |= self.end.is_none() && (self.far > line || fresh && self.far > (self.blocks.late + fade) as f64);
        if self.end.is_none() && self.jump {
            self.end = Some(look.written.min(self.at + (HALF + fade) as u64));
        }
        self.age += out.len() as u64;
        if self.end.is_none() {
            self.pace.see(self.far, out.len() as f64 / f64::from(self.rate), self.rate);
        }
        let step = 1.0 + self.pace.now();

        let first = (self.at + 1).saturating_sub(HALF as u64);
        let there = self.end.unwrap_or(look.written).saturating_sub(first) as usize;
        let copied = there.min(out.len() + out.len() / 256 + TAPS).min(self.window.len());
        if let Some(window) = self.window.get_mut(..copied) {
            self.reserve.copy(first, window);
        }
        let mut skip = 0;
        for (made, out) in out.iter_mut().enumerate() {
            let around = self.window.get(..copied).and_then(|w| w.get(skip..skip + TAPS));
            let Some(around) = around else {
                self.finish();
                return made;
            };
            let left = there - (skip + TAPS);
            self.volume = if left < fade {
                self.volume - 1.0 / fade as f64
            } else {
                (self.volume + 1000.0 / f64::from(RISE_MS * self.rate)).min(1.0)
            };
            if self.volume <= 0.0 {
                self.finish();
                return made;
            }
            let volume = soft(self.volume);
            *out = self.between.at(around, self.part).map(|x| (x * volume) as f32);
            self.part += step;
            let whole = self.part as usize;
            self.part -= whole as f64;
            self.at += whole as u64;
            skip += whole;
        }
        out.len()
    }

    /// The sound is over. The reserve has to fill again.
    fn finish(&mut self) {
        self.from = self.start.max(self.at);
        (self.playing, self.volume, self.end) = (false, 0.0, None);
        self.stops += 1;
        if !std::mem::take(&mut self.jump) {
            (self.age, self.gap) = (0, true);
        }
    }

    /// The mixer's card was away. Silent at once, and the reserve fills again: what is in it is old. [`crate::LiveMixer`]
    /// calls it. A test that has an inlet of its own does the same.
    pub fn rest(&mut self) {
        let look = self.reserve.look();
        (self.seen, self.start, self.from) = (look.written, look.start, look.written);
        (self.playing, self.volume, self.end) = (false, 0.0, None);
        (self.jump, self.age, self.gap) = (false, 0, false);
    }

    /// What the mixer knows about this player.
    pub fn state(&self, now: Nanos) -> State {
        let late = now.saturating_sub(self.news) > LATE;
        match self {
            Self { playing: true, .. } => State::Playing,
            Self { refused: 1.., .. } => State::Refused,
            Self { came: false, .. } => State::Never,
            Self { open: true, gap: true, .. } if !late => State::Late,
            Self { open: true, .. } if !late => State::Filling,
            _ => State::Stopped,
        }
    }

    /// How many frames are in reserve, as long as it plays.
    pub fn reserve(&self) -> f64 {
        if self.playing { self.far + self.line as f64 } else { 0.0 }
    }

    /// How many frames there should be. Every sound of this player waits that long.
    pub fn line(&self) -> usize {
        self.line
    }

    /// How much faster than the mixer's card the player's clock is, as far as it is known.
    pub fn pace(&self) -> f64 {
        self.pace.now()
    }

    /// The rate of a player that can't be used, or 0.
    pub(crate) fn refused(&self) -> u32 {
        self.refused
    }

    /// How often its sound came to an end.
    pub fn stops(&self) -> u64 {
        self.stops
    }

    /// Frames that were thrown away before they reached the mixer.
    pub fn lost(&self) -> u64 {
        self.reserve.lost()
    }

    /// The longest piece that came so far. When it is longer than [`Blocks::piece`], the reserve is too small.
    pub fn longest(&self) -> usize {
        self.reserve.longest()
    }

    /// How many frames had arrived at the last look, and with which one the newest stream began. The same pieces with the
    /// same looks give the same sound, so a test can play a recorded evening again.
    pub fn noticed(&self) -> [u64; 2] {
        [self.seen, self.start]
    }

    /// The frame of the player that is read next, with the part of the way to the one after it.
    pub fn place(&self) -> f64 {
        self.at as f64 + self.part
    }
}
