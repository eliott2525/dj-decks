//! The button board through the code that reads a real one on Linux, on the real clock. The board itself is pretended: its
//! hands are made up, and its rules, its messages and everything from the cable to the deck are the real ones.
//!
//! Two kinds of cable. A pair of sockets, that every computer has. And `uhid`: a USB board that exists only in the kernel,
//! with a real `/dev/hidraw`. That one needs root, so it only runs when it is asked to.
#![cfg(target_os = "linux")]
#![allow(unsafe_code)]

use board_message::{Button, Orders, SIZE};
use board_tapes::{Line, Stage};
use deck_board::{Feel, port::Port};
use deck_core::State;
use deck_screen::{
    board::{Link, usb::Usb},
    clock::{self, MS, Nanos},
    deck::{self, DeckHandle},
    drawing::{self, Order, Timer, Watch},
    events::Hands,
    music,
    options::Options,
    show::Setup,
    sound::{Pretend, RATE},
};
use serde_json::{Map, Value};
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::{
        fd::{FromRawFd, OwnedFd},
        unix::fs::OpenOptionsExt,
    },
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{Sender, channel},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// The other end of the cable.
trait Wire: Send {
    fn send(&mut self, message: &[u8; SIZE]);
    /// What the player wrote, if anything waits.
    fn heard(&mut self) -> Option<[u8; Orders::SIZE]>;
}

/// A board on the real clock. When it is dropped, its cable is out.
struct Board {
    stage: Arc<Mutex<Stage>>,
    start: Nanos,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Board {
    fn new(mut wire: impl Wire + 'static) -> Board {
        let mut stage = Stage::empty(1);
        stage.wheel(true, 0);
        stage.answers = false;
        stage.start(0, 7);
        stage.plug(0);
        let (stage, start, stop) = (Arc::new(Mutex::new(stage)), clock::now(), Arc::new(AtomicBool::new(false)));
        let (theirs, stopped) = (stage.clone(), stop.clone());
        let thread = thread::spawn(move || {
            clock::be_exact();
            for look in 1.. {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                clock::sleep_until(start + look * MS / 2);
                let mut stage = theirs.lock().unwrap();
                while let Some(bytes) = wire.heard() {
                    let at = stage.now();
                    stage.orders(Orders::read(&bytes).expect("orders that the board can read"), at);
                }
                stage.run((clock::now() - start) / 1000);
                for (_, line) in stage.take_lines() {
                    if let Line::Message(bytes) = line {
                        wire.send(&bytes);
                    }
                }
            }
        });
        Board { stage, start, stop, thread: Some(thread) }
    }

    /// Something that a hand does now. Says when.
    fn does(&self, what: impl FnOnce(&mut Stage, u64)) -> Nanos {
        let mut stage = self.stage.lock().unwrap();
        let at = ((clock::now() - self.start) / 1000).max(stage.now());
        what(&mut stage, at);
        self.start + at * 1000
    }

    fn finger(&self, button: Button, down: bool) -> Nanos {
        self.does(|stage, at| stage.contact(button, down, at, 0))
    }

    fn tap(&self, button: Button) {
        self.does(|stage, at| stage.press(button, at, 60_000));
    }

    fn shines(&self) -> u16 {
        self.stage.lock().unwrap().lights().last().map_or(0, |(_, lights)| *lights)
    }
}

impl Drop for Board {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let ended = self.thread.take().map(JoinHandle::join);
        assert!(ended.is_none_or(|ended| ended.is_ok()) || thread::panicking());
    }
}

/// The whole player, with made-up songs and a sound card that only counts.
struct Player {
    deck: Arc<DeckHandle>,
    orders: Sender<Order>,
    drawing: Option<JoinHandle<()>>,
    _card: Pretend,
    _watch: Watch,
    usb: Option<Usb>,
}

impl Player {
    fn new(find: impl FnMut() -> Option<Port> + Send + 'static) -> Player {
        let options = Options::read(["--robot", "--songs", "500", "--today", "20000"].map(OsString::from)).unwrap();
        let (remote, player) = deck::engine(RATE);
        let deck = Arc::new(DeckHandle::new(remote, clock::now()));
        let (orders, taken) = channel();
        let setup = Setup { body: false, scale: 0.5, player: 1, today: 20_000, can_open: false };
        let (card, watch) = (Pretend::start(player).unwrap(), Watch::start(deck.clone()).unwrap());
        let music = music::from(&options, || None);
        let drawing = drawing::start(setup, deck.clone(), music, taken, Box::new(Timer::new(60.0)), |_, _| {});
        let usb = Usb::start_with(Link::new(deck.clone(), Feel::default()), find, orders.clone()).unwrap();
        Player { deck, orders, drawing: Some(drawing.unwrap()), _card: card, _watch: watch, usb: Some(usb) }
    }

    fn state(&self) -> State {
        self.deck.deck(clock::now()).0.state
    }

    /// Waits until the deck is in this state, for at most 3 seconds. Says when it was.
    fn gets(&self, state: State) -> Nanos {
        let end = clock::now() + 3000 * MS;
        while self.state() != state {
            assert!(clock::now() < end, "it stays {:?} and never gets {state:?}", self.state());
            thread::sleep(Duration::from_micros(200));
        }
        clock::now()
    }

    fn shows(&self) -> Map<String, Value> {
        let (to, from) = channel();
        self.orders.send(Order::Tell(to)).unwrap();
        from.recv_timeout(Duration::from_secs(5)).expect("the drawing answers")
    }

    /// Waits until the screen says this about the buttons.
    fn says(&self, fault: Option<&str>) {
        let end = clock::now() + 5000 * MS;
        while self.shows()["fault"].as_str() != fault {
            assert!(clock::now() < end, "it says {:?} and never {fault:?}", self.shows()["fault"]);
            wait(20);
        }
    }

    /// Loads the first song with the knob of the board. The board has no Browse, so that comes from elsewhere.
    fn loads(&self, board: &Board) {
        let mut hands = Hands::new(self.deck.clone(), false);
        for down in [true, false] {
            for hand in hands.button(deck_controls::Button::Browse, down, clock::now()) {
                self.orders.send(Order::Hand(hand, clock::now())).unwrap();
            }
            wait(50);
        }
        wait(500);
        board.tap(Button::Knob);
        self.gets(State::Paused);
        wait(200);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.usb = None;
        let _ = self.orders.send(Order::Stop);
        let _ = self.drawing.take().map(JoinHandle::join);
    }
}

fn wait(ms: u64) {
    thread::sleep(Duration::from_millis(ms));
}

/// Everything that a hand does with a board, until its cable comes out while Cue is held.
fn hands_on(player: &Player, board: Board) {
    player.says(None);
    player.loads(&board);
    let mut slowest = 0;
    for _ in 0..10 {
        let (down, plays) = (board.finger(Button::Play, true), player.gets(State::Playing));
        wait(30);
        board.finger(Button::Play, false);
        wait(30);
        board.tap(Button::Play);
        player.gets(State::Paused);
        wait(100);
        slowest = slowest.max(plays - down);
    }
    // The deck also has to hear it in its next block, of 5.3 ms. A shared machine can be much later, so this is only a
    // limit for something that went wrong.
    println!("From the contact to a deck that says it plays, at most: {:.1} ms", slowest as f64 / MS as f64);
    assert!(slowest < 200 * MS, "{slowest}");

    // The lights go back through the cable.
    let play = 1 << Button::Play.number();
    board.tap(Button::Play);
    player.gets(State::Playing);
    wait(300);
    assert_eq!(board.shines() & play, play, "Play shines while the track plays");

    // The hand stops the record, and the track goes on when it lets go.
    let place = || player.deck.deck(clock::now()).0.place / f64::from(RATE);
    board.finger(Button::Hand, true);
    wait(300);
    let stopped = place();
    wait(300);
    assert!((place() - stopped).abs() < 0.02, "the record stands still under the hand: {stopped} and {}", place());
    board.finger(Button::Hand, false);
    wait(400);
    assert!(place() > stopped + 0.2, "it plays on: {stopped} and {}", place());

    board.tap(Button::Play);
    player.gets(State::Paused);
    board.tap(Button::Cue);
    wait(200);
    board.finger(Button::Cue, true);
    player.gets(State::Previewing);
    let out = clock::now();
    drop(board);
    let lets_go = player.gets(State::Paused) - out;
    println!("From the cable that comes out to Cue that is let go: {:.1} ms", lets_go as f64 / MS as f64);
    player.says(Some("The buttons don’t answer"));
}

/// Messages through a socket that keeps them apart, and the lights through a pipe.
struct Sockets {
    messages: File,
    lights: Option<File>,
}

impl Wire for Sockets {
    fn send(&mut self, message: &[u8; SIZE]) {
        // The player may have closed its end.
        let _ = self.messages.write(message);
    }

    fn heard(&mut self) -> Option<[u8; Orders::SIZE]> {
        let mut bytes = [0; Orders::SIZE + 1];
        self.lights.as_mut()?.read_exact(&mut bytes).ok()?;
        assert_eq!(bytes[0], 0, "the number of the report, that Linux takes away");
        bytes[1..].try_into().ok()
    }
}

/// `listens`: the board takes its lights. Otherwise a write to it waits for ever, as Linux does for a board that hangs.
fn sockets(listens: bool) -> (Sockets, Port) {
    let pair = |make: &dyn Fn(&mut [i32; 2]) -> i32| {
        let mut ends = [0; 2];
        assert_eq!(make(&mut ends), 0, "{}", std::io::Error::last_os_error());
        // SAFETY: the kernel has just made both, and nobody else has them.
        ends.map(|end| File::from(unsafe { OwnedFd::from_raw_fd(end) }))
    };
    let kind = libc::SOCK_SEQPACKET | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC;
    // SAFETY: both calls write two numbers into `ends`.
    let [ours, theirs] = pair(&|ends| unsafe { libc::socketpair(libc::AF_UNIX, kind, 0, ends.as_mut_ptr()) });
    let [mut lights, mut back] = pair(&|ends| unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) });
    if listens {
        // SAFETY: only changes how this end reads: it never waits.
        unsafe { libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&lights), libc::F_SETFL, libc::O_NONBLOCK) };
    } else {
        // SAFETY: only changes how much it holds.
        let holds = unsafe { libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&back), libc::F_SETPIPE_SZ, 4096) };
        back.write_all(&vec![0; holds as usize]).unwrap();
        // Somebody must hold the other end, or a write would fail at once. That is this process, until it ends.
        lights = std::mem::replace(&mut lights, File::open("/dev/null").unwrap());
        std::mem::forget(lights);
        return (Sockets { messages: ours, lights: None }, Port::of(theirs, back));
    }
    (Sockets { messages: ours, lights: Some(lights) }, Port::of(theirs, back))
}

/// Gives the player the port that was put here last.
fn slot(port: Port) -> (Arc<Mutex<Option<Port>>>, impl FnMut() -> Option<Port>) {
    let slot = Arc::new(Mutex::new(Some(port)));
    let theirs = slot.clone();
    (slot, move || theirs.lock().unwrap().take())
}

#[test]
fn hands_on_a_board_on_the_real_clock() {
    let (wire, port) = sockets(true);
    let board = Board::new(wire);
    let (next, find) = slot(port);
    let player = Player::new(find);
    hands_on(&player, board);
    // Another board, or the same one again.
    let (wire, port) = sockets(true);
    let board = Board::new(wire);
    *next.lock().unwrap() = Some(port);
    player.says(None);
    board.tap(Button::Play);
    player.gets(State::Playing);
}

/// The player ends while a hand is still on the board and the cable is in. Nothing stays down on the deck.
#[test]
fn when_the_player_ends_the_hands_let_go() {
    for held in [Button::Cue, Button::Hand] {
        let (wire, port) = sockets(true);
        let board = Board::new(wire);
        let mut player = Player::new(slot(port).1);
        player.says(None);
        player.loads(&board);
        let place = |player: &Player| player.deck.deck(clock::now()).0.place / f64::from(RATE);
        if held == Button::Cue {
            board.finger(held, true);
            player.gets(State::Previewing);
            player.usb = None;
            player.gets(State::Paused);
        } else {
            board.tap(Button::Play);
            player.gets(State::Playing);
            board.finger(held, true);
            wait(300);
            let stopped = place(&player);
            wait(200);
            assert!((place(&player) - stopped).abs() < 0.02, "the record stands still under the hand");
            player.usb = None;
            wait(500);
            assert!(place(&player) > stopped + 0.2, "it plays on: {stopped} and {}", place(&player));
        }
    }
}

/// It opens, and the first look at it fails, again and again: a hub that is broken, or a board that hangs.
#[test]
fn a_board_that_cannot_be_read_is_not_opened_without_a_pause() {
    let looks = Arc::new(AtomicUsize::new(0));
    let count = looks.clone();
    let player = Player::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
        let null = || File::open("/dev/null").unwrap();
        Some(Port::of(null(), null()))
    });
    wait(1000);
    drop(player);
    let looks = looks.load(Ordering::Relaxed);
    assert!((2..=5).contains(&looks), "opened {looks} times in a second");
}

/// A cable that was out for a moment. The first look of the player comes at once, and not at the next quarter of a second.
#[test]
fn a_board_that_comes_back_at_once_is_found_at_once() {
    let (wire, port) = sockets(true);
    let mut board = Board::new(wire);
    let (next, mut find) = slot(port);
    let found = Arc::new(Mutex::new(clock::now()));
    let tell = found.clone();
    let player = Player::new(move || {
        let port = find()?;
        *tell.lock().unwrap() = clock::now();
        Some(port)
    });
    let mut quickest = Nanos::MAX;
    for _ in 0..5 {
        player.says(None);
        wait(60);
        let (wire, port) = sockets(true);
        *next.lock().unwrap() = Some(port);
        let out = clock::now();
        // The cable is out as soon as this returns, or a little before.
        drop(std::mem::replace(&mut board, Board::new(wire)));
        wait(400);
        quickest = quickest.min(found.lock().unwrap().saturating_sub(out));
    }
    // A shared machine can be late once, but not five times.
    assert!(quickest < 50 * MS, "found after {} ms at best", quickest / MS);
}

/// Plugged in and out, quickly and often: no thread and no file stays behind.
#[test]
fn many_boards_leave_nothing_behind() {
    let files = || std::fs::read_dir("/proc/self/fd").unwrap().count();
    let writers = || {
        let names = std::fs::read_dir("/proc/self/task").unwrap().flatten();
        let names = names.filter_map(|one| std::fs::read_to_string(one.path().join("comm")).ok());
        names.filter(|name| name.trim() == "lights").count()
    };
    let (wire, port) = sockets(true);
    let mut board = Board::new(wire);
    let (next, find) = slot(port);
    let player = Player::new(find);
    player.says(None);
    let before = files();
    for _ in 0..24 {
        drop(board);
        let (wire, port) = sockets(true);
        board = Board::new(wire);
        *next.lock().unwrap() = Some(port);
        wait(100);
    }
    player.says(None);
    wait(100);
    // The other tests of this file come and go meanwhile, with a few files and one writer each.
    let (after, writers) = (files(), writers());
    assert!(after <= before + 20 && writers <= 5, "{before} files before, {after} after, {writers} writers");
}

/// Whoever reads the log can stop reading, or go away. Cue comes up all the same when the cable is out. This breaks the
/// log of its whole process and ends it, so it only does something in a process that the test below made.
#[test]
#[ignore = "only as a child of the next test"]
fn child_with_a_bad_log() {
    let Ok(log) = std::env::var(LOG) else { return };
    // A thread that waits for the log for ever can't be waited for either.
    thread::spawn(|| {
        wait(60_000);
        // SAFETY: ends this process, without waiting for anything.
        unsafe { libc::_exit(1) }
    });
    let (wire, port) = sockets(true);
    let board = Board::new(wire);
    let (next, find) = slot(port);
    let player = Player::new(find);
    player.says(None);
    player.loads(&board);
    board.finger(Button::Cue, true);
    player.gets(State::Previewing);
    let mut ends = [0; 2];
    // SAFETY: the kernel writes two numbers into `ends`, and nobody else has them. Only the log of this process changes.
    let (reads, mut writes) = unsafe {
        assert_eq!(libc::pipe2(ends.as_mut_ptr(), libc::O_NONBLOCK), 0);
        (File::from_raw_fd(ends[0]), File::from_raw_fd(ends[1]))
    };
    if log == "full" {
        while writes.write(&[0]).is_ok() {}
        std::mem::forget(reads);
    } else {
        drop(reads);
    }
    // SAFETY: as above. A write to a full pipe waits from now on.
    unsafe {
        let end = std::os::fd::AsRawFd::as_raw_fd(&writes);
        assert_eq!(libc::fcntl(end, libc::F_SETFL, 0), 0);
        assert_eq!(libc::dup2(end, 2), 2);
    }
    drop(board);
    player.gets(State::Paused);
    println!("{LET_GO}");
    // What was said about that cable is still not written, and the next board works all the same.
    let (wire, port) = sockets(true);
    let board = Board::new(wire);
    *next.lock().unwrap() = Some(port);
    player.says(None);
    board.tap(Button::Play);
    player.gets(State::Playing);
    println!("{NEXT}");
    std::io::stdout().flush().unwrap();
    // SAFETY: ends without waiting for the thread that still writes the log.
    unsafe { libc::_exit(0) };
}

const LOG: &str = "DECK_TEST_LOG";
const LET_GO: &str = "Cue was let go";
const NEXT: &str = "The next board plays";

#[test]
fn a_log_that_nobody_reads_holds_up_no_press() {
    for log in ["gone", "full"] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args(["--ignored", "--exact", "child_with_a_bad_log", "--nocapture"]).env(LOG, log);
        let out = child.output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(said.contains(LET_GO) && said.contains(NEXT), "{log}: {said}{}", String::from_utf8_lossy(&out.stderr));
    }
}

/// Linux lets a write to a board that hangs wait for up to 5 seconds. The cable and each press must not wait for that.
#[test]
fn lights_that_never_arrive_hold_up_no_press() {
    let (wire, port) = sockets(false);
    let board = Board::new(wire);
    let (_, find) = slot(port);
    let player = Player::new(find);
    player.says(None);
    player.loads(&board);
    let down = board.finger(Button::Play, true);
    let plays = player.gets(State::Playing) - down;
    assert!(plays < 200 * MS, "{plays}");
    board.finger(Button::Play, false);
    wait(50);
    board.tap(Button::Play);
    player.gets(State::Paused);
    board.tap(Button::Cue);
    wait(200);
    board.finger(Button::Cue, true);
    player.gets(State::Previewing);
    let out = clock::now();
    drop(board);
    let lets_go = player.gets(State::Paused) - out;
    assert!(lets_go < 200 * MS, "{lets_go}");
}

/// A light that can't go out, because an older one is still on its way, is tried again after some milliseconds, and not
/// when the next one is due (80 ms).
#[test]
fn lights_that_could_not_go_out_are_tried_again_at_once() {
    const ONE: usize = Orders::SIZE + 1;
    let (Sockets { messages, lights }, port) = sockets(true);
    let mut lights = lights.expect("this board listens");
    let end = std::os::fd::AsRawFd::as_raw_fd(&lights);
    // SAFETY: only changes how much it holds: one page.
    let holds = unsafe { libc::fcntl(end, libc::F_SETPIPE_SZ, 4096) } as usize;
    let mut other = OpenOptions::new();
    let other = other.write(true).custom_flags(libc::O_NONBLOCK).open(format!("/proc/self/fd/{end}"));
    let mut other = other.expect("the end that the player writes to");
    let board = Board::new(Sockets { messages, lights: None });
    let (_, find) = slot(port);
    let player = Player::new(find);
    player.says(None);
    let mut bytes = vec![0; holds];
    let mut waits = Vec::new();
    for turn in 0..9 {
        // Room for three more. The fourth waits in the thread that writes, and the others have no place at all.
        while !matches!(other.write(&vec![0; holds - 3 * ONE]), Ok(many) if many == holds - 3 * ONE) {
            let _ = lights.read(&mut bytes);
        }
        wait(500 + turn * 23);
        let (now, mut there) = (clock::now(), 0);
        // The fourth comes now. The one after it is the one that was tried again.
        while there < holds + 2 * ONE {
            assert!(clock::now() < now + 3000 * MS, "{there} bytes");
            there += lights.read(&mut bytes).unwrap_or(0);
            thread::sleep(Duration::from_micros(200));
        }
        waits.push((clock::now() - now) / MS);
    }
    drop(board);
    waits.sort_unstable();
    println!("Until the next light: {waits:?} ms");
    // Without another try, they would be spread over the 80 ms.
    assert!(waits[6] < 30, "{waits:?} ms");
}

/// The numbers of `linux/uhid.h`.
mod uhid {
    pub const DESTROY: u32 = 1;
    pub const OPEN: u32 = 4;
    pub const OUTPUT: u32 = 6;
    pub const CREATE2: u32 = 11;
    pub const INPUT2: u32 = 12;
    /// The most bytes of one report, and of a descriptor.
    pub const MAX: usize = 4096;
    /// One event with its kind: the longest is `uhid_create2_req`.
    pub const EVENT: usize = 4 + 128 + 64 + 64 + 2 + 2 + 4 * 4 + MAX;
}

/// `DESCRIPTOR` of `board/firmware/src/main.rs`.
const DESCRIPTOR: [u8; 27] = [
    0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95, 64, 0x09, 0x01, 0x81,
    0x02, 0x95, 8, 0x09, 0x02, 0x91, 0x02, 0xc0,
];

/// A board that exists only in the kernel. It is gone when this is dropped.
struct Kernel(File);

impl Kernel {
    fn new() -> Kernel {
        let mut options = OpenOptions::new();
        let file = options.read(true).write(true).custom_flags(libc::O_NONBLOCK).open("/dev/uhid");
        let mut file = file.expect("this test needs root and the module uhid");
        let mut event = uhid::CREATE2.to_ne_bytes().to_vec();
        let mut text = |what: &[u8], room: usize| {
            event.extend(what);
            event.resize(event.len() + room - what.len(), 0);
        };
        text(b"Button board", 128);
        text(b"", 64);
        text(b"", 64);
        event.extend((DESCRIPTOR.len() as u16).to_ne_bytes());
        // The bus: USB.
        event.extend(3u16.to_ne_bytes());
        // The maker, the product, the version and the country.
        for number in [0x1209u32, 0x0001, 1, 0] {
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

    fn heard(&mut self) -> Option<[u8; Orders::SIZE]> {
        loop {
            let mut event = [0; uhid::EVENT];
            match self.0.read(&mut event) {
                Ok(_) => {}
                Err(err) if err.kind() == ErrorKind::WouldBlock => return None,
                Err(err) => panic!("{err}"),
            }
            match u32::from_ne_bytes(event[..4].try_into().unwrap()) {
                uhid::OPEN => println!("The player opened the board"),
                uhid::OUTPUT => {
                    let size = u16::from_ne_bytes(event[4 + uhid::MAX..][..2].try_into().unwrap());
                    let bytes = &event[4..4 + usize::from(size)];
                    // The kernel gives the number of the report too, and a USB cable doesn't carry it.
                    let bytes = if bytes.len() == Orders::SIZE + 1 { &bytes[1..] } else { bytes };
                    return Some(bytes.try_into().expect("8 bytes"));
                }
                _ => {}
            }
        }
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        let _ = self.0.write_all(&uhid::DESTROY.to_ne_bytes());
    }
}

#[test]
#[ignore = "needs root and uhid"]
fn a_board_that_only_the_kernel_has() {
    let real = || Port::find().expect("root may open it");
    assert!(real().is_none(), "a real button board is plugged in, and this test would play with it");
    let player = Player::new(real);
    hands_on(&player, Board::new(Kernel::new()));
    let board = Board::new(Kernel::new());
    player.says(None);
    board.tap(Button::Play);
    player.gets(State::Playing);
}
