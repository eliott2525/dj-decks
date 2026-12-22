//! Mac sound card stream (`cpal` CoreAudio) with hot-swap recovery and a pretend-card fallback.

use crate::mac::clock;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, OutputCallbackInfo, Stream, StreamConfig, SupportedBufferSize};
use deck_app::helpers::{TARGET_BLOCK_FRAMES, choose_buffer_size, frames_to_nanos, mix_to_output, speaker_time};
use deck_app::protect;
use deck_core::{Engine, Frame, SILENCE};
use deck_live::Player;
use objc2_core_audio::{
    AudioDeviceID, AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID,
    AudioObjectPropertyAddress, AudioStreamID, kAudioDevicePropertyLatency, kAudioDevicePropertySafetyOffset,
    kAudioDevicePropertyStreams, kAudioHardwareNoError, kAudioHardwarePropertyDefaultOutputDevice,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeOutput,
    kAudioObjectSystemObject, kAudioStreamPropertyLatency,
};
use std::mem;
use std::ptr::{NonNull, null};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Pre-allocated scratch buffer capacity inside the audio callback (170 ms at 48 kHz).
const SCRATCH_FRAMES: usize = 8192;

/// Default rate for the pretend sound card when the Mac has no audio output device.
const PRETEND_RATE: u32 = 48_000;

/// How often the main thread checks whether the default output device changed without firing a callback.
const DEVICE_POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Summary of the currently running sound output, shown in the window and diagnostics.
#[derive(Debug, Clone)]
pub struct CardInfo {
    pub name: String,
    pub uid: String,
    pub rate: u32,
    pub requested_block: u32,
    pub is_pretend: bool,
    pub observed_block: Arc<AtomicU32>,
}

impl CardInfo {
    /// Returns the actual block size seen by the callback, or the requested one before the first callback runs.
    pub fn block_size(&self) -> u32 {
        let seen = self.observed_block.load(Ordering::Relaxed);
        if seen > 0 { seen } else { self.requested_block }
    }
}

/// Owns the [`Player`] inside a `cpal` render callback and sends it back when the stream is dropped.
struct PlayerBox {
    player: Option<Player<Engine>>,
    return_tx: mpsc::SyncSender<Player<Engine>>,
}

impl Drop for PlayerBox {
    fn drop(&mut self) {
        if let Some(player) = self.player.take() {
            let _ = self.return_tx.send(player);
        }
    }
}

#[allow(clippy::large_enum_variant, reason = "There is only ever one, and it moves only when the card changes")]
enum ActiveStream {
    Real { stream: Stream, return_rx: mpsc::Receiver<Player<Engine>>, reconnect: Arc<AtomicBool> },
    Pretend { stop: Arc<AtomicBool>, join: JoinHandle<Player<Engine>> },
    Stopped(Player<Engine>),
}

/// Manages the active audio stream and recovers [`Player`] cleanly on device changes or program exit.
pub struct AudioOutput {
    active: Option<ActiveStream>,
    info: CardInfo,
    last_poll: Instant,
}

impl AudioOutput {
    /// Opens the Mac's default sound card, or starts a pretend card if none is available.
    /// Returns the audio manager and a plain-English status note if a fallback was needed.
    pub fn start(player: Player<Engine>) -> (Self, Option<String>) {
        // Initialize timebase once before any audio callback runs.
        let _ = clock::timebase();

        match open_real_stream(player) {
            Ok((stream, info)) => (Self { active: Some(stream), info, last_poll: Instant::now() }, None),
            Err((player, reason)) => {
                let (stream, info) = start_pretend_stream(player);
                let note = format!(
                    "No sound card ready ({reason}). Using pretend card ({} Hz, {} frames).",
                    info.rate, info.requested_block
                );
                (Self { active: Some(stream), info, last_poll: Instant::now() }, Some(note))
            }
        }
    }

    pub fn info(&self) -> &CardInfo {
        &self.info
    }

    /// Checks whether the sound card was unplugged, changed, or plugged back in, and reconnects if needed.
    /// Returns a plain-English notice when the card switched.
    pub fn poll_device(&mut self) -> Option<String> {
        let flag_triggered = match &self.active {
            Some(ActiveStream::Real { reconnect, .. }) => reconnect.swap(false, Ordering::AcqRel),
            _ => false,
        };

        let poll_due = self.last_poll.elapsed() >= DEVICE_POLL_INTERVAL;
        if !flag_triggered && !poll_due {
            return None;
        }
        self.last_poll = Instant::now();

        if !flag_triggered && !self.default_device_changed() {
            return None;
        }

        let Some(player) = self.take_player() else {
            return Some("Sound card stopped and could not be restarted.".into());
        };

        match open_real_stream(player) {
            Ok((stream, info)) => {
                let msg = format!(
                    "Sound card switched to {} ({} Hz, {} frames). Track, position and cue kept.",
                    info.name, info.rate, info.requested_block
                );
                self.active = Some(stream);
                self.info = info;
                Some(msg)
            }
            Err((player, reason)) => {
                let was_pretend = self.info.is_pretend;
                let (stream, info) = start_pretend_stream(player);
                self.active = Some(stream);
                self.info = info;
                if was_pretend {
                    None
                } else {
                    Some(format!(
                        "Sound card disconnected ({reason}). Switched to pretend card ({} Hz, {} frames).",
                        self.info.rate, self.info.requested_block
                    ))
                }
            }
        }
    }

    /// Stops audio cleanly so the callback is never running while the program exits.
    pub fn shutdown(&mut self) {
        if let Some(player) = self.take_player() {
            self.active = Some(ActiveStream::Stopped(player));
        }
    }

    fn default_device_changed(&self) -> bool {
        let host = cpal::default_host();
        let Some(device) = host.default_output_device() else {
            return !self.info.is_pretend;
        };
        if self.info.is_pretend {
            return true;
        }
        let uid = device.id().map(|id| id.to_string()).unwrap_or_default();
        if !uid.is_empty() && uid != self.info.uid {
            return true;
        }
        if let Ok(cfg) = device.default_output_config()
            && cfg.sample_rate() != self.info.rate
        {
            return true;
        }
        false
    }

    fn take_player(&mut self) -> Option<Player<Engine>> {
        match self.active.take()? {
            ActiveStream::Real { stream, return_rx, .. } => {
                let _ = stream.pause();
                drop(stream);
                return_rx.recv_timeout(Duration::from_millis(600)).ok()
            }
            ActiveStream::Pretend { stop, join } => {
                stop.store(true, Ordering::Release);
                join.join().ok()
            }
            ActiveStream::Stopped(player) => Some(player),
        }
    }
}

impl Drop for AudioOutput {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Probes the default output device rate before connecting the deck, falling back to 48 kHz.
pub fn initial_sample_rate() -> u32 {
    cpal::default_host()
        .default_output_device()
        .and_then(|d| d.default_output_config().ok())
        .map(|cfg| cfg.sample_rate())
        .filter(|&r| r > 0)
        .unwrap_or(PRETEND_RATE)
}

#[allow(clippy::result_large_err, reason = "The player comes back with the error, to try again with it")]
fn open_real_stream(mut player: Player<Engine>) -> Result<(ActiveStream, CardInfo), (Player<Engine>, String)> {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        return Err((player, "no default output device".into()));
    };

    let name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "Mac output".into());
    let uid = device.id().map(|id| id.to_string()).unwrap_or_default();
    let default_cfg = match device.default_output_config() {
        Ok(cfg) => cfg,
        Err(err) => return Err((player, err.to_string())),
    };

    let rate = default_cfg.sample_rate();
    let channels = usize::from(default_cfg.channels());
    if rate == 0 || channels == 0 {
        return Err((player, "device reported 0 Hz or 0 channels".into()));
    }

    let requested_block = match *default_cfg.buffer_size() {
        SupportedBufferSize::Range { min, max } => Some(choose_buffer_size(min, max)),
        SupportedBufferSize::Unknown => None,
    };

    // Query device and output stream latency directly from CoreAudio HAL.
    // cpal 0.18.2's `playback` calls AudioUnitGetProperty with HAL selectors (which fails and falls back to 0)
    // and adds `device_buffer_frames` on top of `inTimeStamp->mHostTime` (which already includes the buffer and
    // safety offset on CoreAudio AUHAL). We instead use `info.timestamp().callback` (`mHostTime`) plus the true
    // HAL device + stream latencies.
    let (device_latency, stream_latency, _safety_offset) =
        default_output_device_id().map(query_hal_output_latency).unwrap_or((0, 0, 0));
    let hw_latency_ns = frames_to_nanos(u64::from(device_latency) + u64::from(stream_latency), rate);

    player.set_rate(rate);

    let config = StreamConfig {
        channels: default_cfg.channels(),
        sample_rate: rate,
        buffer_size: requested_block.map_or(BufferSize::Default, BufferSize::Fixed),
    };

    match build_cpal_stream(&device, config, player, hw_latency_ns) {
        Ok((stream, observed_block)) => {
            let info = CardInfo {
                name,
                uid,
                rate,
                requested_block: requested_block.unwrap_or(TARGET_BLOCK_FRAMES),
                is_pretend: false,
                observed_block,
            };
            Ok((stream, info))
        }
        Err((player, err)) if requested_block.is_some() => {
            // Retry with the card's default block size if a fixed size was rejected.
            let fallback =
                StreamConfig { channels: default_cfg.channels(), sample_rate: rate, buffer_size: BufferSize::Default };
            match build_cpal_stream(&device, fallback, player, hw_latency_ns) {
                Ok((stream, observed_block)) => {
                    let info = CardInfo {
                        name,
                        uid,
                        rate,
                        requested_block: TARGET_BLOCK_FRAMES,
                        is_pretend: false,
                        observed_block,
                    };
                    Ok((stream, info))
                }
                Err((player, err2)) => Err((player, format!("{err}; fallback failed: {err2}"))),
            }
        }
        Err((player, err)) => Err((player, err)),
    }
}

#[allow(clippy::result_large_err, reason = "The player comes back with the error, to try again with it")]
fn build_cpal_stream(
    device: &cpal::Device,
    config: StreamConfig,
    player: Player<Engine>,
    hw_latency_ns: u64,
) -> Result<(ActiveStream, Arc<AtomicU32>), (Player<Engine>, String)> {
    let channels = usize::from(config.channels);
    let rate = config.sample_rate;
    let (numer, denom) = clock::timebase();
    let observed_block = Arc::new(AtomicU32::new(0));
    let observed_for_cb = Arc::clone(&observed_block);
    let reconnect = Arc::new(AtomicBool::new(false));
    let reconnect_for_err = Arc::clone(&reconnect);

    let (return_tx, return_rx) = mpsc::sync_channel::<Player<Engine>>(1);
    let mut boxed = PlayerBox { player: Some(player), return_tx };
    let mut scratch: Vec<Frame> = vec![SILENCE; SCRATCH_FRAMES];

    let data_cb = move |out: &mut [f32], info: &OutputCallbackInfo| {
        let Some(player) = boxed.player.as_mut() else {
            out.fill(0.0);
            return;
        };
        let total_frames = out.len() / channels;
        observed_for_cb.store(total_frames as u32, Ordering::Relaxed);

        let cb_ns = info.timestamp().callback.as_nanos().min(u128::from(u64::MAX)) as u64;
        let first_leaves = speaker_time(cb_ns, hw_latency_ns);

        let mut done = 0usize;
        while done < total_frames {
            let chunk = (total_frames - done).min(scratch.len());
            let chunk_leaves = first_leaves.map(|t| t.saturating_add(frames_to_nanos(done as u64, rate)));
            player.fill(&mut scratch[..chunk], chunk_leaves, || {
                // SAFETY: `mach_absolute_time` is lock-free and never allocates.
                let ticks = unsafe { mach2::mach_time::mach_absolute_time() };
                clock::ticks_to_nanos(ticks, numer, denom)
            });
            protect(&mut scratch[..chunk]);
            let dst = &mut out[done * channels..(done + chunk) * channels];
            mix_to_output(&scratch[..chunk], dst, channels);
            done += chunk;
        }
    };

    let err_cb = move |err: cpal::Error| {
        if matches!(err.kind(), ErrorKind::DeviceChanged | ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated)
        {
            reconnect_for_err.store(true, Ordering::Release);
        }
    };

    let stream = match device.build_output_stream(config, data_cb, err_cb, None) {
        Ok(stream) => stream,
        Err(err) => {
            let recovered = return_rx.recv_timeout(Duration::from_millis(500));
            return match recovered {
                Ok(player) => Err((player, err.to_string())),
                Err(_) => Err((recover_fallback_player(rate), err.to_string())),
            };
        }
    };

    if let Err(err) = stream.play() {
        drop(stream);
        let player =
            return_rx.recv_timeout(Duration::from_millis(500)).unwrap_or_else(|_| recover_fallback_player(rate));
        return Err((player, err.to_string()));
    }

    Ok((ActiveStream::Real { stream, return_rx, reconnect }, observed_block))
}

/// Only reachable if CoreAudio leaked a failed stream callback; never happens in normal operation.
fn recover_fallback_player(rate: u32) -> Player<Engine> {
    let (_remote, player) = deck_live::connect(Engine::new(rate), rate);
    player
}

fn start_pretend_stream(mut player: Player<Engine>) -> (ActiveStream, CardInfo) {
    let rate = PRETEND_RATE;
    let block = TARGET_BLOCK_FRAMES;
    player.set_rate(rate);

    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let observed_block = Arc::new(AtomicU32::new(block));
    let observed_bg = Arc::clone(&observed_block);
    let block_ns = frames_to_nanos(u64::from(block), rate);

    let join = thread::Builder::new()
        .name("deck-pretend-card".into())
        .spawn(move || {
            let mut scratch = vec![SILENCE; block as usize];
            let mut next_ns = clock::now_nanos();
            while !stop_bg.load(Ordering::Acquire) {
                let now = clock::now_nanos();
                if next_ns > now {
                    thread::sleep(Duration::from_nanos(next_ns - now));
                }
                let fill_now = clock::now_nanos();
                observed_bg.store(block, Ordering::Relaxed);
                player.fill(&mut scratch, Some(fill_now.saturating_add(block_ns)), clock::now_nanos);
                protect(&mut scratch);
                next_ns = next_ns.saturating_add(block_ns);
                // Avoid trying to catch up forever if the thread paused for a long time.
                let after = clock::now_nanos();
                if after > next_ns.saturating_add(block_ns * 4) {
                    next_ns = after;
                }
            }
            player
        })
        .expect("failed to start pretend sound card thread");

    let info = CardInfo {
        name: "pretend card (no sound card)".into(),
        uid: String::new(),
        rate,
        requested_block: block,
        is_pretend: true,
        observed_block,
    };
    (ActiveStream::Pretend { stop, join }, info)
}

fn default_output_device_id() -> Option<AudioDeviceID> {
    let address = AudioObjectPropertyAddress {
        mSelector: kAudioHardwarePropertyDefaultOutputDevice,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut device_id: AudioDeviceID = 0;
    let mut size = mem::size_of::<AudioDeviceID>() as u32;
    // SAFETY: `address`, `size`, and `device_id` are valid pointers of the documented sizes.
    let status = unsafe {
        AudioObjectGetPropertyData(
            kAudioObjectSystemObject as AudioObjectID,
            NonNull::from(&address),
            0,
            null(),
            NonNull::from(&mut size),
            NonNull::from(&mut device_id).cast(),
        )
    };
    (status == kAudioHardwareNoError && device_id != 0).then_some(device_id)
}

/// Queries `(device_latency, stream_latency, safety_offset)` in frames directly from CoreAudio HAL.
fn query_hal_output_latency(device_id: AudioDeviceID) -> (u32, u32, u32) {
    let device_latency = get_u32_property(device_id, kAudioDevicePropertyLatency, kAudioObjectPropertyScopeOutput);
    let safety_offset = get_u32_property(device_id, kAudioDevicePropertySafetyOffset, kAudioObjectPropertyScopeOutput);
    let stream_latency = first_output_stream_id(device_id)
        .map(|stream_id| get_u32_property(stream_id, kAudioStreamPropertyLatency, kAudioObjectPropertyScopeGlobal))
        .unwrap_or(0);
    (device_latency, stream_latency, safety_offset)
}

fn get_u32_property(object_id: AudioObjectID, selector: u32, scope: u32) -> u32 {
    let address =
        AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: kAudioObjectPropertyElementMain };
    let mut value: u32 = 0;
    let mut size = mem::size_of::<u32>() as u32;
    // SAFETY: `address`, `size`, and `value` are valid pointers matching the `u32` property type.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object_id,
            NonNull::from(&address),
            0,
            null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    if status == kAudioHardwareNoError { value } else { 0 }
}

fn first_output_stream_id(device_id: AudioDeviceID) -> Option<AudioStreamID> {
    let address = AudioObjectPropertyAddress {
        mSelector: kAudioDevicePropertyStreams,
        mScope: kAudioObjectPropertyScopeOutput,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut size: u32 = 0;
    // SAFETY: querying property size with valid pointers.
    let status = unsafe {
        AudioObjectGetPropertyDataSize(device_id, NonNull::from(&address), 0, null(), NonNull::from(&mut size))
    };
    if status != kAudioHardwareNoError {
        return None;
    }
    let count = size as usize / mem::size_of::<AudioStreamID>();
    if count == 0 {
        return None;
    }
    let mut streams = vec![0 as AudioStreamID; count];
    // SAFETY: `streams` has room for `size` bytes of `AudioStreamID`.
    let status = unsafe {
        AudioObjectGetPropertyData(
            device_id,
            NonNull::from(&address),
            0,
            null(),
            NonNull::from(&mut size),
            NonNull::new(streams.as_mut_ptr())?.cast(),
        )
    };
    if status == kAudioHardwareNoError { streams.first().copied() } else { None }
}
