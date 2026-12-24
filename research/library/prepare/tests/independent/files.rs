//! Rules 12, 13 and 25: who a file is.

use crate::common::{Folder, Rng, chunk, info, song, wav};
use library_prepare::{Identity, identify};
use library_types::AudioId;
use std::fs;
use std::path::Path;

const NAMES: [&str; 4] = ["Nächte 夜", "Zorvane's Élan", "Ночь", "Tekk"];

fn sound(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../engine/decode/tests/files");
    fs::read(folder.join(name)).unwrap()
}

/// Four bytes with 7 bits in each, as ID3 writes a length.
fn sevens(number: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| (number >> shift & 127) as u8)
}

/// Tags of ID3v2.4 with a picture of this many bytes.
fn id3(names: [&str; 4], picture: usize) -> Vec<u8> {
    let frame = |name: &str, bytes: &[u8]| [name.as_bytes(), &sevens(bytes.len()), &[0, 0], bytes].concat();
    let mut frames = vec![];
    for (name, text) in ["TIT2", "TPE1", "TALB", "TCON"].iter().zip(names) {
        frames.extend(frame(name, &[&[3], text.as_bytes()].concat()));
    }
    if picture > 0 {
        // Bytes that look like the start of an MP3 frame.
        let bytes = [0xff, 0x00].repeat(picture / 2);
        frames.extend(frame("APIC", &[b"\x03image/jpeg\0\x03\0".as_slice(), &bytes].concat()));
    }
    frames.extend([0; 100]);
    [b"ID3\x04\0\0".as_slice(), &sevens(frames.len()), &frames].concat()
}

/// The old tags of 128 bytes at the end of a file.
fn id3v1(title: &str) -> Vec<u8> {
    let mut all = b"TAG".to_vec();
    all.extend(title.as_bytes());
    all.resize(128, 0);
    all
}

fn flac(bytes: &[u8], names: [&str; 4], picture: usize) -> Vec<u8> {
    let mut at = 4;
    let first = bytes[at..at + 38].to_vec();
    loop {
        let (kind, long) = (bytes[at], u32::from_be_bytes([0, bytes[at + 1], bytes[at + 2], bytes[at + 3]]));
        at += 4 + long as usize;
        if kind & 128 != 0 {
            break;
        }
    }
    let block = |kind: u8, bytes: &[u8]| [&[kind], &(bytes.len() as u32).to_be_bytes()[1..], bytes].concat();
    let text = |text: &str| [&(text.len() as u32).to_le_bytes(), text.as_bytes()].concat();
    let mut comments = [text("made up"), 4u32.to_le_bytes().to_vec()].concat();
    for (name, value) in ["TITLE", "ARTIST", "ALBUM", "GENRE"].iter().zip(names) {
        comments.extend(text(&format!("{name}={value}")));
    }
    let mut art = [3u32.to_be_bytes(), 9u32.to_be_bytes()].concat();
    art.extend(b"image/png\0\0\0\0");
    art.extend([0; 16]);
    art.extend((picture as u32).to_be_bytes());
    art.extend(vec![0xff; picture]);
    let last = block(0x80 | 1, &[0; 9]);
    [b"fLaC".to_vec(), first, block(4, &comments), block(6, &art), last, bytes[at..].to_vec()].concat()
}

fn atom(name: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
    [&(bytes.len() as u32 + 8).to_be_bytes(), name.as_slice(), bytes].concat()
}

/// Other tags for a file that `ffmpeg` made: `moov` is its last atom, and `udta` the last one in there. With `first`,
/// `moov` goes before the sound, as programs do for the web.
fn m4a(bytes: &[u8], names: [&str; 4], first: bool) -> Vec<u8> {
    let find = |name: &[u8]| bytes.windows(4).rposition(|four| four == name).unwrap() - 4;
    let (sound, moov, udta) = (find(b"mdat"), find(b"moov"), find(b"udta"));
    let mut list = vec![];
    for (name, text) in [b"\xa9nam", b"\xa9ART", b"\xa9alb", b"\xa9gen"].into_iter().zip(names) {
        list.extend(atom(name, &atom(b"data", &[&[0, 0, 0, 1, 0, 0, 0, 0], text.as_bytes()].concat())));
    }
    let mut kind = vec![0; 8];
    kind.extend(b"mdirappl");
    kind.extend([0; 9]);
    let meta = [vec![0; 4], atom(b"hdlr", &kind), atom(b"ilst", &list)].concat();
    let mut inside = [&bytes[moov + 8..udta], &atom(b"udta", &atom(b"meta", &meta))].concat();
    if first {
        let long = inside.len() as u32 + 8;
        let at = inside.windows(4).position(|four| four == b"stco").unwrap() + 12;
        let old = u32::from_be_bytes(inside[at..at + 4].try_into().unwrap());
        inside[at..at + 4].copy_from_slice(&(old + long).to_be_bytes());
        [&bytes[..sound], &atom(b"moov", &inside), &bytes[sound..moov]].concat()
    } else {
        [&bytes[..moov], &atom(b"moov", &inside)].concat()
    }
}

fn aiff(bytes: &[u8], extra: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let mut all = bytes[8..].to_vec();
    for (name, bytes) in extra {
        assert!(bytes.len() % 2 == 0);
        all.extend([name.as_slice(), &(bytes.len() as u32).to_be_bytes(), bytes].concat());
    }
    [b"FORM".as_slice(), &(all.len() as u32).to_be_bytes(), &all].concat()
}

/// Where the frames of an ADTS file begin. Each one has 7 bytes of header, and then packed sound.
fn adts(bytes: &[u8]) -> Vec<usize> {
    let mut all = vec![];
    let mut at = 0;
    while at + 7 <= bytes.len() {
        all.push(at);
        at += usize::from(bytes[at + 3] & 3) << 11 | usize::from(bytes[at + 4]) << 3 | usize::from(bytes[at + 5]) >> 5;
    }
    all
}

fn who(folder: &Folder, name: &str, bytes: &[u8]) -> Result<Identity, String> {
    let file = folder.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, bytes).unwrap();
    identify(&file)
}

/// Rule 12: new tags, a new picture, a new name or another folder don't change who a song is.
#[test]
fn tags_and_names_change_nothing() {
    let folder = Folder::new("tags");
    let mp3 = sound("mp3_xing.mp3");
    let bare = &mp3[44..];
    let raw = sound("mp3_noxing.mp3");
    let aac = sound("aac_adts.aac");
    let four = |bytes: &[u8]| -> Vec<Vec<u8>> {
        vec![
            bytes.to_vec(),
            [id3(NAMES, 0), bytes.to_vec()].concat(),
            [id3(NAMES, 300_000), bytes.to_vec(), id3v1("Old")].concat(),
            [bytes.to_vec(), id3v1("Old")].concat(),
        ]
    };
    let raw_start = raw.windows(2).position(|two| two[0] == 0xff && two[1] & 0xe0 == 0xe0).unwrap();
    let samples: Vec<i16> = (0..5000).map(|i| (i * 7 % 3000) as i16).collect();
    let wide = {
        let mut bytes = wav(44_100, &samples, &[], &[]);
        // A `JUNK` chunk in front of everything else.
        bytes.splice(12..12, chunk(b"JUNK", &[0; 28]));
        let long = bytes.len() as u32 - 8;
        bytes[4..8].copy_from_slice(&long.to_le_bytes());
        bytes
    };
    let (flac16, m4a_aac, m4a_alac, aiff16) =
        (sound("flac_s16.flac"), sound("aac_m4a.m4a"), sound("alac_s16.m4a"), sound("aiff_s16.aiff"));
    let kinds: Vec<(&str, Vec<Vec<u8>>)> = vec![
        ("mp3", four(bare)),
        ("mp3", four(&raw[raw_start..])),
        ("aac", vec![aac.clone(), [id3(NAMES, 5000), aac].concat()]),
        ("flac", vec![flac16.clone(), flac(&flac16, NAMES, 10), flac(&flac16, ["a", "b", "c", "d"], 70_000)]),
        ("m4a", vec![m4a_aac.clone(), m4a(&m4a_aac, NAMES, false), m4a(&m4a_aac, NAMES, true)]),
        ("m4a", vec![m4a_alac.clone(), m4a(&m4a_alac, NAMES, false), m4a(&m4a_alac, NAMES, true)]),
        (
            "aiff",
            vec![
                aiff16.clone(),
                aiff(&aiff16, &[(b"NAME", b"Nothing!")]),
                aiff(&aiff16, &[(b"ID3 ", &id3(["ab", "cd", "ef", "gh"], 0))]),
            ],
        ),
        (
            "wav",
            vec![
                wav(44_100, &samples, &[], &[]),
                wav(44_100, &samples, &info(NAMES), &[]),
                wav(44_100, &samples, &[], &info(NAMES)),
                wide,
            ],
        ),
    ];
    let mut wrong = vec![];
    for (number, (ending, versions)) in kinds.iter().enumerate() {
        let mut first: Option<AudioId> = None;
        for (version, bytes) in versions.iter().enumerate() {
            let name = format!("{number}/{version}/Ä {version}.{ending}");
            match who(&folder, &name, bytes) {
                Err(why) => wrong.push(format!("{ending} {number}, version {version}: {why}")),
                Ok(got) if *first.get_or_insert(got.id) != got.id => {
                    wrong.push(format!("{ending} {number}, version {version}: another song"));
                }
                Ok(_) => {}
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn tags_are_read() {
    let folder = Folder::new("read");
    let files = [
        ("a.mp3", [id3(NAMES, 100), sound("mp3_noxing.mp3")].concat()),
        ("a.flac", flac(&sound("flac_s16.flac"), NAMES, 10)),
        ("a.m4a", m4a(&sound("aac_m4a.m4a"), NAMES, false)),
        ("b.m4a", m4a(&sound("alac_s16.m4a"), NAMES, true)),
        ("a.wav", wav(44_100, &[5; 1000], &info(NAMES), &[])),
    ];
    for (name, bytes) in files {
        let got = who(&folder, name, &bytes).unwrap();
        assert_eq!([&*got.title, &*got.artist, &*got.album, &*got.genre], NAMES, "{name}");
    }
    // Without a title it is the name without the ending, and the rest is empty.
    let got = who(&folder, "Zor. Vane é.wav", &wav(8_000, &[5; 16_000], &[], &[])).unwrap();
    assert_eq!((&*got.title, &*got.artist, &*got.album, &*got.genre), ("Zor. Vane é", "", "", ""));
    assert!((got.seconds - 1.0).abs() < 1e-6, "{}", got.seconds);
    for (name, seconds) in
        [("mp3_xing.mp3", 0.5), ("aac_m4a.m4a", 0.5), ("flac_s16.flac", 0.15), ("alac_s16.m4a", 0.15)]
    {
        let got = who(&folder, name, &sound(name)).unwrap().seconds;
        assert!((got - seconds).abs() < 0.06, "{name}: {got} s");
    }
}

/// Rule 12: one other piece of sound makes another song.
#[test]
fn any_other_sound_is_another_song() {
    let folder = Folder::new("sound");
    let mut wrong = vec![];
    let m4a_aac = sound("aac_m4a.m4a");
    // Where the packed sound is in each file.
    let files = [
        ("mp3_xing.mp3", 0x1cd, 0),
        ("mp3_noxing.mp3", 100, 0),
        ("aac_adts.aac", 0, 0),
        ("aac_m4a.m4a", 44, m4a_aac.len() - 9169),
        ("flac_s16.flac", 8286, 0),
        ("flac_96k.flac", 9000, 0),
        ("aiff_s16.aiff", 54, 0),
        ("wav_s16.wav", 100, 0),
        ("wav_s24.wav", 200, 0),
    ];
    for (name, from, after) in files {
        let bytes = sound(name);
        let old = who(&folder, name, &bytes).unwrap().id;
        let to = bytes.len() - after;
        let mut rng = Rng(from as u64);
        let mut places: Vec<usize> = (0..400).map(|_| from + rng.below(to - from)).collect();
        places.extend([from, from + 1, to - 1, to - 2]);
        if name.ends_with(".aac") {
            // Bits in a header aren't packed sound. Damage there is another matter.
            let frames = adts(&bytes);
            places.retain(|at| frames.iter().all(|frame| !(*frame..frame + 7).contains(at)));
        }
        for at in places {
            let mut other = bytes.clone();
            other[at] ^= 1 << rng.below(8);
            if who(&folder, name, &other).is_ok_and(|got| got.id == old) {
                wrong.push(format!("{name}, byte {at} of {}, {:#x} became {:#x}", bytes.len(), bytes[at], other[at]));
            }
        }
        if after == 0 {
            for less in [4, 100, 5000] {
                if who(&folder, name, &bytes[..bytes.len() - less]).is_ok_and(|got| got.id == old) {
                    wrong.push(format!("{name}, without the last {less} bytes"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} times: {:#?}", wrong.len(), &wrong[..wrong.len().min(20)]);
}

/// The same numbers played faster, or as other channels, are other sounds.
#[test]
fn the_same_bytes_in_another_format() {
    let folder = Folder::new("format");
    let samples: Vec<i16> = (0..6000).map(|i| (i * 13 % 5000) as i16).collect();
    let stereo = wav(44_100, &samples, &[], &[]);
    let mut mono = stereo.clone();
    mono[22] = 1; // channels
    mono[28..32].copy_from_slice(&88_200u32.to_le_bytes()); // bytes per second
    mono[32] = 2; // bytes per frame
    let all = [stereo, mono, wav(48_000, &samples, &[], &[])];
    let ids: Vec<_> = all.iter().map(|bytes| who(&folder, "a.wav", bytes).unwrap().id).collect();
    assert!(ids[0] != ids[1], "stereo and mono");
    assert!(ids[0] != ids[2], "44.1 and 48 kHz");
    let aac = sound("aac_adts.aac");
    let mut faster = aac.clone();
    adts(&aac).iter().for_each(|at| faster[at + 2] = 0x4c);
    assert_eq!(aac[2], 0x50, "the test itself");
    let ids = [&aac, &faster].map(|bytes| who(&folder, "a.aac", bytes).unwrap().id);
    assert!(ids[0] != ids[1], "AAC with 44.1 and 48 kHz");
}

/// The checksum that LAME puts over the first 190 bytes of the frame.
fn crc(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |sum, byte| {
        (0..8).fold(sum ^ u16::from(*byte), |sum, _| if sum & 1 == 1 { sum >> 1 ^ 0xA001 } else { sum >> 1 })
    })
}

/// Rule 12: MP3 and AAC files say how much silence to leave out at the start. When that changes, every beat moves.
#[test]
fn another_silence_at_the_start_is_another_song() {
    let folder = Folder::new("silence");
    let mp3 = sound("mp3_xing.mp3");
    let frame = 44;
    let at = frame + 36 + 120 + 21;
    assert_eq!(mp3[frame + 190..frame + 192], crc(&mp3[frame..frame + 190]).to_be_bytes(), "the test itself");
    let mut other = mp3.clone();
    other[at] = 0x30; // 0x240 frames become 0x300.
    other[at + 1] &= 15;
    let sum = crc(&other[frame..frame + 190]).to_be_bytes();
    other[frame + 190..frame + 192].copy_from_slice(&sum);
    let ids = [&mp3, &other].map(|bytes| who(&folder, "a.mp3", bytes).unwrap().id);
    assert!(ids[0] != ids[1], "MP3");

    let m4a = sound("aac_m4a.m4a");
    let at = m4a.windows(4).position(|four| four == b"elst").unwrap() + 16;
    assert_eq!(m4a[at..at + 4], 1024u32.to_be_bytes(), "the test itself");
    let mut other = m4a.clone();
    other[at..at + 4].copy_from_slice(&2112u32.to_be_bytes());
    let ids = [&m4a, &other].map(|bytes| who(&folder, "a.m4a", bytes).unwrap().id);
    assert!(ids[0] != ids[1], "AAC");
}

/// Nothing panics, and nothing that isn't music becomes a song.
#[test]
fn damaged_files() {
    let folder = Folder::new("broken");
    let mut rng = Rng(12);
    for name in
        ["mp3_xing.mp3", "aac_adts.aac", "aac_m4a.m4a", "alac_s16.m4a", "flac_s16.flac", "aiff_s16.aiff", "wav_s16.wav"]
    {
        let bytes = sound(name);
        for _ in 0..300 {
            let mut other = bytes.clone();
            if rng.chance(40) {
                other.truncate(rng.below(bytes.len()));
            }
            for _ in 0..rng.below(4) {
                // Mostly in the first part, where the headers are.
                let end = if rng.chance(70) { other.len().min(200) } else { other.len() };
                if end > 0 {
                    other[rng.below(end)] = rng.next() as u8;
                }
            }
            let _ = who(&folder, name, &other);
        }
    }
    for (name, bytes) in
        [("empty.mp3", vec![]), ("text.mp3", b"not music at all ".repeat(500)), ("zero.wav", vec![0; 9000])]
    {
        assert!(who(&folder, name, &bytes).is_err(), "{name} is a song");
    }
    assert!(identify(&folder.join("nothing.mp3")).is_err());
    assert!(identify(&folder.music()).is_err());
}

fn tagged(number: i16, rate: u32, frames: usize, title: &str, artist: &str) -> Vec<u8> {
    wav(rate, &vec![number; 2 * frames], &info([title, artist, "", ""]), &[])
}

/// Rule 25.
#[test]
fn look_alikes_have_the_same_names_and_length() {
    let folder = Folder::new("alike");
    let rate = 8_000;
    let files = [
        ("a", tagged(1, rate, 40_000, "Zor", "Vane")),
        ("b", tagged(2, rate, 40_000, "Zor", "Vane")),
        ("a little longer", tagged(3, rate, 55_000, "Zor", "Vane")),
        ("too long", tagged(4, rate, 57_000, "Zor", "Vane")),
        ("another title", tagged(5, rate, 40_000, "Zor 2", "Vane")),
        ("another artist", tagged(6, rate, 40_000, "Zor", "Vanel")),
    ];
    let ids: Vec<_> =
        files.iter().map(|(name, bytes)| who(&folder, &format!("music/{name}.wav"), bytes).unwrap().id).collect();
    let mut master = folder.master();
    master.scan(&folder.music()).unwrap();
    let alike = |master: &library_prepare::Master, i: usize| crate::common::sorted(master.look_alikes(ids[i]).unwrap());
    let some = |all: &[usize]| crate::common::sorted(all.iter().map(|&i| ids[i]));
    assert_eq!(alike(&master, 0), some(&[1, 2]));
    assert_eq!(alike(&master, 2), some(&[0, 1, 3]));
    assert_eq!(alike(&master, 4), []);
    assert_eq!(alike(&master, 5), []);
    // Nothing is copied by the program.
    master.correct(ids[0], library_types::What::Key(None)).unwrap();
    let library = master.library().unwrap();
    assert_eq!(library.corrections.len(), 1);
    assert_eq!(library.shown(&[]).iter().filter(|shown| shown.key_by_owner).count(), 1);
    // The new file replaces the old one: the old one is still found.
    fs::remove_file(folder.music().join("a.wav")).unwrap();
    master.scan(&folder.music()).unwrap();
    assert_eq!(alike(&master, 1), some(&[0, 2]));
}

/// Rule 13, also when both files come at the same time and look different from outside.
#[test]
fn two_files_with_the_same_sound_are_one_song() {
    let folder = Folder::new("twice");
    let samples = [9; 900];
    fs::write(folder.music().join("a.wav"), wav(44_100, &samples, &info(NAMES), &[])).unwrap();
    fs::write(folder.music().join("b.wav"), wav(44_100, &samples, &[], &[])).unwrap();
    fs::write(folder.music().join("c.wav"), song(3)).unwrap();
    let mut master = folder.master();
    assert_eq!(master.scan(&folder.music()).unwrap().new.len(), 2);
    let beats = crate::common::Fake::good("beats", 1);
    crate::common::prepare(&mut master, &[&beats], 8);
    assert_eq!(beats.ran(), [3, 9]);
    assert_eq!(master.library().unwrap().songs.len(), 2);
    // One of the two may go.
    for (go, stay) in [("a.wav", "b.wav"), ("b.wav", "a.wav")] {
        fs::rename(folder.music().join(go), folder.join("away")).unwrap();
        let scan = master.scan(&folder.music()).unwrap();
        assert_eq!((scan.new.len(), scan.gone.len()), (0, 0));
        let places: Vec<_> = master.library().unwrap().songs.into_iter().map(|song| song.place).collect();
        assert!(places.contains(&stay.to_string()) && places.len() == 2, "{places:?}");
        fs::rename(folder.join("away"), folder.music().join(go)).unwrap();
        master.scan(&folder.music()).unwrap();
    }
}
