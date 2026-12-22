//! A second deck that follows the same rules as the real one, "Exact rules" in `engine/SPEC.md`. It is written to be
//! obviously right, one output frame at a time, and it is slow. The number of each rule is next to its code.
//!
//! It keeps the list of every start and every stop since it was made. [`Reference::sound_at`] calculates any output frame
//! from that list alone.
//!
//! Where the rules allow two readings, `play_rules.rs` says which one is taken here, and why.

// Each test file uses only some of these.
#![allow(dead_code)]

pub mod tools;

use deck_core::{Deck, Frame, HEARD_MAX, Loaded, Press, ROOM, SILENCE, START_MS, STOP_MS};
use deck_core::{Stamped, State, Status, Track, frames_in, rise};
use std::collections::VecDeque;
use std::f64::consts::PI;

/// How much must be decoded ahead of the position before a sound starts or comes back (rule 24).
const AHEAD_MS: f64 = 50.0;

/// Room for the lists. They are reserved at once, because the bench stops a deck that reserves memory while it plays.
const HISTORY: usize = 8192;

/// Half the length of the filter, in frames of the slower rate. Ten times more than the ear needs.
const FILTER: f64 = 64.0;
const TAPS: usize = 640;

/// How far apart two right decks can be where a volume isn't full: a few roundings of a 32-bit number, or -120 dB.
pub const FADED: f32 = 1e-6;

/// The same where the sound is read between two frames. The spec allows false notes up to -90 dB for each pure note, and
/// the test tracks have four notes at once.
pub const FILTERED: f32 = 1.3e-4;

/// How close to the edge of a file, in track frames, a filter may still feel that edge.
const EDGE: f64 = 256.0;

/// A place this close to a border may fall on either side of it, because calculating with fractions is never exact.
const HAIR: f64 = 1e-6;

/// One start, and the stops that end it. This is the list from which every output frame is calculated.
#[derive(Debug, Clone, Copy)]
pub struct Start {
    /// Which track, counted from 0.
    pub track: usize,
    /// The rate of the file and of the card.
    pub file: u32,
    pub card: u32,
    /// The output frame where the volume begins to rise.
    pub at: u64,
    /// The track frame that sounds when the rise is over.
    pub from: f64,
    /// Whether `from` is a whole frame that no fraction ever touched.
    pub whole: bool,
    /// The output frame of a stop by the owner (rule 5).
    pub stop: Option<u64>,
    /// The output frame where the fall before a part that isn't decoded begins (rule 24).
    pub runs_out: Option<u64>,
    /// The output frame from which it is cut: the end of the track (rule 12) or another card (rule 26).
    pub cut: Option<u64>,
    /// Whether the file starts or stops loudly, or is so short that a filter can't be judged on it.
    loud_edges: bool,
    tiny: bool,
    len: Option<u64>,
}

impl Start {
    fn rise(&self) -> u64 {
        frames_in(START_MS, self.card)
    }

    fn fall(&self) -> u64 {
        frames_in(STOP_MS, self.card)
    }

    /// Rules 4 and 25: the place that belongs to output frame `n`.
    fn place(&self, n: u64) -> f64 {
        place(self.from, self.at + self.rise(), n, self.file, self.card)
    }

    /// The first output frame from which it is silent for ever.
    fn silent_from(&self) -> u64 {
        let ends = [self.stop.map(|s| s + self.fall()), self.runs_out.map(|s| s + self.fall()), self.cut];
        let first = ends.into_iter().flatten().min().unwrap_or(u64::MAX);
        // Rule 5: a stop at the same frame as its start makes no sound.
        if self.stop.is_some_and(|stop| stop <= self.at) { self.at } else { first }
    }

    fn exact_copy(&self) -> bool {
        self.whole && self.file == self.card
    }
}

/// The place at output frame `n`, when `from` sounds at output frame `at`. The product is exact and it is divided once,
/// so nothing adds up (rule 25).
fn place(from: f64, at: u64, n: u64, file: u32, card: u32) -> f64 {
    let frames = n as i128 - at as i128;
    from + (frames * i128::from(file)) as f64 / f64::from(card)
}

/// Where the track is while the deck plays.
#[derive(Debug, Clone, Copy)]
struct Going {
    /// The starting point.
    from: f64,
    whole: bool,
    /// The output frame of the start. `None` while it waits for the decoder.
    since: Option<u64>,
    /// The start in the history that sounds now. `None` while a part is missing.
    sounding: Option<usize>,
}

/// The reference deck.
#[derive(Debug)]
pub struct Reference {
    rate: u32,
    frame: u64,
    up: Box<[f32]>,
    down: Box<[f32]>,
    waiting: VecDeque<Stamped>,
    last_at: u64,
    /// Every track ever loaded. `None` once it is given back.
    tracks: Vec<Option<Loaded>>,
    returned: usize,
    history: Vec<Start>,
    state: State,
    /// Where the deck stands. Only while it doesn't play.
    position: f64,
    going: Option<Going>,
    cue: u64,
    quantize: bool,
    /// The release of Cue still has something to do (rule 16).
    held: bool,
    /// The output frame where the end of the track came, and what played, while the deck still stands there (rule 13).
    ended: Option<(u64, Going)>,
    /// Play and Cue presses heard before this output frame are ignored (rule 22).
    deaf_until: u64,
    /// What was heard before this output frame counts as heard at it (rule 26).
    heard_from: u64,
    /// What the decoder had ready when this block began (rule 24).
    decoded: u64,
    len: Option<u64>,
    missing: u64,
    unsure: Option<&'static str>,
}

impl Reference {
    pub fn new(rate: u32) -> Reference {
        let rate = rate.max(1);
        Reference {
            rate,
            frame: 0,
            up: rise(frames_in(START_MS, rate) as usize),
            down: rise(frames_in(STOP_MS, rate) as usize),
            waiting: VecDeque::with_capacity(ROOM),
            last_at: 0,
            tracks: Vec::with_capacity(HISTORY),
            returned: 0,
            history: Vec::with_capacity(HISTORY),
            state: State::Empty,
            position: 0.0,
            going: None,
            cue: 0,
            quantize: false,
            held: false,
            ended: None,
            deaf_until: 0,
            heard_from: 0,
            decoded: 0,
            len: None,
            missing: 0,
            unsure: None,
        }
    }

    /// Every start so far, with its stops.
    pub fn history(&self) -> &[Start] {
        &self.history
    }

    /// Why this script can't tell a right deck from a wrong one: somewhere the answer hung on the last digit of a
    /// fraction, or the rules leave it open.
    pub fn unsure(&self) -> Option<&'static str> {
        self.unsure
    }

    /// The volume of a start at output frame `n`.
    fn volume(&self, start: &Start, n: u64) -> f64 {
        if n < start.at || n >= start.silent_from() {
            return 0.0;
        }
        // Rule 4. After the rise the volume is full.
        let mut volume = self.up.get((n - start.at) as usize).map_or(1.0, |v| f64::from(*v));
        // Rule 5. The rise goes on during a fall, and the volumes are multiplied.
        for fall in [start.stop, start.runs_out].into_iter().flatten().filter(|fall| n >= *fall) {
            volume *= self.down.get((n - fall) as usize).map_or(0.0, |v| 1.0 - f64::from(*v));
        }
        volume
    }

    /// Output frame `n`, from the list alone. Rule 6: everything that sounds is added, and nothing is limited.
    pub fn sound_at(&self, n: u64) -> Frame {
        let mut sum = [0.0; 2];
        for start in &self.history {
            let volume = self.volume(start, n);
            if volume > 0.0
                && let Some(Some(loaded)) = self.tracks.get(start.track)
            {
                let frame = read(&loaded.track, start, start.place(n));
                sum[0] += volume * frame[0];
                sum[1] += volume * frame[1];
            }
        }
        sum.map(|side| side as f32)
    }

    /// How far another right deck may be from [`Reference::sound_at`] at output frame `n`. 0 means bit for bit.
    pub fn tolerance(&self, n: u64) -> f32 {
        let mut total = 0.0;
        for start in &self.history {
            // A filter may still ring just after the end of a file.
            let ring =
                if start.exact_copy() { 0 } else { (EDGE * f64::from(start.card) / f64::from(start.file)) as u64 };
            let until = start.silent_from();
            if n < start.at || until <= start.at || n >= until.saturating_add(ring) {
                continue;
            }
            if !start.exact_copy() {
                let place = start.place(n);
                let near = place < EDGE || start.len.is_some_and(|len| place > len as f64 - EDGE);
                if start.tiny || (start.loud_edges && near) {
                    return f32::INFINITY;
                }
                total += FILTERED;
            } else if n < start.at + start.rise() || [start.stop, start.runs_out].iter().flatten().any(|f| n >= *f) {
                total += FADED;
            }
        }
        // Adding two sounds rounds too.
        let sounding = self.history.iter().filter(|s| n >= s.at && n < s.silent_from()).count();
        if sounding > 1 { total + FADED } else { total }
    }

    fn track(&self) -> Option<&Loaded> {
        self.tracks.last()?.as_ref()
    }

    fn file(&self) -> u32 {
        self.track().map_or(1, |loaded| loaded.track.rate())
    }

    fn plays(&self) -> bool {
        matches!(self.state, State::Playing | State::Previewing)
    }

    /// The position that belongs to output frame `n`, while the deck plays.
    fn position_at(&self, going: Going, n: u64) -> f64 {
        let Some(since) = going.since else { return going.from };
        let full = since + frames_in(START_MS, self.rate);
        // Rule 11: the starting point until the rise is over.
        if n < full { going.from } else { place(going.from, full, n, self.file(), self.rate) }
    }

    fn position_now(&self) -> f64 {
        let position = self.going.map_or(self.position, |going| self.position_at(going, self.frame));
        self.len.map_or(position, |len| position.min(len as f64))
    }

    fn at_end(&self) -> bool {
        self.len.is_some_and(|len| self.position >= len as f64)
    }

    /// Rule 24: looks at the decoder, and corrects what turned out to be past the end.
    fn look(&mut self) {
        let Some(loaded) = self.track() else { return };
        let (len, decoded) = (loaded.track.len(), loaded.track.decoded());
        (self.len, self.decoded) = (len, decoded);
        let Some(len) = len else { return };
        if self.cue >= len {
            self.cue = 0;
        }
        self.position = self.position.min(len as f64);
        self.end();
    }

    /// Rule 12: the deck pauses by itself when no frame is left.
    fn end(&mut self) {
        let (Some(going), Some(len)) = (self.going, self.len) else { return };
        let left = len as f64 - self.position_at(going, self.frame);
        // Steps like 1, 2 or 1/2 are exact in binary numbers, so there is no last digit to get wrong.
        let exact_step = (f64::from(self.file()) / f64::from(self.rate) * 1024.0).fract() == 0.0;
        if left.abs() < HAIR && !(going.whole && exact_step) {
            self.unsure = Some("the end falls exactly on an output frame, and the rates differ");
        }
        if left > 0.0 {
            return;
        }
        if let Some(start) = going.sounding.and_then(|i| self.history.get_mut(i)) {
            start.cut = Some(self.frame);
        }
        self.going = None;
        self.state = State::Paused;
        self.position = len as f64;
        self.ended = Some((self.frame, going));
    }

    /// Everything that a frame needs before its sound: the presses, then the part of rule 24 that depends on time.
    fn before_frame(&mut self) {
        while self.waiting.front().is_some_and(|first| first.at <= self.frame) {
            let Some(next) = self.waiting.pop_front() else { break };
            self.take_effect(next);
        }
        self.follow_decoder();
    }

    /// Rule 24.
    fn follow_decoder(&mut self) {
        let Some(mut going) = self.going else { return };
        let now = self.frame;
        let fall = frames_in(STOP_MS, self.rate);
        let silent = going.sounding.is_none_or(|i| self.history.get(i).is_some_and(|s| s.silent_from() <= now));
        if silent {
            let position = self.position_at(going, now);
            let ahead = frames_in(AHEAD_MS, self.file()) as f64;
            if self.len.is_none() && self.decoded as f64 - position < ahead {
                going.sounding = None;
                self.missing += 1;
            } else if going.since.is_none() {
                going.since = Some(now);
                going.sounding = Some(self.start(now, going.from, going.whole));
            } else {
                // The position went on, so the sound comes back where it would have been without the hole.
                let full = now + frames_in(START_MS, self.rate);
                let from = self.position_at(going, full);
                going.sounding = Some(self.start(now, from, going.whole && self.file() == self.rate));
            }
        } else if let Some(start) = going.sounding.and_then(|i| self.history.get_mut(i))
            && self.len.is_none()
            && start.runs_out.is_none()
            && start.place(now + fall) >= self.decoded as f64
        {
            start.runs_out = Some(now);
        }
        self.going = Some(going);
    }

    /// Rule 4: adds a start to the history, and says which one it is.
    fn start(&mut self, at: u64, from: f64, whole: bool) -> usize {
        let (loud_edges, tiny) = self.track().map_or((false, false), |loaded| edges(&loaded.track));
        self.history.push(Start {
            track: self.tracks.len() - 1,
            file: self.file(),
            card: self.rate,
            at,
            from,
            whole,
            stop: None,
            runs_out: None,
            cut: None,
            loud_edges,
            tiny,
            len: self.len,
        });
        self.history.len() - 1
    }

    /// Plays from the position. The sound itself starts in [`Reference::follow_decoder`], in the same frame.
    fn go(&mut self, state: State) {
        self.state = state;
        self.going = Some(Going { from: self.position, whole: true, since: None, sounding: None });
        self.ended = None;
    }

    /// Rule 5: what plays now begins to fall, and the deck stands at `position`.
    fn stop(&mut self, position: f64) {
        if let Some(start) = self.going.and_then(|going| going.sounding).and_then(|i| self.history.get_mut(i)) {
            let now = self.frame;
            let fall = frames_in(STOP_MS, self.rate);
            if self.len.is_none() && start.runs_out.is_none() && start.place(now + 2 * fall) >= self.decoded as f64 {
                self.unsure = Some("a stop just before the decoded part runs out");
            }
            start.stop = Some(now);
        }
        self.going = None;
        self.ended = None;
        self.state = State::Paused;
        self.position = position;
    }

    /// Rule 10: the whole track frame that was heard at output frame `heard`.
    fn heard_place(&mut self, going: Going, heard: u64) -> f64 {
        let place = self.position_at(going, heard);
        if ((place - place.floor()) - 0.5).abs() < HAIR {
            self.unsure = Some("a pause exactly between two track frames");
        }
        // Rule 9: a paused position is a whole frame. It is never past the last one.
        self.len.map_or(place.round(), |len| place.round().min(len.saturating_sub(1) as f64))
    }

    fn take_effect(&mut self, stamped: Stamped) {
        // Rule 3: at most a second old. Rule 26: what was heard before the card changed counts as heard at the change.
        let second = (HEARD_MAX * f64::from(self.rate)).round() as u64;
        let heard = stamped.heard.max(self.frame.saturating_sub(second)).max(self.heard_from).min(self.frame);
        // Rule 22.
        let deaf = heard < self.deaf_until;
        match stamped.press {
            Press::Load(loaded) => self.load(loaded),
            Press::Play if !deaf => self.play(heard),
            Press::CueDown if !deaf => self.cue_down(),
            Press::Play | Press::CueDown => {}
            Press::CueUp => self.cue_up(),
            Press::Quantize(on) => self.quantize = on,
            Press::LoopIn | Press::LoopOut | Press::LoopExit => todo!("step 2"),
            Press::Tempo(_) | Press::KeyLock(_) => todo!("step 3"),
        }
    }

    fn play(&mut self, heard: u64) {
        match (self.state, self.going) {
            // Rule 14.
            (State::Previewing, _) => {
                self.state = State::Playing;
                self.held = false;
            }
            // Rules 10 and 13.
            (State::Playing, Some(going)) => {
                let position = self.heard_place(going, heard);
                self.stop(position);
            }
            (State::Paused, _) if self.at_end() => {
                // Rule 13: they still heard the track, so they meant to pause. Rule 16: with Cue held, nothing.
                if let Some((end, going)) = self.ended
                    && heard < end
                    && !self.held
                {
                    self.position = self.heard_place(going, heard);
                    self.ended = None;
                }
            }
            (State::Paused, _) => self.go(State::Playing),
            _ => {}
        }
    }

    fn cue_down(&mut self) {
        let cue = self.cue as f64;
        match self.state {
            // Rule 20.
            State::Empty | State::Previewing => return,
            // Rule 15.
            State::Playing => self.stop(cue),
            // Rule 19 comes before 16 and 17.
            State::Paused if self.at_end() => {
                self.position = cue;
                self.ended = None;
            }
            // Rules 9 and 16.
            State::Paused if (self.position - cue).abs() < 0.5 => {
                self.go(State::Previewing);
                self.held = true;
                return;
            }
            // Rules 17 and 18.
            State::Paused => {
                let beats = self.track().filter(|_| self.quantize).map(|loaded| &loaded.beats);
                let beat = beats.and_then(|beats| beats.nearest(self.position, self.len));
                let last = self.len.map_or(u64::MAX, |len| len.saturating_sub(1));
                self.cue = (beat.unwrap_or(self.position).round() as u64).min(last);
                self.position = self.cue as f64;
            }
        }
        // A new press takes the place of an older one that was still held.
        self.held = false;
    }

    /// Rules 16 and 20.
    fn cue_up(&mut self) {
        if !self.held {
            return;
        }
        self.held = false;
        self.stop(self.cue as f64);
    }

    /// Rule 21.
    fn load(&mut self, loaded: Loaded) {
        // Rule 22. A Cue that is still held after the end belongs to the old track too.
        if self.plays() || self.held {
            self.deaf_until = self.frame;
        }
        if self.plays() {
            self.stop(0.0);
        }
        self.tracks.push(Some(loaded));
        self.state = State::Paused;
        self.position = 0.0;
        self.cue = 0;
        self.held = false;
        self.ended = None;
        self.look();
    }

    /// Places for tracks that are taken: each load that waits, and each track that isn't given back yet, but for the one
    /// on the deck.
    fn places_taken(&self) -> usize {
        let loads = self.waiting.iter().filter(|s| matches!(s.press, Press::Load(_))).count();
        loads + (self.tracks.len() - self.returned).saturating_sub(1)
    }
}

impl Deck for Reference {
    fn press(&mut self, mut stamped: Stamped) -> Result<(), Stamped> {
        // Rule 23: without a place to give a track back, the load is refused.
        let full = matches!(stamped.press, Press::Load(_)) && self.places_taken() >= ROOM;
        if self.waiting.len() >= ROOM || full {
            return Err(stamped);
        }
        stamped.heard = stamped.heard.min(stamped.at);
        stamped.at = stamped.at.max(self.last_at);
        self.last_at = stamped.at;
        self.waiting.push_back(stamped);
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        // Rule 24: once in each block.
        self.look();
        for slot in out {
            self.before_frame();
            *slot = self.sound_at(self.frame);
            self.frame += 1;
            self.end();
        }
    }

    fn status(&self) -> Status {
        Status {
            frame: self.frame,
            state: self.state,
            track: self.tracks.len() as u64,
            position: self.position_now(),
            cue: self.cue,
            quantize: self.quantize,
            missing: self.missing,
            ..Status::default()
        }
    }

    /// Rule 23: a track goes back when nothing on the deck can sound from it any more.
    fn take_back(&mut self) -> Option<Loaded> {
        let old = self.tracks.len().saturating_sub(1);
        for (i, slot) in self.tracks.iter_mut().enumerate().take(old) {
            let sounds = self.history.iter().any(|s| s.track == i && s.silent_from() > self.frame);
            if slot.is_some() && !sounds {
                self.returned += 1;
                return slot.take();
            }
        }
        None
    }

    /// Rule 26.
    fn set_rate(&mut self, rate: u32) {
        // Presses still waiting take effect first. A start becomes a sound only when a frame is made, so they make none.
        while let Some(next) = self.waiting.pop_front() {
            self.take_effect(next);
        }
        self.last_at = self.last_at.min(self.frame);
        // To the nearest whole frame, and never past the last one.
        let position = self.position_now().round();
        let position = self.len.map_or(position, |len| position.min(len.saturating_sub(1) as f64));
        for start in &mut self.history {
            start.cut = Some(start.cut.map_or(self.frame, |cut| cut.min(self.frame)));
        }
        self.rate = rate.max(1);
        self.up = rise(frames_in(START_MS, self.rate) as usize);
        self.down = rise(frames_in(STOP_MS, self.rate) as usize);
        self.heard_from = self.frame;
        if self.going.is_some() {
            self.going = Some(Going { from: position, whole: true, since: None, sounding: None });
        }
    }
}

/// One frame of a track at any place, in 64-bit numbers.
fn read(track: &Track, start: &Start, place: f64) -> [f64; 2] {
    // Rule 8: silence before the first frame and after the last one.
    if place < 0.0 || track.len().is_some_and(|len| place >= len as f64) {
        return [0.0; 2];
    }
    if start.exact_copy() {
        let mut one = [SILENCE];
        track.read(place as i64, &mut one);
        return one[0].map(f64::from);
    }
    // When the card is slower than the file, notes that the card can't play must go, or they come out as false ones.
    let cutoff = (f64::from(start.card) / f64::from(start.file)).min(1.0);
    let half = (FILTER / cutoff).min(TAPS as f64 / 2.0);
    let first = (place - half).ceil();
    let mut taps = [SILENCE; TAPS];
    let count = ((place + half).floor() - first) as usize + 1;
    let taps = &mut taps[..count.min(TAPS)];
    track.read(first as i64, taps);

    // Each frame weighs sinc(cutoff * distance) times a Blackman-Harris window. The two turns advance by a fixed angle
    // from one frame to the next, so their sines are turned on instead of calculated again.
    let mut wave = Turning::new(PI * cutoff * (first - place), PI * cutoff);
    let mut window = Turning::new(PI * (first - place) / half, PI / half);
    let (mut sum, mut weights) = ([0.0; 2], 0.0);
    for (i, frame) in taps.iter().enumerate() {
        let x = PI * cutoff * (first + i as f64 - place);
        let sinc = if x.abs() < 1e-9 { 1.0 } else { wave.sin / x };
        let c = window.cos;
        let (c2, c3) = (2.0 * c * c - 1.0, 4.0 * c * c * c - 3.0 * c);
        let weight = sinc * (0.35875 + 0.48829 * c + 0.14128 * c2 + 0.01168 * c3);
        sum[0] += weight * f64::from(frame[0]);
        sum[1] += weight * f64::from(frame[1]);
        weights += weight;
        wave.step();
        window.step();
    }
    sum.map(|side| side / weights)
}

/// The sine and cosine of an angle that grows by the same step each time.
struct Turning {
    sin: f64,
    cos: f64,
    step_sin: f64,
    step_cos: f64,
}

impl Turning {
    fn new(angle: f64, step: f64) -> Turning {
        Turning { sin: angle.sin(), cos: angle.cos(), step_sin: step.sin(), step_cos: step.cos() }
    }

    fn step(&mut self) {
        let sin = self.sin * self.step_cos + self.cos * self.step_sin;
        self.cos = self.cos * self.step_cos - self.sin * self.step_sin;
        self.sin = sin;
    }
}

/// Whether a track starts or stops loudly, and whether it is too short to judge a filter on.
fn edges(track: &Track) -> (bool, bool) {
    let mut ends = [SILENCE; 2];
    track.read(0, &mut ends[..1]);
    if let Some(len) = track.len() {
        track.read(len as i64 - 1, &mut ends[1..]);
    }
    let loud = ends.iter().flatten().any(|n| n.abs() > 1e-3);
    (loud, track.len().is_some_and(|len| len < 2000))
}
