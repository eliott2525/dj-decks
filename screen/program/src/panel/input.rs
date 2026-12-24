//! Touch and keys straight from the kernel, on a thread of their own.
#![allow(unsafe_code)]

use crate::{
    clock::{self, Nanos, SECOND},
    drawing::Order,
    events::Hands,
    keys::{self, Does},
    show::Hand,
    turned::Fit,
};
use deck_controls::{Act, Button};
use deck_face::Finger;
use evdev::{
    AbsoluteAxisCode as Axis, Device, EventSummary, InputEvent, KeyCode as Code, PropType, SynchronizationCode,
};
use std::{
    collections::HashSet,
    os::fd::AsRawFd,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::{Duration, Instant, UNIX_EPOCH},
};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

/// How often it looks for a keyboard or a panel that was plugged in.
const LOOK: Duration = Duration::from_secs(1);

/// Follows one finger. A second one on the panel does nothing, as with a mouse.
#[derive(Debug, Default)]
pub struct Touch {
    /// The smallest and the largest number that the panel says, across and down.
    range: [(i32, i32); 2],
    /// It tells fingers apart, by a number for each.
    many: bool,
    /// The finger that the panel is talking about.
    slot: i32,
    /// The one that is followed.
    first: Option<i32>,
    down: bool,
    was_down: bool,
    at: [i32; 2],
    moved: bool,
}

impl Touch {
    pub fn new(range: [(i32, i32); 2], many: bool) -> Touch {
        Touch { range, many, ..Touch::default() }
    }

    fn place(&mut self, axis: usize, value: i32) {
        self.at[axis] = value;
        self.moved = true;
    }

    fn follows(&self) -> bool {
        self.first == Some(self.slot)
    }

    pub fn axis(&mut self, axis: Axis, value: i32) {
        match axis {
            Axis::ABS_MT_SLOT => self.slot = value,
            Axis::ABS_MT_TRACKING_ID if value >= 0 => {
                if self.first.is_none() {
                    self.first = Some(self.slot);
                    self.down = true;
                }
            }
            Axis::ABS_MT_TRACKING_ID if self.follows() => {
                self.first = None;
                self.down = false;
            }
            Axis::ABS_MT_POSITION_X if self.follows() => self.place(0, value),
            Axis::ABS_MT_POSITION_Y if self.follows() => self.place(1, value),
            Axis::ABS_X if !self.many => self.place(0, value),
            Axis::ABS_Y if !self.many => self.place(1, value),
            _ => {}
        }
    }

    pub fn touched(&mut self, down: bool) {
        if !self.many {
            self.down = down;
        }
    }

    /// The panel has said all of one moment: what the finger did, and where, from 0 to 1.
    pub fn report(&mut self) -> Option<(Finger, f64, f64)> {
        let finger = match (self.was_down, self.down) {
            (false, true) => Finger::Down,
            (true, true) if self.moved => Finger::Move,
            (true, false) => Finger::Up,
            _ => return None,
        };
        self.was_down = self.down;
        self.moved = false;
        let part = |axis: usize| {
            let (low, high) = self.range[axis];
            let long = (f64::from(high) - f64::from(low) + 1.0).max(1.0);
            ((f64::from(self.at[axis]) - f64::from(low) + 0.5) / long).clamp(0.0, 1.0)
        };
        Some((finger, part(0), part(1)))
    }
}

/// The key as the window would say it, with the letters where they are on an American keyboard: without a desktop, nobody
/// says what is written on the keys.
fn key(code: Code, shift: bool) -> Option<Does> {
    let named = |name| (Key::Named(name), PhysicalKey::Code(KeyCode::Enter));
    let sign = |sign: &str| (Key::Character(sign.into()), PhysicalKey::Code(KeyCode::Enter));
    let place = |place| (Key::Dead(None), PhysicalKey::Code(place));
    let (key, place) = match code {
        Code::KEY_SPACE => named(NamedKey::Space),
        Code::KEY_LEFT => named(NamedKey::ArrowLeft),
        Code::KEY_RIGHT => named(NamedKey::ArrowRight),
        Code::KEY_UP => named(NamedKey::ArrowUp),
        Code::KEY_DOWN => named(NamedKey::ArrowDown),
        Code::KEY_ENTER | Code::KEY_KPENTER => named(NamedKey::Enter),
        Code::KEY_ESC => named(NamedKey::Escape),
        Code::KEY_BACKSPACE => named(NamedKey::Backspace),
        Code::KEY_4 | Code::KEY_KP4 => place(KeyCode::Digit4),
        Code::KEY_8 | Code::KEY_KP8 => place(KeyCode::Digit8),
        Code::KEY_MINUS | Code::KEY_KPMINUS => sign("-"),
        Code::KEY_EQUAL | Code::KEY_KPPLUS => sign("+"),
        Code::KEY_C => sign("c"),
        Code::KEY_I => sign("i"),
        Code::KEY_O => sign("o"),
        Code::KEY_B => sign("b"),
        Code::KEY_F => sign("f"),
        Code::KEY_W => sign("w"),
        Code::KEY_K => sign("k"),
        Code::KEY_Q => sign("q"),
        Code::KEY_S => sign("s"),
        Code::KEY_N => sign("n"),
        Code::KEY_M => sign("m"),
        Code::KEY_R => sign("r"),
        _ => return None,
    };
    keys::does(&key, place, shift)
}

struct Reader {
    path: PathBuf,
    device: Device,
    touch: Option<Touch>,
    /// The keys of this one that are down.
    down: Vec<(Code, Button)>,
    shift: bool,
    control: bool,
}

impl Reader {
    /// `None`: it has nothing for us, such as a mouse or the power button.
    fn open(path: PathBuf) -> Option<Reader> {
        let mut device = Device::open(&path).ok()?;
        let axes = device.supported_absolute_axes();
        let has = |axis| axes.is_some_and(|axes| axes.contains(axis));
        let keys = |code| device.supported_keys().is_some_and(|keys| keys.contains(code));
        let many = has(Axis::ABS_MT_POSITION_X) && has(Axis::ABS_MT_TRACKING_ID);
        let direct = device.properties().contains(PropType::DIRECT);
        let is_panel =
            (many || has(Axis::ABS_X)) && (direct || (keys(Code::BTN_TOUCH) && !keys(Code::BTN_TOOL_FINGER)));
        let is_keyboard = keys(Code::KEY_SPACE) && keys(Code::KEY_ENTER);
        if !is_panel && !is_keyboard {
            return None;
        }
        let touch = is_panel.then(|| {
            let (x, y) =
                if many { (Axis::ABS_MT_POSITION_X, Axis::ABS_MT_POSITION_Y) } else { (Axis::ABS_X, Axis::ABS_Y) };
            let mut range = [(0, 1); 2];
            for (axis, info) in device.get_absinfo().into_iter().flatten() {
                if axis == x || axis == y {
                    range[usize::from(axis == y)] = (info.minimum(), info.maximum());
                }
            }
            Touch::new(range, many)
        });
        // What is typed here mustn't also go to the login behind the picture.
        if let Err(err) = device.grab() {
            eprintln!("{} can't be taken alone: {err}", path.display());
        }
        device.set_nonblocking(true).ok()?;
        // Its moments on our clock. An old kernel can't, and then a press counts from when we hear it.
        let clock: libc::c_int = libc::CLOCK_MONOTONIC;
        // SAFETY: EVIOCSCLOCKID reads one number, which lives as long as the call.
        unsafe { libc::ioctl(device.as_raw_fd(), EVIOCSCLOCKID as _, &clock) };
        Some(Reader { path, device, touch, down: Vec::new(), shift: false, control: false })
    }
}

/// `_IOW('E', 0xa0, int)`.
const EVIOCSCLOCKID: u32 = 1 << 30 | 4 << 16 | (b'E' as u32) << 8 | 0xa0;

/// When it happened. A moment that can't be is not believed.
fn moment(event: &InputEvent, now: Nanos) -> Nanos {
    let at = event.timestamp().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let at = Nanos::try_from(at).unwrap_or(0);
    if at <= now && now - at <= SECOND { at } else { now }
}

struct Input<'a> {
    hands: Hands,
    fit: Fit,
    size: (usize, usize),
    orders: &'a Sender<Order>,
    stop: &'a AtomicBool,
}

impl Input<'_> {
    fn give(&self, hands: Vec<Hand>, when: Nanos) {
        for hand in hands {
            let _ = self.orders.send(Order::Hand(hand, when));
        }
    }

    fn event(&mut self, reader: &mut Reader, event: InputEvent) {
        let when = moment(&event, clock::now());
        match event.destructure() {
            EventSummary::AbsoluteAxis(_, axis, value) => {
                if let Some(touch) = &mut reader.touch {
                    touch.axis(axis, value);
                }
            }
            EventSummary::Key(_, Code::BTN_TOUCH, value) => {
                if let Some(touch) = &mut reader.touch {
                    touch.touched(value != 0);
                }
            }
            EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _) => {
                if let Some((finger, x, y)) = reader.touch.as_mut().and_then(Touch::report) {
                    let (x, y) = self.fit.steps(x * self.size.0 as f64, y * self.size.1 as f64);
                    let hands = self.hands.pointer(finger, x, y, when);
                    self.give(hands, when);
                }
            }
            EventSummary::Key(_, code, value) => self.key(reader, code, value, when),
            _ => {}
        }
    }

    /// `value`: 0 is up, 1 is down, and 2 comes again and again while it is held.
    fn key(&mut self, reader: &mut Reader, code: Code, value: i32, when: Nanos) {
        match code {
            Code::KEY_LEFTSHIFT | Code::KEY_RIGHTSHIFT => reader.shift = value != 0,
            Code::KEY_LEFTCTRL | Code::KEY_RIGHTCTRL => reader.control = value != 0,
            Code::KEY_C if reader.control && value == 1 => self.stop.store(true, Ordering::Relaxed),
            _ if value == 0 => {
                if let Some(at) = reader.down.iter().position(|(held, _)| *held == code) {
                    let (_, button) = reader.down.remove(at);
                    let hands = self.hands.button(button, false, when);
                    self.give(hands, when);
                }
            }
            _ if reader.control => {}
            _ => match key(code, reader.shift).filter(|does| value == 1 || does.repeats()) {
                Some(Does::Button(button)) => {
                    reader.down.push((code, button));
                    let hands = self.hands.button(button, true, when);
                    self.give(hands, when);
                }
                Some(Does::Turn(steps)) => {
                    let hands = self.hands.turn(steps, when);
                    self.give(hands, when);
                }
                Some(Does::TempoBy(by)) => self.hands.act(Act::TempoBy(by), when),
                Some(Does::TempoZero) => self.hands.act(Act::Tempo(0.0), when),
                None => {}
            },
        }
    }
}

/// Reads until `stop`. Panels and keyboards can come and go.
pub fn run(hands: Hands, fit: Fit, size: (usize, usize), orders: &Sender<Order>, stop: &AtomicBool) {
    let mut input = Input { hands, fit, size, orders, stop };
    let mut readers: Vec<Reader> = Vec::new();
    // Those that have nothing for us. They stay open for nobody.
    let mut others: HashSet<PathBuf> = HashSet::new();
    let mut looked: Option<Instant> = None;
    while !stop.load(Ordering::Relaxed) {
        if looked.is_none_or(|at| at.elapsed() >= LOOK) {
            looked = Some(Instant::now());
            look(&mut readers, &mut others);
        }
        let mut polls: Vec<libc::pollfd> = readers
            .iter()
            .map(|reader| libc::pollfd { fd: reader.device.as_raw_fd(), events: libc::POLLIN, revents: 0 })
            .collect();
        // SAFETY: `polls` lives as long as the call, and has as many places as it says.
        let ready = unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as libc::nfds_t, 100) };
        if ready <= 0 {
            continue;
        }
        for (at, poll) in polls.iter().enumerate().rev().filter(|(_, poll)| poll.revents != 0) {
            debug_assert_eq!(poll.fd, readers[at].device.as_raw_fd());
            let events: std::io::Result<Vec<InputEvent>> = readers[at].device.fetch_events().map(Iterator::collect);
            match events {
                Ok(events) => events.into_iter().for_each(|event| input.event(&mut readers[at], event)),
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => {
                    // It was pulled out. What it held down comes up.
                    readers.remove(at);
                    let now = clock::now();
                    let hands = input.hands.let_go(now);
                    input.give(hands, now);
                }
            }
        }
    }
    let now = clock::now();
    let hands = input.hands.let_go(now);
    input.give(hands, now);
}

fn look(readers: &mut Vec<Reader>, others: &mut HashSet<PathBuf>) {
    let there: HashSet<PathBuf> = std::fs::read_dir("/dev/input")
        .map(|dir| dir.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    others.retain(|path| there.contains(path));
    for path in there {
        let is_event = path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("event"));
        if !is_event || others.contains(&path) || readers.iter().any(|reader| reader.path == path) {
            continue;
        }
        match Reader::open(path.clone()) {
            Some(reader) => readers.push(reader),
            None => drop(others.insert(path)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::turned::Turn;

    #[test]
    fn one_finger_goes_down_moves_and_comes_up() {
        let mut touch = Touch::new([(0, 719), (0, 1279)], true);
        assert_eq!(touch.report(), None);
        touch.axis(Axis::ABS_MT_TRACKING_ID, 5);
        touch.axis(Axis::ABS_MT_POSITION_X, 0);
        touch.axis(Axis::ABS_MT_POSITION_Y, 1279);
        let (finger, x, y) = touch.report().expect("a finger");
        assert_eq!(finger, Finger::Down);
        // The bottom left of a panel on its side is the bottom right of the picture.
        let fit = Fit::new((720, 1280), (1280.0, 720.0), Turn::Quarter).expect("fits");
        let (across, down) = fit.steps(x * 720.0, y * 1280.0);
        assert!((across - 1279.5).abs() < 0.1 && (down - 719.5).abs() < 0.1, "{across} {down}");
        // The same moment twice says nothing.
        assert_eq!(touch.report(), None);
        touch.axis(Axis::ABS_MT_POSITION_X, 360);
        assert_eq!(touch.report().map(|(finger, ..)| finger), Some(Finger::Move));
        touch.axis(Axis::ABS_MT_TRACKING_ID, -1);
        assert_eq!(touch.report().map(|(finger, ..)| finger), Some(Finger::Up));
        assert_eq!(touch.report(), None);
    }

    #[test]
    fn a_second_finger_does_nothing() {
        let mut touch = Touch::new([(0, 99), (0, 99)], true);
        touch.axis(Axis::ABS_MT_TRACKING_ID, 1);
        touch.axis(Axis::ABS_MT_POSITION_X, 10);
        touch.report();
        touch.axis(Axis::ABS_MT_SLOT, 1);
        touch.axis(Axis::ABS_MT_TRACKING_ID, 2);
        touch.axis(Axis::ABS_MT_POSITION_X, 90);
        assert_eq!(touch.report(), None);
        // The first one goes. The second one that is still there is not a new press.
        touch.axis(Axis::ABS_MT_SLOT, 0);
        touch.axis(Axis::ABS_MT_TRACKING_ID, -1);
        assert_eq!(touch.report().map(|(finger, x, _)| (finger, x < 0.2)), Some((Finger::Up, true)));
        touch.axis(Axis::ABS_MT_SLOT, 1);
        touch.axis(Axis::ABS_MT_POSITION_X, 50);
        assert_eq!(touch.report(), None);
    }

    #[test]
    fn a_panel_that_knows_one_finger() {
        let mut touch = Touch::new([(0, 4095), (0, 4095)], false);
        touch.axis(Axis::ABS_X, 2048);
        touch.axis(Axis::ABS_Y, 0);
        touch.touched(true);
        assert_eq!(touch.report().map(|(finger, x, _)| (finger, (x - 0.5).abs() < 0.001)), Some((Finger::Down, true)));
        touch.touched(false);
        assert_eq!(touch.report().map(|(finger, ..)| finger), Some(Finger::Up));
    }

    #[test]
    fn the_keys_do_what_they_do_in_the_window() {
        assert_eq!(key(Code::KEY_SPACE, false), Some(Does::Button(Button::Play)));
        assert_eq!(key(Code::KEY_4, false), Some(Does::Button(Button::Four)));
        assert_eq!(key(Code::KEY_8, true), Some(Does::Button(Button::Eight)));
        assert_eq!(key(Code::KEY_EQUAL, false), Some(Does::TempoBy(0.001)));
        assert_eq!(key(Code::KEY_MINUS, true), Some(Does::TempoBy(-0.01)));
        assert_eq!(key(Code::KEY_M, false), Some(Does::Button(Button::PushOn)));
        assert_eq!(key(Code::KEY_A, false), None);
    }
}
