use deck_core::{CHUNK, Frame, LOUDEST, SILENCE, Track};
use deck_decode::{Outcome, Problem, open};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

const MP3: &[u8] = include_bytes!("made/clicks.mp3");
const AAC: &[u8] = include_bytes!("made/clicks.aac");
const M4A: &[u8] = include_bytes!("made/clicks.m4a");
const ALAC: &[u8] = include_bytes!("made/lossless.m4a");
const FLAC: &[u8] = include_bytes!("made/clicks.flac");

struct File(PathBuf);

impl File {
    fn new(name: &str, data: &[u8]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("deck-{}-{id}-{name}", std::process::id()));
        fs::write(&path, data).unwrap();
        Self(path)
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn read(path: &Path) -> Result<(Arc<Track>, Outcome), Problem> {
    let path = path.to_owned();
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let result = open(&path).map(|job| {
            assert!(job.track.decoded() >= CHUNK as u64 || job.track.len().is_some());
            let first = job.track.clone();
            let early = job.outcome();
            let (track, outcome) = job.wait();
            assert!(first.same(&track));
            assert_eq!(track.len(), Some(track.decoded()));
            assert!(outcome.damaged <= track.decoded());
            if let Some(done) = early {
                assert_eq!((done.cut, done.damaged), (outcome.cut, outcome.damaged));
            }
            (track, outcome)
        });
        send.send(result).unwrap();
    });
    receive.recv_timeout(Duration::from_secs(30)).expect("decoder panicked or failed to finish")
}

fn samples(track: &Track) -> Vec<Frame> {
    assert!(track.decoded() <= 2_000_000, "{track:?}");
    let mut out = vec![SILENCE; track.decoded() as usize];
    assert_eq!(track.read(0, &mut out), 0);
    assert!(out.iter().flatten().all(|n| n.abs() <= LOUDEST));
    out
}

fn clean(name: &str, data: &[u8], rate: u32) -> Vec<Frame> {
    let (track, result) = read(&File::new(name, data).0).unwrap();
    assert_eq!(track.rate(), rate, "{name}");
    assert!(!result.cut, "{name} was cut");
    assert_eq!(result.damaged, 0, "{name}");
    samples(&track)
}

fn wav(rate: u32, channels: u16, bits: u16, float: bool, data: &[u8]) -> Vec<u8> {
    let stride = channels * (bits / 8);
    let mut bytes = b"RIFF".to_vec();
    let size = data.len() as u32;
    bytes.extend((36 + size + size % 2).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16_u32.to_le_bytes());
    bytes.extend(if float { 3_u16 } else { 1_u16 }.to_le_bytes());
    bytes.extend(channels.to_le_bytes());
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * u32::from(stride)).to_le_bytes());
    bytes.extend(stride.to_le_bytes());
    bytes.extend(bits.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(size.to_le_bytes());
    bytes.extend(data);
    if size % 2 == 1 {
        bytes.push(0);
    }
    bytes
}

#[test]
fn whole_numbers_keep_their_scale_and_mono_reaches_both_sides() {
    for rate in [8_000, 22_050, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000] {
        for bits in [8, 16, 24, 32] {
            let one = 1_i64 << (bits - 1);
            let values = [-one, -one + 1, -one / 2, -1, 0, 1, one / 2, one - 1];
            let mut data = Vec::new();
            for n in values {
                let raw = if bits == 8 { n + 128 } else { n };
                data.extend(&raw.to_le_bytes()[..usize::from(bits / 8)]);
            }
            let out = clean("scale.wav", &wav(rate, 1, bits, false, &data), rate);
            assert_eq!(out, values.map(|n| [n as f32 / one as f32; 2]), "{bits} bits at {rate}");
        }
    }
}

#[test]
fn aiff_reads_signed_big_endian_stereo_even_with_the_wrong_extension() {
    for bits in [8_u16, 16, 24, 32] {
        let width = usize::from(bits / 8);
        let len = (4 * width) as u32;
        let mut bytes = b"FORM".to_vec();
        bytes.extend((46 + len).to_be_bytes());
        bytes.extend(b"AIFFCOMM\0\0\0\x12\0\x02\0\0\0\x02");
        bytes.extend(bits.to_be_bytes());
        // 44100 in the 80-bit format used for an AIFF sample rate.
        bytes.extend(b"\x40\x0e\xac\x44\0\0\0\0\0\0SSND");
        bytes.extend((8 + len).to_be_bytes());
        bytes.extend([0; 8]);
        for n in [i32::MIN, 1 << 30, 0, -(1 << 29)] {
            bytes.extend(&n.to_be_bytes()[..width]);
        }
        assert_eq!(clean("piano.mp3", &bytes, 44100), [[-1.0, 0.5], [0.0, -0.25]], "{bits} bits");
    }
}

#[test]
fn only_the_front_pair_survives_when_there_are_six_channels() {
    let data: Vec<_> =
        [16384_i16, -8192, 1, 2, 3, 4, -32768, 0, 5, 6, 7, 8].into_iter().flat_map(i16::to_le_bytes).collect();
    assert_eq!(clean("six.wav", &wav(48000, 6, 16, false, &data), 48000), [[0.5, -0.25], [-1.0, 0.0]]);
}

#[test]
fn floats_keep_headroom_and_bad_numbers_stop_at_the_track() {
    let data: Vec<_> = [1.25_f32, -2.0, 0.123456, -0.25, f32::NAN, f32::INFINITY, 100.0, -100.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    let out = clean("float.wav", &wav(96000, 2, 32, true, &data), 96000);
    assert_eq!(out, [[1.25, -2.0], [0.123456, -0.25], SILENCE, [LOUDEST, -LOUDEST]]);
}

#[test]
fn one_second_of_silence_is_a_complete_track() {
    assert_eq!(clean("quiet", &wav(48000, 1, 16, false, &[0; 96000]), 48000), vec![SILENCE; 48000]);
}

#[test]
fn polling_and_waiting_agree_even_if_the_file_disappears_after_opening() {
    let data = vec![0; 8 * CHUNK * 2];
    let file = File::new("vanishing.wav", &wav(48000, 1, 16, false, &data));
    let job = open(&file.0).unwrap();
    assert!(job.track.decoded() >= CHUNK as u64);
    fs::remove_file(&file.0).unwrap();
    let limit = std::time::Instant::now() + Duration::from_secs(30);
    let done = loop {
        if let Some(done) = job.outcome() {
            break done;
        }
        assert!(std::time::Instant::now() < limit, "no outcome");
        std::thread::yield_now();
    };
    assert_eq!(job.track.len(), Some(job.track.decoded()));
    let (track, result) = job.wait();
    assert_eq!((done.cut, done.damaged), (result.cut, result.damaged));
    assert_eq!(track.len(), Some((8 * CHUNK) as u64));
    assert!(!done.cut);
}

#[test]
fn keeping_the_track_alone_allows_the_last_chunk_to_arrive() {
    let mut data = vec![0; 4 * CHUNK * 2];
    data.extend(i16::MIN.to_le_bytes());
    let file = File::new("long.wav", &wav(44100, 1, 16, false, &data));
    let track = open(&file.0).unwrap().track;
    let limit = std::time::Instant::now() + Duration::from_secs(30);
    while track.len().is_none() {
        assert!(std::time::Instant::now() < limit, "decoder stopped early");
        std::thread::yield_now();
    }
    assert_eq!(track.len(), Some((4 * CHUNK + 1) as u64));
    assert_eq!(samples(&track).last(), Some(&[-1.0; 2]));
}

fn clicks(out: &[Frame], start: usize) {
    for (side, expected) in [(0, 2400), (1, 9600)] {
        let (place, peak) =
            out.iter().enumerate().max_by(|(_, a), (_, b)| a[side].abs().total_cmp(&b[side].abs())).unwrap();
        assert_eq!(place, start + expected, "side {side}, peak {peak:?}");
        assert!(if side == 0 { peak[side] > 0.1 } else { peak[side] < -0.1 });
    }
}

#[test]
fn flac_and_alac_keep_every_frame() {
    let mut expected = vec![SILENCE; 12288];
    expected[2400][0] = 0.75;
    expected[9600][1] = -0.5;
    for data in [FLAC, ALAC] {
        assert_eq!(clean("unknown.bin", data, 48000), expected);
    }
}

#[test]
fn mp3_removes_the_encoder_silence_at_both_ends() {
    let out = clean("wrong.wav", MP3, 48000);
    clicks(&out, 0);
    assert_eq!(out.len(), 12288);
}

#[test]
fn aac_in_a_music_container_removes_the_encoder_silence_at_both_ends() {
    let out = clean("song.m4a", M4A, 48000);
    clicks(&out, 0);
    assert_eq!(out.len(), 12000);
}

#[test]
fn raw_aac_keeps_the_unmarked_first_packet() {
    clicks(&clean("song.aac", AAC, 48000), 1024);
}

#[test]
fn a_bad_flac_packet_goes_silent_without_moving_the_next_click() {
    // Packet three covers frames 2048..3072. Break its checksum, leaving both headers intact.
    let mut data = FLAC.to_vec();
    data[8460] ^= 1;
    let (track, result) = read(&File::new("damaged.flac", &data).0).unwrap();
    assert_eq!(result.damaged, 1024);
    assert!(!result.cut);
    let mut expected = vec![SILENCE; 12288];
    expected[9600][1] = -0.5;
    assert_eq!(samples(&track), expected);
}

fn picture() -> Vec<u8> {
    let mut bmp = b"BM".to_vec();
    let size = 512_u32 * 512 * 3;
    for field in [54 + size, 0, 54, 40, 512, 512] {
        bmp.extend(field.to_le_bytes());
    }
    bmp.extend([1, 0, 24, 0]);
    bmp.resize(54, 0);
    bmp.resize(54 + size as usize, 0x7f);
    bmp
}

#[test]
fn a_large_cover_before_the_music_does_not_hide_the_first_click() {
    let mut cover = b"\0image/bmp\0\x03\0".to_vec();
    cover.extend(picture());
    let mut bytes = b"ID3\x03\0\0".to_vec();
    // ID3v2.3 uses seven bits per byte for the tag size, eight for the frame size.
    let len = cover.len() + 10;
    bytes.extend([21, 14, 7, 0].map(|shift| ((len >> shift) & 127) as u8));
    bytes.extend(b"APIC");
    bytes.extend((cover.len() as u32).to_be_bytes());
    bytes.extend([0, 0]);
    bytes.extend(cover);
    bytes.extend(&MP3[44..]);
    clicks(&clean("cover.mp3", &bytes, 48000), 0);
}

#[test]
fn a_folder_and_a_file_that_disappeared_are_unreadable() {
    let file = File::new("gone.wav", FLAC);
    fs::remove_file(&file.0).unwrap();
    for path in [&file.0, &std::env::temp_dir()] {
        assert!(matches!(read(path), Err(Problem::Unreadable(reason)) if !reason.is_empty()));
    }
}

#[test]
fn text_and_pictures_are_unknown_even_with_music_names() {
    for data in [b"bpm 124,5\nfirst 0\n".as_slice(), &picture()] {
        assert!(matches!(read(&File::new("song.mp3", data).0), Err(Problem::Unknown(_))));
    }
}

#[test]
fn an_empty_file_or_a_header_alone_cannot_play() {
    assert!(read(&File::new("empty.wav", &[]).0).is_err());
    let file = File::new("header.wav", &wav(48000, 2, 16, false, &[]));
    assert!(matches!(read(&file.0), Err(Problem::Empty)));
}

#[test]
fn a_cut_file_keeps_the_complete_frames_and_reports_the_cut() {
    let mut data = wav(44100, 1, 16, false, &[0; 88200]);
    data.truncate(44 + 44100);
    data[45] = 64;
    let (track, result) = read(&File::new("cut.wav", &data).0).unwrap();
    assert!(result.cut);
    assert_eq!(track.len(), Some(22050));
    assert_eq!(samples(&track)[0], [0.5; 2]);
}

#[test]
fn a_huge_length_in_a_tiny_header_does_not_reserve_the_announced_space() {
    // Limit this case in a fresh process so an eager allocation cannot take down the test machine.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DECK_LIMITED_TEST").is_none() {
        let status = std::process::Command::new("sh")
            .args(["-c", r#"ulimit -v 524288 && exec "$1" --exact "$2""#, "sh"])
            .arg(std::env::current_exe().unwrap())
            .arg(std::thread::current().name().unwrap())
            .env("DECK_LIMITED_TEST", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let mut data = wav(44100, 1, 16, false, &[0; 8192]);
    data[4..8].copy_from_slice(&0xffff_ffe4_u32.to_le_bytes());
    data[40..44].copy_from_slice(&0xffff_ffc0_u32.to_le_bytes());
    if let Ok((track, result)) = read(&File::new("long.wav", &data).0) {
        assert!(result.cut);
        assert!(track.decoded() <= 4096);
    }
}

#[test]
fn many_scattered_errors_and_cuts_always_finish_with_bounded_sound_or_an_error() {
    let mut seed = 0x7e57_cafe_u32;
    for sound in [FLAC, MP3, AAC, M4A, ALAC] {
        let mut damaged = sound.to_vec();
        for _ in 0..96 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            damaged[seed as usize % sound.len()] ^= (seed >> 24) as u8;
        }
        for data in [&damaged[..], &sound[..sound.len() / 2]] {
            if let Ok((track, _)) = read(&File::new("broken", data).0) {
                samples(&track);
            }
        }
    }
}

#[test]
fn the_decoded_rate_wins_over_the_containers_claim() {
    // Change the sample entry but keep the AAC configuration at 48 kHz.
    let mut data = M4A.to_vec();
    let rate = data.windows(4).position(|s| s == b"mp4a").unwrap() + 28;
    assert_eq!(&data[rate..rate + 2], &48000_u16.to_be_bytes());
    data[rate..rate + 2].copy_from_slice(&44100_u16.to_be_bytes());
    clicks(&clean("wrong-rate.m4a", &data, 48000), 0);
}
