//! Mac sound card stream (`cpal` CoreAudio) with hot-swap recovery, clock probe, and pretend-card fallback.

use crate::mac::clock;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, OutputCallbackInfo, Stream, StreamConfig, SupportedBufferSize};
use deck_app::helpers::{
    BlockProbe, ClockProbe, OverloadLog, SleepWatch, TARGET_BLOCK_FRAMES, Timeline, choose_buffer_size,
    frames_to_nanos, median_f64, mix_to_output, silence_probe_capacity, smoke_track, speaker_time,
    steady_beats_for_track,
};
use deck_app::protect;
use deck_core::{Deck, Engine, Frame, Loaded, Press, SILENCE, Stamped, State, Status};
use deck_live::{LateEvent, Nanos, Player};
use objc2_core_audio::{
    AudioDeviceID, AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID,
    AudioObjectPropertyAddress, AudioStreamID, kAudioDevicePropertyLatency, kAudioDevicePropertySafetyOffset,
    kAudioDevicePropertyStreams, kAudioHardwareNoError, kAudioHardwarePropertyDefaultOutputDevice,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeOutput,
    kAudioObjectSystemObject, kAudioStreamPropertyLatency,
};
use std::cell::Cell;
use std::mem;
use std::ptr::{NonNull, null};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Pre-allocated scratch buffer capacity inside the audio callback (170 ms at 48 kHz).
const SCRATCH_FRAMES: usize = 8192;

/// Default rate for the pretend sound card when the Mac has no audio output device.
const PRETEND_RATE: u32 = 48_000;

/// How often the main thread checks whether the default output device changed without firing a callback.
const DEVICE_POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Warmup callbacks skipped before recording CoreAudio timestamp probe samples.
const PROBE_WARMUP: usize = 4;

/// Number of measured callbacks per block size in the CoreAudio clock probe.
const PROBE_SAMPLES: usize = 16;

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

/// Outcome of polling the sound card on the UI thread.
pub enum DevicePoll {
    Unchanged,
    Notice(String),
    /// The old stream dropped without returning `Player`; caller must create a fresh `(Remote, Player)` and reload.
    NeedsRebind(String),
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
    Real {
        stream: Stream,
        return_rx: mpsc::Receiver<Player<Engine>>,
        reconnect: Arc<AtomicBool>,
    },
    Pretend {
        stop: Arc<AtomicBool>,
        join: JoinHandle<Player<Engine>>,
    },
    /// No sound card is currently calling `Player::fill`. Never report Playing while in this state.
    Unavailable {
        pending_return_rx: Option<mpsc::Receiver<Player<Engine>>>,
        reason: String,
    },
    Stopped(Player<Engine>),
}

/// Manages the active audio stream and recovers [`Player`] cleanly on device changes or program exit.
pub struct AudioOutput {
    active: Option<ActiveStream>,
    info: CardInfo,
    last_poll: Instant,
    overloads: Arc<OverloadLog>,
    first_block_ns: Arc<AtomicU64>,
}

impl AudioOutput {
    /// Opens the Mac's default sound card, or starts a pretend card if none is available.
    /// Returns the audio manager and a plain-English status note if a fallback was needed.
    pub fn start(player: Player<Engine>) -> (Self, Option<String>) {
        Self::start_with_overloads(player, Arc::new(OverloadLog::new()))
    }

    /// Same as [`Self::start`], preserving an existing overload log across an audio rebind.
    pub fn start_with_overloads(player: Player<Engine>, overloads: Arc<OverloadLog>) -> (Self, Option<String>) {
        // Initialize timebase once before any audio callback runs.
        let _ = clock::timebase();
        let first_block_ns = Arc::new(AtomicU64::new(0));

        match open_real_stream(player, &overloads, &first_block_ns) {
            Ok((stream, info)) => {
                (Self { active: Some(stream), info, last_poll: Instant::now(), overloads, first_block_ns }, None)
            }
            Err((Some(player), _, reason)) => {
                let (stream, info) = start_pretend_stream(player, &first_block_ns);
                let note = format!(
                    "No sound card ready ({reason}). Using pretend card ({} Hz, {} frames).",
                    info.rate, info.requested_block
                );
                (Self { active: Some(stream), info, last_poll: Instant::now(), overloads, first_block_ns }, Some(note))
            }
            Err((None, pending_return_rx, reason)) => {
                let info = unavailable_card_info(PRETEND_RATE);
                let note = format!("No sound ({reason}). Retrying sound card...");
                (
                    Self {
                        active: Some(ActiveStream::Unavailable { pending_return_rx, reason }),
                        info,
                        last_poll: Instant::now(),
                        overloads,
                        first_block_ns,
                    },
                    Some(note),
                )
            }
        }
    }

    pub fn info(&self) -> &CardInfo {
        &self.info
    }

    /// Total number of `ErrorKind::Xrun` overload reports received from CoreAudio.
    pub fn mac_overloads(&self) -> u64 {
        self.overloads.count()
    }

    /// Recorded timestamps of `ErrorKind::Xrun` overload reports, for timeline diagnostics.
    pub fn overload_timestamps(&self) -> Vec<Nanos> {
        self.overloads.timestamps()
    }

    /// Timestamp of the very first audio callback, or `None` before the first callback ran.
    pub fn first_block_ns(&self) -> Option<Nanos> {
        let t = self.first_block_ns.load(Ordering::Acquire);
        (t > 0).then_some(t)
    }

    /// Shared overload log so a rebind preserves the lifetime count and timestamps.
    pub fn overloads_log(&self) -> Arc<OverloadLog> {
        Arc::clone(&self.overloads)
    }

    /// True only while a real or pretend sound card is actively calling `Player::fill`.
    pub fn is_running(&self) -> bool {
        matches!(self.active, Some(ActiveStream::Real { .. } | ActiveStream::Pretend { .. }))
    }

    /// Plain-English reason when no card is calling `Player::fill`.
    pub fn unavailable_reason(&self) -> Option<&str> {
        match &self.active {
            Some(ActiveStream::Unavailable { reason, .. }) => Some(reason.as_str()),
            _ => None,
        }
    }

    /// Checks whether the sound card was unplugged, changed, or plugged back in, and reconnects if needed.
    pub fn poll_device(&mut self) -> DevicePoll {
        // If we are waiting for an old stream to release `Player`, check immediately on every tick.
        if let Some(ActiveStream::Unavailable { pending_return_rx, reason }) = &mut self.active {
            let reason_copy = reason.clone();
            if let Some(rx) = pending_return_rx {
                match rx.try_recv() {
                    Ok(player) => return self.reconnect_with_player(player),
                    Err(mpsc::TryRecvError::Empty) => return DevicePoll::Unchanged,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        *pending_return_rx = None;
                        return DevicePoll::NeedsRebind(reason_copy);
                    }
                }
            }
            return DevicePoll::NeedsRebind(reason_copy);
        }

        let flag_triggered = match &self.active {
            Some(ActiveStream::Real { reconnect, .. }) => reconnect.swap(false, Ordering::AcqRel),
            _ => false,
        };

        let poll_due = self.last_poll.elapsed() >= DEVICE_POLL_INTERVAL;
        if !flag_triggered && !poll_due {
            return DevicePoll::Unchanged;
        }
        self.last_poll = Instant::now();

        if !flag_triggered && !self.default_device_changed() {
            return DevicePoll::Unchanged;
        }

        match self.take_player() {
            TakeResult::Recovered(player) => self.reconnect_with_player(*player),
            TakeResult::Pending(rx) => {
                let reason = "old sound card did not stop in time".to_string();
                self.info = unavailable_card_info(self.info.rate);
                self.active = Some(ActiveStream::Unavailable { pending_return_rx: Some(rx), reason: reason.clone() });
                DevicePoll::Notice(format!("No sound ({reason}). Waiting to reconnect..."))
            }
            TakeResult::Lost => {
                let reason = "sound card stopped unexpectedly".to_string();
                self.info = unavailable_card_info(self.info.rate);
                self.active = Some(ActiveStream::Unavailable { pending_return_rx: None, reason: reason.clone() });
                DevicePoll::NeedsRebind(reason)
            }
        }
    }

    /// Stops audio cleanly so the callback is never running while the program exits.
    pub fn shutdown(&mut self) {
        if let TakeResult::Recovered(player) = self.take_player() {
            self.active = Some(ActiveStream::Stopped(*player));
        }
    }

    fn reconnect_with_player(&mut self, player: Player<Engine>) -> DevicePoll {
        match open_real_stream(player, &self.overloads, &self.first_block_ns) {
            Ok((stream, info)) => {
                let msg = format!(
                    "Sound card switched to {} ({} Hz, {} frames). Track, position and cue kept.",
                    info.name, info.rate, info.requested_block
                );
                self.active = Some(stream);
                self.info = info;
                DevicePoll::Notice(msg)
            }
            Err((Some(player), _, reason)) => {
                let was_pretend = self.info.is_pretend;
                let (stream, info) = start_pretend_stream(player, &self.first_block_ns);
                self.active = Some(stream);
                self.info = info;
                if was_pretend {
                    DevicePoll::Unchanged
                } else {
                    DevicePoll::Notice(format!(
                        "Sound card disconnected ({reason}). Switched to pretend card ({} Hz, {} frames).",
                        self.info.rate, self.info.requested_block
                    ))
                }
            }
            Err((None, pending_return_rx, reason)) => {
                self.info = unavailable_card_info(self.info.rate);
                self.active = Some(ActiveStream::Unavailable { pending_return_rx, reason: reason.clone() });
                DevicePoll::Notice(format!("No sound ({reason}). Retrying sound card..."))
            }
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

    fn take_player(&mut self) -> TakeResult {
        match self.active.take() {
            Some(ActiveStream::Real { stream, return_rx, .. }) => {
                let _ = stream.pause();
                drop(stream);
                match return_rx.recv_timeout(Duration::from_millis(800)) {
                    Ok(player) => TakeResult::Recovered(Box::new(player)),
                    Err(mpsc::RecvTimeoutError::Timeout) => TakeResult::Pending(return_rx),
                    Err(mpsc::RecvTimeoutError::Disconnected) => TakeResult::Lost,
                }
            }
            Some(ActiveStream::Pretend { stop, join }) => {
                stop.store(true, Ordering::Release);
                match join.join() {
                    Ok(player) => TakeResult::Recovered(Box::new(player)),
                    Err(_) => TakeResult::Lost,
                }
            }
            Some(ActiveStream::Stopped(player)) => TakeResult::Recovered(Box::new(player)),
            Some(ActiveStream::Unavailable { pending_return_rx: Some(rx), .. }) => TakeResult::Pending(rx),
            Some(ActiveStream::Unavailable { pending_return_rx: None, .. }) | None => TakeResult::Lost,
        }
    }
}

enum TakeResult {
    Recovered(Box<Player<Engine>>),
    Pending(mpsc::Receiver<Player<Engine>>),
    Lost,
}

impl Drop for AudioOutput {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn unavailable_card_info(rate: u32) -> CardInfo {
    CardInfo {
        name: "no sound card".into(),
        uid: String::new(),
        rate,
        requested_block: TARGET_BLOCK_FRAMES,
        is_pretend: true,
        observed_block: Arc::new(AtomicU32::new(0)),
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

/// Measures `median(cpal callback - now)` and `median(cpal playback - now)` at 128 and 512 frames on the default
/// CoreAudio output device, without affecting any running deck.
pub fn probe_coreaudio_clock() -> ClockProbe {
    let _ = clock::timebase();
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        return ClockProbe {
            card_name: "no sound card".into(),
            rate: 0,
            device_latency_frames: 0,
            stream_latency_frames: 0,
            safety_offset_frames: 0,
            block_128: Some(BlockProbe::Refused { requested: 128, reason: "no default output device".into() }),
            block_512: Some(BlockProbe::Refused { requested: 512, reason: "no default output device".into() }),
        };
    };

    let card_name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "Mac output".into());
    let default_cfg = match device.default_output_config() {
        Ok(cfg) => cfg,
        Err(err) => {
            let reason = err.to_string();
            return ClockProbe {
                card_name,
                rate: 0,
                device_latency_frames: 0,
                stream_latency_frames: 0,
                safety_offset_frames: 0,
                block_128: Some(BlockProbe::Refused { requested: 128, reason: reason.clone() }),
                block_512: Some(BlockProbe::Refused { requested: 512, reason }),
            };
        }
    };

    let rate = default_cfg.sample_rate();
    let channels = default_cfg.channels();
    let (device_latency_frames, stream_latency_frames, safety_offset_frames) =
        default_output_device_id().map(query_hal_output_latency).unwrap_or((0, 0, 0));

    let block_128 = Some(probe_one_block_size(&device, rate, channels, 128));
    let block_512 = Some(probe_one_block_size(&device, rate, channels, 512));

    ClockProbe {
        card_name,
        rate,
        device_latency_frames,
        stream_latency_frames,
        safety_offset_frames,
        block_128,
        block_512,
    }
}

struct ProbeState {
    warmup_left: usize,
    count: usize,
    actual_frames: u32,
    cb_minus_now_ns: [i64; PROBE_SAMPLES],
    pb_minus_now_ns: [i64; PROBE_SAMPLES],
}

struct ProbeReturn {
    state: Option<ProbeState>,
    tx: mpsc::SyncSender<ProbeState>,
}

impl Drop for ProbeReturn {
    fn drop(&mut self) {
        if let Some(state) = self.state.take() {
            let _ = self.tx.send(state);
        }
    }
}

fn probe_one_block_size(device: &cpal::Device, rate: u32, channels: u16, requested: u32) -> BlockProbe {
    let ch = usize::from(channels);
    if rate == 0 || ch == 0 {
        return BlockProbe::Refused { requested, reason: "device reported 0 Hz or 0 channels".into() };
    }

    let config = StreamConfig { channels, sample_rate: rate, buffer_size: BufferSize::Fixed(requested) };
    let (numer, denom) = clock::timebase();
    let done = Arc::new(AtomicBool::new(false));
    let done_cb = Arc::clone(&done);
    let (tx, rx) = mpsc::sync_channel::<ProbeState>(1);

    let mut holder = ProbeReturn {
        state: Some(ProbeState {
            warmup_left: PROBE_WARMUP,
            count: 0,
            actual_frames: 0,
            cb_minus_now_ns: [0; PROBE_SAMPLES],
            pb_minus_now_ns: [0; PROBE_SAMPLES],
        }),
        tx,
    };

    let data_cb = move |out: &mut [f32], info: &OutputCallbackInfo| {
        // Sample `now` at the very start of the callback before doing any other work.
        // SAFETY: `mach_absolute_time` is lock-free and never allocates.
        let now_ns = clock::ticks_to_nanos(unsafe { mach2::mach_time::mach_absolute_time() }, numer, denom);
        out.fill(0.0);

        let Some(state) = holder.state.as_mut() else {
            return;
        };
        if state.count >= PROBE_SAMPLES {
            return;
        }
        if state.warmup_left > 0 {
            state.warmup_left -= 1;
            return;
        }
        let cb_ns = info.timestamp().callback.as_nanos().min(u128::from(u64::MAX)) as u64;
        let pb_ns = info.timestamp().playback.as_nanos().min(u128::from(u64::MAX)) as u64;
        let idx = state.count;
        state.cb_minus_now_ns[idx] =
            (i128::from(cb_ns) - i128::from(now_ns)).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
        state.pb_minus_now_ns[idx] =
            (i128::from(pb_ns) - i128::from(now_ns)).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
        state.actual_frames = (out.len() / ch) as u32;
        state.count += 1;
        if state.count >= PROBE_SAMPLES {
            done_cb.store(true, Ordering::Release);
        }
    };

    let stream = match device.build_output_stream(config, data_cb, |_| {}, None) {
        Ok(stream) => stream,
        Err(err) => return BlockProbe::Refused { requested, reason: err.to_string() },
    };

    if let Err(err) = stream.play() {
        drop(stream);
        return BlockProbe::Refused { requested, reason: err.to_string() };
    }

    let deadline = Instant::now() + Duration::from_millis(1200);
    while !done.load(Ordering::Acquire) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }

    let _ = stream.pause();
    drop(stream);

    let Ok(state) = rx.recv_timeout(Duration::from_millis(500)) else {
        return BlockProbe::Refused { requested, reason: "stream did not release probe buffer".into() };
    };
    if state.count == 0 {
        return BlockProbe::Refused { requested, reason: "no audio callbacks arrived".into() };
    }

    let mut cb_ms: Vec<f64> = state.cb_minus_now_ns[..state.count].iter().map(|&ns| ns as f64 / 1_000_000.0).collect();
    let mut pb_ms: Vec<f64> = state.pb_minus_now_ns[..state.count].iter().map(|&ns| ns as f64 / 1_000_000.0).collect();

    BlockProbe::Measured {
        requested,
        actual: state.actual_frames,
        samples: state.count,
        callback_minus_now_ms: median_f64(&mut cb_ms).unwrap_or(0.0),
        playback_minus_now_ms: median_f64(&mut pb_ms).unwrap_or(0.0),
    }
}

type OpenRealError = (Option<Player<Engine>>, Option<mpsc::Receiver<Player<Engine>>>, String);

#[allow(clippy::result_large_err, reason = "The player comes back with the error, to try again with it")]
fn open_real_stream(
    mut player: Player<Engine>,
    overloads: &Arc<OverloadLog>,
    first_block_ns: &Arc<AtomicU64>,
) -> Result<(ActiveStream, CardInfo), OpenRealError> {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        return Err((Some(player), None, "no default output device".into()));
    };

    let name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "Mac output".into());
    let uid = device.id().map(|id| id.to_string()).unwrap_or_default();
    let default_cfg = match device.default_output_config() {
        Ok(cfg) => cfg,
        Err(err) => return Err((Some(player), None, err.to_string())),
    };

    let rate = default_cfg.sample_rate();
    let channels = usize::from(default_cfg.channels());
    if rate == 0 || channels == 0 {
        return Err((Some(player), None, "device reported 0 Hz or 0 channels".into()));
    }

    let requested_block = match *default_cfg.buffer_size() {
        SupportedBufferSize::Range { min, max } => Some(choose_buffer_size(min, max)),
        SupportedBufferSize::Unknown => None,
    };

    // Query device and output stream latency directly from CoreAudio HAL.
    let (device_latency, stream_latency, _safety_offset) =
        default_output_device_id().map(query_hal_output_latency).unwrap_or((0, 0, 0));
    let hw_latency_ns = frames_to_nanos(u64::from(device_latency) + u64::from(stream_latency), rate);

    player.set_rate(rate);

    let config = StreamConfig {
        channels: default_cfg.channels(),
        sample_rate: rate,
        buffer_size: requested_block.map_or(BufferSize::Default, BufferSize::Fixed),
    };

    match build_cpal_stream(&device, config, player, hw_latency_ns, overloads, first_block_ns) {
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
        Err((Some(player), _, err)) if requested_block.is_some() => {
            // Retry with the card's default block size if a fixed size was rejected.
            let fallback =
                StreamConfig { channels: default_cfg.channels(), sample_rate: rate, buffer_size: BufferSize::Default };
            match build_cpal_stream(&device, fallback, player, hw_latency_ns, overloads, first_block_ns) {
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
                Err((player, pending_rx, err2)) => Err((player, pending_rx, format!("{err}; fallback failed: {err2}"))),
            }
        }
        Err(other) => Err(other),
    }
}

#[allow(clippy::result_large_err, reason = "The player comes back with the error, to try again with it")]
fn build_cpal_stream(
    device: &cpal::Device,
    config: StreamConfig,
    player: Player<Engine>,
    hw_latency_ns: u64,
    overloads: &Arc<OverloadLog>,
    first_block_ns: &Arc<AtomicU64>,
) -> Result<(ActiveStream, Arc<AtomicU32>), OpenRealError> {
    let channels = usize::from(config.channels);
    let rate = config.sample_rate;
    let (numer, denom) = clock::timebase();
    let observed_block = Arc::new(AtomicU32::new(0));
    let observed_for_cb = Arc::clone(&observed_block);
    let reconnect = Arc::new(AtomicBool::new(false));
    let reconnect_for_err = Arc::clone(&reconnect);
    let overloads_for_err = Arc::clone(overloads);
    let first_block_for_cb = Arc::clone(first_block_ns);

    let (return_tx, return_rx) = mpsc::sync_channel::<Player<Engine>>(1);
    let mut boxed = PlayerBox { player: Some(player), return_tx };
    let mut scratch: Vec<Frame> = vec![SILENCE; SCRATCH_FRAMES];
    let mut sleep = SleepWatch::default();

    let data_cb = move |out: &mut [f32], info: &OutputCallbackInfo| {
        let Some(player) = boxed.player.as_mut() else {
            out.fill(0.0);
            return;
        };
        // SAFETY: both only read a counter. They never wait and never reserve memory.
        let (goes_on, stands_still) =
            unsafe { (mach2::mach_time::mach_continuous_time(), mach2::mach_time::mach_absolute_time()) };
        let now_ns = clock::ticks_to_nanos(stands_still, numer, denom);
        if first_block_for_cb.load(Ordering::Relaxed) == 0 {
            let _ = first_block_for_cb.compare_exchange(0, now_ns, Ordering::Release, Ordering::Relaxed);
        }
        if sleep.slept(clock::ticks_to_nanos(goes_on, numer, denom), now_ns) {
            player.restart_clock();
        }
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

    let err_cb = move |err: cpal::Error| match err.kind() {
        ErrorKind::Xrun => {
            // SAFETY: `mach_absolute_time` is lock-free and never allocates.
            let now = clock::ticks_to_nanos(unsafe { mach2::mach_time::mach_absolute_time() }, numer, denom);
            overloads_for_err.record(now);
        }
        ErrorKind::DeviceChanged | ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated => {
            reconnect_for_err.store(true, Ordering::Release);
        }
        _ => {}
    };

    let stream = match device.build_output_stream(config, data_cb, err_cb, None) {
        Ok(stream) => stream,
        Err(err) => {
            return match return_rx.recv_timeout(Duration::from_millis(800)) {
                Ok(player) => Err((Some(player), None, err.to_string())),
                Err(mpsc::RecvTimeoutError::Timeout) => Err((None, Some(return_rx), err.to_string())),
                Err(mpsc::RecvTimeoutError::Disconnected) => Err((None, None, err.to_string())),
            };
        }
    };

    if let Err(err) = stream.play() {
        drop(stream);
        return match return_rx.recv_timeout(Duration::from_millis(800)) {
            Ok(player) => Err((Some(player), None, err.to_string())),
            Err(mpsc::RecvTimeoutError::Timeout) => Err((None, Some(return_rx), err.to_string())),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err((None, None, err.to_string())),
        };
    }

    Ok((ActiveStream::Real { stream, return_rx, reconnect }, observed_block))
}

fn start_pretend_stream(mut player: Player<Engine>, first_block_ns: &Arc<AtomicU64>) -> (ActiveStream, CardInfo) {
    let rate = PRETEND_RATE;
    let block = TARGET_BLOCK_FRAMES;
    player.set_rate(rate);

    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let observed_block = Arc::new(AtomicU32::new(block));
    let observed_bg = Arc::clone(&observed_block);
    let first_block_bg = Arc::clone(first_block_ns);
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
                if first_block_bg.load(Ordering::Relaxed) == 0 {
                    let _ = first_block_bg.compare_exchange(0, fill_now, Ordering::Release, Ordering::Relaxed);
                }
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

/// One callback sample recorded by `--probe-silence` with no engine running.
#[derive(Clone, Copy, Default)]
struct SilenceSample {
    start: Nanos,
    end: Nanos,
    cb_ns: Nanos,
    frames: u32,
}

struct SilenceState {
    samples: Vec<SilenceSample>,
    count: usize,
    dropped: u64,
}

struct SilenceReturn {
    state: Option<SilenceState>,
    tx: mpsc::SyncSender<SilenceState>,
}

impl Drop for SilenceReturn {
    fn drop(&mut self) {
        if let Some(state) = self.state.take() {
            let _ = self.tx.send(state);
        }
    }
}

/// Dummy deck used only offline after `--probe-silence` stops, to apply the exact same hole counter.
struct SilentDeck(u64);

impl Deck for SilentDeck {
    fn press(&mut self, _press: Stamped) -> Result<(), Stamped> {
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.0 = self.0.saturating_add(out.len() as u64);
    }

    fn status(&self) -> Status {
        Status { frame: self.0, state: State::Playing, position: self.0 as f64, ..Status::default() }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        None
    }

    fn set_rate(&mut self, _rate: u32) {}
}

/// Runs a bare CoreAudio callback that only writes silence (no engine, no window) for `secs` seconds,
/// then counts late blocks offline with the same `deck-live` rules.
pub fn run_silence_probe(secs: f64, skip_clock_probe: bool, origin: Nanos) -> Result<String, String> {
    let _ = clock::timebase();
    let mut timeline = Timeline::new(origin);

    if !skip_clock_probe {
        timeline.mark(clock::now_nanos(), "clock probe started");
        let _ = probe_coreaudio_clock();
        timeline.mark(clock::now_nanos(), "clock probe done");
    }

    let host = cpal::default_host();
    let device = host.default_output_device().ok_or_else(|| "no default output device".to_string())?;
    let name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "Mac output".into());
    let default_cfg = device.default_output_config().map_err(|e| e.to_string())?;
    let rate = default_cfg.sample_rate();
    let channels = usize::from(default_cfg.channels());
    if rate == 0 || channels == 0 {
        return Err("device reported 0 Hz or 0 channels".into());
    }
    let requested = match *default_cfg.buffer_size() {
        SupportedBufferSize::Range { min, max } => Some(choose_buffer_size(min, max)),
        SupportedBufferSize::Unknown => None,
    };
    let (device_latency, stream_latency, _) =
        default_output_device_id().map(query_hal_output_latency).unwrap_or((0, 0, 0));
    let hw_latency_ns = frames_to_nanos(u64::from(device_latency) + u64::from(stream_latency), rate);

    let config = StreamConfig {
        channels: default_cfg.channels(),
        sample_rate: rate,
        buffer_size: requested.map_or(BufferSize::Default, BufferSize::Fixed),
    };

    let capacity = silence_probe_capacity(secs, rate, requested);
    let (tx, rx) = mpsc::sync_channel::<SilenceState>(1);
    let mut holder = SilenceReturn {
        state: Some(SilenceState { samples: vec![SilenceSample::default(); capacity], count: 0, dropped: 0 }),
        tx,
    };
    let overloads = Arc::new(OverloadLog::new());
    let overloads_err = Arc::clone(&overloads);
    let (numer, denom) = clock::timebase();

    let data_cb = move |out: &mut [f32], info: &OutputCallbackInfo| {
        // SAFETY: `mach_absolute_time` is lock-free and never allocates.
        let start = clock::ticks_to_nanos(unsafe { mach2::mach_time::mach_absolute_time() }, numer, denom);
        out.fill(0.0);
        // SAFETY: `mach_absolute_time` is lock-free and never allocates.
        let end = clock::ticks_to_nanos(unsafe { mach2::mach_time::mach_absolute_time() }, numer, denom);
        if let Some(state) = holder.state.as_mut() {
            let idx = state.count;
            if let Some(slot) = state.samples.get_mut(idx) {
                let cb_ns = info.timestamp().callback.as_nanos().min(u128::from(u64::MAX)) as u64;
                *slot = SilenceSample { start, end, cb_ns, frames: (out.len() / channels) as u32 };
                state.count = idx + 1;
            } else {
                state.dropped = state.dropped.saturating_add(1);
            }
        }
    };

    let err_cb = move |err: cpal::Error| {
        if err.kind() == ErrorKind::Xrun {
            // SAFETY: `mach_absolute_time` is lock-free and never allocates.
            let now = clock::ticks_to_nanos(unsafe { mach2::mach_time::mach_absolute_time() }, numer, denom);
            overloads_err.record(now);
        }
    };

    let stream = device.build_output_stream(config, data_cb, err_cb, None).map_err(|e| e.to_string())?;
    timeline.mark(clock::now_nanos(), "sound started (silence only)");
    stream.play().map_err(|e| e.to_string())?;

    thread::sleep(Duration::from_secs_f64(secs));

    let _ = stream.pause();
    drop(stream);
    timeline.mark(clock::now_nanos(), "sound stopped");

    let state = rx.recv_timeout(Duration::from_millis(800)).map_err(|_| "silence stream did not stop".to_string())?;
    let recorded = &state.samples[..state.count];
    if let Some(first) = recorded.first() {
        timeline.mark(first.start, "first audio block");
    }

    // Replay the recorded timestamps offline through `deck-live` to apply the exact same hole counter.
    let (mut remote, mut player) = deck_live::connect(SilentDeck(0), rate);
    let mut scratch = vec![SILENCE; SCRATCH_FRAMES];
    let mut max_gap_ms = 0.0_f64;
    let mut prev_start: Option<Nanos> = None;
    for sample in recorded {
        if let Some(prev) = prev_start {
            let gap_ms = sample.start.saturating_sub(prev) as f64 / 1_000_000.0;
            if gap_ms > max_gap_ms {
                max_gap_ms = gap_ms;
            }
        }
        prev_start = Some(sample.start);

        let n = (sample.frames as usize).min(scratch.len());
        let leaves = speaker_time(sample.cb_ns, hw_latency_ns);
        let calls = Cell::new(0u8);
        player.fill(&mut scratch[..n], leaves, || {
            let c = calls.get();
            calls.set(c + 1);
            if c == 0 { sample.start } else { sample.end }
        });
    }
    let report = remote.report(recorded.last().map_or(origin, |s| s.end));
    let mut late_events: Vec<LateEvent> = Vec::new();
    remote.take_late_events(&mut late_events);
    timeline.extend_late(&late_events);

    let block_size = recorded.first().map_or(requested.unwrap_or(0), |s| s.frames);
    let summary = format!(
        "probe=silence secs={secs:.1} skip_clock_probe={skip_clock_probe} callbacks={} late_blocks={} mac_overloads={} slowest={:.1}% max_gap={:.2} ms card={} ({} Hz, {} frames) Mac={}",
        recorded.len(),
        report.late_blocks,
        overloads.count(),
        report.slowest * 100.0,
        max_gap_ms,
        name,
        rate,
        block_size,
        clock::mac_kind(),
    );
    let mut out = format!("{summary}\n");
    if state.dropped > 0 {
        out.push_str(&format!(
            "WARNING: silence probe buffer full ({} callbacks recorded, {} dropped at the end; late blocks after that were not checked)\n",
            recorded.len(),
            state.dropped,
        ));
    }
    out.push_str(&timeline.format(&overloads.timestamps()));
    out.push('\n');
    Ok(out)
}

/// Runs our real sound engine and `deck-live` without opening any window for `secs` seconds.
pub fn run_audio_only_probe(secs: f64, skip_clock_probe: bool, origin: Nanos) -> Result<String, String> {
    let _ = clock::timebase();
    let mut timeline = Timeline::new(origin);

    if !skip_clock_probe {
        timeline.mark(clock::now_nanos(), "clock probe started");
        let _ = probe_coreaudio_clock();
        timeline.mark(clock::now_nanos(), "clock probe done");
    }

    let rate = initial_sample_rate();
    let (mut remote, player) = deck_live::connect(deck_app::make_engine(rate), rate);
    timeline.mark(clock::now_nanos(), "sound started (audio only)");
    let (mut audio, note) = AudioOutput::start(player);
    if let Some(note) = note {
        timeline.mark(clock::now_nanos(), format!("audio note: {note}"));
    }

    let (track, bf) = smoke_track(audio.info().rate);
    let beats = steady_beats_for_track(bf, &track);
    remote.press(Press::Load(Loaded { track, beats }), clock::now_nanos());
    timeline.mark(clock::now_nanos(), "track loaded");
    thread::sleep(Duration::from_millis(50));
    remote.press(Press::Play, clock::now_nanos());
    timeline.mark(clock::now_nanos(), "play pressed");

    let mut late_events = Vec::new();
    let deadline = Instant::now() + Duration::from_secs_f64(secs);
    while Instant::now() < deadline {
        let _ = remote.report(clock::now_nanos());
        remote.take_late_events(&mut late_events);
        thread::sleep(Duration::from_millis(16));
    }

    let report = remote.report(clock::now_nanos());
    remote.take_late_events(&mut late_events);
    let first_block = audio.first_block_ns();
    let overloads = audio.mac_overloads();
    let overload_times = audio.overload_timestamps();
    let info = audio.info().clone();
    audio.shutdown();
    timeline.mark(clock::now_nanos(), "sound stopped");

    if let Some(t) = first_block {
        timeline.mark(t, "first audio block");
    }
    timeline.extend_late(&late_events);

    let summary = format!(
        "probe=audio-only secs={secs:.1} skip_clock_probe={skip_clock_probe} late_blocks={} mac_overloads={} slowest={:.1}% state={:?} card={} ({} Hz, {} frames) Mac={}",
        report.late_blocks,
        overloads,
        report.slowest * 100.0,
        report.heard.state,
        info.name,
        info.rate,
        info.block_size(),
        clock::mac_kind(),
    );
    Ok(format!("{summary}\n{}\n", timeline.format(&overload_times)))
}
