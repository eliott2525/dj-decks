//! What the judge says when the set is over. Only here everything that happened is held against the failures, so it doesn't
//! matter when the judge heard of them.

use super::{Channel, Check, Event, Failure, Found, Gap, Judge, Nanos, Recovery, Second, Sounds, State, Verdict};
use super::{HUSHED, MOMENTS, What, Who, check, index, remember};
use mixer_core::CEILING;
use mixer_live::Card;

/// So long after a failure is over it may still be the reason of something: a new connection, a reserve that fills.
const AFTER: f64 = 1.0;
/// Moments of a real run are written down a little early or late.
const BEFORE: f64 = 0.05;
/// The clock of a player is learned in about ten seconds (rule 102). And when the card stood still for less than the
/// reserve holds, about 20 ms, the mixer reads a thousandth faster until the delay is right again. That needs 20 s.
const LEARNS: usize = 30;
/// What was lost has come back, and so many seconds later the delay is near its line. After so many more it is on it: the
/// mixer goes some frames too far first.
const NEAR: f64 = 2.0;
const SETTLES: f64 = 10.0;
/// How far the delay may be from its line, in frames: in one block, and on average over a minute of the set.
pub(super) const FAR: f32 = 240.0;
const MEAN: f64 = 3.0;
/// In a set of so many seconds there must have been something to look at.
const LONG_SET: f64 = 1800.0;
/// The longest time until everything is back, in seconds. A player looks for the mixer every 0.05 s, and its reserve needs
/// 0.02 s. The worst one of 2,000 failures needed 0.09 s.
const BACK: f64 = 0.3;
/// The longest time until the mixer says what is missing. A card that only stops asking is noticed after 0.2 s (rule 113),
/// and the words come twenty times a second, or a little later when the computer is busy.
const SAID: f64 = 0.4;

/// The players say goodbye a little before the end of the set.
const ENDS: Nanos = 100_000_000;
/// And the mixer ends within so much of it.
const OVER: Nanos = 500_000_000;
/// With so many frames less in reserve than there should be, a player can bear only half of what it usually can.
const SHORTER: f64 = 240.0;
const REFILLS: Nanos = 20_000_000_000;
/// A computer with other programs lets a thread wait for 2 or 3 ms more than once a second. So that excuses very little: a
/// silence of three blocks of the card, right beside it. The mixer is asked fifty times a second for how long it waited.
const SHORT: f64 = 0.0081;
const BESIDE: f64 = 0.03;
/// A piece is only lost when a player or its cable waits for longer than this. It can be seen so much later.
const LONG: f64 = 0.004;
const LATER: f64 = 0.3;

/// What a failure can be the reason of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Of {
    /// A piece of this player that didn't come, or a sound of it that ended.
    Loss(Channel),
    /// Silence of one channel or of the room.
    Silence(Option<Channel>),
    /// This player is later than it was.
    Behind(Channel),
    /// The card got nothing from the mixer.
    Block,
    /// The mixer isn't where the hands are.
    Hands,
}

impl Of {
    /// Whether it can be missing because this player has only just started.
    fn is_of(self, channel: Channel) -> bool {
        match self {
            Of::Loss(c) => c == channel,
            Of::Silence(c) => c.is_none_or(|c| c == channel),
            Of::Behind(_) | Of::Hands | Of::Block => false,
        }
    }
}

fn explains(what: What, of: Of) -> bool {
    use What::{Busy, Cable, CardStalls, Crash, Disk, Freeze, Hands, Stick};
    let everybody = matches!(what, Busy | Crash(Who::Mixer) | Freeze(Who::Mixer));
    match of {
        Of::Loss(c) => {
            let own = matches!(what, Crash(Who::Player(x)) | Freeze(Who::Player(x)) | Cable(x) if x == c);
            everybody || own || matches!(what, What::Card | CardStalls)
        }
        Of::Silence(c) => {
            let own = |x: Channel| c.is_none_or(|c| c == x);
            let player = matches!(what, Crash(Who::Player(x)) | Freeze(Who::Player(x)) | Cable(x) if own(x));
            everybody || player || !matches!(what, Crash(_) | Freeze(_) | Cable(_) | Stick(_) | Disk)
        }
        Of::Behind(c) => what == Busy || matches!(what, Crash(Who::Player(x)) | Freeze(Who::Player(x)) if x == c),
        Of::Hands => everybody || what == Hands,
        Of::Block => everybody || matches!(what, What::Card | CardStalls),
    }
}

fn seconds(now: Nanos) -> f64 {
    now as f64 / 1e9
}

/// `1:02:03.456`, as a person reads a long set.
pub(super) fn clock(now: Nanos) -> String {
    let all = now / 1_000_000;
    format!("{}:{:02}:{:02}.{:03}", all / 3_600_000, all / 60_000 % 60, all / 1000 % 60, all % 1000)
}

impl Found {
    fn check(&self, what: &'static str, measured: String) -> Check {
        if self.count == 0 {
            return Check { what, right: true, measured, at: Vec::new(), lasts: Vec::new() };
        }
        let first: Vec<String> = self.first.iter().map(|(now, what)| format!("at {} {what}", clock(*now))).collect();
        let (at, lasts) = self.moments.iter().map(|(now, lasts)| (seconds(*now), *lasts)).unzip();
        Check { what, right: false, measured: format!("{} times, {}", self.count, first.join("; ")), at, lasts }
    }
}

fn frames(time: Nanos, rate: u32) -> u64 {
    (seconds(time) * f64::from(rate)) as u64
}

fn hours(frames: u64, rate: u32) -> String {
    format!("{:.2} minutes", frames as f64 / f64::from(rate) / 60.0)
}

impl Judge {
    fn is_explained(&self, from: Nanos, to: Nanos, of: Of) -> bool {
        self.failures.iter().any(|failure| {
            explains(failure.what, of)
                && seconds(to) >= failure.at - BEFORE
                && seconds(from) <= failure.at + failure.lasts + AFTER
        })
    }

    /// From when on this silence has no reason any more.
    fn without_reason(&self, gap: &Gap) -> Option<f64> {
        self.since_when(gap.from, gap.to, self.long(gap), Of::Silence(gap.channel))
    }

    /// From when on something that is missing has no reason any more. The failures may follow each other, but what goes on
    /// after the last of them never came back. All of it together was `long`, in seconds.
    fn since_when(&self, from: Nanos, to: Nanos, long: f64, of: Of) -> Option<f64> {
        let (mut from, to) = (seconds(from), seconds(to));
        // The failures are in no order here, so it looks again as long as one of them explains more.
        loop {
            let these = self.failures.iter().filter(|one| explains(one.what, of));
            let now = these.filter(|one| one.at - BEFORE <= from).map(|one| one.at + one.lasts + AFTER);
            // Nobody can hear a player before it was there for a moment.
            let starts = self.starts.iter().map(|(c, now)| (c, seconds(*now)));
            let starts = starts.filter(|(c, now)| now - BEFORE <= from && of.is_of(**c)).map(|(_, now)| now + AFTER);
            let until = now.chain(starts).fold(from, f64::max);
            if until >= to {
                return None;
            }
            if until == from {
                if long <= SHORT && self.stood_still(from, to, 0.0, BESIDE) {
                    return None;
                }
                return Some(from);
            }
            from = until;
        }
    }

    /// Whether a thread had to wait for so long around then.
    fn stood_still(&self, from: f64, to: f64, long: f64, around: f64) -> bool {
        self.stood
            .iter()
            .any(|(begun, ended)| ended - begun >= long - 1e-6 && to >= begun - around && from <= ended + around)
    }

    /// The events without a reason, and how many had one.
    fn events(&self, events: &[Event], of: impl Fn(Option<Channel>) -> Of) -> (Found, usize) {
        let mut found = Found::default();
        for event in events {
            let of = of(event.channel);
            let over = matches!(of, Of::Loss(_)) && self.until.is_some_and(|until| event.now + ENDS >= until);
            // A short standstill costs two pieces of 256 at most, and nothing that a hand does.
            // When a player came back a little too late, its reserve needs up to 20 s until it is full again. Until then, less
            // than 10 ms are enough for a fade.
            let begun = event.from.saturating_sub(if event.short > SHORTER { REFILLS } else { 0 });
            if over || self.is_explained(begun, event.now, of) {
                continue;
            }
            let (from, now) = (seconds(event.from), seconds(event.now));
            if of == Of::Hands || event.size > 512.0 || !self.stood_still(from, now, LONG, LATER) {
                found.add(event.now, || event.what.clone());
            }
        }
        let with_reason = events.len() - found.count as usize;
        (found, with_reason)
    }

    /// The set is over.
    pub fn finish(mut self) -> Verdict {
        let over = self.until.unwrap_or(self.end);
        if let Some(last) = self.last_block.filter(|last| over.saturating_sub(*last) > OVER) {
            // Its card asked for nothing until the end.
            remember(&mut self.absent, (last, over, frames(over - last, self.rate)));
            self.nobody_there(last);
        }
        for c in Channel::ALL {
            let numbers = &self.numbers[index(c)];
            if numbers.known && over.saturating_sub(numbers.came) > OVER {
                remember(&mut self.away, (c, numbers.came, over));
            }
        }
        for (numbers, c) in self.numbers.iter().zip(Channel::ALL) {
            self.hushed.extend(numbers.hushed.map(|since| (c, since, over)));
        }
        self.mixer_ends(self.end);
        // Who is still silent has never come back. After the end of the players that is as it should be.
        let until = self.until.unwrap_or(self.end).saturating_sub(ENDS);
        self.gaps.extend(std::mem::take(&mut self.gaps_now).into_iter().flatten().filter(|gap| gap.frames > 0));
        self.gaps.retain(|gap| gap.from < until);
        self.gaps.iter_mut().for_each(|gap| gap.to = gap.to.min(until));
        let copies = std::mem::replace(&mut self.copies, super::Copies::start(self.rate, None, false)).finish();
        let rate = self.rate;
        let time = |frames| hours(frames, rate);
        let mut checks = vec![
            self.look_at_blocks(),
            copies.bits.check(check::BITS, format!("the same in every bit, {}", time(copies.frames))),
            self.look_at_sound(),
            copies.leaks.check(
                check::LEAK,
                format!(
                    "not one bit, A closed for {}, B for {}, {} twins",
                    time(copies.looked[0]),
                    time(copies.looked[1]),
                    copies.twins
                ),
            ),
            copies.ears_in_room.check(
                check::EARS,
                format!("not one bit, {} with both sliders open and the rest above", time(copies.looked[2])),
            ),
            copies.room_in_ears.check(check::CUE, format!("not one bit, {}", time(copies.looked[3]))),
            copies.not_zero.check(
                check::ZERO,
                format!("exactly 0, the room {}, the headphones {}", time(copies.zeros[0]), time(copies.zeros[1])),
            ),
            copies.loud.check(check::LOUD, format!("{} at most, and {CEILING} is allowed", copies.loudest)),
            copies.limiter.check(
                check::LIMITER,
                format!("at work for {} in the room, {} in the headphones", time(copies.held[0]), time(copies.held[1])),
            ),
            self.alone.check(check::ALONE, "the same in every bit as without the other one".into()),
        ];

        let mut place =
            self.place.check(check::PLACE, format!("compared {} times", self.compared[0] + self.compared[1]));
        if place.right && self.compared == [0; 2] {
            (place.right, place.measured) = (false, "never compared".into());
        }
        checks.push(place);
        checks.push(self.look_at_arrivals());
        checks.extend(self.look_at_silent_decks());
        if self.looked_at_pieces > 0 {
            let all = format!("every number of {} pieces", self.looked_at_pieces);
            checks.push(self.changed.check(check::MADE, all));
        }
        let pieces = self.numbers[0].pieces + self.numbers[1].pieces;
        let loss = |c: Option<Channel>| Of::Loss(c.unwrap_or(Channel::A));
        let (found, reason) = self.events(&self.jumps, loss);
        checks.push(found.check(check::PIECES, format!("{pieces} pieces, {reason} jumps with a reason")));
        let (found, reason) = self.events(&self.waits, |c| Of::Behind(c.unwrap_or(Channel::A)));
        checks.push(found.check(check::WAITS, format!("{reason} times later than before, all with a reason")));
        let (found, reason) = self.events(&self.stops, loss);
        checks.push(found.check(check::STOPS, format!("{reason} ends, all with a reason")));

        let mut found = Found::default();
        let mut silent = 0;
        for gap in &self.gaps {
            if let Some(since) = self.without_reason(gap) {
                let who = gap.channel.map_or("the room".into(), |c| format!("{c:?}"));
                let all = since == seconds(gap.from);
                let long = if all { self.long(gap) } else { seconds(gap.to) - since } * 1000.0;
                found.add_long((since * 1e9) as Nanos, long / 1000.0, || format!("{who} for {long:.1} ms"));
            } else if gap.channel.is_none() {
                silent += gap.frames;
            }
        }
        let silent = silent as f64 / f64::from(rate);
        checks.push(found.check(check::SILENCE, format!("{silent:.1} s of silence, all with a reason")));
        checks.push(
            self.unheard.check(check::HEARD, format!("A for {}, B for {}", time(self.heard[0]), time(self.heard[1]))),
        );
        let begun = format!("{} began, {:.1} frames from the line at most", self.begun, self.farthest);
        checks.push(self.other_delay.check(check::RETURNS, begun));
        checks.extend(self.look_at_delays());
        checks.push(self.gate.check(check::GATE, "always".into()));
        let (mut found, reason) = self.events(&self.late_hands, |_| Of::Hands);
        found.count += self.old_hands.count;
        found.first.extend(self.old_hands.first.iter().take(3).cloned());
        found.moments.extend(&self.old_hands.moments);
        found.moments.truncate(MOMENTS);
        checks.push(found.check(check::HANDS, format!("within 0.25 s, and {reason} times later with a reason")));

        let mut failures: Vec<Recovery> = self.failures.iter().map(|failure| self.recovery(failure)).collect();
        for gap in self.gaps.iter().filter(|gap| gap.channel.is_none()) {
            if let Some(place) = self.whose(gap) {
                failures[place].lost += self.long(gap);
            }
        }
        let slow: Vec<&Recovery> = failures.iter().filter(|one| one.back.is_some_and(|back| back > BACK)).collect();
        let slowest = failures.iter().filter_map(|one| one.back).fold(0.0, f64::max);
        checks.push(Check {
            what: check::RECOVERY,
            right: slow.is_empty(),
            measured: match slow.first() {
                None => format!("{} failures, {slowest:.3} s at most", failures.len()),
                Some(one) => {
                    let when = clock((one.failure.at * 1e9) as Nanos);
                    format!("{} times too late, first {:?} at {when}: {slowest:.3} s", slow.len(), one.failure.what)
                }
            },
            at: slow.iter().map(|one| one.failure.at + one.failure.lasts).take(MOMENTS).collect(),
            lasts: slow.iter().filter_map(|one| one.back).take(MOMENTS).collect(),
        });
        checks.push(self.look_at_words());
        checks.extend(self.look_at_memory());
        Verdict { checks, failures }
    }

    /// Whoever counts the blocks must also count the ones that never came. The judge only sees what the mixer makes, so a
    /// mixer that has stopped for ever would look as if the set were over.
    fn look_at_blocks(&self) -> Check {
        let (mut found, mut with_reason) = (Found::default(), 0);
        for (from, to, missing) in &self.absent {
            let long = *missing as f64 / f64::from(self.rate);
            match self.since_when(*from, *to, long, Of::Block) {
                None => with_reason += missing / self.blocks.card as u64,
                Some(since) => {
                    let long = if since > seconds(*from) { seconds(*to) - since } else { long };
                    found.add_long((since * 1e9) as Nanos, long, || format!("none for {:.1} ms", long * 1000.0));
                }
            }
        }
        let mut check = found.check(check::BLOCKS, format!("{} made, {with_reason} missing with a reason", self.made));
        if self.made == 0 {
            (check.right, check.measured) = (false, "not a single one was made".into());
        }
        check
    }

    /// A player that was started must be there until it fails, also while its slider is closed.
    fn look_at_arrivals(&self) -> Check {
        let mut found = Found::default();
        for (c, from, to) in &self.away {
            if let Some(since) = self.since_when(*from, *to, seconds(to - from), Of::Loss(*c)) {
                let long = seconds(*to) - since;
                found.add_long((since * 1e9) as Nanos, long, || format!("nothing of {c:?} for {long:.3} s"));
            }
        }
        let reason = self.away.len() - found.count as usize;
        found.check(check::ARRIVES, format!("away {reason} times, all with a reason"))
    }

    fn look_at_sound(&self) -> Check {
        let [room, ears, silent] = self.sound_is.looked.map(|frames| hours(frames, self.rate));
        let measured = format!("the room {room}, the headphones {ears}, and nothing to hear for {silent}");
        let mut check = self.sound_is.found.check(check::SOUND, measured);
        if check.right && self.sound_is.looked[..2].contains(&0) {
            // The knobs were never in the middle.
            check.measured = format!("NOT LOOKED AT everything: {}", check.measured);
            check.right = seconds(self.end) < LONG_SET;
        }
        check
    }

    /// Pieces full of silence are pieces too. Only whoever knows the script can say that there should have been a song in
    /// them. When nobody has told it, there is no such check.
    fn look_at_silent_decks(&self) -> Option<Check> {
        let mut found = Found::default();
        for (c, begun, ended) in &self.plays {
            for (_, from, to) in self.hushed.iter().filter(|(other, ..)| other == c) {
                let (from, to) = ((*from).max(*begun), (*to).min(*ended));
                if to <= from + HUSHED {
                    continue;
                }
                if let Some(since) = self.since_when(from, to, seconds(to - from), Of::Loss(*c)) {
                    let long = seconds(to) - since;
                    found.add_long((since * 1e9) as Nanos, long, || format!("only silence from {c:?} for {long:.1} s"));
                }
            }
        }
        let all = Channel::ALL.map(|c| {
            let its = self.plays.iter().filter(|(other, ..)| *other == c);
            its.map(|(_, from, to)| seconds(to - from)).sum::<f64>() / 60.0
        });
        let measured = format!("A for {:.2} minutes, B for {:.2}", all[0], all[1]);
        (!self.plays.is_empty()).then(|| found.check(check::PLAYS, measured))
    }

    /// The failure to which a silence belongs: of all that explain it, the last one that had begun by then.
    fn whose(&self, gap: &Gap) -> Option<usize> {
        let explains = |failure: &Failure| {
            explains(failure.what, Of::Silence(gap.channel))
                && seconds(gap.to) >= failure.at - BEFORE
                && seconds(gap.from) <= failure.at + failure.lasts + AFTER
        };
        let begun = |failure: &Failure| failure.at <= seconds(gap.from) + BEFORE;
        let these = self.failures.iter().enumerate().filter(|(_, failure)| explains(failure));
        let later = |(_, one): &(usize, &Failure), (_, two): &(usize, &Failure)| {
            begun(one).cmp(&begun(two)).then(if begun(one) {
                one.at.total_cmp(&two.at)
            } else {
                two.at.total_cmp(&one.at)
            })
        };
        these.max_by(later).map(|(place, _)| place)
    }

    fn long(&self, gap: &Gap) -> f64 {
        gap.frames as f64 / f64::from(self.rate)
    }

    /// From when until when the delay of this player comes back, because something was lost. Whether that had a reason isn't
    /// asked here.
    fn comes_back(&self, c: Channel) -> Vec<(f64, f64)> {
        let left_out = self.left_out.iter().map(|(now, frames)| (*now, *now, *frames as f64));
        let behind = self.waits.iter().filter(|event| event.channel == Some(c));
        let mut lost: Vec<_> = left_out.chain(behind.map(|event| (event.from, event.now, event.size))).collect();
        lost.sort_by_key(|(_, now, _)| *now);
        // The delay comes back by a thousandth, 48 frames in a second. The clocks may be 300 millionths apart (rule 102), and then
        // it can be 34. What is lost meanwhile has to wait for that. After more than the reserve holds, about 20 ms, the sound
        // starts again with the right delay.
        let needs = |frames: f64| frames * 1000.0 / 0.7 / f64::from(self.rate);
        let mut back = 0.0_f64;
        let mut until = |now: f64, frames: f64| {
            back = (back.max(now) + needs(frames)).min(now + needs(1000.0));
            back
        };
        lost.into_iter().map(|(from, now, frames)| (seconds(from), until(seconds(now), frames))).collect()
    }

    /// Whether nothing has moved the delay of this player lately. `back` is what [`Judge::comes_back`] says, and so many
    /// seconds `later` it counts again.
    fn is_calm(&self, c: Channel, second: usize, back: &[(f64, f64)], later: f64) -> bool {
        let moment = second as f64;
        !self.says_new(c, second)
            && !back.iter().any(|(from, until)| moment + 1.0 >= *from && moment <= *until + later)
            && !self.failures.iter().any(|failure| {
                let ends = (failure.at + failure.lasts) as usize + LEARNS;
                explains(failure.what, Of::Loss(c)) && (failure.at as usize..=ends).contains(&second)
            })
    }

    /// Whether this player has only begun to play in the last seconds before this one.
    fn says_new(&self, c: Channel, second: usize) -> bool {
        (second.saturating_sub(LEARNS)..second)
            .any(|before| self.delays[index(c)].get(before).is_none_or(|s| s.blocks == 0))
    }

    fn look_at_delays(&self) -> [Check; 2] {
        let (mut far, mut mean) = (Found::default(), Found::default());
        let (mut worst, mut most, mut minutes) = (0.0_f32, 0.0_f64, 0);
        for c in Channel::ALL {
            let all: &[Second] = &self.delays[index(c)];
            let back = self.comes_back(c);
            for (minute, all) in all.chunks(60).enumerate() {
                let (mut sum, mut blocks) = (0.0, 0_u64);
                for (i, second) in all.iter().enumerate() {
                    let place = minute * 60 + i;
                    if second.blocks == 0 || !self.is_calm(c, place, &back, NEAR) {
                        continue;
                    }
                    if self.is_calm(c, place, &back, SETTLES) {
                        sum += f64::from(second.sum);
                        blocks += u64::from(second.blocks);
                    }
                    worst = worst.max(second.worst.abs());
                    for (now, frames) in self.strays_of(c, place, second) {
                        // By how much, as a time: a standstill that is shorter explains nothing.
                        let more = f64::from(frames.abs() - FAR) / f64::from(self.rate);
                        far.add_long(now, more, || format!("{c:?} {frames:.0} frames"));
                    }
                }
                // Half a minute of blocks. In less, the clock of a player may just have changed.
                if blocks * 128 < 30 * u64::from(self.rate) {
                    continue;
                }
                minutes += 1;
                let here = sum / blocks as f64;
                most = most.max(here.abs());
                if here.abs() > MEAN {
                    mean.add(minute as Nanos * 60_000_000_000, || format!("{c:?} {here:.1} frames on average"));
                }
            }
        }
        let mut checks = [
            mean.check(
                check::DELAY,
                format!("{most:.2} frames away at most, on average over each of {minutes} minutes"),
            ),
            far.check(check::RESERVE, format!("{worst:.0} frames away at most in one block")),
        ];
        // In a short set with many failures there may be no calm half minute. A long one that has none says nothing, unless it is
        // the card that misses blocks again and again. Another check asks for the reason of each of them.
        if minutes == 0 {
            let because = !self.left_out.is_empty() && Channel::ALL.into_iter().any(|c| self.has_a_calm_minute(c));
            for check in checks.iter_mut().filter(|check| check.right) {
                check.measured = "NOT LOOKED AT, because it was never calm for half a minute".into();
                check.right = because || seconds(self.end) < LONG_SET;
            }
        }
        checks
    }

    /// Whether the delay of this player would have been calm for half a minute if the card had missed no block.
    fn has_a_calm_minute(&self, c: Channel) -> bool {
        self.delays[index(c)].chunks(60).enumerate().any(|(minute, all)| {
            let calm = all.iter().enumerate().filter(|(i, _)| self.is_calm(c, minute * 60 + i, &[], SETTLES));
            calm.map(|(_, second)| u64::from(second.blocks)).sum::<u64>() * 128 >= 30 * u64::from(self.rate)
        })
    }

    /// The blocks of this second that were too far away. There is only room for so many. After that, each second tells its
    /// worst one.
    fn strays_of(&self, c: Channel, place: usize, second: &Second) -> Vec<(Nanos, f32)> {
        let all = &self.strays[index(c)];
        let from = |place: usize| all.partition_point(|(now, _)| ((now / 1_000_000_000) as usize) < place);
        match &all[from(place)..from(place + 1)] {
            [] if second.worst.abs() > FAR => vec![(second.at, second.worst)],
            some => some.to_vec(),
        }
    }

    fn look_at_memory(&self) -> Option<Check> {
        let (first, last) = (self.memory.first()?.0, self.memory.last()?.0);
        // The least of each part: the judge itself needs more for a moment whenever it makes a twin.
        let part = |from: u64| {
            let quarter = |k: u64| first + (last - first) * k / 4;
            let inside = self.memory.iter().filter(|(now, _)| (quarter(from)..=quarter(from + 1)).contains(now));
            inside.map(|(_, bytes)| *bytes).min().unwrap_or(0)
        };
        // The first quarter still reserves things.
        let (second, last) = (part(1), part(3));
        let mb = |bytes: u64| bytes as f64 / 1e6;
        Some(Check {
            what: check::MEMORY,
            right: last <= second + self.memory_moves,
            measured: format!(
                "{:.1} MB at least in the second quarter, {:.1} MB in the last one",
                mb(second),
                mb(last)
            ),
            at: Vec::new(),
            lasts: Vec::new(),
        })
    }

    fn at(&self, now: f64) -> Option<Sounds> {
        let place = self.sounds.partition_point(|(moment, _)| seconds(*moment) <= now);
        self.sounds.get(place.checked_sub(1)?).map(|(_, sounds)| *sounds)
    }

    fn recovery(&self, failure: &Failure) -> Recovery {
        let (at, ends) = (failure.at, failure.at + failure.lasts);
        let player = Self::player(failure.what);
        let said = self.said(failure).map(|(from, now)| now - from);

        // What was heard before has to be heard again: the player that failed, or everybody who plays.
        let is_back = |sounds: &Sounds| match player {
            Some(c) => sounds.plays[index(c)],
            None => sounds.open && Channel::ALL.into_iter().all(|c| sounds.plays[index(c)] || !self.was_there(c, at)),
        };
        let matters = !matches!(failure.what, What::Stick(_) | What::Disk);
        let back = if !matters {
            None
        } else if self.at(ends).is_some_and(|now| is_back(&now)) {
            Some(0.0)
        } else {
            let after = self.sounds.iter().find(|(now, sounds)| seconds(*now) >= ends && is_back(sounds));
            // Never is as long as the set still lasts.
            Some(after.map_or(seconds(self.until.unwrap_or(self.end)), |(now, _)| seconds(*now)) - ends)
                .filter(|back| *back >= 0.0)
        };
        // When the next failure comes before everything is back, that one decides.
        let again = |other: &Failure| {
            let begins = other.at;
            back.is_some_and(|back| begins > at && begins <= ends + back)
                || begins < at && begins + other.lasts > ends
                || begins == at && other.lasts > failure.lasts
        };
        let alone = !self.failures.iter().any(again);
        let gap = |gap: &&Gap| gap.channel.is_none() && seconds(gap.to) >= at && seconds(gap.from) <= ends + AFTER;
        let gap = self.gaps.iter().filter(gap).map(|gap| self.long(gap)).fold(0.0, f64::max);
        Recovery {
            failure: failure.clone(),
            said,
            back: back.filter(|_| alone),
            gap,
            lost: 0.0,
            delay: self.delay_moved(failure, player),
            other: player.map(|c| self.other_lost(failure, if c == Channel::A { Channel::B } else { Channel::A })),
        }
    }

    /// Whose sound a failure takes away.
    fn player(what: What) -> Option<Channel> {
        match what {
            What::Crash(Who::Player(c)) | What::Freeze(Who::Player(c)) | What::Cable(c) => Some(c),
            _ => None,
        }
    }

    /// Whether the mixer can say nothing about `what` while `other` lasts: it doesn't run, or its card has gone and it knows
    /// nothing about the players (rule 113).
    fn hides(other: What, what: What) -> bool {
        let of_card = |what| matches!(what, What::Card | What::CardStalls);
        matches!(other, What::Crash(Who::Mixer) | What::Freeze(Who::Mixer)) || of_card(other) && !of_card(what)
    }

    /// The times in which nobody looked at what the mixer says, because the hands were away. In a real set they are the only
    /// ones who ask. They write down once a second what stays the same, so the time before they went doesn't count.
    fn unseen(&self) -> impl Iterator<Item = (f64, f64)> {
        let away = self.failures.iter().filter(|one| one.what == What::Hands).map(|one| (one.at, one.at + one.lasts));
        away.flat_map(|(gone, back)| {
            let unseen = self.unseen.iter().map(|(from, until)| (seconds(*from), seconds(*until)));
            unseen.map(move |(from, until)| (from.max(gone), until.min(back))).filter(|(from, until)| from < until)
        })
    }

    /// From when on somebody can hear what the mixer says about this failure. That is when it begins, or when the mixer, its
    /// card and the hands are there again.
    fn can_say(&self, failure: &Failure) -> f64 {
        let mut from = failure.at;
        while let Some(until) = self
            .failures
            .iter()
            .filter(|other| Self::hides(other.what, failure.what) && other.at <= from && from < other.at + other.lasts)
            .map(|other| other.at + other.lasts)
            .chain(self.unseen().filter(|(gone, back)| *gone < from + SAID && from < *back).map(|(_, back)| back))
            .reduce(f64::max)
        {
            from = until;
        }
        from
    }

    /// Whether these words of the mixer name this failure. `None` when it never says anything about such a thing.
    fn names(what: What, card: Card, states: [State; 2]) -> Option<bool> {
        match (Self::player(what), what) {
            // Unknown says something about the card, and not about the player.
            (Some(c), _) => Some(!matches!(states[index(c)], State::Playing | State::Filling | State::Unknown)),
            // A mixer that starts without a card says that none is running yet.
            (_, What::Card | What::CardStalls) => Some(card != Card::Running),
            _ => None,
        }
    }

    /// From when on the mixer could say it, and when it did. Nothing when it had said the same before, because of something
    /// else that was broken already.
    fn said(&self, failure: &Failure) -> Option<(f64, f64)> {
        let (from, ends) = (self.can_say(failure), failure.at + failure.lasts);
        let now = if failure.what == What::Freeze(Who::Mixer) {
            // A mixer that was frozen says that its outputs are closed.
            self.sounds.iter().find(|(now, sounds)| seconds(*now) >= from && sounds.there && !sounds.open)?.0
        } else {
            let place = self.says.partition_point(|(now, ..)| seconds(*now) < from);
            let named = |(_, card, states): &(Nanos, Card, [State; 2])| Self::names(failure.what, *card, *states);
            if from >= ends || place.checked_sub(1).is_some_and(|before| named(&self.says[before]) == Some(true)) {
                return None;
            }
            self.says[place..].iter().find(|words| named(words) == Some(true))?.0
        };
        // Another failure that begins before the mixer says this one decides then.
        let next = self.failures.iter().map(|other| other.at).filter(|other| *other > from).fold(f64::MAX, f64::min);
        let now = seconds(now);
        (now < ends + AFTER && now < next).then_some((from, now))
    }

    /// Whether the mixer named each failure that lasted long enough, while it could.
    fn look_at_words(&self) -> Check {
        let (mut found, mut named) = (Found::default(), 0);
        for failure in &self.failures {
            let from = self.can_say(failure);
            let until = from + SAID;
            let hidden = |other: &Failure| {
                Self::hides(other.what, failure.what) && other.at < until && other.at + other.lasts > from
            };
            let over = failure.at + failure.lasts < until || seconds(self.until.unwrap_or(self.end)) < until;
            if over || self.failures.iter().any(hidden) {
                continue;
            }
            // What it said last before that still counts.
            let first = self.says.partition_point(|(now, ..)| seconds(*now) <= from).saturating_sub(1);
            let words = self.says[first..].iter().take_while(|(now, ..)| seconds(*now) <= until);
            let mut words = words.filter_map(|(_, card, states)| Self::names(failure.what, *card, *states)).peekable();
            if words.peek().is_none() {
                continue;
            }
            named += 1;
            if !words.any(|named| named) {
                found.add((from * 1e9) as Nanos, || format!("it says nothing about {:?}", failure.what));
            }
        }
        found.check(check::SAID, format!("{named} failures, each one within {SAID} s"))
    }

    /// How many seconds of its sound the other player lost around this failure without a reason of its own.
    fn other_lost(&self, failure: &Failure, other: Channel) -> f64 {
        let (at, ends) = (failure.at - BEFORE, failure.at + failure.lasts + AFTER);
        let near = |from: Nanos, to: Nanos| seconds(to) >= at && seconds(from) <= ends;
        let gaps = self.gaps.iter().filter(|gap| gap.channel == Some(other) && near(gap.from, gap.to));
        let silent = gaps.filter(|gap| self.without_reason(gap).is_some()).map(|gap| self.long(gap)).sum::<f64>();
        let jumps = self.jumps.iter().filter(|jump| jump.channel == Some(other) && near(jump.from, jump.now));
        let jumps = jumps.filter(|jump| !self.is_explained(jump.from, jump.now, Of::Loss(other)));
        // The sum of nothing is minus zero.
        0.0 + silent + jumps.map(|jump| jump.size.abs()).sum::<f64>() / f64::from(self.rate)
    }

    /// Whether this player was heard by the mixer in the second before.
    fn was_there(&self, c: Channel, at: f64) -> bool {
        self.at((at - 0.01).max(0.0)).is_some_and(|sounds| sounds.plays[index(c)])
    }

    /// The delay from 5 to 15 s after the failure against the 10 s before, when nothing else happened in that time.
    fn delay_moved(&self, failure: &Failure, player: Option<Channel>) -> Option<f64> {
        let ends = failure.at + failure.lasts;
        let near = |other: &Failure| other.at < ends + 16.0 && other.at + other.lasts > failure.at - 11.0;
        if self.failures.iter().filter(|other| near(other)).count() > 1 {
            return None;
        }
        let mean = |c: Channel, from: f64, to: f64| {
            let all = self.delays[index(c)].get(from.max(0.0) as usize..to as usize)?;
            let blocks: u64 = all.iter().map(|second| u64::from(second.blocks)).sum();
            let sum: f64 = all.iter().map(|second| f64::from(second.sum)).sum();
            (blocks > 1000).then(|| sum / blocks as f64)
        };
        let moved = Channel::ALL
            .into_iter()
            .filter(|c| player.is_none_or(|player| player == *c))
            .filter_map(|c| Some(mean(c, ends + 5.0, ends + 15.0)? - mean(c, failure.at - 10.0, failure.at.floor())?));
        moved.reduce(|worst, one| if one.abs() > worst.abs() { one } else { worst })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mixer_live::Blocks;

    const S: Nanos = 1_000_000_000;

    fn wrong(tell: impl FnOnce(&mut Judge)) -> bool {
        let mut judge = Judge::new(48_000, Blocks { piece: 256, card: 128, late: 480 });
        judge.end = 100 * S;
        judge.plays_until(100 * S);
        tell(&mut judge);
        let these = [check::SILENCE, check::WAITS, check::STOPS, check::SAID];
        judge.finish().checks.iter().any(|one| these.contains(&one.what) && !one.right)
    }

    fn silent(from: Nanos, to: Nanos) -> impl FnOnce(&mut Judge) {
        let frames = (to - from) * 48 / 1_000_000;
        move |judge| judge.gaps.push(Gap { channel: Some(Channel::A), from, to, frames })
    }

    fn later(frames: f64) -> impl FnOnce(&mut Judge) {
        let (from, now, channel) = (39 * S, 41 * S, Some(Channel::A));
        move |judge| judge.waits.push(Event { from, now, channel, size: frames, short: 0.0, what: "later".into() })
    }

    fn cable(at: f64, lasts: f64) -> Failure {
        Failure { at, lasts, what: What::Cable(Channel::A), moment: "any".into() }
    }

    /// A failure excuses the silence until a second after it, and no longer. The next one may go on with that.
    #[test]
    fn a_silence_that_outlasts_its_reason_is_found() {
        assert!(wrong(silent(10 * S, 11 * S)));
        for (to, is_wrong) in [(16, false), (17, true), (60, true)] {
            let found = wrong(|judge| {
                judge.failure(&cable(10.0, 5.5));
                silent(10 * S, to * S)(judge);
            });
            assert_eq!(found, is_wrong, "until {to}");
        }
        let two = |judge: &mut Judge| {
            judge.failure(&cable(16.0, 3.0));
            judge.failure(&cable(10.0, 5.5));
            silent(10 * S, 19 * S)(judge);
        };
        assert!(!wrong(two));
    }

    /// The delay after five lost blocks, from a real set on a computer that had no time. Each block takes 128 frames, and 48 of
    /// them come back in a second. A mixer that never gets it right is still found.
    #[test]
    fn blocks_that_are_lost_one_after_the_other_need_more_time() {
        const LOST: [f64; 5] = [40.291, 40.415, 41.965, 42.208, 43.356];
        const FAR: [f32; 23] = [
            152.7, 205.5, 382.5, 444.8, 443.8, 395.5, 348.2, 302.9, 256.0, 210.3, 164.0, 116.7, 69.0, 23.6, -3.6, -9.9,
            -10.5, -10.2, -4.8, -5.5, -2.6, -3.0, -1.0,
        ];
        let is_right = |lost: &[f64], stays: f32| {
            let mut judge = Judge::new(48_000, Blocks { piece: 256, card: 128, late: 480 });
            judge.left_out = lost.iter().map(|now| ((now * 1e9) as Nanos, 128)).collect();
            let far = |second: usize| second.checked_sub(40).map_or(0.0, |i| FAR.get(i).copied().unwrap_or(stays));
            let second = |far: f32| Second { sum: far * 375.0, blocks: 375, worst: far, at: 0 };
            judge.delays[0] = (0..180).map(|i| second(far(i))).collect();
            judge.look_at_delays().map(|check| check.right)
        };
        assert_eq!(is_right(&LOST, 0.0), [true, true]);
        assert_eq!(is_right(&LOST, 5.0), [false, true]);
        assert_eq!(is_right(&LOST, 300.0), [false, false]);
        assert_eq!(is_right(&LOST[..1], 0.0), [true, false]);
        assert_eq!(is_right(&[], 0.0), [false, false]);
    }

    /// Two blocks of the same second were made late. A reason for one of them says nothing about the other one.
    #[test]
    fn each_block_that_was_late_is_told() {
        let mut judge = Judge::new(48_000, Blocks { piece: 256, card: 128, late: 480 });
        judge.delays[0] = vec![Second { blocks: 375, ..Second::default() }; 60];
        judge.delays[0][40].worst = -576.0;
        judge.strays[0] = vec![(40 * S + S / 10, -576.0), (40 * S + S / 2, -384.0), (41 * S, 241.0)];
        let [_, clocks] = judge.look_at_delays();
        assert_eq!((clocks.at, clocks.lasts), (vec![40.1, 40.5, 41.0], vec![0.007, 0.003, 1.0 / 48_000.0]));
        // When the list was full before, the worst one is still told.
        judge.strays[0].clear();
        judge.delays[0][40].at = 40 * S + S / 10;
        assert_eq!(judge.look_at_delays()[1].at, [40.1]);
    }

    /// The card misses a block every 20 s, for two hours. Then nobody can say anything about the delay, and that is no mistake
    /// of the clocks. When nothing was lost, a long set has to be calm at some time.
    #[test]
    fn a_card_that_misses_blocks_all_the_time_leaves_nothing_to_look_at() {
        let looked = |every: Option<u64>, blocks: u16| {
            let mut judge = Judge::new(48_000, Blocks { piece: 256, card: 128, late: 480 });
            judge.end = 7200 * S;
            judge.left_out =
                every.map_or(Vec::new(), |every| (1..7200 / every).map(|i| (i * every * S, 128)).collect());
            judge.delays[0] = vec![Second { blocks, ..Second::default() }; 7200];
            judge.look_at_delays().map(|check| (check.right, check.measured.starts_with("NOT")))
        };
        assert_eq!(looked(Some(20), 375), [(true, true); 2]);
        assert_eq!(looked(Some(20), 1), [(false, true); 2]);
        assert_eq!(looked(None, 1), [(false, true); 2]);
        assert_eq!(looked(None, 375), [(true, false); 2]);
    }

    /// The clock of the player is 300 millionths faster than the one of the card. Then only 34 frames of the 128 come back in a
    /// second, and the rest of them have to wait.
    #[test]
    fn a_delay_comes_back_more_slowly_when_the_clocks_are_far_apart() {
        let right = |after: usize| {
            let mut judge = Judge::new(48_000, Blocks { piece: 256, card: 128, late: 480 });
            // Twelve blocks, 2.7 s apart. The last one is lost at 90 s.
            judge.left_out =
                (0..12).map(|i| ((60.3 + 2.7 * f64::from(i)) * 1e9) as Nanos).map(|now| (now, 128)).collect();
            judge.delays[0] = vec![Second { blocks: 375, ..Second::default() }; 240];
            judge.delays[0][60..90 + after].iter_mut().for_each(|second| second.worst = 316.0);
            judge.look_at_delays()[1].right
        };
        assert!(right(12));
        assert!(!right(60));
    }

    /// A mixer whose card never asks again looks as if the set were over, when only blocks are counted that came.
    #[test]
    fn blocks_that_never_come_are_found() {
        let absent = |failure: Option<Failure>, from: Nanos, to: Nanos| {
            let mut judge = Judge::new(48_000, Blocks { piece: 256, card: 128, late: 480 });
            (judge.end, judge.made, judge.last_block) = (from, 1, Some(from));
            judge.plays_until(to);
            failure.iter().for_each(|failure| judge.failure(failure));
            let checks = judge.finish().checks;
            let check = checks.into_iter().find(|one| one.what == check::BLOCKS).unwrap();
            (check.right, check.at, check.lasts)
        };
        let card = |lasts| Some(Failure { what: What::Card, ..cable(50.0, lasts) });
        assert!(absent(None, 100 * S - S / 5, 100 * S).0);
        assert_eq!(absent(None, 50 * S, 100 * S), (false, vec![50.0], vec![50.0]));
        assert!(absent(card(50.0), 50 * S, 100 * S).0);
        assert_eq!(absent(card(9.0), 50 * S, 100 * S), (false, vec![60.0], vec![40.0]));
    }

    /// In a set without one calm moment nobody looked at the sound or the delay. That is no mistake, and no "yes" either.
    #[test]
    fn what_nobody_looked_at_is_no_yes() {
        let text = Judge::new(48_000, Blocks { piece: 256, card: 128, late: 480 }).finish().to_string();
        let lines = text.lines().filter(|line| line.contains("NOT LOOKED AT"));
        assert_eq!(lines.map(|line| assert!(line.starts_with("?  "), "{line}")).count(), 3);
        // One second that is wrong says nothing good about a whole minute.
        let mut judge = Judge::new(48_000, Blocks { piece: 256, card: 128, late: 480 });
        judge.delays[0] = vec![Second { blocks: 1, ..Second::default() }; 40];
        judge.delays[0][35].worst = 300.0;
        judge.end = 60 * S;
        let said = judge.finish();
        let text = said.to_string();
        assert!(text.contains("NO  the clocks") && text.contains("?   the delay stays the same: NOT"), "{text}");
        // 60 frames more than one block may be away.
        let clocks = said.checks.iter().find(|one| one.what == check::RESERVE).unwrap();
        assert_eq!(clocks.lasts, [60.0 / 48_000.0]);
    }

    /// A player that was started and never comes is missed, also when nobody has ever heard it.
    #[test]
    fn a_player_that_never_comes_is_found() {
        let arrives = |tell: &dyn Fn(&mut Judge)| {
            let mut judge = Judge::new(48_000, Blocks { piece: 256, card: 128, late: 480 });
            judge.end = 100 * S;
            judge.plays_until(100 * S);
            tell(&mut judge);
            judge.finish().checks.into_iter().find(|one| one.what == check::ARRIVES).unwrap()
        };
        let starts = |judge: &mut Judge| judge.player_starts(Channel::A, 20 * S);
        assert!(arrives(&|_| ()).right);
        assert_eq!((arrives(&starts).at, arrives(&starts).lasts), (vec![21.0], vec![79.0]));
        let fails = |lasts| {
            arrives(&|judge| {
                starts(judge);
                judge.failure(&cable(20.5, lasts));
            })
        };
        assert!(fails(80.0).right && !fails(8.0).right);
        // A mixer that doesn't know its hands for long has no room for the pieces, and they have come all the same.
        let comes = |until: u64| {
            arrives(&|judge| {
                starts(judge);
                judge.piece(Channel::A, 0, &[[0.5; 2]; 256], 20 * S);
                (200..until).for_each(|i| judge.comes(Channel::A, &[[0.5; 2]; 256], i * S / 10));
                judge.piece(Channel::A, 256, &[[0.5; 2]; 256], 100 * S);
            })
        };
        assert!(comes(1000).right);
        assert_eq!(comes(500).at, [49.9]);
    }

    /// The mixer looks twenty times a second and says these things at these moments.
    fn says(judge: &mut Judge, words: &[(f64, State)]) {
        for (at, state) in words {
            judge.says.push(((at * 1e9) as Nanos, Card::Running, [*state, State::Playing]));
        }
    }

    /// A player crashes while the mixer is frozen. The mixer can only say it when it runs again, so its time counts from
    /// then on. This was once measured as 1.48 s.
    #[test]
    fn a_mixer_that_stands_still_can_say_nothing() {
        let mut judge = Judge::new(48_000, Blocks { piece: 256, card: 128, late: 480 });
        let of = |what, at, lasts| Failure { at, lasts, what, moment: "any".into() };
        let crash = of(What::Crash(Who::Player(Channel::A)), 40.8, 1.964);
        judge.failure(&of(What::Freeze(Who::Mixer), 40.488, 1.74));
        judge.failure(&crash);
        says(&mut judge, &[(1.0, State::Playing), (42.279, State::Stopped), (43.0, State::Playing)]);
        let (from, now) = judge.said(&crash).unwrap();
        assert!((from - 42.228).abs() < 1e-6 && (now - 42.279).abs() < 1e-6, "{from} {now}");
        // The player was gone already when its cable came out too, so nothing new is said.
        let cable = of(What::Cable(Channel::A), 42.5, 0.4);
        judge.failure(&cable);
        judge.says.insert(2, (42_600_000_000, Card::Running, [State::Stopped, State::Late]));
        assert_eq!(judge.said(&cable), None);
    }

    /// Words that never come, or too late, are a mistake of the mixer. A short failure needs none.
    #[test]
    fn a_failure_that_nobody_names_is_found() {
        let named = |lasts: f64, words: &[(f64, State)]| {
            !wrong(|judge| {
                judge.failure(&cable(20.0, lasts));
                says(judge, words);
            })
        };
        assert!(named(3.0, &[(1.0, State::Playing), (20.05, State::Stopped)]));
        assert!(!named(3.0, &[(1.0, State::Playing), (20.6, State::Stopped)]));
        assert!(!named(3.0, &[(1.0, State::Playing), (20.05, State::Unknown)]));
        assert!(named(0.3, &[(1.0, State::Playing)]) && named(3.0, &[(1.0, State::Stopped)]));
        // Nobody looked at what the mixer says.
        assert!(named(3.0, &[]));
    }

    /// While the hands are away, nobody asks the mixer. What it would have said counts from the moment when they are back.
    #[test]
    fn what_nobody_could_hear_is_no_mistake() {
        let looks = |judge: &mut Judge, states: &[(f64, f64, State)]| {
            for (from, until, state) in states {
                for at in (0..).map(|i| from + f64::from(i) * 0.05).take_while(|at| at < until) {
                    judge.looks((at * 1e9) as Nanos, Card::Running, [*state, State::Playing]);
                }
            }
        };
        use State::{Playing, Stopped};
        let hands = |judge: &mut Judge| judge.failure(&Failure { what: What::Hands, ..cable(18.0, 8.0) });
        let fine = |away: bool, at: f64, lasts: f64, states: &[(f64, f64, State)]| {
            !wrong(|judge| {
                if away {
                    hands(judge);
                }
                judge.failure(&cable(at, lasts));
                looks(judge, states);
            })
        };
        // It comes and goes while they are away, and it began just before they went.
        assert!(fine(true, 20.0, 3.0, &[(1.0, 18.0, Playing), (26.0, 40.0, Playing)]));
        assert!(fine(true, 17.9, 3.0, &[(1.0, 18.0, Playing), (26.0, 40.0, Playing)]));
        // When it goes on, the mixer has to say it to the hands.
        assert!(fine(true, 20.0, 9.0, &[(1.0, 18.0, Playing), (26.0, 29.0, Stopped), (29.1, 40.0, Playing)]));
        assert!(!fine(true, 20.0, 9.0, &[(1.0, 18.0, Playing), (26.0, 40.0, Playing)]));
        // They had 0.95 s before they went. What stays the same is only written down once a second.
        let once: Vec<_> = (1..18).chain(26..40).map(|at| (f64::from(at), f64::from(at) + 0.01, Playing)).collect();
        assert!(!fine(true, 17.05, 4.0, &once));
        assert!(fine(true, 17.9, 4.0, &once));
        // Hands that are there, and a gap for which nobody was away, excuse nothing.
        assert!(!fine(true, 20.0, 3.0, &[(1.0, 40.0, Playing)]));
        assert!(!fine(false, 20.0, 3.0, &[(1.0, 18.0, Playing), (26.0, 40.0, Playing)]));
    }

    /// What the other player lost is measured beside each failure, but not what a failure of its own takes away.
    #[test]
    fn what_the_other_player_lost_is_measured() {
        let lost = |own: bool| {
            let mut judge = Judge::new(48_000, Blocks { piece: 256, card: 128, late: 480 });
            judge.end = 100 * S;
            judge.failure(&Failure { what: What::Cable(Channel::B), ..cable(20.0, 3.0) });
            if own {
                judge.failure(&cable(21.0, 1.0));
            }
            silent(21 * S, 21 * S + S / 2)(&mut judge);
            judge.finish().failures[0].other
        };
        assert_eq!((lost(false), lost(true)), (Some(0.5), Some(0.0)));
    }

    /// The players end with the set. One that ends before has stopped too early.
    #[test]
    fn the_end_of_the_set_needs_no_reason() {
        let ends = |now| {
            move |judge: &mut Judge| {
                let what = "has ended".into();
                judge.stops.push(Event { from: now, now, channel: Some(Channel::A), size: 0.0, short: 0.0, what });
            }
        };
        assert!(!wrong(ends(99_980_000_000)) && wrong(ends(99_800_000_000)));
        assert!(!wrong(silent(99_980_000_000, 105 * S)) && wrong(silent(98 * S, 105 * S)));
    }

    /// A computer that had no time for some milliseconds costs a block or a piece, and nothing longer.
    #[test]
    fn a_short_standstill_excuses_little() {
        const MS: Nanos = 1_000_000;
        let stood = |long: Nanos, tell: &dyn Fn(&mut Judge)| {
            wrong(|judge| {
                judge.stood(40 * S, 40 * S + long * MS);
                tell(judge);
            })
        };
        let block = |from| move |judge: &mut Judge| silent(from, from + 2 * MS)(judge);
        assert!(!stood(2, &block(40 * S)) && stood(2, &block(40 * S + 50 * MS)) && wrong(block(40 * S)));
        assert!(stood(2, &|judge| silent(40 * S, 40 * S + 20 * MS)(judge)), "too long");
        assert!(!stood(4, &|judge| later(256.0)(judge)));
        assert!(stood(3, &|judge| later(256.0)(judge)) && stood(4, &|judge| later(5_000.0)(judge)));
    }

    /// A sound that fades 5 s after a freeze has its reason only when the reserve is still short because of it.
    #[test]
    fn a_short_reserve_explains_a_fade_and_a_full_one_doesnt() {
        for (short, now, is_wrong) in [(300.0, 25, false), (10.0, 25, true), (300.0, 45, true)] {
            let found = wrong(|judge| {
                judge.failure(&cable(20.0, 0.01));
                let (now, channel) = (now * S, Some(Channel::A));
                judge.stops.push(Event { from: now, now, channel, size: 0.0, short, what: "fades".into() });
            });
            assert_eq!(found, is_wrong, "{short} frames short at {now} s");
        }
    }
}
