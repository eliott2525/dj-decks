//! A real sound card, through ALSA. Everything about cpal is in this file.

use crate::os;
use crate::play::{CARD_EXACT_MS, STOPPED};
use crate::sound::Live;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, Device, ErrorKind, FromSample, OutputCallbackInfo, SampleFormat, SizedSample, Stream, StreamConfig,
    SupportedStreamConfigRange,
};
use deck_core::{Frame, SILENCE};
use deck_live::Nanos;
use rtrb::{Consumer, RingBuffer};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::Duration;

/// The biggest block that the deck makes at once. A card that asks for more gets it in pieces.
const ROOM: usize = 8192;
/// The card starts to play when these are in its memory. They are silent, because their times aren't right yet.
const SILENT: u32 = 2;
/// Kinds of numbers that a card can take, the best one first.
const FORMATS: [SampleFormat; 3] = [SampleFormat::F32, SampleFormat::I32, SampleFormat::I16];

/// The first errors of the card are kept with their words, at most this many. All are counted.
const MOST_WORDS: usize = 20;
/// The same kind of error is kept again only after this long.
const SAME_WORDS: Nanos = 1_000_000_000;
/// More kinds than cpal has.
const KINDS: usize = 16;

/// How many errors the card had.
#[derive(Debug, Default)]
pub struct Errors {
    pub xruns: AtomicU64,
    pub other: AtomicU64,
}

/// A card that was found, and how it will be opened.
pub struct Card {
    device: Device,
    pub name: String,
    config: StreamConfig,
    pub format: SampleFormat,
}

fn error(what: &str, err: &cpal::Error) -> String {
    format!("{what}: {err}")
}

/// Its name, and the name that ALSA uses.
fn names(device: &Device) -> (String, String) {
    let name = device.description().map(|about| about.name().to_string()).unwrap_or_else(|_| "no name".into());
    let id = device.id().map(|id| id.id().to_string()).unwrap_or_default();
    (name, id)
}

/// All cards that can play: the name that ALSA uses, and the one for people.
pub fn list() -> Result<Vec<(String, String)>, String> {
    let devices = cpal::default_host().output_devices().map_err(|err| error("can't ask for the sound cards", &err))?;
    Ok(devices
        .map(|device| {
            let (name, id) = names(&device);
            (id, name)
        })
        .collect())
}

/// Finds the card, and checks that it can play at this rate.
pub fn find(wanted: Option<&str>, rate: u32, block: u32) -> Result<Card, String> {
    let host = cpal::default_host();
    let device = match wanted {
        None => host.default_output_device().ok_or("this computer has no sound card")?,
        Some(wanted) => {
            let low = wanted.to_lowercase();
            let devices: Vec<Device> =
                host.output_devices().map_err(|err| error("can't ask for the sound cards", &err))?.collect();
            // The whole name of ALSA wins over a part of a name.
            let exact = devices.iter().position(|device| names(device).1 == wanted);
            let part = || {
                devices.iter().position(|device| {
                    let (name, id) = names(device);
                    name.to_lowercase().contains(&low) || id.to_lowercase().contains(&low)
                })
            };
            let place = exact.or_else(part);
            let device = place.and_then(|place| devices.into_iter().nth(place));
            device.ok_or_else(|| format!("no sound card has '{wanted}' in its name. 'deck-play cards' lists them"))?
        }
    };
    let (name, id) = names(&device);
    let name = if id.is_empty() || id == name { name } else { format!("{name} ({id})") };

    let ways: Vec<SupportedStreamConfigRange> = device
        .supported_output_configs()
        .map_err(|err| error(&format!("can't use the card '{name}'"), &err))?
        .filter(|way| way.contains_rate(rate))
        .collect();
    // Two sides if possible, then the fewest that hold two, and one side as the last way.
    let best = FORMATS.iter().find_map(|format| {
        let ways = ways.iter().filter(|way| way.sample_format() == *format);
        ways.map(SupportedStreamConfigRange::channels)
            .min_by_key(|channels| (*channels < 2, *channels))
            .map(|channels| (*format, channels))
    });
    let (format, channels) = best.ok_or_else(|| {
        format!(
            "the card '{name}' can't play at {rate} Hz in a way that this tool knows. Try another --rate, or the same \
             card with 'plughw:' in front, which converts the sound"
        )
    })?;
    let config = StreamConfig { channels, sample_rate: rate, buffer_size: BufferSize::Fixed(block) };
    Ok(Card { device, name, config, format })
}

/// When the card said something, and what.
pub type Said = (Nanos, String);

/// A card that plays. The sound comes back when it stops.
pub struct Playing {
    stream: Stream,
    back: Receiver<Box<Live>>,
    said: Consumer<(Nanos, cpal::Error)>,
    /// Why it doesn't play with the size of block that we asked for.
    pub refused: Option<String>,
}

/// Holds the sound inside the callback, and sends it back when the card lets go of the callback. After a panic it is
/// worth nothing any more.
struct Lent {
    live: Option<Box<Live>>,
    back: SyncSender<Box<Live>>,
}

impl Drop for Lent {
    fn drop(&mut self) {
        if let Some(live) = self.live.take() {
            if std::thread::panicking() {
                live.stop();
            } else {
                let _ = self.back.send(live);
            }
        }
    }
}

/// The block before: when the card asked for it, when it left the speaker, and how long it lasts.
#[derive(Debug, Clone, Copy)]
struct Before {
    asked: Nanos,
    left: Nanos,
    lasts: Nanos,
}

impl Before {
    /// How long the card had nothing to play until this block. It must have asked too late, and also the sound must leave
    /// too late: some cards ask late and then for several blocks at once, and some give a wrong time now and then.
    fn hole(self, asked: Nanos, leaves: Nanos) -> Nanos {
        let after = |now: Nanos, before: Nanos| now.saturating_sub(before + self.lasts);
        let hole = after(asked, self.asked).min(after(leaves, self.left));
        if hole as f64 > CARD_EXACT_MS * 1e6 { hole } else { 0 }
    }
}

impl Card {
    pub fn channels(&self) -> u16 {
        self.config.channels
    }

    /// Starts to play. Second time around with the block size that the card likes best, when it refuses ours.
    pub fn play(&self, live: Live, start: Nanos, errors: &Arc<Errors>) -> Result<Playing, String> {
        let (live, first) = match self.open(Box::new(live), self.config, start, errors) {
            Ok(playing) => return Ok(playing),
            Err((Some(live), err)) => (live, err),
            Err((None, err)) => return Err(err),
        };
        let own = StreamConfig { buffer_size: BufferSize::Default, ..self.config };
        match self.open(live, own, start, errors) {
            Ok(playing) => Ok(Playing { refused: Some(first), ..playing }),
            Err(_) => Err(first),
        }
    }

    fn open(
        &self,
        live: Box<Live>,
        config: StreamConfig,
        start: Nanos,
        errors: &Arc<Errors>,
    ) -> Result<Playing, (Option<Box<Live>>, String)> {
        let (back, returned) = sync_channel(1);
        let lent = Lent { live: Some(live), back };
        let (mut words, said) = RingBuffer::new(MOST_WORDS);
        let errors = Arc::clone(errors);
        let mut last: [Option<(ErrorKind, Nanos)>; KINDS] = [None; KINDS];
        // This runs on the thread of the sound too, so it only counts, and puts the error where there is room already.
        let failed = move |err: cpal::Error| {
            let (kind, now) = (err.kind(), os::now());
            let count = if kind == ErrorKind::Xrun { &errors.xruns } else { &errors.other };
            count.fetch_add(1, Ordering::Relaxed);
            // A broken card can say the same a million times a second, or two things in turn.
            let place = last.iter_mut().find(|place| place.is_none_or(|(before, _)| before == kind));
            if let Some(place) = place.filter(|place| place.is_none_or(|(_, at)| now.saturating_sub(at) >= SAME_WORDS))
            {
                *place = Some((kind, now));
                let _ = words.push((now.saturating_sub(start), err));
            }
        };
        let stream = match self.format {
            SampleFormat::F32 => stream::<f32>(&self.device, config, lent, start, failed),
            SampleFormat::I32 => stream::<i32>(&self.device, config, lent, start, failed),
            _ => stream::<i16>(&self.device, config, lent, start, failed),
        };
        let started = stream.and_then(|stream| stream.play().map(|()| stream));
        match started {
            Ok(stream) => Ok(Playing { stream, back: returned, said, refused: None }),
            Err(err) => {
                let live = returned.recv_timeout(Duration::from_secs(1)).ok();
                Err((live, error(&format!("can't start the card '{}'", self.name), &err)))
            }
        }
    }
}

impl Playing {
    /// Stops the card and gives the sound back, with what the card said meanwhile.
    pub fn finish(mut self) -> Result<(Live, Vec<Said>), String> {
        // Waits for the thread of the card.
        drop(self.stream);
        let back = self.back.recv_timeout(Duration::from_secs(5));
        let live = back.map_err(|err| match err {
            RecvTimeoutError::Disconnected => STOPPED,
            RecvTimeoutError::Timeout => "the sound card doesn't let go",
        })?;
        let said = std::iter::from_fn(|| self.said.pop().ok()).map(|(at, err)| (at, err.to_string())).collect();
        Ok((*live, said))
    }
}

fn stream<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: StreamConfig,
    mut lent: Lent,
    start: Nanos,
    failed: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<Stream, cpal::Error> {
    let channels = usize::from(config.channels).max(1);
    let rate = config.sample_rate;
    let mut sound = vec![SILENCE; ROOM];
    let mut calls = 0;
    let mut before: Option<Before> = None;

    let make = move |out: &mut [T], info: &OutputCallbackInfo| {
        let now = os::now();
        let Some(live) = lent.live.as_mut() else {
            return;
        };
        if calls == 0 {
            live.begin();
        }
        calls += 1;
        // cpal gives silence, so there is nothing to do while the card fills up, and after the end.
        if calls <= SILENT || live.is_done() {
            return;
        }

        // How much sound is still in the card. 0 when it doesn't say, or when it starts again after an xrun.
        let times = info.timestamp();
        let waiting = times.playback.saturating_duration_since(times.callback).as_nanos() as Nanos;
        let leaves = (waiting > 0).then(|| now.saturating_add(waiting));
        // The card has room for two blocks and asks as soon as one is empty. So one whole block should be left.
        let frames = out.len() / channels;
        let whole = crate::sound::frames_to_nanos(frames as u64, rate);
        let late = (waiting > 0).then(|| whole.saturating_sub(waiting));
        let this = Before { asked: now, left: leaves.unwrap_or(now), lasts: whole };
        if let Some(before) = before.replace(this) {
            let hole = u128::from(before.hole(this.asked, this.left)) * u128::from(rate) / 1_000_000_000;
            live.hole(hole as u64);
        }

        for (number, piece) in out.chunks_mut(ROOM * channels).enumerate() {
            let before = crate::sound::frames_to_nanos((number * ROOM) as u64, rate);
            let made = &mut sound[..piece.len() / channels];
            let late = late.filter(|_| number == 0);
            live.block(made, now.saturating_sub(start), leaves.map(|leaves| leaves + before), late);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::Script;
    use crate::sound::{Signs, deck};

    #[test]
    fn a_hole_is_late_on_both_clocks() {
        const MS: Nanos = 1_000_000;
        let before = Before { asked: 1000 * MS, left: 1005 * MS, lasts: 5 * MS };
        let hole = |asked: Nanos, leaves: Nanos| before.hole(asked * MS, leaves * MS) / MS;
        assert_eq!(hole(1005, 1010), 0);
        assert_eq!(hole(3505, 3510), 2500);
        // After an xrun, the card doesn't say when the sound leaves.
        assert_eq!(hole(3505, 3505), 2495);
        // It asked late, but had enough. It gave a wrong time. It was a little late.
        assert_eq!((hole(1200, 1010), hole(1005, 4000), hole(1100, 1105)), (0, 0, 0));
    }

    #[test]
    fn a_panic_ends_the_run_and_gives_nothing_back() {
        let lend = |signs: &Arc<Signs>| {
            let (_, player, _) = deck(48_000);
            let script = Arc::new(Script::without_end("x"));
            let live = Live::new(player, script, Arc::clone(signs), 48_000, 1, None, 0);
            let (back, returned) = sync_channel(1);
            (Lent { live: Some(Box::new(live)), back }, returned)
        };
        let signs = Arc::new(Signs::default());
        let (lent, returned) = lend(&signs);
        drop(lent);
        assert!(returned.recv().is_ok() && !signs.done.load(Ordering::Relaxed));
        let (lent, returned) = lend(&signs);
        let thread = std::thread::spawn(move || {
            let _lent = lent;
            panic!("on purpose");
        });
        assert!(thread.join().is_err());
        assert!(returned.recv().is_err() && signs.done.load(Ordering::Relaxed));
    }
}
