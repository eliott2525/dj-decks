//! The button board on Linux: one thread reads it and gives the presses to the deck, and another one writes its lights.
use super::{Link, log};
use crate::{
    clock::{self, MS, Nanos, SECOND},
    deck::DeckHandle,
    drawing::Order,
};
use board_message::{Orders, SIZE};
use deck_board::{
    Feel,
    port::{Closed, Got, Port},
};
use std::{
    io::ErrorKind,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Sender, SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// Without a message, it wakes this often: for a silent board, for a wheel that stands still, and to see if it must stop.
const WAKE: u16 = 10;
/// So often it looks for a board that was plugged in.
const LOOK: Nanos = 250 * MS;
/// At most this many messages before it looks at anything else. The board makes one a millisecond, and Linux keeps 63.
const MANY: usize = 256;

/// The two threads. They end when this is dropped, and nothing on the board is down any more.
pub struct Usb {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Usb {
    /// Looks for a board from now on, for as long as the program runs.
    pub fn start(deck: Arc<DeckHandle>, feel: Feel, orders: Sender<Order>) -> std::io::Result<Usb> {
        let mut said: Option<(PathBuf, ErrorKind)> = None;
        let find = move || match Port::find() {
            Ok(port) => {
                said = None;
                port
            }
            Err(Closed { path, why }) => {
                // Once, and not four times a second.
                if said.replace((path.clone(), why.kind())) != Some((path.clone(), why.kind())) {
                    log(&format!("{} can't be opened: {why}. screen/README.md says how to allow it", path.display()));
                }
                None
            }
        };
        Usb::start_with(Link::new(deck, feel), find, orders)
    }

    /// The same with another way to find the board, for a test.
    pub fn start_with(
        link: Link,
        find: impl FnMut() -> Option<Port> + Send + 'static,
        orders: Sender<Order>,
    ) -> std::io::Result<Usb> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = thread::Builder::new().name("buttons".into()).spawn(move || {
            clock::be_exact();
            run(link, find, &orders, &stopped);
        })?;
        Ok(Usb { stop, thread: Some(thread) })
    }
}

impl Drop for Usb {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(mut link: Link, mut find: impl FnMut() -> Option<Port>, orders: &Sender<Order>, stop: &AtomicBool) {
    let mut open: Option<(Port, Option<SyncSender<[u8; Orders::SIZE]>>)> = None;
    let mut looked: Option<Nanos> = None;
    // The board that is open gave a message.
    let mut spoke = false;
    let mut bytes = [0; SIZE + 1];
    while !stop.load(Ordering::Relaxed) {
        let Some((port, lights)) = &mut open else {
            let now = clock::now();
            if looked.is_none_or(|at| now - at >= LOOK) {
                looked = Some(now);
                if let Some(port) = find() {
                    log(&format!("found at {}", port.path().display()));
                    link.opened(clock::now());
                    let lights = writer(&port);
                    (open, spoke) = (Some((port, lights)), false);
                    continue;
                }
            }
            thread::sleep(Duration::from_millis(WAKE.into()));
            continue;
        };
        port.wait(WAKE);
        let mut gone = None;
        for _ in 0..MANY {
            match port.read(&mut bytes) {
                Got::Message(many) => {
                    spoke = true;
                    link.message(clock::now(), &bytes[..many]);
                }
                Got::Nothing => {
                    link.quiet(clock::now());
                    break;
                }
                Got::Gone(why) => {
                    gone = Some(why);
                    break;
                }
            }
        }
        if let Some(why) = gone {
            link.closed(clock::now());
            log(&format!("the cable is out: {why}"));
            open = None;
            // A cable that is out for a moment is found again at once. A board that opens and can't be read isn't opened
            // again before the next look: that would be thousands of times a second.
            if spoke {
                looked = None;
            }
        } else if let Some(to) = lights
            && let Some(bytes) = link.lights(clock::now())
        {
            // The last ones may still be on their way.
            if to.try_send(bytes).is_err() {
                link.not_written();
            }
        }
        for order in link.orders() {
            let _ = orders.send(order);
        }
    }
    link.closed(clock::now());
    for order in link.orders() {
        let _ = orders.send(order);
    }
}

/// The thread that writes to this board. A write can wait for 5 seconds in the kernel, and no press may wait for that. It
/// ends by itself when the other end is dropped. Nobody waits for it.
fn writer(port: &Port) -> Option<SyncSender<[u8; Orders::SIZE]>> {
    let mut lights = port.lights().map_err(|err| log(&format!("no lights: {err}"))).ok()?;
    // Room for none: a light that can't go out now is told again a moment later.
    let (to, from) = sync_channel::<[u8; Orders::SIZE]>(0);
    let mut said: Option<Nanos> = None;
    let thread = thread::Builder::new().name("lights".into()).spawn(move || {
        for bytes in from {
            if let Err(err) = lights.write(&bytes)
                && said.is_none_or(|at| clock::now() - at > 10 * SECOND)
            {
                said = Some(clock::now());
                log(&format!("the lights can't be written: {err}"));
            }
        }
    });
    thread.is_ok().then_some(to)
}
