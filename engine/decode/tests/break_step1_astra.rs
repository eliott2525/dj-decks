use deck_core::{Frame, SILENCE, Track};
use deck_decode::{Outcome, open};
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const MP3: &[u8] = include_bytes!("made/clicks.mp3");
const FLAC: &[u8] = include_bytes!("made/clicks.flac");
const M4A: &[u8] = include_bytes!("made/clicks.m4a");

fn start(bytes: &[u8]) -> deck_decode::Decoding {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("deck-file-{}-{id}.bin", std::process::id()));
    fs::write(&path, bytes).unwrap();
    let result = open(&path);
    fs::remove_file(path).unwrap();
    result.unwrap()
}

fn decode(bytes: &[u8]) -> (Arc<Track>, Outcome) {
    start(bytes).wait()
}

fn peak(track: &Track, side: usize) -> usize {
    let mut frames = vec![SILENCE; track.decoded() as usize];
    assert_eq!(track.read(0, &mut frames), 0);
    frames.iter().enumerate().max_by(|(_, a), (_, b)| a[side].abs().total_cmp(&b[side].abs())).unwrap().0
}

/// Known limit: when an MP3 frame header is damaged, the decoder loses that one
/// packet (1152 frames, 24 ms at 48 kHz) and later audio shifts earlier by
/// exactly one packet, with no further drift. Beats prepared with this decoder
/// shift by the same amount.
#[test]
fn broken_mp3_header_does_not_move_the_next_beat() {
    let mut file = MP3.to_vec();
    // ID3 takes 44 bytes. Each 256 kb/s packet lasts 24 ms at 48 kHz.
    file[44 + 7 * 768] = 0;
    let (track, outcome) = decode(&file);
    // The click before the damaged header stays at its exact frame.
    assert_eq!(peak(&track, 0), 2400, "{track:?} {outcome:?}");
    // The click after the damaged header shifts earlier by exactly one packet (1152 frames).
    assert_eq!(peak(&track, 1), 9600 - 1152, "{track:?} {outcome:?}");
    assert!(outcome.cut, "losing a packet leaves fewer packets than Info announced");
}

/// open must keep the actual sound. No gapless tag authorizes trimming
/// the tail of a variable-rate MP3 based on the rate of its first packets.
#[test]
fn changing_bit_rate_without_xing_keeps_the_last_click() {
    let mut file = Vec::new();
    // MPEG-1 Layer III stereo silence. No reservoir, no coded coefficients.
    for (header, bytes) in [(0xd4, 768), (0x54, 192)] {
        for _ in 0..20 {
            let at = file.len();
            file.extend([0xff, 0xfb, header, 0]);
            file.resize(at + bytes, 0);
        }
    }
    // With the same silence in reverse packet order the estimate is too long.
    // Both files contain the very same music after the silence.
    let mut control = file.clone();
    control.rotate_left(20 * 768);
    control.extend(&MP3[44 + 768..]);
    let (reference, _) = decode(&control);
    assert_eq!(reference.len(), Some(52 * 1152));
    assert_eq!(peak(&reference, 1), 40 * 1152 + 1105 + 9600);

    // Skip ID3 and Info, keeping all 12 audio packets and their 1105-frame delay.
    file.extend(&MP3[44 + 768..]);
    let (track, outcome) = decode(&file);
    assert_eq!(track.len(), Some(52 * 1152), "{outcome:?}");
    assert_eq!(peak(&track, 1), 40 * 1152 + 1105 + 9600);
    assert_eq!(outcome, Outcome::default());
}

/// open removes only encoder padding. A trailing ID3v1 tag is not audio.
#[test]
fn id3_after_the_last_packet_keeps_both_clicks() {
    let mut file = MP3.to_vec();
    file.extend(b"TAG");
    file.extend([b' '; 125]);
    let (track, outcome) = decode(&file);
    assert_eq!((peak(&track, 0), peak(&track, 1)), (2400, 9600));
    assert_eq!(track.len(), Some(12288));
    assert_eq!(outcome, Outcome::default());
}

/// open removes encoder padding when the file says how much. The movie
/// rounds up to 250 ms, but its audio sample table is exact to one frame.
#[test]
fn aac_uses_the_exact_end_in_the_audio_table() {
    let mut file = M4A.to_vec();
    let field = |name: &[u8], offset| file.windows(4).position(|w| w == name).unwrap() + offset;
    let duration = field(b"mdhd", 20);
    let last = field(b"stts", 24);
    // Shorten the last packet by 17 samples. The edit list is in milliseconds.
    file[duration..duration + 4].copy_from_slice(&(13024_u32 - 17).to_be_bytes());
    file[last..last + 4].copy_from_slice(&(736_u32 - 17).to_be_bytes());
    let (track, outcome) = decode(&file);
    assert_eq!(track.len(), Some(11983), "{outcome:?}");
    assert_eq!(outcome, Outcome::default());
}

/// open keeps later beats at the right frame even without a STREAMINFO length.
/// Break the checksum on the packet just before the second click.
#[test]
fn flac_with_unknown_length_keeps_the_last_click() {
    let mut file = FLAC.to_vec();
    file[22..26].fill(0);
    file[8544] ^= 1;
    let (track, outcome) = decode(&file);
    assert_eq!(peak(&track, 1), 9600, "{track:?} {outcome:?}");
    assert_eq!(track.len(), Some(12288));
    assert_eq!(outcome, Outcome { damaged: 1024, cut: false });
}

fn wav(bits: u16, audio: &[u8], extended: bool) -> Vec<u8> {
    let mut file = b"RIFF....WAVEJUNK\x03\0\0\0abc\0fmt ".to_vec();
    let width = bits / 8;
    file.extend(if extended { 40_u32 } else { 16 }.to_le_bytes());
    file.extend(if extended { 0xfffe_u16 } else { 1 }.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(48000_u32.to_le_bytes());
    file.extend((48000 * u32::from(width)).to_le_bytes());
    file.extend(width.to_le_bytes());
    file.extend(bits.to_le_bytes());
    if extended {
        file.extend(22_u16.to_le_bytes());
        file.extend(bits.to_le_bytes());
        file.extend(4_u32.to_le_bytes());
        file.extend([1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71]);
    }
    file.extend(b"data");
    file.extend((audio.len() as u32).to_le_bytes());
    file.extend(audio);
    if audio.len() % 2 == 1 {
        file.push(0);
    }
    let size = (file.len() - 8) as u32;
    file[4..8].copy_from_slice(&size.to_le_bytes());
    file
}

/// open preserves the file values in both speakers for mono PCM.
/// The pad after an odd chunk belongs to the container.
#[test]
fn odd_chunks_and_integer_pcm_keep_their_scale() {
    for (bits, bytes, extended) in
        [(8, vec![0, 128, 192], false), (32, [i32::MIN, 0, 1 << 30].map(i32::to_le_bytes).concat(), true)]
    {
        let (track, outcome) = decode(&wav(bits, &bytes, extended));
        assert_eq!(track.len(), Some(3), "{bits} bits {outcome:?}");
        let mut frames: [Frame; 3] = [SILENCE; 3];
        track.read(0, &mut frames);
        assert_eq!(frames, [[-1.0; 2], SILENCE, [0.5; 2]]);
        assert_eq!(outcome, Outcome::default());
    }
}

/// open keeps later beats in place when an entire FLAC packet goes missing.
/// Packet numbers on either side give the exact duration of the gap.
#[test]
fn a_missing_flac_packet_leaves_a_hole() {
    let mut file = FLAC.to_vec();
    file.drain(8314..8461);
    let (track, outcome) = decode(&file);
    assert_eq!(peak(&track, 1), 9600, "{track:?} {outcome:?}");
    assert_eq!(outcome, Outcome { damaged: 1024, cut: false });
}

/// Decoding promises to stop when nobody holds the track. Hold the worker
/// at the fourth chunk until the caller has dropped its last handle.
#[test]
fn dropping_the_track_stops_the_reader() {
    let bytes = wav(8, &vec![128; 12 * deck_core::CHUNK], false);
    let dummy = Track::from_frames(48_000, &[]);
    chunks::HOLD.store(true, Ordering::Release);
    let mut job = start(&bytes);
    // Keep only the completion signal, without keeping the sound alive.
    job.track = dummy;
    chunks::HOLD.store(false, Ordering::Release);
    job.wait();
    let count = chunks::TOTAL.load(Ordering::Acquire);
    assert!((1..=4).contains(&count), "published {count} of 12 chunks");
}

mod chunks {
    use deck_core::{CHUNK, Frame};
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    pub static HOLD: AtomicBool = AtomicBool::new(false);
    pub static TOTAL: AtomicUsize = AtomicUsize::new(0);
    thread_local! { static COUNT: Cell<usize> = const { Cell::new(0) }; }

    struct Watch;
    #[global_allocator]
    static ALLOC: Watch = Watch;

    // SAFETY: Allocation and release pass through to System unchanged.
    // The counters use no heap memory. No other input here reaches four full chunks.
    unsafe impl GlobalAlloc for Watch {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            // TrackWriter publishes each full chunk as an Arc with two reference counts.
            if layout.size() == size_of::<[Frame; CHUNK]>() + 2 * size_of::<usize>() {
                let _ = COUNT.try_with(|count| {
                    let n = count.get().saturating_add(1);
                    count.set(n);
                    TOTAL.fetch_max(n, Ordering::Release);
                    if n == 4 {
                        while HOLD.load(Ordering::Acquire) {
                            std::hint::spin_loop();
                        }
                    }
                });
            }
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            unsafe { System.dealloc(ptr, layout) }
        }
    }
}

/// Both tracks reference the same coded audio. Opening the container should
/// decode it once and use that track's edit even with the index after the music.
#[test]
fn two_audio_tracks_with_a_shared_chunk_keep_their_length() {
    let mut file = M4A.to_vec();
    let at = |name: &[u8]| M4A.windows(4).position(|w| w == name).unwrap() - 4;
    let size = |i| u32::from_be_bytes(M4A[i..i + 4].try_into().unwrap());
    let moov = at(b"moov");
    let trak = at(b"trak");
    let end = trak + size(trak) as usize;
    let mut other = file[trak..end].to_vec();
    let id = at(b"tkhd") + 20 - trak;
    other[id..id + 4].copy_from_slice(&2_u32.to_be_bytes());
    file[trak - 4..trak].copy_from_slice(&3_u32.to_be_bytes());
    file[moov..moov + 4].copy_from_slice(&(size(moov) + size(trak)).to_be_bytes());
    file.splice(end..end, other);
    let (track, outcome) = decode(&file);
    assert_eq!(track.len(), Some(12000));
    assert_eq!((peak(&track, 0), peak(&track, 1)), (2400, 9600));
    assert_eq!(outcome, Outcome::default());
}

/// open promises silence of the same duration for damaged sound.
/// A rejected 32 kHz packet lasts 36 ms, even on a 48 kHz track.
#[test]
fn a_change_of_mp3_rate_preserves_elapsed_time() {
    // Three 48 kHz silence packets and one at 32 kHz, all 256 kb/s.
    let mut file = vec![0; 3 * 768 + 1152];
    for at in [0, 768, 1536] {
        file[at..at + 4].copy_from_slice(&[0xff, 0xfb, 0xd4, 0]);
    }
    file[2304..2308].copy_from_slice(&[0xff, 0xfb, 0xd8, 0]);
    file.extend(&MP3[44 + 768..]);
    let (track, outcome) = decode(&file);
    assert_eq!(track.rate(), 48_000);
    assert_eq!(peak(&track, 1), 3 * 1152 + 1728 + 1105 + 9600, "{track:?} {outcome:?}");
}

/// open must preserve the music after damage. Only the Info count changed.
/// The last click is still present in the same complete audio packets.
#[test]
fn a_stale_mp3_packet_count_does_not_cut_off_the_music() {
    let mut stale = MP3.to_vec();
    assert_eq!(&stale[80..84], b"Info");
    stale[88..92].copy_from_slice(&8_u32.to_be_bytes());
    let (track, outcome) = decode(&stale);
    assert_eq!(track.len(), Some(12288), "{outcome:?}");
    assert_eq!(peak(&track, 1), 9600);
}
