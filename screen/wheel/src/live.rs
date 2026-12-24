//! A real board, on Linux: finds it, and records what it says until somebody presses Enter.
use crate::{Point, Watch, speeds};
use board_message::{Orders, SIZE};
use board_tapes::Line;
use deck_board::{
    Feel, Micros,
    port::{Closed, Got, Port},
};
use std::{
    io::{self, Write},
    sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    thread,
    time::{Duration, Instant},
};

/// Without a message, it wakes this often, in ms.
const WAKE: u16 = 10;
/// So often the board hears from us. After 500 ms without a word, all its lights blink.
const LIGHTS: Duration = Duration::from_millis(80);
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
}

impl Live {
    /// Waits until a board is there.
    pub fn find(keys: Receiver<String>) -> Result<Live, String> {
        let mut said = false;
        loop {
            match Port::find() {
                Ok(Some(port)) => {
                    println!("Found the board at {}.", port.path().display());
                    return Live::new(port, keys);
                }
                Ok(None) if !said => {
                    said = true;
                    println!("Plug in the button board. Waiting ...");
                }
                Ok(None) => {}
                Err(Closed { path, why }) => {
                    let rules = "screen/program/linux/70-button-board.rules";
                    return Err(format!("{} can't be opened: {why}. See {rules}", path.display()));
                }
            }
            thread::sleep(Duration::from_millis(250));
        }
    }

    pub fn new(port: Port, keys: Receiver<String>) -> Result<Live, String> {
        let mut to = port.lights().map_err(|err| format!("the board can't be written to: {err}"))?;
        let (lights, from) = sync_channel::<[u8; Orders::SIZE]>(0);
        thread::spawn(move || {
            for bytes in from {
                // Lights that don't go out change no measurement.
                let _ = to.write(&bytes);
            }
        });
        Ok(Live { port, lights, told: Instant::now(), keys })
    }

    /// Waits for Enter, and says what was written before it. What the board says meanwhile is thrown away.
    pub fn enter(&mut self) -> Result<String, String> {
        loop {
            match self.keys.try_recv() {
                Ok(text) => return Ok(text),
                Err(TryRecvError::Disconnected) => return Ok(String::new()),
                Err(TryRecvError::Empty) => {}
            }
            if !self.take(|_| {})? {
                return Err("the cable of the board is out".into());
            }
        }
    }

    /// Records from now on, until Enter, or for as long as `lasts`. It also ends when the cable comes out. `show` gets a
    /// line for the screen from time to time.
    pub fn record(
        &mut self,
        feel: &Feel,
        lasts: Option<Duration>,
        mut show: impl FnMut(&str),
    ) -> Result<Vec<(Micros, Line)>, String> {
        let start = Instant::now();
        let now = || start.elapsed().as_micros() as Micros;
        let mut watch = Watch::new(*feel);
        let mut lines = vec![(0, Line::Opened)];
        watch.line(0, &Line::Opened);
        let mut shown = start;
        loop {
            match self.keys.try_recv() {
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
                show(&status(&watch, feel));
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
                Got::Gone(_) => return Ok(false),
            }
        }
        Ok(true)
    }
}

/// Writes over the last line of the terminal.
pub fn show(line: &str) {
    print!("\r\x1b[K{line}");
    let _ = io::stdout().flush();
}

/// One line about the wheel as it is now.
fn status(watch: &Watch, feel: &Feel) -> String {
    let points = &watch.seen().points;
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        let text = if watch.is_here() { "The board is there, and no wheel answers." } else { "Hands off, wait ..." };
        return text.into();
    };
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
