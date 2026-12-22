use deck_core::{CHUNK, Frame, SILENCE, Track};
use deck_decode::{Outcome, Problem, open};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("files").join(name)
}

fn temp_file(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("deck-decode-test-{}-{id}", std::process::id()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir.join(name)
}

fn read_all(track: &Track) -> Vec<Frame> {
    let len = track.len().expect("track should be finished") as usize;
    let mut frames = vec![SILENCE; len];
    let missing = track.read(0, &mut frames);
    assert_eq!(missing, 0);
    frames
}

/// Returns the first frame index where |left| exceeds `threshold`.
fn find_onset(frames: &[Frame], threshold: f32) -> Option<usize> {
    frames.iter().position(|f| f[0].abs() >= threshold)
}

#[test]
fn lossless_formats_exact_onset_and_length() {
    let files = [
        "wav_s16.wav",
        "wav_s24.wav",
        "wav_f32.wav",
        "aiff_s16.aiff",
        "flac_s16.flac",
        "flac_s24.flac",
        "alac_s16.m4a",
    ];

    for name in files {
        let (track, outcome) = open(&fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}")).wait();
        assert_eq!(outcome, Outcome::default(), "{name} outcome");
        assert_eq!(track.rate(), 44_100, "{name} rate");
        assert_eq!(track.len(), Some(6_615), "{name} len");

        let frames = read_all(&track);
        let onset = find_onset(&frames, 0.1).unwrap_or_else(|| panic!("{name}: no onset found"));
        assert!(onset.abs_diff(2_205) <= 1, "{name}: onset {onset} expected 2205");
        assert!(frames[onset][0] > 0.5, "{name}: left onset should be positive ~0.6, got {}", frames[onset][0]);
        assert!(frames[onset][1] < -0.2, "{name}: right onset should be negative ~-0.3, got {}", frames[onset][1]);
    }
}

#[test]
fn lossy_formats_trim_delay_and_keep_time() {
    for name in ["mp3_xing.mp3", "aac_m4a.m4a"] {
        let decoding = open(&fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        // Both files are 0.5 s (22,050 frames > CHUNK), so open must return with at least CHUNK ready.
        assert!(decoding.track.decoded() >= CHUNK as u64, "{name}: decoded < CHUNK on return");

        let (track, outcome) = decoding.wait();
        assert_eq!(outcome, Outcome::default(), "{name} outcome");
        assert_eq!(track.rate(), 44_100, "{name} rate");

        let len = track.len().expect("finished");
        assert!(len.abs_diff(22_050) <= 64, "{name}: len {len} expected ~22050");

        let frames = read_all(&track);
        let onset = find_onset(&frames, 0.1).unwrap_or_else(|| panic!("{name}: no onset found"));
        eprintln!("{name}: len={len}, onset={onset} (delta={})", onset as i64 - 2_205);
        assert!(onset.abs_diff(2_205) <= 20, "{name}: onset {onset} expected within 20 of 2205");
    }

    // Standalone ADTS AAC has no container delay tag, so it still decodes cleanly at 44.1 kHz.
    let (adts, outcome) = open(&fixture("aac_adts.aac")).expect("adts").wait();
    assert_eq!(outcome, Outcome::default());
    assert_eq!(adts.rate(), 44_100);
    let adts_frames = read_all(&adts);
    let adts_onset = find_onset(&adts_frames, 0.1).expect("adts onset");
    eprintln!("aac_adts.aac: len={}, onset={adts_onset} (delta={})", adts_frames.len(), adts_onset as i64 - 2_205);
    assert!(adts.len().expect("len") >= 22_050);

    // MP3 without Xing/LAME header has no delay metadata; record and verify its offset.
    let (noxing, outcome) = open(&fixture("mp3_noxing.mp3")).expect("mp3_noxing").wait();
    assert_eq!(outcome, Outcome::default());
    assert_eq!(noxing.rate(), 44_100);
    let frames = read_all(&noxing);
    let onset = find_onset(&frames, 0.1).expect("noxing onset");
    // LAME adds ~576 encoder + 529 decoder = ~1105 frames when no Xing tag tells the decoder to trim.
    let delay = onset.saturating_sub(2_205);
    eprintln!("mp3_noxing.mp3: len={}, onset={onset} (delay={delay})", frames.len());
    assert!((1_000..=1_200).contains(&delay), "expected ~1105-frame delay without Xing, got {delay}");
}

#[test]
fn mono_high_rates_and_surround() {
    let (mono, outcome) = open(&fixture("mono_s16.wav")).expect("mono").wait();
    assert_eq!(outcome, Outcome::default());
    assert_eq!(mono.rate(), 44_100);
    let frames = read_all(&mono);
    assert_eq!(find_onset(&frames, 0.1), Some(2_205));
    for frame in &frames {
        assert_eq!(frame[0].to_bits(), frame[1].to_bits(), "mono must go to both channels");
    }

    let (r48, outcome) = open(&fixture("flac_48k.flac")).expect("48k").wait();
    assert_eq!(outcome, Outcome::default());
    assert_eq!(r48.rate(), 48_000);
    let frames = read_all(&r48);
    assert_eq!(find_onset(&frames, 0.1), Some(2_400));

    let (r96, outcome) = open(&fixture("flac_96k.flac")).expect("96k").wait();
    assert_eq!(outcome, Outcome::default());
    assert_eq!(r96.rate(), 96_000);
    let frames = read_all(&r96);
    assert_eq!(find_onset(&frames, 0.1), Some(1_920));

    // 5.1 surround: FL has peak 0.5, FR has peak -0.25, other channels have peak 0.9.
    let (sur, outcome) = open(&fixture("surround_51.wav")).expect("5.1").wait();
    assert_eq!(outcome, Outcome::default());
    let frames = read_all(&sur);
    let max_l = frames.iter().map(|f| f[0].abs()).fold(0.0f32, f32::max);
    let max_r = frames.iter().map(|f| f[1].abs()).fold(0.0f32, f32::max);
    assert!((max_l - 0.5).abs() < 0.01, "expected FL peak ~0.5, got {max_l}");
    assert!((max_r - 0.25).abs() < 0.01, "expected FR peak ~0.25, got {max_r}");
}

#[test]
fn exact_sample_scaling_16_24_and_float() {
    // 16-bit PCM: exact division by 2^15.
    let s16_samples: [i16; 8] = [-32_768, 32_767, 1, -1, 0, 16_384, -16_384, 1234];
    let mut s16_bytes = Vec::new();
    for s in s16_samples {
        s16_bytes.extend_from_slice(&s.to_le_bytes());
    }
    let path16 = write_wav("exact16.wav", 1, 2, 44_100, 16, &s16_bytes);
    let (track16, outcome) = open(&path16).expect("wav16").wait();
    assert_eq!(outcome, Outcome::default());
    let frames16 = read_all(&track16);
    assert_eq!(frames16.len(), 4);
    for (i, pair) in s16_samples.as_chunks::<2>().0.iter().enumerate() {
        assert_eq!(frames16[i][0].to_bits(), (f32::from(pair[0]) / 32_768.0).to_bits());
        assert_eq!(frames16[i][1].to_bits(), (f32::from(pair[1]) / 32_768.0).to_bits());
    }

    // 24-bit PCM: exact division by 2^23.
    let s24_samples: [i32; 6] = [-8_388_608, 8_388_607, 1, -1, 0, 4_194_304];
    let mut s24_bytes = Vec::new();
    for s in s24_samples {
        let le = s.to_le_bytes();
        s24_bytes.extend_from_slice(&le[..3]);
    }
    let path24 = write_wav("exact24.wav", 1, 2, 44_100, 24, &s24_bytes);
    let (track24, outcome) = open(&path24).expect("wav24").wait();
    assert_eq!(outcome, Outcome::default());
    let frames24 = read_all(&track24);
    assert_eq!(frames24.len(), 3);
    for (i, pair) in s24_samples.as_chunks::<2>().0.iter().enumerate() {
        assert_eq!(frames24[i][0].to_bits(), (pair[0] as f32 / 8_388_608.0).to_bits());
        assert_eq!(frames24[i][1].to_bits(), (pair[1] as f32 / 8_388_608.0).to_bits());
    }

    // 32-bit float PCM: bit-exact pass-through, including peaks above 1.0 (like MP3 1.55).
    let f32_samples: [f32; 6] = [1.55, -1.55, 0.0, 0.25, -0.75, 2.0];
    let mut f32_bytes = Vec::new();
    for s in f32_samples {
        f32_bytes.extend_from_slice(&s.to_le_bytes());
    }
    let pathf = write_wav("exactf32.wav", 3, 2, 44_100, 32, &f32_bytes);
    let (trackf, outcome) = open(&pathf).expect("wavf32").wait();
    assert_eq!(outcome, Outcome::default());
    let framesf = read_all(&trackf);
    assert_eq!(framesf.len(), 3);
    for (i, pair) in f32_samples.as_chunks::<2>().0.iter().enumerate() {
        assert_eq!(framesf[i][0].to_bits(), pair[0].to_bits());
        assert_eq!(framesf[i][1].to_bits(), pair[1].to_bits());
    }
}

#[test]
fn content_decides_never_extension() {
    let cases = [
        ("wav_s16.wav", "actually_wav.mp3"),
        ("mp3_xing.mp3", "actually_mp3.wav"),
        ("flac_s16.flac", "no_extension_at_all"),
        ("aac_m4a.m4a", "actually_aac.flac"),
    ];
    for (src, dst_name) in cases {
        let dst = temp_file(dst_name);
        fs::copy(fixture(src), &dst).expect("copy");
        let (track, outcome) = open(&dst).unwrap_or_else(|e| panic!("{dst_name}: {e}")).wait();
        assert_eq!(outcome, Outcome::default(), "{dst_name}");
        assert_eq!(track.rate(), 44_100, "{dst_name}");
    }
}

#[test]
fn he_aac_is_rejected_as_unknown_he_aac() {
    // Load the valid AAC-LC m4a and locate its 2-byte AudioSpecificConfig inside `esds`.
    // For 44.1 kHz stereo AAC-LC, ASC is `0x12 0x10` (AOT=2, freq_idx=4, ch=2).
    let base = fs::read(fixture("aac_m4a.m4a")).expect("read aac_m4a");
    let pos = base.windows(2).position(|w| w == [0x12, 0x10]).expect("find AAC-LC ASC 0x12 0x10");

    // 1. Hierarchical HE-AAC: AOT=5 (SBR) in first 5 bits -> `0x2B 0x92` (AOT=5, freq_idx=7=22050, ch=2, ext_freq=4=44100, ext_aot=2).
    let mut hier = base.clone();
    hier[pos] = 0x2B;
    hier[pos + 1] = 0x92;
    let hier_path = temp_file("he_aac_hier.m4a");
    fs::write(&hier_path, &hier).expect("write hier");
    assert_eq!(open(&hier_path).unwrap_err(), Problem::Unknown(Some("HE-AAC".into())));

    // 2. Backward-compatible explicit HE-AAC: AOT=2 (LC) at 22050 Hz stereo + sync extension 0x2B7 + AOT=5 + sbr=1.
    // Bits: 00010 (AOT=2) 0111 (22050) 0010 (ch=2) 000 (GA) | 01010110111 (0x2B7) 00101 (AOT=5) 1 (sbr) 0100 (44100) 000
    // Bytes: [0x13, 0x90, 0x56, 0xE5, 0xA0]
    // Build a valid MP4 by patching esds via a clean synthetic test file: splice 3 extra bytes and update ancestor box sizes.
    let compat = patch_mp4_esds_asc(&base, &[0x12, 0x10], &[0x13, 0x90, 0x56, 0xE5, 0xA0]);
    let compat_path = temp_file("he_aac_compat.m4a");
    fs::write(&compat_path, &compat).expect("write compat");
    assert_eq!(open(&compat_path).unwrap_err(), Problem::Unknown(Some("HE-AAC".into())));
}

#[test]
fn damaged_flac_keeps_later_sound_in_place() {
    // Quiet notes until frame 18,000, silence, and a loud start at frame 24,576, in packets of 4,608 frames.
    let path = fixture("two_sounds.flac");
    let (clean, outcome) = open(&path).expect("clean flac").wait();
    assert_eq!(outcome, Outcome::default());
    let clean_frames = read_all(&clean);
    assert_eq!(find_onset(&clean_frames, 0.5), Some(24_576));

    // Skip past FLAC metadata blocks (including ffmpeg's 8 KB padding block) to reach real audio frames.
    let mut bytes = fs::read(&path).expect("read flac");
    let audio_start = flac_audio_offset(&bytes).expect("parse flac metadata blocks");
    // Corrupt bytes inside the second audio frame (well before frame 24,576).
    let corrupt_at = audio_start + (bytes.len() - audio_start) / 6;
    let corrupt_end = (corrupt_at + 300).min(bytes.len());
    for b in &mut bytes[corrupt_at..corrupt_end] {
        *b ^= 0xFF;
    }
    let damaged_path = temp_file("damaged.flac");
    fs::write(&damaged_path, &bytes).expect("write damaged flac");

    let (track, outcome) = open(&damaged_path).expect("damaged flac").wait();
    assert!(outcome.damaged > 0, "expected damaged frames > 0, got {outcome:?}");
    let frames = read_all(&track);
    let onset = find_onset(&frames, 0.5).expect("onset after damage");
    assert_eq!(onset, 24_576, "sound after damaged FLAC frame must stay at exact frame 24576");
}

#[test]
fn lying_container_rate_uses_decoded_rate() {
    // Patch the `alac` sample entry rate in `stsd` from 44,100 to 48,000 while keeping the ALAC cookie at 44,100.
    let mut bytes = fs::read(fixture("alac_s16.m4a")).expect("read alac");
    let tag_pos = bytes.windows(4).position(|w| w == b"alac").expect("find alac sample entry");
    // In AudioSampleEntry v0, sample_rate (16.16 fixed-point) sits 28 bytes after the 4-byte box type.
    let rate_pos = tag_pos + 28;
    let old_rate = u32::from_be_bytes([bytes[rate_pos], bytes[rate_pos + 1], bytes[rate_pos + 2], bytes[rate_pos + 3]]);
    assert_eq!(old_rate >> 16, 44_100);
    bytes[rate_pos..rate_pos + 4].copy_from_slice(&(48_000u32 << 16).to_be_bytes());

    let path = temp_file("lying_rate_alac.m4a");
    fs::write(&path, &bytes).expect("write lying alac");
    let (track, outcome) = open(&path).expect("open lying alac").wait();
    assert_eq!(outcome, Outcome::default());
    assert_eq!(track.rate(), 44_100, "track rate must come from decoded audio, not container header");
}

#[test]
fn truncated_files_set_cut_without_panicking() {
    for (name, keep_pct) in [("wav_s16.wav", 50), ("flac_s16.flac", 80), ("mp3_xing.mp3", 50), ("aac_m4a.m4a", 50)] {
        let mut bytes = fs::read(fixture(name)).expect("read");
        bytes.truncate(bytes.len() * keep_pct / 100);
        let cut_path = temp_file(&format!("cut_{name}"));
        fs::write(&cut_path, &bytes).expect("write");

        // Truncating an m4a with moov at the end may fail open as Unknown; if it opens, it must mark cut.
        match open(&cut_path) {
            Ok(decoding) => {
                let (track, outcome) = decoding.wait();
                assert!(outcome.cut, "{name}: expected cut=true, got {outcome:?}");
                assert!(track.len().unwrap_or(0) > 0, "{name}: expected partial audio");
            }
            Err(Problem::Unreadable(why)) if name == "aac_m4a.m4a" && why.contains("isn't complete") => {}
            Err(other) => panic!("{name}: unexpected error {other:?}"),
        }
    }
}

#[test]
fn bad_and_hostile_files_return_clean_problems() {
    // Missing file -> Unreadable.
    assert!(matches!(open(Path::new("/nonexistent/path/track.mp3")), Err(Problem::Unreadable(_))));

    // Empty 0-byte file -> Unknown(None).
    let empty = temp_file("empty.bin");
    fs::write(&empty, []).expect("write empty");
    assert_eq!(open(&empty).unwrap_err(), Problem::Unknown(None));

    // Plain text -> Unknown(None).
    let txt = temp_file("notes.mp3");
    fs::write(&txt, b"hello world this is not audio").expect("write text");
    assert_eq!(open(&txt).unwrap_err(), Problem::Unknown(None));

    // Ogg container -> Unknown(Some("Ogg")).
    let ogg = temp_file("fake.ogg");
    fs::write(&ogg, b"OggS\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00not real vorbis").expect("write ogg");
    assert_eq!(open(&ogg).unwrap_err(), Problem::Unknown(Some("Ogg".into())));

    // Valid WAV with 0 frames -> Empty.
    let zero_wav = write_wav("zero.wav", 1, 2, 44_100, 16, &[]);
    assert_eq!(open(&zero_wav).unwrap_err(), Problem::Empty);

    // WAV lying about huge 4 GB data size in a tiny file -> no OOM, no panic, marked cut.
    let mut lie = fs::read(write_wav("lie_base.wav", 1, 2, 44_100, 16, &[0u8; 64])).expect("read");
    lie[4..8].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
    lie[40..44].copy_from_slice(&0xFFFF_FF00u32.to_le_bytes());
    let lie_path = temp_file("lying_wav.wav");
    fs::write(&lie_path, &lie).expect("write");
    let (track, outcome) = open(&lie_path).expect("lying wav").wait();
    assert!(outcome.cut);
    assert_eq!(track.len(), Some(16));

    // MP4 with bogus zero-size box loop -> does not hang.
    let mut loop_mp4 = Vec::new();
    loop_mp4.extend_from_slice(&12u32.to_be_bytes());
    loop_mp4.extend_from_slice(b"ftyp");
    loop_mp4.extend_from_slice(b"M4A ");
    loop_mp4.extend_from_slice(&0u32.to_be_bytes());
    loop_mp4.extend_from_slice(b"moov");
    loop_mp4.extend_from_slice(&0u32.to_be_bytes());
    loop_mp4.extend_from_slice(b"trak");
    let loop_path = temp_file("loop_mp4.m4a");
    fs::write(&loop_path, &loop_mp4).expect("write");
    assert!(matches!(open(&loop_path), Err(Problem::Unknown(_))));
}

#[test]
fn dropping_decoding_keeps_working_while_track_is_held() {
    let decoding = open(&fixture("mp3_xing.mp3")).expect("open mp3");
    let track = decoding.track.clone();
    drop(decoding);

    let deadline = Instant::now() + Duration::from_secs(5);
    while track.len().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(track.len().is_some(), "decoder should finish even after Decoding is dropped");
}

#[test]
fn dropping_track_immediately_stops_background_decoder() {
    // 32 chunks of 8-bit mono WAV (~512 KB): dropping the track right after open must stop quickly.
    let path = write_wav("drop_fast.wav", 1, 1, 48_000, 8, &vec![128u8; 32 * CHUNK]);
    let mut job = open(&path).expect("open long wav");
    let _ = fs::remove_file(&path);
    job.track = Track::from_frames(48_000, &[]);
    let t0 = Instant::now();
    let _ = job.wait();
    assert!(t0.elapsed() < Duration::from_millis(500), "decoder did not stop promptly");
}

#[test]
fn mp3_info_count_larger_and_zero_neighbours() {
    let mp3 = include_bytes!("made/clicks.mp3");
    assert_eq!(&mp3[80..84], b"Info");

    // 1. Info count larger than the 12 real packets: keeps all audio, marks cut, does not drop tail audio.
    let mut larger = mp3.to_vec();
    larger[88..92].copy_from_slice(&20u32.to_be_bytes());
    let path = temp_file("info_larger.mp3");
    fs::write(&path, &larger).expect("write");
    let (track, outcome) = open(&path).expect("open larger").wait();
    let _ = fs::remove_file(&path);
    assert!(outcome.cut, "larger Info count must mark cut: {outcome:?}");
    assert_eq!(outcome.damaged, 0);
    assert_eq!(track.len(), Some(12 * 1152 - 1105));
    let frames = read_all(&track);
    assert_eq!(peak_side(&frames, 0), 2400);
    assert_eq!(peak_side(&frames, 1), 9600);

    // 2. Info count of 0: keeps all 12 packets and trims LAME delay + padding cleanly.
    let mut zero = mp3.to_vec();
    zero[88..92].copy_from_slice(&0u32.to_be_bytes());
    let path = temp_file("info_zero.mp3");
    fs::write(&path, &zero).expect("write");
    let (track, outcome) = open(&path).expect("open zero").wait();
    let _ = fs::remove_file(&path);
    assert_eq!(outcome, Outcome::default());
    assert_eq!(track.len(), Some(12_288));
    let frames = read_all(&track);
    assert_eq!(peak_side(&frames, 0), 2400);
    assert_eq!(peak_side(&frames, 1), 9600);
}

#[test]
fn mp3_with_id3v2_and_id3v1_and_no_xing_keeps_all_packets() {
    let mp3 = include_bytes!("made/clicks.mp3");
    // Keep the 44-byte ID3v2 header, drop the 768-byte Info frame, keep all 12 audio packets, add ID3v1.
    let mut file = mp3[..44].to_vec();
    file.extend_from_slice(&mp3[44 + 768..]);
    file.extend_from_slice(b"TAG");
    file.extend_from_slice(&[b' '; 125]);

    let path = temp_file("id3v2_id3v1_noxing.mp3");
    fs::write(&path, &file).expect("write");
    let (track, outcome) = open(&path).expect("open noxing id3").wait();
    let _ = fs::remove_file(&path);
    assert_eq!(outcome, Outcome::default());
    assert_eq!(track.rate(), 48_000);
    assert_eq!(track.len(), Some(12 * 1152));
    let frames = read_all(&track);
    assert_eq!(peak_side(&frames, 0), 1105 + 2400);
    assert_eq!(peak_side(&frames, 1), 1105 + 9600);
}

#[test]
fn aac_table_announcing_more_than_packets_hold_keeps_all_real_frames() {
    let m4a = include_bytes!("made/clicks.m4a");
    let mut file = m4a.to_vec();
    let field = |name: &[u8], offset| file.windows(4).position(|w| w == name).unwrap() + offset;
    let mvhd_dur = field(b"mvhd", 20);
    let elst_dur = field(b"elst", 12);
    let mdhd_dur = field(b"mdhd", 20);
    let stts_last = field(b"stts", 24);
    // Announce 2048 frames for the last packet (more than the 1024 frames an AAC packet holds).
    file[mvhd_dur..mvhd_dur + 4].copy_from_slice(&300u32.to_be_bytes());
    file[elst_dur..elst_dur + 4].copy_from_slice(&300u32.to_be_bytes());
    file[mdhd_dur..mdhd_dur + 4].copy_from_slice(&(12 * 1024 + 2048u32).to_be_bytes());
    file[stts_last..stts_last + 4].copy_from_slice(&2048u32.to_be_bytes());

    let path = temp_file("aac_overdeclared.m4a");
    fs::write(&path, &file).expect("write");
    let (track, outcome) = open(&path).expect("open overdeclared aac").wait();
    let _ = fs::remove_file(&path);
    assert_eq!(outcome, Outcome::default());
    assert_eq!(track.len(), Some(13 * 1024 - 1024));
    let frames = read_all(&track);
    assert_eq!(peak_side(&frames, 0), 2400);
    assert_eq!(peak_side(&frames, 1), 9600);
}

#[test]
fn files_cut_in_the_middle_of_the_last_packet_keep_earlier_audio_and_mark_cut() {
    // 1. MP3 with Info cut 200 bytes before the end (mid-last packet).
    let mp3 = include_bytes!("made/clicks.mp3");
    let cut_mp3 = temp_file("cut_last_pkt.mp3");
    fs::write(&cut_mp3, &mp3[..mp3.len() - 200]).expect("write");
    let (track, outcome) = open(&cut_mp3).expect("open cut mp3").wait();
    let _ = fs::remove_file(&cut_mp3);
    assert!(outcome.cut, "cut mp3 must report cut");
    assert_eq!(track.len(), Some(11 * 1152 - 1105));
    let frames = read_all(&track);
    assert_eq!(peak_side(&frames, 0), 2400);
    assert_eq!(peak_side(&frames, 1), 9600);

    // 2. FLAC cut 5 bytes before the end (mid-last packet, since the silent tail compresses tiny).
    let flac = include_bytes!("made/clicks.flac");
    let cut_flac = temp_file("cut_last_pkt.flac");
    fs::write(&cut_flac, &flac[..flac.len() - 5]).expect("write");
    let (track, outcome) = open(&cut_flac).expect("open cut flac").wait();
    let _ = fs::remove_file(&cut_flac);
    assert!(outcome.cut, "cut flac must report cut");
    assert_eq!(track.len(), Some(11 * 1024));
    let frames = read_all(&track);
    assert_eq!(peak_side(&frames, 0), 2400);
    assert_eq!(peak_side(&frames, 1), 9600);

    // 3. Faststart M4A (moov before mdat) cut 4 bytes before the end (mid-last 8-byte AAC packet).
    let mut m4a = make_faststart_m4a(include_bytes!("made/clicks.m4a"));
    // Mark mdat as extending to EOF (size = 0) so the container opens even when mdat is cut short.
    let mdat_pos = m4a.windows(4).position(|w| w == b"mdat").unwrap() - 4;
    m4a[mdat_pos..mdat_pos + 4].copy_from_slice(&0u32.to_be_bytes());
    let cut_m4a = temp_file("cut_last_pkt.m4a");
    fs::write(&cut_m4a, &m4a[..m4a.len() - 4]).expect("write");
    let (track, outcome) = open(&cut_m4a).expect("open cut m4a").wait();
    let _ = fs::remove_file(&cut_m4a);
    assert!(outcome.cut, "cut m4a must report cut");
    assert_eq!(track.len(), Some(12 * 1024 - 1024));
    let frames = read_all(&track);
    assert_eq!(peak_side(&frames, 0), 2400);
    assert_eq!(peak_side(&frames, 1), 9600);
}

fn peak_side(frames: &[Frame], side: usize) -> usize {
    frames.iter().enumerate().max_by(|(_, a), (_, b)| a[side].abs().total_cmp(&b[side].abs())).unwrap().0
}

/// Moves `moov` before `mdat` in a simple M4A and shifts its `stco` chunk offsets accordingly.
fn make_faststart_m4a(m4a: &[u8]) -> Vec<u8> {
    let find_box = |kind: &[u8; 4]| {
        let mut pos = 0;
        while pos + 8 <= m4a.len() {
            let size = u32::from_be_bytes(m4a[pos..pos + 4].try_into().unwrap()) as usize;
            if &m4a[pos + 4..pos + 8] == kind {
                return (pos, size);
            }
            pos += size;
        }
        panic!("box not found");
    };
    let (ftyp_pos, ftyp_sz) = find_box(b"ftyp");
    let (mdat_pos, mdat_sz) = find_box(b"mdat");
    let (moov_pos, moov_sz) = find_box(b"moov");
    let mut moov = m4a[moov_pos..moov_pos + moov_sz].to_vec();
    // New layout: ftyp, moov, mdat. Each chunk offset shifts by (ftyp_sz + moov_sz) - mdat_pos.
    let shift = (ftyp_sz + moov_sz) as i64 - mdat_pos as i64;
    let stco = moov.windows(4).position(|w| w == b"stco").unwrap();
    let count = u32::from_be_bytes(moov[stco + 8..stco + 12].try_into().unwrap()) as usize;
    for i in 0..count {
        let off = stco + 12 + i * 4;
        let old = u32::from_be_bytes(moov[off..off + 4].try_into().unwrap());
        let new = (i64::from(old) + shift) as u32;
        moov[off..off + 4].copy_from_slice(&new.to_be_bytes());
    }
    let mut out = Vec::with_capacity(ftyp_sz + moov_sz + mdat_sz);
    out.extend_from_slice(&m4a[ftyp_pos..ftyp_pos + ftyp_sz]);
    out.extend_from_slice(&moov);
    out.extend_from_slice(&m4a[mdat_pos..mdat_pos + mdat_sz]);
    out
}

#[test]
fn piped_wav_and_zero_sized_crashed_wav_play_cleanly_and_rf64_is_named() {
    let samples: [i16; 8] = [16_384, -16_384, 8_192, -8_192, 0, 0, -32_768, 32_767];
    let mut pcm = Vec::new();
    for s in samples {
        pcm.extend_from_slice(&s.to_le_bytes());
    }
    let base_path = write_wav("wav_base_r2.wav", 1, 2, 48_000, 16, &pcm);
    let base = fs::read(&base_path).expect("read base wav");
    let _ = fs::remove_file(&base_path);

    // 1. Piped WAV: RIFF size and data size both 0xFFFF_FFFF.
    let mut piped = base.clone();
    piped[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    piped[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
    let path = temp_file("piped.wav");
    fs::write(&path, &piped).expect("write piped");
    let (track, outcome) = open(&path).expect("open piped wav").wait();
    let _ = fs::remove_file(&path);
    assert_eq!(outcome, Outcome::default());
    assert_eq!(track.len(), Some(4));

    // 2. Crashed-recorder WAV: RIFF size 0 and data size 0 with audio present.
    let mut crashed = base.clone();
    crashed[4..8].copy_from_slice(&0u32.to_le_bytes());
    crashed[40..44].copy_from_slice(&0u32.to_le_bytes());
    let path = temp_file("crashed.wav");
    fs::write(&path, &crashed).expect("write crashed");
    let (track, outcome) = open(&path).expect("open crashed wav").wait();
    let _ = fs::remove_file(&path);
    assert_eq!(outcome, Outcome::default());
    assert_eq!(track.len(), Some(4));

    // 3. RF64 (WAV over 4 GB): refused with a clear format name.
    let mut rf64 = base;
    rf64[0..4].copy_from_slice(b"RF64");
    let path = temp_file("over4gb.wav");
    fs::write(&path, &rf64).expect("write rf64");
    assert_eq!(open(&path).unwrap_err(), Problem::Unknown(Some("RF64 (WAV over 4 GB)".into())));
    let _ = fs::remove_file(&path);
}

#[test]
fn six_channel_aac_explains_channel_limit() {
    // Patch clicks.m4a's AAC-LC AudioSpecificConfig channel config from 2 (stereo) to 6 (5.1).
    // 48 kHz (freq_idx=3): stereo is 0x11 0x90 (00010 0011 0010 000), 6-ch is 0x11 0xB0 (00010 0011 0110 000).
    let mut file = include_bytes!("made/clicks.m4a").to_vec();
    let asc = file.windows(2).position(|w| w == [0x11, 0x90]).expect("find 48k stereo ASC");
    file[asc + 1] = 0xB0;
    let path = temp_file("aac_6ch.m4a");
    fs::write(&path, &file).expect("write 6ch aac");
    let err = open(&path).unwrap_err();
    let _ = fs::remove_file(&path);
    match err {
        Problem::Unknown(Some(msg)) => assert!(msg.contains("6 channels"), "unexpected message: {msg}"),
        other => panic!("expected Unknown(Some(...6 channels...)), got {other:?}"),
    }
}

#[test]
fn mp4_with_multiple_edit_cuts_plays_full_stream() {
    // Replace clicks.m4a's single-entry elst with a two-entry elst (two active cuts).
    let base = include_bytes!("made/clicks.m4a");
    let elst_pos = base.windows(4).position(|w| w == b"elst").unwrap() - 4;
    let extra_entry: [u8; 12] = [
        0, 0, 0, 100, // segment_duration = 100 ms
        0, 0, 0x20, 0, // media_time = 8192
        0, 1, 0, 0, // media_rate = 1.0
    ];
    let mut out = base.to_vec();
    // Update enclosing box sizes (moov, trak, edts, elst) by +12 bytes.
    let mut offsets = Vec::new();
    collect_enclosing_boxes(base, 0, base.len(), elst_pos + 8, &mut offsets);
    for off in offsets {
        let old = u32::from_be_bytes(out[off..off + 4].try_into().unwrap());
        out[off..off + 4].copy_from_slice(&(old + 12).to_be_bytes());
    }
    // Entry count 1 -> 2.
    out[elst_pos + 12..elst_pos + 16].copy_from_slice(&2u32.to_be_bytes());
    let insert_at = elst_pos + 28;
    out.splice(insert_at..insert_at, extra_entry);

    let path = temp_file("multi_cut.m4a");
    fs::write(&path, &out).expect("write multi cut");
    let (track, outcome) = open(&path).expect("open multi cut").wait();
    let _ = fs::remove_file(&path);
    assert_eq!(outcome, Outcome::default());
    // Full audio stream (stts = 13,024 frames, no cuts applied) plays to the end with both clicks intact.
    assert_eq!(track.len(), Some(13_024));
    let frames = read_all(&track);
    assert_eq!(peak_side(&frames, 0), 2400 + 1024);
    assert_eq!(peak_side(&frames, 1), 9600 + 1024);
}

#[test]
#[ignore = "generates a 7-minute MP3 with ffmpeg and measures open + full decode time"]
fn bench_seven_minute_mp3() {
    let mp3 = temp_file("seven_minutes.mp3");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=44100:duration=420",
            "-ac",
            "2",
            "-map_metadata",
            "-1",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "192k",
            mp3.to_str().unwrap(),
        ])
        .status()
        .expect("run ffmpeg");
    assert!(status.success());

    let t0 = Instant::now();
    let decoding = open(&mp3).expect("open 7-minute mp3");
    let open_elapsed = t0.elapsed();
    let decoded_at_open = decoding.track.decoded();
    let len_at_open = decoding.track.len();

    let (track, outcome) = decoding.wait();
    let total_elapsed = t0.elapsed();
    let total_frames = track.len().expect("finished");

    let _ = fs::remove_file(&mp3);

    eprintln!(
        "7-min MP3: open={:.4}s (decoded={} frames, len_at_open={:?}), full={:.4}s (total={} frames, outcome={:?})",
        open_elapsed.as_secs_f64(),
        decoded_at_open,
        len_at_open,
        total_elapsed.as_secs_f64(),
        total_frames,
        outcome
    );

    assert_eq!(outcome, Outcome::default());
    assert!(decoded_at_open >= CHUNK as u64);
    assert!(len_at_open.is_none(), "open must return before decoding the whole 7-minute file");
    assert!(open_elapsed < Duration::from_millis(240), "open took {:?}, target < 0.24s", open_elapsed);
}

fn write_wav(name: &str, format_tag: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> PathBuf {
    let block_align = channels * (bits / 8);
    let byte_rate = rate * u32::from(block_align);
    let data_len = data.len() as u32;
    let riff_len = 36 + data_len;

    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_len.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&format_tag.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(data);

    let path = temp_file(name);
    fs::write(&path, &out).expect("write wav");
    path
}

/// Replaces `old_asc` inside an MP4's `esds` box with `new_asc` and updates enclosing box & descriptor lengths.
fn patch_mp4_esds_asc(mp4: &[u8], old_asc: &[u8], new_asc: &[u8]) -> Vec<u8> {
    let delta = new_asc.len() as i64 - old_asc.len() as i64;
    let asc_pos = mp4.windows(old_asc.len()).position(|w| w == old_asc).expect("find ASC");

    // Walk ancestor boxes containing `asc_pos` and record their size field offsets.
    let mut size_offsets = Vec::new();
    collect_enclosing_boxes(mp4, 0, mp4.len(), asc_pos, &mut size_offsets);

    // Find ES_Descriptor (tag 0x03), DecoderConfigDescriptor (tag 0x04), and DecSpecificInfo (tag 0x05) lengths
    // just before `asc_pos` inside `esds`.
    let esds_start = *size_offsets.last().expect("esds");
    let mut out = mp4.to_vec();

    // Update box sizes.
    for offset in size_offsets {
        let old = u32::from_be_bytes([out[offset], out[offset + 1], out[offset + 2], out[offset + 3]]);
        let updated = (i64::from(old) + delta) as u32;
        out[offset..offset + 4].copy_from_slice(&updated.to_be_bytes());
    }

    // Update the three single-byte descriptor lengths inside esds (tags 0x03, 0x04, 0x05).
    for tag in [0x03u8, 0x04, 0x05] {
        if let Some(rel) = out[esds_start + 12..asc_pos].iter().position(|&b| b == tag) {
            let mut idx = esds_start + 12 + rel + 1;
            while idx < asc_pos && (out[idx] & 0x80) != 0 {
                idx += 1;
            }
            if idx < asc_pos {
                out[idx] = (i64::from(out[idx]) + delta) as u8;
            }
        }
    }

    // Splice new ASC bytes in place of old ASC bytes.
    out.splice(asc_pos..asc_pos + old_asc.len(), new_asc.iter().copied());
    out
}

/// Walks FLAC metadata blocks from byte 4 (`fLaC`) and returns the byte offset of the first audio frame.
fn flac_audio_offset(buf: &[u8]) -> Option<usize> {
    if !buf.starts_with(b"fLaC") {
        return None;
    }
    let mut pos = 4;
    while pos + 4 <= buf.len() {
        let is_last = (buf[pos] & 0x80) != 0;
        let len = ((buf[pos + 1] as usize) << 16) | ((buf[pos + 2] as usize) << 8) | (buf[pos + 3] as usize);
        pos += 4 + len;
        if is_last {
            return Some(pos);
        }
    }
    None
}

fn collect_enclosing_boxes(buf: &[u8], start: usize, end: usize, target: usize, out: &mut Vec<usize>) {
    let mut pos = start;
    while pos + 8 <= end {
        let size = u32::from_be_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
        if size < 8 || pos + size > end {
            break;
        }
        let kind = &buf[pos + 4..pos + 8];
        if target >= pos && target < pos + size {
            out.push(pos);
            let child_start = match kind {
                b"moov" | b"trak" | b"edts" | b"mdia" | b"minf" | b"stbl" => pos + 8,
                b"stsd" => pos + 16,
                b"mp4a" => pos + 36,
                _ => return,
            };
            collect_enclosing_boxes(buf, child_start, pos + size, target, out);
            return;
        }
        pos += size;
    }
}

#[test]
fn a_download_that_stopped_is_called_incomplete() {
    let whole = include_bytes!("made/clicks.m4a");
    // The list of pieces is at the end of this file, so half of it holds sound that nobody can find.
    let path = temp_file("stopped.m4a");
    fs::write(&path, &whole[..whole.len() / 2]).expect("write");
    let problem = open(&path).unwrap_err();
    let _ = fs::remove_file(&path);
    assert!(matches!(&problem, Problem::Unreadable(why) if why.contains("isn't complete")), "{problem:?}");
}

#[test]
fn a_wav_that_sox_sent_through_a_pipe_is_whole() {
    let sound: Vec<u8> = (0..4000_u32).flat_map(|i| (i as i16).to_le_bytes()).collect();
    let mut wav = fs::read(write_wav("sox_base.wav", 1, 1, 44_100, 16, &sound)).expect("read");
    wav[4..8].copy_from_slice(&0x7fff_f024_u32.to_le_bytes());
    wav[40..44].copy_from_slice(&0x7fff_f000_u32.to_le_bytes());
    let path = temp_file("sox_pipe.wav");
    fs::write(&path, &wav).expect("write");
    let (track, outcome) = open(&path).expect("open").wait();
    let _ = fs::remove_file(&path);
    assert_eq!((track.len(), outcome), (Some(4000), Outcome::default()));
}
