//! The outputs of the Mac, through CoreAudio. The calls themselves are in `native/sound.c`.
//!
//! macOS asks for sound on a thread of its own, in [`decks_sound_fill`]. All the rest runs on the thread that owns the
//! decks, never on the one of the window: opening a card can take a second, for example over Bluetooth.
use super::desk::check_rate;
use super::output::{Card, Device, Opened, Outputs, Place, Seen, SleepWatch, block, device_id, same_device};
use super::rig::{Stage, rig};
use deck_live::Nanos;
use std::ffi::{CStr, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::thread;
use std::time::Duration;

/// A card that has been asked for nothing for this long is taken for dead, and opened again.
const STILL: Nanos = 5_000_000_000;

/// Room for a name, in bytes.
const NAME: usize = 512;

/// What a device says about itself. The same as in `sound.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Look {
    rate: f64,
    least: u32,
    most: u32,
    channels: u32,
    source: u32,
    sources: u32,
    latency: u32,
    transport: u32,
    alive: u32,
}
const _: () = assert!(size_of::<Look>() == 40);

/// An output unit of macOS. Only C looks inside.
#[repr(C)]
struct Unit([u8; 0]);

unsafe extern "C" {
    fn decks_sound_devices(ids: *mut u32, most: u32) -> u32;
    fn decks_sound_default() -> u32;
    fn decks_sound_look(id: u32, look: *mut Look) -> u8;
    fn decks_sound_names(
        id: u32,
        source: u32,
        uid: *mut c_char,
        name: *mut c_char,
        source_name: *mut c_char,
        size: u32,
    );
    fn decks_sound_open(
        id: u32,
        rate: f64,
        channels: u32,
        block: *mut u32,
        context: *const c_void,
        made: *mut *mut Unit,
        step: *mut *const c_char,
    ) -> i32;
    fn decks_sound_start(unit: *mut Unit) -> i32;
    fn decks_sound_stop(unit: *mut Unit);
    fn decks_sound_watch(id: u32, context: *const c_void) -> i32;
    fn decks_sound_unwatch(id: u32, context: *const c_void);
    fn mach_absolute_time() -> u64;
    fn mach_continuous_time() -> u64;
    fn mach_timebase_info(info: *mut [u32; 2]) -> i32;
}

/// By what to multiply and to divide the ticks of the Mac's clock, for nanoseconds.
static TICK: LazyLock<[u32; 2]> = LazyLock::new(|| {
    let mut info = [0; 2];
    // SAFETY: the two numbers of `mach_timebase_info_data_t`.
    let failed = unsafe { mach_timebase_info(&mut info) };
    if failed == 0 && info[1] > 0 { info } else { [1, 1] }
});

fn nanos(ticks: u64) -> Nanos {
    let [by, over] = *TICK;
    (u128::from(ticks) * u128::from(by) / u128::from(over)) as Nanos
}

pub fn now() -> Nanos {
    // SAFETY: only reads a counter.
    nanos(unsafe { mach_absolute_time() })
}

/// What the callback needs. It is never freed once a card has started, so a callback that comes too late finds that it
/// has nothing to do. That is about a hundred bytes for each time that an output is opened.
struct Context {
    stage: Arc<Stage>,
    channels: usize,
    /// What the device plays on.
    source: u32,
    /// From the time that a callback is given to the speaker.
    latency: Nanos,
    /// Cleared when the card is dropped.
    live: AtomicBool,
    /// A callback is at work.
    inside: AtomicBool,
    /// The code that makes sound has a bug, or the device plays on something else. The card is silent until it is opened
    /// again.
    broken: AtomicBool,
    /// It is the second of the two.
    moved: AtomicBool,
    sleep: SleepWatch,
    calls: AtomicU64,
    /// How long before the speaker the sound was made: the shortest and the longest time, in nanoseconds.
    ahead: [AtomicI64; 2],
    /// Blocks that were asked for after the time to leave, because macOS itself came too late.
    behind: AtomicU64,
}

impl Context {
    fn fill(&self, out: &mut [f32], channels: usize, host: u64, goes_on: u64, stands_still: u64) {
        let now = nanos(stands_still);
        let slept = self.sleep.slept(nanos(goes_on), now);
        // The time from macOS is when the block leaves the Mac. The device needs a little longer.
        let leaves = (host != 0).then(|| nanos(host).saturating_add(self.latency));
        if let Some(leaves) = leaves {
            let ahead = leaves as i64 - now as i64;
            self.ahead[0].fetch_min(ahead, Ordering::Relaxed);
            self.ahead[1].fetch_max(ahead, Ordering::Relaxed);
            self.behind.fetch_add(u64::from(ahead <= 0), Ordering::Relaxed);
        }
        let spy = spy::begin();
        if spy::CONTROL.load(Ordering::Relaxed) {
            spy::sum(spy::STEPS.load(Ordering::Relaxed));
        } else {
            self.stage.fill(out, channels, slept, leaves, self::now);
        }
        spy::end(spy, out.len() / channels.max(1), leaves.map_or(0, |t| t as i64 - now as i64));
        self.calls.fetch_add(1, Ordering::Relaxed);
    }

    /// The device plays on something else. The headphones mix must not come out of the speakers, so from the next block on
    /// nothing does.
    fn leave(&self) {
        if self.live.swap(false, Ordering::SeqCst) {
            self.moved.store(true, Ordering::Release);
            self.broken.store(true, Ordering::Release);
        }
    }
}

/// Called by `sound.c` for each block. `out` holds zeros.
#[unsafe(no_mangle)]
extern "C" fn decks_sound_fill(
    context: *const c_void,
    out: *mut f32,
    frames: u32,
    channels: u32,
    host: u64,
    goes_on: u64,
    stands_still: u64,
) {
    // SAFETY: a context is never freed after its unit has started.
    let context = unsafe { &*context.cast::<Context>() };
    if channels as usize != context.channels {
        return;
    }
    // SAFETY: `sound.c` compared this with the size of the buffer.
    let out = unsafe { std::slice::from_raw_parts_mut(out, frames as usize * channels as usize) };
    // In this order here, and the other way round in `drop`: one of the two always sees the other.
    context.inside.store(true, Ordering::SeqCst);
    if context.live.load(Ordering::SeqCst) {
        let fill = || context.fill(out, context.channels, host, goes_on, stands_still);
        // A panic must not reach macOS: it would end the program, and the music with it.
        if catch_unwind(AssertUnwindSafe(fill)).is_err() {
            out.fill(0.0);
            context.live.store(false, Ordering::SeqCst);
            context.broken.store(true, Ordering::Release);
        }
    }
    context.inside.store(false, Ordering::SeqCst);
}

/// Called by `sound.c` when the device may have changed what it plays on. Late or repeated news changes nothing. A device
/// that doesn't say what it plays on now counts as changed.
#[unsafe(no_mangle)]
extern "C" fn decks_sound_moved(context: *const c_void, source: u32, known: u8) {
    // SAFETY: a context is never freed after its unit has started.
    let context = unsafe { &*context.cast::<Context>() };
    if known == 0 || source != context.source {
        context.leave();
    }
}

struct Running {
    unit: *mut Unit,
    context: &'static Context,
    number: u32,
    look: Look,
    /// macOS will say when the device plays on something else.
    told: bool,
    /// The callbacks so far, and when that number last changed.
    calls: (u64, Nanos),
}

// SAFETY: macOS lets any thread use a unit, one at a time.
unsafe impl Send for Running {}

impl Card for Running {
    fn look(&mut self) -> Seen {
        if self.context.moved.load(Ordering::Acquire) {
            return Seen::Lost;
        }
        // A device that was pulled out and came back has another number, also when nobody looked in between.
        let Some(look) = look(self.number) else { return Seen::Lost };
        if (look.channels, look.source) != (self.look.channels, self.look.source) {
            return Seen::Lost;
        }
        let calls = self.context.calls.load(Ordering::Relaxed);
        if calls != self.calls.0 {
            self.calls = (calls, now());
        }
        let still = now().saturating_sub(self.calls.1) > STILL;
        if still || self.context.broken.load(Ordering::Acquire) || look.rate.to_bits() != self.look.rate.to_bits() {
            return Seen::Again;
        }
        Seen::Fine
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.context.live.store(false, Ordering::SeqCst);
        // SAFETY: the same two as in `open`. Without a device or a listener it does nothing.
        unsafe { decks_sound_unwatch(self.number, std::ptr::from_ref(self.context).cast()) };
        // SAFETY: made by `decks_sound_open`, and stopped only here.
        unsafe { decks_sound_stop(self.unit) };
        // One that had already begun can still be at work. It lasts a few milliseconds at most.
        for _ in 0..1000 {
            if !self.context.inside.load(Ordering::SeqCst) {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
}

/// `None` when the device is gone.
fn look(number: u32) -> Option<Look> {
    let mut look = Look::default();
    // SAFETY: the C side has the same `Look`.
    let there = unsafe { decks_sound_look(number, &mut look) };
    (there != 0 && look.alive != 0).then_some(look)
}

/// One output with everything that is known about it.
struct Found {
    number: u32,
    uid: String,
    look: Look,
    device: Device,
}

/// Only what is certain. A Bluetooth device, a television or a USB sound card says nothing about who hears it.
fn place(look: &Look) -> Place {
    match (&look.source.to_be_bytes(), &look.transport.to_be_bytes()) {
        // The speakers of the Mac itself, and speakers in a socket that knows them.
        (b"ispk" | b"espk", _) => Place::Speakers,
        // An Aggregate Device or a Multi-Output Device from Audio MIDI Setup.
        (_, b"grup" | b"fgrp") => Place::Several,
        _ => Place::Unknown,
    }
}

fn found(number: u32) -> Option<Found> {
    let look = look(number).filter(|look| look.channels > 0)?;
    let mut names = [[0u8; NAME]; 3];
    let [uid, name, source] = &mut names;
    // SAFETY: each has room for `NAME` bytes.
    unsafe {
        let [uid, name, source] = [uid, name, source].map(|text| text.as_mut_ptr().cast());
        decks_sound_names(number, look.source, uid, name, source, NAME as u32);
    }
    let [uid, name, source] = names.map(|text| {
        CStr::from_bytes_until_nul(&text).map(|text| text.to_string_lossy().into_owned()).unwrap_or_default()
    });
    let several = look.sources > 1 && !source.is_empty() && source != name;
    let device = Device {
        id: device_id(&uid, look.source),
        name: if several { format!("{name} ({source})") } else { name },
        channels: look.channels as usize,
        // SAFETY: only asks.
        default: number == unsafe { decks_sound_default() },
        place: place(&look),
    };
    Some(Found { number, uid, look, device })
}

fn all() -> Vec<Found> {
    let mut numbers = [0; 256];
    // SAFETY: the array has the length that is given.
    let count = unsafe { decks_sound_devices(numbers.as_mut_ptr(), numbers.len() as u32) };
    numbers.into_iter().take(count as usize).filter_map(found).collect()
}

fn open(id: Option<&str>, stage: &Arc<Stage>) -> Result<(Opened, Running), String> {
    let output = match id {
        // SAFETY: only asks.
        None => found(unsafe { decks_sound_default() }).ok_or("No sound output is connected.")?,
        // The plug may have moved since the owner chose this device. It is still their device, so it opens with what it
        // plays on now. Its new id then tells the desk that the sound comes out somewhere else.
        Some(id) => all()
            .into_iter()
            .find(|output| same_device(id, &output.uid))
            .ok_or("This sound output isn't connected any more.")?,
    };
    let Found { number, look, device, .. } = output;
    // Before anything is opened. If the rate changes in the meantime, `Running::look` sees the difference.
    let rate = check_rate(&device.name, look.rate)?;
    let mut block = block(rate, look.least, look.most);
    let context = Box::into_raw(Box::new(Context {
        stage: stage.clone(),
        channels: device.channels,
        source: look.source,
        latency: (f64::from(look.latency) * 1e9 / look.rate) as Nanos,
        live: AtomicBool::new(true),
        inside: AtomicBool::new(false),
        broken: AtomicBool::new(false),
        moved: AtomicBool::new(false),
        sleep: SleepWatch::default(),
        calls: AtomicU64::new(0),
        ahead: [AtomicI64::new(i64::MAX), AtomicI64::new(i64::MIN)],
        behind: AtomicU64::new(0),
    }));
    let failed = |step: &str, error: i32| format!("{} didn't open: macOS couldn't {step} ({error}).", device.name);
    let (mut unit, mut step) = (std::ptr::null_mut(), c"".as_ptr());
    // SAFETY: all places are valid for the call, and `step` always points to a text that is part of the program.
    let error =
        unsafe { decks_sound_open(number, look.rate, look.channels, &mut block, context.cast(), &mut unit, &mut step) };
    if error != 0 {
        // SAFETY: nothing has started, so nobody else has it.
        drop(unsafe { Box::from_raw(context) });
        return Err(failed(&unsafe { CStr::from_ptr(step) }.to_string_lossy(), error));
    }
    // The first callback must not be the one that works out how long a tick is.
    let start = now();
    // SAFETY: from here on it is never freed.
    let context = unsafe { &*context };
    // SAFETY: the context lives forever from here on.
    let told = unsafe { decks_sound_watch(number, std::ptr::from_ref(context).cast()) } == 0;
    let running = Running { unit, context, number, look, told, calls: (0, start) };
    // Some cards take seconds before the first callback, and the computer can sleep in between.
    // SAFETY: only reads a counter.
    let goes_on = nanos(unsafe { mach_continuous_time() });
    context.sleep.slept(goes_on, now());
    // It can have changed since the first look, before anybody listened.
    if self::look(number).is_some_and(|now| now.source != look.source) {
        context.leave();
    }
    stage.restart(rate);
    spy::start(rate);
    // SAFETY: `running` stops it.
    let error = unsafe { decks_sound_start(unit) };
    if error != 0 {
        return Err(failed("start it", error));
    }
    Ok((Opened { device, rate, block }, running))
}

pub struct System;

impl Outputs for System {
    fn now(&self) -> Nanos {
        now()
    }

    fn devices(&self) -> Vec<Device> {
        all().into_iter().map(|output| output.device).collect()
    }

    fn system(&self) -> Option<Device> {
        // SAFETY: only asks.
        found(unsafe { decks_sound_default() }).map(|output| output.device)
    }

    fn open(&self, id: Option<&str>, stage: &Arc<Stage>) -> Result<(Opened, Box<dyn Card>), String> {
        let (opened, card) = open(id, stage)?;
        Ok((opened, Box::new(card)))
    }
}

/// `Decks --sound-check`: opens each output for two seconds, as the app does, and plays silence. Prints one line for each
/// and gives 0 when all is well, 2 when there is no output, and 1 when something is wrong.
pub fn check() -> i32 {
    let outputs = all();
    if outputs.is_empty() {
        println!("This Mac has no sound output. Nothing was measured.");
        return 2;
    }
    let mut fine = true;
    let others = outputs.iter().filter(|output| !output.device.default);
    // The first one as the app opens it when nothing was chosen.
    let system = outputs.iter().find(|output| output.device.default);
    if system.is_none() {
        println!("FAILED: the system uses none of its outputs.");
        fine = false;
    }
    for (id, output) in system.map(|output| (None, output)).into_iter().chain(others.map(|o| (Some(&*o.device.id), o)))
    {
        let kind = String::from_utf8_lossy(&output.look.transport.to_be_bytes()).into_owned();
        let role = if id.is_none() { ", the system's output" } else { "" };
        print!("{} [{kind}{role}]: {} channels, {} Hz", output.device.name, output.device.channels, output.look.rate);
        if output.look.source != 0 {
            print!(", source {}", String::from_utf8_lossy(&output.look.source.to_be_bytes()));
        }
        if let Err(why) = check_rate(&output.device.name, output.look.rate) {
            println!(". Not used: {why}");
            continue;
        }
        let mut measured = measure(id);
        // Another program, or the host of a virtual Mac, can take the processor away for a moment. A fault of ours is there
        // the second time too.
        if let Ok((text, true, false)) = &measured {
            print!("{text}: TOO LATE, so once more");
            measured = measure(id);
        }
        match measured {
            Ok((text, sound, in_time)) => {
                println!("{text}: {}", if sound && in_time { "fine" } else { "FAILED" });
                fine &= sound && in_time;
            }
            Err(why) => {
                println!(": FAILED. {why}");
                fine = false;
            }
        }
    }
    i32::from(!fine)
}

/// What was measured, whether the output is as it should be, and whether the blocks came in time.
fn measure(id: Option<&str>) -> Result<(String, bool, bool), String> {
    let (_decks, mut lates, rig) = rig(48_000);
    let shared = rig.shared();
    let (opened, mut card) = open(id, &Stage::new(rig))?;
    let blocks = || shared.blocks.load(Ordering::Acquire);
    let opening = now();
    while blocks() == 0 {
        if now() - opening > STILL {
            return Err("It opened, but macOS never asked for sound.".into());
        }
        thread::sleep(Duration::from_millis(1));
    }
    let (start, before) = (now(), blocks());
    let first = (start - opening) as f64 / 1e6;
    thread::sleep(Duration::from_secs(2));
    let (seconds, came) = ((now() - start) as f64 / 1e9, blocks() - before);
    let changed = card.look() != Seen::Fine;
    let expected = seconds * f64::from(opened.rate) / f64::from(opened.block.max(1));
    let late = lates.count(now()) + shared.times.silent.load(Ordering::Relaxed);
    let [least, most] = card.context.ahead.each_ref().map(|n| n.load(Ordering::Relaxed) as f64 / 1e6);
    let behind = card.context.behind.load(Ordering::Relaxed);
    let timed = least <= most;
    let told = if card.told { "tells" } else { "DOESN'T TELL" };
    drop(card);
    let stopped = blocks();
    thread::sleep(Duration::from_millis(100));
    let quiet = blocks() == stopped;
    let ahead = if timed { format!("{least:.1} to {most:.1} ms ahead") } else { "no time from macOS".into() };
    let text = format!(
        ", block {}, first callback after {first:.0} ms, {came} callbacks in {seconds:.2} s of {expected:.0} expected, \
         {late} late, {behind} asked for too late, slowest {:.1}%, sound made {ahead}, macOS {told} us of another \
         source{}{}",
        opened.block,
        shared.times.slowest().map_or(0.0, |block| block.share()) * 100.0,
        if changed { ", the output changed meanwhile" } else { "" },
        if quiet { "" } else { ", a callback came after the stop" },
    );
    // A wireless speaker can be two seconds behind.
    let sensible = timed && most > 0.0 && most < 5_000.0;
    let steady = (came as f64 - expected).abs() <= 3.0 + expected * 0.05;
    // One block in a hundred may be late: this program has no say in what else the machine does.
    Ok((text, sensible && !changed && quiet, steady && late.max(behind) * 100 <= came))
}

/// Only for one measurement on a Mac of GitHub.
pub mod spy {
    use std::io::Write;
    use std::sync::Once;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: u32) -> u64;
        fn getrusage(who: i32, usage: *mut [i64; 18]) -> i32;
    }
    const ROOM: usize = 1 << 14;
    const BINS: usize = 44;
    pub static CONTROL: AtomicBool = AtomicBool::new(false);
    pub static STEPS: AtomicU64 = AtomicU64::new(0);
    static RATE: AtomicU64 = AtomicU64::new(48_000);
    static COUNT: AtomicU64 = AtomicU64::new(0);
    static LINES: [[AtomicU64; 9]; ROOM] = [const { [const { AtomicU64::new(0) }; 9] }; ROOM];
    static BEFORE: AtomicU64 = AtomicU64::new(0);
    static WALL: [AtomicU64; BINS] = [const { AtomicU64::new(0) }; BINS];
    static CPU: [AtomicU64; BINS] = [const { AtomicU64::new(0) }; BINS];

    pub fn sum(steps: u64) {
        let mut x = 1.0f64;
        for n in 0..steps {
            x = x.mul_add(0.999, n as f64 * 1e-9);
        }
        std::hint::black_box(x);
    }

    fn cpu() -> u64 {
        unsafe { clock_gettime_nsec_np(16) }
    }

    fn usage() -> [i64; 18] {
        let mut usage = [0; 18];
        unsafe { getrusage(0, &mut usage) };
        usage
    }

    pub fn begin() -> (u64, u64, [i64; 18]) {
        let usage = usage();
        let cpu = cpu();
        (super::now(), cpu, usage)
    }

    fn begun_of(wall: u64) -> i64 {
        wall as i64
    }

    pub fn end((wall, cpu, before): (u64, u64, [i64; 18]), frames: usize, ahead: i64) {
        let leaves = (begun_of(wall) + ahead) as u64;
        let begun = wall;
        let wall = super::now() - wall;
        let cpu = self::cpu() - cpu;
        let after = usage();
        let length = frames as u64 * 1_000_000_000 / RATE.load(Relaxed);
        let last = BEFORE.swap(leaves, Relaxed);
        let left = if last == 0 { 0 } else { (leaves.saturating_sub(last) + length / 2) / length };
        let left = left.saturating_sub(1);
        for (bins, took) in [(&WALL, wall), (&CPU, cpu)] {
            bins[((took * 20 / length) as usize).min(BINS - 1)].fetch_add(1, Relaxed);
        }
        if wall * 5 > length || ahead <= 0 || left > 0 {
            let at = COUNT.load(Relaxed);
            if let Some(line) = LINES.get(at as usize) {
                let faults = [8, 9, 17].map(|n: usize| (after[n] - before[n]) as u64);
                for (to, n) in line.iter().zip([begun, wall, cpu, length, faults[0], faults[1], faults[2], ahead as u64, left]) {
                    to.store(n, Relaxed);
                }
                COUNT.store(at + 1, std::sync::atomic::Ordering::Release);
            }
        }
    }

    pub fn start(rate: u32) {
        static ONCE: Once = Once::new();
        RATE.store(rate.into(), Relaxed);
        ONCE.call_once(|| {
            let kind = if CONTROL.load(Relaxed) { "control" } else { "app" };
            let path = format!("/tmp/decks-blocks-{kind}-{}.txt", std::process::id());
            let Ok(mut file) = std::fs::File::create(path) else { return };
            std::thread::spawn(move || {
                let mut done = 0;
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    let count = COUNT.load(std::sync::atomic::Ordering::Acquire).min(ROOM as u64);
                    for line in &LINES[done..count as usize] {
                        let [begun, wall, cpu, length, minor, major, switches, ahead, left] = line.each_ref().map(|n| n.load(Relaxed));
                        let ms = |n: u64| n as f64 / 1e6;
                        let _ = writeln!(file, "slow at={:.3} wall={:.2} cpu={:.2} of={:.2} minor={minor} major={major} switches={switches} left={left} ahead={:.2}",
                            begun as f64 / 1e9, ms(wall), ms(cpu), ms(length), ahead as i64 as f64 / 1e6);
                    }
                    done = count as usize;
                    let show = |bins: &[AtomicU64; BINS]| bins.iter().map(|n| n.load(Relaxed).to_string()).collect::<Vec<_>>().join(",");
                    let _ = writeln!(file, "bins at={:.3} wall={} cpu={}", super::now() as f64 / 1e9, show(&WALL), show(&CPU));
                }
            });
        });
    }
}

/// `Decks --control SECONDS`: a callback that only does a sum of about 180 microseconds.
pub fn control(seconds: u64) -> i32 {
    let mut best = u64::MAX;
    for _ in 0..20 {
        let start = now();
        spy::sum(100_000);
        best = best.min(now() - start);
    }
    let steps = 100_000 * 180_000 / best.max(1);
    println!("control: 100000 steps take {best} ns, so {steps} for a block");
    spy::STEPS.store(steps, Ordering::Relaxed);
    spy::CONTROL.store(true, Ordering::Relaxed);
    let (_decks, _lates, rig) = rig(48_000);
    match open(None, &Stage::new(rig)) {
        Ok((opened, _card)) => {
            println!("control: {} at {} Hz, block {}", opened.device.name, opened.rate, opened.block);
            thread::sleep(Duration::from_secs(seconds));
            0
        }
        Err(why) => {
            println!("control: {why}");
            1
        }
    }
}
