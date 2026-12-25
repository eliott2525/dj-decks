//! A pretended board on the real clock, at the other end of a cable: a pair of sockets, or a board that only the kernel has.
#![allow(dead_code, reason = "each test uses a part of it")]

use crate::pretend::{Board, MS};
use board_cable::Port;
use board_message::SIZE;
use board_message::mixer::Orders;
use mixer_live::Nanos;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The board's end of the cable.
pub trait Wire: Send {
    fn send(&mut self, message: &[u8; SIZE]);
    /// What the program wrote, if anything waits.
    fn heard(&mut self) -> Option<Vec<u8>>;
}

/// A board that runs by itself. When it is dropped, its cable is out.
pub struct Plugged {
    board: Arc<Mutex<Board>>,
    orders: Arc<Mutex<Option<Orders>>>,
    start: Instant,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Plugged {
    /// With the real rules of the board.
    pub fn new(wire: impl Wire + 'static) -> Plugged {
        Plugged::with(wire, Board::real(0, std::process::id() as u16))
    }

    pub fn with(mut wire: impl Wire + 'static, board: Board) -> Plugged {
        let start = Instant::now();
        let board = Arc::new(Mutex::new(board));
        let (orders, stop) = (Arc::new(Mutex::new(None)), Arc::new(AtomicBool::new(false)));
        let (theirs, shown, stopped) = (Arc::clone(&board), Arc::clone(&orders), Arc::clone(&stop));
        let thread = std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                while let Some(bytes) = wire.heard() {
                    let orders = Orders::read(&bytes).expect("orders that the board can read");
                    theirs.lock().unwrap().ordered(&orders, start.elapsed().as_nanos() as Nanos);
                    *shown.lock().unwrap() = Some(orders);
                }
                let message = theirs.lock().unwrap().says(start.elapsed().as_nanos() as Nanos);
                if let Some(message) = message {
                    wire.send(&message);
                }
                std::thread::sleep(Duration::from_micros(500));
            }
        });
        Plugged { board, orders, start, stop, thread: Some(thread) }
    }

    pub fn board(&self) -> MutexGuard<'_, Board> {
        self.board.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Its own clock.
    pub fn now(&self) -> Nanos {
        self.start.elapsed().as_nanos() as Nanos
    }

    /// The last thing that it should show.
    pub fn shows(&self) -> Option<Orders> {
        *self.orders.lock().unwrap()
    }
}

impl Drop for Plugged {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let ended = self.thread.take().map(JoinHandle::join);
        assert!(ended.is_none_or(|ended| ended.is_ok()) || std::thread::panicking());
    }
}

/// Messages through a socket that keeps them apart, and the lights through a pipe.
pub struct Sockets {
    messages: File,
    lights: Option<File>,
}

impl Wire for Sockets {
    fn send(&mut self, message: &[u8; SIZE]) {
        // The program may have closed its end.
        let _ = self.messages.write(message);
    }

    fn heard(&mut self) -> Option<Vec<u8>> {
        let mut bytes = [0; Orders::SIZE + 1];
        self.lights.as_mut()?.read_exact(&mut bytes).ok()?;
        assert_eq!(bytes[0], 0, "the number of the report, that Linux takes away");
        Some(bytes[1..].to_vec())
    }
}

/// `listens`: the board takes its lights. Otherwise a write to it waits for ever, as Linux does for a board that hangs.
pub fn sockets(listens: bool) -> (Sockets, Port) {
    let pair = |make: &dyn Fn(&mut [i32; 2]) -> i32| {
        let mut ends = [0; 2];
        assert_eq!(make(&mut ends), 0, "{}", std::io::Error::last_os_error());
        // SAFETY: the kernel has just made both, and nobody else has them.
        ends.map(|end| File::from(unsafe { OwnedFd::from_raw_fd(end) }))
    };
    let kind = libc::SOCK_SEQPACKET | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC;
    // SAFETY: both calls write two numbers into `ends`.
    let [ours, theirs] = pair(&|ends| unsafe { libc::socketpair(libc::AF_UNIX, kind, 0, ends.as_mut_ptr()) });
    let [lights, mut back] = pair(&|ends| unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) });
    if listens {
        // SAFETY: only changes how this end reads: it never waits.
        unsafe { libc::fcntl(lights.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
        return (Sockets { messages: ours, lights: Some(lights) }, Port::of(theirs, back));
    }
    // SAFETY: only changes how much it holds.
    let holds = unsafe { libc::fcntl(back.as_raw_fd(), libc::F_SETPIPE_SZ, 4096) };
    back.write_all(&vec![0; holds as usize]).unwrap();
    // Somebody must hold the other end, or a write would fail at once. That is this process, until it ends.
    std::mem::forget(lights);
    (Sockets { messages: ours, lights: None }, Port::of(theirs, back))
}

/// The numbers of `linux/uhid.h`.
mod uhid {
    pub const DESTROY: u32 = 1;
    pub const OUTPUT: u32 = 6;
    pub const CREATE2: u32 = 11;
    pub const INPUT2: u32 = 12;
    /// The most bytes of one report, and of a descriptor.
    pub const MAX: usize = 4096;
    /// One event with its kind: the longest is `uhid_create2_req`.
    pub const EVENT: usize = 4 + 128 + 64 + 64 + 2 + 2 + 4 * 4 + MAX;
}

/// As the one of the button board, with 20 bytes that go back: 64 bytes of our own kind come, without a report number.
const DESCRIPTOR: [u8; 27] = [
    0x06,
    0x00,
    0xff,
    0x09,
    0x01,
    0xa1,
    0x01,
    0x15,
    0x00,
    0x26,
    0xff,
    0x00,
    0x75,
    0x08,
    0x95,
    64,
    0x09,
    0x01,
    0x81,
    0x02,
    0x95,
    Orders::SIZE as u8,
    0x09,
    0x02,
    0x91,
    0x02,
    0xc0,
];

/// A board that exists only in the kernel. It is gone when this is dropped.
pub struct Kernel(File);

impl Kernel {
    pub fn new() -> Kernel {
        let mut options = OpenOptions::new();
        let file = options.read(true).write(true).custom_flags(libc::O_NONBLOCK).open("/dev/uhid");
        let mut file = file.expect("this test needs root and the module uhid");
        let mut event = uhid::CREATE2.to_ne_bytes().to_vec();
        for (what, room) in [(b"Knob board".as_slice(), 128), (b"", 64), (b"", 64)] {
            event.extend(what);
            event.resize(event.len() + room - what.len(), 0);
        }
        event.extend((DESCRIPTOR.len() as u16).to_ne_bytes());
        // The bus: USB.
        event.extend(3u16.to_ne_bytes());
        // The maker, the product, the version and the country.
        for number in [0x1209u32, 0x0002, 1, 0] {
            event.extend(number.to_ne_bytes());
        }
        event.extend(DESCRIPTOR);
        event.resize(uhid::EVENT, 0);
        file.write_all(&event).expect("the kernel makes the board");
        Kernel(file)
    }
}

impl Wire for Kernel {
    fn send(&mut self, message: &[u8; SIZE]) {
        let mut event = uhid::INPUT2.to_ne_bytes().to_vec();
        event.extend((SIZE as u16).to_ne_bytes());
        event.extend(message);
        self.0.write_all(&event).expect("the kernel takes a message");
    }

    fn heard(&mut self) -> Option<Vec<u8>> {
        loop {
            let mut event = [0; uhid::EVENT];
            match self.0.read(&mut event) {
                Ok(_) => {}
                Err(err) if err.kind() == ErrorKind::WouldBlock => return None,
                Err(err) => panic!("{err}"),
            }
            if u32::from_ne_bytes(event[..4].try_into().unwrap()) == uhid::OUTPUT {
                let size = u16::from_ne_bytes(event[4 + uhid::MAX..][..2].try_into().unwrap());
                let bytes = &event[4..4 + usize::from(size)];
                // The kernel gives the number of the report too, and a USB cable doesn't carry it.
                return Some(if bytes.len() == Orders::SIZE + 1 { &bytes[1..] } else { bytes }.to_vec());
            }
        }
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        let _ = self.0.write_all(&uhid::DESTROY.to_ne_bytes());
    }
}

pub fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// Waits until it is so, for at most 10 seconds. Says how many ns that took.
pub fn until(what: &str, mut so: impl FnMut() -> bool) -> Nanos {
    let start = Instant::now();
    while !so() {
        assert!(start.elapsed() < Duration::from_secs(10), "it never comes to this: {what}");
        std::thread::sleep(Duration::from_nanos(MS / 10));
    }
    start.elapsed().as_nanos() as Nanos
}
