//! Files that lie, names that break, and far too many of everything.
use crate::robot::{Robot, Seen};
use crate::sounds::{folder, head, kicks, put, text, wav};
use std::fs;
use std::io::Write;
use std::path::Path;

/// Loads what is chosen, and waits until the screen has made up its mind: the song is on the deck, or it was refused.
fn outcome(robot: &mut Robot) -> (Seen, bool) {
    let before = robot.state().at("/deck/load").as_i64().unwrap_or(0);
    let plays = robot.state().plays();
    if plays {
        robot.all(&["down knob", "wait 400", "up knob", "wait 350"]);
    }
    robot.say("tap knob");
    for _ in 0..40 {
        robot.wait(100);
        let seen = robot.state();
        if seen.at("/coming").is_null() {
            let landed = seen.at("/deck/load").as_i64().unwrap_or(0) > before;
            assert!(landed || !seen.at("/refused").is_null(), "nothing was said\n{}", robot.story());
            return (seen, landed);
        }
    }
    panic!("it loads for ever\n{}", robot.story());
}

/// The same sound as in the WAV files, as an AIFF that says it has so many sides.
fn aiff(sides: u16, seconds: f64) -> Vec<u8> {
    let mut data = kicks(44_100, seconds);
    data.as_chunks_mut::<2>().0.iter_mut().for_each(|sample| sample.reverse());
    let mut file = b"FORM".to_vec();
    file.extend((data.len() as u32 + 46).to_be_bytes());
    file.extend(b"AIFFCOMM\0\0\0\x12");
    file.extend(sides.to_be_bytes());
    file.extend((data.len() as u32 / 2 / u32::from(sides)).to_be_bytes());
    // 16 bits, and 44,100 in the 80 bits that an AIFF has for it.
    file.extend(b"\0\x10\x40\x0e\xac\x44\0\0\0\0\0\0SSND");
    file.extend((data.len() as u32 + 8).to_be_bytes());
    file.extend([0; 8]);
    [file, data].concat()
}

fn sparse(path: &Path, head: &[u8], length: u64) {
    let mut file = fs::File::create(path).expect("a file");
    file.write_all(head).expect("its head");
    file.set_len(head.len() as u64 + length).expect("its length");
}

/// D3, D9, P5: files that lie. Each is refused or plays, the screen always says which, and the music goes on.
#[test]
fn files_that_lie() {
    let dir = folder("lies");
    put(&dir, "00 good.wav", &wav(200.0));
    let good = wav(5.0);
    let data = kicks(44_100, 5.0);
    let with = |at: usize, bytes: &[u8]| {
        let mut file = good.clone();
        file[at..at + bytes.len()].copy_from_slice(bytes);
        file
    };
    let bad: Vec<(&str, Vec<u8>)> = vec![
        ("nothing.mp3", vec![]),
        ("one byte.flac", vec![0]),
        ("only a head.wav", head(44_100, 0)),
        ("one frame.wav", [head(44_100, 2), vec![1, 2]].concat()),
        ("half a frame.wav", [head(44_100, 2), vec![1]].concat()),
        ("cut in the head.wav", good[..30].to_vec()),
        ("cut in the middle.wav", good[..good.len() / 2 + 1].to_vec()),
        ("says more.wav", [head(44_100, u32::MAX), data.clone()].concat()),
        ("says much more.wav", [head(44_100, 400_000_000), data.clone()].concat()),
        ("says less.wav", [head(44_100, 1000), data.clone()].concat()),
        ("says nothing.wav", [head(44_100, 0), data.clone()].concat()),
        ("no rate.wav", with(24, &[0; 4])),
        ("rate 1.wav", with(24, &1_u32.to_le_bytes())),
        ("rate without end.wav", with(24, &u32::MAX.to_le_bytes())),
        ("no sides.wav", with(22, &[0, 0])),
        ("many sides.wav", with(22, &[255, 255])),
        ("many sides.aif", aiff(65_535, 5.0)),
        ("one side.aif", aiff(1, 5.0)),
        ("cut in the middle.aif", aiff(1, 5.0)[..220_000].to_vec()),
        ("no bits.wav", with(34, &[0, 0])),
        ("thirteen bits.wav", with(34, &[13, 0])),
        ("another format.wav", with(20, &[0x55, 0])),
        ("a wave called.mp3", good.clone()),
        ("a wave called.flac", good.clone()),
        ("words.mp3", "This is a letter to my mother.\n".repeat(20_000).into_bytes()),
        ("zeros.mp3", vec![0; 3_000_000]),
        ("sync words.mp3", [0xff, 0xfb, 0x90, 0x64].repeat(200_000)),
        ("only flac.flac", b"fLaC".to_vec()),
        ("noise.m4a", (0..2_000_000_u64).map(|n| (n.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 56) as u8).collect()),
    ];
    for (name, bytes) in &bad {
        put(&dir, name, bytes);
    }
    let mut robot = Robot::start(&["--folder", &text(&dir)]);
    robot.wait(300);
    robot.lists();
    robot.say("turn -50");
    let (seen, landed) = outcome(&mut robot);
    assert!(landed && seen.text("/deck/track/title") == "00 good");
    robot.all(&["tap play", "wait 500"]);
    let mut told = Vec::new();
    for n in 1..=bad.len() {
        robot.lists();
        robot.all(&["turn -50", &format!("turn {n}"), "wait 50"]);
        let title = robot.state().text("/list/song/title").to_owned();
        let (seen, landed) = outcome(&mut robot);
        let long = seen.number("/deck/length");
        told.push(format!("{title}: {}", if landed { format!("{long:.3} s") } else { "refused".into() }));
        if landed {
            // It plays, comes to its end, and lets the next one in.
            robot.all(&["tap play", "wait 700"]);
            let seen = robot.state();
            let place = seen.place();
            assert!(place >= 0.0 && place <= seen.number("/deck/length") + 0.001, "{title}: {}", seen.at("/deck"));
            robot.lists();
            robot.all(&["turn -50", "wait 50"]);
            outcome(&mut robot);
            robot.all(&["tap play", "wait 200"]);
        }
        assert!(robot.state().plays(), "the music goes on after {title}\n{}", robot.story());
    }
    eprintln!("{}", told.join("\n"));
    let refused = |name: &str| told.iter().any(|line| line.starts_with(name) && line.ends_with("refused"));
    let many = told.iter().filter(|line| *line == "many sides: refused").count();
    assert_eq!(many, 2, "no music has 65,535 sides: {told:#?}");
    for name in ["nothing", "one byte", "words", "zeros", "only a head", "no rate", "no sides", "only flac"] {
        assert!(refused(name), "{name} is no music: {told:#?}");
    }
    for name in ["says more", "says much more", "says nothing", "one side", "cut in the middle"] {
        assert!(!refused(name), "there is sound in {name}: {told:#?}");
    }
}

/// D9, D12: an MP3 that doesn't say its length, with 3 quiet seconds before a loud minute. By its first sound, it lasts ten
/// times as long. The screen gets the real length when all of it was read, also when a frame in the middle is damaged.
#[test]
fn a_guessed_length_becomes_the_real_one() {
    // An empty frame is silent, so nobody has to pack anything. Each has 1152 samples.
    let frame = |bits: u8, bytes: usize| {
        let mut frame = vec![0xff, 0xfb, bits << 4, 0x64];
        frame.resize(bytes, 0);
        frame
    };
    let many = |seconds: usize| seconds * 44_100 / 1152;
    for damaged in [false, true] {
        let mut frames = [vec![frame(1, 104); many(3)], vec![frame(14, 1044); many(60)]].concat();
        if damaged {
            let middle = frames.len() / 2;
            frames[middle][4..36].fill(0xff);
        }
        let dir = folder(&format!("guessed-{damaged}"));
        put(&dir, "a.mp3", &frames.concat());
        let mut robot = Robot::start(&["--folder", &text(&dir)]);
        robot.wait(300);
        robot.lists();
        assert!(outcome(&mut robot).1, "{}", robot.story());
        let mut words = String::new();
        for _ in 0..50 {
            robot.wait(100);
            words += &robot.state().at("/fault").to_string();
        }
        let seen = robot.state();
        let (read, long) = (seen.number("/deck/read"), seen.number("/deck/length"));
        assert!((62.0..64.0).contains(&read) && (long - read).abs() < 0.001, "damaged {damaged}: {read} of {long}");
        assert!(!words.contains("Only a part"), "all of it was read: {words}");
    }
}

/// D9, D12: a head that promises 13 hours before 5 seconds of sound. The file is small, so there is room for it. A program
/// that records a stream writes such heads, and the size of the whole file is 33 bytes then.
#[test]
fn a_head_that_says_far_too_much() {
    let dir = folder("too_much");
    let sound = kicks(44_100, 5.0);
    put(&dir, "a.wav", &[head(44_100, u32::MAX - 1), sound.clone()].concat());
    put(&dir, "b.wav", &[head(44_100, u32::MAX - 100), sound].concat());
    let mut robot = Robot::start(&["--folder", &text(&dir)]);
    robot.wait(300);
    for n in 0..2 {
        robot.lists();
        robot.all(&["turn -5", &format!("turn {n}"), "wait 50"]);
        let (seen, landed) = outcome(&mut robot);
        assert!(landed, "{:?}", seen.texts());
        for _ in 0..200 {
            if robot.deck().number("/deck/read") >= 5.0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            robot.wait(20);
        }
        // The screen still shows the length that the head says, as for each file that is cut (D9).
        let deck = robot.deck();
        assert!((deck.number("/deck/read") - 5.0).abs() < 0.001, "{}", deck.at("/deck"));
    }
}

/// F2, N9, N10: names that Linux allows and nobody expects.
#[cfg(unix)]
#[test]
fn names_that_nobody_expects() {
    use std::os::unix::ffi::OsStrExt;
    let dir = folder("names");
    let sound = wav(1.0);
    let long = "å".repeat(120);
    let names: Vec<Vec<u8>> = vec![
        b"line\nbreak.wav".to_vec(),
        b"bell\x07 and \x1b[31mred.wav".to_vec(),
        b"not \xff\xfe utf8.wav".to_vec(),
        b"\xff.wav".to_vec(),
        " .wav".into(),
        "\u{202e}vaw.wav".into(),
        "שלום עולם.wav".into(),
        "مرحبا.wav".into(),
        "👩‍👩‍👧‍👦🎧.wav".into(),
        "a\u{300}\u{301}\u{302}\u{303}\u{304}\u{305}\u{306}\u{307}\u{308}.wav".into(),
        "日本語の曲.wav".into(),
        "back\\slash \"quotes\" 'one' {json}: [1,2].wav".into(),
        format!("{long}.wav").into_bytes(),
        b"-rf.wav".to_vec(),
        b"CAPITALS.WAV".to_vec(),
        b"two.dots.wav".to_vec(),
    ];
    for name in &names {
        fs::write(dir.join(std::ffi::OsStr::from_bytes(name)), &sound).expect("Linux takes it");
    }
    // A folder and a pipe with the name of a song.
    fs::create_dir(dir.join("folder.mp3")).expect("a folder");
    assert!(std::process::Command::new("mkfifo").arg(dir.join("pipe.wav")).status().expect("mkfifo").success());
    let mut robot = Robot::start(&["--folder", &text(&dir), "--fonts"]);
    robot.wait(300);
    robot.lists();
    let songs = robot.walk();
    assert_eq!(songs.len(), names.len(), "{songs:#?}");
    for (n, song) in songs.iter().enumerate() {
        robot.lists();
        robot.all(&["turn -50", &format!("turn {n}"), "wait 50"]);
        let (_, landed) = outcome(&mut robot);
        assert!(landed, "{song}");
    }
    for order in ["tap search", "wait 100", "tap waveform", "wait 100"] {
        robot.say(order);
        robot.state();
    }
}

/// A tag as big as an album, and pictures that are enormous when they are unpacked.
#[test]
fn tags_and_covers_that_explode() {
    let dir = folder("explode");
    let id3 = |name: &[u8], body: &[u8]| {
        let sevens = |size: usize| [21, 14, 7, 0].map(|by| (size >> by & 0x7f) as u8);
        let frame = [name, &sevens(body.len()), &[0, 0], body].concat();
        [b"ID3\x04\x00\x00".as_slice(), &sevens(frame.len()), &frame].concat()
    };
    let picture = |png: &[u8]| id3(b"APIC", &[b"\x00image/png\x00\x03\x00".as_slice(), png].concat());
    let black = |side: u32| {
        let mut file = Vec::new();
        let mut coder = png::Encoder::new(&mut file, side, side);
        coder.set_color(png::ColorType::Grayscale);
        coder.set_depth(png::BitDepth::One);
        let mut writer = coder.write_header().expect("a head");
        writer.write_image_data(&vec![0; (side.div_ceil(8) * side) as usize]).expect("a picture");
        writer.finish().expect("its end");
        file
    };
    let mut lies = black(64);
    lies[16..24].copy_from_slice(&[0x7f, 0xff, 0xff, 0xff, 0x7f, 0xff, 0xff, 0xff]);
    let sound = |tag: Vec<u8>| {
        let data = kicks(44_100, 3.0);
        let mut file = head(44_100, data.len() as u32);
        let chunk = [b"id3 ".as_slice(), &(tag.len() as u32).to_le_bytes(), &tag, &[0][..tag.len() % 2]].concat();
        // Before the sound, behind the 24 bytes of the format and the 12 of the start.
        file.splice(36..36, chunk);
        let size = (file.len() - 8 + data.len()) as u32;
        file[4..8].copy_from_slice(&size.to_le_bytes());
        [file, data].concat()
    };
    put(&dir, "1 fifty megabytes.wav", &sound(id3(b"PRIV", &vec![7; 50 << 20])));
    put(&dir, "2 a long title.wav", &sound(id3(b"TIT2", &[b"\x03".as_slice(), &vec![b'x'; 20 << 20]].concat())));
    put(&dir, "3 black 20000.wav", &sound(picture(&black(20_000))));
    put(&dir, "4 black 6000.wav", &sound(picture(&black(6000))));
    put(&dir, "5 lies.wav", &sound(picture(&lies)));
    put(&dir, "6 no picture.wav", &sound(picture(b"\x89PNG\r\n\x1a\n")));
    let mut robot = Robot::start(&["--folder", &text(&dir)]);
    robot.wait(300);
    robot.lists();
    let many = robot.walk().len();
    assert_eq!(many, 6);
    for n in 0..many {
        robot.lists();
        robot.all(&["turn -50", &format!("turn {n}"), "wait 100"]);
        let (seen, landed) = outcome(&mut robot);
        assert!(landed && (seen.number("/deck/length") - 3.0).abs() < 0.01, "{n}: {}", seen.at("/deck"));
    }
}

/// D12: three hours, and an hour of a CD. The last minute is as exact as the first.
#[test]
fn very_long_files() {
    let dir = folder("long");
    sparse(&dir.join("a three hours.wav"), &head(8000, 8000 * 2 * 10_800), 8000 * 2 * 10_800);
    sparse(&dir.join("b one hour.wav"), &head(44_100, 44_100 * 2 * 3600), 44_100 * 2 * 3600);
    let mut robot = Robot::start(&["--folder", &text(&dir)]);
    robot.wait(300);
    for (n, seconds) in [(0, 10_800.0), (1, 3600.0)] {
        robot.lists();
        robot.all(&["turn -5", &format!("turn {n}"), "wait 50"]);
        let (seen, landed) = outcome(&mut robot);
        assert!(landed && seen.number("/deck/length") == seconds, "{}", seen.at("/deck"));
        for _ in 0..200 {
            if robot.deck().number("/deck/read") >= seconds {
                break;
            }
            robot.wait(100);
        }
        // The clock of the screen, at the start and close to the end.
        assert!((robot.state().clock() - seconds).abs() < 0.01, "{:?}", robot.state().texts());
        robot.finger(1149.0, 650.0);
        robot.wait(200);
        let place = robot.deck().place();
        assert!(place > seconds * 0.998, "{place}");
        robot.all(&["tap play", "wait 5000"]);
        let seen = robot.deck();
        // The press lasts 60 ms, and the deck begins 10 ms after it.
        let far = seen.place() - place - 5.05;
        assert!((seen.plays() && far.abs() < 0.03) || seen.place() == seconds, "{place} {}", seen.at("/deck"));
        if seen.plays() {
            robot.all(&["tap play", "wait 100"]);
        }
    }
    fs::remove_dir_all(&dir).expect("away with them");
}

/// F3: 50,000 songs in 5,000 folders. While they are read the hands work, and all of them are there in the end.
#[test]
fn fifty_thousand_songs_in_five_thousand_folders() {
    let dir = folder("many");
    let short = wav(0.05);
    for list in 0..5000 {
        let inside = dir.join(format!("set {list:04}"));
        fs::create_dir(&inside).expect("a folder");
        for song in 0..10 {
            fs::write(inside.join(format!("song {list:04} {song}.wav")), &short).expect("a song");
        }
    }
    let mut robot = Robot::start(&["--clock", "real", "--folder", &text(&dir)]);
    let mut looks = 0;
    let mut slowest: f64 = 0.0;
    loop {
        robot.all(&["tap browse", "turn 9 100", "wait 100"]);
        let before = robot.deck().time();
        let seen = robot.say("state");
        slowest = slowest.max(robot.deck().time() - before);
        assert!(!seen.yes("/frozen"), "the drawing stands still for 150 ms\n{}", robot.story());
        looks += 1;
        if seen.text("/source/is") == "ready" {
            break;
        }
        assert!(looks < 600, "it reads for ever");
        robot.wait(200);
    }
    eprintln!("ready at {:.1} s, the slowest look took {slowest:.3} s", robot.deck().time());
    robot.lists();
    robot.kind("Track");
    assert_eq!(robot.state().count("/list/many"), 50_000);
    robot.kind("Playlist");
    assert_eq!(robot.state().count("/list/many"), 5000);
    robot.all(&["turn 4999", "wait 400", "tap knob", "wait 400"]);
    let seen = robot.state();
    assert_eq!((seen.count("/list/many"), seen.text("/list/song/title")), (10, "song 4999 0"));
    robot.all(&["tap knob", "wait 1000", "tap play", "wait 20"]);
    assert_eq!(robot.state().text("/deck/track/title"), "song 4999 0");
    drop(robot);
    fs::remove_dir_all(&dir).expect("away with them");
}
