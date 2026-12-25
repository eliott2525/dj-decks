//! The thread that draws. It gets orders through a queue that nobody waits for, and makes one picture for each turn of the
//! display. When it is too slow, pictures are left out and nothing is caught up (rule P4).
use crate::{
    board::Said,
    clock::{self, MS, Nanos, SECOND},
    deck::DeckHandle,
    music::MakesMusic,
    picture,
    show::{Hand, Setup, Show},
    told,
};
use deck_face::Other;
use deck_paint::MoreFonts;
use deck_shelf::Place;
use serde_json::{Map, Value, json};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, TryRecvError, channel},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// What the drawing thread is told.
pub enum Order {
    Hand(Hand, Nanos),
    /// News of the button board.
    Board(Said),
    Open(Place),
    /// For a test: the source counts as pulled out.
    Pull,
    Fonts(MoreFonts),
    /// For tests, from here on.
    Other(Option<Other>),
    /// Stand still for this long, as a drawing that got stuck would.
    Freeze(Nanos),
    /// What is on the screen.
    Tell(Sender<Map<String, Value>>),
    Picture(PathBuf, Sender<Result<(), String>>),
    Stop,
}

/// What an order asks of the thread itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    Go,
    Freeze(Nanos),
    Stop,
}

/// Does what an order says. What was ordered before a question is on the picture that it is about.
pub fn obey(show: &mut Show, order: Order, now: Nanos) -> After {
    match order {
        Order::Hand(hand, when) => show.hand(hand, when),
        Order::Board(said) => show.board(said, now),
        Order::Open(place) => show.open(Some(place)),
        Order::Pull => show.pull(now),
        Order::Fonts(fonts) => show.add_fonts(fonts),
        Order::Other(other) => show.set_other(other),
        Order::Freeze(time) => return After::Freeze(time),
        Order::Tell(to) => {
            show.picture(now);
            drop(to.send(tell(show)));
        }
        Order::Picture(path, to) => {
            show.picture(now);
            drop(to.send(picture::write(&path, show.paint().size(), show.paint().pixels())));
        }
        Order::Stop => return After::Stop,
    }
    After::Go
}

/// What the screen says about itself.
pub fn tell(show: &Show) -> Map<String, Value> {
    let mut told = told::screen(show);
    told.extend(told::loading(show));
    told
}

/// For a test: writes the last picture, and says how it went in one line of JSON.
pub fn report(
    orders: &Sender<Order>,
    deck: &DeckHandle,
    picture: PathBuf,
    since: Duration,
    pictures: u64,
) -> Result<(), String> {
    let long = Duration::from_secs(10);
    let (to, from) = channel();
    let _ = orders.send(Order::Tell(to));
    let mut told = from.recv_timeout(long).map_err(|_| "the drawing stands still")?;
    let (now, report) = deck.deck(clock::now());
    told.extend(told::deck(&now, &report, deck.tempo()));
    told.remove("said");
    told.insert("seconds".into(), json!(since.as_secs_f64()));
    told.insert("pictures".into(), json!(pictures));
    println!("{}", Value::Object(told));
    let (to, from) = channel();
    let _ = orders.send(Order::Picture(picture, to));
    from.recv_timeout(long).unwrap_or_else(|_| Err("no picture came".into()))
}

/// Says when the next picture is due.
pub trait Pace: Send {
    /// Waits for the next turn of the display, and gives its moment.
    fn next(&mut self) -> Nanos;
}

/// Pictures at this many a second, for a display that says no more than that.
pub struct Timer {
    gap: Nanos,
    next: Nanos,
}

impl Timer {
    pub fn new(a_second: f64) -> Timer {
        let a_second = if a_second.is_finite() { a_second.clamp(10.0, 500.0) } else { 60.0 };
        Timer { gap: (SECOND as f64 / a_second) as Nanos, next: 0 }
    }
}

impl Pace for Timer {
    fn next(&mut self) -> Nanos {
        let now = clock::now();
        self.next += self.gap;
        if self.next < now {
            // Too late for that one. The others keep their rhythm.
            self.next += (now - self.next).div_ceil(self.gap) * self.gap;
        }
        clock::sleep_until(self.next);
        self.next
    }
}

/// Runs until [`Order::Stop`], or until nobody can send orders any more. `present` puts a picture on the display. It hears
/// whether the picture is another one than before.
pub fn run(show: &mut Show, orders: &Receiver<Order>, pace: &mut dyn Pace, mut present: impl FnMut(&mut Show, bool)) {
    loop {
        let now = pace.next();
        loop {
            match orders.try_recv() {
                Ok(order) => match obey(show, order, now) {
                    After::Go => {}
                    After::Freeze(time) => thread::sleep(Duration::from_nanos(time)),
                    After::Stop => return,
                },
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        // Some orders take a while, such as those with many fonts. The picture is always of now.
        let after = clock::now();
        let now = if after > now + 10 * MS { after } else { now };
        let changed = show.picture(now);
        present(show, changed);
    }
}

/// Makes the show on a thread of its own, and draws until it is told to stop.
pub fn start(
    setup: Setup,
    deck: Arc<DeckHandle>,
    music: MakesMusic,
    orders: Receiver<Order>,
    mut pace: Box<dyn Pace>,
    present: impl FnMut(&mut Show, bool) + Send + 'static,
) -> std::io::Result<JoinHandle<()>> {
    thread::Builder::new().name("drawing".into()).spawn(move || {
        let mut show = Show::new(setup, music(), deck);
        run(&mut show, &orders, &mut *pace, present);
    })
}

/// The thread that does what the deck needs without a press, also while nothing is drawn. It ends when this is dropped.
pub struct Watch {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    pub fn start(deck: Arc<DeckHandle>) -> std::io::Result<Watch> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = thread::Builder::new().name("watch".into()).spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                deck.tick(clock::now());
                thread::sleep(Duration::from_nanos(20 * MS));
            }
        })?;
        Ok(Watch { stop, thread: Some(thread) })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
