//! Chooses what fails, and when. It sees the next seconds of the DJ before they happen, so it can hit any moment in them.

use super::chunk::{Chunk, Moment, tidy};
use super::world::{other, place};
use super::{Failure, Trouble, What, Who};
use crate::dice::Dice;
use mixer_core::Channel;

/// What fails, before it is clear on which deck.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Crash(Whose),
    Freeze(Whose),
    Cable(Whose),
    Stick(Whose),
    CrashMixer,
    FreezeMixer,
    Card,
    CardStalls,
    Hands,
    Disk,
    Busy,
}

/// The deck that the moment is about, or the other one.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Whose {
    This,
    Other,
}

use Kind::*;
use Whose::*;

/// When a second failure comes, after the first one.
#[derive(Debug, Clone, Copy)]
enum Then {
    /// This much after its beginning.
    Start(f64, f64),
    /// This much after its end, or before it.
    End(f64, f64),
}

impl Then {
    fn words(self) -> &'static str {
        match self {
            Then::Start(..) => "while something else is broken already",
            Then::End(low, _) if low < 0.0 => "just before the other one is back",
            Then::End(..) => "just when the other one is back",
        }
    }
}

/// One of the worst moments.
#[derive(Debug, Clone, Copy)]
struct Wish {
    moment: Moment,
    kind: Kind,
    lasts: (f64, f64),
    also: Option<(Then, Kind, (f64, f64))>,
}

const fn one(moment: Moment, kind: Kind, low: f64, high: f64) -> Wish {
    Wish { moment, kind, lasts: (low, high), also: None }
}

const fn two(moment: Moment, kind: Kind, lasts: (f64, f64), then: Then, also: Kind, long: (f64, f64)) -> Wish {
    Wish { moment, kind, lasts, also: Some((then, also, long)) }
}

const WORST: [Wish; 40] = [
    one(Moment::Blend, Crash(This), 1.0, 3.0),
    one(Moment::Blend, Freeze(Other), 0.4, 3.0),
    one(Moment::Blend, CardStalls, 0.3, 4.0),
    one(Moment::Blend, Busy, 3.0, 20.0),
    one(Moment::BassSwap, Crash(This), 1.0, 3.0),
    one(Moment::BassSwap, Crash(Other), 1.0, 20.0),
    one(Moment::BassSwap, FreezeMixer, 0.12, 3.0),
    one(Moment::BassSwap, Card, 1.0, 8.0),
    one(Moment::SliderClosed, FreezeMixer, 0.11, 0.4),
    one(Moment::SliderClosed, CrashMixer, 1.0, 3.0),
    one(Moment::SliderClosed, Card, 0.5, 3.0),
    one(Moment::SliderMoves, FreezeMixer, 0.05, 1.5),
    one(Moment::SliderMoves, CrashMixer, 1.0, 3.0),
    one(Moment::SliderMoves, Hands, 2.0, 25.0),
    one(Moment::Loading, Crash(This), 1.0, 3.0),
    one(Moment::Loading, Freeze(This), 0.1, 5.0),
    one(Moment::Loading, Stick(This), 50.0, 90.0),
    one(Moment::FirstSecond, Crash(This), 1.0, 3.0),
    one(Moment::FirstSecond, Freeze(This), 0.1, 2.0),
    one(Moment::FirstSecond, Stick(This), 1150.0, 1300.0),
    one(Moment::TinyLoop, Crash(This), 1.0, 3.0),
    one(Moment::TinyLoop, Freeze(This), 0.05, 2.0),
    one(Moment::TinyLoop, Cable(This), 0.1, 3.0),
    one(Moment::Scratch, Freeze(This), 0.05, 1.0),
    one(Moment::Scratch, FreezeMixer, 0.1, 1.0),
    one(Moment::OnlySong, Crash(This), 1.0, 3.0),
    one(Moment::OnlySong, Freeze(This), 3.0, 30.0),
    one(Moment::OnlySong, CrashMixer, 1.0, 10.0),
    one(Moment::EchoTail, Crash(This), 1.0, 3.0),
    one(Moment::EchoTail, FreezeMixer, 0.15, 3.0),
    one(Moment::EchoTail, Card, 1.0, 5.0),
    one(Moment::InTheHeadphones, Crash(This), 1.0, 3.0),
    // One comes back, and at that moment the other one goes.
    two(Moment::OnlySong, Crash(Other), (1.0, 3.0), Then::End(0.0, 0.2), Crash(This), (1.0, 3.0)),
    // Ends twice within a second.
    two(Moment::OnlySong, Crash(This), (0.2, 0.4), Then::End(0.1, 0.4), Crash(This), (1.0, 3.0)),
    two(Moment::Blend, FreezeMixer, (1.0, 4.0), Then::Start(0.1, 0.9), Crash(This), (1.0, 3.0)),
    two(Moment::Blend, Crash(This), (1.0, 3.0), Then::Start(0.2, 0.9), Card, (1.0, 6.0)),
    two(Moment::InTheHeadphones, Crash(This), (1.0, 3.0), Then::Start(0.2, 0.9), CardStalls, (1.0, 6.0)),
    // Both players at once.
    two(Moment::BassSwap, Crash(This), (1.0, 3.0), Then::Start(0.0, 0.01), Crash(Other), (1.0, 3.0)),
    two(Moment::OnlySong, Disk, (60.0, 300.0), Then::Start(5.0, 30.0), Crash(This), (1.0, 3.0)),
    two(Moment::OnlySong, Hands, (5.0, 20.0), Then::Start(1.0, 4.0), CrashMixer, (1.0, 3.0)),
];

/// Every kind that can hit a deck at one of its moments, and all others.
const KINDS: [Kind; 15] = [
    Crash(This),
    Crash(Other),
    Freeze(This),
    Freeze(Other),
    Cable(This),
    Cable(Other),
    Stick(This),
    Stick(Other),
    CrashMixer,
    FreezeMixer,
    Card,
    CardStalls,
    Hands,
    Disk,
    Busy,
];

const MOMENTS: [Moment; 13] = [
    Moment::Blend,
    Moment::BassSwap,
    Moment::SliderClosed,
    Moment::SliderMoves,
    Moment::Loading,
    Moment::FirstSecond,
    Moment::Loop,
    Moment::TinyLoop,
    Moment::LastOfSong,
    Moment::Scratch,
    Moment::OnlySong,
    Moment::EchoTail,
    Moment::InTheHeadphones,
];

/// A plug that is loose: out so many times, within 2 s.
const LOOSE: usize = 20;

/// A clock of 32 bits that counts microseconds goes round after 71.6 minutes, and half of that is 35.8.
const ROUND: f64 = 4_294.967_296;

pub struct Fate {
    trouble: Trouble,
    dice: Dice,
    seconds: f64,
    /// When the next one comes that nobody chose.
    random: f64,
    /// Nothing before this moment, so that the DJ can recover.
    calm: f64,
    wishes: Vec<Wish>,
    /// When the plug is loose, and when one player goes for very long and for how long.
    loose: Option<f64>,
    long: Option<(f64, f64)>,
    /// How often each kind of moment was hit.
    hits: Vec<(Moment, usize)>,
    /// What comes, in the order of time.
    pub queue: Vec<Failure>,
}

impl Fate {
    pub fn new(seed: u64, seconds: f64, trouble: Trouble) -> Fate {
        let mut dice = Dice::of(seed, "fate");
        let random = match trouble {
            Trouble::Random { per_hour } if per_hour > 0.0 => pause(&mut dice, per_hour),
            _ => f64::INFINITY,
        };
        let worst = trouble == Trouble::Worst;
        let long = match dice.below(4) {
            0 => Some(ROUND + dice.between(20.0, 200.0)),
            1 => Some(ROUND / 2.0 + dice.between(20.0, 200.0)),
            _ => None,
        };
        let long = long.filter(|long| worst && long + 1500.0 < seconds).map(|long| {
            // There must be some of the set before it and after it.
            (dice.between(400.0, seconds - long - 600.0), long)
        });
        let loose = worst.then(|| dice.between(0.15, 0.9) * seconds);
        let mut fate = Fate {
            trouble,
            dice,
            seconds,
            random,
            calm: 0.0,
            wishes: Vec::new(),
            loose,
            long,
            hits: Vec::new(),
            queue: Vec::new(),
        };
        if worst {
            for moment in [Moment::FirstSeconds, Moment::LastSeconds] {
                let kind = *fate.dice.one_of(&KINDS);
                fate.wishes.push(one(moment, kind, 1.0, 3.0));
            }
            fate.refill();
        }
        fate
    }

    /// All of the worst moments again, in another order, and as many others: any kind of failure at any kind of moment, so
    /// that each pair comes in some set.
    fn refill(&mut self) {
        let mut all = WORST.to_vec();
        for n in 0..WORST.len() {
            let (moment, kind) = (*self.dice.one_of(&MOMENTS), *self.dice.one_of(&KINDS));
            let long = self.how_long(kind);
            let mut wish = one(moment, kind, long, long);
            // One in four is about the moments around the start of a program.
            if n % 4 == 0 {
                let first = *self.dice.one_of(&[CrashMixer, CrashMixer, Crash(This), Crash(Other)]);
                let then = *self.dice.one_of(&[Then::End(-0.9, -0.05), Then::End(0.0, 1.5)]);
                wish = two(moment, first, (1.0, 3.0), then, kind, (long, long));
            }
            all.push(wish);
        }
        for last in (1..all.len()).rev() {
            all.swap(last, self.dice.below(last + 1));
        }
        self.wishes.extend(all);
    }

    /// Whether the DJ should do this soon, because something waits for it.
    pub fn wants(&self, moment: Moment) -> bool {
        self.wishes.iter().take(12).any(|wish| wish.moment == moment)
    }

    /// Whether this can fail then. Two things can be broken at once, but not the same thing twice.
    fn fits(&self, broken: &[Failure], at: f64, lasts: f64, what: What) -> bool {
        at < self.seconds
            && !broken
                .iter()
                .chain(&self.queue)
                .any(|f| part(f.what) == part(what) && f.at < at + lasts + 0.02 && at < f.at + f.lasts + 0.02)
    }

    fn add(&mut self, broken: &[Failure], at: f64, lasts: f64, what: What, moment: &str) -> bool {
        let (at, mut lasts) = (tidy(at), lasts);
        let known = || broken.iter().chain(&self.queue);
        let over = |what: What| known().filter(|f| f.what == what).map(|f| f.at + f.lasts).fold(0.0, f64::max);
        match what {
            // A player that ends before it has begun never lived.
            What::Crash(Who::Player(_)) if at < 0.05 => return false,
            // Without its stick a player can't start again.
            What::Crash(Who::Player(on)) => {
                let stick = over(What::Stick(on));
                if stick > at + lasts - 1.0 {
                    lasts = stick + 1.0 - at;
                }
                if lasts > 90.0 && stick > at {
                    return false;
                }
            }
            What::Stick(on) if over(What::Crash(Who::Player(on))) > at => return false,
            _ => {}
        }
        if part(what) < 2 {
            // Two players that are both gone for minutes would only be a long silence.
            let on = if part(what) == 0 { Channel::B } else { Channel::A };
            let other = known().filter(|f| part(f.what) == place(on)).map(|f| f.at + f.lasts).fold(0.0, f64::max);
            if other > at + 15.0 && lasts > 15.0 {
                lasts = self.dice.between(1.0, 8.0);
                if over(What::Stick(super::world::other(on))) > at {
                    return false;
                }
            }
        }
        let lasts = tidy(lasts.min(self.seconds - at));
        if lasts <= 0.0 || !self.fits(broken, at, lasts, what) {
            return false;
        }
        self.queue.push(Failure { at, lasts, what, moment: moment.into() });
        self.queue.sort_by(|a, b| a.at.total_cmp(&b.at));
        // One that stays away for long gives the DJ time to get used to it.
        self.calm = self.calm.max(at + lasts.min(20.0) + self.dice.between(20.0, 60.0));
        true
    }

    /// Looks at the next seconds and puts what fails in them into the queue.
    pub fn look(&mut self, now: f64, chunk: &Chunk, broken: &[Failure]) {
        match self.trouble {
            Trouble::None => {}
            Trouble::Random { per_hour } => {
                while self.random < chunk.until {
                    let at = self.random.max(now);
                    let on = *self.dice.one_of(&Channel::ALL);
                    let kind = self.any();
                    let lasts = self.how_long(kind);
                    let what = real(kind, on);
                    // What fails on one player has to do only with the moments of its own deck.
                    let own = |deck: Channel| on_deck(what).is_none_or(|on| on == deck);
                    // What was still to come may never come now.
                    let near = chunk.moments.iter().filter(|m| (0.0..1.0).contains(&(at - m.0)) && own(m.2));
                    let near = near.max_by(|a, b| a.0.total_cmp(&b.0));
                    let moment = near.map_or(Moment::Any, |m| m.1);
                    self.add(broken, at, lasts, what, moment.near());
                    self.random += pause(&mut self.dice, per_hour);
                }
            }
            Trouble::Only(what) => self.look_for_one(now, chunk, broken, what),
            Trouble::Worst => self.look_for_worst(now, chunk, broken),
        }
    }

    /// The DJ stops, so what comes by chance doesn't meet the moments any more that were planned.
    pub fn lost_its_moments(&mut self) {
        if matches!(self.trouble, Trouble::Random { .. }) {
            self.queue.iter_mut().for_each(|f| f.moment = Moment::Any.words().into());
        }
    }

    fn look_for_one(&mut self, now: f64, chunk: &Chunk, broken: &[Failure], what: What) {
        if now < self.calm {
            return;
        }
        // A failure of one deck only fits to a moment of that deck.
        let on = on_deck(what);
        let mut moments: Vec<_> = chunk.moments.iter().filter(|m| on.is_none_or(|on| on == m.2)).copied().collect();
        if moments.is_empty() || self.dice.chance(0.15) {
            let at = self.dice.between(now, chunk.until);
            moments = vec![(at, Moment::Any, Channel::A)];
        }
        let often = |hits: &[(Moment, usize)], m: Moment| hits.iter().find(|h| h.0 == m).map_or(0, |h| h.1);
        moments.sort_by_key(|m| often(&self.hits, m.1));
        let (at, moment, _) = moments[0];
        // Other moments than the usual ones are worth waiting for.
        if moment == Moment::Any && self.dice.chance(0.8) {
            return;
        }
        let kind = match what {
            What::Crash(Who::Mixer) => CrashMixer,
            What::Freeze(Who::Mixer) => FreezeMixer,
            What::Crash(_) => Crash(This),
            What::Freeze(_) => Freeze(This),
            What::Cable(_) => Cable(This),
            What::Stick(_) => Stick(This),
            What::Card => Card,
            What::CardStalls => CardStalls,
            What::Hands => Hands,
            What::Disk => Disk,
            What::Busy => Busy,
        };
        let lasts = self.how_long(kind);
        if self.add(broken, at.max(now), lasts, what, moment.words()) {
            match self.hits.iter_mut().find(|h| h.0 == moment) {
                Some(hit) => hit.1 += 1,
                None => self.hits.push((moment, 1)),
            }
        }
    }

    fn look_for_worst(&mut self, now: f64, chunk: &Chunk, broken: &[Failure]) {
        let away = broken.iter().any(|f| f.lasts > 600.0 && f.at + f.lasts > now && part(f.what) < 2);
        if let Some((at, lasts)) = self.long
            && (now..chunk.until).contains(&at)
        {
            let on = *self.dice.one_of(&Channel::ALL);
            let kind = *self.dice.one_of(&[Crash(This), Crash(This), Cable(This)]);
            self.long = None;
            self.add(broken, at, lasts, real(kind, on), "for longer than a clock of 32 bits can count");
        }
        if let Some(at) = self.loose
            && at < chunk.until
        {
            self.loose = None;
            let on = *self.dice.one_of(&Channel::ALL);
            let mut at = at.max(now);
            for _ in 0..LOOSE {
                let lasts = self.dice.between(0.01, 0.055);
                self.add(broken, at, lasts, What::Cable(on), "a loose plug");
                at += 0.1;
            }
            return;
        }
        // The first and the last seconds don't wait.
        let edge = |m: Moment| matches!(m, Moment::FirstSeconds | Moment::LastSeconds);
        let found = self.wishes.iter().enumerate().find_map(|(n, wish)| {
            let fits = |m: &&(f64, Moment, Channel)| m.1 == wish.moment && m.0 >= now;
            // While one player is away for very long, the other one and the mixer must not fail all the time.
            let hard = away && matches!(wish.kind, Crash(_) | Freeze(_)) && wish.moment == Moment::OnlySong;
            let time = edge(wish.moment) || (now >= self.calm && !hard);
            chunk.moments.iter().find(fits).filter(|_| time).map(|m| (n, *m))
        });
        let Some((n, (at, moment, on))) = found else {
            return;
        };
        let wish = self.wishes.remove(n);
        let lasts = self.dice.between(wish.lasts.0, wish.lasts.1);
        if self.add(broken, at, lasts, real(wish.kind, on), moment.words())
            && let Some((then, also, long)) = wish.also
        {
            let second = match then {
                Then::Start(low, high) => at + self.dice.between(low, high),
                Then::End(low, high) => (at + lasts + 0.03 + self.dice.between(low, high)).max(at + 0.01),
            };
            let long = self.dice.between(long.0, long.1);
            self.add(broken, second, long, real(also, on), then.words());
        }
        if self.wishes.iter().all(|wish| edge(wish.moment)) {
            self.refill();
        }
    }

    fn any(&mut self) -> Kind {
        let kinds = [
            (4.0, Crash(This)),
            (3.0, Freeze(This)),
            (3.0, Cable(This)),
            (2.0, Stick(This)),
            (1.5, CrashMixer),
            (1.5, FreezeMixer),
            (1.0, Card),
            (1.0, CardStalls),
            (1.0, Hands),
            (0.7, Disk),
            (1.0, Busy),
        ];
        let mut at = self.dice.unit() * kinds.iter().map(|k| k.0).sum::<f64>();
        for (weight, kind) in kinds {
            if at < weight {
                return kind;
            }
            at -= weight;
        }
        Busy
    }

    fn how_long(&mut self, kind: Kind) -> f64 {
        // Each kind has some lengths, and the usual ones stand twice.
        let (low, high) = *match kind {
            Crash(_) => self.dice.one_of(&[(1.0, 1.5), (1.0, 3.0), (1.0, 3.0), (10.0, 60.0)]),
            Freeze(_) => self.dice.one_of(&[(0.02, 0.2), (0.2, 1.0), (1.0, 5.0), (5.0, 20.0)]),
            FreezeMixer => self.dice.one_of(&[(0.02, 0.1), (0.1, 0.4), (0.4, 4.0), (4.0, 15.0)]),
            Cable(_) => self.dice.one_of(&[(0.02, 0.3), (0.3, 3.0), (3.0, 20.0), (20.0, 120.0)]),
            CrashMixer => self.dice.one_of(&[(1.0, 1.5), (1.0, 3.0), (3.0, 10.0)]),
            Card => self.dice.one_of(&[(0.3, 2.0), (2.0, 10.0), (10.0, 40.0)]),
            CardStalls => self.dice.one_of(&[(0.02, 0.2), (0.2, 2.0), (2.0, 15.0)]),
            Hands => self.dice.one_of(&[(0.5, 5.0), (5.0, 30.0)]),
            Stick(_) => self.dice.one_of(&[(2.0, 20.0), (50.0, 90.0), (90.0, 300.0), (1150.0, 1300.0)]),
            Disk => self.dice.one_of(&[(20.0, 90.0), (90.0, 600.0)]),
            Busy => self.dice.one_of(&[(0.5, 5.0), (5.0, 30.0)]),
        };
        self.dice.between(low, high)
    }
}

/// How long until the next one, when they come by chance.
fn pause(dice: &mut Dice, per_hour: f64) -> f64 {
    -(1.0 - dice.unit()).ln() * 3600.0 / per_hour
}

fn real(kind: Kind, on: Channel) -> What {
    let whose = |whose| if whose == This { on } else { other(on) };
    match kind {
        Crash(w) => What::Crash(Who::Player(whose(w))),
        Freeze(w) => What::Freeze(Who::Player(whose(w))),
        Cable(w) => What::Cable(whose(w)),
        Stick(w) => What::Stick(whose(w)),
        CrashMixer => What::Crash(Who::Mixer),
        FreezeMixer => What::Freeze(Who::Mixer),
        Card => What::Card,
        CardStalls => What::CardStalls,
        Hands => What::Hands,
        Disk => What::Disk,
        Busy => What::Busy,
    }
}

/// The deck that this is about, when it is only about one.
fn on_deck(what: What) -> Option<Channel> {
    match what {
        What::Crash(Who::Player(on)) | What::Freeze(Who::Player(on)) | What::Cable(on) | What::Stick(on) => Some(on),
        _ => None,
    }
}

/// Things with the same number are never broken at the same time: a program that is gone can't freeze. The first two are
/// the players.
pub fn part(what: What) -> usize {
    match what {
        What::Crash(Who::Player(on)) | What::Freeze(Who::Player(on)) | What::Cable(on) => place(on),
        What::Crash(Who::Mixer) | What::Freeze(Who::Mixer) | What::Card | What::CardStalls => 2,
        What::Stick(on) => 3 + place(on),
        What::Disk => 5,
        What::Busy => 6,
        What::Hands => 7,
    }
}
