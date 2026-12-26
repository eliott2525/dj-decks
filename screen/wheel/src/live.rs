//! A real board, on Linux: finds it, and records what it says until somebody presses Enter.
use crate::{PLAYS, Point, Watch, speeds};
use board_message::{Orders, SIZE};
use board_tapes::Line;
use deck_board::{
    Feel, Micros,
    port::{Closed, Got, Port},
};
use std::{
    io::{self, Write},
    sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Without a message, it wakes this often, in ms.
const WAKE: u16 = 10;
/// So often the board hears from us. After 500 ms without a word, all its lights blink.
const LIGHTS: Duration = Duration::from_millis(80);
/// An Enter that comes this soon after the start was meant for something else.
const EARLY: Duration = Duration::from_millis(500);
/// Linux makes a new device for root only, and opens it for others a moment later.
const OPENS: Duration = Duration::from_secs(2);
/// So often the line on the screen changes.
const SHOW: Duration = Duration::from_millis(100);
/// At most this many messages before it looks at anything else.
const MANY: usize = 256;

pub struct Live {
    port: Port,
    /// To the thread that writes, because a write can wait for 5 seconds when the board hangs.
    lights: SyncSender<[u8; Orders::SIZE]>,
    told: Instant,
    /// What the person at the keyboard wrote. Closed when nobody can write any more.
    keys: Receiver<String>,
    /// The cable came out.
    gone: bool,
}

impl Live {
    /// Waits until a board is there.
    pub fn find(keys: Receiver<String>) -> Result<Live, String> {
        Live::new(wait(Port::find)?, keys)
    }

    pub fn new(port: Port, keys: Receiver<String>) -> Result<Live, String> {
        let lights = Live::lights(&port)?;
        Ok(Live { port, lights, told: Instant::now(), keys, gone: false })
    }

    fn lights(port: &Port) -> Result<SyncSender<[u8; Orders::SIZE]>, String> {
        let mut to = port.lights().map_err(|err| format!("the board can't be written to: {err}"))?;
        let (lights, from) = sync_channel::<[u8; Orders::SIZE]>(0);
        thread::spawn(move || {
            for bytes in from {
                // Lights that don't go out change no measurement.
                let _ = to.write(&bytes);
            }
        });
        Ok(lights)
    }

    /// Waits for Enter, and says what was written before it. An Enter from before doesn't count. What the board says
    /// meanwhile is thrown away, and its cable may come out.
    pub fn enter(&mut self) -> Result<String, String> {
        while self.keys.try_recv().is_ok() {}
        loop {
            match self.keys.try_recv() {
                Ok(text) => return Ok(text),
                Err(TryRecvError::Disconnected) => return Ok(String::new()),
                Err(TryRecvError::Empty) => {}
            }
            if self.gone {
                thread::sleep(Duration::from_millis(u64::from(WAKE)));
            } else {
                self.take(|_| {})?;
            }
        }
    }

    /// Records from now on, until Enter, or for as long as `lasts`. It also ends when the cable comes out. When it is out
    /// already, this waits for a board first. `show` gets a line for the screen from time to time.
    pub fn record(
        &mut self,
        feel: &Feel,
        lasts: Option<Duration>,
        mut show: impl FnMut(String),
    ) -> Result<Vec<(Micros, Line)>, String> {
        if self.gone {
            let port = wait(Port::find)?;
            (self.lights, self.port, self.gone) = (Live::lights(&port)?, port, false);
        }
        let start = Instant::now();
        let now = || start.elapsed().as_micros() as Micros;
        let mut watch = Watch::new(*feel, PLAYS);
        let mut lines = vec![(0, Line::Opened)];
        watch.line(0, &Line::Opened);
        let mut shown = start;
        loop {
            match self.keys.try_recv() {
                Ok(_) if start.elapsed() < EARLY => {}
                Ok(_) => break,
                Err(TryRecvError::Disconnected) if lasts.is_none() => {
                    return Err("nobody can press Enter here, so say how long it lasts: --for SECONDS".into());
                }
                Err(_) => {}
            }
            if lasts.is_some_and(|lasts| start.elapsed() >= lasts) {
                break;
            }
            let there = self.take(|bytes| {
                let line = (now(), Line::Message(bytes));
                watch.line(line.0, &line.1);
                lines.push(line);
            })?;
            if !there {
                lines.push((now(), Line::Closed));
                break;
            }
            watch.quiet(now());
            if shown.elapsed() >= SHOW {
                shown = Instant::now();
                show(status(&watch, feel));
            }
        }
        lines.push((now(), Line::End));
        Ok(lines)
    }

    /// Waits a moment, and gives everything that came. `false`: the cable is out.
    fn take(&mut self, mut each: impl FnMut([u8; SIZE])) -> Result<bool, String> {
        if self.told.elapsed() >= LIGHTS {
            self.told = Instant::now();
            // The last one may still be on its way.
            let _ = self.lights.try_send(Orders::default().write());
        }
        self.port.wait(WAKE);
        let mut bytes = [0; SIZE + 1];
        for _ in 0..MANY {
            match self.port.read(&mut bytes) {
                Got::Message(SIZE) => {
                    let mut message = [0; SIZE];
                    message.copy_from_slice(&bytes[..SIZE]);
                    each(message);
                }
                Got::Message(many) => return Err(format!("the board sent {many} bytes and not {SIZE}")),
                Got::Nothing => break,
                Got::Gone(_) => {
                    self.gone = true;
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}

/// Looks with `find` until a board is there, and one that nobody may open for a little longer than Linux needs.
fn wait(mut find: impl FnMut() -> Result<Option<Port>, Closed>) -> Result<Port, String> {
    let (mut said, mut closed) = (false, None);
    loop {
        match find() {
            Ok(Some(port)) => {
                println!("Found the board at {}.", port.path().display());
                return Ok(port);
            }
            Ok(None) => {
                if !std::mem::replace(&mut said, true) {
                    println!("Plug in the button board. Waiting ...");
                }
                closed = None;
            }
            Err(_) if closed.get_or_insert_with(Instant::now).elapsed() < OPENS => {}
            Err(Closed { path, why }) => {
                let rules = "screen/program/linux/70-button-board.rules";
                return Err(format!("{} can't be opened: {why}. See {rules}", path.display()));
            }
        }
        thread::sleep(Duration::from_millis(250));
    }
}

/// One line of the terminal that changes all the time. It has a thread of its own, because a terminal can stand still, and
/// Linux keeps only 63 messages of the board.
pub struct Screen {
    lines: Option<SyncSender<String>>,
    thread: Option<JoinHandle<()>>,
}

impl Screen {
    pub fn start() -> Screen {
        let (lines, from) = sync_channel::<String>(1);
        let thread = thread::spawn(move || {
            for line in from {
                print!("\r\x1b[K{line}");
                let _ = io::stdout().flush();
            }
        });
        Screen { lines: Some(lines), thread: Some(thread) }
    }

    /// Writes over the line. A terminal that is still busy with the last one misses it.
    pub fn show(&self, line: String) {
        let _ = self.lines.as_ref().map(|lines| lines.try_send(line));
    }
}

/// Waits until the last line stands there.
impl Drop for Screen {
    fn drop(&mut self) {
        self.lines = None;
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

/// One line about the wheel as it is now.
fn status(watch: &Watch, feel: &Feel) -> String {
    let points = &watch.seen().points;
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        let text = if watch.is_here() { "The board is there, and no wheel answers." } else { "Hands off, wait ..." };
        return text.into();
    };
    if !watch.sees() {
        return if watch.is_here() { "The wheel doesn't answer any more." } else { "The board is silent." }.into();
    }
    let newest: &[Point] = &points[points.len().saturating_sub(100)..];
    let speed = speeds(newest, feel).last().copied().flatten().unwrap_or(0.0);
    let way = if speed.abs() <= feel.rest {
        "still"
    } else if speed > 0.0 {
        "counts up"
    } else {
        "counts down"
    };
    let turns = (last.place - first.place) as f64 / feel.steps;
    let hand = if last.hand { "hand on" } else { "no hand" };
    let (touches, lost) = (watch.seen().touches.len(), points.iter().map(|point| point.lost).sum::<u32>());
    let speed = speed.abs();
    format!("Go. {turns:+9.3} turns  {way:<11} {speed:>4.1}x  {hand}  touches {touches}  messages missing {lost}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    /// What Linux says, look after look: `x` a board that nobody may open, `-` none, `o` one that opens.
    fn waits(looks: &str) -> Result<Port, String> {
        let mut looks = looks.chars();
        wait(|| match looks.next().expect("it looks too often") {
            'x' => Err(Closed { path: "/dev/hidraw7".into(), why: io::ErrorKind::PermissionDenied.into() }),
            '-' => Ok(None),
            _ => {
                let null = || File::open("/dev/null").expect("it is always there");
                Ok(Some(Port::of(null(), null())))
            }
        })
    }

    #[test]
    fn a_board_that_linux_opens_a_moment_later_is_taken() {
        assert!(waits("--xxxxo").is_ok());
    }

    #[test]
    fn each_board_gets_its_own_time() {
        // The first one goes out again before Linux opened it, and the next one is there at the next look.
        assert!(waits("xxxxxxx-xxo").is_ok());
    }

    #[test]
    fn one_that_stays_closed_says_what_to_do() {
        let begun = Instant::now();
        let why = waits(&"x".repeat(20)).expect_err("nobody may open it");
        assert!(why.contains("/dev/hidraw7") && why.contains("70-button-board.rules"), "{why}");
        assert!(begun.elapsed() >= OPENS);
    }
}
