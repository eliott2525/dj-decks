//! What a sound card must be able to do for the Mix view. The Mac has a real one. Linux has pretend ones, for the tests.
use super::rig::Stage;
use deck_live::Nanos;
use std::sync::Arc;

/// An output that can be chosen.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// Stays the same when the device is unplugged and comes back.
    pub id: String,
    pub name: String,
    pub channels: usize,
    /// The one that the system uses for everything else.
    pub default: bool,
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
    /// True when this output is gone, runs at another rate or with other channels, or, if the owner follows the system,
    /// when the system uses another one now. It is asked a few times each second.
    fn changed(&mut self) -> bool;
}

pub trait Outputs: Send {
    /// The clock of the presses and of the card, in nanoseconds.
    fn now(&self) -> Nanos;

    fn devices(&self) -> Vec<Device>;

    /// Opens a device by its [`Device::id`], or the one of the system. Calls [`Stage::restart`] with the rate, and only then
    /// lets the callback run. No other card uses the stage at that time.
    fn open(&self, id: Option<&str>, stage: &Arc<Stage>) -> Result<(Opened, Box<dyn Card>), String>;
}
