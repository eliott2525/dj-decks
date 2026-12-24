//! What the computer is, and how warm and how fast it was while it played. Everything comes from small files of Linux.

use crate::os;
use crate::sound::Signs;
use serde_json::{Value, json};
use std::fs::read_to_string;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

/// What stands in this file, without the end of the line.
fn file(path: impl Into<PathBuf>) -> Option<String> {
    let text = read_to_string(path.into()).ok()?;
    let text = text.trim_matches(['\0', '\n', ' ']);
    (!text.is_empty()).then(|| text.to_string())
}

/// The value behind `name` and a colon.
fn entry(text: &str, name: &str) -> Option<String> {
    let found = text.lines().filter_map(|line| line.split_once(':')).find(|(key, _)| key.trim() == name)?;
    Some(found.1.trim().to_string())
}

/// Memory of the whole program from `/proc/self/status`, in MB (millions of bytes).
pub fn memory_mb(name: &str) -> Option<f64> {
    let value = entry(&file("/proc/self/status")?, name)?;
    let kibibytes: f64 = value.split(' ').next()?.parse().ok()?;
    Some(crate::times::rounded(kibibytes * 1024.0 / 1e6))
}

fn model() -> Option<String> {
    file("/proc/device-tree/model")
}

pub fn describe() -> Value {
    let info = file("/proc/cpuinfo").unwrap_or_default();
    let cpu = entry(&info, "model name").or_else(model);
    // Fewer than all when something limits this program, which can change from one run to the next.
    let allowed = std::thread::available_parallelism().map_or(1, usize::from);
    let all = info.lines().filter(|line| line.starts_with("processor")).count();
    json!({
        "cpu": cpu.unwrap_or_else(|| "not known".into()),
        "arch": std::env::consts::ARCH,
        "cores": if all > 0 { all } else { allowed },
        "allowed_cores": allowed,
        "kernel": file("/proc/sys/kernel/osrelease"),
        "governor": file("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"),
    })
}

/// The Raspberry Pi says itself if it was too hot or had too little power. `throttled=0x0` is good. Bits 0 to 3 are now,
/// and 16 to 19 are since it was switched on.
pub fn throttled() -> Option<String> {
    model().filter(|model| model.contains("Raspberry"))?;
    let out = std::process::Command::new("vcgencmd").arg("get_throttled").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}

/// The sensor of the processor: where to read it, and what Linux calls it.
fn sensor() -> Option<(PathBuf, String)> {
    let zones = std::fs::read_dir("/sys/class/thermal").ok()?.flatten().map(|entry| entry.path());
    let mut known: Vec<(PathBuf, String)> =
        zones.filter_map(|zone| Some((zone.join("temp"), file(zone.join("type"))?))).collect();
    known.retain(|(temp, _)| temp.exists());
    known.sort();
    let find = |part: &str| known.iter().find(|(_, kind)| kind.to_lowercase().contains(part));
    ["cpu", "pkg_temp", "soc", "acpitz"].iter().find_map(|part| find(part)).cloned()
}

/// Looks at the temperature and at the clock of the processor a few times a second, on a thread of its own.
pub struct Watch {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Seen>,
}

#[derive(Default)]
struct Seen {
    from: Option<String>,
    /// Start, highest and end.
    degrees: Option<[f64; 3]>,
    megahertz: Option<[f64; 2]>,
}

impl Watch {
    pub fn start(signs: Arc<Signs>) -> Watch {
        let stop = Arc::new(AtomicBool::new(false));
        let over = Arc::clone(&stop);
        let sensor = sensor();
        let degrees = move |path: &PathBuf| Some(file(path)?.parse::<f64>().ok()? / 1000.0);
        let thread = std::thread::spawn(move || {
            let mut seen = Seen { from: sensor.as_ref().map(|(_, kind)| kind.clone()), ..Seen::default() };
            loop {
                let last = over.load(Ordering::Acquire);
                if let Some(now) = sensor.as_ref().and_then(|(path, _)| degrees(path)) {
                    let [start, max, _] = seen.degrees.unwrap_or([now; 3]);
                    seen.degrees = Some([start, max.max(now), now]);
                }
                // Before the first block, nobody knows which core it is.
                if signs.blocks.load(Ordering::Relaxed) > 0 {
                    let core = signs.core.load(Ordering::Relaxed);
                    let path = format!("/sys/devices/system/cpu/cpu{core}/cpufreq/scaling_cur_freq");
                    if let Some(now) = file(path).and_then(|text| text.parse::<f64>().ok()) {
                        let [min, max] = seen.megahertz.unwrap_or([now / 1000.0; 2]);
                        seen.megahertz = Some([min.min(now / 1000.0), max.max(now / 1000.0)]);
                    }
                }
                if last {
                    return seen;
                }
                // In short steps, so that nobody waits for it at the end.
                for _ in 0..10 {
                    if !over.load(Ordering::Acquire) {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
            }
        });
        Watch { stop, thread }
    }

    /// The temperature and the clock, as they are in the report.
    pub fn finish(self) -> (Value, Value) {
        self.stop.store(true, Ordering::Release);
        let seen = self.thread.join().unwrap_or_default();
        let degrees =
            seen.degrees.map(|[start, max, end]| json!({"start": start, "max": max, "end": end, "from": seen.from}));
        let clock = seen.megahertz.map(|[min, max]| json!({"min": min.round(), "max": max.round()}));
        (degrees.unwrap_or(Value::Null), clock.unwrap_or(Value::Null))
    }
}

/// Threads that use the processor and the memory as much as they can, until this is dropped.
pub struct Busy {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Busy {
    pub fn start(count: u32) -> Busy {
        let stop = Arc::new(AtomicBool::new(false));
        let threads = (0..count)
            .map(|number| {
                let stop = Arc::clone(&stop);
                std::thread::spawn(move || keep_busy(number, &stop))
            })
            .collect();
        Busy { stop, threads }
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// 16 MB for each thread, more than its part of any cache. So it takes room there from the sound, and the way to the
/// memory too.
fn keep_busy(number: u32, stop: &AtomicBool) {
    let mut numbers = vec![number as f32 + 1.0; 4 << 20];
    while !stop.load(Ordering::Acquire) {
        for piece in numbers.chunks_mut(1 << 16) {
            for number in piece {
                *number = *number * 0.999 + 0.5;
            }
            if stop.load(Ordering::Relaxed) {
                break;
            }
        }
        std::hint::black_box(&mut numbers);
    }
}

/// Percent of one core: this much processor time for this much sound.
pub fn percent_of_core(cpu_ns: u64, seconds: f64) -> f64 {
    crate::times::rounded(cpu_ns as f64 / 1e7 / seconds.max(1e-9))
}

/// The processor time of the whole program since then.
pub struct Cpu(u64);

impl Cpu {
    pub fn start() -> Cpu {
        Cpu(os::process_cpu_ns())
    }

    pub fn used_ns(&self) -> u64 {
        os::process_cpu_ns().saturating_sub(self.0)
    }
}
