//! Pretend outputs for the tests on Linux. They ask for sound at the pace of a real card and measure what comes, without
//! playing it. They are never part of the Mac app.
use super::desk::check_rate;
use super::output::{Card, Device, Opened, Outputs, Place, Seen};
use super::rig::Stage;
use deck_live::Nanos;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

pub fn now() -> Nanos {
    START.elapsed().as_nanos() as Nanos
}

/// `(id, name, channels, rate, plugged in)`. The first one that is plugged in is the one of the system.
type Row = (&'static str, &'static str, usize, u32, bool);

static ROWS: Mutex<[Row; 4]> = Mutex::new([
    ("ears", "Test headphones", 2, 44_100, true),
    ("speakers", "Test speakers", 2, 48_000, true),
    ("interface", "Test interface", 4, 48_000, true),
    ("call", "Test headset in a call", 1, 16_000, true),
]);

/// The loudest number in each channel since the last question.
static HEARD: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];

/// What only a test can do: pull a plug, change the channels or the rate of a device, and listen to the card.
pub fn test(args: &Value) -> Value {
    let mut rows = ROWS.lock().unwrap();
    for row in rows.iter_mut().filter(|row| args["device"] == row.0) {
        row.4 = args["plugged"].as_bool().unwrap_or(row.4);
        row.2 = args["channels"].as_u64().map_or(row.2, |n| n as usize);
        row.3 = args["rate"].as_u64().map_or(row.3, |n| n as u32);
    }
    json!(HEARD.each_ref().map(|n| f32::from_bits(n.swap(0, Ordering::Relaxed))))
}

pub struct System;

fn row(id: Option<&str>) -> Option<Row> {
    let rows = ROWS.lock().unwrap();
    rows.iter().find(|row| row.4 && id.is_none_or(|id| id == row.0)).copied()
}

fn device(row: Row) -> Device {
    let default = self::row(None).is_some_and(|first| first.0 == row.0);
    let place = if row.0 == "speakers" { Place::Speakers } else { Place::Unknown };
    Device { id: row.0.into(), name: row.1.into(), channels: row.2, default, place }
}

struct Pretend {
    row: Row,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Outputs for System {
    fn now(&self) -> Nanos {
        now()
    }

    fn devices(&self) -> Vec<Device> {
        let rows = *ROWS.lock().unwrap();
        rows.into_iter().filter(|row| row.4).map(device).collect()
    }

    fn open(&self, id: Option<&str>, stage: &Arc<Stage>) -> Result<(Opened, Box<dyn Card>), String> {
        const BLOCK: usize = 256;
        let row = row(id).ok_or("No sound output is connected.")?;
        let (_, name, channels, rate, _) = row;
        check_rate(name, f64::from(rate))?;
        stage.restart(rate);
        let stop = Arc::new(AtomicBool::new(false));
        let (stage, stopped) = (stage.clone(), stop.clone());
        let thread = thread::spawn(move || {
            let mut out = vec![0.0; BLOCK * channels];
            let length = BLOCK as u64 * 1_000_000_000 / u64::from(rate);
            let mut next = now();
            while !stopped.load(Ordering::Acquire) {
                thread::sleep(Duration::from_nanos(next.saturating_sub(now())));
                stage.fill(&mut out, channels, false, Some(next + 2 * length), now);
                for frame in out.chunks(channels) {
                    for (most, n) in HEARD.iter().zip(frame) {
                        let louder = |old: u32| (n.abs() > f32::from_bits(old)).then(|| n.abs().to_bits());
                        let _ = most.try_update(Ordering::Relaxed, Ordering::Relaxed, louder);
                    }
                }
                // A machine that was busy for long doesn't have to catch up.
                next = (next + length).max(now().saturating_sub(4 * length));
            }
        });
        let opened = Opened { device: device(row), rate, block: BLOCK as u32 };
        Ok((opened, Box::new(Pretend { row, stop, thread: Some(thread) })))
    }
}

impl Card for Pretend {
    fn look(&mut self) -> Seen {
        let (id, _, channels, rate, _) = self.row;
        match row(Some(id)) {
            Some(now) if now.2 != channels => Seen::Lost,
            Some(now) if now.3 != rate => Seen::Again,
            Some(_) => Seen::Fine,
            None => Seen::Lost,
        }
    }
}

impl Drop for Pretend {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.thread.take().map(JoinHandle::join);
    }
}
