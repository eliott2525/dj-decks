//! A pretend file with a gate in it: the decoder can't get past it until a test opens it. So "not decoded yet" is certain
//! here, on any machine. All of it is silence, but for so small a step in each second that it only says which one it is.
use super::*;
use deck_decode::MediaSource;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex};

const TOKEN: u64 = 7;
const RATE: u64 = 44_100;
const SECONDS: u64 = 12;
/// The first second that is behind the gate.
const GATE: u64 = 5;
/// Longer than anything here needs, also on a busy machine.
const LONG: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Gate(Mutex<bool>, Condvar);

impl Gate {
    fn open(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }

    /// It opens by itself in the end, and for good, so that a program that waits for it fails the test, and doesn't hang.
    fn pass(&self) {
        let (mut open, _) = self.1.wait_timeout_while(self.0.lock().unwrap(), LONG, |open| !*open).unwrap();
        *open = true;
    }
}

struct Gated {
    file: Cursor<Vec<u8>>,
    gate: Arc<Gate>,
}

impl Read for Gated {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let (at, shut) = (self.file.position(), 44 + GATE * RATE * 2);
        // Whoever looks for tags at the very end may do so.
        if at >= shut && at + 4096 < self.file.get_ref().len() as u64 {
            self.gate.pass();
        }
        let most = if at < shut { into.len().min((shut - at) as usize) } else { into.len() };
        self.file.read(&mut into[..most])
    }
}

impl Seek for Gated {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(to)
    }
}

impl MediaSource for Gated {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.file.get_ref().len() as u64)
    }
}

/// A preview that plays the pretend file. The first seconds are there, and the gate is shut.
fn preview() -> (Preview, AtomicU64, Arc<Gate>) {
    let sound: Vec<u8> = (0..SECONDS * RATE).flat_map(|n| (n / RATE + 1).to_le_bytes()[..2].to_vec()).collect();
    let mut wav = Vec::with_capacity(44 + sound.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + sound.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend_from_slice(&(RATE as u32).to_le_bytes());
    wav.extend_from_slice(&(2 * RATE as u32).to_le_bytes());
    wav.extend_from_slice(b"\x02\0\x10\0data");
    wav.extend_from_slice(&(sound.len() as u32).to_le_bytes());
    wav.extend_from_slice(&sound);
    let gate = Arc::new(Gate::default());
    let audio = deck_decode::open_from(Gated { file: Cursor::new(wav), gate: gate.clone() }).unwrap();
    assert_eq!(audio.track.rate(), RATE as u32);
    (Preview { stream: Some((TOKEN, audio)) }, AtomicU64::new(TOKEN), gate)
}

fn read(preview: &Preview, active: &AtomicU64, second: u64) -> Result<Value, String> {
    preview.read(TOKEN, active, &json!({"first": second * RATE, "count": RATE}))
}

/// The page asks for the same place again for as long as it hears this. `scroll.py` pretends the same answer.
fn later() -> Value {
    json!({"later": true})
}

fn until_there(preview: &Preview, active: &AtomicU64, second: u64) -> Value {
    let start = Instant::now();
    loop {
        let answer = read(preview, active, second).unwrap();
        if answer != later() {
            return answer;
        }
        assert!(start.elapsed() < LONG, "second {second} never came");
    }
}

/// All of this second, and nothing of another one.
fn check(answer: &Value, second: u64) {
    let bytes = BASE64_STANDARD.decode(answer["data"].as_str().unwrap()).unwrap();
    let (sides, rest) = bytes.as_chunks::<4>();
    assert_eq!((sides.len() as u64, rest.len()), (2 * RATE, 0));
    let wanted = (second + 1) as f32 / 32768.0;
    assert!(sides.iter().all(|side| f32::from_le_bytes(*side) == wanted), "this isn't second {second}");
    assert_eq!(answer["last"], second == SECONDS - 1);
}

/// A click into a part that isn't decoded yet, and then one into a part that is. The second one must not wait for the first.
#[test]
fn a_place_that_isnt_there_yet_doesnt_hold_up_the_next_click() {
    let (preview, active, gate) = preview();
    check(&until_there(&preview, &active, 0), 0);
    check(&until_there(&preview, &active, 2), 2);
    for _ in 0..3 {
        assert_eq!(read(&preview, &active, 9), Ok(later()));
        // The gate is still shut. This one is there, so it comes at the first question.
        check(&read(&preview, &active, 2).unwrap(), 2);
    }
    // Back to the place that was missing, when the decoder gets there. And from there on as always.
    gate.open();
    check(&until_there(&preview, &active, 9), 9);
    check(&read(&preview, &active, 6).unwrap(), 6);
    check(&until_there(&preview, &active, SECONDS - 1), SECONDS - 1);
}

/// Stop, or another track, while a place is asked for that isn't there.
#[test]
fn a_stop_ends_the_wait_for_a_place_that_isnt_there_yet() {
    let (mut preview, active, _gate) = preview();
    std::thread::scope(|threads| {
        threads.spawn(|| {
            std::thread::sleep(Duration::from_millis(120));
            active.store(TOKEN + 1, Ordering::Release);
        });
        let start = Instant::now();
        let end = loop {
            match read(&preview, &active, 9) {
                Ok(answer) => assert_eq!(answer, later()),
                Err(why) => break why,
            }
            assert!(start.elapsed() < LONG, "nobody heard the stop");
        };
        assert_eq!(end, "Preview stopped.");
    });
    preview.close();
    active.store(TOKEN, Ordering::Release);
    assert_eq!(read(&preview, &active, 0), Err("Preview stopped.".into()));
}
