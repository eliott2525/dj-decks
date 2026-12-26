use board_message::{Button, Fault, Flags, Message, News, Reader, Why};
use board_tapes::Line;
use deck_board::{Does, Feel, Micros, Moves, Top};
use std::collections::VecDeque;

/// The speed of a deck whose track plays, without a change of its tempo.
pub const PLAYS: f64 = 1.0;
/// The speed of a deck that is paused.
pub const PAUSED: f64 = 0.0;
/// When nothing comes, the player looks this often if the board still talks.
const QUIET: Micros = 10_000;

/// Where the wheel stood when the board made one message.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// On the clock of the board. Here it starts at 0 and never goes round.
    pub at: Micros,
    /// All steps so far.
    pub place: i64,
    pub hand: bool,
    /// So many messages before this one never came.
    pub lost: u32,
    /// Nobody knows how the wheel came here: it is the first point, or the board or its sensor was away.
    pub fresh: bool,
}

/// One hand on the top of the wheel, as the player took it. Times are on the clock of the board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Touch {
    pub down: Micros,
    /// When the hand let go. `None`: nobody saw that.
    pub up: Option<Micros>,
    /// Seconds of music that the record moved, under the hand and in the throw after it.
    pub gone: f64,
    /// The record turned on with the wheel.
    pub thrown: bool,
}

/// What came over the cable, ready to be measured.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub points: Vec<Point>,
    pub touches: Vec<Touch>,
    /// What the player took for a push at the edge: when, and how many seconds of music.
    pub nudges: Vec<(Micros, f64)>,
    /// How much later than the quickest ones the messages came in which the wheel had moved.
    pub late: Vec<Micros>,
    /// How often the board or the sensor of the wheel was away.
    pub breaks: u32,
    /// A hand was on the wheel before the player knew the board. The player ignores that hand.
    pub held_before: bool,
    /// The hands were pretended.
    pub simulated: bool,
    /// What the player would show on its screen, without what is about the slider and the buttons.
    pub faults: Vec<String>,
}

impl Seen {
    fn does(&mut self, does: Does, at: Micros) {
        match does {
            Does::Hand { top: Top::Down, .. } => {
                self.touches.push(Touch { down: at, up: None, gone: 0.0, thrown: false });
            }
            Does::Hand { gone, top } => {
                if let Some(touch) = self.touches.last_mut() {
                    touch.gone = gone;
                    touch.thrown |= top == Top::Throws;
                }
            }
            Does::Nudge(by) => self.nudges.push((at, by.plays)),
            _ => {}
        }
    }
}

/// Goes once through what comes over the cable, as the player does.
#[derive(Debug)]
pub struct Watch {
    /// The speed of the deck beside the wheel. What is a throw, and when it ends, depends on it.
    deck: f64,
    reader: Reader,
    moves: Moves,
    seen: Seen,
    /// The last message, and its time on the clock of [`Point::at`].
    last: Option<(Message, Micros)>,
    /// When the first message came, on the clock of the player.
    began: Option<Micros>,
    /// The count of the wheel at the last point. `None`: the next point is a fresh one.
    count: Option<u32>,
    /// What the hand did in the message that is being read: down or up, and when.
    hands: VecDeque<(bool, Micros)>,
}

impl Watch {
    pub fn new(feel: Feel, deck: f64) -> Watch {
        Watch {
            deck,
            reader: Reader::new(),
            moves: Moves::new(feel),
            seen: Seen::default(),
            last: None,
            began: None,
            count: None,
            hands: VecDeque::new(),
        }
    }

    /// A whole recording, beside a deck at this speed.
    pub fn tape(lines: &[(Micros, Line)], feel: Feel, deck: f64) -> Seen {
        let mut watch = Watch::new(feel, deck);
        let mut now = lines.first().map_or(0, |(at, _)| *at);
        for (at, line) in lines {
            while now + QUIET < *at {
                now += QUIET;
                watch.quiet(now);
            }
            now = *at;
            watch.line(now, line);
        }
        watch.seen
    }

    pub fn seen(&self) -> &Seen {
        &self.seen
    }

    /// The player knows the board, so what the wheel does counts.
    pub fn is_here(&self) -> bool {
        self.reader.is_here()
    }

    /// The sensor of the wheel answers, so the last point is where the wheel is now.
    pub fn sees(&self) -> bool {
        self.count.is_some()
    }

    pub fn line(&mut self, now: Micros, line: &Line) {
        match line {
            Line::Opened => self.reads(now, |reader, all| reader.opened(now, &mut |news| all.push(news))),
            Line::Closed => self.reads(now, |reader, all| reader.closed(now, &mut |news| all.push(news))),
            Line::Message(bytes) => self.message(now, bytes),
            Line::End => {}
        }
    }

    /// Nothing is waiting to be read. Call it at least every 20 ms.
    pub fn quiet(&mut self, now: Micros) {
        self.reads(now, |reader, all| reader.quiet(now, &mut |news| all.push(news)));
    }

    fn message(&mut self, now: Micros, bytes: &[u8]) {
        self.hands.clear();
        let Ok(message) = Message::read(bytes) else {
            return self.reads(now, |reader, all| reader.take(now, bytes, &mut |news| all.push(news)));
        };
        self.seen.simulated |= message.flags.has(Flags::SIMULATED);
        let mut lost = 0;
        let began = *self.began.get_or_insert(now);
        let at = match self.last {
            Some((last, at)) if goes_on(&last, &message) => {
                let at = at + u64::from(message.time.wrapping_sub(last.time));
                lost = u32::from(message.number.wrapping_sub(last.number).saturating_sub(1));
                let new = message.total.wrapping_sub(last.total) as usize;
                for change in message.last.iter().take(new).rev().flatten() {
                    if change.number == Button::Hand.number() {
                        let ago = u64::from(change.age.unwrap_or(0));
                        self.hands.push_back((change.down, at.saturating_sub(ago)));
                    }
                }
                at
            }
            // The board started again, and so did its clock.
            Some((_, at)) => at.max(now.saturating_sub(began)),
            None => 0,
        };
        self.last = Some((message, at));
        self.reads(now, |reader, all| reader.take(now, bytes, &mut |news| all.push(news)));
        let Watch { deck, reader, moves, seen, .. } = self;
        moves.message(reader, bytes, now, || *deck, &mut |does, _| seen.does(does, at));
        self.point(&message, at, lost);
    }

    fn point(&mut self, message: &Message, at: Micros, lost: u32) {
        if !self.reader.is_here() {
            return;
        }
        if !message.flags.has(Flags::WHEEL) {
            return self.away();
        }
        let steps = self.count.replace(message.wheel).map(|count| message.wheel.wrapping_sub(count) as i32);
        let last = self.seen.points.last().copied();
        if steps.is_some() && last.is_some_and(|last| at <= last.at) {
            // The same message twice.
            return;
        }
        self.seen.points.push(Point {
            at,
            place: last.map_or(0, |last| last.place) + i64::from(steps.unwrap_or(0)),
            hand: message.down.has(Button::Hand),
            lost: if steps.is_some() { lost } else { 0 },
            fresh: steps.is_none(),
        });
    }

    /// Nobody sees the wheel any more.
    fn away(&mut self) {
        self.seen.breaks += u32::from(self.count.take().is_some());
    }

    fn reads(&mut self, now: Micros, read: impl FnOnce(&mut Reader, &mut Vec<News>)) {
        let mut all = Vec::new();
        read(&mut self.reader, &mut all);
        for news in all {
            self.hear(news, now);
        }
        if !self.reader.is_here() {
            self.away();
        }
    }

    fn hear(&mut self, news: News, now: Micros) {
        let mut at = self.last.map_or(0, |(_, at)| at);
        let mut let_go = false;
        match news {
            News::Here { waiting, .. } => self.seen.held_before |= waiting.has(Button::Hand),
            News::Down { button: Button::Hand, .. } => at = self.moment(true, at),
            News::Up { button: Button::Hand, why, .. } => {
                let_go = why == Why::Finger;
                if let_go {
                    at = self.moment(false, at);
                }
            }
            News::Wheel { at: made, .. } => self.seen.late.push(now.saturating_sub(made)),
            News::Fault(Fault::TooLate { .. } | Fault::TempoTracks { .. }) => {}
            News::Fault(fault) => self.seen.faults.push(fault.to_string()),
            _ => {}
        }
        let Watch { deck, moves, seen, .. } = self;
        moves.news(&news, now, || *deck, &mut |does, _| seen.does(does, at));
        if let_go && let Some(touch) = seen.touches.last_mut() {
            touch.up = Some(at);
        }
    }

    /// When the hand came or went, on the clock of the board. The reader says it on the clock of the player.
    fn moment(&mut self, down: bool, message: Micros) -> Micros {
        while let Some((was, at)) = self.hands.pop_front() {
            if was == down {
                return at;
            }
        }
        message
    }
}

/// Both messages come from the same start of the board. The reader decides it in the same way.
fn goes_on(last: &Message, next: &Message) -> bool {
    next.boot == last.boot && next.time.wrapping_sub(last.time) <= u32::MAX / 2
}
