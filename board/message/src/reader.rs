use crate::listener::{Head, Heard, Listener, New, Said};
use crate::{Button, Buttons, Change, Counts, Fault, Flags, Message, News, Unreadable};

/// After the board came back, the tempo stays until the slider has moved this far: 1 mm of 100.
pub const TAKE_OVER: u16 = 655;
/// A smaller movement of the tempo slider is no news: 0.024 mm of 100. A first value, until we have measured a slider.
pub const TEMPO_STEP: u16 = 16;
/// The two tracks of the slider may differ by this much: 2%.
pub const TRACKS_APART: u16 = 1_310;

/// Reads the messages of one board. It knows what each button did, also when messages are lost, when the board starts again
/// and when the cable is pulled.
///
/// Whoever owns the cable calls [`opened`](Reader::opened), [`take`](Reader::take) for each message in the order they came,
/// [`quiet`](Reader::quiet) at least every 20 ms when nothing is waiting, and [`closed`](Reader::closed).
#[derive(Debug, Clone)]
pub struct Reader {
    board: Listener<Message>,
    tempo: Tempo,
    tracks_bad: bool,
    place: i64,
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
        Reader { board: Listener::new(), tempo: Tempo::Unknown, tracks_bad: false, place: 0 }
    }

    /// The player listens to the board from now on. Its first message says what is down.
    pub fn opened(&mut self, now: u64, news: &mut impl FnMut(News)) {
        self.board.opened(now, &mut |heard| tell(heard, news));
    }

    /// The cable is out, or reading failed. Everything that was held is let go.
    pub fn closed(&mut self, now: u64, news: &mut impl FnMut(News)) {
        self.board.closed(now, &mut |heard| tell(heard, news));
    }

    /// Nothing is waiting to be read. Only then can silence be told from a player that was busy itself.
    pub fn quiet(&mut self, now: u64, news: &mut impl FnMut(News)) {
        self.board.quiet(now, &mut |heard| tell(heard, news));
    }

    /// One message, in the order they came.
    pub fn take(&mut self, now: u64, bytes: &[u8], news: &mut impl FnMut(News)) {
        let new = self.board.take(now, bytes, &mut |heard| tell(heard, news));
        let Some(New { message, before, at }) = new else { return };
        if let Some(before) = before {
            if before.flags.has(Flags::WHEEL) && !message.flags.has(Flags::WHEEL) {
                news(News::Fault(Fault::NoWheel));
            }
            if message.flags.has(Flags::ALONE) && !before.flags.has(Flags::ALONE) {
                news(News::Fault(Fault::NoLights));
            }
            self.turned(&before, &message, at, news);
        } else if self.tempo != Tempo::Unknown {
            self.tempo = Tempo::Again;
        }
        self.tempo(&message, at, news);
    }

    /// A number for [`Orders::request`](crate::Orders::request). The same one until its reply is there, or given up.
    pub fn ask(&mut self, now: u64) -> u16 {
        self.board.ask(now)
    }

    /// How long the last request and its reply took together, in microseconds. It can't say how long one way takes.
    pub fn round_trip(&self) -> Option<u32> {
        self.board.round_trip()
    }

    /// What the player takes for down.
    pub fn held(&self) -> Buttons {
        self.board.held()
    }

    pub fn is_here(&self) -> bool {
        self.board.is_here()
    }

    /// What the board says about itself, in its last message.
    pub fn flags(&self) -> Flags {
        self.board.flags()
    }

    pub fn counts(&self) -> Counts {
        self.board.counts()
    }

    fn turned(&mut self, before: &Message, message: &Message, at: u64, news: &mut impl FnMut(News)) {
        let clicks = i32::from(message.browse.wrapping_sub(before.browse) as i16);
        let steps = message.wheel.wrapping_sub(before.wheel) as i32;
        if clicks != 0 {
            news(News::Browse { clicks, at });
        }
        // A hand that was there before the board does nothing until it left, and that goes for what it turns too.
        if steps != 0 && !self.board.waiting().has(Button::Hand) {
            self.place += i64::from(steps);
            news(News::Wheel { steps, place: self.place, at });
        }
    }

    fn tempo(&mut self, message: &Message, at: u64, news: &mut impl FnMut(News)) {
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
}

impl Said for Message {
    fn parse(bytes: &[u8]) -> Result<Message, Unreadable> {
        Message::read(bytes)
    }

    fn head(&self) -> Head {
        let Message { flags, boot, number, reply, time, total, down, ignored, bad_steps, .. } = *self;
        Head { flags, boot, number, reply, time, total, down, ignored, bad_steps }
    }

    fn last(&self) -> &[Option<Change>] {
        &self.last
    }
}

/// The same with the names of the player's buttons. A button that it doesn't know is no news.
fn tell(heard: Heard<Message>, news: &mut impl FnMut(News)) {
    let button = Button::from_number;
    let one = match heard {
        Heard::Here { again, message, .. } => Some(News::Here { again, waiting: message.down, flags: message.flags }),
        Heard::Down { number, at } => button(number).map(|button| News::Down { button, at }),
        Heard::Up { number, at, why } => button(number).map(|button| News::Up { button, at, why }),
        Heard::Missed { unseen } => Some(News::Fault(Fault::Missed { unseen })),
        Heard::Confused => Some(News::Fault(Fault::Confused)),
        Heard::TooLate { number } => button(number).map(|button| News::Fault(Fault::TooLate { button })),
        Heard::Unreadable(why) => Some(News::Fault(Fault::Unreadable(why))),
        Heard::Gone(away) => Some(News::Gone(away)),
    };
    if let Some(one) = one {
        news(one);
    }
}

fn middle(tracks: [u16; 2]) -> u16 {
    ((u32::from(tracks[0]) + u32::from(tracks[1])) / 2) as u16
}
