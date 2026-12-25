//! What a sound card must be able to do for the Mix view. The Mac has a real one. Linux has pretend ones, for the tests.
use super::rig::Stage;
use deck_live::Nanos;
use std::sync::Arc;
use std::time::Duration;

/// What the system knows about the thing that makes the sound. Most outputs say nothing, or nothing that helps: a socket
/// for headphones can have a loudspeaker in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Unknown,
    /// Loudspeakers, says the device itself.
    Speakers,
    /// Several devices that play the same.
    #[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
    Several,
}

/// An output that can be chosen.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// Stays the same when the device is unplugged and comes back.
    pub id: String,
    pub name: String,
    pub channels: usize,
    /// The one that the system uses for everything else.
    pub default: bool,
    pub place: Place,
}

/// What a look at an output that plays has found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Fine,
    /// The same output, but it has to be opened again: it runs at another rate, or has stopped asking for sound.
    Again,
    /// It is gone, or was gone for a moment, or its sound may come out somewhere else now: another socket, or another
    /// number of channels.
    Lost,
}

/// An output that plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    pub device: Device,
    pub rate: u32,
    /// Frames per callback, as asked for.
    pub block: u32,
}

/// Stops the sound when it is dropped. After that, nothing calls the [`Stage`] any more.
pub trait Card: Send {
    /// It is asked a few times each second. A card that hears earlier that its sound comes out somewhere else is silent
    /// until then. Another output of the system isn't a change: this one plays on.
    fn look(&mut self) -> Seen;
}

pub trait Outputs: Send {
    /// The clock of the presses and of the card, in nanoseconds.
    fn now(&self) -> Nanos;

    fn devices(&self) -> Vec<Device>;

    /// The one that the system uses for everything else.
    fn system(&self) -> Option<Device> {
        self.devices().into_iter().find(|device| device.default)
    }

    /// Lets a card that runs go on for so long.
    fn rest(&self, time: Duration) {
        std::thread::sleep(time);
    }

    /// Opens a device by its [`Device::id`], or the one of the system. Calls [`Stage::restart`] with the rate, and only then
    /// lets the callback run. No other card uses the stage at that time. It is silent until the desk has seen which device
    /// it became.
    fn open(&self, id: Option<&str>, stage: &Arc<Stage>) -> Result<(Opened, Box<dyn Card>), String>;
}

/// How many frames to ask the card for at once: about 5 ms, at every rate, as far as the card takes it. `most` is 0 when
/// the card doesn't say what it takes.
#[cfg(any(test, target_os = "macos"))]
pub fn block(rate: u32, least: u32, most: u32) -> u32 {
    let wish = 256 * (f64::from(rate) / 48_000.0).round().max(1.0) as u32;
    if most == 0 { wish } else { wish.min(most).max(least) }
}

/// Some devices change what they play on without being another device: a socket for headphones that switches the
/// speakers off. For the owner that is another output, so it gets another [`Device::id`].
#[cfg(any(test, target_os = "macos"))]
pub fn device_id(uid: &str, source: u32) -> String {
    if source == 0 { uid.into() } else { format!("{uid}#{source:08x}") }
}

/// Whether an id from earlier means this device, whatever it plays on now.
#[cfg(any(test, target_os = "macos"))]
pub fn same_device(id: &str, uid: &str) -> bool {
    id.strip_prefix(uid).is_some_and(|rest| rest.is_empty() || rest.len() == 9 && rest.starts_with('#'))
}

/// Notices that the computer has slept. One of its clocks stands still during sleep and the other goes on, so the
/// distance between them only grows by sleeping.
#[cfg(any(test, target_os = "macos"))]
#[derive(Debug, Default)]
pub struct SleepWatch(std::sync::atomic::AtomicU64);

#[cfg(any(test, target_os = "macos"))]
impl SleepWatch {
    /// Shorter than any sleep, longer than the time between reading the two clocks.
    const SLEPT: Nanos = 100_000_000;

    /// True once after each sleep. Read `goes_on` before `stands_still`: a pause between the two makes the distance
    /// shorter, and that is never taken for a sleep.
    pub fn slept(&self, goes_on: Nanos, stands_still: Nanos) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        // 0 means that nobody looked yet.
        let apart = goes_on.saturating_sub(stands_still).saturating_add(1);
        let before = self.0.fetch_max(apart, Relaxed);
        before != 0 && apart > before.saturating_add(Self::SLEPT)
    }
}
