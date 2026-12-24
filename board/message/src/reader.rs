use crate::clock::Clock;
use crate::{Away, Button, Buttons, Change, Counts, Fault, Flags, KEPT, Message, News, Why};

/// The board is gone when it says nothing for this long, in microseconds. It speaks at least every 10 ms.
pub const SILENT: u64 = 100_000;
/// A press that is older than this does nothing, in microseconds. The engine has the same limit (its rule 3).
pub const TOO_LATE: u64 = 1_000_000;
/// After the board came back, the tempo stays until the slider has moved this far: 1 mm of 100.
pub const TAKE_OVER: u16 = 655;
/// A smaller movement of the tempo slider is no news: 0.024 mm of 100. A first value, until we have measured a slider.
pub const TEMPO_STEP: u16 = 16;
/// The two tracks of the slider may differ by this much: 2%.
pub const TRACKS_APART: u16 = 1_310;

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

/// Reads the messages of one board. It knows what each button did, also when messages are lost, when the board starts again
/// and when the cable is pulled.
///
/// Whoever owns the cable calls [`opened`](Reader::opened), [`take`](Reader::take) for each message in the order they came,
/// [`quiet`](Reader::quiet) at least every 20 ms when nothing is waiting, and [`closed`](Reader::closed).
#[derive(Debug, Clone)]
pub struct Reader {
    link: Option<Link>,
    /// A board was there before.
    met: bool,
    /// Its start number and its count of changes, when it was only out of reach and may have gone on.
    lost: Option<(u16, u32)>,
    tempo: Tempo,
    tracks_bad: bool,
    place: i64,
    /// The time of the last news of a button. A later one is never before it.
    last_at: u64,
    request: u16,
    asked: Option<u64>,
    round_trip: Option<u32>,
    counts: Counts,
}

#[derive(Debug, Clone)]
struct Link {
    /// The last message, or the moment that the player began to listen.
    heard: u64,
    bad: bool,
    /// The player knows that nothing comes.
    silent: bool,
    board: Option<Board>,
}

/// What we know of the board since its first message.
#[derive(Debug, Clone)]
struct Board {
    last: Message,
    /// The time of the last message, without going round.
    time: u64,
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

impl Board {
    /// The moment this long before the last message, on the clock of the player. Never later than now.
    fn on_our_clock(&self, now: u64, ago: u32) -> u64 {
        let at = self.time as i64 - i64::from(ago) + self.clock.apart();
        at.clamp(0, now as i64) as u64
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tempo {
    Unknown,
    /// The board was gone. Where the slider stands next is the place it has to leave.
    Again,
    /// The slider rules, and this is what it said last.
    Follow(u16),
    /// The tempo stays until the slider has left this place.
    Wait(u16),
}

impl Default for Reader {
    fn default() -> Reader {
        Reader::new()
    }
}

impl Reader {
    pub fn new() -> Reader {
        Reader {
            link: None,
            met: false,
            lost: None,
            tempo: Tempo::Unknown,
            tracks_bad: false,
            place: 0,
            last_at: 0,
            request: 0,
            asked: None,
            round_trip: None,
            counts: Counts::default(),
        }
    }

    /// The player listens to the board from now on. Its first message says what is down.
    pub fn opened(&mut self, now: u64, news: &mut impl FnMut(News)) {
        self.closed(now, news);
        self.link = Some(Link { heard: now, bad: false, silent: false, board: None });
    }

    /// The cable is out, or reading failed. Everything that was held is let go.
    pub fn closed(&mut self, now: u64, news: &mut impl FnMut(News)) {
        self.let_all_go(now, Away::Unplugged, news);
        self.link = None;
    }

    /// Nothing is waiting to be read. Only then can silence be told from a player that was busy itself.
    pub fn quiet(&mut self, now: u64, news: &mut impl FnMut(News)) {
        if self.link.as_ref().is_some_and(|l| now.saturating_sub(l.heard) > SILENT) {
            self.let_all_go(now, Away::Silent, news);
        }
    }

    /// One message, in the order they came.
    pub fn take(&mut self, now: u64, bytes: &[u8], news: &mut impl FnMut(News)) {
        let link = self.link.get_or_insert(Link { heard: now, bad: false, silent: false, board: None });
        let message = match Message::read(bytes) {
            Ok(message) => message,
            Err(why) => {
                // Such a board says nothing that counts, so it is soon silent. Once is enough to say why.
                if !core::mem::replace(&mut link.bad, true) {
                    news(News::Fault(Fault::Unreadable(why)));
                }
                return;
            }
        };
        (link.heard, link.bad, link.silent) = (now, false, false);
        self.counts.messages += 1;
        let Some(board) = &mut link.board else {
            return self.begin(now, message);
        };

        // The same start number by chance: then its clock went back.
        let passed = message.time.wrapping_sub(board.last.time);
        if message.boot != board.last.boot || passed > u32::MAX / 2 {
            self.let_all_go(now, Away::Restarted, news);
            return self.begin(now, message);
        }
        if message == board.last {
            return;
        }
        board.time += u64::from(passed);
        board.clock.heard(now, board.time);
        if let Some(settling) = &mut board.settling {
            let over = settling.heard(now, board.time, message.total);
            let total = settling.total;
            (board.last, board.waiting) = (message, message.down);
            if over {
                board.settling = None;
                self.settled(now, &message, total, news);
            }
            return;
        }
        self.counts.messages_lost += u64::from(message.number.wrapping_sub(board.last.number).saturating_sub(1));
        self.counts.ignored += u64::from(message.ignored.wrapping_sub(board.last.ignored));
        self.counts.bad_steps += u64::from(message.bad_steps.wrapping_sub(board.last.bad_steps));
        self.buttons(now, &message, news);
        let before = self.flags();
        if before.has(Flags::WHEEL) && !message.flags.has(Flags::WHEEL) {
            news(News::Fault(Fault::NoWheel));
        }
        if message.flags.has(Flags::ALONE) && !before.has(Flags::ALONE) {
            news(News::Fault(Fault::NoLights));
        }
        self.turned(now, &message, news);
        self.tempo(now, &message, news);
        self.replied(now, &message);
        if let Some(board) = self.board() {
            board.last = message;
        }
    }

    /// A number for [`Orders::request`](crate::Orders::request). The same one until its reply is there, or given up.
    pub fn ask(&mut self, now: u64) -> u16 {
        if self.asked.is_none_or(|at| now.saturating_sub(at) > NO_REPLY) {
            self.request = self.request.wrapping_add(1).max(1);
            self.asked = Some(now);
        }
        self.request
    }

    /// How long the last request and its reply took together, in microseconds. It can't say how long one way takes.
    pub fn round_trip(&self) -> Option<u32> {
        self.round_trip
    }

    /// What the player takes for down.
    pub fn held(&self) -> Buttons {
        self.link.as_ref().and_then(|l| l.board.as_ref()).map_or(Buttons::NONE, |b| b.held)
    }

    pub fn is_here(&self) -> bool {
        self.link.as_ref().and_then(|l| l.board.as_ref()).is_some_and(|b| b.settling.is_none())
    }

    /// What the board says about itself, in its last message.
    pub fn flags(&self) -> Flags {
        self.link.as_ref().and_then(|l| l.board.as_ref()).map_or(Flags::default(), |b| b.last.flags)
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    fn board(&mut self) -> Option<&mut Board> {
        self.link.as_mut().and_then(|l| l.board.as_mut())
    }

    /// The first message. Nothing in it is a press.
    fn begin(&mut self, now: u64, message: Message) {
        let Some(link) = &mut self.link else { return };
        let time = u64::from(message.time);
        let clock = Clock::new(now, time);
        let settling = Some(Settling::new(now, time, message.total));
        link.board = Some(Board { last: message, time, clock, held: Buttons::NONE, waiting: message.down, settling });
        self.asked = None;
    }

    /// From this message on, changes count. `total` was their count when the player began to hear what is true now.
    fn settled(&mut self, now: u64, message: &Message, total: u32, news: &mut impl FnMut(News)) {
        news(News::Here { again: self.met, waiting: message.down, flags: message.flags });
        if let Some((_, total)) = self.lost.filter(|(boot, _)| *boot == message.boot) {
            // The same board went on without us. Even one change is too old to be done now, so it shows.
            self.missed(message.total.wrapping_sub(total), 1, news);
        } else {
            // A press since then was not done, so it shows. A finger that only let go has lost nothing.
            let unseen = message.total.wrapping_sub(total);
            let new = message.last.get(..unseen as usize);
            if new.is_none_or(|new| new.iter().flatten().any(|c| c.down)) {
                self.missed(unseen, 1, news);
            }
        }
        self.met = true;
        if self.tempo != Tempo::Unknown {
            self.tempo = Tempo::Again;
        }
        self.tempo(now, message, news);
    }

    fn let_all_go(&mut self, now: u64, away: Away, news: &mut impl FnMut(News)) {
        let Some(link) = &mut self.link else { return };
        // Told already, unless the cable is out now too.
        let known = core::mem::replace(&mut link.silent, away == Away::Silent) && away == Away::Silent;
        match link.board.take().filter(|b| b.settling.is_none()) {
            Some(board) => {
                self.counts.gone += 1;
                self.lost = (away != Away::Restarted).then_some((board.last.boot, board.last.total));
                for number in board.held.numbers() {
                    self.up(number, now, Why::Gone, news);
                }
                news(News::Gone(away));
            }
            None if away != Away::Restarted && !known => news(News::Gone(away)),
            None => {}
        }
    }

    fn up(&mut self, number: u8, at: u64, why: Why, news: &mut impl FnMut(News)) {
        self.last_at = at.max(self.last_at);
        if let Some(button) = Button::from_number(number) {
            news(News::Up { button, at: self.last_at, why });
        }
    }

    fn buttons(&mut self, now: u64, message: &Message, news: &mut impl FnMut(News)) {
        let Some(board) = self.board() else { return };
        let before = board.held.0 | board.waiting.0;
        let unseen = message.total.wrapping_sub(board.last.total);
        let skipped = message.number.wrapping_sub(board.last.number) > 1;
        if self.missed(unseen, KEPT as u32 + 1, news) {
            return self.put_right(now, message.down, news);
        }
        let new = message.last.get(..unseen as usize).filter(|new| fits(before, new, message.down));
        let Some(new) = new else {
            news(News::Fault(Fault::Confused));
            return self.put_right(now, message.down, news);
        };
        for change in new.iter().rev().flatten() {
            self.change(now, *change, news);
        }
        self.counts.changes += u64::from(unseen);
        self.counts.recovered += if skipped { u64::from(unseen) } else { 0 };
    }

    /// Shows that this many changes went by, when they are too many. A count that went back is something else.
    fn missed(&mut self, unseen: u32, too_many: u32, news: &mut impl FnMut(News)) -> bool {
        let missed = (too_many..=u32::MAX / 2).contains(&unseen);
        if missed {
            self.counts.missed += 1;
            news(News::Fault(Fault::Missed { unseen }));
        }
        missed
    }

    /// One change that nobody has seen yet.
    fn change(&mut self, now: u64, change: Change, news: &mut impl FnMut(News)) {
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
                self.up(number, at, Why::Finger, news);
            }
            return;
        }
        if late {
            board.waiting.put(number, true);
            self.counts.too_late += 1;
            if let Some(button) = Button::from_number(number) {
                news(News::Fault(Fault::TooLate { button }));
            }
        } else {
            board.held.put(number, true);
            self.last_at = at;
            if let Some(button) = Button::from_number(number) {
                news(News::Down { button, at });
            }
        }
    }

    /// The list can't be trusted, so only what is down counts. A button that came up is let go. One that went down does
    /// nothing: nobody knows if it was meant for now.
    fn put_right(&mut self, now: u64, down: Buttons, news: &mut impl FnMut(News)) {
        let Some(board) = self.board() else { return };
        let gone = Buttons(board.held.0 & !down.0);
        board.held.0 &= down.0;
        board.waiting = Buttons(down.0 & !board.held.0);
        for number in gone.numbers() {
            self.up(number, now, Why::Missed, news);
        }
    }

    fn turned(&mut self, now: u64, message: &Message, news: &mut impl FnMut(News)) {
        let Some(board) = self.board() else { return };
        let at = board.on_our_clock(now, 0);
        let clicks = i32::from(message.browse.wrapping_sub(board.last.browse) as i16);
        let steps = message.wheel.wrapping_sub(board.last.wheel) as i32;
        if clicks != 0 {
            news(News::Browse { clicks, at });
        }
        // A hand that was there before the board does nothing until it left, and that goes for what it turns too.
        if steps != 0 && !board.waiting.has(Button::Hand) {
            self.place += i64::from(steps);
            news(News::Wheel { steps, place: self.place, at });
        }
    }

    fn tempo(&mut self, now: u64, message: &Message, news: &mut impl FnMut(News)) {
        let Some(board) = self.board() else { return };
        let at = board.on_our_clock(now, 0);
        let apart = message.tempo[0].abs_diff(message.tempo[1]);
        if apart > TRACKS_APART {
            if !core::mem::replace(&mut self.tracks_bad, true) {
                news(News::Fault(Fault::TempoTracks { apart }));
            }
            return;
        }
        self.tracks_bad = false;
        let place = middle(message.tempo);
        let moved = match self.tempo {
            Tempo::Again => {
                self.tempo = Tempo::Wait(place);
                false
            }
            Tempo::Unknown => true,
            Tempo::Follow(last) => place.abs_diff(last) >= TEMPO_STEP,
            Tempo::Wait(from) => place.abs_diff(from) > TAKE_OVER,
        };
        if moved {
            self.tempo = Tempo::Follow(place);
            news(News::Tempo { place, at });
        }
    }

    fn replied(&mut self, now: u64, message: &Message) {
        if let Some(at) = self.asked.filter(|_| message.reply == self.request) {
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

fn middle(tracks: [u16; 2]) -> u16 {
    ((u32::from(tracks[0]) + u32::from(tracks[1])) / 2) as u16
}
