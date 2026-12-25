//! One whole player: the real screen, the real deck and the real engine, on the real clock. Only the sound card and the
//! hands are pretended. The sound is kept, so that a test can say which frame of which song was heard.
//!
//! It is told what to do by lines on its standard input, which is one end of a pair of sockets. New cables come through
//! there too. It gives one line of JSON for each. When the other end is closed, it stops.

use crate::borrow::{Borrow, Journal};
use crate::lend::Lend;
use crate::lock;
use deck_bench::tracks::place;
use deck_controls::{Act, Button};
use deck_core::Frame;
use deck_face::{Input, Screen};
use deck_screen::clock::{self, MS, Nanos};
use deck_screen::deck::{self, DeckHandle};
use deck_screen::music::Music;
use deck_screen::show::{Hand, Setup, Show};
use deck_screen::sound::{RATE, Steps};
use deck_screen::{picture, told};
use deck_shelf::{Place, Shelf};
use deck_wire::{Guest, Host};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::error::Error;
use std::io::{self, IoSliceMut, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// Time between two pictures. They are small, because nobody looks at them.
const PICTURE: Nanos = 33 * MS;
const SMALL: f32 = 0.25;
const TURN: Duration = Duration::from_millis(4);

/// What this player has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Who {
    /// 1 or 2, for the screen.
    pub number: u8,
    /// The folder where its own stick is.
    pub stick: Option<PathBuf>,
    /// It lends that stick to the other player.
    pub lends: bool,
    /// It has no stick, and takes the music of the other player. The folder is for the copies of the lists.
    pub copies: Option<PathBuf>,
}

/// What came out of the card, in pieces: `Some(place)` is where a piece of frames begins that follow each other in a
/// song, and `None` is anything else.
#[derive(Default)]
struct Heard(Vec<(Kind, u64)>);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Song(u64),
    Silence,
    /// Two places at once, as in the few milliseconds of a start, a stop or a jump.
    Mixed,
}

impl Heard {
    fn more(&mut self, frames: &[Frame]) {
        for frame in frames {
            let kind = match place(*frame) {
                Some(at) => Kind::Song(at),
                None if *frame == [0.0; 2] => Kind::Silence,
                None => Kind::Mixed,
            };
            match (self.0.last_mut(), kind) {
                (Some((Kind::Song(from), many)), Kind::Song(at)) if *from + *many == at => *many += 1,
                (Some((last, many)), Kind::Silence | Kind::Mixed) if *last == kind => *many += 1,
                _ => self.0.push((kind, 1)),
            }
        }
    }

    fn told(&self) -> Value {
        self.0
            .iter()
            .map(|(kind, many)| match kind {
                Kind::Song(from) => json!(["song", from, many]),
                Kind::Silence => json!(["silence", 0, many]),
                Kind::Mixed => json!(["mixed", 0, many]),
            })
            .collect()
    }
}

struct Player {
    show: Show,
    deck: Arc<DeckHandle>,
    card: Arc<Mutex<Steps>>,
    heard: Heard,
    guest: Arc<Guest>,
    host: Option<Host<Lend>>,
    journal: Journal,
    begun: Nanos,
    /// The longest time between two turns of the thread that draws, and of the one that makes the sound.
    slowest: Nanos,
    sound: Arc<AtomicU64>,
    /// When the last turn began. What only a test asks for, such as a large picture, doesn't count.
    last: Nanos,
}

type Job = Box<dyn FnOnce(&mut Player) + Send>;

/// Runs until the other end of the standard input is closed.
pub fn run(who: Who) -> Result<(), Box<dyn Error>> {
    let control = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    let begun = clock::now();
    let (remote, engine) = deck::engine(RATE);
    let deck = Arc::new(DeckHandle::new(remote, begun));
    let mut steps = Steps::new(engine, begun);
    steps.heard = Some(Vec::new());
    let (card, sound, over) =
        (Arc::new(Mutex::new(steps)), Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));

    let (guest, journal) = (Arc::new(Guest::new()), Journal::default());
    let music: Box<dyn Music> = match &who.copies {
        Some(copies) => {
            let of = if who.number == 1 { 2 } else { 1 };
            Box::new(Borrow::new(guest.clone(), of, copies.clone(), journal.clone())?)
        }
        None => Box::new(Shelf::new(who.stick.clone().map(Place::Stick), || {})),
    };
    let host = who.stick.clone().filter(|_| who.lends).map(|stick| Host::new(Arc::new(Lend::new(stick))));
    let setup = Setup { body: false, scale: SMALL, player: who.number, today: clock::today(), can_open: false };
    let show = Show::new(setup, music, deck.clone());

    let playing = {
        let (card, sound, over) = (card.clone(), sound.clone(), over.clone());
        thread::Builder::new().name("pretend card".into()).spawn(move || {
            let mut last = clock::now();
            while !over.load(SeqCst) {
                let now = clock::now();
                sound.fetch_max(now - last, SeqCst);
                last = now;
                lock(&card).until(now);
                thread::sleep(TURN / 2);
            }
        })?
    };
    let (jobs, work) = channel();
    thread::Builder::new().name("hands".into()).spawn(move || Hands { jobs }.listen(&control))?;
    let mut player = Player {
        show,
        deck,
        card,
        heard: Heard::default(),
        guest,
        host,
        journal,
        begun,
        slowest: 0,
        sound,
        last: clock::now(),
    };
    player.turns(&work);
    over.store(true, SeqCst);
    playing.join().map_err(|_| "the sound broke")?;
    Ok(())
}

impl Player {
    /// The thread that draws. Nothing on it ever waits for the other player.
    fn turns(&mut self, work: &Receiver<Job>) {
        let mut drew = 0;
        loop {
            let now = clock::now();
            self.slowest = self.slowest.max(now - self.last);
            self.last = now;
            self.deck.tick(now);
            if now - drew >= PICTURE {
                self.show.picture(now);
                drew = now;
            }
            match work.recv_timeout(TURN) {
                Ok(job) => job(self),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn button(&mut self, button: Button, down: bool) {
        let now = clock::now();
        if button.is_sound() {
            self.deck.act(if down { Act::Down(button) } else { Act::Up(button) }, now);
        } else {
            self.show.hand(Hand::Input(Input::Button(button, down)), now);
        }
    }

    /// Everything that the screen and the deck say, and what happened between the two players.
    fn state(&mut self) -> Value {
        let now = clock::now();
        self.show.hear(now);
        let (deck, report) = self.deck.deck(now);
        let mut all = told::screen(&self.show);
        all.extend(told::deck(&deck, &report, self.deck.tempo()));
        all.extend(told::loading(&self.show));
        let since = |at: Nanos| at.saturating_sub(self.begun) / MS;
        let journal: Vec<Value> = lock(&self.journal).iter().map(|(at, what)| json!([since(*at), what])).collect();
        all.insert(
            "pair".into(),
            json!({
                "now_ms": since(now), "journal": journal, "cables": self.guest.plugs(),
                "answered": self.host.as_ref().map(Host::answered),
                "slowest_turn_ms": self.slowest / MS, "slowest_sound_ms": self.sound.load(SeqCst) / MS,
            }),
        );
        Value::Object(all)
    }

    /// All that was heard since the start.
    fn heard(&mut self) -> Value {
        let new = lock(&self.card).heard.replace(Vec::new()).unwrap_or_default();
        self.heard.more(&new);
        self.last = clock::now();
        self.heard.told()
    }

    /// Draws the screen once in its real size.
    fn picture(&mut self, path: &Path) -> Result<(), String> {
        self.show.resize(1.0);
        self.show.picture(clock::now());
        let done = picture::write(path, self.show.paint().size(), self.show.paint().pixels());
        self.show.resize(SMALL);
        self.last = clock::now();
        done
    }

    fn plug(&self, cable: UnixStream) -> io::Result<()> {
        match &self.host {
            Some(host) => host.plug(cable),
            None => self.guest.plug(cable),
        }
    }
}

/// The hands of the DJ, on a thread of their own: a press takes a moment, and the player goes on meanwhile.
struct Hands {
    jobs: Sender<Job>,
}

impl Hands {
    fn listen(&self, control: &UnixStream) {
        let (mut cables, mut text) = (VecDeque::new(), Vec::new());
        loop {
            let mut piece = [0; 1024];
            match receive(control, &mut piece, &mut cables) {
                Ok(more) if more > 0 => text.extend(&piece[..more]),
                _ => return,
            }
            while let Some(end) = text.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = text.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line);
                let answer = self.does(line.trim(), &mut cables).unwrap_or_else(|why| json!({ "error": why }));
                let mut out = io::stdout().lock();
                if writeln!(out, "{answer}").and_then(|()| out.flush()).is_err() {
                    return;
                }
            }
        }
    }

    fn does(&self, line: &str, cables: &mut VecDeque<OwnedFd>) -> Result<Value, String> {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.to_owned();
        match word {
            "cable" => {
                let cable = UnixStream::from(cables.pop_front().ok_or("there is no cable")?);
                self.ask(move |player| player.plug(cable))?.map_err(|err| err.to_string())?;
                Ok(json!({}))
            }
            "load" => self.load(rest),
            "tap" => {
                self.tap(Button::from_name(&rest).ok_or("there is no such button")?)?;
                Ok(json!({}))
            }
            "state" => self.ask(Player::state),
            "heard" => self.ask(Player::heard),
            "picture" => {
                self.ask(move |player| player.picture(Path::new(&rest)))??;
                Ok(json!({}))
            }
            _ => Err(format!("nobody knows '{word}'")),
        }
    }

    /// Does it on the thread that draws, and gives the answer.
    fn ask<T: Send + 'static>(&self, job: impl FnOnce(&mut Player) -> T + Send + 'static) -> Result<T, String> {
        let (give, answer) = sync_channel(1);
        let job = move |player: &mut Player| drop(give.send(job(player)));
        self.jobs.send(Box::new(job)).map_err(|_| "the player has stopped")?;
        answer.recv().map_err(|_| "the player has stopped".into())
    }

    fn button(&self, button: Button, down: bool) -> Result<(), String> {
        self.ask(move |player| player.button(button, down))
    }

    fn tap(&self, button: Button) -> Result<(), String> {
        self.button(button, true)?;
        wait(60);
        self.button(button, false)
    }

    /// Looks for this title in the list and loads it, with the presses that a DJ needs for that.
    fn load(&self, title: String) -> Result<Value, String> {
        if self.ask(|player| player.show.seen().screen)? == Screen::Wave {
            self.tap(Button::Browse)?;
            wait(400);
        }
        let turn = |steps| {
            self.ask(move |player| player.show.hand(Hand::Input(Input::Turn { steps, rate: 0.0 }), clock::now()))?;
            wait(40);
            self.ask(|player| {
                let seen = player.show.seen().list;
                let song = seen.song.and_then(|id| player.show.songs().song(id));
                (seen.chosen + 1 < seen.many, song.map(|song| song.title.clone()))
            })
        };
        let mut found = turn(-10_000)?;
        while found.1.as_ref() != Some(&title) {
            if !found.0 {
                return Err(format!("'{title}' isn't in the list"));
            }
            found = turn(1)?;
        }
        self.button(Button::Knob, true)?;
        // On a deck that plays, a short push only says that it must be held.
        wait(if self.ask(|player| player.deck.deck(clock::now()).0.state)? == deck_core::State::Playing {
            450
        } else {
            60
        });
        self.button(Button::Knob, false)?;
        wait(40);
        if self.ask(|player| player.show.seen().question.is_some())? {
            wait(400);
            self.tap(Button::Knob)?;
            wait(40);
        }
        Ok(json!({ "screen_left_the_list": self.ask(|player| player.show.seen().screen)? == Screen::Wave }))
    }
}

fn wait(ms: u64) {
    thread::sleep(Duration::from_millis(ms));
}

/// Reads bytes, and the ends of new cables that come with them.
fn receive(control: &UnixStream, to: &mut [u8], cables: &mut VecDeque<OwnedFd>) -> io::Result<usize> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut beside = RecvAncillaryBuffer::new(&mut space);
    let got = recvmsg(control, &mut [IoSliceMut::new(to)], &mut beside, RecvFlags::empty())?;
    for message in beside.drain() {
        if let RecvAncillaryMessage::ScmRights(ends) = message {
            cables.extend(ends);
        }
    }
    Ok(got.bytes)
}
