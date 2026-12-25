//! The board behind the knobs. One thread reads it and turns the controls of the mixer, and another one writes its lights.
//! What a knob means is decided in `mixer-panel`, and what a lost message means in `board-message`.
//!
//! No thread of the sound waits for anything in here: both sides only read and write single numbers.
//!
//! [`Link`] is all of it without a cable and without a clock. [`follow`] is the cable, on Linux.

use crate::known::Known;
use board_message::Flags;
use board_message::mixer::{News, Orders, Reader};
use mixer_core::Control;
use mixer_live::{Nanos, Shared};
use mixer_panel::Panel;
use std::sync::Arc;

const MS: Nanos = 1_000_000;
/// Without a message, the thread wakes up this often, in milliseconds: for a silent board, and for its lights.
const WAKE: u16 = 10;
/// While a control is on its way to its knob, this often.
const WALK: u16 = 1;
/// The lights get news this often.
pub const LIGHTS: Nanos = 10 * MS;
/// The mixer stood still, and the board isn't there. It waits this long for one that says that a slider was closed, before it
/// goes on with the last places.
pub const NO_BOARD: Nanos = 1000 * MS;
/// A board that was plugged in meanwhile gets that time again. But one whose cable goes in and out can't keep the music away
/// for longer than this.
pub const AT_MOST: Nanos = 3000 * MS;

/// Whoever is told what comes over the cable. All times are those of one clock that never jumps back.
pub trait Listens {
    /// A cable is in.
    fn opened(&mut self, now: Nanos);
    /// The cable is out.
    fn closed(&mut self, now: Nanos);
    fn message(&mut self, now: Nanos, bytes: &[u8]);
    /// At `now`, nothing waited to be read. This comes again and again, also without a cable.
    fn quiet(&mut self, now: Nanos);
    /// How long nothing has to happen when no message comes, in milliseconds.
    fn may_wait(&self) -> u16;
    /// What the board should show, when it is time to say it.
    fn orders(&mut self, now: Nanos) -> Option<Orders>;
    /// The next sentence for a person.
    fn says(&mut self) -> Option<String>;
}

const CONTROLS: usize = Control::ALL.len();

/// The controls, and the last number of each that the knobs have told or that a script has put there.
struct Turns {
    shared: Arc<Shared>,
    last: [Option<f32>; CONTROLS],
    /// Those that a script moved away from their knob, one bit for each.
    aside: u32,
    /// Those of them that nobody was told about yet.
    new: u32,
}

impl Turns {
    fn turn(&mut self, control: Control, value: f32) {
        self.shared.turn(control, value);
        for (i, (last, one)) in self.last.iter_mut().zip(Control::ALL).enumerate() {
            if one == control {
                *last = Some(value);
                self.aside &= !(1 << i);
            }
        }
    }

    /// Tells the panel what a script has turned since the last time.
    fn scripts(&mut self, panel: &mut Panel) {
        for (i, (last, control)) in self.last.iter_mut().zip(Control::ALL).enumerate() {
            let at = self.shared.at(control);
            if last.is_some_and(|last| last.to_bits() != at.to_bits()) {
                *last = Some(at);
                panel.put_aside(control, at);
                self.new |= !self.aside & 1 << i;
                self.aside |= 1 << i;
            }
        }
    }

    /// A sentence when a script moved one more control away from its knob.
    fn says(&mut self) -> Option<String> {
        let new = std::mem::take(&mut self.new);
        if new == 0 {
            return None;
        }
        let names = Control::ALL.into_iter().enumerate().filter(|(i, _)| new >> i & 1 == 1);
        let names: Vec<String> = names.map(|(_, control)| format!("{control:?}")).collect();
        Some(format!(
            "A script has moved {}: not where the real knobs have it. The next move of the knob counts again",
            names.join(", ")
        ))
    }
}

/// The board and the mixer.
pub struct Link {
    reader: Reader,
    panel: Panel,
    turns: Turns,
    known: Arc<Known>,
    says: Option<String>,
    /// When the last cable came in.
    opened: Nanos,
    /// Until when the controls have moved, in microseconds. See [`Link::hear`].
    moved: u64,
    lit: Option<Nanos>,
}

impl Link {
    pub fn new(panel: Panel, shared: Arc<Shared>, known: Arc<Known>) -> Self {
        let turns = Turns { shared, last: [None; CONTROLS], aside: 0, new: 0 };
        Self { reader: Reader::new(), panel, turns, known, says: None, opened: 0, moved: 0, lit: None }
    }

    /// How long a request to the board and its answer took together, in microseconds.
    pub fn round_trip(&self) -> Option<u32> {
        self.reader.round_trip()
    }

    /// What the board said, and no time goes by for the controls. When the program stood still, up to 63 messages wait, the
    /// oldest one first. If the controls moved in between, a slider that was open meanwhile would open for a moment, although
    /// the message that says "closed" is there already. So they move when all of them have been read, in [`Link::tick`].
    fn hear(&mut self, now: Nanos, what: impl FnOnce(&mut Reader, u64, &mut dyn FnMut(News))) {
        let (panel, turns, known, moved) = (&mut self.panel, &mut self.turns, &self.known, self.moved);
        what(&mut self.reader, now / 1000, &mut |news| {
            let sees = matches!(news, News::Here { places: Some(_), .. } | News::Moved { .. });
            if sees && !panel.is_known() && known.is_open() {
                // A script has opened the mixer, and here is the board. The music is heard, so nothing may jump.
                panel.takes_over(|control| turns.shared.at(control));
            }
            turns.scripts(panel);
            panel.news(&news, moved, &mut |control, value| turns.turn(control, value));
        });
    }

    fn tick(&mut self, now: Nanos) {
        let turns = &mut self.turns;
        turns.scripts(&mut self.panel);
        self.moved = now / 1000;
        self.panel.tick(self.moved, &mut |control, value| turns.turn(control, value));
    }

    /// The moment for which the knobs are known, if the board sees them now. Without its converter it speaks, but what it
    /// said of them last may be old.
    fn sees(&self) -> Option<Nanos> {
        let at = self.reader.true_at().filter(|_| self.reader.flags().has(Flags::WHEEL))?;
        self.panel.is_known().then_some(at * 1000)
    }

    /// Answers the card when it asks where the hands are. All messages that waited have been read by now.
    fn answer(&mut self, now: Nanos) {
        let sees = self.sees();
        if sees.is_some() {
            self.known.meets_board();
        }
        // As long as nobody has seen the hands, there is no answer.
        let Some(asked) = self.known.asks_board().filter(|_| self.known.has_board()) else { return };
        let at = match sees {
            Some(at) if at > asked => at,
            // An old message, from while the mixer stood still. The slider can be closed by now.
            Some(_) => return,
            // Nobody sees a knob, so the last places are the ones that the mixer has, also those of a script. They stay.
            None => {
                // The music went on when the cable came out. After a standstill it does so too, but not at once.
                let since = self.opened.clamp(asked, asked + (AT_MOST - NO_BOARD));
                if now < since + NO_BOARD {
                    return;
                }
                // Only this question has its answer. When the mixer stood still once more, the card has a new one, and perhaps
                // it hasn't asked it yet. With `now` in here, that would be answered too, and nobody would wait for the board.
                asked + 1
            }
        };
        if sees.is_some() {
            // The card is closed until it has the answer. So every control goes to its knob at once, and all of them before
            // the answer. A control that was still on its way would let a closed slider through.
            self.panel.silent();
            self.tick(now);
        }
        self.known.set_by_board(at);
    }
}

impl Listens for Link {
    fn opened(&mut self, now: Nanos) {
        self.opened = now;
        self.hear(now, |reader, at, mut news| reader.opened(at, &mut news));
    }

    fn closed(&mut self, now: Nanos) {
        self.hear(now, |reader, at, mut news| reader.closed(at, &mut news));
    }

    fn message(&mut self, now: Nanos, bytes: &[u8]) {
        self.hear(now, |reader, at, mut news| reader.take(at, bytes, &mut news));
    }

    fn quiet(&mut self, now: Nanos) {
        self.hear(now, |reader, at, mut news| reader.quiet(at, &mut news));
        self.tick(now);
        self.answer(now);
        self.says = self.turns.says().or_else(|| self.says.take());
    }

    fn may_wait(&self) -> u16 {
        if self.panel.is_walking() { WALK } else { WAKE }
    }

    fn orders(&mut self, now: Nanos) -> Option<Orders> {
        if self.lit.is_some_and(|lit| now.saturating_sub(lit) < LIGHTS) {
            return None;
        }
        self.lit = Some(now);
        let request = self.reader.ask(now / 1000);
        Some(self.panel.orders(self.turns.shared.meters(), request))
    }

    fn says(&mut self) -> Option<String> {
        self.panel.says().map(|say| say.to_string()).or_else(|| self.says.take())
    }
}

#[cfg(target_os = "linux")]
pub use cable::follow;

#[cfg(target_os = "linux")]
mod cable {
    use super::{Listens, MS};
    use board_cable::{Closed, Got, Port};
    use board_message::SIZE;
    use board_message::mixer::Orders;
    use mixer_live::Nanos;
    use std::sync::mpsc::{SyncSender, sync_channel};
    use std::time::Duration;

    /// So often it looks for a board that was plugged in.
    const LOOK: Nanos = 250 * MS;
    /// At most this many messages before it looks at anything else. The board makes one a millisecond, and Linux keeps 63.
    const MANY: usize = 256;
    /// The same sentence again is only told after this time. A loose cable goes in and out many times a second.
    const AGAIN: Nanos = 2000 * MS;

    type Lights = SyncSender<[u8; Orders::SIZE]>;

    /// Sentences, but not the same one over and over.
    struct Says<S> {
        say: S,
        last: Option<(String, Nanos)>,
    }

    impl<S: FnMut(&str)> Says<S> {
        fn say(&mut self, now: Nanos, line: String) {
            if self.last.as_ref().is_none_or(|(last, at)| *last != line || now.saturating_sub(*at) >= AGAIN) {
                (self.say)(&line);
                self.last = Some((line, now));
            }
        }
    }

    /// Reads the board for as long as the program runs, and looks for it when it isn't there. `say` must never wait: a hand on
    /// a slider would wait too.
    pub fn follow(
        mut to: impl Listens,
        now: impl Fn() -> Nanos,
        mut find: impl FnMut() -> Result<Option<Port>, Closed>,
        say: impl FnMut(&str),
    ) -> ! {
        let mut says = Says { say, last: None };
        let mut open: Option<(Port, Option<Lights>)> = None;
        // When it last looked for a board, and what it found then in the way.
        let (mut looked, mut trouble) = (None::<Nanos>, None::<String>);
        let mut bytes = [0; SIZE + 1];
        loop {
            while let Some(line) = to.says() {
                says.say(now(), line);
            }
            let Some((port, lights)) = &mut open else {
                let at = now();
                if looked.is_none_or(|looked| at.saturating_sub(looked) >= LOOK) {
                    looked = Some(at);
                    let found = find();
                    let wrong = match &found {
                        Ok(Some(_)) => None,
                        Ok(None) => Some("No board with knobs is plugged in. It will be found when it is".to_owned()),
                        Err(Closed { path, why }) => Some(format!(
                            "The board at {} can't be opened: {why}. mixer/program/README.md says how to allow it",
                            path.display()
                        )),
                    };
                    // Once, and not four times a second.
                    if let Some(line) = wrong.as_ref().filter(|line| trouble.as_ref() != Some(line)) {
                        says.say(at, line.clone());
                    }
                    if let Ok(Some(port)) = found {
                        to.opened(now());
                        let lights = match writer(&port) {
                            Ok(lights) => Some(lights),
                            Err(err) => {
                                says.say(at, format!("The lights of the board stay dark: {err}"));
                                None
                            }
                        };
                        open = Some((port, lights));
                        continue;
                    }
                    trouble = wrong;
                }
                to.quiet(at);
                std::thread::sleep(Duration::from_millis(to.may_wait().into()));
                continue;
            };
            port.wait(to.may_wait());
            let mut out = false;
            for _ in 0..MANY {
                // Looked at before the read. If the program stands still right after it found nothing, that isn't the silence
                // of the board.
                let before = now();
                match port.read(&mut bytes) {
                    Got::Message(many) => to.message(now(), bytes.get(..many).unwrap_or_default()),
                    Got::Nothing => {
                        to.quiet(before);
                        break;
                    }
                    Got::Gone(_) => {
                        out = true;
                        break;
                    }
                }
            }
            if out {
                to.closed(now());
                // The one that was just told is out, so that isn't worth a sentence of its own.
                trouble = Some("No board with knobs is plugged in. It will be found when it is".to_owned());
                open = None;
            } else if let Some(orders) = to.orders(now())
                && let Some(lights) = lights
            {
                // The last ones may still be on their way. The next ones say it all again.
                let _ = lights.try_send(orders.write());
            }
        }
    }

    /// The thread that writes to this board. A write can wait for 5 seconds in the kernel, and no slider may wait for that. It
    /// ends by itself when the other end is dropped, and nobody waits for it.
    fn writer(port: &Port) -> std::io::Result<Lights> {
        let mut lights = port.lights()?;
        let (to, from) = sync_channel::<[u8; Orders::SIZE]>(0);
        std::thread::Builder::new().name("lights".into()).spawn(move || {
            // A cable that is out is told by the other thread.
            for bytes in from {
                let _ = lights.write(&bytes);
            }
        })?;
        Ok(to)
    }
}
