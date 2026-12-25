//! What happens in one evening, all of it made from a number before it begins: where each hand goes, which buttons it presses,
//! and what fails. So the same evening can be played twice, with another sound or with other hands on the headphones side.
//!
//! All times are in microseconds since the start.

use board_message::mixer::{KNOBS, Key, Knob};
use board_mixer_watch::pins::Use;
use mixer_bench::signals::Random;
use std::ops::Range;

pub const MS: u64 = 1_000;
pub const S: u64 = 1_000 * MS;

/// A channel gets silence for so long before a hand opens its slider. Then the EQ and the filter have forgotten what came in
/// while it was closed, and the two runs of a twin test are the same again.
pub const QUIET: u64 = 1_500 * MS;
/// The knobs of the room rest for so long before the hands on the headphones side begin to differ: a walk needs one second.
const SETTLE: u64 = 2_300 * MS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Everything moves and everything fails. At the end only the hands on the headphones side.
    Everything,
    /// The same, but nobody ever opens a slider or presses Cue.
    Shut,
    /// A steady low note, one hand at a time, and the cable. No filter, and the program never stands still.
    Notes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// The cable is out, and the board has no power.
    Cable,
    /// It is only out of reach, and goes on counting.
    Reach,
    /// It hangs, and then starts again by itself.
    Hangs,
    /// No message gets through.
    Lost,
    /// This converter doesn't answer.
    Converter(u8),
    /// This one measures wrong.
    Wrong(u8),
    /// The program stands still, all of it.
    Frozen,
    /// Only the card is gone. The rest goes on.
    Card,
}

impl What {
    /// The program or its card stands still. Everything else is about the board.
    pub fn stops(self) -> bool {
        matches!(self, What::Frozen | What::Card)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Failure {
    pub at: u64,
    pub long: u64,
    pub what: What,
}

impl Failure {
    pub fn is_on(&self, t: u64) -> bool {
        (self.at..self.at + self.long).contains(&t)
    }
}

/// From where it is, a hand takes the knob to a place, in this time. Then it lets go, or it goes on trembling. The next one
/// may begin before this one has arrived.
#[derive(Debug, Clone, Copy)]
pub struct Move {
    pub at: u64,
    pub long: u64,
    /// From 0 to 1.
    pub to: f64,
    pub trembles: f64,
}

#[derive(Debug, Clone, Copy)]
pub enum Touch {
    /// A contact closes (low) or opens.
    Pin(Use, bool),
    /// A turning switch, the effect or the channel, stands here, counted from 1. 0 is between two places.
    Switch { effect: bool, place: u8 },
    /// From here on a finger is really down. For the checks: the pins only tremble.
    Press(Key),
    /// The hand is at something that changes the time of the effect.
    Time,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub kind: Kind,
    pub long: u64,
    /// Where the knobs stand at the start.
    pub start: [f64; KNOBS],
    pub moves: [Vec<Move>; KNOBS],
    pub touches: Vec<(u64, Touch)>,
    /// From the first to the last one.
    pub failures: Vec<Failure>,
    /// While these times last, the player of this channel sends silence.
    pub quiet: [Vec<Range<u64>>; 2],
    /// From here on only the headphones side is touched.
    pub alone: u64,
    /// And from here on the knobs of the room have no noise.
    pub rests: u64,
    /// Codes of the converter that a knob doesn't reach at its two ends.
    pub ends: [[f64; 2]; KNOBS],
    /// Of one measurement, in codes.
    pub noise: f64,
    /// This part of all messages is lost, also without a failure.
    pub lost: f32,
    /// A message is on its way for at most this long.
    pub late: u64,
    pub block: usize,
    /// How loud both players are.
    pub level: f32,
    /// The channel that plays the note, and how high it is.
    pub note: (usize, f64),
}

impl Plan {
    /// What the hands did in the last half second before this moment, and where the knobs of the channel that plays are going.
    /// For whoever plays an evening again.
    pub fn tell(&self, t: u64) -> String {
        let near = |at: u64| (t.saturating_sub(S / 2)..=t + 20 * MS).contains(&at);
        let mut said = format!("{} Hz in channel {}, blocks of {}.", self.note.1, ["A", "B"][self.note.0], self.block);
        for (i, moves) in self.moves.iter().enumerate() {
            let name = Knob::from_number(i as u8).map(|knob| format!("{knob:?}")).unwrap_or_default();
            let mut place = self.start[i];
            for m in moves.iter().take_while(|m| m.at <= t + 20 * MS) {
                if near(m.at) || near(m.at + m.long) {
                    said += &format!(" {name} {place:.3} -> {:.3} from {} ms in {} ms.", m.to, m.at / MS, m.long / MS);
                }
                place = m.to;
            }
            if i / 6 == self.note.0 || i >= 12 {
                said += &format!(" {name} {place:.2}.");
            }
        }
        for (at, touch) in self.touches.iter().filter(|(at, touch)| near(*at) && !matches!(touch, Touch::Pin(..))) {
            said += &format!(" {touch:?} at {} ms.", at / MS);
        }
        said
    }
}

/// A slider that a hand closed stands below this part of its way.
pub const SHUT: f64 = 0.03;

fn between(random: &mut Random, low: f64, high: f64) -> f64 {
    low + (high - low) * f64::from(random.unit())
}

/// Between two times. Half of them are shorter than the middle of the two on a scale of factors.
fn time(random: &mut Random, shortest: u64, longest: u64) -> u64 {
    (shortest as f64 * (longest as f64 / shortest as f64).powf(random.unit().into())) as u64
}

pub const PHONES_SIDE: [Knob; 2] = [Knob::Blend, Knob::Phones];

struct Maker {
    random: Random,
    /// A key can be pressed again from here on.
    free: [u64; 7],
    switches: [u8; 2],
    touches: Vec<(u64, Touch)>,
}

impl Maker {
    /// A finger on a button, with metal that trembles for up to 4 ms.
    fn press(&mut self, key: Key, at: u64) {
        let free = &mut self.free[usize::from(key.number())];
        let at = at.max(*free);
        let long = time(&mut self.random, 25 * MS, 500 * MS);
        *free = at + long + 35 * MS;
        self.touches.push((at, Touch::Press(key)));
        for (at, down) in [(at, true), (at + long, false)] {
            let mut trembles = at;
            for _ in 0..self.random.below(4) {
                self.touches.push((trembles, Touch::Pin(Use::Key(key), !down)));
                trembles += 100 + self.random.below(600) as u64;
                self.touches.push((trembles, Touch::Pin(Use::Key(key), down)));
                trembles += 100 + self.random.below(600) as u64;
            }
            self.touches.push((trembles, Touch::Pin(Use::Key(key), !down)));
        }
        if !matches!(key, Key::CueA | Key::CueB | Key::Effect) {
            self.touches.push((at, Touch::Time));
        }
    }

    /// `TIME`, from one click every 2 ms to one every 200.
    fn turn(&mut self, at: u64) -> u64 {
        let (clicks, every) = (1 + self.random.below(40) as u64, time(&mut self.random, 2 * MS, 200 * MS));
        let back = self.random.below(2) == 0;
        let (first, second) = if back { (Use::TimeB, Use::TimeA) } else { (Use::TimeA, Use::TimeB) };
        for i in 0..clicks {
            let click = at + i * every;
            for (quarter, pin, high) in [(0, first, false), (1, second, false), (2, first, true), (3, second, true)] {
                self.touches.push((click + quarter * every / 4, Touch::Pin(pin, high)));
            }
            self.touches.push((click, Touch::Time));
        }
        at + clicks * every
    }

    /// A turning switch, place after place. It stays at each of them for at least this long.
    fn switch(&mut self, at: u64, quickest: u64) -> u64 {
        let effect = self.random.below(2) == 0;
        let now = self.switches[usize::from(effect)];
        // Mostly between the two effects that there are.
        let most = if !effect {
            3
        } else if self.random.below(4) == 0 {
            6
        } else {
            2
        };
        let to = 1 + self.random.below(most) as u8;
        self.switches[usize::from(effect)] = to;
        let (mut place, mut at) = (now, at);
        while place != to {
            place = if to > place { place + 1 } else { place - 1 };
            self.touches.push((at, Touch::Switch { effect, place: 0 }));
            at += time(&mut self.random, MS, 15 * MS);
            self.touches.push((at, Touch::Switch { effect, place }));
            at += time(&mut self.random, quickest, 200 * MS);
        }
        at
    }

    fn any_button(&mut self, at: u64, keys: &[Key]) {
        let key = keys[self.random.below(keys.len())];
        self.press(key, at);
        if self.random.below(6) == 0 {
            // Two at once.
            let other = keys[self.random.below(keys.len())];
            if other != key {
                let after = self.random.below(4) as u64 * MS;
                self.press(other, at + after);
            }
        }
    }

    /// Somebody taps to the music.
    fn taps(&mut self, at: u64) {
        let every = 240 * MS + self.random.below(700) as u64 * MS;
        for i in 0..3 + self.random.below(6) as u64 {
            let slips = self.random.below(20) as u64 * MS;
            self.press(Key::Tap, at + i * every + slips);
        }
    }

    fn target(&mut self, knob: Knob) -> f64 {
        match self.random.below(10) {
            0..=2 => 0.0,
            3 | 4 => 1.0,
            5 if knob != Knob::SliderA && knob != Knob::SliderB => 0.5,
            // Not to a place where the noise decides whether it is closed.
            _ => between(&mut self.random, 0.1, 1.0),
        }
    }

    /// One knob for a while, from very slow to 50 ms from end to end. At some moments a slider has to close.
    fn knob(&mut self, knob: Knob, from: f64, times: Range<u64>, closes: &[u64], opens: bool) -> Vec<Move> {
        let slider = matches!(knob, Knob::SliderA | Knob::SliderB);
        let mut closes: Vec<u64> = closes.iter().copied().filter(|at| times.contains(at)).collect();
        closes.sort_unstable();
        let mut closes = closes.into_iter().peekable();
        let mut moves: Vec<Move> = Vec::new();
        // Where the last move began.
        let mut began = from;
        let mut at = times.start + time(&mut self.random, 10 * MS, 2 * S);
        while at < times.end || closes.peek().is_some() {
            let must = closes.next_if(|must| *must <= at || at >= times.end);
            at = must.unwrap_or(at);
            let mut now = from;
            if let Some(last) = moves.last() {
                // One hand does one thing after the other, and it may be on its way still.
                at = at.max(last.at + MS);
                let part = if last.long == 0 { 1.0 } else { ((at - last.at) as f64 / last.long as f64).min(1.0) };
                now = began + (last.to - began) * part;
            }
            let mut to = if must.is_some() || !opens { 0.0 } else { self.target(knob) };
            let shut = slider && to == 0.0;
            // A slider that is closed stands a bit above its end, or against it.
            to = if shut { between(&mut self.random, -SHUT, SHUT).max(0.0) } else { to };
            let whole = if must.is_some() { 50 * MS } else { time(&mut self.random, 50 * MS, 15 * S) };
            // The last ones end before the hands rest.
            let long = ((to - now).abs() * whole as f64) as u64;
            let long = long.min((times.end + 300 * MS).saturating_sub(at));
            let trembles = if self.random.below(3) == 0 { between(&mut self.random, 0.0, 0.01) } else { 0.0 };
            moves.push(Move { at, long, to, trembles });
            began = now;
            // A closed slider mostly stays closed for a while, or the twins would have nothing to compare.
            let rests = if shut && self.random.below(4) > 0 { 2 * S..9 * S } else { 20 * MS..3 * S };
            at += long + time(&mut self.random, rests.start, rests.end);
        }
        moves
    }
}

fn length(random: &mut Random, what: What) -> u64 {
    match what {
        What::Cable | What::Reach | What::Card => time(random, MS, 10 * S),
        What::Hangs => time(random, 5 * MS, 3 * S),
        What::Lost => time(random, MS, 400 * MS),
        What::Converter(_) | What::Wrong(_) => time(random, MS, 3 * S),
        What::Frozen => time(random, MS, 5 * S),
    }
}

fn any(random: &mut Random) -> What {
    let converter = random.below(3) as u8;
    match random.below(16) {
        0..=3 => What::Cable,
        4 | 5 => What::Reach,
        6 => What::Hangs,
        7 | 8 => What::Lost,
        9 => What::Converter(converter),
        10 => What::Wrong(converter),
        11..=13 => What::Frozen,
        _ => What::Card,
    }
}

impl Plan {
    /// `others`: from [`Plan::alone`] on, other hands are on the headphones side.
    pub fn new(seed: u64, kind: Kind, others: bool) -> Plan {
        let mut random = Random::new(seed.wrapping_mul(0x9e37_79b9) ^ 0x10_4e55);
        let mut plan = Plan {
            kind,
            long: 0,
            start: [0.5; KNOBS],
            moves: Default::default(),
            touches: Vec::new(),
            failures: Vec::new(),
            quiet: Default::default(),
            alone: 0,
            rests: u64::MAX,
            ends: std::array::from_fn(|_| [0.0; 2].map(|_| between(&mut random, 0.0, 41.0))),
            noise: [0.5, 1.0, 3.0][random.below(3)],
            lost: [0.0, 0.0, 0.01, 0.1][random.below(4)],
            late: [MS, MS, 8 * MS][random.below(3)],
            block: [64, 128, 256][random.below(3)],
            level: [0.05, 0.2, 1.0][random.below(3)],
            note: (random.below(2), [50.0, 100.0][random.below(2)]),
        };
        match kind {
            Kind::Notes => plan.notes(random),
            _ => plan.everything(random, others),
        }
        plan.touches.sort_by_key(|(at, _)| *at);
        plan.failures.sort_by_key(|f| f.at);
        for (channel, slider) in [Knob::SliderA, Knob::SliderB].into_iter().enumerate() {
            let knob = usize::from(slider.number());
            let mut now = plan.start[knob];
            for m in &plan.moves[knob] {
                if kind == Kind::Everything && now <= SHUT && m.to > SHUT {
                    let from = plan.quiet_from(m.at);
                    plan.quiet[channel].push(from..m.at);
                }
                now = m.to;
            }
        }
        plan
    }

    /// Whether messages are lost within 100 ms of a hang or a standstill. Then old news and new ones come close together.
    pub fn loses_at_a_stop(&self) -> bool {
        let of = |is: fn(What) -> bool| self.failures.iter().filter(move |f| is(f.what));
        of(|what| what == What::Lost).any(|lost| {
            of(|what| what.stops() || what == What::Hangs)
                .any(|f| lost.at < f.at + f.long + 100 * MS && f.at < lost.at + lost.long + 100 * MS)
        })
    }

    /// When the silence before this moment has to begin. While the program stands still or waits for its board, the mixer
    /// forgets nothing, so that time comes on top.
    fn quiet_from(&self, opens: u64) -> u64 {
        let ends = |f: &Failure| f.at + f.long;
        let stops = self.failures.iter().filter(|f| f.what.stops()).map(|stop| {
            let end = ends(stop);
            // It waits for 3 s at most (rule 140).
            let gone = self.failures.iter().any(|f| !f.what.stops() && f.at < end + 3 * S && ends(f) > stop.at);
            stop.at..if gone { end + 3 * S } else { end }
        });
        let stops: Vec<Range<u64>> = stops.collect();
        let mut from = opens.saturating_sub(QUIET);
        loop {
            let lost = stops.iter().map(|s| s.end.min(opens).saturating_sub(s.start.max(from))).sum::<u64>();
            let earlier = opens.saturating_sub(QUIET + lost);
            if earlier >= from {
                return from;
            }
            from = earlier;
        }
    }

    fn everything(&mut self, mut random: Random, others: bool) {
        let opens = self.kind == Kind::Everything;
        // What fails, sometimes two or three things together.
        let mut at = 3 * S;
        for _ in 0..2 + random.below(4) {
            at += time(&mut random, 50 * MS, 4 * S);
            let mut end = at;
            for _ in 0..[1, 1, 2, 3][random.below(4)] {
                let what = any(&mut random);
                let long = length(&mut random, what);
                let begins = if end == at { at } else { at + random.below((end - at) as usize + 1) as u64 };
                self.failures.push(Failure { at: begins, long, what });
                end = end.max(begins + long);
            }
            at = end;
        }
        let end = at + 2 * S;
        self.alone = end + SETTLE;
        self.long = self.alone + 5 * S;
        // The board starts again without noise. So it says the same places after each later start, to the last step.
        self.rests = end + 500 * MS;
        self.failures.push(Failure { at: self.rests + 100 * MS, long: 20 * MS, what: What::Cable });

        let mut closes: [Vec<u64>; 2] = Default::default();
        for failure in self.failures.iter().filter(|f| f.at < end) {
            for closes in &mut closes {
                if random.below(2) == 0 {
                    // Shortly before it, while it lasts, or shortly after.
                    let near = failure.at + random.below((failure.long + 80 * MS) as usize) as u64;
                    closes.push(near.saturating_sub(40 * MS));
                }
            }
        }
        let mut make =
            Maker { random: Random::new(random.bits()), free: [0; 7], switches: [1; 2], touches: Vec::new() };
        for knob in Knob::ALL {
            let i = usize::from(knob.number());
            let slider = [Knob::SliderA, Knob::SliderB].iter().position(|s| *s == knob);
            let open = opens || slider.is_none();
            self.start[i] = match (knob, slider) {
                (Knob::Main | Knob::Phones, _) => between(&mut make.random, 0.5, 1.0),
                (_, Some(_)) if !opens => between(&mut make.random, 0.0, SHUT),
                (_, Some(_)) => 1.0,
                _ => make.target(knob),
            };
            let closes = slider.map_or(&[][..], |s| &closes[s]);
            self.moves[i] = make.knob(knob, self.start[i], 0..end, closes, open);
        }
        let all = [Key::CueA, Key::CueB, Key::Effect, Key::Effect, Key::Tap, Key::Shorter, Key::Longer];
        let keys = if opens { &all[..] } else { &all[2..] };
        let mut at = 200 * MS;
        while at < end - S {
            let next = at + time(&mut make.random, 20 * MS, 3 * S);
            match make.random.below(8) {
                0 => at = make.turn(at),
                1 | 2 => at = make.switch(at, 5 * MS),
                3 => make.taps(at),
                _ => make.any_button(at, keys),
            }
            at = at.max(next);
        }
        // Whatever takes longer than that ends before the hands rest.
        make.touches.retain(|(at, _)| *at < end + S / 2);

        // The room rests now. The cable doesn't.
        for _ in 0..random.below(4) {
            let what = [What::Cable, What::Reach, What::Hangs, What::Lost, What::Converter(1)][random.below(5)];
            let long = length(&mut random, what).min(2 * S);
            self.failures.push(Failure { at: self.alone + random.below(4 * S as usize) as u64, long, what });
        }
        let [one, two] = [random.bits(), random.bits()];
        make.random = Random::new(if others { two } else { one });
        for knob in PHONES_SIDE {
            let moves = &mut self.moves[usize::from(knob.number())];
            let from = moves.last().map_or(self.start[usize::from(knob.number())], |m| m.to);
            let more = make.knob(knob, from, self.alone..self.long, &[], true);
            moves.extend(more);
        }
        let mut at = self.alone;
        while opens && at < self.long {
            make.any_button(at, &[Key::CueA, Key::CueB]);
            at += time(&mut make.random, 50 * MS, S);
        }
        self.touches = make.touches;
        // No hand is on the knobs of the room then.
        for knob in Knob::ALL.into_iter().filter(|knob| !PHONES_SIDE.contains(knob)) {
            let moves = &mut self.moves[usize::from(knob.number())];
            if let Some(Move { to, trembles: 1e-9.., .. }) = moves.last().copied() {
                moves.push(Move { at: end + 300 * MS, long: 10 * MS, to, trembles: 0.0 });
            }
        }
    }

    /// One thing after the other, each with time to end.
    fn notes(&mut self, mut random: Random) {
        let (channel, _) = self.note;
        self.level = 1.0;
        let own = |a: Knob| Knob::from_number(a.number() + 6 * channel as u8).unwrap_or(a);
        for knob in [Knob::SliderA, Knob::SliderB] {
            self.start[usize::from(knob.number())] = f64::from(u8::from(knob == own(Knob::SliderA)));
        }
        for knob in [Knob::Main, Knob::Phones] {
            self.start[usize::from(knob.number())] = 1.0;
        }
        let knobs = [Knob::GainA, Knob::HighA, Knob::MidA, Knob::LowA, Knob::SliderA].map(own);
        let knobs = [&knobs[..], &[Knob::Main, Knob::Blend, Knob::Phones, Knob::Amount]].concat();
        let mut make =
            Maker { random: Random::new(random.bits()), free: [0; 7], switches: [1; 2], touches: Vec::new() };
        make.press(if channel == 0 { Key::CueA } else { Key::CueB }, S);
        let mut at = 2 * S;
        let mut now = self.start;
        while at < 14 * S {
            let fails = random.below(3) == 0;
            let (mut end, mut hand) = (at, at);
            if fails {
                let what = [What::Cable, What::Reach, What::Hangs, What::Lost, What::Converter(0)][random.below(5)];
                let long = length(&mut random, what).min(2 * S);
                self.failures.push(Failure { at, long, what });
                // Out of reach, or just before it.
                hand = at + random.below(long as usize + 1) as u64;
                end = at + long + 1_700 * MS;
            }
            match make.random.below(6) {
                0 => {
                    make.press([Key::Effect, Key::Longer, Key::Shorter][random.below(3)], hand);
                    end = end.max(hand + 100 * MS);
                }
                // Two effects that change within 30 ms are two controls at once, and these can add up ("How we measure").
                1 => end = end.max(make.switch(hand, 100 * MS)),
                _ => {
                    let knob = knobs[random.below(knobs.len())];
                    let i = usize::from(knob.number());
                    let to = make.target(knob);
                    let long = ((to - now[i]).abs() * time(&mut random, 50 * MS, 3 * S) as f64) as u64;
                    self.moves[i].push(Move { at: hand, long, to, trembles: 0.0 });
                    now[i] = to;
                    end = end.max(hand + long);
                }
            }
            at = end + 300 * MS + random.below(200) as u64 * MS;
        }
        self.long = at;
        self.alone = at;
        self.touches = make.touches;
    }
}
