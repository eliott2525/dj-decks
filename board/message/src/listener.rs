//! What reading is about for every board: is it there, how its clock lies, and which buttons moved. The words are in
//! `../../SPEC.md`, R1 to R9 and R12. It knows only the numbers of buttons, and what all boards say in the same way.
use crate::clock::Clock;
use crate::{Away, Buttons, Change, Counts, Flags, Unreadable, Why};

/// The board is gone when it says nothing for this long, in microseconds. It speaks at least every 10 ms.
pub const SILENT: u64 = 100_000;
/// A press that is older than this does nothing, in microseconds. The engine has the same limit (its rule 3).
pub const TOO_LATE: u64 = 1_000_000;

/// When the player begins to listen, old messages can come out first: one has waited in the board since long before, and
/// some more in Linux, if the player was slow to read. So at first it only finds out what is true now. While it reads old
/// ones, each has waited less than the one before. The last of them is the newest there is. When two of those are this far
/// apart on both clocks, and waited about the same, they didn't wait for long.
pub const SETTLE: u64 = 50_000;
/// About the same: when a message waited so much less than all before it, those were old.
const ABOUT: i64 = 20_000;
/// So little less is no sign that the player is reading old messages. The board makes at most one in a millisecond.
const LITTLE: i64 = 100;
/// A request without a reply is given up after this.
const NO_REPLY: u64 = 100_000;
/// The clock of a board goes round after 71.6 minutes. Half of that is the most that two messages can tell apart.
const HALF_ROUND: u32 = u32::MAX / 2;

/// A message of one kind of board.
pub(crate) trait Said: Copy + PartialEq {
    fn parse(bytes: &[u8]) -> Result<Self, Unreadable>;
    fn head(&self) -> Head;
    /// The changes that it repeats, the newest first. One more than these, and nobody knows what is gone.
    fn last(&self) -> &[Option<Change>];
}

/// What every board says, whatever else it has.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Head {
    pub flags: Flags,
    pub boot: u16,
    pub number: u16,
    pub reply: u16,
    pub time: u32,
    pub total: u32,
    pub down: Buttons,
    pub ignored: u8,
    pub bad_steps: u8,
}

/// The news that every board can have. Whoever reads one board gives the numbers their names.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Heard<'a, M> {
    /// This message is the first that counts, and it was true at `at`.
    Here {
        again: bool,
        message: &'a M,
        at: u64,
    },
    Down {
        number: u8,
        at: u64,
    },
    Up {
        number: u8,
        at: u64,
        why: Why,
    },
    Missed {
        unseen: u32,
    },
    Confused,
    TooLate {
        number: u8,
    },
    Unreadable(Unreadable),
    Gone(Away),
}

/// A message that counts, for everything on the board that is no button.
#[derive(Debug, Clone, Copy)]
pub(crate) struct New<M> {
    pub message: M,
    /// The one before it. `None`: the board is there since this message.
    pub before: Option<M>,
    /// When it was true, on the clock of the player.
    pub at: u64,
}

/// Listens to one board. "The player" is here whoever listens: the mixer does the same with a board of its own.
#[derive(Debug, Clone)]
pub(crate) struct Listener<M> {
    link: Option<Link<M>>,
    /// A board was there before.
    met: bool,
    /// Its start number and its count of changes, when it was only out of reach and may have gone on.
    lost: Option<(u16, u32)>,
    /// The time of the last news of a button. A later one is never before it.
    last_at: u64,
    request: u16,
    asked: Option<u64>,
    round_trip: Option<u32>,
    counts: Counts,
}

#[derive(Debug, Clone)]
struct Link<M> {
    /// The last message, or the moment that the player began to listen.
    heard: u64,
    bad: bool,
    /// The player knows that nothing comes.
    silent: bool,
    board: Option<Board<M>>,
}

/// What we know of the board since its first message.
#[derive(Debug, Clone)]
struct Board<M> {
    last: M,
    /// The time of the last message, without going round.
    time: u64,
    /// The same moment on the clock of the player.
    at: u64,
    clock: Clock,
    /// Down, and the player knows.
    held: Buttons,
    /// Down, but it does nothing until it came up.
    waiting: Buttons,
    settling: Option<Settling>,
}

/// What the messages say is only taken note of. The player has heard of no button yet, so it holds none.
#[derive(Debug, Clone, Copy)]
struct Settling {
    since: u64,
    /// The board's time at that moment, how far the clocks seemed to be apart, and the count of changes.
    time: u64,
    apart: i64,
    total: u32,
    /// The last message: when it was read, its own time, and how far the two were apart.
    last: (u64, u64, i64),
}

impl Settling {
    fn new(now: u64, time: u64, total: u32) -> Settling {
        let apart = now as i64 - time as i64;
        Settling { since: now, time, apart, total, last: (now, time, apart) }
    }

    /// One more message. Says if the one before it settles it.
    fn heard(&mut self, now: u64, time: u64, total: u32) -> bool {
        let apart = now as i64 - time as i64;
        let (read, made, waited) = core::mem::replace(&mut self.last, (now, time, apart));
        if self.apart - apart > ABOUT {
            *self = Settling::new(now, time, total);
            return false;
        }
        let was_newest = apart > waited - LITTLE;
        was_newest && waited - self.apart <= ABOUT && (read - self.since).min(made - self.time) >= SETTLE
    }
}

impl<M> Board<M> {
    /// The moment this long before the last message, on the clock of the player. Never later than now.
    fn on_our_clock(&self, now: u64, ago: u32) -> u64 {
        let at = self.time as i64 - i64::from(ago) + self.clock.apart();
        at.clamp(0, now as i64) as u64
    }
}

impl<M: Said> Listener<M> {
    pub fn new() -> Listener<M> {
        Listener {
            link: None,
            met: false,
            lost: None,
            last_at: 0,
            request: 0,
            asked: None,
            round_trip: None,
            counts: Counts::default(),
        }
    }

    pub fn opened(&mut self, now: u64, hear: &mut impl FnMut(Heard<M>)) {
        self.closed(now, hear);
        self.link = Some(Link { heard: now, bad: false, silent: false, board: None });
    }

    pub fn closed(&mut self, now: u64, hear: &mut impl FnMut(Heard<M>)) {
        self.let_all_go(now, Away::Unplugged, hear);
        self.link = None;
    }

    pub fn quiet(&mut self, now: u64, hear: &mut impl FnMut(Heard<M>)) {
        if self.link.as_ref().is_some_and(|l| now.saturating_sub(l.heard) > SILENT) {
            self.let_all_go(now, Away::Silent, hear);
        }
    }

    /// One message, in the order they came. The buttons are told here. The rest of it comes back, if it counts.
    pub fn take(&mut self, now: u64, bytes: &[u8], hear: &mut impl FnMut(Heard<M>)) -> Option<New<M>> {
        let link = self.link.get_or_insert(Link { heard: now, bad: false, silent: false, board: None });
        let message = match M::parse(bytes) {
            Ok(message) => message,
            Err(why) => {
                // Such a board says nothing that counts, so it is soon silent. Once is enough to say why.
                if !core::mem::replace(&mut link.bad, true) {
                    hear(Heard::Unreadable(why));
                }
                return None;
            }
        };
        let since = now.saturating_sub(link.heard);
        (link.heard, link.bad, link.silent) = (now, false, false);
        self.counts.messages += 1;
        let head = message.head();
        let Some(board) = &mut link.board else {
            self.begin(now, message);
            return None;
        };

        // The same start number by chance: then its clock went back.
        let before = board.last;
        let old = before.head();
        let passed = head.time.wrapping_sub(old.time);
        // Or the player didn't read for so long that the clock can have gone round, and then a new message looks old. For the
        // board nothing has happened.
        let half = u64::from(HALF_ROUND);
        if head.boot != old.boot || u64::from(passed) > half || since.saturating_sub(passed.into()) > half {
            let away = if head.boot == old.boot && since > half { Away::Silent } else { Away::Restarted };
            self.let_all_go(now, away, hear);
            self.begin(now, message);
            return None;
        }
        if message == before {
            return None;
        }
        board.time += u64::from(passed);
        board.clock.heard(now, board.time);
        board.at = board.on_our_clock(now, 0);
        let at = board.at;
        if let Some(settling) = &mut board.settling {
            let over = settling.heard(now, board.time, head.total);
            let total = settling.total;
            (board.last, board.waiting) = (message, head.down);
            if !over {
                return None;
            }
            board.settling = None;
            self.settled(&message, total, at, hear);
            return Some(New { message, before: None, at });
        }
        self.counts.messages_lost += u64::from(head.number.wrapping_sub(old.number).saturating_sub(1));
        self.counts.ignored += u64::from(head.ignored.wrapping_sub(old.ignored));
        self.counts.bad_steps += u64::from(head.bad_steps.wrapping_sub(old.bad_steps));
        self.buttons(now, &message, &old, hear);
        self.replied(now, head.reply);
        if let Some(board) = self.board() {
            board.last = message;
        }
        Some(New { message, before: Some(before), at })
    }

    pub fn ask(&mut self, now: u64) -> u16 {
        if self.asked.is_none_or(|at| now.saturating_sub(at) > NO_REPLY) {
            self.request = self.request.wrapping_add(1).max(1);
            self.asked = Some(now);
        }
        self.request
    }

    pub fn round_trip(&self) -> Option<u32> {
        self.round_trip
    }

    /// What the player takes for down.
    pub fn held(&self) -> Buttons {
        self.known().map_or(Buttons::NONE, |b| b.held)
    }

    /// What is down, and does nothing until it came up.
    pub fn waiting(&self) -> Buttons {
        self.known().map_or(Buttons::NONE, |b| b.waiting)
    }

    pub fn is_here(&self) -> bool {
        self.known().is_some_and(|b| b.settling.is_none())
    }

    /// When the last message was made, on the clock of the player. `None` while the board isn't there.
    pub fn true_at(&self) -> Option<u64> {
        self.known().filter(|b| b.settling.is_none()).map(|b| b.at)
    }

    /// What the board says about itself, in its last message.
    pub fn flags(&self) -> Flags {
        self.known().map_or(Flags::default(), |b| b.last.head().flags)
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    fn known(&self) -> Option<&Board<M>> {
        self.link.as_ref().and_then(|l| l.board.as_ref())
    }

    fn board(&mut self) -> Option<&mut Board<M>> {
        self.link.as_mut().and_then(|l| l.board.as_mut())
    }

    /// The first message. Nothing in it is a press.
    fn begin(&mut self, now: u64, message: M) {
        let Some(link) = &mut self.link else { return };
        let head = message.head();
        let time = u64::from(head.time);
        link.board = Some(Board {
            last: message,
            time,
            at: now,
            clock: Clock::new(now, time),
            held: Buttons::NONE,
            waiting: head.down,
            settling: Some(Settling::new(now, time, head.total)),
        });
        self.asked = None;
    }

    /// From this message on, changes count. `total` was their count when the player began to hear what is true now.
    fn settled(&mut self, message: &M, total: u32, at: u64, hear: &mut impl FnMut(Heard<M>)) {
        hear(Heard::Here { again: self.met, message, at });
        let head = message.head();
        if let Some((_, total)) = self.lost.filter(|(boot, _)| *boot == head.boot) {
            // The same board went on without us. Even one change is too old to be done now, so it shows.
            self.missed(head.total.wrapping_sub(total), 1, hear);
        } else {
            // A press since then was not done, so it shows. A finger that only let go has lost nothing.
            let unseen = head.total.wrapping_sub(total);
            let new = message.last().get(..unseen as usize);
            if new.is_none_or(|new| new.iter().flatten().any(|c| c.down)) {
                self.missed(unseen, 1, hear);
            }
        }
        self.met = true;
    }

    fn let_all_go(&mut self, now: u64, away: Away, hear: &mut impl FnMut(Heard<M>)) {
        let Some(link) = &mut self.link else { return };
        // Told already, unless the cable is out now too.
        let known = core::mem::replace(&mut link.silent, away == Away::Silent) && away == Away::Silent;
        match link.board.take().filter(|b| b.settling.is_none()) {
            Some(board) => {
                self.counts.gone += 1;
                let head = board.last.head();
                self.lost = (away != Away::Restarted).then_some((head.boot, head.total));
                for number in board.held.numbers() {
                    self.up(number, now, Why::Gone, hear);
                }
                hear(Heard::Gone(away));
            }
            None if away != Away::Restarted && !known => hear(Heard::Gone(away)),
            None => {}
        }
    }

    fn up(&mut self, number: u8, at: u64, why: Why, hear: &mut impl FnMut(Heard<M>)) {
        self.last_at = at.max(self.last_at);
        hear(Heard::Up { number, at: self.last_at, why });
    }

    fn buttons(&mut self, now: u64, message: &M, old: &Head, hear: &mut impl FnMut(Heard<M>)) {
        let Some(board) = self.board() else { return };
        let before = board.held.0 | board.waiting.0;
        let (head, last) = (message.head(), message.last());
        let unseen = head.total.wrapping_sub(old.total);
        let skipped = head.number.wrapping_sub(old.number) > 1;
        if self.missed(unseen, last.len() as u32 + 1, hear) {
            return self.put_right(now, head.down, hear);
        }
        let Some(new) = last.get(..unseen as usize).filter(|new| fits(before, new, head.down)) else {
            hear(Heard::Confused);
            return self.put_right(now, head.down, hear);
        };
        for change in new.iter().rev().flatten() {
            self.change(now, *change, hear);
        }
        self.counts.changes += u64::from(unseen);
        self.counts.recovered += if skipped { u64::from(unseen) } else { 0 };
    }

    /// Shows that this many changes went by, when they are too many. A count that went back is something else.
    fn missed(&mut self, unseen: u32, too_many: u32, hear: &mut impl FnMut(Heard<M>)) -> bool {
        let missed = (too_many..=u32::MAX / 2).contains(&unseen);
        if missed {
            self.counts.missed += 1;
            hear(Heard::Missed { unseen });
        }
        missed
    }

    /// One change that nobody has seen yet.
    fn change(&mut self, now: u64, change: Change, hear: &mut impl FnMut(Heard<M>)) {
        let last_at = self.last_at;
        let Some(board) = self.board() else { return };
        let number = change.number;
        let made = change.age.map(|age| board.on_our_clock(now, age));
        // A press can be told after a later one of another button. Then it gets that time, but it is as old as it is.
        let late = made.is_none_or(|made| now.saturating_sub(made) > TOO_LATE);
        let at = made.unwrap_or(now).max(last_at);
        if !change.down {
            let held = board.held.has_number(number);
            board.held.put(number, false);
            board.waiting.put(number, false);
            if held {
                self.up(number, at, Why::Finger, hear);
            }
            return;
        }
        if late {
            board.waiting.put(number, true);
            self.counts.too_late += 1;
            hear(Heard::TooLate { number });
        } else {
            board.held.put(number, true);
            self.last_at = at;
            hear(Heard::Down { number, at });
        }
    }

    /// The list can't be trusted, so only what is down counts. A button that came up is let go. One that went down does
    /// nothing: nobody knows if it was meant for now.
    fn put_right(&mut self, now: u64, down: Buttons, hear: &mut impl FnMut(Heard<M>)) {
        let Some(board) = self.board() else { return };
        let gone = Buttons(board.held.0 & !down.0);
        board.held.0 &= down.0;
        board.waiting = Buttons(down.0 & !board.held.0);
        for number in gone.numbers() {
            self.up(number, now, Why::Missed, hear);
        }
    }

    fn replied(&mut self, now: u64, reply: u16) {
        if let Some(at) = self.asked.filter(|_| reply == self.request) {
            self.round_trip = Some(now.saturating_sub(at) as u32);
            self.asked = None;
        }
    }
}

/// Each new change turns a button round, and in the end the same ones are down as in the message. The newest comes first.
fn fits(mut down: u32, new: &[Option<Change>], after: Buttons) -> bool {
    for change in new.iter().rev() {
        match change {
            Some(c) if (down >> c.number & 1 == 1) != c.down => down ^= 1 << c.number,
            _ => return false,
        }
    }
    down == after.0
}
