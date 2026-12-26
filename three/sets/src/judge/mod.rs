//! Looks at everything that a mixer program gets and does, in the order in which it happens, and says at the end whether the
//! set was right. It doesn't know where that comes from: a calculated evening calls it, and so does the replay of a recorded
//! one.
//!
//! **How to call it.** All moments are nanoseconds since the start of the set.
//!
//! 1. [`Judge::new`], and [`Judge::failure`] for everything that went wrong, with the moments as they really were. It may be
//!    told at any time before [`Judge::finish`].
//! 2. [`Judge::mixer_starts`] with the moment at which the clock of that mixer program was 0. The judge gives its own copies
//!    of the mixer the moments of that clock, so they must agree to the nanosecond.
//! 3. [`Judge::player_starts`] when a player program is started. For each connection of a player [`Judge::connects`], [`Judge::piece`] and [`Judge::ends`], when the thread that
//!    receives has just called the same things of [`mixer_program::receive::Receiver`]. The `now` of a piece is the one that
//!    the receiver got. When the card looks between two of these calls, [`Judge::block`] comes between them too.
//! 4. [`Judge::card_gone`] when the driver has said it, and [`Judge::block`] after each block of the card.
//! 5. [`Judge::turn`] when a hand moves, whether or not the mixer hears of it.
//! 6. [`Judge::mixer_ends`] when the program ends, also by a crash. Another one may start then.
//! 7. [`Judge::plays_until`] with the planned end of the players, and [`Judge::stood`] when the computer itself had no time.
//!    Both at any time before the end.

mod copies;
mod direct;
mod end;
mod player;
mod wrong;

use crate::plan::{Failure, What, Who};
use copies::{Copies, Head, is_off};
use direct::{Direct, Heard};
use mixer_core::{Channel, Control, Frame};
use mixer_live::{Blocks, Card, LiveMixer, Nanos, State, View};
use mixer_program::OUTS;
use mixer_program::desk::Made;
use player::{Player, Pulse};
use std::fmt::{self, Write as _};

pub use wrong::{Way, Wrong};

/// The names of the checks. The planted faults ask for them.
pub mod check {
    pub const BLOCKS: &str = "the card gets every block that it asks for";
    pub const BITS: &str = "the card gets exactly what the mixer makes";
    pub const SOUND: &str = "the sound is what the rules say, without the code of the mixer";
    pub const LEAK: &str = "nothing goes through a closed slider";
    pub const EARS: &str = "Cue, Blend and Phones change nothing in the room";
    pub const CUE: &str = "a channel without Cue changes nothing in the headphones";
    pub const ZERO: &str = "what is closed is exactly 0";
    pub const LOUD: &str = "nothing is louder than the ceiling";
    pub const LIMITER: &str = "the limiters rest when nothing is too loud";
    pub const ALONE: &str = "each player comes in as if the other one didn't exist";
    pub const PLACE: &str = "what is heard is what the player sent there";
    pub const ARRIVES: &str = "what a player sends comes in";
    pub const MADE: &str = "what comes in is what the player made";
    pub const PLAYS: &str = "a deck that plays sends sound";
    pub const PIECES: &str = "no piece is missing or in the wrong place without a reason";
    pub const WAITS: &str = "no player waits for anybody";
    pub const STOPS: &str = "no sound ends without a reason";
    pub const SILENCE: &str = "the room isn't silent without a reason";
    pub const HEARD: &str = "a player whose slider is up is heard";
    pub const RETURNS: &str = "each sound begins with the same delay";
    pub const DELAY: &str = "the delay stays the same";
    pub const RESERVE: &str = "the clocks are corrected";
    pub const GATE: &str = "nothing is heard before the hands are known";
    pub const HANDS: &str = "the mixer is where the hands are";
    pub const RECOVERY: &str = "everything is back soon after a failure";
    pub const SAID: &str = "the mixer says what is missing";
    pub const MEMORY: &str = "the memory doesn't grow";
}

/// One thing that must be true over the whole set.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub what: &'static str,
    pub right: bool,
    /// What was measured, or where the first mistakes are.
    pub measured: String,
    /// When each mistake was, in seconds of the judge's clock, and how long it lasted where that says something. The first
    /// 1,000 of them.
    pub at: Vec<f64>,
    pub lasts: Vec<f64>,
}

/// What one failure did. Times are in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Recovery {
    pub failure: Failure,
    /// From the failure until the mixer said something about it. While the mixer or its card is away, it can't.
    pub said: Option<f64>,
    /// From the moment at which the thing was there again until the mixer played it again.
    pub back: Option<f64>,
    /// How long the room was silent in one go although something should have been heard.
    pub gap: f64,
    /// All of the room's silence that belongs to this failure. Each silence counts once: for the last failure before it.
    pub lost: f64,
    /// How much longer a sound waits afterwards than before, in frames.
    pub delay: Option<f64>,
    /// What the other player lost when one failed: its missing pieces, and its silence. Not what another failure explains.
    pub other: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Verdict {
    pub checks: Vec<Check>,
    pub failures: Vec<Recovery>,
}

impl Verdict {
    pub fn is_right(&self) -> bool {
        self.checks.iter().all(|check| check.right)
    }

    /// The names of the checks that found something.
    pub fn wrong(&self) -> Vec<&'static str> {
        self.checks.iter().filter(|check| !check.right).map(|check| check.what).collect()
    }

    /// One line for each failure.
    pub fn table(&self) -> String {
        let mut text = String::from(
            "when          lasts  what                     said after  back after  room silent    room lost  delay moved   other lost\n",
        );
        let ms = |time: Option<f64>| time.map_or("-".into(), |time| format!("{:.0} ms", time * 1000.0));
        for one in &self.failures {
            let when = end::clock((one.failure.at * 1e9) as Nanos);
            let delay = one.delay.map_or("-".into(), |frames| format!("{frames:+.1} frames"));
            let _ = writeln!(
                text,
                "{when} {:7.3}  {:23}  {:>10}  {:>10}  {:>11}  {:>11}  {delay:>11}  {:>11}",
                one.failure.lasts,
                format!("{:?}", one.failure.what),
                ms(one.said),
                ms(one.back),
                ms(Some(one.gap)),
                ms(Some(one.lost)),
                ms(one.other),
            );
        }
        text
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for check in &self.checks {
            // Too short a set isn't wrong, but nobody may read "yes" where nobody has looked.
            let word = match check.right {
                true if check.measured.starts_with("NOT LOOKED AT") => "?  ",
                true => "yes",
                false => "NO ",
            };
            writeln!(f, "{word} {}: {}", check.what, check.measured)?;
        }
        Ok(())
    }
}

/// Mistakes of one kind: how many, and the first ones.
#[derive(Debug, Clone, Default)]
struct Found {
    count: u64,
    first: Vec<(Nanos, String)>,
    /// The moments of many more, and how long each one lasted, in seconds.
    moments: Vec<(Nanos, f64)>,
}

/// So many moments of one check are kept.
const MOMENTS: usize = 1000;

impl Found {
    fn add(&mut self, now: Nanos, what: impl FnOnce() -> String) {
        self.add_long(now, 0.0, what);
    }

    /// One that lasted for so many seconds.
    fn add_long(&mut self, now: Nanos, lasts: f64, what: impl FnOnce() -> String) {
        self.count += 1;
        if self.moments.len() < MOMENTS {
            self.moments.push((now, lasts));
        }
        if self.first.len() < 5 {
            self.first.push((now, what()));
        }
    }
}

/// Lists that belong to single events stay this short, so that a set full of mistakes doesn't fill the memory.
const MOST: usize = 100_000;

fn remember<T>(list: &mut Vec<T>, one: T) {
    if list.len() < MOST {
        list.push(one);
    }
}

/// Something happened that needs a reason.
#[derive(Debug, Clone)]
struct Event {
    /// It happened between these two.
    from: Nanos,
    now: Nanos,
    /// Whose sound it was, or nobody's.
    channel: Option<Channel>,
    /// How much of the sound it was, in frames.
    size: f64,
    /// The reserve of this player was still short of so many frames.
    short: f64,
    what: String,
}

/// Something that should have been heard was silent.
#[derive(Debug, Clone, Copy)]
struct Gap {
    /// The channel, or the whole room.
    channel: Option<Channel>,
    from: Nanos,
    to: Nanos,
    frames: u64,
}

/// What was heard at one moment. It counts until the next one.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sounds {
    /// There is a mixer, and its card asks it for blocks.
    there: bool,
    /// The outputs are open.
    open: bool,
    plays: [bool; 2],
    /// The hands have the slider of this channel and the main volume up.
    up: [bool; 2],
}

/// The delay of one player within one second of the set: how far it was from the line, all blocks together.
#[derive(Debug, Clone, Copy, Default)]
struct Second {
    sum: f32,
    blocks: u16,
    worst: f32,
    /// When it was so far.
    at: Nanos,
}

/// What the judge knows about one mixer program while it runs.
#[derive(Debug)]
struct Life {
    /// The moment at which its clock was 0.
    zero: Nanos,
    players: [Player; 2],
    told: [f32; Control::ALL.len()],
    /// The last block that was made, on the clock of the set.
    filled: Option<Nanos>,
    /// The last one at all, and its number.
    last: Option<(u64, Nanos)>,
    /// The driver has said that the card is gone, and no block has come since.
    gone: bool,
    /// The first block after the start or after a standstill.
    woke: Nanos,
    /// Frames for which the outputs stay closed, and in which they rise.
    shut: u64,
    /// How far the delay of each player was from its line in the last block in which it played.
    far: [f64; 2],
}

/// Where a hand has a control, and since when.
#[derive(Debug, Clone, Copy)]
struct Hand {
    value: f32,
    since: Nanos,
}

/// The way of the numbers of one player, also over several mixers.
#[derive(Debug, Default)]
struct Numbers {
    expected: Option<u64>,
    pulse: Pulse,
    pieces: u64,
    /// When the last one was given to the reserve, and when one came at all.
    last: Nanos,
    came: Nanos,
    /// The player was started, or something of it has come.
    known: bool,
    /// Only silence has come from it since this moment.
    hushed: Option<Nanos>,
}

#[derive(Debug)]
pub struct Judge {
    rate: u32,
    blocks: Blocks,
    failures: Vec<Failure>,
    /// When the computer stood still, and nothing of the set was the reason: from, to, in seconds.
    stood: Vec<(f64, f64)>,
    until: Option<Nanos>,
    /// When blocks of the card weren't made, and how many frames that were.
    left_out: Vec<(Nanos, u64)>,
    /// The same with the time in which there was no mixer: from the last block to the next one.
    absent: Vec<(Nanos, Nanos, u64)>,
    /// How many blocks were made, and when the last one was. Before the first one, when the first mixer started.
    made: u64,
    last_block: Option<Nanos>,
    copies: Copies,
    direct: Direct,
    sound_is: Heard,
    wrong: Option<Wrong>,
    life: Option<Life>,
    hands: [Option<Hand>; Control::ALL.len()],
    numbers: [Numbers; 2],
    /// When a deck must be playing something, and when nothing but silence came from it for long.
    plays: Vec<(Channel, Nanos, Nanos)>,
    hushed: Vec<(Channel, Nanos, Nanos)>,
    /// When each player program was started.
    starts: Vec<(Channel, Nanos)>,
    /// From one piece to the next one, when that took long.
    away: Vec<(Channel, Nanos, Nanos)>,
    /// The gap that lasts now: of the room, of A and of B.
    gaps_now: [Option<Gap>; 3],
    gaps: Vec<Gap>,
    /// When something else began to be heard, and what the mixer said.
    sounds: Vec<(Nanos, Sounds)>,
    says: Vec<(Nanos, Card, [State; 2])>,
    /// When somebody looked last at what it says, and the times in which nobody did.
    looked: Option<Nanos>,
    unseen: Vec<(Nanos, Nanos)>,
    delays: [Vec<Second>; 2],
    /// Each block that was too far from its line, and how far. A second only knows the worst one.
    strays: [Vec<(Nanos, f32)>; 2],
    memory: Vec<(Nanos, u64)>,
    memory_moves: u64,
    alone: Found,
    place: Found,
    unheard: Found,
    /// Sounds that began with another delay, how many began, and how far from their line at most, in frames.
    other_delay: Found,
    begun: u64,
    farthest: f64,
    /// Pieces that aren't what the player made, and how many were compared with that.
    changed: Found,
    looked_at_pieces: u64,
    gate: Found,
    old_hands: Found,
    jumps: Vec<Event>,
    waits: Vec<Event>,
    stops: Vec<Event>,
    late_hands: Vec<Event>,
    turns: Vec<(Control, f32)>,
    compared: [u64; 2],
    /// Frames in which each player had to be heard in the room, and was.
    heard: [u64; 2],
    end: Nanos,
}

/// So long may the first mixer need until its card asks for the first block.
const STARTS: Nanos = 1_000_000_000;
/// The program stood still when nothing ran for this long (rule 117).
const STOOD_STILL: Nanos = 100_000_000;
/// The mixer notices by itself that its card was away after this time (rule 113).
const LOST_CARD: Nanos = 200_000_000;
/// A player sends a piece every 5 ms. After so long without one, something must have failed.
const AWAY: Nanos = 100_000_000;
/// Somebody looks at what the mixer says at least twenty times a second. After so long, perhaps nobody did.
const UNSEEN: Nanos = 200_000_000;
/// So many frames may the first delay of a sound be from its line (rule 103). It is calculated, so nothing makes it vary.
const BEGINS: f64 = 5.0;
/// Quieter than -80 dB is silence. No song of a set is silent for so long.
const HUSH: f32 = 1e-4;
const HUSHED: Nanos = 2_000_000_000;
/// So long may a hand need until the mixer has heard it. Within that time, nothing can be said about who is right.
const HAND: Nanos = 250_000_000;

fn at(control: Control) -> usize {
    Control::ALL.iter().position(|one| *one == control).unwrap_or_default()
}

fn index(channel: Channel) -> usize {
    usize::from(channel == Channel::B)
}

impl Judge {
    /// `rate` and `blocks` are the ones that the mixer program was started with.
    pub fn new(rate: u32, blocks: Blocks) -> Judge {
        Judge::with(rate, blocks, None, false)
    }

    /// The same for a mixer with this fault inside. The copies of the judge have it too, so that a check finds what is wrong
    /// with it, and not only that it isn't the right mixer. `quick` uses three threads in place of one.
    pub fn with(rate: u32, blocks: Blocks, wrong: Option<Wrong>, quick: bool) -> Judge {
        Judge {
            rate,
            blocks,
            failures: Vec::new(),
            stood: Vec::new(),
            until: None,
            left_out: Vec::new(),
            absent: Vec::new(),
            made: 0,
            last_block: None,
            copies: Copies::start(rate, wrong.clone(), quick),
            direct: Direct::new(rate),
            sound_is: Heard::default(),
            wrong,
            life: None,
            hands: [None; Control::ALL.len()],
            numbers: Default::default(),
            plays: Vec::new(),
            hushed: Vec::new(),
            starts: Vec::new(),
            away: Vec::new(),
            gaps_now: [None; 3],
            gaps: Vec::new(),
            sounds: Vec::new(),
            says: Vec::new(),
            looked: None,
            unseen: Vec::new(),
            delays: Default::default(),
            strays: Default::default(),
            memory: Vec::new(),
            memory_moves: 10_000_000,
            alone: Found::default(),
            place: Found::default(),
            unheard: Found::default(),
            other_delay: Found::default(),
            begun: 0,
            farthest: 0.0,
            changed: Found::default(),
            looked_at_pieces: 0,
            gate: Found::default(),
            old_hands: Found::default(),
            jumps: Vec::new(),
            waits: Vec::new(),
            stops: Vec::new(),
            late_hands: Vec::new(),
            turns: Vec::new(),
            compared: [0; 2],
            heard: [0; 2],
            end: 0,
        }
    }

    /// Something went wrong, at these moments. The list decides which gaps have a reason.
    pub fn failure(&mut self, failure: &Failure) {
        self.failures.push(failure.clone());
    }

    /// The players end at this moment, because the set is over. What is silent from then on needs no reason.
    pub fn plays_until(&mut self, end: Nanos) {
        self.until = Some(end);
    }

    /// The computer did nothing between these two moments for a thread that wanted to run. Only a set in real time has that.
    /// A short one costs a block or a piece at most, so it excuses much less than a failure.
    pub fn stood(&mut self, from: Nanos, to: Nanos) {
        remember(&mut self.stood, (from as f64 / 1e9, to as f64 / 1e9));
    }

    /// A mixer program begins. Its own clock was 0 at `now`.
    pub fn mixer_starts(&mut self, now: Nanos) {
        self.mixer_ends(now);
        self.last_block.get_or_insert(now);
        self.copies.mixer();
        self.direct = Direct::new(self.rate);
        self.life = Some(Life {
            zero: now,
            players: [0, 1].map(|_| Player::new(self.rate, self.blocks, self.wrong.clone())),
            told: [f32::NAN; Control::ALL.len()],
            filled: None,
            last: None,
            gone: false,
            woke: now,
            shut: 0,
            far: [0.0; 2],
        });
    }

    /// It is over.
    pub fn mixer_ends(&mut self, now: Nanos) {
        self.end = self.end.max(now);
        let Some(life) = self.life.take() else { return };
        for (all, player) in self.compared.iter_mut().zip(&life.players) {
            *all += player.compared;
        }
        self.nobody_there(now);
        // The silence begins after the last block, and goes on until the first one of the next mixer.
        let from = life.last.map_or(now, |(_, last)| last);
        self.silent(None, from, 0);
        for c in Channel::ALL {
            self.silent(Some(c), from, 0);
        }
    }

    /// A player program was started, whether or not the mixer ever hears of it. From now on it has to be there.
    pub fn player_starts(&mut self, channel: Channel, now: Nanos) {
        remember(&mut self.starts, (channel, now));
        let numbers = &mut self.numbers[index(channel)];
        if !std::mem::replace(&mut numbers.known, true) {
            (numbers.last, numbers.came) = (now, now);
        }
    }

    /// This deck plays between these moments, as whoever wrote the script knows. So silence that it sends is a mistake.
    pub fn plays(&mut self, channel: Channel, from: Nanos, to: Nanos) {
        remember(&mut self.plays, (channel, from, to));
    }

    /// The mixer has read the first words of a new connection, and has called `Receiver::begin`.
    pub fn connects(&mut self, channel: Channel, rate: u32, _now: Nanos) {
        if let Some(life) = &mut self.life {
            life.players[index(channel)].connects(rate);
        }
    }

    /// The mixer has read this piece. When its outputs are closed for long, nobody empties the reserve. Then there is no room
    /// for the piece, and this is all that happens with it. Otherwise [`Judge::piece`] comes next, and nobody needs this.
    pub fn comes(&mut self, channel: Channel, sound: &[Frame], now: Nanos) {
        let numbers = &mut self.numbers[index(channel)];
        let before = std::mem::replace(&mut numbers.came, now);
        if std::mem::replace(&mut numbers.known, true) && now.saturating_sub(before) > AWAY {
            remember(&mut self.away, (channel, before, now));
        }
        if sound.as_flattened().iter().all(|x| x.abs() < HUSH) {
            numbers.hushed.get_or_insert(now);
        } else if let Some(since) = numbers.hushed.take().filter(|since| now - since > HUSHED) {
            remember(&mut self.hushed, (channel, since, now));
        }
    }

    /// The mixer has called `Receiver::piece` with this number, this sound and this moment.
    pub fn piece(&mut self, channel: Channel, number: u64, sound: &[Frame], now: Nanos) {
        self.comes(channel, sound, now);
        let numbers = &mut self.numbers[index(channel)];
        numbers.pieces += 1;
        // What is missing before this piece was lost at some time since the last one.
        let before = std::mem::replace(&mut numbers.last, now);
        let event = |from, size, what| Event { from, now, channel: Some(channel), size, short: 0.0, what };
        match numbers.expected {
            Some(expected) if expected != number => {
                let what = event(
                    before,
                    number.abs_diff(expected) as f64,
                    format!("{:?}: {number} in place of {expected}", channel),
                );
                remember(&mut self.jumps, what);
                if number < expected {
                    // A new life of this player begins to count again.
                    numbers.pulse = Pulse::default();
                }
            }
            _ => (),
        }
        let end = number + sound.len() as u64;
        numbers.expected = Some(end);
        let moved = numbers.pulse.see(end, now, self.rate);
        // 2 ms, and what two clocks do meanwhile: 300 millionths, because each one may be 150 wrong. In a second that is next to
        // nothing, but no pieces may have come for a minute. A player can't run ahead either.
        let rate = f64::from(self.rate);
        let most = |from: Nanos| rate / 500.0 + now.saturating_sub(from) as f64 / 1e9 * rate * 300e-6;
        if let Some((moved, from)) = moved.filter(|(moved, from)| moved.abs() > most(*from)) {
            remember(
                &mut self.waits,
                event(from, moved.abs(), format!("{channel:?} is {moved:.0} frames later than a second before")),
            );
        }
        if let Some(life) = &mut self.life {
            life.players[index(channel)].piece(number, sound, now - life.zero);
        }
    }

    /// Whoever knows what the player really made says whether this piece is it, number by number. Without that, nothing is
    /// said about it.
    pub fn made(&mut self, channel: Channel, number: u64, same: bool, now: Nanos) {
        self.looked_at_pieces += 1;
        if !same {
            self.changed.add(now, || format!("another sound in the piece {number} of {channel:?}"));
        }
    }

    /// The connection is over, and the mixer has called `Receiver::end`.
    pub fn ends(&mut self, channel: Channel, _now: Nanos) {
        if let Some(life) = &mut self.life {
            life.players[index(channel)].ends();
        }
    }

    /// A hand has moved a control, whether or not the mixer can hear it now.
    pub fn turn(&mut self, control: Control, value: f32, now: Nanos) {
        let hand = &mut self.hands[at(control)];
        if hand.is_none_or(|hand| hand.value.to_bits() != value.to_bits()) {
            *hand = Some(Hand { value, since: now });
        }
    }

    /// The driver has said that the card is gone.
    pub fn card_gone(&mut self, _now: Nanos) {
        if let Some(life) = &mut self.life {
            life.gone = true;
        }
    }

    /// Whether the hands have the slider of each channel and the main volume up.
    fn up(&self) -> [bool; 2] {
        let up = |control| self.hands[at(control)].is_some_and(|hand| !is_off(hand.value));
        Channel::ALL.map(|c| up(Control::Slider(c)) && up(Control::Main))
    }

    /// Nothing asks the mixer for blocks any more, since this moment.
    fn nobody_there(&mut self, since: Nanos) {
        self.sound(since, Sounds { there: false, open: false, plays: [false; 2], up: self.up() });
    }

    fn sound(&mut self, now: Nanos, sounds: Sounds) {
        if self.sounds.last().is_none_or(|(_, before)| *before != sounds) {
            remember(&mut self.sounds, (now, sounds));
        }
    }

    /// This one is silent for so many frames more.
    fn silent(&mut self, channel: Option<Channel>, now: Nanos, frames: u64) {
        let place = channel.map_or(0, |c| 1 + index(c));
        let gap = self.gaps_now[place].get_or_insert(Gap { channel, from: now, to: now, frames: 0 });
        gap.frames += frames;
        gap.to = now;
    }

    /// This one is heard again, or nobody wants to hear it.
    fn heard(&mut self, channel: Option<Channel>) {
        if let Some(gap) = self.gaps_now[channel.map_or(0, |c| 1 + index(c))].take().filter(|gap| gap.frames > 0) {
            remember(&mut self.gaps, gap);
        }
    }

    /// Block `number` of the card was made. The numbers follow each other within one mixer program, and one that is missing
    /// was silent. `now` is the moment that the desk got, `made` what it said, `inside` its mixer afterwards, and `out` what
    /// the card has got: four numbers for each frame.
    pub fn block(&mut self, number: u64, now: Nanos, made: Made, inside: &LiveMixer, out: &[f32]) {
        let Some(mut life) = self.life.take() else { return };
        self.end = self.end.max(now);
        let n = out.len() / OUTS;
        let up = self.up();

        // Blocks that nobody made. Before the first one of a mixer, the time counts.
        let left_out = match life.last {
            Some((last, _)) => number.saturating_sub(last + 1) * n as u64,
            None => self.gaps_now[0].map_or(0, |gap| {
                let frames = now.saturating_sub(gap.from) as f64 * f64::from(self.rate) / 1e9;
                (frames as u64).saturating_sub(n as u64)
            }),
        };
        if left_out > 0 && life.last.is_some() {
            remember(&mut self.left_out, (now, left_out));
        }
        let before = self.last_block.replace(now).unwrap_or(now);
        let since = now.saturating_sub(before);
        let absent = match life.last {
            Some(_) => left_out,
            None => ((since as f64 * f64::from(self.rate) / 1e9) as u64).saturating_sub(n as u64),
        };
        // The very first block may take as long as the program needs to start.
        if absent > 0 && (self.made > 0 || since > STARTS) {
            remember(&mut self.absent, (before, now, absent));
        }
        if absent > 0 && since > STOOD_STILL {
            self.nobody_there(before);
        }
        self.made += 1;
        let stood_still = life.last.is_none_or(|(_, last)| now.saturating_sub(last) > STOOD_STILL);
        if stood_still {
            life.woke = now;
            if made.open {
                self.gate.add(now, || "open in the first block after a start or a standstill".into());
            }
        }
        life.last = Some((number, now));

        let mut sounds = Sounds { there: true, open: made.open && !made.stale, plays: [false; 2], up };
        let mut missing = [n; 2];
        if made.open {
            let again = made.first || life.gone || life.filled.is_some_and(|last| now.saturating_sub(last) > LOST_CARD);
            (life.filled, life.gone) = (Some(now), false);
            if again {
                life.shut = u64::from(self.rate * 40 / 1000);
                life.players.iter_mut().for_each(Player::rest);
            }
            self.turns.clear();
            for ((control, value), told) in inside.told().zip(&mut life.told) {
                if value.to_bits() != told.to_bits() {
                    *told = value;
                    self.turns.push((control, value));
                }
            }
            self.look_at_hands(&life, now);

            let channels = inside.channels().map(|sound| &sound[..n]);
            let told = |control| life.told[at(control)];
            let main = told(Control::Main);
            for (i, c) in Channel::ALL.into_iter().enumerate() {
                let player = &mut life.players[i];
                let seen = player.block(channels[i], now - life.zero, &mut self.alone, &mut self.place, now);
                sounds.plays[i] = seen.playing;
                missing[i] = seen.missing;
                if seen.ended || seen.faded {
                    let what = if seen.ended { "has ended" } else { "began to fade" };
                    let what = format!("{c:?} {what}");
                    remember(
                        &mut self.stops,
                        Event { from: now, now, channel: Some(c), size: 0.0, short: -life.far[i], what },
                    );
                }
                if let Some(far) = seen.began {
                    self.begun += 1;
                    self.farthest = self.farthest.max(far.abs());
                    if far.abs() > BEGINS {
                        self.other_delay.add(now, || format!("{c:?} begins {far:.0} frames from its line"));
                    }
                }
                if let Some(far) = seen.far {
                    life.far[i] = far;
                    if (far as f32).abs() > end::FAR {
                        remember(&mut self.strays[i], (now, far as f32));
                    }
                    let second = (now / 1_000_000_000) as usize;
                    let all = &mut self.delays[i];
                    if all.len() <= second && second < MOST {
                        all.resize(second + 1, Second::default());
                    }
                    if let Some(second) = all.get_mut(second) {
                        second.sum += far as f32;
                        second.blocks = second.blocks.saturating_add(1);
                        if (far as f32).abs() > second.worst.abs() {
                            (second.worst, second.at) = (far as f32, now);
                        }
                    }
                }
                // Only when nothing in the mixer can make it silent, and nothing has just begun.
                let knobs = [Control::Gain(c), Control::Low(c), Control::Mid(c), Control::High(c)];
                let clear = knobs.into_iter().all(|knob| told(knob) > -0.5) && told(Control::Filter(c)).abs() < 0.5;
                let wet = [Control::EchoAmount, Control::ReverbAmount].into_iter().any(|amount| told(amount) > 0.6);
                let slider = told(Control::Slider(c));
                if seen.loud && seen.missing == 0 && life.shut == 0 && clear && !wet && slider > 0.1 && main > 0.1 {
                    let hears = |since: Option<Hand>| since.is_none_or(|hand| now > hand.since + HAND);
                    if hears(self.hands[at(Control::Slider(c))]) && hears(self.hands[at(Control::Main)]) {
                        let peak = out
                            .as_chunks::<OUTS>()
                            .0
                            .iter()
                            .fold(0.0_f32, |peak, x| peak.max(x[0].abs()).max(x[1].abs()));
                        if peak < 1e-9 && !made.stale {
                            self.unheard.add(now, || {
                                format!(
                                    "{c:?} sends, its slider is at {slider}, and the room has {peak:e}, {:?} from its line",
                                    seen.far
                                )
                            });
                        } else {
                            self.heard[i] += n as u64;
                        }
                    }
                }
            }
            let head = Head { now, frames: n, turns: 0, again, stale: made.stale };
            self.copies.block(head, &self.turns, channels, out);
            self.direct.block(head, &self.turns, channels, out, &mut self.sound_is);
        } else if let Some(frame) = out.iter().position(|x| *x != 0.0) {
            self.gate.add(now, || format!("the outputs are closed, and number {frame} isn't 0"));
        }

        // Who should have been heard, and wasn't. Before a player was started, nobody misses it.
        let shut = (life.shut as usize).min(n);
        life.shut -= shut as u64;
        let known = [0, 1].map(|i| self.numbers[i].known);
        let closed = !sounds.open;
        let mut room = None::<usize>;
        for (i, c) in Channel::ALL.into_iter().enumerate() {
            if !(up[i] && known[i]) {
                self.heard(Some(c));
                continue;
            }
            let silent = if closed { n } else { missing[i].max(shut) };
            self.goes_on(Some(c), now, left_out, silent, n);
            room = Some(room.map_or(silent, |least| least.min(silent)));
        }
        match room {
            Some(silent) => self.goes_on(None, now, left_out, silent, n),
            None => self.heard(None),
        }
        self.sound(now, sounds);
        self.life = Some(life);
    }

    /// One block of the room or of one channel, of which the last `silent` frames are missing.
    fn goes_on(&mut self, channel: Option<Channel>, now: Nanos, left_out: u64, silent: usize, n: usize) {
        if left_out > 0 {
            self.silent(channel, now, left_out);
        }
        if silent < n {
            self.heard(channel);
        }
        if silent > 0 {
            self.silent(channel, now, silent as u64);
        }
    }

    /// Whether the controls are where the hands have them. Right after a standstill there is no excuse: that is what the
    /// mixer has asked for.
    fn look_at_hands(&mut self, life: &Life, now: Nanos) {
        for ((control, told), hand) in Control::ALL.into_iter().zip(life.told).zip(&self.hands) {
            let Some(hand) = hand.filter(|hand| (hand.value - told).abs() > 1e-6 * told.abs().max(1.0)) else {
                continue;
            };
            let what = || format!("{control:?} is at {told}, and the hand at {}", hand.value);
            if hand.since < life.woke && now.saturating_sub(life.woke) < HAND {
                self.old_hands.add(now, what);
            } else if now > hand.since + HAND {
                let event = Event { from: hand.since, now, channel: None, size: 0.0, short: 0.0, what: what() };
                // Once for each hand is enough.
                if self.late_hands.last().is_none_or(|last| last.what != event.what) {
                    remember(&mut self.late_hands, event);
                }
            }
        }
    }

    /// What the mixer says about itself, as often as somebody looks. Nobody needs to call it, but without it nothing is known
    /// about how soon it says that something is wrong.
    pub fn says(&mut self, now: Nanos, view: &View) {
        self.looks(now, view.card, view.players.map(|player| player.state));
    }

    fn looks(&mut self, now: Nanos, card: Card, states: [State; 2]) {
        if let Some(last) = self.looked.replace(now).filter(|last| now.saturating_sub(*last) > UNSEEN) {
            remember(&mut self.unseen, (last, now));
        }
        if self.says.last().is_none_or(|(_, before, others)| (*before, *others) != (card, states)) {
            remember(&mut self.says, (now, card, states));
        }
    }

    /// The memory may move by this much without growing, for example because songs come and go. Otherwise it is 10 MB.
    pub fn memory_may_move(&mut self, bytes: u64) {
        self.memory_moves = bytes;
    }

    /// How many bytes the program that is tested holds now.
    pub fn memory(&mut self, now: Nanos, bytes: u64) {
        remember(&mut self.memory, (now, bytes));
    }
}
