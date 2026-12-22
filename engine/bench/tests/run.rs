//! Does the bench press the buttons at the right moment, keep all of the sound, and time each block?
//! The decks here only write down what the bench does to them.

mod sounds;

use deck_bench::run::{Block, Blocks, Recording, Script, run, save, slowest};
use deck_core::{Beats, Deck, Frame, Loaded, Press, SILENCE, Stamped, State, Status, Track};
use sounds::panic_of;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// What the bench did to a deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    /// The deck took a press with this `at`.
    Took(u64),
    /// The deck gave back a press with this `at`.
    Refused(u64),
    /// The deck made a block of this many frames.
    Made(usize),
}

/// A deck that writes down every call. Its sound is the number of the output frame, so nothing can move or get lost.
struct Diary {
    /// All the room is reserved before the run, because a deck may not reserve memory.
    calls: Vec<Call>,
    presses: Vec<Stamped>,
    made: u64,
    /// How many times each press is still refused, for the presses in the order they come.
    refuse: Vec<u32>,
    /// Tracks to give back, last one first, and the output frame from which on they are ready.
    old: Vec<(u64, Loaded)>,
}

impl Diary {
    fn new() -> Diary {
        Diary {
            calls: Vec::with_capacity(400_000),
            presses: Vec::with_capacity(1000),
            made: 0,
            refuse: Vec::new(),
            old: Vec::new(),
        }
    }

    fn sizes(&self) -> Vec<usize> {
        self.calls.iter().filter_map(|c| if let Call::Made(frames) = c { Some(*frames) } else { None }).collect()
    }

    /// The presses it took, each with the output frame where the next block started.
    fn taken(&self) -> Vec<(u64, u64)> {
        let mut start = 0;
        let mut taken = Vec::new();
        for call in &self.calls {
            match call {
                Call::Took(at) => taken.push((*at, start)),
                Call::Refused(_) => {}
                Call::Made(frames) => start += *frames as u64,
            }
        }
        taken
    }
}

fn number(frame: u64) -> Frame {
    [frame as f32, -(frame as f32)]
}

impl Deck for Diary {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        if let Some(times) = self.refuse.get_mut(self.presses.len())
            && *times > 0
        {
            *times -= 1;
            self.calls.push(Call::Refused(press.at));
            return Err(press);
        }
        self.calls.push(Call::Took(press.at));
        self.presses.push(press);
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.calls.push(Call::Made(out.len()));
        for frame in out {
            *frame = number(self.made);
            self.made += 1;
        }
    }

    fn status(&self) -> Status {
        Status { frame: self.made, state: State::Playing, position: self.made as f64 / 2.0, ..Status::default() }
    }

    fn take_back(&mut self) -> Option<Loaded> {
        let ready = self.old.last().is_some_and(|(from, _)| *from <= self.made);
        if ready { self.old.pop().map(|(_, loaded)| loaded) } else { None }
    }

    fn set_rate(&mut self, _: u32) {}
}

fn cycle(sizes: &[usize]) -> Blocks {
    Blocks::Cycle(sizes.to_vec())
}

/// Every way of cutting the output that we use, with its sizes.
fn all_blocks() -> Vec<(Blocks, Vec<usize>)> {
    let mut all: Vec<(Blocks, Vec<usize>)> = [1, 64, 127, 256, 512].map(|n| (Blocks::Same(n), vec![n])).into();
    for sizes in [vec![512, 1, 127, 64, 256], vec![0, 64, 0, 0, 100], vec![3, 0]] {
        all.push((cycle(&sizes), sizes));
    }
    all
}

fn loaded(frames: usize) -> Loaded {
    Loaded { track: Track::from_frames(44_100, &vec![SILENCE; frames]), beats: Arc::new(Beats::default()) }
}

/// The block that contains output frame `at`: where it starts.
fn block_of(at: u64, sizes: &[usize]) -> u64 {
    let mut start = 0;
    for size in sizes.iter().cycle() {
        if at < start + *size as u64 {
            return start;
        }
        start += *size as u64;
    }
    unreachable!("the sizes repeat forever")
}

#[test]
fn a_script_keeps_the_presses_in_the_order_they_were_added() {
    let script = Script::new(500).press(100, Press::Play).press_heard(90, 40, Press::CueDown).press(90, Press::CueUp);
    assert_eq!(script.frames, 500);
    let stamps: Vec<(u64, u64)> = script.presses.iter().map(|p| (p.at, p.heard)).collect();
    assert_eq!(stamps, [(100, 100), (90, 40), (90, 90)]);
    assert!(matches!(script.presses[1].press, Press::CueDown));
}

#[test]
fn the_recording_is_exactly_as_long_as_the_script_and_in_order() {
    for (blocks, _) in all_blocks() {
        for frames in [1, 63, 64, 65, 512, 1000, 5000] {
            let recording = run(&mut Diary::new(), &Script::new(frames), &blocks);
            let wanted: Vec<Frame> = (0..frames).map(number).collect();
            assert_eq!(recording.sound, wanted, "{frames} frames in {blocks:?}");
        }
    }
}

#[test]
fn a_script_of_no_length_makes_no_sound() {
    for (blocks, _) in all_blocks() {
        assert!(run(&mut Diary::new(), &Script::new(0), &blocks).sound.is_empty());
    }
}

#[test]
fn the_deck_is_asked_for_the_sizes_we_chose() {
    let frames = 3000;
    for (blocks, sizes) in all_blocks() {
        let mut deck = Diary::new();
        let recording = run(&mut deck, &Script::new(frames), &blocks);
        let asked = deck.sizes();
        // The last block may be made whole and then cut, or be asked for shorter.
        let whole = &asked[..asked.len() - 1];
        assert!(whole.iter().zip(sizes.iter().cycle()).all(|(a, b)| a == b), "asked for {asked:?} in {blocks:?}");
        assert!((whole.iter().sum::<usize>() as u64) < frames, "a block too many in {blocks:?}");
        assert!(asked.iter().sum::<usize>() as u64 >= frames);
        let kept: Vec<usize> = recording.blocks[..whole.len()].iter().map(|b| b.frames).collect();
        assert_eq!(kept, whole);
        assert_eq!(recording.blocks.len(), asked.len());
    }
}

#[test]
fn each_block_has_the_status_of_just_after_it() {
    for (blocks, _) in all_blocks() {
        let recording = run(&mut Diary::new(), &Script::new(2000), &blocks);
        let mut made = 0;
        let last = recording.blocks.len() - 1;
        for Block { frames, status, .. } in &recording.blocks[..last] {
            made += *frames as u64;
            assert_eq!(status.frame, made);
            assert_eq!(status.position, made as f64 / 2.0);
            assert_eq!(status.state, State::Playing);
        }
    }
}

#[test]
fn a_press_comes_just_before_the_block_that_contains_it() {
    let at = [0, 1, 63, 64, 65, 126, 127, 128, 255, 256, 257, 511, 512, 513, 1000, 1001, 2559];
    for (blocks, sizes) in all_blocks() {
        let mut deck = Diary::new();
        let script = at.iter().fold(Script::new(2560), |s, at| s.press(*at, Press::Play));
        run(&mut deck, &script, &blocks);
        let wanted: Vec<(u64, u64)> = at.iter().map(|at| (*at, block_of(*at, &sizes))).collect();
        assert_eq!(deck.taken(), wanted, "{blocks:?}");
    }
}

#[test]
fn a_press_arrives_unchanged() {
    let track = loaded(10);
    let script = Script::new(1000)
        .press(0, Press::Load(track.clone()))
        .press_heard(300, 44, Press::Quantize(true))
        .press_heard(900, 0, Press::CueUp);
    let mut deck = Diary::new();
    run(&mut deck, &script, &Blocks::Same(64));
    let stamps: Vec<(u64, u64)> = deck.presses.iter().map(|p| (p.at, p.heard)).collect();
    assert_eq!(stamps, [(0, 0), (300, 44), (900, 0)]);
    assert!(matches!(&deck.presses[0].press, Press::Load(l) if l.track.same(&track.track)));
    assert!(matches!(deck.presses[1].press, Press::Quantize(true)));
    assert!(matches!(deck.presses[2].press, Press::CueUp));
}

#[test]
fn presses_at_the_same_moment_stay_in_order() {
    let presses = [Press::CueDown, Press::Play, Press::CueUp, Press::Quantize(false), Press::Play];
    let script = presses.iter().fold(Script::new(1000), |s, p| s.press(300, p.clone()));
    let mut deck = Diary::new();
    run(&mut deck, &script, &Blocks::Same(256));
    let kinds: Vec<_> = deck.presses.iter().map(|p| std::mem::discriminant(&p.press)).collect();
    assert_eq!(kinds, presses.each_ref().map(std::mem::discriminant));
    assert_eq!(deck.taken(), [(300, 256); 5]);
}

#[test]
fn a_press_with_an_older_moment_waits_for_the_one_before_it() {
    let script = [500, 100, 600].iter().fold(Script::new(1000), |s, at| s.press(*at, Press::Play));
    let mut deck = Diary::new();
    run(&mut deck, &script, &Blocks::Same(64));
    assert_eq!(deck.taken(), [(500, 448), (100, 448), (600, 576)]);
}

#[test]
fn a_refused_press_is_offered_again_before_the_next_block_and_the_others_wait() {
    let mut deck = Diary::new();
    // The second press is refused three times.
    deck.refuse = vec![0, 3, 0, 0];
    let script = [10, 70, 75, 200].iter().fold(Script::new(640), |s, at| s.press(*at, Press::Play));
    let recording = run(&mut deck, &script, &Blocks::Same(64));
    use Call::{Made, Refused, Took};
    let wanted = [
        Took(10),
        Made(64),
        Refused(70),
        Made(64),
        Refused(70),
        Made(64),
        Refused(70),
        Made(64),
        Took(70),
        Took(75),
        Took(200),
        Made(64),
        Made(64),
    ];
    assert_eq!(deck.calls[..wanted.len()], wanted);
    assert_eq!(recording.sound, (0..640).map(number).collect::<Vec<_>>(), "the sound goes on while a press waits");
}

#[test]
fn several_refused_presses_keep_their_order() {
    for (blocks, _) in all_blocks() {
        let mut deck = Diary::new();
        deck.refuse = vec![2, 0, 1, 5, 0, 1];
        let at = [5, 6, 7, 300, 301, 302];
        let script = at.iter().fold(Script::new(20_000), |s, at| s.press(*at, Press::Play));
        run(&mut deck, &script, &blocks);
        assert_eq!(deck.taken().iter().map(|(at, _)| *at).collect::<Vec<_>>(), at, "{blocks:?}");
        for pair in deck.calls.windows(2) {
            assert!(
                !matches!(pair, [Call::Refused(_), Call::Took(_) | Call::Refused(_)]),
                "something was offered right after a refusal, in {blocks:?}"
            );
        }
    }
}

#[test]
fn a_press_that_is_never_taken_stops_the_run_with_an_error() {
    for at in [0, 500, 999] {
        let mut deck = Diary::new();
        deck.refuse = vec![u32::MAX];
        let script = Script::new(1000).press(at, Press::CueUp);
        assert!(
            panic_of(|| run(&mut deck, &script, &Blocks::Same(256))).is_some(),
            "the press at {at} was lost silently"
        );
    }
    let mut deck = Diary::new();
    deck.refuse = vec![1];
    let script = Script::new(1000).press(0, Press::CueUp);
    assert_eq!(panic_of(|| run(&mut deck, &script, &Blocks::Same(256))), None);
}

#[test]
fn the_tracks_that_come_back_are_kept_in_order() {
    let tracks: Vec<Loaded> = (1..=4).map(loaded).collect();
    let mut deck = Diary::new();
    // Three are ready together, and one in the very last block.
    let ready = [300, 300, 300, 2000];
    deck.old = ready
        .into_iter()
        .zip(tracks.iter().map(|l| Loaded { track: Arc::new((*l.track).clone()), beats: Arc::new((*l.beats).clone()) }))
        .rev()
        .collect();
    let recording = run(&mut deck, &Script::new(2048), &Blocks::Same(256));
    assert_eq!(recording.returned.len(), 4);
    for (back, track) in recording.returned.iter().zip(&tracks) {
        assert!(back.track.same(&track.track));
    }
}

/// Where a bad deck does something it may not do, or takes its time.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    Press,
    Render,
    Status,
    TakeBack,
}

/// Does `work` once, in one call of one block.
struct Bad<F: Fn() + Send> {
    place: Place,
    block: usize,
    made: usize,
    done: std::cell::Cell<bool>,
    work: F,
}

impl<F: Fn() + Send> Bad<F> {
    fn new(place: Place, block: usize, work: F) -> Bad<F> {
        Bad { place, block, made: 0, done: false.into(), work }
    }

    fn maybe(&self, here: Place, made: usize) {
        if here == self.place && made == self.block && !self.done.replace(true) {
            (self.work)();
        }
    }
}

impl<F: Fn() + Send> Deck for Bad<F> {
    fn press(&mut self, _: Stamped) -> Result<(), Stamped> {
        self.maybe(Place::Press, self.made);
        Ok(())
    }

    fn render(&mut self, out: &mut [Frame]) {
        self.maybe(Place::Render, self.made);
        out.fill(SILENCE);
        self.made += 1;
    }

    fn status(&self) -> Status {
        // Taken just after the block, so it belongs to the one before.
        self.maybe(Place::Status, self.made.wrapping_sub(1));
        Status::default()
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.maybe(Place::TakeBack, self.made.wrapping_sub(1));
        None
    }

    fn set_rate(&mut self, _: u32) {}
}

/// Ten blocks of 256, with a press in block 3.
fn ten_blocks() -> Script {
    Script::new(2560).press(3 * 256 + 5, Press::Play)
}

#[test]
fn a_deck_that_reserves_memory_anywhere_stops_the_run() {
    for place in [Place::Press, Place::Render, Place::Status, Place::TakeBack] {
        let mut good = Bad::new(place, 3, || {});
        assert_eq!(panic_of(|| run(&mut good, &ten_blocks(), &Blocks::Same(256))), None);
        assert!(good.done.get(), "{place:?} was never called in block 3");
        let mut bad = Bad::new(place, 3, || drop(std::hint::black_box(Box::new(1_u64))));
        assert!(panic_of(|| run(&mut bad, &ten_blocks(), &Blocks::Same(256))).is_some(), "not noticed in {place:?}");
    }
}

/// Keeps the processor busy for at least this long.
fn waste(milliseconds: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(milliseconds) {
        std::hint::spin_loop();
    }
}

#[test]
fn the_time_of_a_block_holds_its_presses_its_sound_and_its_status() {
    for place in [Place::Press, Place::Render, Place::Status] {
        let mut deck = Bad::new(place, 3, || waste(5));
        let recording: Recording = run(&mut deck, &ten_blocks(), &Blocks::Same(256));
        assert!(recording.blocks[3].nanos >= 5_000_000, "{} ns for {place:?}", recording.blocks[3].nanos);
    }
}

#[test]
fn the_slowest_block_is_the_one_that_wastes_time() {
    for block in [0, 4, 8] {
        let made = AtomicUsize::new(0);
        let make = || -> Box<dyn Deck> {
            made.fetch_add(1, Ordering::Relaxed);
            Box::new(Bad::new(Place::Render, block, || waste(5)))
        };
        let found = slowest(&make, &Script::new(2560), 256, 44_100, 5);
        assert_eq!(made.load(Ordering::Relaxed), 5, "each time needs a new deck");
        assert_eq!(found.block, block);
        assert!(found.nanos >= 5_000_000, "{} ns", found.nanos);
    }
}

#[test]
fn the_share_is_the_time_against_the_deadline() {
    for (block, rate) in [(256, 44_100), (256, 96_000), (64, 48_000), (512, 48_000)] {
        let make = || -> Box<dyn Deck> { Box::new(Bad::new(Place::Render, 2, || waste(3))) };
        let found = slowest(&make, &Script::new(10 * block as u64), block, rate, 3);
        let deadline = block as f64 / f64::from(rate) * 1e9;
        let wanted = found.nanos as f64 / deadline;
        assert!((found.share / wanted - 1.0).abs() < 1e-6, "{} instead of {wanted}", found.share);
    }
}

#[test]
fn a_block_that_is_slow_only_once_is_the_fault_of_the_computer() {
    let runs = AtomicUsize::new(0);
    // Another block is slow each time, so no block is slow every time.
    let make =
        || -> Box<dyn Deck> { Box::new(Bad::new(Place::Render, runs.fetch_add(1, Ordering::Relaxed), || waste(40))) };
    let found = slowest(&make, &Script::new(2560), 256, 44_100, 6);
    assert!(found.nanos < 40_000_000, "{} ns", found.nanos);
}

// Saving.

/// A file name that no other test uses, and that goes away with the test.
struct File(PathBuf);

impl File {
    fn new(name: &str) -> File {
        File(Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}.wav", std::process::id())))
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// The parts of a WAV file: name and content.
fn parts(bytes: &[u8]) -> Vec<(&[u8], &[u8])> {
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(u32_at(bytes, 4) as usize, bytes.len() - 8, "the size in the header is wrong");
    assert_eq!(&bytes[8..12], b"WAVE");
    let mut parts = Vec::new();
    let mut at = 12;
    while at < bytes.len() {
        let size = u32_at(bytes, at + 4) as usize;
        parts.push((&bytes[at..at + 4], &bytes[at + 8..at + 8 + size]));
        // A part always ends on an even place.
        at += 8 + size + size % 2;
    }
    parts
}

#[test]
fn a_saved_recording_is_a_float_wav_file_bit_for_bit() {
    let odd = [
        [0.0, -0.0],
        [1.0, -1.0],
        [f32::MIN_POSITIVE, f32::from_bits(1)],
        [7.5, -1e-30],
        [f32::MAX, f32::INFINITY],
        [0.1, f32::NAN],
    ];
    for (name, rate, sound) in [
        ("odd", 44_100, odd.to_vec()),
        ("one", 48_000, vec![[0.25, -0.5]]),
        ("long", 96_000, sounds::low(96_000, 96_000)),
        ("empty", 44_100, vec![]),
    ] {
        let file = File::new(name);
        save(&sound, rate, &file.0).unwrap();
        let bytes = std::fs::read(&file.0).unwrap();
        let parts = parts(&bytes);
        let part = |name: &[u8]| parts.iter().find(|(n, _)| *n == name).map(|(_, content)| *content);
        let format = part(b"fmt ").expect("a format");
        // 3 is floats. FFFE says that the real number comes later, at byte 24.
        let kind = if u16_at(format, 0) == 0xFFFE { u16_at(format, 24) } else { u16_at(format, 0) };
        assert_eq!(kind, 3, "not a file with floats");
        assert_eq!(u16_at(format, 2), 2, "sides");
        assert_eq!(u32_at(format, 4), rate);
        assert_eq!(u32_at(format, 8), rate * 8, "bytes for each second");
        assert_eq!(u16_at(format, 12), 8, "bytes for each frame");
        assert_eq!(u16_at(format, 14), 32, "bits for each number");
        let wanted: Vec<u8> = sound.iter().flatten().flat_map(|n| n.to_le_bytes()).collect();
        assert!(part(b"data") == Some(&wanted), "{name} changed");
    }
}

#[test]
fn saving_again_replaces_the_old_file() {
    let file = File::new("again");
    save(&[[0.5, 0.5]; 1000], 44_100, &file.0).unwrap();
    save(&[[0.5, 0.5]; 10], 44_100, &file.0).unwrap();
    let bytes = std::fs::read(&file.0).unwrap();
    assert!(parts(&bytes).iter().any(|(name, content)| name == b"data" && content.len() == 80));
}

#[test]
fn saving_where_nothing_can_be_written_is_an_error() {
    let nowhere = Path::new(env!("CARGO_TARGET_TMPDIR")).join("no such folder").join("sound.wav");
    assert!(save(&[SILENCE], 44_100, &nowhere).is_err());
}
