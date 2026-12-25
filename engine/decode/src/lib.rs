//! Turns a music file into a [`Track`] in memory, on its own thread.
//!
//! MP3, AAC (in `.m4a` or alone), ALAC, FLAC, WAV and AIFF. The content decides, and never the extension.
#![forbid(unsafe_code)]

mod aac;
mod convert;
mod mp4;
mod tags;
mod wave;

use deck_core::{CHUNK, Frame, MAX_FRAMES, SILENCE, Track, TrackWriter};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{ErrorKind, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, mpsc};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::well_known::{
    CODEC_ID_AAC, CODEC_ID_AC3, CODEC_ID_ADPCM_G722, CODEC_ID_ADPCM_G726, CODEC_ID_ADPCM_G726LE, CODEC_ID_ADPCM_IMA_QT,
    CODEC_ID_ADPCM_IMA_WAV, CODEC_ID_ADPCM_MS, CODEC_ID_DCA, CODEC_ID_EAC3, CODEC_ID_MP1, CODEC_ID_MP2, CODEC_ID_MP3,
    CODEC_ID_OPUS, CODEC_ID_PCM_ALAW, CODEC_ID_PCM_F32BE, CODEC_ID_PCM_F32LE, CODEC_ID_PCM_F64BE, CODEC_ID_PCM_F64LE,
    CODEC_ID_PCM_MULAW, CODEC_ID_PCM_S8, CODEC_ID_PCM_S16BE, CODEC_ID_PCM_S16LE, CODEC_ID_PCM_S24BE,
    CODEC_ID_PCM_S24LE, CODEC_ID_PCM_S32BE, CODEC_ID_PCM_S32LE, CODEC_ID_PCM_U8, CODEC_ID_VORBIS, CODEC_ID_WMA,
};
use symphonia::core::codecs::audio::{AudioCodecId, AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::well_known::{FORMAT_ID_AIFF, FORMAT_ID_FLAC, FORMAT_ID_ISOMP4, FORMAT_ID_WAVE};
use symphonia::core::formats::{FormatId, FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::packet::Packet;
use symphonia::core::units::TimeBase;

/// What [`open_from`] reads: bytes that can be read from any place. A `File` is one.
pub use symphonia::core::io::MediaSource;

/// The endings of the files that [`open`] can read, in small letters. It never looks at them itself: they are for whoever
/// makes a list of the music in a folder. `.fla` is a FLAC, as on page 13 of the manual of the CDJ-3000.
pub const MUSIC: [&str; 10] = ["mp3", "m4a", "mp4", "aac", "flac", "fla", "wav", "wave", "aif", "aiff"];

/// Maximum frames filled for one damaged packet when its duration is missing or wild.
const MAX_DAMAGED_PACKET_FRAMES: u64 = 65_536;
/// Maximum timestamp gap we trust as damaged frames between two packets (~10 seconds at 96 kHz).
const MAX_TRUSTED_GAP_FRAMES: u64 = 960_000;
/// Default silence length if a damaged packet has no duration and no previous packet decoded.
const FALLBACK_PACKET_FRAMES: u64 = 1152;
/// More channels than any music has. Symphonia 0.6.1 calculates the length of a frame in 16 bits, so with more than 16,383
/// it reads the sound with a wrong one. It also reserves memory for each channel: 300 MB with 65,535.
const MOST_CHANNELS: usize = 255;
/// Fixed-size block of silence used when pushing damaged frames to [`TrackWriter`].
const SILENCE_BLOCK: [Frame; 1024] = [SILENCE; 1024];

/// A file being decoded. Dropping it doesn't stop the work: the work stops when nobody holds the track any more.
#[derive(Debug)]
pub struct Decoding {
    /// Ready to play from the start. The rest arrives while it plays.
    pub track: Arc<Track>,
    done: Arc<(Mutex<Option<Outcome>>, Condvar)>,
}

/// How a whole file went.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Outcome {
    /// Frames that were damaged in the file and are silent in the track. What follows them is still at its right place.
    pub damaged: u64,
    /// The file stopped before its own end, or was longer than a track can be. What was read is in the track.
    pub cut: bool,
}

/// Why a file can't be played at all. The text is for the owner, in plain English.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The file can't be opened or read. Holds what the computer said.
    Unreadable(String),
    /// This isn't music, or it is a kind of music file we don't read. Holds the kind, when we know it.
    Unknown(Option<String>),
    /// It is a music file, but there is no sound in it.
    Empty,
}

/// Opens a file and starts decoding it on another thread. Returns as soon as the first [`deck_core::CHUNK`] frames can
/// be played, or the whole track if it is shorter.
///
/// - The track's rate is the rate of the decoded sound, even if the file's header says otherwise.
/// - Mono goes to both sides. With more than two channels, front left and front right are kept.
/// - Numbers are what the file holds: 16 and 24-bit files are divided by 2^15 and 2^23, without any other change.
/// - The silence that an MP3 or AAC encoder added at the start and at the end is removed, when the file says how much.
/// - A damaged piece becomes silence of the same length, so every beat after it stays in place.
/// - In an MP3, a damaged frame header loses one packet (1,152 frames, 24 ms at 48 kHz) and shifts later audio by that
///   packet; beats prepared with this decoder shift by the same amount.
/// - MP4 edit lists with multiple cuts are ignored and the full audio stream is played.
/// - Tags after the sound of an MP3 or a plain AAC file are never played, also when a picture in them looks like sound.
pub fn open(path: &Path) -> Result<Decoding, Problem> {
    open_from(File::open(path).map_err(|err| Problem::Unreadable(err.to_string()))?)
}

/// Does the same as [`open`], with the bytes of a file that come from somewhere else. It must say how many there are.
pub fn open_from(file: impl MediaSource + 'static) -> Result<Decoding, Problem> {
    let done = Arc::new((Mutex::new(None), Condvar::new()));
    let done_bg = done.clone();
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<Arc<Track>, Problem>>(1);

    std::thread::Builder::new()
        .name("deck-decode".into())
        .spawn(move || {
            let mut ready_tx = Some(ready_tx);
            let mut outcome = Outcome::default();
            let result = catch_unwind(AssertUnwindSafe(|| {
                decode_file(file, &mut ready_tx, &done_bg, &mut outcome);
            }));

            if result.is_err() {
                if let Some(tx) = ready_tx.take() {
                    let _ = tx.send(Err(Problem::Unknown(None)));
                } else {
                    outcome.cut = true;
                    finish_outcome(&done_bg, outcome);
                }
            }
        })
        .map_err(|err| Problem::Unreadable(err.to_string()))?;

    match ready_rx.recv() {
        Ok(Ok(track)) => Ok(Decoding { track, done }),
        Ok(Err(problem)) => Err(problem),
        Err(_) => Err(Problem::Unknown(None)),
    }
}

/// What [`open`] plays of a file, for a program that reads the packed sound without decoding it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edges {
    /// The number of the sound track in the file, as Symphonia counts.
    pub track: u32,
    /// The sound lies before this byte of the file. After it are only tags.
    pub end: u64,
    /// This many frames of silence are left out at the start.
    pub delay: u64,
    /// At most this many frames come after them, when an M4A says so.
    pub frames: Option<u64>,
    /// Otherwise, this many frames are left out at the end.
    pub padding: u64,
}

/// Looks at the start and the end of a file, without decoding anything. So it can also say something about a file that
/// [`open`] refuses.
pub fn edges(path: &Path) -> Result<Edges, Problem> {
    // Symphonia can panic on bad data.
    catch_unwind(AssertUnwindSafe(|| find_edges(path))).unwrap_or(Err(Problem::Unknown(None)))
}

fn find_edges(path: &Path) -> Result<Edges, Problem> {
    let unreadable = |err: std::io::Error| Problem::Unreadable(err.to_string());
    let mut file = File::open(path).map_err(unreadable)?;
    let head = sniff_header(&mut file)?;
    let edits = mp4::sniff_mp4_edits(&mut file);
    if head.get(4..8) == Some(b"ftyp") && edits.is_none() {
        return Err(incomplete());
    }
    let end = tags::sound_end(&mut file).map_err(unreadable)?;
    let stream = MediaSourceStream::new(source(file).map_err(unreadable)?, Default::default());
    let (options, tags) = (FormatOptions::default(), MetadataOptions::default());
    let mut format =
        symphonia::default::get_probe().probe(&Hint::new(), stream, options, tags).map_err(|err| match err {
            Error::IoError(err) if err.kind() != ErrorKind::UnexpectedEof => unreadable(err),
            _ => Problem::Unknown(identify_container(&head)),
        })?;
    // The track that `open` plays. When it can't play any, the first one still says how it is packed.
    let playable = select_audio_track(format.as_ref()).ok().map(|found| found.track_id);
    let audio = |track: &&symphonia::core::formats::Track| track.track_type() == Some(TrackType::Audio);
    let first = format.default_track(TrackType::Audio).or_else(|| format.tracks().iter().find(audio));
    let track = format.tracks().iter().find(|track| Some(track.id) == playable).or(first).ok_or(Problem::Empty)?;
    let Some(CodecParameters::Audio(params)) = &track.codec_params else { return Err(Problem::Empty) };
    let (id, codec) = (track.id, params.codec);
    let trim = if format.format_info().format == FORMAT_ID_ISOMP4 {
        let rate = params.sample_rate.unwrap_or(0);
        let frames = track.num_frames.or_else(|| dur_to_frames(track.duration?.get(), track.time_base, rate));
        let fragmented = edits.as_ref().is_some_and(|edits| edits.fragmented);
        let frames = frames.filter(|&n| n > 0 && !fragmented);
        let itunsmpb = mp4::parse_itunsmpb(format.metadata());
        mp4_trim(itunsmpb, edits.as_ref(), id, codec, rate, frames).unwrap_or_default()
    } else if is_mpeg_audio(codec) {
        let [delay, padding] = [track.delay, track.padding].map(|n| u64::from(n.unwrap_or(0)));
        mp4::Mp4Trim { delay, valid_frames: None, padding }
    } else {
        mp4::Mp4Trim::default()
    };
    Ok(Edges { track: id, end, delay: trim.delay, frames: trim.valid_frames, padding: trim.padding })
}

/// The part of a file that [`open`] looks at for sound, ready for Symphonia: without the tags after it, and with a
/// length when a recorder that crashed left none in a WAV.
pub fn source(file: File) -> std::io::Result<Box<dyn MediaSource>> {
    Ok(sound_of(file)?.0)
}

/// `true` when the file is known to end before its sound does.
fn sound_of(mut file: impl MediaSource + 'static) -> std::io::Result<(Box<dyn MediaSource>, bool)> {
    let end = tags::sound_end(&mut file)?;
    if file.byte_len().is_some_and(|length| end < length) {
        return Ok((Box::new(tags::Until::new(file, end)), false));
    }
    Ok(wave::Patched::wrap(file))
}

impl Decoding {
    /// `None` while the work goes on.
    pub fn outcome(&self) -> Option<Outcome> {
        let guard = self.done.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.clone()
    }

    /// Waits for the whole file.
    pub fn wait(self) -> (Arc<Track>, Outcome) {
        let track = Arc::clone(&self.track);
        (track, self.wait_without_track())
    }

    /// Lets go of the track, and waits for the end of the work. That comes early when nobody else holds the track.
    pub fn wait_without_track(self) -> Outcome {
        let Decoding { track, done } = self;
        drop(track);
        let (lock, cvar) = &*done;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(outcome) = guard.clone() {
                return outcome;
            }
            guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::Unreadable(msg) => write!(f, "cannot read file: {msg}"),
            Problem::Unknown(Some(kind)) => write!(f, "unsupported audio format: {kind}"),
            Problem::Unknown(None) => write!(f, "not a supported audio file"),
            Problem::Empty => write!(f, "file contains no audio"),
        }
    }
}

impl std::error::Error for Problem {}

fn finish_outcome(done: &(Mutex<Option<Outcome>>, Condvar), outcome: Outcome) {
    let mut guard = done.0.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(outcome);
        done.1.notify_all();
    }
}

fn decode_file(
    mut file: impl MediaSource + 'static,
    ready_tx: &mut Option<mpsc::SyncSender<Result<Arc<Track>, Problem>>>,
    done: &(Mutex<Option<Outcome>>, Condvar),
    outcome: &mut Outcome,
) {
    let header_sniff = sniff_header(&mut file);
    if let Err(problem) = header_sniff {
        send_err(ready_tx, problem);
        return;
    }
    let head = header_sniff.unwrap_or_default();

    // Read ISO/MP4 edit lists before probing because Symphonia 0.6.1 does not apply or expose `elst`.
    let mp4_edits = mp4::sniff_mp4_edits(&mut file);
    let file_len = file.byte_len();
    let cut_mp4 = head.get(4..8) == Some(b"ftyp") && mp4_edits.is_none();

    let (source, ends_early) = match sound_of(file) {
        Ok(found) => found,
        Err(err) => {
            send_err(ready_tx, Problem::Unreadable(err.to_string()));
            return;
        }
    };
    let mss = MediaSourceStream::new(source, Default::default());
    let mut format = match symphonia::default::get_probe().probe(
        &Hint::new(),
        mss,
        FormatOptions::default(),
        MetadataOptions::default(),
    ) {
        Ok(format) => format,
        Err(Error::IoError(err)) if err.kind() != ErrorKind::UnexpectedEof => {
            send_err(ready_tx, Problem::Unreadable(err.to_string()));
            return;
        }
        Err(_) => {
            let problem = if cut_mp4 { incomplete() } else { Problem::Unknown(identify_container(&head)) };
            send_err(ready_tx, problem);
            return;
        }
    };

    let format_id = format.format_info().format;
    let selected = match select_audio_track(format.as_ref()) {
        Ok(selected) => selected,
        Err(problem) => {
            send_err(ready_tx, if cut_mp4 { incomplete() } else { problem });
            return;
        }
    };

    let itunsmpb = if format_id == FORMAT_ID_ISOMP4 { mp4::parse_itunsmpb(format.metadata()) } else { None };

    let mut decoder = selected.decoder;
    let track_id = selected.track_id;
    let codec_id = selected.codec_id;
    let time_base = selected.time_base;
    let start_ts = selected.start_ts;
    let container_rate = selected.header_rate;
    let declared_frames = selected.declared_frames;
    let declared_duration = selected.declared_duration;
    let mp3_delay = selected.mp3_delay;
    let mp3_padding = selected.mp3_padding;
    let exact_declared = selected.exact_declared;
    // Only FLAC embeds per-frame sample numbers that allow detecting packets skipped by the demuxer.
    let trusted_gap_pts = format_id == FORMAT_ID_FLAC;

    let mut state = StreamState {
        track: None,
        writer: None,
        rate: 0,
        trim: Trimmer::default(),
        pcm: Vec::new(),
        written: 0,
        raw_pos: 0,
        last_pkt_frames: None,
        pending_damaged: 0,
        pending_has_damage: false,
        saw_any_packet: false,
        has_exact_end: exact_declared,
        expected_end: declared_frames,
    };

    let mut sent_ready = false;
    let mut abandoned = false;

    loop {
        if sent_ready && state.writer.as_ref().is_some_and(|w| !w.wanted()) {
            abandoned = true;
            break;
        }

        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(Error::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(Error::IoError(err)) if err.kind() == ErrorKind::UnexpectedEof => {
                // Streaming/piped WAV files (and zero-sized WAVs patched to u32::MAX) have no known data
                // length, so UnexpectedEof is their normal end of stream.
                let is_streaming_wav = format_id == FORMAT_ID_WAVE && declared_frames.is_none();
                if state.writer.is_some() && !is_streaming_wav {
                    outcome.cut = true;
                }
                break;
            }
            Err(_) => {
                if state.writer.is_some() {
                    outcome.cut = true;
                }
                break;
            }
        };

        if packet.track_id != track_id {
            continue;
        }

        // Decode and copy samples inside catch_unwind so a Symphonia panic on bad data is contained.
        state.pcm.clear();
        let decode_result = catch_unwind(AssertUnwindSafe(|| {
            decoder.decode(&packet).map(|buf| {
                let rate = buf.spec().rate();
                let frames = buf.frames() as u64;
                let has_audio = frames > 0 && convert::append_stereo(&buf, &mut state.pcm);
                (rate, frames, has_audio)
            })
        }));
        let (pkt_rate, decoded_frames, has_audio) = match decode_result {
            Ok(Ok(info)) => info,
            Ok(Err(Error::DecodeError(_) | Error::IoError(_))) => {
                let est = estimate_packet_frames(&packet, codec_id, time_base, state.rate, state.last_pkt_frames);
                state.pending_damaged = state.pending_damaged.saturating_add(est).min(MAX_TRUSTED_GAP_FRAMES);
                state.pending_has_damage = true;
                continue;
            }
            Ok(Err(Error::ResetRequired)) => {
                decoder.reset();
                continue;
            }
            Ok(Err(_)) | Err(_) => {
                if state.writer.is_some() {
                    outcome.cut = true;
                }
                break;
            }
        };

        if pkt_rate == 0 {
            continue;
        }

        // Catch implicit HE-AAC in MP4: container runs at 2x the core AAC-LC rate and stts says 2048 frames/packet.
        if codec_id == CODEC_ID_AAC
            && !state.saw_any_packet
            && container_rate == Some(pkt_rate.saturating_mul(2))
            && decoded_frames == 1024
            && packet.dur.get() == 2048
        {
            send_err(ready_tx, Problem::Unknown(Some("HE-AAC".into())));
            return;
        }

        if state.rate == 0 {
            state.rate = pkt_rate;
            if trusted_gap_pts {
                state.raw_pos = ts_to_frames(start_ts, time_base, pkt_rate).unwrap_or(0);
            }

            let is_fragmented_mp4 = format_id == FORMAT_ID_ISOMP4 && mp4_edits.as_ref().is_some_and(|e| e.fragmented);

            let stts_frames = if format_id == FORMAT_ID_ISOMP4 && !is_fragmented_mp4 {
                declared_frames
                    .or_else(|| declared_duration.and_then(|dur| dur_to_frames(dur, time_base, pkt_rate)))
                    .filter(|&n| n > 0)
            } else {
                None
            };

            let mp4_trim = if format_id == FORMAT_ID_ISOMP4 {
                mp4_trim(itunsmpb, mp4_edits.as_ref(), track_id, codec_id, pkt_rate, stts_frames)
            } else {
                None
            };

            if let Some(trim) = mp4_trim {
                state.trim = Trimmer::new(trim.delay, trim.valid_frames, trim.padding);
                if trim.valid_frames.is_some() {
                    state.expected_end = trim.valid_frames;
                }
            } else if is_mpeg_audio(codec_id) && (mp3_delay.is_some() || mp3_padding.is_some()) {
                // Trim MP3 delay and padding ourselves so stale or estimated counts never cut real audio.
                state.trim = Trimmer::new(u64::from(mp3_delay.unwrap_or(0)), None, u64::from(mp3_padding.unwrap_or(0)));
            }

            let expected = if is_fragmented_mp4 {
                None
            } else {
                compute_expected_len(declared_frames, mp4_trim, format_id).filter(|&n| n > 0)
            };
            // A head can promise 13 hours before 5 seconds of sound. Sound that isn't packed can't be longer than its file.
            let holds = file_len.zip(selected.frame_bytes).map_or(u64::MAX, |(length, frame)| length / frame);
            let expected = expected.map(|n| n.min(holds));
            let (writer, track) = Track::new(pkt_rate, expected.map(|n| n.min(MAX_FRAMES)));
            state.writer = Some(writer);
            state.track = Some(track);
        } else if pkt_rate != state.rate {
            let est = mp4::scale_rounded(decoded_frames, state.rate, pkt_rate).min(MAX_DAMAGED_PACKET_FRAMES);
            state.pending_damaged = state.pending_damaged.saturating_add(est).min(MAX_TRUSTED_GAP_FRAMES);
            state.pending_has_damage = true;
            continue;
        }

        // Convert packet timestamp to raw frame position when container timestamps can report skipped packets.
        let pkt_pts = if trusted_gap_pts { ts_to_frames(packet.pts.get(), time_base, state.rate) } else { None };

        // Reconcile any pending damaged packets or timestamp gaps (including missing frames at the start).
        if state.pending_has_damage || pkt_pts.is_some() {
            let gap = if let Some(pts) = pkt_pts {
                if pts > state.raw_pos {
                    let delta = pts - state.raw_pos;
                    if delta <= MAX_TRUSTED_GAP_FRAMES {
                        delta
                    } else if state.pending_has_damage {
                        state.pending_damaged
                    } else {
                        0
                    }
                } else if state.pending_has_damage {
                    state.pending_damaged
                } else {
                    0
                }
            } else {
                state.pending_damaged
            };

            state.pending_damaged = 0;
            state.pending_has_damage = false;

            if gap > 0 {
                if !push_silence(&mut state, gap, outcome) {
                    outcome.cut = true;
                    break;
                }
                state.raw_pos = state.raw_pos.saturating_add(gap);
            }
        }

        state.saw_any_packet = true;

        if has_audio {
            state.last_pkt_frames = Some(decoded_frames);
            let keep_going = push_frames(&mut state, outcome);
            state.raw_pos = state.raw_pos.saturating_add(decoded_frames);
            if !keep_going {
                break;
            }
        }

        if !sent_ready
            && state.track.as_ref().is_some_and(|t| t.decoded() >= CHUNK as u64)
            && let Some(tx) = ready_tx.take()
        {
            // Move the Track handle out so only outside callers and TrackWriter hold references.
            sent_ready = true;
            if let Some(track) = state.track.take()
                && tx.send(Ok(track)).is_err()
            {
                abandoned = true;
                break;
            }
        }

        if state.trim.finished() {
            break;
        }
    }

    if !abandoned {
        // Flush trailing damaged frames if the file ended right after a damaged packet.
        if state.pending_has_damage && state.pending_damaged > 0 && state.writer.is_some() && !state.trim.finished() {
            let gap = state.pending_damaged;
            if !push_silence(&mut state, gap, outcome) {
                outcome.cut = true;
            }
        }

        outcome.cut |= ends_early && state.writer.is_some();

        // Check if a file with an exact declared frame count stopped early.
        if state.has_exact_end
            && !outcome.cut
            && state.writer.is_some()
            && let Some(expected) = state.expected_end
            && state.written < expected.min(MAX_FRAMES)
        {
            outcome.cut = true;
        }

        // If a stream with held-back end padding stopped early, those frames are real audio, not padding.
        if outcome.cut && !state.trim.tail.is_empty() && state.writer.is_some() {
            flush_tail(&mut state, outcome);
        }
    }

    // Drop the writer now so any partial chunk is published and `track.len()` is sealed.
    drop(state.writer.take());

    if !sent_ready {
        if state.written == 0 {
            send_err(ready_tx, Problem::Empty);
            return;
        }
        if let Some(track) = state.track.take() {
            finish_outcome(done, outcome.clone());
            if let Some(tx) = ready_tx.take() {
                let _ = tx.send(Ok(track));
            }
            return;
        }
        send_err(ready_tx, Problem::Empty);
        return;
    }

    finish_outcome(done, outcome.clone());
}

struct StreamState {
    track: Option<Arc<Track>>,
    writer: Option<TrackWriter>,
    rate: u32,
    trim: Trimmer,
    pcm: Vec<Frame>,
    written: u64,
    raw_pos: u64,
    last_pkt_frames: Option<u64>,
    pending_damaged: u64,
    pending_has_damage: bool,
    saw_any_packet: bool,
    has_exact_end: bool,
    expected_end: Option<u64>,
}

/// Drops leading encoder delay, stops at the valid length if known, or holds back trailing padding.
#[derive(Default)]
struct Trimmer {
    skip_start: u64,
    valid_left: Option<u64>,
    hold_end: usize,
    tail: VecDeque<Frame>,
}

impl Trimmer {
    fn new(delay: u64, valid_frames: Option<u64>, padding: u64) -> Self {
        let hold_end = if valid_frames.is_none() { padding as usize } else { 0 };
        Self { skip_start: delay, valid_left: valid_frames, hold_end, tail: VecDeque::with_capacity(hold_end) }
    }

    fn finished(&self) -> bool {
        self.valid_left == Some(0)
    }
}

/// Applies trimming to `state.pcm` and writes kept frames to `TrackWriter`.
/// Returns false if the track hit `MAX_FRAMES` (setting `outcome.cut = true`).
fn push_frames(state: &mut StreamState, outcome: &mut Outcome) -> bool {
    let mut slice: &[Frame] = &state.pcm;

    if state.trim.skip_start > 0 {
        let drop = (slice.len() as u64).min(state.trim.skip_start) as usize;
        state.trim.skip_start -= drop as u64;
        slice = &slice[drop..];
    }

    if let Some(left) = &mut state.trim.valid_left {
        let keep = (slice.len() as u64).min(*left) as usize;
        *left -= keep as u64;
        slice = &slice[..keep];
    }

    if slice.is_empty() {
        return true;
    }

    let Some(writer) = state.writer.as_mut() else {
        return false;
    };

    if state.trim.hold_end == 0 {
        return write_to_track(writer, slice, &mut state.written, outcome);
    }

    // Hold back `hold_end` frames when only trailing padding count (not total valid length) is known.
    let mut ready = Vec::new();
    for &frame in slice {
        state.trim.tail.push_back(frame);
        if state.trim.tail.len() > state.trim.hold_end
            && let Some(old) = state.trim.tail.pop_front()
        {
            ready.push(old);
        }
    }
    if ready.is_empty() {
        return true;
    }
    write_to_track(writer, &ready, &mut state.written, outcome)
}

/// Pushes `count` silent frames through the trimmer and records kept frames in `outcome.damaged`.
fn push_silence(state: &mut StreamState, mut count: u64, outcome: &mut Outcome) -> bool {
    if state.trim.skip_start > 0 {
        let drop = count.min(state.trim.skip_start);
        state.trim.skip_start -= drop;
        count -= drop;
    }

    if let Some(left) = &mut state.trim.valid_left {
        let keep = count.min(*left);
        *left -= keep;
        count = keep;
    }

    if count == 0 {
        return true;
    }

    let Some(writer) = state.writer.as_mut() else {
        return false;
    };

    if state.trim.hold_end > 0 {
        let mut emitted = 0u64;
        let mut buf = Vec::with_capacity(SILENCE_BLOCK.len());
        while count > 0 {
            let step = (count as usize).min(SILENCE_BLOCK.len());
            count -= step as u64;
            buf.clear();
            for _ in 0..step {
                state.trim.tail.push_back(SILENCE);
                if state.trim.tail.len() > state.trim.hold_end
                    && let Some(old) = state.trim.tail.pop_front()
                {
                    buf.push(old);
                }
            }
            if !buf.is_empty() {
                let before = state.written;
                let ok = write_to_track(writer, &buf, &mut state.written, outcome);
                emitted += state.written - before;
                if !ok {
                    outcome.damaged = outcome.damaged.saturating_add(emitted);
                    return false;
                }
            }
        }
        outcome.damaged = outcome.damaged.saturating_add(emitted);
        return true;
    }

    let mut remaining = count;
    while remaining > 0 {
        let step = (remaining as usize).min(SILENCE_BLOCK.len());
        let before = state.written;
        let ok = write_to_track(writer, &SILENCE_BLOCK[..step], &mut state.written, outcome);
        outcome.damaged = outcome.damaged.saturating_add(state.written - before);
        if !ok {
            return false;
        }
        remaining -= step as u64;
    }
    true
}

fn flush_tail(state: &mut StreamState, outcome: &mut Outcome) {
    let Some(writer) = state.writer.as_mut() else {
        return;
    };
    let tail: Vec<Frame> = state.trim.tail.drain(..).collect();
    if !tail.is_empty() {
        let _ = write_to_track(writer, &tail, &mut state.written, outcome);
    }
}

fn write_to_track(writer: &mut TrackWriter, frames: &[Frame], written: &mut u64, outcome: &mut Outcome) -> bool {
    let room = MAX_FRAMES.saturating_sub(*written);
    if room == 0 {
        outcome.cut = true;
        return false;
    }
    let take = (frames.len() as u64).min(room) as usize;
    if writer.push(&frames[..take]).is_err() {
        outcome.cut = true;
        return false;
    }
    *written += take as u64;
    if take < frames.len() {
        outcome.cut = true;
        return false;
    }
    true
}

fn send_err(ready_tx: &mut Option<mpsc::SyncSender<Result<Arc<Track>, Problem>>>, problem: Problem) {
    if let Some(tx) = ready_tx.take() {
        let _ = tx.send(Err(problem));
    }
}

struct SelectedTrack {
    track_id: u32,
    codec_id: AudioCodecId,
    time_base: Option<TimeBase>,
    start_ts: i64,
    header_rate: Option<u32>,
    declared_frames: Option<u64>,
    declared_duration: Option<u64>,
    mp3_delay: Option<u32>,
    mp3_padding: Option<u32>,
    exact_declared: bool,
    /// How many bytes each frame has in the file, when the sound isn't packed.
    frame_bytes: Option<u64>,
    decoder: Box<dyn AudioDecoder>,
}

fn select_audio_track(format: &dyn FormatReader) -> Result<SelectedTrack, Problem> {
    let format_id = format.format_info().format;
    let mut audio_tracks: Vec<&symphonia::core::formats::Track> = Vec::new();

    if let Some(default) = format.default_track(TrackType::Audio) {
        audio_tracks.push(default);
    }
    for track in format.tracks() {
        if track.track_type() == Some(TrackType::Audio) && !audio_tracks.iter().any(|t| t.id == track.id) {
            audio_tracks.push(track);
        }
    }

    if audio_tracks.is_empty() {
        let has_other = format.tracks().iter().any(|t| t.track_type().is_some());
        if has_other {
            return Err(Problem::Unknown(Some("video without audio".into())));
        }
        return Err(Problem::Empty);
    }

    let mut first_problem: Option<Problem> = None;

    for track in audio_tracks {
        let Some(CodecParameters::Audio(params)) = &track.codec_params else {
            continue;
        };

        if aac::is_he_aac(params) {
            first_problem.get_or_insert_with(|| Problem::Unknown(Some("HE-AAC".into())));
            continue;
        }

        let channels = params.channels.as_ref().map_or(0, |channels| channels.count());
        if channels > MOST_CHANNELS {
            first_problem.get_or_insert_with(|| Problem::Unknown(Some(format!("sound with {channels} channels"))));
            continue;
        }

        // Disable Symphonia's built-in gapless trimming for MPEG audio because MpaReader trims against
        // rough bitrate estimates (without Xing) and stale Info counts. We trim LAME delay/padding ourselves.
        let dec_opts = AudioDecoderOptions::default().gapless(!is_mpeg_audio(params.codec));

        match symphonia::default::get_codecs().make_audio_decoder(params, &dec_opts) {
            Ok(decoder) => {
                // MP3 without Xing and ADTS only estimate num_frames from bitrate. ISO/MP4 reports truncated
                // media via UnexpectedEof, so an inflated stts table is not treated as a cut.
                let exact_declared = match format_id {
                    FORMAT_ID_WAVE | FORMAT_ID_AIFF | FORMAT_ID_FLAC => track.num_frames.is_some(),
                    FORMAT_ID_ISOMP4 => false,
                    _ => track.delay.is_some() && track.num_frames.is_some(),
                };
                return Ok(SelectedTrack {
                    track_id: track.id,
                    codec_id: params.codec,
                    time_base: track.time_base,
                    start_ts: track.start_ts.get(),
                    header_rate: params.sample_rate,
                    declared_frames: track.num_frames,
                    declared_duration: track.duration.map(|d| d.get()),
                    mp3_delay: track.delay,
                    mp3_padding: track.padding,
                    exact_declared,
                    frame_bytes: frame_bytes(params),
                    decoder,
                });
            }
            Err(_) => {
                let kind = unsupported_codec_name(params);
                first_problem.get_or_insert(Problem::Unknown(kind));
            }
        }
    }

    Err(first_problem.unwrap_or(Problem::Unknown(None)))
}

fn frame_bytes(params: &AudioCodecParameters) -> Option<u64> {
    let sample = match params.codec {
        CODEC_ID_PCM_S8 | CODEC_ID_PCM_U8 | CODEC_ID_PCM_ALAW | CODEC_ID_PCM_MULAW => 1,
        CODEC_ID_PCM_S16LE | CODEC_ID_PCM_S16BE => 2,
        CODEC_ID_PCM_S24LE | CODEC_ID_PCM_S24BE => 3,
        CODEC_ID_PCM_S32LE | CODEC_ID_PCM_S32BE | CODEC_ID_PCM_F32LE | CODEC_ID_PCM_F32BE => 4,
        CODEC_ID_PCM_F64LE | CODEC_ID_PCM_F64BE => 8,
        _ => return None,
    };
    Some(sample * params.channels.as_ref()?.count() as u64).filter(|bytes| *bytes > 0)
}

fn unsupported_codec_name(params: &AudioCodecParameters) -> Option<String> {
    if params.codec == CODEC_ID_AAC {
        return Some(aac::unsupported_reason(params));
    }
    let name = match params.codec {
        CODEC_ID_OPUS => "Opus",
        CODEC_ID_VORBIS => "Vorbis",
        CODEC_ID_AC3 => "AC-3",
        CODEC_ID_EAC3 => "E-AC-3",
        CODEC_ID_DCA => "DTS",
        CODEC_ID_MP1 => "MP1",
        CODEC_ID_MP2 => "MP2",
        CODEC_ID_WMA => "WMA",
        CODEC_ID_ADPCM_G722
        | CODEC_ID_ADPCM_G726
        | CODEC_ID_ADPCM_G726LE
        | CODEC_ID_ADPCM_MS
        | CODEC_ID_ADPCM_IMA_WAV
        | CODEC_ID_ADPCM_IMA_QT => "ADPCM",
        _ => return None,
    };
    Some(name.into())
}

/// The silence that an M4A says to leave out. `stts_frames` is the length of its sound, unless it comes in fragments.
fn mp4_trim(
    itunsmpb: Option<mp4::Mp4Trim>,
    edits: Option<&mp4::Mp4Edits>,
    track_id: u32,
    codec_id: AudioCodecId,
    rate: u32,
    stts_frames: Option<u64>,
) -> Option<mp4::Mp4Trim> {
    let is_aac = codec_id == CODEC_ID_AAC;
    itunsmpb.or_else(|| edits?.trim_for(track_id, rate, is_aac, stts_frames)).or_else(|| {
        let valid = stts_frames.filter(|_| is_aac)?;
        Some(mp4::Mp4Trim { delay: 0, valid_frames: Some(valid), padding: 0 })
    })
}

fn compute_expected_len(declared: Option<u64>, mp4_trim: Option<mp4::Mp4Trim>, format_id: FormatId) -> Option<u64> {
    if format_id == FORMAT_ID_ISOMP4
        && let Some(trim) = mp4_trim
    {
        if let Some(valid) = trim.valid_frames {
            return Some(valid);
        }
        return declared.map(|n| n.saturating_sub(trim.delay).saturating_sub(trim.padding));
    }
    declared
}

fn is_mpeg_audio(codec_id: AudioCodecId) -> bool {
    matches!(codec_id, CODEC_ID_MP1 | CODEC_ID_MP2 | CODEC_ID_MP3)
}

/// Parses an MPEG audio 4-byte frame header into `(samples_per_frame, sample_rate)`.
fn mpeg_packet_timing(data: &[u8]) -> Option<(u64, u32)> {
    let word = u32::from_be_bytes(data.get(..4)?.try_into().ok()?);
    if (word & 0xFFE0_0000) != 0xFFE0_0000 {
        return None;
    }
    let version = (word >> 19) & 0x3;
    let layer = (word >> 17) & 0x3;
    let sr_idx = ((word >> 10) & 0x3) as usize;
    let rates: [u32; 3] = match version {
        0 => [11_025, 12_000, 8_000],
        2 => [22_050, 24_000, 16_000],
        3 => [44_100, 48_000, 32_000],
        _ => return None,
    };
    let rate = *rates.get(sr_idx)?;
    let samples = match layer {
        1 => {
            if version == 3 {
                1152
            } else {
                576
            }
        }
        2 => 1152,
        3 => 384,
        _ => return None,
    };
    Some((samples, rate))
}

fn estimate_packet_frames(
    packet: &Packet,
    codec_id: AudioCodecId,
    time_base: Option<TimeBase>,
    rate: u32,
    last_frames: Option<u64>,
) -> u64 {
    if is_mpeg_audio(codec_id)
        && rate > 0
        && let Some((pkt_samples, pkt_rate)) = mpeg_packet_timing(&packet.data)
    {
        return mp4::scale_rounded(pkt_samples, rate, pkt_rate).min(MAX_DAMAGED_PACKET_FRAMES);
    }

    // Symphonia's PacketBuilder::trimmed_dur leaves packet.dur untrimmed on MP3; subtract trim fields ourselves.
    let raw_dur = packet.dur.get().saturating_sub(packet.trim_start.get()).saturating_sub(packet.trim_end.get());
    let frames = if raw_dur > 0 {
        dur_to_frames(raw_dur, time_base, rate).unwrap_or(raw_dur)
    } else {
        last_frames.unwrap_or(FALLBACK_PACKET_FRAMES)
    };
    frames.min(MAX_DAMAGED_PACKET_FRAMES)
}

fn dur_to_frames(ticks: u64, time_base: Option<TimeBase>, rate: u32) -> Option<u64> {
    if rate == 0 {
        return Some(ticks);
    }
    let Some(tb) = time_base else {
        return Some(ticks);
    };
    if tb.numer.get() == 1 && tb.denom.get() == rate {
        return Some(ticks);
    }
    let num = u128::from(ticks) * u128::from(tb.numer.get()) * u128::from(rate);
    let den = u128::from(tb.denom.get());
    u64::try_from((num + den / 2) / den).ok()
}

fn ts_to_frames(ts: i64, time_base: Option<TimeBase>, rate: u32) -> Option<u64> {
    if ts < 0 {
        return Some(0);
    }
    dur_to_frames(ts as u64, time_base, rate)
}

fn sniff_header(file: &mut impl MediaSource) -> Result<[u8; 32], Problem> {
    let mut head = [0u8; 32];
    let n = file.read(&mut head).map_err(|err| Problem::Unreadable(err.to_string()))?;
    file.seek(SeekFrom::Start(0)).map_err(|err| Problem::Unreadable(err.to_string()))?;
    if n == 0 {
        return Err(Problem::Unknown(None));
    }
    Ok(head)
}

/// An M4A keeps the list of its pieces in one place, often at the end. Without it, nothing can be played.
fn incomplete() -> Problem {
    Problem::Unreadable("the file isn't complete, maybe a download that stopped".into())
}

fn identify_container(head: &[u8; 32]) -> Option<String> {
    if head.starts_with(b"RF64") && head.get(8..12) == Some(b"WAVE") {
        return Some("RF64 (WAV over 4 GB)".into());
    }
    if head.starts_with(b"OggS") {
        return Some("Ogg".into());
    }
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some("Matroska".into());
    }
    if head.starts_with(b"caff") {
        return Some("CAF".into());
    }
    if head.starts_with(b"wvs\0") || head.starts_with(b"wvpk") {
        return Some("WavPack".into());
    }
    if head.starts_with(b"MAC ") {
        return Some("Monkey's Audio".into());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn stops_early_when_caller_drops_before_first_chunk_is_ready() {
        // Build a 12-chunk mono 8-bit WAV so the decoder would have plenty of work left after chunk 1.
        let data = vec![128u8; 12 * CHUNK];
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);

        let path = std::env::temp_dir().join(format!("deck-decode-drop-early-{}.wav", std::process::id()));
        std::fs::write(&path, &wav).expect("write wav");
        let file = File::open(&path).expect("open wav");
        let _ = std::fs::remove_file(&path);

        let done = Arc::new((Mutex::new(None), Condvar::new()));
        let (tx, rx) = mpsc::sync_channel::<Result<Arc<Track>, Problem>>(1);
        // Drop the receiver before the first frame is even decoded.
        drop(rx);

        let t0 = Instant::now();
        let mut ready_tx = Some(tx);
        let mut outcome = Outcome::default();
        decode_file(file, &mut ready_tx, &done, &mut outcome);
        assert!(t0.elapsed() < Duration::from_millis(500));
        assert!(ready_tx.is_none(), "decoder attempted handoff and noticed caller was gone");
        assert!(done.0.lock().unwrap().is_some());
    }
}
