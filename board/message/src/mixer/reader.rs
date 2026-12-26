use super::{Choice, Fault, KNOBS, Key, Knob, Message, News};
use crate::listener::{Head, Heard, Listener, New, Said};
use crate::{Buttons, Change, Counts, Flags, Unreadable};

/// Reads the messages of the mixer's board. Buttons, clocks and lost messages go by the same rules as on the player's board,
/// and by the same code. What is only here has rules with a K, in `../../../MIXER.md`.
///
/// Whoever owns the cable calls [`opened`](Reader::opened), [`take`](Reader::take) for each message in the order they came,
/// [`quiet`](Reader::quiet) at least every 20 ms when nothing is waiting, and [`closed`](Reader::closed).
#[derive(Debug, Clone)]
pub struct Reader {
    board: Listener<Message>,
    /// Where the mixer was told that each knob stands. `None`: not since the board is there.
    places: [Option<u16>; KNOBS],
    /// The same for the two turning switches, with 0 for not known.
    choice: Choice,
}

impl Default for Reader {
    fn default() -> Reader {
        Reader::new()
    }
}

impl Reader {
    pub fn new() -> Reader {
        Reader { board: Listener::new(), places: [None; KNOBS], choice: Choice::default() }
    }

    /// The mixer listens to the board from now on. [`News::Here`] follows when it knows what is true.
    pub fn opened(&mut self, now: u64, news: &mut impl FnMut(News)) {
        self.board.opened(now, &mut |heard| tell(heard, news));
    }

    /// The cable is out, or reading failed. Every button that was held is let go. The knobs stay where they were.
    pub fn closed(&mut self, now: u64, news: &mut impl FnMut(News)) {
        self.board.closed(now, &mut |heard| tell(heard, news));
    }

    /// Nothing is waiting to be read. Only then can silence be told from a mixer that was busy itself.
    pub fn quiet(&mut self, now: u64, news: &mut impl FnMut(News)) {
        self.board.quiet(now, &mut |heard| tell(heard, news));
    }

    /// One message, in the order they came.
    pub fn take(&mut self, now: u64, bytes: &[u8], news: &mut impl FnMut(News)) {
        let new = self.board.take(now, bytes, &mut |heard| tell(heard, news));
        let Some(New { message, before, at }) = new else { return };
        let Some(before) = before else {
            // K1: `Here` has just told all of this.
            let places = places(&message);
            self.places = places.map_or([None; KNOBS], |places| places.map(Some));
            self.choice = message.choice;
            if places.is_none() {
                news(News::Fault(Fault::NoKnobs));
            }
            return;
        };
        if places(&before).is_some() && places(&message).is_none() {
            // K3: nobody sees the knobs now, so what was told of them counts no more.
            self.places = [None; KNOBS];
            news(News::Fault(Fault::NoKnobs));
        }
        if message.flags.has(Flags::ALONE) && !before.flags.has(Flags::ALONE) {
            news(News::Fault(Fault::NoLights));
        }
        let clicks = i32::from(message.turns.wrapping_sub(before.turns) as i16);
        if clicks != 0 {
            news(News::Turned { clicks, at });
        }
        self.chosen(message.choice, at, news);
        self.moved(&message, at, news);
    }

    /// A number for [`Orders::request`](super::Orders::request). The same one until its reply is there, or given up.
    pub fn ask(&mut self, now: u64) -> u16 {
        self.board.ask(now)
    }

    /// How long the last request and its reply took together, in microseconds. It can't say how long one way takes.
    pub fn round_trip(&self) -> Option<u32> {
        self.board.round_trip()
    }

    /// What the mixer takes for down, one bit for each [`Key`].
    pub fn held(&self) -> u16 {
        self.board.held().0 as u16
    }

    pub fn is_here(&self) -> bool {
        self.board.is_here()
    }

    /// When the last message was made, on the clock of the mixer, and never later than now. `None` while the board isn't
    /// there. After a mixer stood still, old messages come first. What they say about the knobs is true now only when this
    /// lies behind the moment that it woke up.
    pub fn true_at(&self) -> Option<u64> {
        self.board.true_at()
    }

    /// What the board says about itself, in its last message.
    pub fn flags(&self) -> Flags {
        self.board.flags()
    }

    pub fn counts(&self) -> Counts {
        self.board.counts()
    }

    /// K2 and K3: the board leaves out what only trembles, so each difference is news.
    fn moved(&mut self, message: &Message, at: u64, news: &mut impl FnMut(News)) {
        let Some(places) = places(message) else { return };
        for ((knob, told), place) in Knob::ALL.into_iter().zip(&mut self.places).zip(places) {
            if told.replace(place) != Some(place) {
                news(News::Moved { knob, place, at });
            }
        }
    }

    /// K5: a switch that the board doesn't know for a moment, between two of its places, stays where it was.
    fn chosen(&mut self, now: Choice, at: u64, news: &mut impl FnMut(News)) {
        let known = |now: u8, old: u8| if now == 0 { old } else { now };
        let old = self.choice;
        self.choice = Choice { effect: known(now.effect, old.effect), channel: known(now.channel, old.channel) };
        if self.choice != old {
            news(News::Chosen { choice: self.choice, at });
        }
    }
}

impl Said for Message {
    fn parse(bytes: &[u8]) -> Result<Message, Unreadable> {
        Message::read(bytes)
    }

    fn head(&self) -> Head {
        let Message { flags, boot, number, reply, time, total, down, ignored, .. } = *self;
        // This board counts both kinds of odd movements together.
        Head { flags, boot, number, reply, time, total, down: Buttons(down.into()), ignored, bad_steps: 0 }
    }

    fn last(&self) -> &[Option<Change>] {
        &self.last
    }
}

/// Without the converter, the numbers in the message mean nothing.
fn places(message: &Message) -> Option<[u16; KNOBS]> {
    message.flags.has(Flags::WHEEL).then_some(message.places)
}

/// The same with the names of the mixer's buttons. A button that it doesn't know is no news.
fn tell(heard: Heard<Message>, news: &mut impl FnMut(News)) {
    let key = Key::from_number;
    let one = match heard {
        Heard::Here { again, message, at } => {
            let Message { flags, down: waiting, choice, .. } = *message;
            Some(News::Here { again, waiting, flags, places: places(message), choice, at })
        }
        Heard::Down { number, at } => key(number).map(|key| News::Down { key, at }),
        Heard::Up { number, at, why } => key(number).map(|key| News::Up { key, at, why }),
        Heard::Missed { unseen } => Some(News::Fault(Fault::Missed { unseen })),
        Heard::Confused => Some(News::Fault(Fault::Confused)),
        Heard::TooLate { number } => key(number).map(|key| News::Fault(Fault::TooLate { key })),
        Heard::Unreadable(why) => Some(News::Fault(Fault::Unreadable(why))),
        Heard::Gone(away) => Some(News::Gone(away)),
    };
    if let Some(one) = one {
        news(one);
    }
}
