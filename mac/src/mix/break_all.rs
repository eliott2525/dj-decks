//! The evening before the evening: what would embarrass a DJ in front of a room. Nothing here builds anything. Each file
//! is one way to attack the real desk, with real files and pretend sound cards. What is still wrong is marked `ignore`,
//! with what the room hears. The hands come from a seed, so a second run does the same.
//!
//! `DECKS_SEEDS=200 cargo test --release break_ -- --nocapture` looks longer and prints what was measured.
use super::attack::{Dice, block, seeds};
use super::*;
use std::thread::{self, JoinHandle};

#[path = "break_clicks.rs"]
mod break_clicks;
#[path = "break_late.rs"]
mod break_late;
#[path = "break_leaks.rs"]
mod break_leaks;
#[path = "break_songs.rs"]
mod break_songs;
#[path = "break_two_hours.rs"]
mod break_two_hours;

/// One output of the [`Rack`]. Two of them can have the same name, as two equal sound cards have.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Socket {
    id: &'static str,
    name: &'static str,
    channels: usize,
    rate: u32,
    /// Frames per callback.
    block: usize,
}

const fn socket(id: &'static str, channels: usize, rate: u32) -> Socket {
    Socket { id, name: id, channels, rate, block: BLOCK }
}

/// What a card does with a block that it got: its first number belongs to this card alone.
type Listener = Arc<dyn Fn(&Running, &[f32]) + Send + Sync>;

/// Sound cards with a thread of their own. So the desk and the callback really run at the same time.
struct Rack {
    clock: AtomicU64,
    /// How many times faster than a real card. 0 is as fast as the machine goes. On Linux the kernel then ends the
    /// thread at its first system call, so a card that goes on has made none.
    pace: u32,
    sockets: Mutex<Vec<Socket>>,
    runs: Mutex<Option<Arc<Running>>>,
    listener: Listener,
}

/// A card at work.
struct Running {
    socket: Socket,
    frames: AtomicU64,
    /// The owner said that only headphones play this one, and nothing has happened since that ends it.
    alone: AtomicBool,
    /// The computer sleeps before the next block.
    sleeps: AtomicBool,
    /// How many times the callback asked for memory, or gave some back.
    asked: AtomicU64,
    stop: AtomicBool,
    stopped: AtomicBool,
}

/// From here on, the kernel ends this thread at its first system call. False where that isn't possible.
#[cfg(target_os = "linux")]
fn no_system_calls() -> bool {
    unsafe extern "C" {
        fn prctl(what: i32, ...) -> i32;
    }
    const PR_SET_SECCOMP: i32 = 22;
    const STRICT: std::ffi::c_ulong = 1;
    // SAFETY: only this thread changes, and it takes no lock after this.
    unsafe { prctl(PR_SET_SECCOMP, STRICT) == 0 }
}
#[cfg(not(target_os = "linux"))]
fn no_system_calls() -> bool {
    false
}

struct Plugged(Arc<Rack>, Arc<Running>, Option<JoinHandle<()>>);

impl Rack {
    fn new(sockets: &[Socket], pace: u32, listener: Listener) -> Arc<Self> {
        Arc::new(Self {
            clock: AtomicU64::new(1_000_000_000),
            pace,
            sockets: Mutex::new(sockets.into()),
            runs: Mutex::default(),
            listener,
        })
    }

    fn running(&self) -> Option<Arc<Running>> {
        self.runs.lock().unwrap().clone()
    }

    /// Waits until the card has made so much more sound, or is gone.
    fn pass(&self, seconds: f64) {
        let Some(card) = self.running() else { return };
        let until = card.frames.load(Ordering::Acquire) + (seconds * f64::from(card.socket.rate)) as u64;
        let start = std::time::Instant::now();
        while card.frames.load(Ordering::Acquire) < until && !card.stop.load(Ordering::Acquire) {
            thread::yield_now();
            assert!(start.elapsed() < Duration::from_secs(30), "the callback stopped, or made a system call");
        }
    }
}

impl Outputs for Arc<Rack> {
    fn now(&self) -> Nanos {
        self.clock.load(Ordering::Relaxed)
    }

    fn devices(&self) -> Vec<Device> {
        let sockets = self.sockets.lock().unwrap();
        let device = |(i, s): (usize, &Socket)| Device {
            id: s.id.into(),
            name: s.name.into(),
            channels: s.channels,
            default: i == 0,
            place: place(s.id),
        };
        sockets.iter().enumerate().map(device).collect()
    }

    fn rest(&self, time: Duration) {
        match self.pace {
            0 => self.pass(time.as_secs_f64()),
            // As the Mac does: it only waits, whether the card comes by or not.
            pace => thread::sleep(time / pace),
        }
    }

    fn open(&self, id: Option<&str>, stage: &Arc<Stage>) -> Result<(Opened, Box<dyn Card>), String> {
        let found = self.sockets.lock().unwrap().iter().find(|s| id.is_none_or(|id| id == s.id)).copied();
        let socket = found.ok_or("No sound output is connected.")?;
        check_rate(socket.name, f64::from(socket.rate))?;
        stage.restart(socket.rate);
        let card = Arc::new(Running {
            socket,
            frames: AtomicU64::new(0),
            alone: AtomicBool::new(false),
            sleeps: AtomicBool::new(false),
            asked: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
        });
        assert!(self.runs.lock().unwrap().replace(card.clone()).is_none(), "two cards at the same time");
        let (rack, stage, runs) = (self.clone(), stage.clone(), card.clone());
        let work = thread::spawn(move || {
            let mut out = vec![0.0; socket.block * socket.channels];
            let length = socket.block as u64 * 1_000_000_000 / u64::from(socket.rate);
            let mut next = std::time::Instant::now();
            let strict = rack.pace == 0 && no_system_calls();
            while !runs.stop.load(Ordering::Acquire) {
                let slept = runs.sleeps.swap(false, Ordering::AcqRel);
                if slept {
                    runs.alone.store(false, Ordering::Release);
                }
                let now = rack.now();
                let before = ASKED.get();
                stage.fill(&mut out, socket.channels, slept, Some(now + 2 * length), || now);
                runs.asked.fetch_add((ASKED.get() - before) as u64, Ordering::Relaxed);
                rack.clock.fetch_add(length, Ordering::Relaxed);
                (rack.listener)(&runs, &out);
                runs.frames.fetch_add(socket.block as u64, Ordering::Release);
                if rack.pace > 0 {
                    next += Duration::from_nanos(length / u64::from(rack.pace));
                    thread::sleep(next.saturating_duration_since(std::time::Instant::now()));
                } else if !strict {
                    thread::yield_now();
                }
            }
            runs.stopped.store(true, Ordering::Release);
            if strict {
                // Nothing may be given back here: a lock of the allocator would stay taken for ever.
                no_system_calls();
            }
        });
        let device = Device {
            id: socket.id.into(),
            name: socket.name.into(),
            channels: socket.channels,
            default: false,
            place: place(socket.id),
        };
        let opened = Opened { device, rate: socket.rate, block: socket.block as u32 };
        Ok((opened, Box::new(Plugged(self.clone(), card, Some(work)))))
    }
}

impl Card for Plugged {
    fn look(&mut self) -> Seen {
        let Self(rack, card, _) = self;
        match rack.sockets.lock().unwrap().iter().find(|s| s.id == card.socket.id) {
            Some(now) if *now == card.socket => Seen::Fine,
            Some(now) if now.channels == card.socket.channels => Seen::Again,
            _ => Seen::Lost,
        }
    }
}

impl Drop for Plugged {
    fn drop(&mut self) {
        let Self(rack, card, work) = self;
        card.stop.store(true, Ordering::Release);
        let start = std::time::Instant::now();
        while !card.stopped.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(10) {
            thread::yield_now();
        }
        *rack.runs.lock().unwrap() = None;
        if thread::panicking() {
            return;
        }
        assert!(card.stopped.load(Ordering::Acquire), "the callback stopped, or made a system call");
        assert_eq!(card.asked.load(Ordering::Relaxed), 0, "the callback asked for memory");
        if rack.pace > 0 {
            work.take().unwrap().join().unwrap();
        }
    }
}

/// A song that is one number from its first frame to its last one. The mixer changes no bit of it, so each output tells
/// which song it plays.
fn level(name: &'static str, seconds: f64, level: i16) -> (Song, Decoding) {
    sound(name, seconds, move |_| level)
}

/// A low note. What is above 3 kHz isn't in the song.
fn low(hz: f64, loud: f64) -> impl FnMut(usize) -> i16 {
    move |i| ((i as f64 * hz * std::f64::consts::TAU / RATE as f64).sin() * 32_767.0 * loud).round() as i16
}

/// The highest number above 3 kHz, in dB, and at which frame. 0 dB is one track at full volume in the room.
fn click(sound: &[f32], rate: u32) -> (f64, usize) {
    use std::f64::consts::PI;
    const HALF: usize = 160;
    // A windowed filter: nothing below 2 kHz gets through, and all from 4 kHz on.
    let edge = 3_000.0 / f64::from(rate);
    let bend = |x: f64| {
        (1..25).fold((1.0, 1.0), |(sum, term), k| {
            let term: f64 = term * (x / 2.0 / f64::from(k)).powi(2);
            (sum + term, term)
        })
    };
    let taps: Vec<f64> = (0..=2 * HALF)
        .map(|i| {
            let k = i as f64 - HALF as f64;
            let window = bend(10.0 * (1.0 - (k / HALF as f64).powi(2)).max(0.0).sqrt()).0 / bend(10.0).0;
            let low = if k == 0.0 { 2.0 * edge } else { (2.0 * PI * edge * k).sin() / (PI * k) };
            (if k == 0.0 { 1.0 } else { 0.0 } - low) * window
        })
        .collect();
    let mut most = (0.0f64, 0);
    for (at, piece) in sound.windows(taps.len()).enumerate() {
        let high = piece.iter().zip(&taps).map(|(n, t)| f64::from(*n) * t).sum::<f64>().abs();
        if high > most.0 {
            most = (high, at + HALF);
        }
    }
    (20.0 * (most.0 / 0.5).max(1e-9).log10(), most.1)
}

/// When the kernel lets a system call pass, a card that goes on proves nothing.
#[cfg(target_os = "linux")]
#[test]
fn the_kernel_ends_a_callback_that_makes_a_system_call() {
    for calls in [false, true] {
        let steps = Arc::new([AtomicBool::new(false), AtomicBool::new(false)]);
        let seen = steps.clone();
        thread::spawn(move || {
            seen[0].store(no_system_calls(), Ordering::Release);
            if calls {
                thread::yield_now();
            }
            seen[1].store(true, Ordering::Release);
            no_system_calls();
        });
        thread::sleep(Duration::from_millis(200));
        assert_eq!(steps.each_ref().map(|step| step.load(Ordering::Acquire)), [true, !calls]);
    }
}

/// A step of a tenth of full volume, and the same note without it.
#[test]
fn the_ear_for_clicks_hears_a_click() {
    let mut note = low(50.0, 0.8);
    let clean: Vec<f32> = (0..20_000).map(|i| f32::from(note(i)) / 65_536.0).collect();
    assert!(click(&clean, RATE as u32).0 < -80.0, "{:?}", click(&clean, RATE as u32));
    let mut broken = clean;
    broken[9_000..].iter_mut().for_each(|n| *n += 0.05);
    let (loud, at) = click(&broken, RATE as u32);
    assert!(loud > -30.0 && at.abs_diff(9_000) < 3, "{loud} at {at}");
}
