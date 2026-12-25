//! The copies of the covers: made once, never of an older file, never too many, and whole after a kill at any moment.
use super::*;
use serde_json::json;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

struct Place(PathBuf);

impl Place {
    fn new() -> Place {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("decks-covers-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let place = Place(std::env::temp_dir().join(name));
        fs::create_dir_all(&place.0).unwrap();
        place
    }

    /// A program that has just begun. It copies the covers of new files too.
    fn covers(&self) -> Covers {
        Covers { settled: Duration::ZERO, ..Covers::new(&self.0) }
    }

    fn song(&self, name: &str, colour: [u8; 3]) -> PathBuf {
        let file = self.0.join(name);
        fs::write(&file, flac(&picture(colour, 40))).unwrap();
        file
    }

    fn copies(&self) -> Vec<PathBuf> {
        fs::read_dir(self.0.join("covers")).into_iter().flatten().map(|entry| entry.unwrap().path()).collect()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn picture(colour: [u8; 3], side: usize) -> Vec<u8> {
    let [red, green, blue] = colour;
    packed_again(&Square { side, rgba: [red, green, blue, 255].repeat(side * side) }).unwrap()
}

/// A FLAC with a front cover and without music.
fn flac(picture: &[u8]) -> Vec<u8> {
    // 3 is the front cover.
    let mut block = 3_u32.to_be_bytes().to_vec();
    for part in [&b"image/png"[..], b""] {
        block.extend((part.len() as u32).to_be_bytes());
        block.extend(part);
    }
    block.extend([0; 16]);
    block.extend((picture.len() as u32).to_be_bytes());
    block.extend(picture);
    let mut file = b"fLaC\x00\x00\x00\x22".to_vec();
    file.extend([0; 34]);
    file.push(0x86);
    file.extend(&(block.len() as u32).to_be_bytes()[1..]);
    file.extend(block);
    file
}

/// The colour in the corner and the size.
fn seen(answer: &Value) -> Option<([u8; 3], u32)> {
    let bytes = BASE64_STANDARD.decode(answer.as_str()?.strip_prefix("data:image/png;base64,").unwrap()).unwrap();
    let mut png = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let mut pixels = vec![0; png.output_buffer_size().unwrap()];
    let about = png.next_frame(&mut pixels).unwrap();
    Some(([pixels[0], pixels[1], pixels[2]], about.width))
}

fn ask(covers: &mut Covers, file: &Path, side: u64) -> Option<([u8; 3], u32)> {
    seen(&covers.read(&[file.into()], &json!(side)).unwrap())
}

const RED: [u8; 3] = [200, 10, 20];
const BLUE: [u8; 3] = [10, 20, 200];
const GREEN: [u8; 3] = [10, 200, 20];

#[test]
fn the_second_time_the_copy_is_shown() {
    let place = Place::new();
    let file = place.song("song.flac", RED);
    let mut covers = place.covers();
    assert_eq!(ask(&mut covers, &file, 32), Some((RED, 32)));
    // Another picture in the copy shows that the music file isn't read again, also after a new start.
    let source = Source::of(&file, 32).unwrap();
    covers.keep(&source, &picture(BLUE, 32));
    assert_eq!(ask(&mut covers, &file, 32), Some((BLUE, 32)));
    assert_eq!(ask(&mut place.covers(), &file, 32), Some((BLUE, 32)));
    // Another size is another copy.
    assert_eq!(ask(&mut covers, &file, 24), Some((RED, 24)));
    assert_eq!(place.copies().len(), 2);
}

#[test]
fn a_new_cover_in_the_file_is_shown_at_once() {
    let place = Place::new();
    let mut covers = place.covers();
    let file = place.song("song.flac", RED);
    assert_eq!(ask(&mut covers, &file, 32), Some((RED, 32)));
    let (size, time) = file.metadata().map(|about| (about.len(), about.modified().unwrap())).unwrap();

    // The hardest one: as long as before, and the program that wrote it set the old time back.
    std::thread::sleep(Duration::from_millis(20));
    place.song("song.flac", BLUE);
    File::options().write(true).open(&file).unwrap().set_modified(time).unwrap();
    let about = file.metadata().unwrap();
    assert_eq!((about.len(), about.modified().unwrap()), (size, time));
    assert_eq!(ask(&mut covers, &file, 32), Some((BLUE, 32)));

    // Another file takes its place, as when a program saves a song.
    fs::rename(place.song("new.flac", GREEN), &file).unwrap();
    assert_eq!(ask(&mut covers, &file, 32), Some((GREEN, 32)));
    // The cover is taken out, and the file goes.
    fs::write(&file, b"fLaC").unwrap();
    assert_eq!(ask(&mut covers, &file, 32), None);
    fs::remove_file(&file).unwrap();
    assert_eq!(ask(&mut covers, &file, 32), None);
}

#[test]
fn a_file_that_changes_at_this_moment_gets_no_copy_yet() {
    let place = Place::new();
    let file = place.song("song.flac", RED);
    let mut covers = Covers::new(&place.0);
    assert_eq!(ask(&mut covers, &file, 32), Some((RED, 32)));
    assert_eq!(place.copies().len(), 0);
    covers.settled = Duration::ZERO;
    assert_eq!(ask(&mut covers, &file, 32), Some((RED, 32)));
    assert_eq!(place.copies().len(), 1);
}

#[test]
fn a_damaged_copy_is_never_shown_and_is_made_again() {
    let place = Place::new();
    let file = place.song("song.flac", RED);
    let mut covers = place.covers();
    ask(&mut covers, &file, 32);
    let copy = place.copies().pop().unwrap();
    let whole = fs::read(&copy).unwrap();
    // Cut anywhere, zeros in place of what a power cut lost, and any byte that is another one.
    let cut = (0..whole.len()).map(|length| whole[..length].to_vec());
    let zeros = (0..whole.len()).step_by(7).map(|from| {
        let mut bytes = whole.clone();
        bytes[from..].fill(0);
        bytes
    });
    let changed = (0..whole.len()).map(|at| {
        let mut bytes = whole.clone();
        bytes[at] ^= 0x10;
        bytes
    });
    let source = Source::of(&file, 32).unwrap();
    for bytes in cut.chain(zeros.filter(|bytes| *bytes != whole)).chain(changed) {
        assert_eq!(source.unwrap(&bytes), None);
    }
    fs::write(&copy, &whole[..whole.len() / 2]).unwrap();
    assert_eq!(ask(&mut covers, &file, 32), Some((RED, 32)));
    assert_eq!(fs::read(&copy).unwrap(), whole);
    // The copy of another song under this name.
    let other = place.song("other.flac", BLUE);
    fs::write(&copy, Source::of(&other, 32).unwrap().wrap(&picture(BLUE, 32))).unwrap();
    assert_eq!(ask(&mut covers, &file, 32), Some((RED, 32)));
}

#[test]
fn the_copies_never_take_more_room_and_the_oldest_go_first() {
    let place = Place::new();
    let files: Vec<PathBuf> = (0..12).map(|n| place.song(&format!("{n:02}.flac"), [n, 0, 0])).collect();
    let mut covers = place.covers();
    ask(&mut covers, &files[0], 32);
    let one = place.copies()[0].metadata().unwrap().len();
    covers.most = 5 * one + one / 2;
    let there = |file: &PathBuf| place.0.join(format!("covers/{:016x}", Source::of(file, 32).unwrap().name())).exists();
    let room = || place.copies().iter().map(|copy| copy.metadata().unwrap().len()).sum::<u64>();
    for file in &files[1..] {
        ask(&mut covers, file, 32);
        // The first one is on the screen all the time.
        ask(&mut covers, &files[0], 32);
        assert!(room() <= covers.most);
    }
    let left: Vec<usize> = (0..12).filter(|n| there(&files[*n])).collect();
    assert_eq!(left, [0, 8, 9, 10, 11]);

    // After a restart, the times of the copies tell their order. This one was used last on another day.
    let old = place.0.join(format!("covers/{:016x}", Source::of(&files[10], 32).unwrap().name()));
    File::options().write(true).open(old).unwrap().set_modified(SystemTime::now() - 3 * DAY).unwrap();
    let mut covers = Covers { most: covers.most, ..place.covers() };
    ask(&mut covers, &files[3], 32);
    assert!(there(&files[3]) && !there(&files[10]) && room() <= covers.most);

    // With less room than before, the start already clears up.
    let mut covers = Covers { most: 2 * one + one / 2, ..place.covers() };
    ask(&mut covers, &files[11], 32);
    assert!(place.copies().len() <= 2);
}

#[test]
fn a_cover_that_cant_be_shown_is_unpacked_once_and_a_song_without_one_stays_open() {
    let place = Place::new();
    let mut covers = place.covers();
    let broken = place.0.join("broken.flac");
    fs::write(&broken, flac(&picture(RED, 40)[..60])).unwrap();
    let good = place.song("good.flac", BLUE);
    // The next file of the same song can have a better one.
    for _ in 0..2 {
        assert_eq!(seen(&covers.read(&[broken.clone(), good.clone()], &json!(32)).unwrap()), Some((BLUE, 32)));
    }
    assert_eq!(place.copies().len(), 2);
    let none = place.0.join("none.flac");
    fs::write(&none, b"fLaC").unwrap();
    assert_eq!(ask(&mut covers, &none, 32), None);
    assert_eq!(place.copies().len(), 2);
}

#[test]
fn covers_come_also_when_no_copy_can_be_written() {
    let place = Place::new();
    let file = place.song("song.flac", RED);
    fs::write(place.0.join("covers"), "in the way").unwrap();
    assert_eq!(ask(&mut place.covers(), &file, 32), Some((RED, 32)));
    // A library that is gone doesn't come back as an empty folder.
    let gone = place.0.join("gone");
    let mut covers = Covers { settled: Duration::ZERO, ..Covers::new(&gone) };
    assert_eq!(ask(&mut covers, &file, 32), Some((RED, 32)));
    assert!(!gone.exists());
}

/// Not a test: the program that the next test kills.
#[test]
#[ignore = "runs until it is killed"]
fn writes_copies_for_ever() {
    let Some(place) = std::env::var_os("DECKS_COVERS_KILL").map(PathBuf::from) else { return };
    let mut covers = Covers { settled: Duration::ZERO, ..Covers::new(&place) };
    let big = picture(RED, 400);
    println!("begun");
    let mut n = 0;
    loop {
        let file = place.join(format!("{}.flac", n % 40));
        covers.keep(&Source::of(&file, 32).unwrap(), &big);
        n += 1;
    }
}

#[test]
fn a_kill_while_it_writes_leaves_whole_copies() {
    let place = Place::new();
    let files: Vec<PathBuf> = (0..40).map(|n| place.song(&format!("{n}.flac"), [n, 0, 0])).collect();
    let mut halves = 0;
    for round in 0..40 {
        let mut program = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "covers::tests::writes_copies_for_ever", "--ignored", "--nocapture"])
            .env("DECKS_COVERS_KILL", &place.0)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = [0; 1];
        let out = program.stdout.as_mut().unwrap();
        let mut heard = String::new();
        while !heard.contains("begun") {
            assert_eq!(out.read(&mut said).unwrap(), 1, "it stopped by itself");
            heard.push(said[0].into());
        }
        std::thread::sleep(Duration::from_micros(300 + 217 * round));
        program.kill().unwrap();
        program.wait().unwrap();
        for copy in place.copies() {
            if copy.extension().is_some() {
                halves += 1;
                continue;
            }
            let bytes = fs::read(&copy).unwrap();
            let whole = files.iter().any(|file| Source::of(file, 32).unwrap().unwrap(&bytes).is_some());
            assert!(whole, "round {round}: {} is damaged", copy.display());
        }
    }
    println!("{halves} half copies were left, and none of them has the name of a copy");
    // They go one day later.
    let half = place.0.join(format!("covers/00.1.{HALF}"));
    fs::write(&half, "half").unwrap();
    File::options().write(true).open(&half).unwrap().set_modified(SystemTime::now() - 2 * DAY).unwrap();
    ask(&mut place.covers(), &files[0], 32);
    assert!(!half.exists());
}
