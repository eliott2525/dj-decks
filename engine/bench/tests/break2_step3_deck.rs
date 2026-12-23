//! Second attack on the deck of step 3: tempo, loops, stops and key lock together.

use deck_bench::{guard, measure, tracks};
use deck_core::{Beats, Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, State, Track};
use std::f64::consts::TAU;
use std::sync::Arc;

/// The same numbers on every machine.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % below
    }
    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.roll(from.len() as u64) as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    Play,
    CueDown,
    CueUp,
    In,
    Out,
    Exit,
    Tempo(f64),
    Lock(bool),
    Quantize(bool),
}

/// A press: when it takes effect, what was heard, and what it is.
type Hand = (u64, u64, Do);

fn stamped((at, heard, what): Hand) -> Stamped {
    let press = match what {
        Do::Play => Press::Play,
        Do::CueDown => Press::CueDown,
        Do::CueUp => Press::CueUp,
        Do::In => Press::LoopIn,
        Do::Out => Press::LoopOut,
        Do::Exit => Press::LoopExit,
        Do::Tempo(to) => Press::Tempo(to),
        Do::Lock(on) => Press::KeyLock(on),
        Do::Quantize(on) => Press::Quantize(on),
    };
    Stamped { press, at, heard }
}

/// What was heard at one frame: the place, the loop and the lap.
type Heard = (f64, u32, u64);

/// Where the deck must be, calculated from the rules, one output frame after the other.
struct Model {
    ratio: f64,
    rise: u64,
    ramp: f64,
    len: f64,
    /// The length of the track is known.
    known: bool,
    beats: Vec<f64>,
    quantize: bool,
    tempo: f64,
    state: State,
    rest: f64,
    cue: f64,
    held: bool,
    ended: Option<u64>,
    /// The line: the place at output frame `at`, and the speed that goes from `a` to `b`.
    at: u64,
    pos: f64,
    a: f64,
    b: f64,
    wait: Option<f64>,
    from: f64,
    sounds: u64,
    base: f64,
    lap: u64,
    /// The fraction of rule 77.
    left: f64,
    looping: Option<(f64, f64)>,
    mark: Option<(f64, f64)>,
    session: u32,
    ring: Vec<Heard>,
}

impl Model {
    fn new(file: u32, card: u32, len: usize, beats: &[f64]) -> Model {
        Model {
            ratio: f64::from(file) / f64::from(card),
            rise: deck_core::frames_in(2.0, card),
            ramp: deck_core::frames_in(10.0, card) as f64,
            len: len as f64,
            known: true,
            beats: beats.to_vec(),
            quantize: false,
            tempo: 0.0,
            state: State::Paused,
            rest: 0.0,
            cue: 0.0,
            held: false,
            ended: None,
            at: 0,
            pos: 0.0,
            a: 1.0,
            b: 1.0,
            wait: None,
            from: 0.0,
            sounds: 0,
            base: 0.0,
            lap: 0,
            left: 0.0,
            looping: None,
            mark: None,
            session: 0,
            ring: vec![(0.0, 0, 0); card as usize + 1],
        }
    }

    fn straight(&self, n: u64) -> f64 {
        let k = n as f64 - self.at as f64;
        let r = self.ramp;
        let gone = if k <= 0.0 || self.a == self.b {
            self.a * k
        } else if k <= r {
            self.a * k + (self.b - self.a) * k * k / (2.0 * r)
        } else {
            (self.a + self.b) * r / 2.0 + self.b * (k - r)
        };
        self.pos + gone * self.ratio
    }

    fn turn(&mut self, n: u64, to: f64) {
        let part = ((n as f64 - self.at as f64) / self.ramp).clamp(0.0, 1.0);
        (self.pos, self.a, self.b) = (self.straight(n), self.a + (self.b - self.a) * part, to);
        self.at = n;
    }

    /// How far lap `lap` of the track that plays is behind lap 0: `O(k)` of rule 77.
    fn gone(&self, lap: u64) -> f64 {
        self.looping.map_or(0.0, |(_, length)| (lap as f64 * length + self.left + 0.5).floor())
    }

    /// The laps count from 0 again, from lap `lap`, and what is left of it is carried on (rule 77).
    fn count_from(&mut self, lap: u64) {
        let gone = self.gone(lap);
        self.left += lap as f64 * self.looping.map_or(0.0, |(_, length)| length) - gone;
        self.base += gone;
        self.lap = 0;
    }

    /// The same without a rest, as for a deck that is paused (rule 33).
    fn behind(&self, lap: u64) -> f64 {
        self.looping.map_or(0.0, |(_, length)| (lap as f64 * length + 0.5).floor())
    }

    fn place(&self, n: u64) -> f64 {
        match self.state {
            State::Empty | State::Paused => self.rest,
            _ if n < self.sounds => self.from,
            _ => self.straight(n) - self.base - self.gone(self.lap),
        }
    }

    fn plays(&self) -> bool {
        matches!(self.state, State::Playing | State::Previewing)
    }

    /// The laps and the end of the track, just before output frame `n`.
    fn advance(&mut self, n: u64) {
        if !self.plays() || n < self.sounds {
            return;
        }
        if let Some(to) = self.wait.take() {
            self.turn(n, to);
        }
        if let Some((start, _)) = self.looping {
            while self.straight(n) - self.base >= start + self.gone(self.lap + 1) - 1e-9 {
                self.lap += 1;
            }
        } else if self.known && self.place(n) >= self.len {
            let mut end = n;
            while end > self.sounds && self.ring[(end as usize - 1) % self.ring.len()].0 >= self.len {
                end -= 1;
            }
            self.ended = (self.state == State::Playing).then_some(end);
            self.held = self.state == State::Previewing;
            self.state = State::Paused;
            self.rest = self.len;
        }
    }

    fn record(&mut self, n: u64) {
        let session = if self.looping.is_some() && self.plays() { self.session } else { 0 };
        let i = n as usize % self.ring.len();
        self.ring[i] = (self.place(n), session, self.lap);
    }

    fn whole(&self, place: f64) -> f64 {
        let end = if self.known { self.len - 1.0 } else { f64::MAX };
        (place + 0.5 + 1e-7).floor().clamp(0.0, end)
    }

    fn heard(&self, n: u64, heard: u64) -> f64 {
        if heard < self.sounds {
            self.from
        } else if heard >= n {
            self.whole(self.place(n))
        } else {
            self.whole(self.ring[heard as usize % self.ring.len()].0)
        }
    }

    fn wrap(&self, place: f64) -> f64 {
        let Some((start, _)) = self.looping else {
            return place;
        };
        let end = start + self.behind(1);
        let mut lap = 0;
        while place >= start + self.behind(lap + 1) {
            lap += 1;
        }
        let place = place - self.behind(lap);
        if place >= end || self.known && place >= self.len { start } else { place }
    }

    fn start(&mut self, n: u64, from: f64, state: State) {
        self.state = state;
        self.sounds = n + self.rise;
        (self.from, self.pos, self.at) = (from, from, self.sounds);
        (self.a, self.b) = (1.0 + self.tempo, 1.0 + self.tempo);
        (self.base, self.lap, self.wait, self.ended, self.held) = (0.0, 0, None, None, false);
        self.session += 1;
        self.left = 0.0;
    }

    fn go_to_cue(&mut self) {
        self.state = State::Paused;
        self.rest = self.cue;
        self.held = false;
        self.ended = None;
        if let Some((start, _)) = self.looping
            && self.cue + 1.0 >= start + self.behind(1)
        {
            self.looping = None;
            self.mark = None;
        }
    }

    fn nearest(&self, place: f64) -> Option<f64> {
        let list: Vec<f64> = self.beats.iter().copied().filter(|b| *b < self.len - 1e-3).collect();
        let (i, beat) = list.iter().enumerate().min_by(|a, b| {
            let away = |b: &f64| (b - place).abs();
            away(a.1).total_cmp(&away(b.1))
        })?;
        let gap = if place < *beat { i.max(1) - 1 } else { i.min(list.len() - 2) };
        ((beat - place).abs() <= (list[gap + 1] - list[gap]) / 2.0 + 1e-3).then_some(*beat)
    }

    fn press(&mut self, n: u64, (_, heard, what): Hand) {
        let at_end = !self.plays() && self.known && self.rest >= self.len;
        match what {
            Do::Lock(_) => {}
            Do::Quantize(on) => self.quantize = on,
            Do::Tempo(to) => {
                self.tempo = to.clamp(-0.16, 0.16);
                if self.plays() && n < self.sounds {
                    self.wait = Some(1.0 + self.tempo);
                } else if self.plays() {
                    self.turn(n, 1.0 + self.tempo);
                }
            }
            Do::Play => match self.state {
                State::Playing => {
                    self.rest = self.wrap(self.heard(n, heard));
                    self.state = State::Paused;
                }
                State::Previewing => self.state = State::Playing,
                _ if self.held => {}
                _ if at_end => {
                    if self.ended.is_some_and(|end| heard < end) {
                        self.rest = self.heard(n, heard);
                        self.ended = None;
                    }
                }
                _ => self.start(n, self.rest, State::Playing),
            },
            Do::CueDown => match self.state {
                State::Previewing => {}
                State::Playing => self.go_to_cue(),
                _ if at_end => self.go_to_cue(),
                _ if (self.rest - self.cue).abs() < 0.5 => self.start(n, self.cue, State::Previewing),
                _ => {
                    let place = self.rest;
                    self.cue = place;
                    if self.quantize
                        && let Some(beat) = self.nearest(place)
                    {
                        self.cue = self.whole(beat);
                        if let Some((start, _)) = self.looping {
                            let end = start + self.behind(1);
                            if (start..end).contains(&place) && self.cue + 1.0 >= end {
                                self.cue = start;
                            }
                        }
                    }
                    self.go_to_cue();
                }
            },
            Do::CueUp => {
                if self.state == State::Previewing || self.held {
                    self.go_to_cue();
                }
            }
            Do::In => {
                if self.looping.is_some() || at_end {
                    return;
                }
                let place = if self.plays() { self.heard(n, heard) } else { self.rest };
                let beat = if self.quantize { self.nearest(place) } else { None };
                let exact = beat.unwrap_or(place);
                self.mark = Some((self.whole(exact), exact));
                self.cue = self.whole(exact);
                if !self.plays() {
                    self.rest = self.cue;
                }
            }
            Do::Out => {
                let (Some((start, exact)), None) = (self.mark, self.looping) else {
                    return;
                };
                let place = if self.plays() { self.heard(n, heard) } else { self.rest };
                let mut length = place - exact;
                if self.quantize {
                    // All gaps are the same here.
                    let gap = self.beats[1] - self.beats[0];
                    let mut beats = (length / gap - 0.5 - 1e-3 / gap).ceil().max(1.0);
                    while self.known && start + beats * gap > self.len + 1.0 {
                        beats -= 1.0;
                    }
                    length = beats * gap;
                }
                if length < 0.01 * self.ratio * (self.ring.len() - 1) as f64 {
                    return;
                }
                self.looping = Some((start, length));
                self.mark = None;
                self.lap = 0;
                self.session += 1;
                if !self.plays() {
                    let place = self.wrap(self.rest);
                    if place != self.rest {
                        (self.rest, self.ended) = (place, None);
                    }
                }
            }
            Do::Exit => {
                self.mark = None;
                if self.looping.is_some() && self.plays() {
                    let len = self.ring.len();
                    let (_, session, lap) = self.ring[heard as usize % len];
                    let to = match () {
                        () if heard >= n => self.lap,
                        () if heard < self.sounds || session != self.session => 0,
                        () => lap,
                    };
                    for x in n.saturating_sub(len as u64 - 1).max(self.sounds)..n {
                        let (place, session, lap) = self.ring[x as usize % len];
                        if session == self.session && lap > to {
                            let back = self.gone(lap) - self.gone(to);
                            self.ring[x as usize % len] = (place + back, 0, 0);
                        }
                    }
                    self.count_from(to);
                }
                self.looping = None;
            }
        }
        self.advance(n);
    }

    /// The output frame of the next jump, or of `place` when no loop is on.
    fn when(&self, n: u64, place: f64) -> u64 {
        let place = self.looping.map_or(place, |(start, _)| start + self.gone(self.lap + 1));
        n + ((place - (self.straight(n) - self.base)) / self.ratio / self.b).max(0.0) as u64
    }
}

/// One improvised piece of playing.
struct Take {
    presses: Vec<Hand>,
    /// Where the model is at each output frame.
    places: Vec<f64>,
    /// Frames at which the sound isn't one lap alone at full volume.
    busy: Vec<bool>,
    plays: Vec<bool>,
    sound: Vec<Frame>,
    /// What the deck said before each block of 256.
    said: Vec<(State, f64)>,
}

struct Room {
    file: u32,
    card: u32,
    len: usize,
    gap: f64,
    /// Output frames between what is heard and what is made.
    late: u64,
}

const TURN: f64 = 2048.0;

/// A slow turn: its angle says the place, and its size the volume.
fn turning(len: usize) -> Vec<Frame> {
    (0..len).map(|i| TAU * i as f64 / TURN).map(|a| [a.cos() as f32, a.sin() as f32]).collect()
}

impl Room {
    fn beats(&self) -> Vec<f64> {
        let first = self.gap / 4.0;
        (0..).map(|i| first + f64::from(i) * self.gap).take_while(|b| *b <= self.len as f64).collect()
    }

    fn deck(&self, track: &Arc<Track>, lock: bool) -> Engine {
        let mut deck = Engine::with_key_lock(self.card, Some(stretch_own::make));
        let load = Press::Load(Loaded { track: track.clone(), beats: Arc::new(Beats::new(self.beats())) });
        for press in [load, Press::KeyLock(lock)] {
            deck.press(Stamped { press, at: 0, heard: 0 }).unwrap();
        }
        deck
    }

    /// Plays a script again. The key lock presses count only with `lock`.
    fn again(&self, track: &Arc<Track>, presses: &[Hand], frames: usize, block: usize, lock: bool) -> Take {
        let mut deck = self.deck(track, lock);
        let mut sound = vec![SILENCE; frames];
        let mut said = Vec::with_capacity(frames / 256 + 2);
        let mut next = presses.iter().filter(|p| lock || !matches!(p.2, Do::Lock(_))).peekable();
        guard::forbid(|| {
            for (i, out) in sound.chunks_mut(block).enumerate() {
                let from = i * block;
                if from.is_multiple_of(256) {
                    let status = deck.status();
                    said.push((status.state, status.position));
                }
                while let Some(hand) = next.next_if(|p| p.0 < (from + out.len()) as u64) {
                    deck.press(stamped(*hand)).unwrap();
                }
                deck.render(out);
            }
        });
        Take { presses: Vec::new(), places: Vec::new(), busy: Vec::new(), plays: Vec::new(), sound, said }
    }

    /// Plays like a restless hand: it aims at the jumps, the beats and the end of the track.
    fn improvise(&self, seed: u64, frames: usize) -> Take {
        let track = Track::from_frames(self.file, &turning(self.len));
        let mut deck = self.deck(&track, false);
        let mut model = Model::new(self.file, self.card, self.len, &self.beats());
        let mut dice = Dice(seed);
        let ms = u64::from(self.card) / 1000;
        // A blend of 10 ms lasts a little longer than planned when the tempo moves in it.
        let blend = 16 * ms as usize;
        let mut take = Take {
            presses: Vec::new(),
            places: Vec::with_capacity(frames),
            busy: vec![false; frames + 48 * ms as usize],
            plays: Vec::with_capacity(frames),
            sound: vec![SILENCE; frames],
            said: Vec::new(),
        };
        let mut aimed = 0;
        let mut waiting = std::collections::VecDeque::new();
        for from in (0..frames).step_by(256) {
            let n = from as u64;
            let mut plan: Vec<(u64, Do)> = Vec::new();
            let near = n + 1 + dice.roll(255);
            let tempo = Do::Tempo([-0.16, -0.06, 0.06, 0.16, 0.0, 0.01, -0.013, 0.0471][dice.roll(8) as usize]);
            let hurry = [0, 1, 5, 24, 96, 200, 480, 700][dice.roll(8) as usize];
            if waiting.is_empty() {
                if !model.plays() && dice.roll(12) == 0 {
                    plan.push((near, dice.pick(&[Do::Play, Do::Play, Do::Play, Do::CueDown, Do::Out, Do::In, tempo])));
                    plan.push((near + hurry * 5, dice.pick(&[Do::Play, Do::CueUp, tempo])));
                }
                let next = model.when(n, model.mark.map_or(self.len as f64, |(start, _)| start + self.gap));
                let aim = next > n + 20 * ms && next < n + 27 * ms && aimed + 40 * ms < next;
                if model.plays() && aim && dice.roll(3) > 0 {
                    aimed = next;
                    let off = dice.pick(&[
                        -15.0, -10.02, -10.0, -9.98, -7.0, -5.0, -3.0, -0.02, 0.0, 0.02, 2.0, 5.0, 9.0, 14.0, 25.0,
                    ]);
                    let at = (next as f64 + off * ms as f64) as u64;
                    let first = match (model.looping, model.mark) {
                        (Some(_), _) => dice.pick(&[Do::Exit, Do::Exit, Do::Exit, tempo, tempo, Do::Play, Do::CueDown]),
                        (None, Some(_)) => dice.pick(&[Do::Out, Do::Out, Do::Out, Do::Out, tempo]),
                        _ => dice.pick(&[Do::Play, tempo, Do::In, Do::CueDown]),
                    };
                    let then = dice.pick(&[
                        tempo,
                        tempo,
                        Do::Out,
                        Do::Exit,
                        Do::In,
                        Do::Play,
                        Do::Lock(true),
                        Do::Lock(false),
                    ]);
                    plan.extend([(at, first), (at + hurry, then)]);
                } else if model.plays() && dice.roll(25) == 0 {
                    let on = dice.roll(2) == 0;
                    let what = [tempo, tempo, Do::In, Do::In, Do::Out, Do::Lock(on), Do::Quantize(on), Do::Play];
                    plan.push((near, dice.pick(&what)));
                }
            }
            for (at, what) in plan {
                let last = take.presses.last().map_or(0, |p: &Hand| p.0);
                let mut at = at.max(n).max(last);
                // A loop from the first frames would blend with the silence before the track.
                if what == Do::In && model.place(n) < 12_000.0 {
                    continue;
                }
                // No hand presses a button of the loop and then another button within 30 ms.
                if !matches!(what, Do::Tempo(_) | Do::Lock(_) | Do::Quantize(_)) {
                    let of_loop = |p: &&Hand| matches!(p.2, Do::In | Do::Out | Do::Exit);
                    at = at.max(take.presses.iter().rev().find(of_loop).map_or(0, |p| p.0 + 30 * ms + self.late));
                }
                let hand = (at, at.saturating_sub(self.late), what);
                // This deck reads directly. `again` presses the button of key lock too.
                if !matches!(what, Do::Lock(_)) {
                    deck.press(stamped(hand)).unwrap();
                }
                take.presses.push(hand);
                waiting.push_back(hand);
            }
            let mut lap = model.lap;
            model.advance(n);
            let status = deck.status();
            take.said.push((status.state, status.position));
            let out = &mut take.sound[from..(from + 256).min(frames)];
            deck.render(out);
            for i in from..from + out.len() {
                let n = i as u64;
                model.advance(n);
                let mut busy = 0;
                if model.lap != lap {
                    // In a very short loop, this blend can have waited for the one of a late Loop out.
                    let out = take.presses.iter().any(|p| p.2 == Do::Out && p.0 <= n && p.0 + 30 * ms > n);
                    busy = if out { 17 * ms } else { 5 * ms };
                    take.busy[i.saturating_sub(blend)..i].fill(true);
                }
                while let Some(hand) = waiting.pop_front_if(|p: &mut Hand| p.0 == n) {
                    model.press(n, hand);
                    if !matches!(hand.2, Do::Tempo(_) | Do::Lock(_) | Do::Quantize(_)) {
                        // The press can also cancel a jump whose blend has begun.
                        busy = 17 * ms;
                        take.busy[i.saturating_sub(blend)..i].fill(true);
                    }
                }
                take.busy[i..i + busy as usize].fill(true);
                lap = model.lap;
                model.record(n);
                take.places.push(model.place(n));
                take.plays.push(model.plays());
                if !model.plays() {
                    take.busy[i] = true;
                }
            }
        }
        // The blend of a jump after the last frame.
        take.busy[frames - blend..].fill(true);
        take
    }
}

/// How far the sound is from a place of the turning track, in track frames, and its volume.
fn compare(frame: Frame, place: f64) -> (f64, f64) {
    let [x, y] = frame.map(f64::from);
    let turn = (y.atan2(x) / TAU - place / TURN).rem_euclid(1.0);
    (turn.min(1.0 - turn) * TURN, x.hypot(y))
}

fn rooms() -> [Room; 6] {
    [
        Room { file: 44_100, card: 44_100, len: 130_000, gap: 20_671.875, late: 0 },
        Room { file: 44_100, card: 48_000, len: 130_000, gap: 20_671.875, late: 700 },
        Room { file: 48_000, card: 44_100, len: 130_000, gap: 10_000.25, late: 1300 },
        Room { file: 96_000, card: 44_100, len: 260_000, gap: 24_001.5, late: 700 },
        Room { file: 48_000, card: 48_000, len: 130_000, gap: 3000.125, late: 900 },
        Room { file: 88_200, card: 96_000, len: 260_000, gap: 41_343.75, late: 1500 },
    ]
}

/// Rules 10, 13, 16, 27 to 34, 41, 42, 45 and 46. The model above knows nothing of the engine. The position must be the
/// one it calculates, and the sound must come from that place, to 0.1 ms and 0.01 dB.
#[test]
fn the_place_follows_the_rules_at_every_press() {
    for (r, room) in rooms().iter().enumerate() {
        let mut heard = 0;
        for seed in 0..60 {
            let take = room.improvise(seed * 7919 + r as u64, 6 * room.card as usize);
            let near = |n: u64| -> Vec<_> { take.presses.iter().filter(|p| p.0 + 9000 > n && p.0 < n + 300).collect() };
            for (i, (state, position)) in take.said.iter().enumerate().skip(1) {
                let n = i as u64 * 256;
                // A way back or a late jump can wait for a blend. A press at the next frame hasn't come yet for the deck.
                let waits =
                    |p: &Hand| matches!(p.2, Do::Out | Do::Exit) && p.0 < n && p.0 + u64::from(room.card) / 40 > n;
                let waits = |p: &Hand| waits(p) || p.0 == n;
                if take.presses.iter().any(waits) {
                    continue;
                }
                // The deck may say the last frame it made, or the next one.
                let wanted = [take.places[i * 256 - 1], take.places.get(i * 256).copied().unwrap_or(*position)];
                let error = wanted.map(|w| (position - w).abs());
                let step = f64::from(room.file) / f64::from(room.card) * 1.2;
                let ok = error[0].min(error[1]) <= step;
                assert!(ok, "room {r} seed {seed} at {n}: {state:?} {position}, not {wanted:?}, after {:?}", near(n));
            }
            for (i, frame) in take.sound.iter().enumerate() {
                if take.busy[i] || take.places[i] < 300.0 || take.places[i] > room.len as f64 - 300.0 {
                    continue;
                }
                heard += 1;
                let (away, level) = compare(*frame, take.places[i]);
                let late = away * 1000.0 / f64::from(room.file);
                let ok = late < 0.1 && (level - 1.0).abs() < 0.00115;
                assert!(ok, "room {r} seed {seed} at {i}: {late} ms, level {level}, after {:?}", near(i as u64));
            }
        }
        assert!(heard > 5_000_000, "room {r}: only {heard} frames compared");
    }
}

/// Rules 5, 29, 31, 35, 48 to 51, and the fifth rule for the code that makes sound. The same hands on a track with one
/// constant sound: no blend may show. The blocks change nothing, and key lock moves nothing.
#[test]
fn the_same_presses_give_the_same_sound() {
    for (r, room) in rooms().iter().enumerate() {
        let frames = 6 * room.card as usize;
        let ms = room.card as usize / 1000;
        let one = Track::from_frames(room.file, &vec![[0.5; 2]; room.len]);
        let music = Track::from_frames(room.file, &tracks::kicks(room.file, room.len, &room.beats()));
        for seed in 0..24 {
            let take = room.improvise(seed * 104_729 + r as u64, frames);
            // Only starts, stops and the edges of the track may change the level.
            let mut quiet = vec![false; frames + 60 * ms];
            for (i, place) in take.places.iter().enumerate() {
                if *place < 9000.0 || *place > room.len as f64 - 9000.0 {
                    quiet[i.saturating_sub(16 * ms)..i + 11 * ms].fill(true);
                }
            }
            for p in take.presses.iter().filter(|p| matches!(p.2, Do::Play | Do::CueDown | Do::CueUp)) {
                let at = (p.0 as usize).min(frames);
                quiet[at..at + 11 * ms].fill(true);
            }
            for lock in [false, true] {
                let got = room.again(&one, &take.presses, frames, 256, lock);
                assert_eq!(got.said, take.said, "room {r} seed {seed} lock {lock}");
                // On a fast card the grain machine has another loudness at 0 Hz, which nobody hears.
                if lock && room.card > 48_000 {
                    continue;
                }
                for (i, f) in got.sound.iter().enumerate().filter(|(i, _)| !quiet[*i]) {
                    let wanted = if take.plays[i] { 0.5 } else { 0.0 };
                    let ok = (f[0] - wanted).abs() < 0.0005;
                    assert!(ok, "room {r} seed {seed} lock {lock} at {i}: {f:?}, not {wanted}, {:?}", take.presses);
                }
            }
            if seed < 5 {
                let whole = room.again(&music, &take.presses, frames, 4096, true);
                for block in [1, 64, 127, 256, 512] {
                    let other = room.again(&music, &take.presses, frames, block, true);
                    let differs = whole.sound.iter().zip(&other.sound).position(|(a, b)| a != b);
                    assert_eq!(differs, None, "room {r} seed {seed}, blocks of {block}");
                }
            }
        }
    }
}

/// Ten minutes of a set. Another deck plays at its own tempo, and the slider follows it. Rules 41, 45, 48.
#[test]
fn ten_minutes_of_following_another_deck() {
    let (file, card) = (44_100, 48_000);
    // 129.2 BPM against 132.6 BPM.
    // The same second of music again and again takes less memory: 4 beats are 5 chunks, and a turn is 2048 frames.
    let piece = 5 * deck_core::CHUNK;
    let times = 11 * 60 * file as usize / piece;
    let room = Room { file, card, len: times * piece, gap: 20_480.0, late: 900 };
    let beats = room.beats();
    let other = 60.0 / 132.6 * f64::from(card);
    let track = Track::repeating(file, &turning(piece), times);
    let drums = Track::repeating(file, &tracks::kicks(file, piece, &beats[..4]), times);
    let mut deck = room.deck(&track, false);
    let mut locked = room.deck(&drums, true);
    let mut model = Model::new(file, card, room.len, &beats);
    let mut dice = Dice(5);
    let frames = 600 * u64::from(card);
    let tail = 12 * u64::from(card);
    let mut waiting = std::collections::VecDeque::new();
    let (mut heard, mut drum) = (Vec::new(), Vec::new());
    let (mut places, mut moves) = (Vec::new(), 0);
    let (mut a, mut b) = ([SILENCE; 240], [SILENCE; 240]);
    let mut last = 0;
    for n in (0..frames).step_by(240) {
        let step = n / 240;
        let second = n / u64::from(card);
        let mut plan = Vec::new();
        let last_part = n + tail + 2 * u64::from(card) > frames;
        if step == 0 {
            plan.extend([Do::Quantize(true), Do::Tempo(0.02), Do::Play]);
        } else if step % 4 == 0 && model.plays() {
            // The hand hears how far the beats are apart, and moves the slider a little. Sometimes it bends quickly.
            let mine = (model.place(n) - beats[0]) / room.gap;
            let apart = (n as f64 / other - mine + 0.5).rem_euclid(1.0) - 0.5;
            let bend = if second % 17 == 3 && !last_part { dice.pick(&[-0.04, 0.04, 0.1]) } else { 0.0 };
            plan.push(Do::Tempo((((0.0264 + apart * 0.2 + bend) * 2000.0).round() / 2000.0).clamp(-0.16, 0.16)));
        }
        if !last_part && step % 200 == 7 {
            match second % 40 {
                5 => plan.push(Do::In),
                7 | 8 => plan.push(Do::Out),
                13 => plan.push(Do::Exit),
                20 => plan.push(Do::Lock(false)),
                24 => plan.push(Do::Lock(true)),
                _ => {}
            }
            if second % 97 == 90 {
                plan.extend([Do::CueDown, Do::CueUp, Do::Play]);
            }
        }
        for what in plan {
            let at = (n + dice.roll(240)).max(last);
            last = at;
            let hand = (at, at.saturating_sub(room.late), what);
            moves += 1;
            // This deck reads directly.
            if !matches!(what, Do::Lock(_)) {
                deck.press(stamped(hand)).unwrap();
            }
            locked.press(stamped(hand)).unwrap();
            waiting.push_back(hand);
        }
        guard::forbid(|| {
            deck.render(&mut a);
            locked.render(&mut b);
        });
        for i in n..n + 240 {
            model.advance(i);
            while let Some(hand) = waiting.pop_front_if(|p: &mut Hand| p.0 == i) {
                model.press(i, hand);
            }
            model.record(i);
            if i + tail >= frames {
                places.push(model.place(i));
            }
        }
        if n + tail >= frames {
            heard.extend(a);
            drum.extend(b);
        }
        model.advance(n + 240);
        let status = deck.status();
        assert_eq!(status.position, locked.status().position);
        let error = (status.position - model.place(n + 240)).abs();
        assert!(error < 0.001, "off by {error} at {n}, second {second}: {status:?}");
    }
    assert!(moves > 20_000);
    for (frame, place) in heard.iter().zip(&places) {
        let away = compare(*frame, *place).0;
        assert!(away < 0.0001 * f64::from(file), "{away} frames off at {place}");
    }
    let found = measure::kicks(&drum, card, 1.0);
    let mut kicks = 0;
    for beat in &beats {
        let Some(i) = places[..places.len() - 4800].windows(2).position(|p| p[0] <= *beat && p[1] > *beat) else {
            continue;
        };
        let at = i as f64 + (beat - places[i]) / (places[i + 1] - places[i]);
        let late = found.iter().map(|k| (k.at - at).abs()).fold(f64::MAX, f64::min) / f64::from(card) * 1000.0;
        assert!(late < 1.0, "the kick at {beat} is off by {late} ms");
        kicks += 1;
    }
    assert!(kicks > 20, "only {kicks} kicks");
}

fn bell(part: f64) -> f64 {
    let t = TAU * part;
    0.35875 - 0.48829 * t.cos() + 0.14128 * (2.0 * t).cos() - 0.01168 * (3.0 * t).cos()
}

/// A small Fourier transform.
fn spectrum(sound: impl Iterator<Item = f64>, size: usize) -> Vec<[f64; 2]> {
    let mut x: Vec<[f64; 2]> = sound.enumerate().map(|(i, s)| [s * bell(i as f64 / size as f64), 0.0]).collect();
    assert_eq!(x.len(), size);
    let bits = size.ilog2();
    for i in 0..size {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            x.swap(i, j);
        }
    }
    let mut half = 1;
    while half < size {
        for k in 0..half {
            let (sin, cos) = (-TAU * k as f64 / (2 * half) as f64).sin_cos();
            for i in (k..size).step_by(2 * half) {
                let [a, b] = [x[i], x[i + half]];
                let b = [b[0] * cos - b[1] * sin, b[0] * sin + b[1] * cos];
                x[i] = [a[0] + b[0], a[1] + b[1]];
                x[i + half] = [a[0] - b[0], a[1] - b[1]];
            }
        }
        half *= 2;
    }
    x.truncate(size / 2);
    x
}

/// Rides the slider with a note, and compares each moment with the same note calculated along the line. Gives the loudest
/// false sound below 19.8 kHz in dB, its moment, and how far the volume goes from the right one, in dB.
fn ride(file: u32, card: u32, hz: f64, from: f64, to: f64, seconds: f64, every_ms: f64) -> (f64, f64, f64) {
    let lead = 0.1;
    let len = ((seconds + 0.3) * 1.2 * f64::from(file)) as usize;
    let note = |place: f64| (TAU * place * hz / f64::from(file)).sin();
    let sound: Vec<Frame> = (0..len).map(|i| [0.8 * note(i as f64) as f32; 2]).collect();
    let room = Room { file, card, len, gap: 20_000.0, late: 0 };
    let mut presses = vec![(0, 0, Do::Tempo(from)), (0, 0, Do::Play)];
    let mut t = 0.0;
    while t <= seconds {
        let at = ((lead + t) * f64::from(card)) as u64;
        t += every_ms / 1000.0;
        presses.push((at, at, Do::Tempo(from + (to - from) * (t / seconds).min(1.0))));
    }
    let frames = ((seconds + 0.25) * f64::from(card)) as usize;
    let got = room.again(&Track::from_frames(file, &sound), &presses, frames, 256, false).sound;
    let mut model = Model::new(file, card, len, &[0.0, 1.0]);
    let mut next = presses.iter().peekable();
    let line: Vec<[f64; 2]> = (0..frames as u64)
        .map(|n| {
            model.advance(n);
            while let Some(hand) = next.next_if(|p| p.0 == n) {
                model.press(n, *hand);
            }
            let place = model.place(n);
            let part = ((n as f64 - model.at as f64) / model.ramp).clamp(0.0, 1.0);
            [place, (model.a + (model.b - model.a) * part) * hz]
        })
        .collect();
    // The volume of the note: turned back to 0 Hz, and averaged over 5 ms.
    let half = card as usize / 400;
    let window: Vec<f64> = (0..2 * half + 1).map(|i| bell(i as f64 / (2 * half) as f64)).collect();
    let sum: f64 = window.iter().sum();
    let turned: Vec<[f64; 2]> = got
        .iter()
        .zip(&line)
        .map(|(f, l)| {
            let (sin, cos) = (TAU * l[0] * hz / f64::from(file)).sin_cos();
            [2.0 * f64::from(f[0]) / 0.8 * sin, 2.0 * f64::from(f[0]) / 0.8 * cos]
        })
        .collect();
    let volume = |n: usize| {
        let part = turned[n - half..=n + half].iter().zip(&window);
        part.fold([0.0; 2], |a, (t, w)| [a[0] + t[0] * w / sum, a[1] + t[1] * w / sum])
    };
    let from = card as usize / 40;
    let volumes: Vec<[f64; 2]> = (from..frames - half).map(volume).collect();
    // Everything else is false.
    let rest: Vec<f64> = volumes
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let (sin, cos) = (TAU * line[from + i][0] * hz / f64::from(file)).sin_cos();
            f64::from(got[from + i][0]) / 0.8 - v[0] * sin - v[1] * cos
        })
        .collect();
    let size = 1024;
    let bin = f64::from(card) / size as f64;
    let power = 0.5 * size as f64 * (0..size).map(|i| bell(i as f64 / size as f64).powi(2)).sum::<f64>() / 2.0;
    let (mut worst, mut when, mut level) = (f64::MIN, 0.0, 0.0_f64);
    for start in (0..rest.len() - size).step_by(size / 8) {
        let a = spectrum(rest[start..start + size].iter().copied(), size);
        let loud: f64 = a
            .iter()
            .enumerate()
            .filter(|(i, _)| (*i as f64) * bin < 19_800.0)
            .map(|(_, a)| a[0] * a[0] + a[1] * a[1])
            .sum();
        let db = 10.0 * (loud / power).log10();
        if db > worst {
            (worst, when) = (db, line[from + start + size / 2][1] / hz);
        }
    }
    for (i, v) in volumes.iter().enumerate() {
        let now = line[from + i][1];
        let limit = f64::from(card).min(now / hz * f64::from(file)) / 2.0;
        if now < 20_000.0_f64.min(0.9 * limit) {
            level = level.max((20.0 * v[0].hypot(v[1]).log10()).abs());
        }
    }
    (worst, when, level)
}

/// Rule 47, and the targets for noise, false notes and the loudness of high notes, while the slider moves from one end to
/// the other. Two changes of filter must not meet.
#[test]
fn a_slow_ride_through_the_filters() {
    let mut bad = Vec::new();
    for file in [44_100, 48_000, 88_200, 96_000] {
        for card in [44_100, 48_000, 88_200, 96_000] {
            for hz in [9000.0, 16_000.0, 19_000.0] {
                let (db, speed, level) = ride(file, card, hz, -0.16, 0.16, 5.0, 10.0);
                if db > -90.0 || level > 0.1 {
                    bad.push(format!("{file} on {card}, {hz} Hz: {db:.1} dB at {speed:.4}, level {level:.3} dB"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

fn give(deck: &mut Engine, presses: &mut Vec<Hand>, late: u64, at: u64, what: Do) -> Hand {
    let at = at.max(presses.last().map_or(0, |p| p.0));
    let hand = (at, at.saturating_sub(late), what);
    deck.press(stamped(hand)).unwrap();
    presses.push(hand);
    hand
}

/// Rules 12, 13, 16, 24, 29 and 37. The track is short, the decoder makes holes, and the length is known late.
#[test]
fn holes_and_a_late_end() {
    let (mut holes, mut ends, mut pauses) = (0, 0, 0);
    for seed in 0..600 {
        let mut dice = Dice(seed * 31 + 7);
        let (file, card) = dice.pick(&[(44_100, 44_100), (44_100, 48_000), (96_000, 48_000), (48_000, 44_100)]);
        let len = 5 * deck_core::CHUNK + dice.roll(9000) as usize;
        let room = Room { file, card, len, gap: 9000.5, late: dice.pick(&[0, 300, 1500]) };
        let (writer, track) = Track::new(file, None);
        let mut writer = Some(writer);
        let sound = turning(len);
        let mut pushed = 3 * deck_core::CHUNK;
        writer.as_mut().unwrap().push(&sound[..pushed]).unwrap();
        let mut deck = room.deck(&track, seed % 2 == 0);
        let mut model = Model::new(file, card, len, &room.beats());
        model.known = false;
        let mut presses: Vec<Hand> = Vec::new();
        let mut waiting = std::collections::VecDeque::new();
        let tempo = |dice: &mut Dice| Do::Tempo(dice.pick(&[-0.16, -0.06, 0.06, 0.16, 0.0]));
        waiting.push_back(give(&mut deck, &mut presses, room.late, 0, tempo(&mut dice)));
        waiting.push_back(give(&mut deck, &mut presses, room.late, 0, Do::Quantize(true)));
        waiting.push_back(give(&mut deck, &mut presses, room.late, 0, Do::Play));
        // When the next pieces come, in places of the deck: early, or some time after they were needed.
        let mut wants: Vec<f64> = (0..3)
            .map(|i| {
                (pushed + i * deck_core::CHUNK).min(len) as f64 + dice.pick(&[-9000.0, -3000.0, 0.0, 700.0, 2500.0])
            })
            .collect();
        wants.reverse();
        let block = dice.pick(&[64, 256, 441]);
        let mut was = 0;
        let mut n = 0_u64;
        while n < 3 * u64::from(card) {
            model.advance(n);
            let place = model.place(n);
            if let Some(want) = wants.last()
                && place >= *want
            {
                wants.pop();
                let more = (pushed + deck_core::CHUNK).min(len);
                if let Some(w) = &mut writer {
                    w.push(&sound[pushed..more]).unwrap();
                }
                pushed = more;
                if wants.is_empty() {
                    writer = None;
                    model.known = true;
                    // Rule 37 moves the end of such a loop. The model above doesn't.
                    if model.looping.is_some_and(|(start, length)| start + length > len as f64 + 1.0) {
                        break;
                    }
                    model.advance(n);
                    if model.mark.is_some_and(|(start, _)| start >= len as f64) {
                        model.mark = None;
                    }
                    if model.cue >= len as f64 {
                        model.cue = 0.0;
                    }
                }
            }
            if waiting.is_empty() && dice.roll(10) == 0 {
                let at = n + dice.roll(block as u64);
                let all = model.known && place > len as f64 - 9000.0;
                let slide = tempo(&mut dice);
                let what = match () {
                    () if model.looping.is_some() => dice.pick(&[Do::Exit, slide]),
                    () if model.mark.is_some() => dice.pick(&[Do::Out, slide]),
                    // A loop that ends after the end isn't what this test is about.
                    () if model.plays() && place < len as f64 - 20_000.0 => dice.pick(&[Do::In, slide]),
                    () if all => dice.pick(&[Do::Play, slide]),
                    () => slide,
                };
                waiting.push_back(give(&mut deck, &mut presses, room.late, at, what));
                if what == Do::Exit && dice.roll(2) == 0 {
                    waiting.push_back(give(
                        &mut deck,
                        &mut presses,
                        room.late,
                        // No hand is faster than the delay of the card.
                        at + room.late + dice.roll(900),
                        dice.pick(&[Do::Play, Do::Exit]),
                    ));
                }
            }
            // Just after the end, a Pause for what is still heard.
            if model.ended.is_some() && waiting.is_empty() && dice.roll(3) == 0 {
                let at = n + dice.roll(block as u64);
                waiting.push_back(give(&mut deck, &mut presses, room.late, at, Do::Play));
                pauses += 1;
            }
            let mut out = vec![SILENCE; block];
            deck.render(&mut out);
            for i in n..n + block as u64 {
                model.advance(i);
                while let Some(hand) = waiting.pop_front_if(|p: &mut Hand| p.0 == i) {
                    model.press(i, hand);
                }
                model.record(i);
            }
            n += block as u64;
            model.advance(n);
            let status = deck.status();
            holes += u64::from(status.missing > was);
            was = status.missing;
            let wanted = if model.known { model.place(n) } else { model.place(n).min(1e9) };
            let recent = |p: &Hand| matches!(p.2, Do::Out | Do::Exit) && p.0 + u64::from(card) / 60 > n;
            let off = (status.position - wanted).abs() > 0.01 || status.state != model.state;
            assert!(
                !off || presses.iter().any(recent),
                "seed {seed} at {n}: {:?} {}, not {:?} {wanted}, after {presses:?}",
                status.state,
                status.position,
                model.state
            );
        }
        ends += u32::from(model.ended.is_some());
    }
    assert!(holes > 500 && ends > 20 && pauses > 500, "{holes} blocks with a hole, {ends} ends, {pauses} late pauses");
}
