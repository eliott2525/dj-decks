//! A second deck that follows the same rules as the real one, "Exact rules" in `engine/SPEC.md`. It is written to be
//! obviously right, one output frame at a time, and it is slow. The number of each rule is next to its code.
//!
//! It keeps the list of every start, every stop and every jump since it was made. [`Reference::sound_at`] calculates any
//! output frame from that list alone. Loops are in [`loops`].
//!
//! Where the rules allow two readings, `play_rules.rs` and `loop_rules.rs` say which one is taken here, and why.

// Each test file uses only some of these.
#![allow(dead_code)]

pub mod compare;
mod filter;
pub mod loops;
pub mod machines;
pub mod tempo;
pub mod tools;

use deck_core::{Beats, Stamped, State, Status, Track, frames_in, rise};
use deck_core::{Deck, Frame, HEARD_MAX, LOOP_LONG_MS, LOOP_MS, LOOP_SHORT_MS, Loaded, Press, ROOM, START_MS, STOP_MS};
use filter::{edges, read};
use loops::{Blend, Cancelled, Event, Lap, Laps, Looping, Mark, Path, Planted, SAME, nearest};
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::Arc;
use tempo::{How, Leg, Voice, Way};

/// How much must be decoded ahead of the position before a sound starts or comes back (rule 24).
const AHEAD_MS: f64 = 50.0;

/// Room for the lists. They are reserved at once, because the bench stops a deck that reserves memory while it plays.
const HISTORY: usize = 8192;

/// How far apart two right decks can be where a volume isn't full: a few roundings of a 32-bit number, or -120 dB.
pub const FADED: f32 = 1e-6;

/// The same where the sound is read between two frames. Two good readers of the test notes differ by less than -94 dB.
pub const FILTERED: f32 = 2e-5;

/// How close to the edge of a file, in track frames, a filter may still feel that edge.
const EDGE: f64 = 256.0;

/// A place this close to a border may fall on either side of it, because calculating with fractions is never exact.
const HAIR: f64 = 1e-6;

/// One rise of the volume, and the falls that end it. This is the list from which every output frame is calculated.
#[derive(Debug, Clone, Copy)]
pub struct Start {
    /// What it plays, in the list of paths. The sound that comes back after a hole is on the same path (rule 24).
    path: usize,
    /// The output frame where the volume begins to rise.
    at: u64,
    /// How many output frames a start and a stop last on this card.
    rise: u64,
    fall: u64,
    /// The output frame of a stop by the owner (rule 5).
    stop: Option<u64>,
    /// The output frame where the fall before a part that isn't decoded begins (rule 24).
    runs_out: Option<u64>,
    /// The output frame from which it is cut: the end of the track (rule 12) or another card (rule 26).
    cut: Option<u64>,
    /// Whether the file starts or stops loudly, or is so short that a filter can't be judged on it.
    loud_edges: bool,
    tiny: bool,
    len: Option<u64>,
    /// How well its sound is known: `first_way..last_way` in the list of the deck, or to the end of it while it is the
    /// newest one.
    first_way: usize,
    last_way: Option<usize>,
    /// Rule 43: how many moves the path had when the sound began to fall.
    last_leg: Option<usize>,
}

impl Start {
    /// The first output frame from which it is silent for ever.
    fn silent_from(&self) -> u64 {
        let ends = [self.stop.map(|s| s + self.fall), self.runs_out.map(|s| s + self.fall), self.cut];
        let first = ends.into_iter().flatten().min().unwrap_or(u64::MAX);
        // Rule 5: a stop at the same frame as its start makes no sound.
        if self.stop.is_some_and(|stop| stop <= self.at) { self.at } else { first }
    }
}

/// Where the track is while the deck plays.
#[derive(Debug, Clone, Copy)]
struct Going {
    /// The starting point, a whole track frame.
    from: f64,
    /// The output frame of the press that started it, and the speed then.
    since: u64,
    speed: f64,
    /// Whether key lock was on when that press took effect, and whether the tempo moved just before it, at the same frame.
    locked: bool,
    moved: bool,
    /// Its path. `None` while the start waits for the decoder.
    path: Option<usize>,
    /// The start in the history that sounds now. `None` while a part is missing.
    sounding: Option<usize>,
    lap: Lap,
}

impl Going {
    fn new(from: f64, since: u64, speed: f64, locked: bool) -> Going {
        Going { from, since, speed, locked, moved: false, path: None, sounding: None, lap: Lap::default() }
    }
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
    /// Rule 23a: the beats that were replaced and aren't given back yet, each with the number of tracks loaded before.
    old_beats: VecDeque<Loaded>,
    /// What beats come back with when no track is on the deck.
    empty: Arc<Track>,
    history: Vec<Start>,
    paths: Vec<Path>,
    blends: Vec<Blend>,
    cancelled: Vec<Cancelled>,
    state: State,
    /// Where the deck stands. Only while it doesn't play.
    position: f64,
    going: Option<Going>,
    cue: u64,
    quantize: bool,
    /// The release of Cue still has something to do (rule 16).
    held: bool,
    /// The output frame where the position reached the end of the track, and what played, while the deck still stands there (rule 13).
    ended: Option<(u64, Going)>,
    /// Play and Cue presses heard before this output frame are ignored (rule 22).
    deaf_until: u64,
    /// What was heard before this output frame counts as heard at it (rule 26).
    heard_from: u64,
    /// What the decoder had ready when this block began (rule 24).
    decoded: u64,
    len: Option<u64>,
    missing: u64,
    /// The start that Loop in marked, and the loop that is on (rules 27 and 28).
    mark: Option<Mark>,
    looping: Option<Looping>,
    /// The length of the blend at a jump, in milliseconds (rule 31).
    loop_blend: f64,
    /// Where the slider stands (rule 40), and whether a move waits for the end of a start (rule 42).
    tempo: f64,
    move_waits: bool,
    /// The output frame of the last move, and the sound that began to fall after it at that same frame.
    moved_at: Option<u64>,
    moved_fall: Option<usize>,
    legs: Vec<Leg>,
    key_lock: bool,
    voice: Voice,
    ways: Vec<Way>,
    /// The output frame of the last press for a loop, or of a new length for the blend.
    loop_at: u64,
    /// From this output frame on, the grain machine that was needed last is surely ready.
    ready_at: u64,
    /// How many output frames the places of the grains may be off. Infinite when the grain machine has long grains.
    pub loose: f64,
    unsure: Cell<Option<(&'static str, u64)>>,
    /// One bit for each [`Event`].
    seen: Cell<u64>,
    planted: Option<Planted>,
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
            old_beats: VecDeque::with_capacity(HISTORY),
            empty: Track::from_frames(rate, &[]),
            history: Vec::with_capacity(HISTORY),
            paths: Vec::with_capacity(HISTORY),
            blends: Vec::with_capacity(HISTORY),
            cancelled: Vec::with_capacity(HISTORY),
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
            mark: None,
            looping: None,
            loop_blend: LOOP_MS,
            tempo: 0.0,
            move_waits: false,
            moved_at: None,
            moved_fall: None,
            legs: Vec::with_capacity(HISTORY),
            key_lock: false,
            voice: Voice::Direct,
            ways: Vec::with_capacity(2 * HISTORY),
            loop_at: 0,
            ready_at: 0,
            loose: f64::INFINITY,
            unsure: Cell::new(None),
            seen: Cell::new(0),
            planted: None,
        }
    }

    /// A deck that makes one mistake, to test the tests.
    pub fn with(rate: u32, mistake: Planted) -> Reference {
        Reference { planted: Some(mistake), ..Reference::new(rate) }
    }

    /// From which output frame on this script can't tell a right deck from a wrong one, and why: the answer hung on the
    /// last digit of a fraction, or the rules leave it open.
    pub fn unsure(&self) -> Option<(&'static str, u64)> {
        self.unsure.get()
    }

    fn doubt(&self, why: &'static str) {
        if self.unsure.get().is_none() {
            self.unsure.set(Some((why, self.frame)));
        }
    }

    fn fall(&self) -> u64 {
        frames_in(STOP_MS, self.rate)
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
            let path = &self.line_of(start);
            if volume > 0.0
                && let Some(Some(loaded)) = self.tracks.get(path.track)
            {
                // Rule 47: how many track frames one output frame is now.
                let step = f64::from(path.file) * self.speed_at(path, n) / f64::from(path.card);
                let exact = self.exact_copy(path, n);
                // Rule 35: a start or a stop multiplies both laps of a blend.
                for (offset, share) in self.sounding(path, n) {
                    let place = self.straight(path, n) - offset as f64;
                    // Rule 24: a press that leaves less room than its fall needs. The rules leave open how it sounds.
                    let margin = if exact { 0.0 } else { self.margin_at(start, n) };
                    if loaded.track.len().is_none() && place + margin >= loaded.track.decoded() as f64 {
                        self.doubt("a fall is cut short, because the decoded part runs out");
                    }
                    let frame = read(&loaded.track, exact, step, place);
                    sum[0] += volume * share * frame[0];
                    sum[1] += volume * share * frame[1];
                }
            }
        }
        sum.map(|side| side as f32)
    }

    /// The path of a start. A sound that falls keeps the line it had (rule 43).
    fn line_of(&self, start: &Start) -> Path {
        let path = self.paths[start.path];
        if self.has(Planted::MoveTouchesFall) {
            return path;
        }
        Path { last_leg: start.last_leg.unwrap_or(path.last_leg), ..path }
    }

    /// The laps that aren't silent at output frame `n`.
    fn sounding(&self, path: &Path, n: u64) -> impl Iterator<Item = (u64, f64)> {
        let laps: Laps = self.laps_at(path, n);
        laps.into_iter().filter(|lap| lap.1 > 0.0)
    }

    /// How far another right deck may be from [`Reference::sound_at`] at output frame `n`. 0 means bit for bit.
    pub fn tolerance(&self, n: u64) -> f32 {
        let mut total = 0.0;
        for start in &self.history {
            let path = &self.line_of(start);
            let exact = self.exact_copy(path, n);
            // A filter may still ring just after the end of a file.
            let ring = if exact { 0 } else { (EDGE * f64::from(path.card) / f64::from(path.file)) as u64 };
            let until = start.silent_from();
            if n < start.at || until <= start.at || n >= until.saturating_add(ring) {
                continue;
            }
            let blending = self.laps_at(path, n)[0].1 > 0.0;
            let how = self.how_of(start, n);
            // Only soft low notes have one right answer between two frames.
            if how == How::Unknown || ((!exact || how == How::Loosely) && (start.tiny || start.loud_edges)) {
                return f32::INFINITY;
            }
            if how == How::Loosely {
                total += self.loose(path.card) + self.joined(path, n);
            } else if how == How::Summed {
                total += FADED;
            }
            if !exact {
                total += FILTERED;
            } else if n < start.at + start.rise || [start.stop, start.runs_out].iter().flatten().any(|f| n >= *f) {
                total += FADED;
            }
            if blending {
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
        let Some(path) = going.path.map(|index| &self.paths[index]) else { return going.from };
        // Rule 11: the starting point until the rise is over.
        if n < path.full {
            return going.from;
        }
        let moved = if self.has(Planted::KeyLockMoves) && self.voice == Voice::Stretched { 0.25 } else { 0.0 };
        // A lap that became slower during its blend can still be before the start of the loop, and so before the track.
        self.lap_place(path, n).max(0.0) + moved
    }

    /// The place of the next output frame. A jump that begins there already counts (rule 32).
    fn place_now(&self) -> f64 {
        let Some(going) = self.going else { return self.position };
        let path = going.path.map(|index| &self.paths[index]).filter(|path| self.frame >= path.full);
        path.and_then(|path| self.next_place(path, going.lap, self.frame))
            .map_or_else(|| self.position_at(going, self.frame), |place| place.max(0.0))
    }

    fn position_now(&self) -> f64 {
        self.len.map_or(self.place_now(), |len| self.place_now().min(len as f64))
    }

    /// 0 while the track stands still, also while a start waits for the decoder.
    fn speed_now(&self) -> f64 {
        let path = self.going.and_then(|going| going.path).map(|index| self.paths[index]);
        path.map_or(0.0, |path| self.speed_at(&path, self.frame))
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
        self.cut_loop(len);
        if self.going.is_none() {
            self.position = self.folded(self.position.min(len as f64));
        }
        self.end();
    }

    /// Rule 12: the deck pauses by itself when no frame is left. Rule 36: not in a loop, which jumps instead.
    fn end(&mut self) {
        let (Some(going), Some(len), None) = (self.going, self.len, self.looping) else { return };
        let left = len as f64 - self.place_now();
        let path = going.path.map(|index| self.paths[index]);
        if left.abs() < HAIR && path.is_some_and(|path| !self.exact_copy(&path, u64::MAX) && !self.simple_line(&path)) {
            self.doubt("the end falls exactly on an output frame, and the rates differ");
        }
        if left > 0.0 {
            return;
        }
        // The way back after a late Exit can lead past the end (rule 29). The lap that played still falls to its end.
        self.follow_laps();
        let going = self.going.unwrap_or(going);
        let mut cut = self.frame;
        if let Some(index) = going.path
            && let Some(blend) = self.blend_at(&self.paths[index], self.frame).copied()
            && blend.until > self.frame
        {
            cut = blend.until;
            // An Exit during a blend: the way back comes after it, and only then the lap that played falls.
            if self.lap_place(&self.paths[index], cut) < len as f64 {
                let back = going
                    .lap
                    .back
                    .map(|(offset, left)| (offset, self.way_back_frames(&self.paths[index], &left, self.frame)));
                let (offset, frames) = back.unwrap_or((blend.old, blend.until - blend.at));
                self.blends.push(Blend::new(cut, cut + frames, blend.new, offset, None));
                self.paths[index].last = self.blends.len();
                cut += frames;
            }
        }
        if going.path.is_some_and(|index| self.speed_at(&self.paths[index], self.frame) != 1.0) {
            self.note(Event::EndAtOtherSpeed);
        }
        // Rule 54: a stretched sound falls, and one that is on its way to or from there may do so too.
        if self.voice == Voice::Stretched || !matches!(self.how_now(), How::Exactly | How::Summed) {
            self.note(Event::EndStretched);
            cut = cut.max(self.frame + self.fall());
            self.unknown_for(cut - self.frame + 1, How::Unknown);
        }
        self.finish_sound(going.sounding);
        let legs = going.path.map(|index| self.paths[index].last_leg);
        // Rules 24 and 43: a fall before a hole is finished on its own line. A later move doesn't bring its end nearer.
        let own_line = |start: &Start| start.runs_out.is_some() && start.last_leg != legs;
        if let Some(start) = going.sounding.and_then(|i| self.history.get_mut(i)).filter(|start| !own_line(start)) {
            start.cut = Some(cut);
        }
        self.going = None;
        self.move_waits = false;
        self.state = State::Paused;
        self.position = len as f64;
        self.ended = Some((self.end_reached(&going, len as f64), going));
    }

    /// Rule 13: the output frame where the position reached the end. When the length becomes known only after a hole, that
    /// was before this one.
    fn end_reached(&self, going: &Going, len: f64) -> u64 {
        // A pause in a hole can be past the end, and so is the next start. Then nothing of it was heard before the end.
        if going.from >= len {
            return 0;
        }
        let Some(path) = going.path.map(|index| self.paths[index]) else { return self.frame };
        let mut first = self.frame;
        while first > path.full && self.position_at(*going, first - 1) >= len {
            first -= 1;
        }
        let near = |n: u64| n >= path.full && (self.position_at(*going, n) - len).abs() < HAIR;
        if first < self.frame
            && (near(first) || near(first - 1))
            && !self.exact_copy(&path, u64::MAX)
            && !self.simple_line(&path)
        {
            self.doubt("the end falls exactly on an output frame, and the rates differ");
        }
        first
    }

    /// Everything that a frame needs before its sound: the presses, then the part of rule 24 that depends on time.
    fn before_frame(&mut self) {
        while self.waiting.front().is_some_and(|first| first.at <= self.frame) {
            let Some(next) = self.waiting.pop_front() else { break };
            self.take_effect(next);
        }
        // After an Exit, the lap to go back to may already be past the end.
        self.end();
        self.begin();
        // Rule 42: the move that waited for the end of the start.
        self.begin_move();
        self.follow_laps();
        self.follow_decoder();
    }

    /// Rules 24 and 37: whether enough is decoded to play from here. In a loop, that is never more than the loop.
    fn ready(&self, position: f64) -> bool {
        let ahead = position + frames_in(AHEAD_MS, self.file()) as f64;
        self.with_margin(|margin| {
            self.len.is_some() || ahead + margin <= self.decoded as f64 || self.loop_is_ready(margin)
        })
    }

    /// An answer that depends on how much more than the place itself must be decoded.
    fn with_margin(&self, answer: impl Fn(f64) -> bool) -> bool {
        let first = answer(0.0);
        if first != answer(self.margin()) {
            self.doubt("the decoded part ends near, and the rules don't say how much a filter or a grain needs");
        }
        first
    }

    /// Whether the speed never changed since the start and is normal, at a rate that has no last digit to get wrong.
    fn simple_line(&self, path: &Path) -> bool {
        self.always_normal(path, u64::MAX) && (f64::from(path.file) / f64::from(path.card) * 1024.0).fract() == 0.0
    }

    /// Rule 24: a start that waits begins as soon as enough is decoded.
    fn begin(&mut self) {
        let Some(mut going) = self.going.filter(|going| going.path.is_none()) else { return };
        if !self.ready(going.from) {
            self.missing += 1;
            return;
        }
        let blends = self.blends.len();
        // Rule 42: the whole start has the speed that counts now.
        let full = self.frame + frames_in(START_MS, self.rate);
        self.move_waits &= going.since == self.frame;
        let speed = if self.move_waits { going.speed } else { 1.0 + self.tempo };
        self.legs.push(Leg { at: full, place: going.from, from: speed, to: speed });
        self.paths.push(Path {
            track: self.tracks.len() - 1,
            file: self.file(),
            card: self.rate,
            from: going.from,
            full,
            first: blends,
            last: blends,
            first_leg: self.legs.len() - 1,
            last_leg: self.legs.len(),
        });
        going.path = Some(self.paths.len() - 1);
        going.sounding = Some(self.start(self.paths.len() - 1));
        self.going = Some(going);
        self.begin_voice(self.paths.len() - 1);
    }

    /// Rule 24, while the deck plays: the fall before a hole, and the sound that comes back.
    fn follow_decoder(&mut self) {
        let Some(mut going) = self.going else { return };
        let Some(index) = going.path else { return };
        let now = self.frame;
        let silent = going.sounding.is_none_or(|i| self.history.get(i).is_some_and(|s| s.silent_from() <= now));
        if silent {
            if self.looping.is_some() {
                self.note(Event::HoleInLoop);
            }
            if self.ready(self.position_at(going, now)) {
                // The position went on, so the sound comes back where it would have been without the hole.
                self.finish_sound(going.sounding);
                going.sounding = Some(self.start(index));
                self.back_alone(index);
                self.going = Some(going);
                // Rule 53.
                self.begin_voice(index);
            } else {
                self.finish_sound(going.sounding);
                going.sounding = None;
                self.missing += 1;
            }
        } else if self.runs_out(&self.paths[index], going.lap, now + self.fall())
            && going.sounding.is_some_and(|i| self.history[i].runs_out.is_none())
        {
            self.fall_stretched();
            let legs = self.paths[index].last_leg;
            if let Some(start) = going.sounding.and_then(|i| self.history.get_mut(i)) {
                start.runs_out = Some(now);
                start.last_leg = Some(legs);
            }
        }
        self.going = Some(going);
    }

    /// Whether something that sounds at output frame `n` isn't decoded yet.
    fn runs_out(&self, path: &Path, lap: Lap, n: u64) -> bool {
        let [(old, share), _] = self.laps_at(path, n);
        self.with_margin(|margin| {
            let missing = |offset: u64| self.straight(path, n) - offset as f64 + margin >= self.decoded as f64;
            // Rule 37: a loop that is decoded to its end jumps before anything is missing.
            let newest = !self.loop_is_ready(margin) && missing(lap.offset);
            self.len.is_none() && (newest || (share > 0.0 && missing(old)))
        })
    }

    /// Nothing more is learned about this sound.
    fn finish_sound(&mut self, sounding: Option<usize>) {
        let last = self.ways.len();
        if let Some(start) = sounding.and_then(|i| self.history.get_mut(i)) {
            start.last_way.get_or_insert(last);
        }
    }

    /// Rule 4: adds a rise that begins now to the history, and says which one it is.
    fn start(&mut self, path: usize) -> usize {
        let (loud_edges, tiny) = self.track().map_or((false, false), |loaded| edges(&loaded.track));
        self.history.push(Start {
            path,
            at: self.frame,
            rise: frames_in(START_MS, self.rate),
            fall: self.fall(),
            stop: None,
            runs_out: None,
            cut: None,
            loud_edges,
            tiny,
            len: self.len,
            first_way: self.ways.len(),
            last_way: None,
            last_leg: None,
        });
        self.history.len() - 1
    }

    /// Plays from the position. The sound itself starts in [`Reference::begin`], in the same frame.
    fn go(&mut self, state: State) {
        self.state = state;
        // Rule 33: the laps count from 0 again.
        let going = Going::new(self.position, self.frame, 1.0 + self.tempo, self.key_lock);
        self.going = Some(Going { moved: self.moved_at == Some(self.frame), ..going });
        self.move_waits = false;
        self.ended = None;
    }

    /// Rule 5: what plays now begins to fall, and the deck stands at `position`.
    fn stop(&mut self, position: f64) {
        // Rule 42: a move that waited for this very frame came first, so the fall has it.
        self.begin_move();
        if let Some(going) = self.going
            && let (Some(sounding), Some(index)) = (going.sounding, going.path)
        {
            // The fall reads on, also past the end of a loop (rule 35: no jump begins any more).
            if self.voice == Voice::Stretched {
                self.note(Event::StopStretched);
            }
            self.fall_stretched();
            self.finish_sound(going.sounding);
            let legs = self.paths[index].last_leg;
            let start = &mut self.history[sounding];
            start.stop = Some(self.frame);
            // A fall before a hole has begun before, and keeps the line it had then.
            if start.last_leg.is_none() && self.moved_at == Some(self.frame) {
                self.moved_fall = Some(sounding);
            }
            start.last_leg.get_or_insert(legs);
        }
        self.going = None;
        self.move_waits = false;
        self.ended = None;
        self.state = State::Paused;
        self.position = position;
    }

    /// Rule 10: the whole track frame that was heard at output frame `heard`.
    fn heard_place(&mut self, going: Going, heard: u64) -> f64 {
        // What is heard at the next output frame is what the status says of it.
        let mut place = if heard < self.frame { self.position_at(going, heard) } else { self.place_now() };
        // Rule 29: after an Exit that goes back, every press means the lap that it went back to.
        if let Some(path) = going.path.map(|index| self.paths[index]).filter(|path| heard >= path.full)
            && let Some(offset) = self.went_back(&going, &path, heard)
            && !self.has(Planted::HeardInLeftLap)
        {
            self.note(Event::PressAfterWayBack);
            place = self.straight(&path, heard) - offset as f64;
        }
        if self.has(Planted::PauseInNewestLap)
            && let Some(path) = going.path.map(|index| &self.paths[index])
            && heard >= path.full
        {
            place = (self.straight(path, heard) - going.lap.offset as f64).max(0.0);
        }
        if let Some(path) = going.path.map(|index| self.paths[index])
            && heard >= path.full
        {
            if path.last_leg > path.first_leg + 1 && heard < self.legs[path.last_leg - 1].at {
                self.note(Event::HeardBeforeMove);
            }
            if self.has(Planted::HeardAtNewSpeed) {
                let step = self.speed_at(&path, self.frame) * f64::from(path.file) / f64::from(path.card);
                place = (self.position_at(going, self.frame) - (self.frame - heard) as f64 * step).max(0.0);
            }
        }
        self.doubt_between(place);
        // Rule 9: a paused position is a whole frame. It is never past the last one.
        self.len.map_or(place.round(), |len| place.round().min(len.saturating_sub(1) as f64))
    }

    /// Rule 10 takes the later frame when a place is exactly between two. But the last digit decides whether it is.
    fn doubt_between(&self, place: f64) {
        if (place.fract() - 0.5).abs() < HAIR {
            self.doubt("a pause or another card exactly between two track frames");
        }
    }

    fn take_effect(&mut self, stamped: Stamped) {
        if matches!(stamped.press, Press::Tempo(_)) && self.going.is_none() {
            let falls = |start: &Start| start.silent_from() > self.frame;
            if self.history.iter().rev().take(8).any(falls) {
                self.note(Event::MoveDuringFall);
            }
        }
        // Rule 3: at most a second old. Rule 26: what was heard before the card changed counts as heard at the change.
        let second = (HEARD_MAX * f64::from(self.rate)).round() as u64;
        let heard = stamped.heard.max(self.frame.saturating_sub(second)).max(self.heard_from).min(self.frame);
        // Rule 22.
        let deaf = heard < self.deaf_until;
        match stamped.press {
            Press::Load(loaded) => self.load(loaded),
            // It isn't a button, so rule 22 doesn't touch it.
            Press::Beats(beats) => self.new_beats(beats),
            Press::Play if !deaf => self.play(heard),
            Press::CueDown if !deaf => self.cue_down(),
            Press::Play | Press::CueDown => {}
            Press::CueUp => self.cue_up(),
            Press::Quantize(on) => self.quantize = on,
            // Rule 40: a slider is not meant for one track, so rule 22 doesn't touch it.
            Press::Tempo(to) => self.set_tempo(to),
            Press::KeyLock(on) => self.set_key_lock(on),
            Press::LoopBeats(_)
            | Press::LoopHalve
            | Press::LoopDouble
            | Press::Jump(_)
            | Press::Bend(_)
            | Press::Slip(_) => todo!("step 5"),
            // Rule 39: rule 22 holds for loops too.
            Press::LoopIn if !deaf => self.loop_in(heard),
            Press::LoopOut if !deaf => self.loop_out(heard),
            Press::LoopExit if !deaf => self.loop_exit(heard),
            Press::LoopIn | Press::LoopOut | Press::LoopExit => {}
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
                self.note_pause(heard);
                // Rule 33.
                let position = self.folded(position);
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
            // Rule 16: the track ended while Cue was held. Play does nothing, also after a Loop out there.
            (State::Paused, _) if self.held => {}
            (State::Paused, _) => self.go(State::Playing),
            _ => {}
        }
    }

    fn cue_down(&mut self) {
        let cue = self.cue as f64;
        // Rule 34: every way to the cue point goes through `go_to_cue`.
        match self.state {
            // Rule 20.
            State::Empty | State::Previewing => return,
            // Rule 15.
            State::Playing => {
                if self.blending() {
                    self.note(Event::CueDuringBlend);
                }
                let cue = self.go_to_cue();
                self.stop(cue);
            }
            // Rule 19 comes before 16 and 17.
            State::Paused if self.at_end() => {
                self.position = self.go_to_cue();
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
                // Rule 34: inside a loop, the beat that ends it is its start.
                if let Some(on) = self.looping.filter(|on| on.has(self.position))
                    && !self.has(Planted::CueTakesTheEnd)
                {
                    let track_end = self.nearest_is_the_track_end();
                    if track_end || (beat.is_some() && !on.keeps(self.cue)) {
                        self.note(if track_end { Event::CueOnTheTrackEnd } else { Event::CueOnTheEnd });
                        self.cue = on.shape.start;
                    }
                }
                self.position = self.go_to_cue();
            }
        }
        // A new press takes the place of an older one that was still held.
        self.held = false;
    }

    /// Rule 34: whether the nearest beat is one at the end of the track, up to one frame after it. Rule 18 doesn't count
    /// that one.
    fn nearest_is_the_track_end(&self) -> bool {
        let (Some(loaded), Some(len), true) = (self.track(), self.len, self.quantize) else { return false };
        let all = loaded.beats.places();
        let beats = &all[..all.partition_point(|beat| *beat <= len as f64 + 1.0)];
        // A beat less than a thousandth of a frame before the end is at the end.
        nearest(beats, self.position).is_some_and(|beat| beat > len as f64 - SAME)
    }

    /// Rules 16 and 20.
    fn cue_up(&mut self) {
        if !self.held {
            return;
        }
        self.held = false;
        let cue = self.go_to_cue();
        self.stop(cue);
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
        if self.looping.is_some() {
            self.note(Event::LoadDuringLoop);
        }
        // Rule 39.
        if !self.has(Planted::LoadKeepsLoop) {
            self.looping = None;
            self.mark = None;
        }
        if self.has(Planted::LoadForgetsTempo) {
            self.tempo = 0.0;
        }
        self.tracks.push(Some(loaded));
        self.state = State::Paused;
        self.position = 0.0;
        self.cue = 0;
        self.held = false;
        self.ended = None;
        self.look();
    }

    /// Rule 23a: only the list changes.
    fn new_beats(&mut self, beats: Arc<Beats>) {
        let old = match self.tracks.last_mut() {
            Some(Some(on_deck)) => {
                Loaded { track: on_deck.track.clone(), beats: std::mem::replace(&mut on_deck.beats, beats) }
            }
            _ => Loaded { track: self.empty.clone(), beats },
        };
        self.old_beats.push_back(old);
    }

    /// Places for tracks and beats that are taken: each load and each press of new beats that waits, and what isn't given
    /// back yet, but for the track on the deck.
    fn places_taken(&self) -> usize {
        let new = |s: &&Stamped| matches!(s.press, Press::Load(_) | Press::Beats(_));
        let waiting = self.waiting.iter().filter(new).count();
        waiting + self.old_beats.len() + (self.tracks.len() - self.returned).saturating_sub(1)
    }
}

impl Deck for Reference {
    fn press(&mut self, mut stamped: Stamped) -> Result<(), Stamped> {
        // Rule 23: without a place to give a track back, the load is refused.
        let full = matches!(stamped.press, Press::Load(_) | Press::Beats(_)) && self.places_taken() >= ROOM;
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
            tempo: self.tempo,
            speed: self.speed_now(),
            key_lock: self.key_lock,
            hand: false,
            mark: self.mark.map(|mark| mark.start),
            looping: self.looping.map(|on| on.shape),
            loop_beats: self.looping.and_then(|on| on.beats),
            slip: false,
            ghost: None,
            missing: self.missing,
        }
    }

    /// Rule 23: a track goes back when nothing on the deck can sound from it any more.
    fn take_back(&mut self) -> Option<Loaded> {
        // Rule 23a: beats have no fall, so they wait for nothing.
        if let Some(beats) = self.old_beats.pop_front() {
            return Some(beats);
        }
        let old = self.tracks.len().saturating_sub(1);
        // A newer track that is silent already waits for an older one that still falls.
        let (i, slot) = self.tracks.iter_mut().enumerate().take(old).find(|(_, slot)| slot.is_some())?;
        if self.history.iter().any(|s| self.paths[s.path].track == i && s.silent_from() > self.frame) {
            return None;
        }
        self.returned += 1;
        slot.take()
    }

    /// Rule 31.
    fn set_loop_blend(&mut self, ms: f64) {
        if !ms.is_nan() && !self.has(Planted::BlendStays) {
            // A jump that is near moves, both from where it was and to where it will be.
            self.jump_changes();
            self.loop_blend = ms.clamp(LOOP_SHORT_MS, LOOP_LONG_MS);
            self.jump_changes();
        }
    }

    /// Rule 26.
    fn set_rate(&mut self, rate: u32) {
        // Presses still waiting take effect first. A start becomes a sound only when a frame is made, so they make none.
        while let Some(next) = self.waiting.pop_front() {
            self.take_effect(next);
        }
        self.last_at = self.last_at.min(self.frame);
        // Rule 38: from the lap that a way back leads to, also when it still waits.
        let back = self.going.and_then(|going| {
            let path = going.path.map(|index| self.paths[index]).filter(|path| self.frame >= path.full)?;
            Some(self.straight(&path, self.frame) - going.lap.back?.0 as f64)
        });
        if back.is_some() {
            self.note(Event::CardDuringWayBack);
        }
        let back = back.filter(|_| !self.has(Planted::CardForgetsWayBack));
        // To the nearest whole frame, and never past the last one.
        let position = back.unwrap_or(self.position_now());
        self.doubt_between(position);
        let position = position.round();
        let position = self.len.map_or(position, |len| position.min(len.saturating_sub(1) as f64));
        // Rule 38: the laps count from 0 again, from a place inside the loop.
        let position = self.folded(position);
        if self.looping.is_some() && self.going.is_some() {
            self.note(if self.blending() { Event::CardDuringBlend } else { Event::CardDuringLoop });
        }
        for start in &mut self.history {
            start.cut = Some(start.cut.map_or(self.frame, |cut| cut.min(self.frame)));
        }
        self.rate = rate.max(1);
        self.up = rise(frames_in(START_MS, self.rate) as usize);
        self.down = rise(frames_in(STOP_MS, self.rate) as usize);
        self.heard_from = self.frame;
        if self.going.is_some() {
            self.going = Some(Going::new(position, self.frame, 1.0 + self.tempo, self.key_lock));
            self.move_waits = false;
        }
    }
}
