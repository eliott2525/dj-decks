//! A real sound card, through ALSA. It opens the card itself (`hw:`), so nothing of Linux stands in between.

// Only for the clock's thread and for Ctrl-C at the end of this file.
#![allow(unsafe_code)]

use crate::card::{Card, Facts, Fault, Format, Volumes, may_ask, took};
use crate::find::{USB, the_one};
use crate::guard::Quiet;
use crate::{FOUR, Nanos, RATE};
use alsa::mixer::{Mixer, Selem, SelemChannelId};
use alsa::pcm::{Access, Format as Alsa, HwParams, PCM, State};
use alsa::{Direction, ValueOr};
use std::ffi::CString;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const CARDS: &str = "/proc/asound";

/// Longer than any card waits between two blocks. In milliseconds.
const PATIENCE: u32 = 1000;

/// Which card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Which {
    /// The only one with the USB number of the UMC404HD.
    Ours,
    /// Another one, by the names of its output and of its input. Only for a test.
    Other { out: String, into: String },
}

/// Both directions, linked, so that one start starts them together.
struct Ways {
    out: PCM,
    into: PCM,
}

pub struct RealCard {
    which: Which,
    block: usize,
    blocks: usize,
    ways: Option<Ways>,
    facts: Facts,
    bytes_out: Vec<u8>,
    bytes_in: Vec<u8>,
    gaps: u64,
    began: Instant,
}

fn said(what: &str) -> impl Fn(alsa::Error) -> String + '_ {
    move |e| format!("{what}: {e}")
}

/// Opens one direction. The format and the number of channels are what the card gives, and everything else is what we ask for.
fn one_way(name: &str, dir: Direction, block: usize, blocks: usize) -> Result<(PCM, usize, Format), String> {
    let way = if dir == Direction::Playback { "outputs" } else { "inputs" };
    let pcm = PCM::new(name, dir, false)
        .map_err(said(&format!("The {way} of {name} can't be opened. Another program may be using them")))?;
    let (channels, format) = {
        let hw = HwParams::any(&pcm).map_err(said("The card says nothing about itself"))?;
        hw.set_rate_resample(false).map_err(said("No resampling"))?;
        hw.set_access(Access::RWInterleaved).map_err(said("Interleaved numbers"))?;
        hw.set_rate(RATE, ValueOr::Nearest).map_err(said("48,000 frames per second"))?;
        let format = if hw.set_format(Alsa::S32LE).is_ok() {
            Format::S32
        } else {
            hw.set_format(Alsa::S243LE).map_err(said("Neither S32_LE nor S24_3LE"))?;
            Format::S24
        };
        // All that the card has at this rate, but at least four. A pretended one offers 32, and gets the four that we ask for.
        let most = hw.get_channels_max().map_err(said("The number of channels"))? as usize;
        let channels = if most > 8 { FOUR } else { most };
        hw.set_channels(channels as u32).map_err(said("The number of channels"))?;
        hw.set_period_size(block as i64, ValueOr::Nearest).map_err(said("The size of a block"))?;
        hw.set_periods(blocks as u32, ValueOr::Nearest).map_err(said("The number of blocks"))?;
        pcm.hw_params(&hw).map_err(said("The card doesn't take these settings"))?;
        (channels, format)
    };
    {
        // What it really took, and not what we asked for.
        let hw = pcm.hw_params_current().map_err(said("The settings"))?;
        let size = |frames: alsa::Result<i64>| frames.map_or(0, |x| x.max(0) as usize);
        let got = [hw.get_rate().map_or(0, |x| x as usize), size(hw.get_period_size()), size(hw.get_buffer_size())];
        took(way, [RATE as usize, block, block * blocks], got)?;
        let sw = pcm.sw_params_current().map_err(said("The settings"))?;
        // It starts only when we say so, and a gap stops it, so that no old sound is ever repeated.
        sw.set_start_threshold(i64::MAX / 4).map_err(said("The start"))?;
        sw.set_stop_threshold((block * blocks) as i64).map_err(said("The stop"))?;
        sw.set_avail_min(block as i64).map_err(said("The wait"))?;
        pcm.sw_params(&sw).map_err(said("The settings"))?;
    }
    Ok((pcm, channels, format))
}

/// Where each volume control stands that Linux has for a card.
fn volumes(card: u32) -> Vec<String> {
    let Ok(mixer) = Mixer::new(&format!("hw:{card}"), false) else { return vec![] };
    let mut all = vec![];
    for control in mixer.iter().filter_map(Selem::new) {
        let name = control.get_id().get_name().unwrap_or("?").to_string();
        for channel in SelemChannelId::all() {
            let mut say = |way: &str, volume: alsa::Result<i64>, on: alsa::Result<i32>| {
                let volume = volume.map(|x| x.to_string()).unwrap_or("-".into());
                let on = on.map(|x| if x == 0 { "off" } else { "on" }).unwrap_or("-");
                all.push(format!("{name} {way} {channel:?} {volume} {on}"));
            };
            if control.has_playback_volume() && control.has_playback_channel(*channel) {
                say("out", control.get_playback_volume(*channel), control.get_playback_switch(*channel));
            }
            if control.has_capture_volume() && control.has_capture_channel(*channel) {
                say("in", control.get_capture_volume(*channel), control.get_capture_switch(*channel));
            }
        }
    }
    all
}

impl RealCard {
    /// `block` frames, `blocks` times, for both directions.
    pub fn open(which: Which, block: usize, blocks: usize) -> Result<Self, String> {
        may_ask(block, blocks)?;
        let (ways, facts) = Self::connect(&which, block, blocks)?;
        let bytes = |channels: usize| vec![0; channels * block * facts.format.bytes()];
        let mut it = Self {
            bytes_out: bytes(facts.outs),
            bytes_in: bytes(facts.ins),
            which,
            block,
            blocks,
            ways: Some(ways),
            facts,
            gaps: 0,
            began: Instant::now(),
        };
        it.start().map_err(said("The card doesn't start"))?;
        Ok(it)
    }

    fn connect(which: &Which, block: usize, blocks: usize) -> Result<(Ways, Facts), String> {
        let (out_name, in_name, name, usb) = match which {
            Which::Ours => {
                let found = the_one(Path::new(CARDS), USB)?;
                let hw = format!("hw:{},0", found.number);
                (hw.clone(), hw, found.id, found.usb)
            }
            Which::Other { out, into } => (out.clone(), into.clone(), format!("{out} and {into}"), String::new()),
        };
        let (out, outs, format) = one_way(&out_name, Direction::Playback, block, blocks)?;
        let (into, ins, same) = one_way(&in_name, Direction::Capture, block, blocks)?;
        if format != same {
            return Err(format!("The outputs take {format} and the inputs give {same}"));
        }
        // Started together, both count the same frames, and the delay is the same each time.
        out.link(&into).map_err(said("The inputs and the outputs can't be started together"))?;
        let facts = Facts { name, usb, ins, outs, block, blocks, format, other: *which != Which::Ours };
        Ok((Ways { out, into }, facts))
    }

    /// Fills the outputs with silence and starts both directions. Also after a gap: what was in the card then is thrown away.
    fn start(&mut self) -> Result<(), alsa::Error> {
        let Some(Ways { out, into }) = &self.ways else { return Ok(()) };
        // Both may have stopped already, and then there is nothing to drop.
        let _ = out.drop();
        let _ = into.drop();
        // They are linked, so this can already prepare both. A second time does no harm.
        out.prepare()?;
        if into.state() != State::Prepared {
            into.prepare()?;
        }
        self.bytes_out.fill(0);
        for _ in 0..self.blocks {
            out.io_bytes().writei(&self.bytes_out)?;
        }
        out.start()
    }

    /// What an error means. A gap is repaired at once, with silence.
    fn fault(&mut self) -> Fault {
        let states = self.ways.as_ref().map(|w| [w.out.state(), w.into.state()]);
        if states.is_none_or(|s| s.contains(&State::Disconnected)) {
            return self.gone();
        }
        // They are linked, so Linux stops both and says XRun of both. Whatever else stopped them counts too.
        self.gaps += 1;
        match self.start() {
            Ok(()) => Fault::Gap,
            Err(_) => self.gone(),
        }
    }

    fn gone(&mut self) -> Fault {
        self.ways = None;
        Fault::Gone
    }
}

impl Card for RealCard {
    fn facts(&self) -> &Facts {
        &self.facts
    }

    fn read(&mut self, input: &mut [f32]) -> Result<usize, Fault> {
        let size = self.facts.ins * self.facts.format.bytes();
        let mut done = 0;
        while done < self.block {
            let Some(Ways { into, .. }) = &self.ways else { return Err(Fault::Gone) };
            // Never without an end: a card that is pulled out must not hold the program.
            let came = match into.wait(Some(PATIENCE)) {
                Ok(true) => into.io_bytes().readi(self.bytes_in.get_mut(done * size..).unwrap_or_default()),
                Ok(false) => return Err(self.gone()),
                Err(e) => Err(e),
            };
            match came {
                Ok(frames) => done += frames,
                Err(_) => return Err(self.fault()),
            }
        }
        self.facts.format.read(&self.bytes_in, input);
        Ok(done)
    }

    fn write(&mut self, block: Quiet<'_>) -> Result<(), Fault> {
        self.facts.format.write(block, &mut self.bytes_out);
        let size = self.facts.outs * self.facts.format.bytes();
        let mut done = 0;
        while done < self.block {
            let Some(Ways { out, .. }) = &self.ways else { return Err(Fault::Gone) };
            // As above: when only the outputs stand still, a stop must not wait for them either.
            let went = match out.wait(Some(PATIENCE)) {
                Ok(true) => out.io_bytes().writei(self.bytes_out.get(done * size..).unwrap_or_default()),
                Ok(false) => return Err(self.gone()),
                Err(e) => Err(e),
            };
            match went {
                Ok(frames) => done += frames,
                Err(_) => return Err(self.fault()),
            }
        }
        Ok(())
    }

    fn again(&mut self) -> Result<(), String> {
        self.ways = None;
        std::thread::sleep(Duration::from_millis(200));
        let (ways, facts) = Self::connect(&self.which, self.block, self.blocks)?;
        self.ways = Some(ways);
        self.bytes_out.resize(facts.outs * self.block * facts.format.bytes(), 0);
        self.bytes_in.resize(facts.ins * self.block * facts.format.bytes(), 0);
        self.facts = facts;
        self.start().map_err(|e| {
            self.ways = None;
            format!("The card is there and doesn't start: {e}")
        })
    }

    fn gaps(&self) -> u64 {
        self.gaps
    }

    /// The card may have another number each time that it comes back.
    fn volumes(&self) -> Volumes {
        match self.which {
            Which::Ours => {
                Box::new(|| the_one(Path::new(CARDS), USB).map(|found| volumes(found.number)).unwrap_or_default())
            }
            Which::Other { .. } => Box::new(Vec::new),
        }
    }

    fn now(&self) -> Nanos {
        self.began.elapsed().as_nanos() as Nanos
    }
}

/// Whether [`first`] was allowed.
pub static FIRST: AtomicBool = AtomicBool::new(false);

/// Asks Linux to serve this thread before all others. Without the permission everything still works, with less reserve.
pub fn first() {
    let how = libc::sched_param { sched_priority: 70 };
    // SAFETY: it reads one struct, which lives until the call is over. 0 means this thread.
    let ok = unsafe { libc::sched_setscheduler(0, libc::SCHED_FIFO, &raw const how) } == 0;
    FIRST.store(ok, Ordering::Release);
}

/// Set by Ctrl-C, by `kill`, and when the terminal is closed.
static STOPPED: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_: libc::c_int) {
    STOPPED.store(true, Ordering::Release);
}

/// From now on these signals only say that everything has to end: the sound falls first. A second one ends it at once.
pub fn catch_signals() -> impl Fn() -> bool {
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler only stores into an atomic, which is allowed in a signal. The struct starts as zeros, which is
        // valid for it: no flags, no blocked signals.
        unsafe {
            let mut how: libc::sigaction = std::mem::zeroed();
            how.sa_sigaction = stop as extern "C" fn(libc::c_int) as usize;
            how.sa_flags = libc::SA_RESETHAND | libc::SA_RESTART;
            libc::sigaction(signal, &raw const how, std::ptr::null_mut());
        }
    }
    || STOPPED.load(Ordering::Acquire)
}

/// Whether a name can be given to ALSA.
pub fn is_name(name: &str) -> bool {
    name.starts_with("hw:") && CString::new(name).is_ok()
}
