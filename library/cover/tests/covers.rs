//! Covers in each kind of file, and files that were made to do harm.

use decks_cover::{MOST_BYTES, read, squares};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct File(PathBuf);

impl File {
    fn new(name: &str, bytes: &[u8]) -> File {
        let path = std::env::temp_dir().join(format!("decks-cover-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        File(path)
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0_u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { crc >> 1 ^ 0xedb8_8320 } else { crc >> 1 })
    })
}

fn chunk(name: &[u8; 4], inside: &[u8]) -> Vec<u8> {
    let named = [name, inside].concat();
    [&(inside.len() as u32).to_be_bytes()[..], &named, &crc(&named).to_be_bytes()].concat()
}

fn head(wide: u32, high: u32) -> Vec<u8> {
    let mut head = b"\x89PNG\r\n\x1a\n".to_vec();
    head.extend(chunk(b"IHDR", &[&wide.to_be_bytes()[..], &high.to_be_bytes(), &[8, 6, 0, 0, 0]].concat()));
    head
}

fn png(wide: u32, high: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, wide, high);
    encoder.set_color(png::ColorType::Rgba);
    let pixels: Vec<u8> =
        (0..high).flat_map(|y| (0..wide).map(move |x| (x, y))).flat_map(|(x, y)| pixel(x, y)).collect();
    encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    bytes
}

fn plain(colour: [u8; 3]) -> Vec<u8> {
    png(32, 32, |_, _| [colour[0], colour[1], colour[2], 255])
}

const RED: [u8; 3] = [200, 10, 20];
const BLUE: [u8; 3] = [10, 20, 200];

fn flac(pictures: &[(u32, &[u8])]) -> Vec<u8> {
    let mut file = b"fLaC\x00\x00\x00\x22".to_vec();
    file.extend([0; 34]);
    for (at, (kind, picture)) in pictures.iter().enumerate() {
        let mut inside = kind.to_be_bytes().to_vec();
        inside.extend(9_u32.to_be_bytes());
        inside.extend(b"image/png");
        inside.extend(3_u32.to_be_bytes());
        inside.extend(b"abc");
        inside.extend([0; 16]);
        inside.extend((picture.len() as u32).to_be_bytes());
        inside.extend(*picture);
        file.push(if at + 1 == pictures.len() { 0x86 } else { 6 });
        file.extend(&(inside.len() as u32).to_be_bytes()[1..]);
        file.extend(inside);
    }
    file
}

fn seven(size: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| (size >> shift & 0x7f) as u8)
}

/// Every `ff` gets a zero behind it, where the sound could begin otherwise.
fn escaped(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().flat_map(|byte| if *byte == 0xff { vec![0xff, 0] } else { vec![*byte] }).collect()
}

fn id3(version: u8, wide: bool, escape: bool, pictures: &[(u8, &[u8])]) -> Vec<u8> {
    let mut frames = Vec::new();
    let mut frame = |name: &[u8], inside: Vec<u8>, escape: bool| {
        let inside = if escape && version == 4 { escaped(&inside) } else { inside };
        frames.extend(if version == 2 { &name[..3] } else { name });
        match version {
            2 => frames.extend(&(inside.len() as u32).to_be_bytes()[1..]),
            3 => frames.extend((inside.len() as u32).to_be_bytes()),
            _ => frames.extend(seven(inside.len())),
        }
        if version > 2 {
            frames.extend([0, if escape && version == 4 { 2 } else { 0 }]);
        }
        frames.extend(inside);
    };
    frame(if version == 2 { b"TT2 " } else { b"TIT2" }, b"\x03A title".to_vec(), false);
    for (kind, picture) in pictures {
        let mut inside = vec![if wide { 1 } else { 0 }];
        inside.extend(if version == 2 { &b"PNG"[..] } else { b"image/png\0" });
        inside.push(*kind);
        inside.extend(if wide { &b"\xff\xfea\0b\0\0\0"[..] } else { b"about\0" });
        inside.extend(*picture);
        frame(if version == 2 { b"PIC " } else { b"APIC" }, inside, escape);
    }
    if escape && version < 4 {
        frames = escaped(&frames);
    }
    // Empty room at the end, as most programs leave it.
    frames.extend([0; 40]);
    let flags = if escape { 0x80 } else { 0 };
    [&[b'I', b'D', b'3', version, 0, flags][..], &seven(frames.len()), &frames, &[0xff, 0xfb, 0x90, 0]].concat()
}

fn atom(name: &[u8; 4], inside: &[u8]) -> Vec<u8> {
    [&(inside.len() as u32 + 8).to_be_bytes()[..], name, inside].concat()
}

fn m4a(picture: &[u8]) -> Vec<u8> {
    let data = atom(b"data", &[&[0, 0, 0, 14, 0, 0, 0, 0], picture].concat());
    let list =
        atom(b"ilst", &[atom(b"\xa9nam", &atom(b"data", b"\0\0\0\x01\0\0\0\0Name")), atom(b"covr", &data)].concat());
    let meta = atom(b"meta", &[&[0; 4][..], &atom(b"hdlr", &[0; 25]), &list].concat());
    let moov = atom(b"moov", &[atom(b"trak", &[1; 100]), atom(b"udta", &meta)].concat());
    [atom(b"ftyp", b"M4A \0\0\0\0"), atom(b"mdat", &[7; 5000]), moov].concat()
}

fn boxed(kind: &[u8; 4], what: &[u8; 4], name: &[u8; 4], number: fn(u32) -> [u8; 4], tags: &[u8]) -> Vec<u8> {
    let mut inside = what.to_vec();
    for (name, part) in [(b"data", &[5; 999][..]), (name, tags)] {
        inside.extend(name);
        inside.extend(number(part.len() as u32));
        inside.extend(part);
        inside.extend(vec![0; part.len() % 2]);
    }
    [&kind[..], &number(inside.len() as u32), &inside].concat()
}

fn colour(name: &str, file: &[u8]) -> Option<[u8; 3]> {
    let file = File::new(name, file);
    let squares = read(&file.0, &[8])?;
    assert_eq!((squares[0].side, squares[0].rgba.len()), (8, 256));
    squares[0].rgba.first_chunk().copied()
}

#[test]
fn each_kind_of_file_has_its_cover() {
    let red = plain(RED);
    for version in [2, 3, 4] {
        for wide in [false, true] {
            for escape in [false, true] {
                let file = id3(version, wide, escape, &[(3, &red)]);
                assert_eq!(colour("a.mp3", &file), Some(RED), "{version} {wide} {escape}");
            }
        }
    }
    let tags = id3(3, false, false, &[(0, &red)]);
    assert_eq!(colour("a.flac", &flac(&[(3, &red)])), Some(RED));
    // Some programs put the tags of an MP3 in front of a FLAC.
    let mut both = id3(4, false, false, &[]);
    both.truncate(both.len() - 4);
    both.extend(flac(&[(0, &red)]));
    assert_eq!(colour("b.flac", &both), Some(RED));
    assert_eq!(colour("a.m4a", &m4a(&red)), Some(RED));
    assert_eq!(colour("a.wav", &boxed(b"RIFF", b"WAVE", b"id3 ", u32::to_le_bytes, &tags)), Some(RED));
    assert_eq!(colour("a.aiff", &boxed(b"FORM", b"AIFF", b"ID3 ", u32::to_be_bytes, &tags)), Some(RED));
    assert_eq!(colour("no.flac", &flac(&[])), None);
    assert_eq!(colour("no.mp3", &id3(3, false, false, &[])), None);
}

#[test]
fn the_front_cover_comes_first() {
    let (red, blue) = (plain(RED), plain(BLUE));
    assert_eq!(colour("front.flac", &flac(&[(4, &red), (0, &red), (3, &blue)])), Some(BLUE));
    assert_eq!(colour("other.flac", &flac(&[(4, &red), (0, &blue)])), Some(RED));
    assert_eq!(colour("front.mp3", &id3(3, false, false, &[(4, &red), (3, &blue)])), Some(BLUE));
}

#[test]
fn a_smaller_picture_is_the_average_of_the_larger_one() {
    // Lines of one pixel, black and white, become grey, and not black or white.
    let lines = png(300, 300, |x, _| if x % 2 == 0 { [0, 0, 0, 255] } else { [255, 255, 255, 255] });
    let small = &squares(&lines, &[50]).unwrap()[0];
    assert!(small.rgba.iter().enumerate().all(|(at, value)| if at % 4 == 3 {
        *value == 255
    } else {
        value.abs_diff(128) < 2
    }));
    // A slope stays a slope: no stairs, and the same all over, also when the sizes don't fit into each other.
    let slope = png(256, 256, |x, y| [x as u8, y as u8, 0, 255]);
    let all = squares(&slope, &[100, 37, 1000]).unwrap();
    assert_eq!(all.iter().map(|one| one.side).collect::<Vec<_>>(), [100, 37, 256]);
    for one in &all[..2] {
        for (at, pixel) in one.rgba.chunks(4).enumerate() {
            let right = |place: usize| (place as f64 + 0.5) * 256.0 / one.side as f64 - 0.5;
            let (x, y) = (right(at % one.side), right(at / one.side));
            assert!(
                (f64::from(pixel[0]) - x).abs() < 1.2 && (f64::from(pixel[1]) - y).abs() < 1.2,
                "{pixel:?} {x} {y}"
            );
        }
    }
    assert_eq!(all[2].rgba[..8], [0, 0, 0, 255, 1, 0, 0, 255]);
}

#[test]
fn the_middle_of_a_wide_or_high_picture_counts() {
    let edge = |place: u32| if (100..200).contains(&place) { [9, 200, 9, 255] } else { [255, 0, 0, 255] };
    for picture in [png(300, 100, |x, _| edge(x)), png(100, 300, |_, y| edge(y))] {
        let square = &squares(&picture, &[640]).unwrap()[0];
        assert_eq!(square.side, 100);
        assert!(square.rgba.chunks(4).all(|pixel| pixel == [9, 200, 9, 255]));
    }
    // What can't be seen has no colour that shines through at the edges.
    let half = png(4, 4, |x, _| if x < 2 { [255, 255, 255, 0] } else { [10, 20, 30, 255] });
    let one = &squares(&half, &[1]).unwrap()[0];
    assert_eq!(one.rgba, [10, 20, 30, 128]);
}

#[test]
fn lies_and_bombs_are_no_cover() {
    let quick = |name: &str, picture: &[u8]| {
        let begun = Instant::now();
        assert!(squares(picture, &[640, 96]).is_none(), "{name}");
        assert!(begun.elapsed() < Duration::from_secs(2), "{name}: {:?}", begun.elapsed());
    };
    quick("nothing", b"");
    quick("no picture", b"GIF89a and more");
    // It says 60000 x 60000, and is small.
    quick("a huge head", &[head(60_000, 60_000), chunk(b"IDAT", &[0; 100]), chunk(b"IEND", b"")].concat());
    quick("a long head", &[head(6_001, 1), chunk(b"IDAT", &[0; 100]), chunk(b"IEND", b"")].concat());
    quick("no pixels", &[head(0, 0), chunk(b"IEND", b"")].concat());
    quick("only a head", &head(100, 100));
    let whole = plain(RED);
    for length in [9, 30, 50, whole.len() / 2, whole.len() - 30] {
        quick("cut", &whole[..length]);
    }
    let jpeg = |wide: u16, high: u16, kind: u8| {
        let mut file = vec![0xff, 0xd8, 0xff, kind, 0, 17, 8];
        file.extend(high.to_be_bytes());
        file.extend(wide.to_be_bytes());
        file.extend([3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0, 0xff, 0xda, 0, 12, 3, 1, 0, 2, 0, 3, 0, 0, 63, 0]);
        file
    };
    quick("a huge JPEG", &jpeg(60_000, 60_000, 0xc0));
    // Allowed by its size, but it would need 320 MB.
    quick("a rough JPEG", &jpeg(6_000, 6_000, 0xc2));
    quick("an empty JPEG", &jpeg(5_000, 5_000, 0xc0));
    let zeros = File::new("zeros.mp3", &vec![0; 100_000_000]);
    assert!(read(&zeros.0, &[96]).is_none());
    let mut large = whole.clone();
    large.resize(MOST_BYTES + 1, 0);
    quick("too long", &large);
}

/// 4 GB of zeros, packed by hand: a small piece that says "the same again, 258 times", over and over.
#[test]
fn a_png_that_unpacks_to_gigabytes_takes_neither_time_nor_memory() {
    // Fixed codes: one zero, then "258 bytes, from 1 back" as often as it fits.
    let mut bits = vec![1_u8, 1, 0];
    let zero = [0, 0, 1, 1, 0, 0, 0, 0];
    let again = [1, 1, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0];
    bits.extend(zero);
    let mut packed = vec![0x78, 0x01];
    let mut byte = (0_u8, 0);
    let add = |bit: u8, byte: &mut (u8, u32), packed: &mut Vec<u8>| {
        byte.0 |= bit << byte.1;
        byte.1 += 1;
        if byte.1 == 8 {
            packed.push(byte.0);
            *byte = (0, 0);
        }
    };
    bits.iter().for_each(|bit| add(*bit, &mut byte, &mut packed));
    while packed.len() < 15_000_000 {
        again.iter().for_each(|bit| add(*bit, &mut byte, &mut packed));
    }
    let bomb = |name: &[u8; 4], front: &[u8]| {
        let inside = [front, &packed].concat();
        [head(64, 64), chunk(name, &inside), chunk(b"IDAT", &packed[..60_000]), chunk(b"IEND", b"")].concat()
    };
    for (name, front) in [(b"IDAT", &b""[..]), (b"iCCP", b"a\0\0"), (b"zTXt", b"a\0\0"), (b"iTXt", b"a\0\x01\0\0\0")] {
        let before = most_memory();
        let begun = Instant::now();
        // It may be a picture, because its first pixels are right.
        let _ = squares(&bomb(name, front), &[640, 96]);
        let more = most_memory().saturating_sub(before);
        println!("{}: {:?}, {more} MB more", String::from_utf8_lossy(name), begun.elapsed());
        assert!(begun.elapsed() < Duration::from_secs(3) && more < 200);
    }
}

/// The most memory that this program had until now, in MB.
fn most_memory() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:")).unwrap_or_default();
    line.trim().trim_end_matches(" kB").parse().unwrap_or(0) / 1000
}

#[test]
fn random_damage_never_does_harm() {
    let picture = png(120, 90, |x, y| [(x * 2) as u8, (y * 2) as u8, (x * y) as u8, 255]);
    let mut files = vec![
        ("d.flac", flac(&[(4, &picture), (3, &picture)])),
        ("d.m4a", m4a(&picture)),
        ("d.wav", boxed(b"RIFF", b"WAVE", b"id3 ", u32::to_le_bytes, &id3(3, true, false, &[(3, &picture)]))),
    ];
    for version in [2, 3, 4] {
        files.push(("d.mp3", id3(version, version == 3, version != 3, &[(0, &picture), (3, &picture)])));
    }
    let mut dice = 7_u64;
    let mut throw = |end: usize| {
        dice = dice.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        (dice >> 33) as usize % end.max(1)
    };
    let (begun, mut tries, mut found) = (Instant::now(), 0, 0);
    while begun.elapsed() < Duration::from_secs(4) {
        let (name, whole) = &files[throw(files.len())];
        let mut hurt = whole.clone();
        for _ in 0..1 + throw(6) {
            // Half of them in the first bytes, where the lengths are.
            let end = if throw(2) == 0 { hurt.len().min(200) } else { hurt.len() };
            let at = throw(end);
            hurt[at] = [0, 0xff, 0x7f, throw(256) as u8][throw(4)];
        }
        if throw(5) == 0 {
            hurt.truncate(throw(whole.len()));
        }
        let hurt = File::new(name, &hurt);
        found += usize::from(read(&hurt.0, &[640, 96]).is_some());
        tries += 1;
    }
    println!("{tries} damaged files, {found} still had a cover");
    assert!(tries > 100 && found > 0 && found < tries);
}

#[test]
fn a_pipe_and_a_folder_are_no_music() {
    let pipe = std::env::temp_dir().join(format!("decks-cover-{}.pipe", std::process::id()));
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    assert!(read(&pipe, &[96]).is_none() && read(&std::env::temp_dir(), &[96]).is_none());
    std::fs::remove_file(&pipe).unwrap();
    assert!(read("nowhere.mp3".as_ref(), &[96]).is_none());
}
