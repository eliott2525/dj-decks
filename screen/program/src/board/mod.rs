//! The button board: what comes over its cable goes to the deck at once, on the thread that reads it, and the rest goes to
//! the show (rules B1 to B12 of `../../SPEC.md`). Nothing in this file knows where the bytes come from: from Linux
//! ([`usb`]), from a recording, or from a pretended board ([`sim`]).
use crate::{
    clock::{MS, Nanos},
    deck::DeckHandle,
    drawing::Order,
    events::Hands,
    show::Hand,
};
use board_message::{Away, Button as Key, Fault, Flags, News, Orders, Reader};
use deck_board::{Does, Feel, Moves};
use deck_face::{Glow, glow};
use serde_json::{Value, json};
use std::{
    io::Write,
    path::Path,
    sync::{
        Arc, OnceLock,
        mpsc::{SyncSender, sync_channel},
    },
    thread,
};

pub mod sim;
#[cfg(target_os = "linux")]
pub mod usb;

/// The lights go to the board at least this often. After 500 ms without a word, all of its lights blink.
const LIGHTS: Nanos = 80 * MS;
/// The lamps are looked at so often. A wheel that turns brings a message every millisecond.
const LAMPS: Nanos = 10 * MS;
/// The buttons that can have a light: the board has 16 places for them.
const LIT: [Key; 6] = [Key::Play, Key::Cue, Key::LoopIn, Key::LoopOut, Key::Four, Key::Eight];

/// What the show must know about the board. It says it on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    Here,
    /// The buttons do nothing until it is back.
    Gone,
    /// Something that went wrong a moment ago.
    Fault(Fault),
}

/// Reads the numbers of the wheel and the slider from this file, or takes the first values.
pub fn feel(file: Option<&Path>) -> Result<Feel, String> {
    let Some(file) = file else { return Ok(Feel::default()) };
    let text = std::fs::read_to_string(file).map_err(|err| format!("can't read {}: {err}", file.display()))?;
    Feel::read(&text).map_err(|why| format!("{}: {why}", file.display()))
}

/// One board, from its bytes to the deck.
pub struct Link {
    reader: Reader,
    moves: Moves,
    hands: Hands,
    deck: Arc<DeckHandle>,
    /// For the show, until somebody takes them.
    orders: Vec<Order>,
    is: Is,
    /// The last lights, and when they were given out.
    lights: Option<(Orders, Nanos)>,
    /// When the lamps of the deck were looked at.
    looked: Nanos,
    /// The news of the last call. It is kept so that it takes no new memory for each message.
    news: Vec<News>,
}

/// What the board does now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    /// Nobody has seen one since the program started. That is no fault: a window has none.
    Never,
    Here,
    Gone(Away),
}

impl Link {
    pub fn new(deck: Arc<DeckHandle>, feel: Feel) -> Link {
        deck.set_wheel(feel.wheel());
        Link {
            reader: Reader::new(),
            moves: Moves::new(feel),
            hands: Hands::new(deck.clone(), false),
            deck,
            orders: Vec::new(),
            is: Is::Never,
            lights: None,
            looked: 0,
            news: Vec::new(),
        }
    }

    /// The player can listen to the board from now on.
    pub fn opened(&mut self, now: Nanos) {
        self.lights = None;
        self.reads(now, |reader, now, all| reader.opened(now, &mut |news| all.push(news)));
    }

    /// One message. Give it everything that waits, in the order it came, before [`Link::quiet`].
    pub fn message(&mut self, now: Nanos, bytes: &[u8]) {
        self.reads(now, |reader, now, all| reader.take(now, bytes, &mut |news| all.push(news)));
        let Link { reader, moves, deck, hands, orders, .. } = self;
        let mut done = |does, at| do_it(deck, hands, orders, does, at);
        moves.message(reader, bytes, now / 1000, || deck.own_speed(now), &mut done);
    }

    /// Nothing is waiting to be read. Call it at least every 20 ms.
    pub fn quiet(&mut self, now: Nanos) {
        self.reads(now, |reader, now, all| reader.quiet(now, &mut |news| all.push(news)));
    }

    /// The cable is out, or the program ends. Nothing on the board is down any more.
    pub fn closed(&mut self, now: Nanos) {
        self.reads(now, |reader, now, all| reader.closed(now, &mut |news| all.push(news)));
    }

    fn reads(&mut self, now: Nanos, read: impl FnOnce(&mut Reader, u64, &mut Vec<News>)) {
        let mut all = std::mem::take(&mut self.news);
        read(&mut self.reader, now / 1000, &mut all);
        for news in all.drain(..) {
            self.hear(news, now);
        }
        self.news = all;
    }

    fn hear(&mut self, news: News, now: Nanos) {
        match news {
            News::Here { again, waiting, flags } => {
                log(&format!(
                    "it is here{}. Down already: {waiting}{}{}{}",
                    if again { " again" } else { "" },
                    if flags.has(Flags::WHEEL) { "" } else { ". No wheel" },
                    if flags.has(Flags::HUNG) { ". Its program hung" } else { "" },
                    if flags.has(Flags::SIMULATED) { ". SIMULATED" } else { "" },
                ));
                self.is = Is::Here;
                self.orders.push(Order::Board(Said::Here));
            }
            News::Gone(away) => {
                log(&format!("it is gone: {away:?}. {:?}", self.reader.counts()));
                self.is = Is::Gone(away);
                self.orders.push(Order::Board(Said::Gone));
            }
            News::Fault(fault) => {
                log(&format!("{fault} ({fault:?})"));
                self.orders.push(Order::Board(Said::Fault(fault)));
            }
            _ => {}
        }
        let Link { moves, deck, hands, orders, .. } = self;
        moves.news(&news, now / 1000, || deck.own_speed(now), &mut |does, at| do_it(deck, hands, orders, does, at));
    }

    /// What the show must hear, since the last time.
    pub fn orders(&mut self) -> std::vec::Drain<'_, Order> {
        self.orders.drain(..)
    }

    /// The bytes for the board, when it is time for them: the lights changed, or it heard nothing for a while. Write them at
    /// once, because the round trip counts from here.
    pub fn lights(&mut self, now: Nanos) -> Option<[u8; Orders::SIZE]> {
        if !self.reader.is_here() || now.saturating_sub(self.looked) < LAMPS {
            return None;
        }
        self.looked = now;
        let (deck, _) = self.deck.deck(now);
        let mut lights = Orders::default();
        for key in LIT {
            let bit = 1 << key.number();
            match deck_board::button(key).map_or(Glow::Off, |button| glow(&deck, button)) {
                Glow::Off => {}
                Glow::On => lights.on |= bit,
                Glow::Blinks => lights.blink |= bit,
            }
        }
        if let Some((last, at)) = self.lights
            && last == lights
            && now.saturating_sub(at) < LIGHTS
        {
            return None;
        }
        self.lights = Some((lights, now));
        Some(Orders { request: self.reader.ask(now / 1000), ..lights }.write())
    }

    /// The last lights couldn't be written. They are tried again a moment later.
    pub fn not_written(&mut self) {
        self.lights = None;
    }

    /// For a test: what the player knows of the board.
    pub fn told(&self) -> Value {
        let (is, why) = match self.is {
            Is::Never => ("never", None),
            Is::Here => ("here", None),
            Is::Gone(away) => ("gone", Some(format!("{away:?}").to_lowercase())),
        };
        let (flags, counts) = (self.reader.flags(), self.reader.counts());
        let lights = self.lights.filter(|_| self.reader.is_here()).map(|(lights, _)| lights).unwrap_or_default();
        let names = |bits: u16| board_message::Buttons(bits.into()).to_string();
        json!({
            "is": is, "why": why, "held": self.reader.held().to_string(),
            "simulated": flags.has(Flags::SIMULATED), "wheel": flags.has(Flags::WHEEL),
            "lights": names(lights.on), "blinks": names(lights.blink), "round_trip_us": self.reader.round_trip(),
            "messages": counts.messages, "lost": counts.messages_lost, "changes": counts.changes,
            "recovered": counts.recovered, "missed": counts.missed, "too_late": counts.too_late, "gone": counts.gone,
        })
    }
}

/// Does what a hand did on the board, at the moment it was made, in microseconds.
fn do_it(deck: &DeckHandle, hands: &mut Hands, orders: &mut Vec<Order>, does: Does, at: u64) {
    let when = at * 1000;
    let mut give = |hands: Vec<Hand>| orders.extend(hands.into_iter().map(|hand| Order::Hand(hand, when)));
    match does {
        Does::Button(button, down) => give(hands.button(button, down, when)),
        Does::Lost(button) => give(hands.lost(button, when)),
        Does::Turn(clicks) => give(hands.turn(clicks, when)),
        Does::Tempo(tempo) => deck.act(deck_controls::Act::Tempo(tempo), when),
        Does::Hand { gone, top } => deck.wheel(gone, top, when),
        Does::Nudge(seconds) => deck.wheel_nudge(seconds, when),
    }
}

/// Writes a line for whoever looks for a fault. A log that is full, or that nobody reads, can hold up its writer for ever.
/// So a thread of its own writes it, and what has no room is left out: no press may wait for that.
fn log(what: &str) {
    static LOG: OnceLock<Option<SyncSender<String>>> = OnceLock::new();
    let log = LOG.get_or_init(|| {
        let (to, from) = sync_channel::<String>(64);
        let write = move || {
            for line in from {
                let _ = writeln!(std::io::stderr(), "Button board: {line}");
            }
        };
        thread::Builder::new().name("log".into()).spawn(write).ok().map(|_| to)
    });
    if let Some(log) = log {
        let _ = log.try_send(what.into());
    }
}
