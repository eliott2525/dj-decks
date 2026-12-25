//! A real sound card, through cpal: CoreAudio on a Mac, and ALSA on Linux. Taken over from `engine/app` and `engine/play`.
#[cfg(target_os = "linux")]
use super::choice;
use super::{AUTO, Lent, Refused, lend, protect, returned};
use crate::clock::{self, Nanos, frames_to_nanos};
use cpal::{
    BufferSize, Device, ErrorKind, FromSample, OutputCallbackInfo, SampleFormat, SizedSample, Stream, StreamConfig,
    SupportedBufferSize, SupportedStreamConfigRange,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use deck_core::{Engine, Frame, SILENCE};
use deck_live::Player;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::Receiver,
};

/// The most that the deck makes at once. A card that asks for more gets it in pieces.
const ROOM: usize = 8192;
/// How many frames we ask for at a time. A Mac is quick enough for the smaller one.
const WANTED: u32 = if cfg!(target_os = "macos") { 128 } else { 256 };
/// The first blocks of ALSA only fill the memory of the card, and their times aren't right yet.
const SILENT: u32 = if cfg!(target_os = "macos") { 0 } else { 2 };
/// Kinds of numbers that a card can take, the best one first.
const FORMATS: [SampleFormat; 3] = [SampleFormat::F32, SampleFormat::I32, SampleFormat::I16];

/// A card that plays.
pub struct Card {
    stream: Stream,
    back: Receiver<Player<Engine>>,
    /// The system said that the card is gone, or another one.
    gone: Arc<AtomicBool>,
    name: String,
    /// How the system names it, and its rate. On a Mac both can change while it plays.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    id: String,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    rate: u32,
}

/// The card and how it will be opened.
struct Way {
    device: Device,
    name: String,
    id: String,
    config: StreamConfig,
    format: SampleFormat,
}

fn id_of(device: &Device) -> String {
    device.id().map(|id| id.to_string()).unwrap_or_default()
}

fn name_of(device: &Device) -> String {
    device.description().map(|about| about.name().to_string()).unwrap_or_else(|_| "a card without a name".into())
}

/// The cards that this can mean, the best one first. There is at least one.
fn devices(wanted: Option<&str>) -> Result<Vec<Device>, String> {
    let host = cpal::default_host();
    // Elsewhere, the system knows best which card is the right one.
    let Some(wanted) = wanted.filter(|wanted| cfg!(target_os = "linux") || *wanted != AUTO) else {
        return Ok(vec![host.default_output_device().ok_or("this computer has no sound card")?]);
    };
    let all = || host.output_devices().map_err(|err| format!("can't ask for the sound cards: {err}"));
    #[cfg(target_os = "linux")]
    if wanted == AUTO {
        let cards = choice::cards(std::path::Path::new("/proc/asound"));
        // Nobody asks ALSA without a card. It would write ten lines about it, each second.
        if cards.is_empty() {
            return Err("no sound card is plugged in".into());
        }
        let all: Vec<Device> = all()?.collect();
        // `hw` is the card itself. `plughw` is the same card, and converts what it can't play itself.
        let names = cards.iter().flat_map(|card| ["hw", "plughw"].map(|kind| format!(":{kind}:{card}")));
        let found: Vec<Device> =
            names.filter_map(|name| all.iter().find(|device| id_of(device).ends_with(&name)).cloned()).collect();
        return if found.is_empty() { Err(format!("the card {} isn't ready", cards[0])) } else { Ok(found) };
    }
    let low = wanted.to_lowercase();
    let has =
        |device: &Device| name_of(device).to_lowercase().contains(&low) || id_of(device).to_lowercase().contains(&low);
    let found = all()?.find(has).ok_or_else(|| format!("no sound card has '{wanted}' in its name"))?;
    Ok(vec![found])
}

/// The rate at which the card likes to play. `None` without a card.
pub fn rate(wanted: Option<&str>) -> Option<u32> {
    let usual = devices(wanted).ok()?.into_iter().filter_map(|device| device.default_output_config().ok());
    usual.map(|usual| usual.sample_rate()).find(|rate| *rate > 0)
}

fn way(wanted: Option<&str>) -> Result<Way, String> {
    let mut why = None;
    for device in devices(wanted)? {
        match way_of(device) {
            Ok(way) => return Ok(way),
            // What the best one said counts.
            Err(err) => why = why.or(Some(err)),
        }
    }
    Err(why.unwrap_or_default())
}

fn way_of(device: Device) -> Result<Way, String> {
    let (name, id) = (name_of(&device), id_of(&device));
    let said = |err: cpal::Error| format!("can't use the card '{name}': {err}");
    let usual = device.default_output_config().map_err(said)?;
    let rate = usual.sample_rate();
    // Two sides if possible, then the fewest that hold two, and one side as the last way. A Mac mixes by itself, so there
    // the usual way of the card counts.
    let found = if cfg!(target_os = "macos") {
        (rate > 0 && usual.channels() > 0).then(|| (usual.sample_format(), usual.channels()))
    } else {
        let ways: Vec<SupportedStreamConfigRange> =
            device.supported_output_configs().map_err(said)?.filter(|way| way.contains_rate(rate)).collect();
        FORMATS.iter().find_map(|format| {
            let ways = ways.iter().filter(|way| way.sample_format() == *format);
            let channels = ways.map(SupportedStreamConfigRange::channels);
            channels.min_by_key(|many| (*many < 2, *many)).map(|many| (*format, many))
        })
    };
    let (format, channels) = found.ok_or_else(|| format!("the card '{name}' plays in no way that we know"))?;
    let buffer_size = match *usual.buffer_size() {
        SupportedBufferSize::Range { min, max } if min <= max => BufferSize::Fixed(WANTED.clamp(min, max)),
        _ => BufferSize::Default,
    };
    Ok(Way { device, name, id, config: StreamConfig { channels, sample_rate: rate, buffer_size }, format })
}

impl Card {
    /// Opens the card and starts to play. When that fails, the player comes back, if the card has let go of it.
    pub fn open(mut player: Player<Engine>, wanted: Option<&str>) -> Result<Card, Refused> {
        let way = match way(wanted) {
            Ok(way) => way,
            Err(why) => return Err((Some(Box::new(player)), why)),
        };
        player.set_rate(way.config.sample_rate);
        match way.play(player, way.config) {
            // Once more with the block that the card likes best.
            Err((Some(player), first)) if way.config.buffer_size != BufferSize::Default => {
                let config = StreamConfig { buffer_size: BufferSize::Default, ..way.config };
                way.play(*player, config).map_err(|(player, _)| (player, first))
            }
            result => result,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The card is gone, or the owner chose another one, or another rate.
    pub fn changed(&self) -> bool {
        if self.gone.load(Ordering::Acquire) {
            return true;
        }
        // Not each of these comes as an error of the card.
        #[cfg(target_os = "macos")]
        if let Some(now) = devices(None).ok().and_then(|all| all.into_iter().next()) {
            let id = id_of(&now);
            let rate = now.default_output_config().map(|usual| usual.sample_rate());
            return (!id.is_empty() && id != self.id) || rate.is_ok_and(|rate| rate != self.rate);
        }
        false
    }

    /// Stops it. The player comes out of what this gives back.
    pub fn close(self) -> Receiver<Player<Engine>> {
        let _ = self.stream.pause();
        drop(self.stream);
        self.back
    }
}

impl Way {
    fn play(&self, player: Player<Engine>, config: StreamConfig) -> Result<Card, Refused> {
        let (lent, back) = lend(player);
        let gone = Arc::new(AtomicBool::new(false));
        let lost = gone.clone();
        // It can come on the thread of the sound, so it only sets a flag.
        let failed = move |err: cpal::Error| {
            if matches!(
                err.kind(),
                ErrorKind::DeviceChanged | ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated
            ) {
                lost.store(true, Ordering::Release);
            }
        };
        let stream = match self.format {
            SampleFormat::F32 => stream::<f32>(&self.device, config, lent, failed),
            SampleFormat::I32 => stream::<i32>(&self.device, config, lent, failed),
            SampleFormat::I16 => stream::<i16>(&self.device, config, lent, failed),
            other => {
                return Err((returned(&back).ok().map(Box::new), format!("the card '{}' wants {other}", self.name)));
            }
        };
        match stream.and_then(|stream| stream.play().map(|()| stream)) {
            Ok(stream) => {
                Ok(Card { stream, back, gone, name: self.name.clone(), id: self.id.clone(), rate: config.sample_rate })
            }
            Err(err) => {
                Err((returned(&back).ok().map(Box::new), format!("can't start the card '{}': {err}", self.name)))
            }
        }
    }
}

/// When the first number of this block leaves the speaker. `None` when the card doesn't say.
#[cfg(target_os = "macos")]
fn leaves(info: &OutputCallbackInfo, _now: Nanos, behind: Nanos) -> Option<Nanos> {
    // The time that CoreAudio gives already includes the block and the safety room. cpal's `playback` adds the block again.
    let at = info.timestamp().callback.as_nanos() as Nanos;
    (at > 0).then(|| at + behind)
}

#[cfg(not(target_os = "macos"))]
fn leaves(info: &OutputCallbackInfo, now: Nanos, _behind: Nanos) -> Option<Nanos> {
    // How much sound is still in the card. 0 when it doesn't say, or when it starts again after it ran out.
    let times = info.timestamp();
    let waiting = times.playback.saturating_duration_since(times.callback).as_nanos() as Nanos;
    (waiting > 0).then(|| now + waiting)
}

fn stream<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: StreamConfig,
    mut lent: Lent,
    failed: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<Stream, cpal::Error> {
    let channels = usize::from(config.channels).max(1);
    let rate = config.sample_rate;
    let mut sound = vec![SILENCE; ROOM];
    let (mut begun, mut silent) = (false, SILENT);
    #[cfg(target_os = "macos")]
    let (behind, mut sleep) = (super::mac::behind(rate), super::mac::Sleep::default());
    #[cfg(not(target_os = "macos"))]
    let behind = 0;
    // The first question to the clock can wait for something. The thread of the sound may not.
    let _ = clock::now();

    let make = move |out: &mut [T], info: &OutputCallbackInfo| {
        let now = clock::now();
        let Some(player) = lent.player.as_mut() else {
            return;
        };
        if !std::mem::replace(&mut begun, true) && cfg!(target_os = "linux") {
            clock::be_exact();
        }
        // cpal gives silence.
        if let Some(left) = silent.checked_sub(1) {
            silent = left;
            return;
        }
        #[cfg(target_os = "macos")]
        if sleep.slept() {
            player.restart_clock();
        }
        let first = leaves(info, now, behind);
        for (number, piece) in out.chunks_mut(ROOM * channels).enumerate() {
            let later = frames_to_nanos((number * ROOM) as u64, rate);
            let made = &mut sound[..piece.len() / channels];
            player.fill(made, first.map(|first| first + later), clock::now);
            protect(made);
            to_card(made, piece, channels);
        }
    };
    device.build_output_stream(config, make, failed, None)
}

/// Left and right go to the first two places. A card with one side gets the mean of both.
fn to_card<T: SizedSample + FromSample<f32>>(sound: &[Frame], out: &mut [T], channels: usize) {
    for ([left, right], places) in sound.iter().zip(out.chunks_exact_mut(channels)) {
        match places {
            [one] => *one = T::from_sample(0.5 * (left + right)),
            [first, second, ..] => {
                *first = T::from_sample(*left);
                *second = T::from_sample(*right);
            }
            [] => {}
        }
    }
}
