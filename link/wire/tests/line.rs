//! The line itself, with a host that has its files in memory: what goes over it, what can't, and what happens when it goes.
use deck_wire::{Answer, Ask, Guest, Here, Host, No, PATIENCE, PIECE, Problem, Shelf, VERSION, What, Which, is_plain};
use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const WHICH: Which = Which { stick: 7, number: 3, sum: 9 };

/// One song of so many bytes. Each byte says its place.
struct Memory {
    song: Vec<u8>,
    which: Mutex<Option<Which>>,
    checks: AtomicU64,
}

impl Memory {
    fn new(length: usize) -> Arc<Memory> {
        let song = (0..length).map(|at| (at % 251) as u8).collect();
        Arc::new(Memory { song, which: Mutex::new(Some(WHICH)), checks: AtomicU64::new(0) })
    }

    fn is(&self, which: Which) -> Result<(), No> {
        if *self.which.lock().unwrap() == Some(which) { Ok(()) } else { Err(No::OtherStick) }
    }
}

impl Shelf for Memory {
    fn here(&self) -> Result<Option<Here>, No> {
        Ok(self.which.lock().unwrap().map(|which| Here { which, name: "STICK".into(), state: 1 }))
    }

    fn files(&self, which: Which) -> Result<Vec<(String, u64)>, No> {
        self.is(which)?;
        Ok(vec![("LIBRARY.1".into(), 10), ("0000002A.C1".into(), 0)])
    }

    fn length(&self, which: Which, what: &What) -> Result<u64, No> {
        self.is(which)?;
        if *what == What::Music([1; 16]) { Ok(self.song.len() as u64) } else { Err(No::Unknown) }
    }

    fn read(&self, which: Which, what: &What, place: u64, count: usize) -> Result<Vec<u8>, No> {
        self.length(which, what)?;
        assert!(count <= PIECE, "a host is never asked for more");
        let from = usize::try_from(place).unwrap_or(usize::MAX).min(self.song.len());
        Ok(self.song[from..self.song.len().min(from + count)].to_vec())
    }

    fn check(&self, which: Which, _: [u8; 16]) -> Result<Option<bool>, No> {
        self.is(which)?;
        Ok((self.checks.fetch_add(1, SeqCst) > 0).then_some(true))
    }
}

fn joined(length: usize) -> (Host<Memory>, Arc<Memory>, Guest) {
    let shelf = Memory::new(length);
    let (host, guest) = (Host::new(shelf.clone()), Guest::new());
    let (one, other) = UnixStream::pair().unwrap();
    host.plug(one).unwrap();
    guest.plug(other).unwrap();
    (host, shelf, guest)
}

#[test]
fn a_guest_sees_the_stick_and_reads_all_of_a_song() {
    let (host, _, guest) = joined(1_000_003);
    let here = guest.look().unwrap().unwrap();
    assert_eq!((here.which, here.name.as_str()), (WHICH, "STICK"));
    assert_eq!(guest.files(WHICH).unwrap(), [("LIBRARY.1".to_string(), 10), ("0000002A.C1".to_string(), 0)]);
    let song = guest.whole(WHICH, &What::Music([1; 16]), 2_000_000).unwrap();
    assert!(song.iter().enumerate().all(|(at, byte)| *byte == (at % 251) as u8) && song.len() == 1_000_003);
    // Past the end there is nothing.
    assert_eq!(guest.read(WHICH, &What::Music([1; 16]), 1_000_003, &mut [0; 10]), Ok(0));
    assert_eq!(guest.read(WHICH, &What::Music([1; 16]), u64::MAX, &mut [0; 10]), Ok(0));
    assert_eq!((guest.check(WHICH, [1; 16]), guest.check(WHICH, [1; 16])), (Ok(None), Ok(Some(true))));
    assert!(host.answered() > 6);
    assert!(guest.whole(WHICH, &What::Music([1; 16]), 1_000_000).is_err(), "it is longer than what was allowed");
}

#[test]
fn what_isnt_there_or_belongs_to_another_stick_isnt_given() {
    let (_host, shelf, guest) = joined(100);
    assert_eq!(guest.length(WHICH, &What::Music([2; 16])), Err(Problem::No(No::Unknown)));
    let other = Which { number: 4, ..WHICH };
    assert_eq!(guest.length(other, &What::Music([1; 16])), Err(Problem::No(No::OtherStick)));
    *shelf.which.lock().unwrap() = None;
    assert_eq!(guest.look(), Ok(None));
    assert_eq!(guest.read(WHICH, &What::Music([1; 16]), 0, &mut [0; 10]), Err(Problem::No(No::OtherStick)));
    // A no isn't a lost line.
    *shelf.which.lock().unwrap() = Some(WHICH);
    assert_eq!(guest.length(WHICH, &What::Music([1; 16])), Ok(100));
}

#[test]
fn a_name_that_leads_somewhere_else_never_goes_over_the_line() {
    for good in ["LIBRARY.1", "LIBRARY.NR", "0000002A.C3", "A.B"] {
        assert!(is_plain(good), "{good}");
    }
    for bad in [
        "",
        ".",
        "..",
        "A",
        "A.",
        ".A",
        "../X.1",
        "A/B.C",
        "A.B.C",
        "a.b",
        "LIBRARY10.1",
        "LIBRARY.1234",
        "Ä.1",
        "A .B",
    ] {
        assert!(!is_plain(bad), "{bad}");
        let ask = Ask::Length(WHICH, What::Library(bad.into()));
        assert_eq!(Ask::from_bytes(&ask.to_bytes()), None, "{bad}");
    }
}

#[test]
fn a_closed_line_is_noticed_at_once_and_a_silent_one_within_the_patience() {
    let (_host, _, guest) = joined(100);
    let (silent, other) = UnixStream::pair().unwrap();
    guest.plug(other).unwrap();
    let begun = Instant::now();
    assert!(matches!(guest.look(), Err(Problem::Line(_))));
    assert!((PATIENCE..PATIENCE * 2).contains(&begun.elapsed()), "{:?}", begun.elapsed());
    // It isn't used again, and nobody waits a second time.
    let begun = Instant::now();
    assert!(matches!(guest.look(), Err(Problem::Line(_))));
    assert!(begun.elapsed() < PATIENCE / 4);
    drop(silent);

    let (closed, other) = UnixStream::pair().unwrap();
    guest.plug(other).unwrap();
    drop(closed);
    let begun = Instant::now();
    assert!(matches!(guest.look(), Err(Problem::Line(_))));
    assert!(begun.elapsed() < PATIENCE / 4);
}

#[test]
fn a_new_line_takes_over_from_one_that_hangs_and_nobody_waits_for_the_old_one() {
    let (host, _, guest) = joined(100);
    let (_silent, other) = UnixStream::pair().unwrap();
    guest.plug(other).unwrap();
    let guest = Arc::new(guest);
    let hangs = {
        let guest = guest.clone();
        thread::spawn(move || guest.look())
    };
    thread::sleep(Duration::from_millis(100));
    let (one, other) = UnixStream::pair().unwrap();
    host.plug(one).unwrap();
    let begun = Instant::now();
    guest.plug(other).unwrap();
    assert_eq!(guest.length(WHICH, &What::Music([1; 16])), Ok(100));
    assert!(begun.elapsed() < PATIENCE / 2, "{:?}", begun.elapsed());
    assert!(matches!(hangs.join().unwrap(), Err(Problem::Line(_))));
    assert_eq!(guest.plugs(), 3);
}

/// A line that breaks in the middle of an answer: what was asked for doesn't come, and never as something else.
#[test]
fn an_answer_that_breaks_off_is_no_answer() {
    let whole = Answer::Bytes(vec![7; 1000]).to_bytes();
    for sent in [0, 1, 3, 4, 5, 500, 1004] {
        let guest = Guest::new();
        let (mut one, other) = UnixStream::pair().unwrap();
        guest.plug(other).unwrap();
        let mut answer = (whole.len() as u32).to_le_bytes().to_vec();
        answer.extend(&whole);
        one.write_all(&answer[..sent]).unwrap();
        one.shutdown(Shutdown::Write).unwrap();
        let mut to = [0; 1000];
        assert!(matches!(guest.read(WHICH, &What::Music([1; 16]), 0, &mut to), Err(Problem::Line(_))), "{sent}");
        assert_eq!(to, [0; 1000], "{sent}");
    }
}

/// A host that sends one byte now and then can't hold a guest for ever.
#[test]
fn a_line_that_drips_is_given_up() {
    let guest = Guest::new();
    let (mut one, other) = UnixStream::pair().unwrap();
    guest.plug(other).unwrap();
    thread::spawn(move || {
        let _ = one.write_all(&100_000_u32.to_le_bytes());
        while one.write_all(&[4]).is_ok() {
            thread::sleep(Duration::from_millis(200));
        }
    });
    let begun = Instant::now();
    assert!(matches!(guest.look(), Err(Problem::Line(_))));
    assert!(begun.elapsed() < Duration::from_secs(7), "{:?}", begun.elapsed());
}

#[test]
fn another_version_is_told_so() {
    let (host, _, _guest) = joined(100);
    let (one, mut other) = UnixStream::pair().unwrap();
    host.plug(one).unwrap();
    let ask = Ask::Look { version: VERSION + 1 }.to_bytes();
    other.write_all(&(ask.len() as u32).to_le_bytes()).unwrap();
    other.write_all(&ask).unwrap();
    let mut answer = [0; 5];
    other.read_exact(&mut answer).unwrap();
    assert_eq!(Answer::from_bytes(&answer[4..]), Some(Answer::No(No::Version)));
}

/// Several threads of one player ask at once: the list, a waveform and a song.
#[test]
fn each_of_many_askers_gets_its_own_answer() {
    let (_host, _, guest) = joined(600_000);
    thread::scope(|scope| {
        for asker in 0..8_u64 {
            let guest = &guest;
            scope.spawn(move || {
                let mut to = vec![0; 5000];
                for turn in 0..200 {
                    let place = (asker * 70_001 + turn * 997) % 590_000;
                    assert_eq!(guest.read(WHICH, &What::Music([1; 16]), place, &mut to), Ok(5000));
                    assert!(to.iter().zip(place..).all(|(byte, at)| *byte == (at % 251) as u8));
                }
            });
        }
    });
}

/// Numbers that jump around, always the same ones.
fn dice(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mixed = (*seed ^ (*seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb) >> 7
}

#[test]
fn every_message_comes_out_as_it_went_in_and_a_damaged_one_never_stops_the_program() {
    let id = [9; 16];
    let asks = [
        Ask::Look { version: 1 },
        Ask::Files(WHICH),
        Ask::Length(WHICH, What::Library("LIBRARY.1".into())),
        Ask::Read { which: WHICH, what: What::Wave(id), place: u64::MAX, count: 5 },
        Ask::Check(WHICH, id),
    ];
    let answers = [
        Answer::Here(None),
        Answer::Here(Some(Here { which: WHICH, name: "Clé USB".into(), state: 5 })),
        Answer::Files(vec![("LIBRARY.NR".into(), 68)]),
        Answer::Length(12),
        Answer::Bytes(vec![1, 2, 3]),
        Answer::Checked(None),
        Answer::Checked(Some(false)),
        Answer::No(No::Unreadable("it is broken".into())),
        Answer::No(No::Strange),
        Answer::No(No::Reading),
    ];
    for ask in &asks {
        assert_eq!(Ask::from_bytes(&ask.to_bytes()).as_ref(), Some(ask));
    }
    for answer in &answers {
        assert_eq!(Answer::from_bytes(&answer.to_bytes()).as_ref(), Some(answer));
    }
    let good: Vec<Vec<u8>> = asks.iter().map(Ask::to_bytes).chain(answers.iter().map(Answer::to_bytes)).collect();
    let mut seed = 1;
    for _ in 0..200_000 {
        let mut bytes = good[dice(&mut seed) as usize % good.len()].clone();
        for _ in 0..1 + dice(&mut seed) % 3 {
            match dice(&mut seed) % 3 {
                0 => bytes.truncate(dice(&mut seed) as usize % (bytes.len() + 1)),
                1 => bytes.push(dice(&mut seed) as u8),
                _ if bytes.is_empty() => {}
                _ => {
                    let at = dice(&mut seed) as usize % bytes.len();
                    bytes[at] = dice(&mut seed) as u8;
                }
            }
        }
        // Whatever is still understood means the same when it is said again.
        if let Some(ask) = Ask::from_bytes(&bytes) {
            assert_eq!(ask.to_bytes(), bytes);
        }
        if let Some(answer) = Answer::from_bytes(&bytes) {
            assert_eq!(Answer::from_bytes(&answer.to_bytes()), Some(answer));
        }
    }
}

/// Whatever comes in, the host answers or hangs up, and it is there for the next line.
#[test]
fn a_guest_that_talks_nonsense_does_no_harm() {
    let (host, _, _guest) = joined(1000);
    let mut seed = 2;
    for turn in 0..300 {
        let (one, mut other) = UnixStream::pair().unwrap();
        host.plug(one).unwrap();
        let mut junk: Vec<u8> = (0..dice(&mut seed) % 2000).map(|_| dice(&mut seed) as u8).collect();
        if turn % 2 == 0 && junk.len() > 4 {
            // With a length that can be, so that it gets past the first look.
            let length = (junk.len() as u32 - 4).min(200);
            junk[..4].copy_from_slice(&length.to_le_bytes());
        }
        let _ = other.write_all(&junk);
        let _ = other.shutdown(Shutdown::Write);
        let _ = other.read_to_end(&mut Vec::new());
    }
    let guest = Guest::new();
    let (one, other) = UnixStream::pair().unwrap();
    host.plug(one).unwrap();
    guest.plug(other).unwrap();
    assert_eq!(guest.length(WHICH, &What::Music([1; 16])), Ok(1000));
}
