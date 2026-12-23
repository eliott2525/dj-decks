//! Plays a script on a deck and keeps everything that came out.

use crate::guard;
use deck_core::{Beats, Deck, Frame, Hand, Loaded, Nudge, Press, Stamped, Status, Track, Wheel};
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

/// Presses, movements of the hand and sample-rate changes at known moments.
#[derive(Debug, Clone, Default)]
pub struct Script {
    /// In the order the owner did them.
    pub presses: Vec<Stamped>,
    /// Where the hand on the wheel is, in the order it was reported.
    pub hands: Vec<Hand>,
    /// How far the edge of the wheel has gone, in the order it was reported.
    pub nudges: Vec<Nudge>,
    /// What the hand is on, told to the deck before the first block. `None` tells it nothing.
    pub wheel: Option<Wheel>,
    /// Sample-rate changes: `(at, rate)` calls [`Deck::set_rate`] just before output frame `at`.
    pub rates: Vec<(u64, u32)>,
    /// How long to play, in output frames.
    pub frames: u64,
}

impl Script {
    pub fn new(frames: u64) -> Script {
        Script { frames, ..Script::default() }
    }

    /// Adds a press that takes effect at output frame `at`, made while the owner was hearing that same frame.
    pub fn press(self, at: u64, press: Press) -> Script {
        self.press_heard(at, at, press)
    }

    /// Adds a press that takes effect at `at`, made while the owner was hearing the older output frame `heard`.
    pub fn press_heard(mut self, at: u64, heard: u64, press: Press) -> Script {
        self.presses.push(Stamped { press, at, heard });
        self
    }

    /// Reports that the hand of touch `touch` is on the wheel at output frame `at`, `gone` seconds of music from where the
    /// touch began.
    pub fn hand(mut self, at: u64, touch: u64, gone: f64) -> Script {
        self.hands.push(Hand { touch, at, gone, on: true });
        self
    }

    /// The hand of touch `touch` lets go at output frame `at`, `gone` seconds of music from where the touch began.
    pub fn release(mut self, at: u64, touch: u64, gone: f64) -> Script {
        self.hands.push(Hand { touch, at, gone, on: false });
        self
    }

    /// Reports that the edge of the wheel wants the track moved by `gone` seconds of music in all, at output frame `at`.
    pub fn nudge(mut self, at: u64, gone: f64) -> Script {
        self.nudges.push(Nudge { at, gone });
        self
    }

    /// What the hand is on.
    pub fn on_wheel(mut self, wheel: Wheel) -> Script {
        self.wheel = Some(wheel);
        self
    }

    /// Calls [`Deck::set_rate`] with `rate` just before output frame `at`.
    pub fn rate(mut self, at: u64, rate: u32) -> Script {
        self.rates.push((at, rate));
        self
    }
}

/// How the sound card asks for sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocks {
    /// Always this many frames.
    Same(usize),
    /// These sizes, over and over. A 0 is allowed as long as one of them isn't.
    Cycle(Vec<usize>),
}

/// What came out of a deck.
#[derive(Debug, Clone, Default)]
pub struct Recording {
    /// Exactly as many frames as the script asked for. The last block is cut if needed.
    pub sound: Vec<Frame>,
    /// One for each block, taken just after it.
    pub blocks: Vec<Block>,
    /// The tracks the deck gave back, in order.
    pub returned: Vec<Loaded>,
}

/// One block of a recording.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    /// The output frame it starts on.
    pub from: u64,
    pub frames: usize,
    /// How long the deck took, in nanoseconds: the presses, the sound, the status and taking back old tracks.
    pub nanos: u64,
    pub status: Status,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PressKind {
    Load {
        track: *const Track,
        beats: *const Beats,
    },
    Beats(*const Beats),
    Play,
    CueDown,
    CueUp,
    Quantize(bool),
    LoopIn,
    LoopOut,
    LoopExit,
    /// Its bits, so that two values can be compared. The same goes for the numbers below.
    Tempo(u64),
    KeyLock(bool),
    LoopBeats(u64),
    LoopHalve,
    LoopDouble,
    Jump(u64),
    Bend(u64),
    Slip(bool),
}

impl PressKind {
    fn of(press: &Press) -> PressKind {
        match press {
            Press::Load(loaded) => {
                PressKind::Load { track: Arc::as_ptr(&loaded.track), beats: Arc::as_ptr(&loaded.beats) }
            }
            Press::Beats(beats) => PressKind::Beats(Arc::as_ptr(beats)),
            Press::Play => PressKind::Play,
            Press::CueDown => PressKind::CueDown,
            Press::CueUp => PressKind::CueUp,
            Press::Quantize(on) => PressKind::Quantize(*on),
            Press::LoopIn => PressKind::LoopIn,
            Press::LoopOut => PressKind::LoopOut,
            Press::LoopExit => PressKind::LoopExit,
            Press::Tempo(to) => PressKind::Tempo(to.to_bits()),
            Press::KeyLock(on) => PressKind::KeyLock(*on),
            Press::LoopBeats(beats) => PressKind::LoopBeats(beats.to_bits()),
            Press::LoopHalve => PressKind::LoopHalve,
            Press::LoopDouble => PressKind::LoopDouble,
            Press::Jump(beats) => PressKind::Jump(beats.to_bits()),
            Press::Bend(to) => PressKind::Bend(to.to_bits()),
            Press::Slip(on) => PressKind::Slip(*on),
        }
    }
}

/// Plays `script` on `deck`.
///
/// Output frames are counted since the deck was made, starting from `deck.status().frame`.
/// Each press is handed over just before the block that contains its `at`, the way a sound card's callback would do it.
/// A press that the deck gives back must be unchanged; it is offered again before the next block, and the presses
/// after it wait their turn. Reports of the hand and of the edge go the same way, each in a line of their own, after the
/// presses of the block.
/// Memory reserved or freed by the deck stops the run with an error, as [`crate::guard::forbid`] does. Each `Load`
/// gives the deck its own track handle and beats copy, and both must be the sole reference when returned. `Beats` gives
/// it its own copy too. In a script with one, the deck may still have the track of beats that come back.
/// Panics if the deck still refuses a press or a report at the end of the script, because it was lost.
pub fn run(deck: &mut dyn Deck, script: &Script, blocks: &Blocks) -> Recording {
    run_with(deck, script, blocks, &mut |_| {})
}

/// Like [`run`], and calls `between` before each block with its first output frame, outside the memory guard and clock.
pub fn run_with(deck: &mut dyn Deck, script: &Script, blocks: &Blocks, between: &mut dyn FnMut(u64)) -> Recording {
    match blocks {
        Blocks::Same(size) => assert!(*size > 0, "block size must be at least 1"),
        Blocks::Cycle(sizes) => {
            assert!(sizes.iter().any(|&size| size > 0), "block cycle must contain at least one non-zero size");
        }
    }

    let origin = guard::forbid(|| deck.status()).frame;
    let total = usize::try_from(script.frames).expect("script frames exceed addressable memory");
    // Fill with NaN so a deck that skips writing or adds onto old output cannot look clean.
    let mut sound = vec![[f32::NAN; 2]; total];
    let mut recorded_blocks = match blocks {
        Blocks::Same(size) => Vec::with_capacity(total.div_ceil(*size)),
        Blocks::Cycle(_) => Vec::new(),
    };
    let mut returned = Vec::new();
    let new_beats = script.presses.iter().any(|stamped| matches!(stamped.press, Press::Beats(_)));
    // Hold owned copies up front so handing a press over and putting it back on refusal never allocates.
    let mut queue: Vec<Option<Stamped>> = script.presses.iter().map(|s| Some(sole_owner(s))).collect();
    let mut rates = script.rates.clone();
    rates.sort_by_key(|&(at, _)| at);
    let mut next_press = 0usize;
    let mut next_rate = 0usize;
    let mut next_hand = 0usize;
    let mut next_nudge = 0usize;
    let mut pos = 0usize;
    let mut cycle_index = 0usize;

    if let Some(wheel) = script.wheel {
        guard::forbid(|| deck.set_wheel(wheel));
    }

    while pos < total {
        let out_frame = origin + pos as u64;
        while next_rate < rates.len() && rates[next_rate].0 <= out_frame {
            deck.set_rate(rates[next_rate].1);
            next_rate += 1;
        }

        let requested = match blocks {
            Blocks::Same(size) => *size,
            Blocks::Cycle(sizes) => {
                let size = sizes[cycle_index];
                cycle_index = (cycle_index + 1) % sizes.len();
                size
            }
        };
        let mut len = requested.min(total - pos);
        if let Some(&(rate_at, _)) = rates.get(next_rate)
            && rate_at > out_frame
            && rate_at < out_frame + len as u64
        {
            len = (rate_at - out_frame) as usize;
        }

        between(out_frame);

        let block_end = out_frame + len as u64;
        let out = &mut sound[pos..pos + len];

        let (status, first_back, mut nanos, mutated_refusal) = guard::forbid(|| {
            let start = Instant::now();
            let mut mutated = false;
            while next_press < queue.len() {
                let due = queue[next_press].as_ref().is_some_and(|s| s.at < block_end);
                if !due {
                    break;
                }
                if let Some(stamped) = queue[next_press].take() {
                    let expected_at = stamped.at;
                    let expected_heard = stamped.heard;
                    let expected_kind = PressKind::of(&stamped.press);
                    match deck.press(stamped) {
                        Ok(()) => next_press += 1,
                        Err(back) => {
                            mutated = back.at != expected_at
                                || back.heard != expected_heard
                                || PressKind::of(&back.press) != expected_kind;
                            queue[next_press] = Some(back);
                            break;
                        }
                    }
                }
            }
            while let Some(&hand) = script.hands.get(next_hand)
                && hand.at < block_end
            {
                match deck.hand(hand) {
                    Ok(()) => next_hand += 1,
                    Err(back) => {
                        mutated |= back.touch != hand.touch
                            || back.at != hand.at
                            || back.gone.to_bits() != hand.gone.to_bits()
                            || back.on != hand.on;
                        break;
                    }
                }
            }
            while let Some(&nudge) = script.nudges.get(next_nudge)
                && nudge.at < block_end
            {
                match deck.nudge(nudge) {
                    Ok(()) => next_nudge += 1,
                    Err(back) => {
                        mutated |= back.at != nudge.at || back.gone.to_bits() != nudge.gone.to_bits();
                        break;
                    }
                }
            }
            deck.render(out);
            let status = deck.status();
            let first_back = deck.take_back();
            let nanos = start.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
            (status, first_back, nanos, mutated)
        });

        assert!(!mutated_refusal, "deck changed a refused press or report before giving it back");

        let mut back = first_back;
        let before = returned.len();
        while let Some(loaded) = back {
            check_sole_owner(&loaded, new_beats);
            returned.push(loaded);
            let (next_back, tb_nanos) = guard::forbid(|| {
                let start = Instant::now();
                let next_back = deck.take_back();
                let nanos = start.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
                (next_back, nanos)
            });
            nanos = nanos.saturating_add(tb_nanos);
            back = next_back;
        }
        if new_beats {
            check_beats_owner(&returned, before);
        }

        recorded_blocks.push(Block { from: out_frame, frames: len, nanos, status });
        pos += len;
    }

    let script_end = origin + script.frames;
    if let Some(Some(lost)) = queue.get(next_press)
        && lost.at < script_end
    {
        panic!("deck still refused press at frame {} when the script ended at {script_end}", lost.at);
    }
    if let Some(lost) = script.hands.get(next_hand)
        && lost.at < script_end
    {
        panic!("deck still refused the hand at frame {} when the script ended at {script_end}", lost.at);
    }
    if let Some(lost) = script.nudges.get(next_nudge)
        && lost.at < script_end
    {
        panic!("deck still refused the edge at frame {} when the script ended at {script_end}", lost.at);
    }

    Recording { sound, blocks: recorded_blocks, returned }
}

/// Gives the deck its own handle to the track (copying no sound) and its own copy of the beats,
/// so dropping either one frees memory inside `guard::forbid` and keeping a clone shows up on return.
fn sole_owner(stamped: &Stamped) -> Stamped {
    let mut stamped = stamped.clone();
    if let Press::Load(loaded) = &mut stamped.press {
        loaded.track = loaded.track.another();
        loaded.beats = Arc::new((*loaded.beats).clone());
    }
    if let Press::Beats(beats) = &mut stamped.press {
        *beats = Arc::new((**beats).clone());
    }
    stamped
}

/// `new_beats` says that the script has a `Press::Beats`. Beats come back with the track that stays on the deck, so then
/// [`check_beats_owner`] counts who has the track.
fn check_sole_owner(loaded: &Loaded, new_beats: bool) {
    let track_refs = Arc::strong_count(&loaded.track);
    assert!(
        new_beats || track_refs == 1,
        "deck kept another reference to a returned track (strong_count = {track_refs})"
    );
    // A weak one can't reach the sound, but dropping the last one still frees memory.
    let weak_refs = Arc::weak_count(&loaded.track) + Arc::weak_count(&loaded.beats);
    assert!(weak_refs == 0, "deck kept a weak reference to a returned track or its beats");
    let beats_refs = Arc::strong_count(&loaded.beats);
    assert!(beats_refs == 1, "deck kept another reference to returned beats (strong_count = {beats_refs})");
}

/// Once the deck has given back all it has, it can have each track of `returned[from..]` one more time: when that track is
/// still on the deck. Before that, more old beats of the same track can wait inside the deck.
fn check_beats_owner(returned: &[Loaded], from: usize) {
    for loaded in &returned[from..] {
        let known = returned.iter().filter(|other| Arc::ptr_eq(&other.track, &loaded.track)).count();
        let track_refs = Arc::strong_count(&loaded.track);
        assert!(
            track_refs <= known + 1,
            "deck kept another reference to a returned track (strong_count = {track_refs})"
        );
    }
}

/// The slowest block of a script.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slowest {
    /// Which block, counted from 0.
    pub block: usize,
    pub nanos: u64,
    /// `nanos` against the time the sound card gives for a block of that size. 1.0 is late.
    pub share: f64,
    /// The largest share in the very first run, where work done only at first use shows up.
    pub first: f64,
}

fn block_share(frames: usize, nanos: u64, rate: u32) -> f64 {
    let deadline_nanos = frames as f64 * 1_000_000_000.0 / f64::from(rate);
    nanos as f64 / deadline_nanos
}

/// Plays the same script `times` times, each time on a new deck from `make`, and keeps the fastest time of each block.
/// A deck always does the same work in the same block, so what the rest of the computer did at that moment goes away and
/// what the deck itself needs stays. Then takes the block with the largest share of its own deadline.
/// `rate` is the output rate until the script changes it. A block's time counts at the rate it was played at.
pub fn slowest(make: &dyn Fn() -> Box<dyn Deck>, script: &Script, block: usize, rate: u32, times: usize) -> Slowest {
    assert!(block > 0, "block size must be at least 1");
    assert!(rate > 0, "sample rate must be at least 1");
    assert!(times > 0, "times must be at least 1");

    let blocks = Blocks::Same(block);
    let mut rates = script.rates.clone();
    rates.sort_by_key(|&(at, _)| at);
    let share_of = |b: &Block| {
        let now = rates.iter().take_while(|&&(at, _)| at <= b.from).last().map_or(rate, |&(_, new)| new);
        block_share(b.frames, b.nanos, now)
    };
    let mut best: Vec<Block> = Vec::new();
    let mut first = 0.0_f64;
    for run_index in 0..times {
        let mut deck = make();
        let rec = run(deck.as_mut(), script, &blocks);
        if run_index == 0 {
            first = rec.blocks.iter().map(share_of).fold(0.0_f64, f64::max);
            best = rec.blocks;
        } else {
            for (slot, b) in best.iter_mut().zip(&rec.blocks) {
                slot.nanos = slot.nanos.min(b.nanos);
            }
        }
    }

    let mut worst: Option<Slowest> = None;
    for (index, block) in best.iter().enumerate() {
        let share = share_of(block);
        if worst.is_none_or(|w| share > w.share) {
            worst = Some(Slowest { block: index, nanos: block.nanos, share, first });
        }
    }
    worst.unwrap_or(Slowest { block: 0, nanos: 0, share: 0.0, first })
}

/// Saves a recording to listen to it: a WAV file with 32-bit floats, bit for bit what the deck made.
pub fn save(sound: &[Frame], rate: u32, path: &Path) -> io::Result<()> {
    if rate == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "sample rate must be at least 1"));
    }
    let byte_rate = rate
        .checked_mul(8)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "sample rate overflows WAV byte rate"))?;
    let data_bytes = sound
        .len()
        .checked_mul(8)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "recording exceeds 4 GB WAV limit"))?;
    let riff_size = data_bytes
        .checked_add(36)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "recording exceeds 4 GB WAV limit"))?;

    let mut out = BufWriter::new(File::create(path)?);
    out.write_all(b"RIFF")?;
    out.write_all(&riff_size.to_le_bytes())?;
    out.write_all(b"WAVE")?;
    out.write_all(b"fmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&3u16.to_le_bytes())?;
    out.write_all(&2u16.to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&byte_rate.to_le_bytes())?;
    out.write_all(&8u16.to_le_bytes())?;
    out.write_all(&32u16.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&data_bytes.to_le_bytes())?;
    for [left, right] in sound {
        out.write_all(&left.to_le_bytes())?;
        out.write_all(&right.to_le_bytes())?;
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_core::{Beats, SILENCE, State, Track};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    struct TestDeck {
        frame: u64,
        refuse_left: usize,
        seen_at: Vec<u64>,
        seen_block_start: Vec<u64>,
        seen_rates: Vec<(u64, u32)>,
        refuse_hands: usize,
        seen_hands: Vec<(u64, Hand)>,
        returned: [Option<Loaded>; 2],
        alloc_on_render: bool,
        slow_block: Option<usize>,
        blocks_rendered: usize,
    }

    impl TestDeck {
        fn new(capacity: usize) -> TestDeck {
            TestDeck {
                frame: 0,
                refuse_left: 0,
                seen_at: Vec::with_capacity(capacity),
                seen_block_start: Vec::with_capacity(capacity),
                seen_rates: Vec::new(),
                refuse_hands: 0,
                seen_hands: Vec::with_capacity(capacity),
                returned: [None, None],
                alloc_on_render: false,
                slow_block: None,
                blocks_rendered: 0,
            }
        }
    }

    impl Deck for TestDeck {
        fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
            if self.refuse_left > 0 {
                self.refuse_left -= 1;
                return Err(press);
            }
            self.seen_at.push(press.at);
            self.seen_block_start.push(self.frame);
            if let Press::Load(loaded) = press.press {
                for slot in &mut self.returned {
                    if slot.is_none() {
                        *slot = Some(loaded);
                        break;
                    }
                }
            }
            Ok(())
        }

        fn render(&mut self, out: &mut [Frame]) {
            if self.alloc_on_render {
                let v = vec![0u8; 64];
                std::hint::black_box(&v);
            }
            if self.slow_block == Some(self.blocks_rendered) {
                let start = Instant::now();
                while start.elapsed() < Duration::from_millis(2) {
                    std::hint::spin_loop();
                }
            }
            for (i, slot) in out.iter_mut().enumerate() {
                let n = (self.frame + i as u64) as f32;
                *slot = [n, -n];
            }
            self.frame += out.len() as u64;
            self.blocks_rendered += 1;
        }

        fn status(&self) -> Status {
            Status { frame: self.frame, state: State::Playing, position: self.frame as f64, ..Status::default() }
        }

        fn take_back(&mut self) -> Option<Loaded> {
            for slot in &mut self.returned {
                if let Some(loaded) = slot.take() {
                    return Some(loaded);
                }
            }
            None
        }

        fn hand(&mut self, hand: Hand) -> Result<(), Hand> {
            if self.refuse_hands > 0 {
                self.refuse_hands -= 1;
                return Err(hand);
            }
            self.seen_hands.push((self.frame, hand));
            Ok(())
        }

        fn set_rate(&mut self, rate: u32) {
            // set_rate may reserve memory.
            self.seen_rates.push((self.frame, rate));
        }
    }

    #[test]
    fn run_cuts_last_block_and_handles_cycle_with_zero() {
        let mut deck = TestDeck::new(4);
        let script = Script::new(10);
        let rec = run(&mut deck, &script, &Blocks::Cycle(vec![0, 4, 0, 3]));
        assert_eq!(rec.sound.len(), 10);
        assert_eq!(rec.blocks.iter().map(|b| b.frames).collect::<Vec<_>>(), vec![0, 4, 0, 3, 0, 3]);
        assert_eq!(rec.blocks.last().unwrap().status.frame, 10);
        assert_eq!(rec.sound[9], [9.0, -9.0]);
    }

    #[test]
    fn run_retries_refused_press_in_order() {
        let mut deck = TestDeck::new(4);
        deck.refuse_left = 1;
        let script = Script::new(30).press(5, Press::Play).press(6, Press::CueDown).press(22, Press::CueUp);
        let rec = run(&mut deck, &script, &Blocks::Same(10));
        assert_eq!(rec.blocks.len(), 3);
        assert_eq!(deck.seen_at, vec![5, 6, 22]);
        assert_eq!(deck.seen_block_start, vec![10, 10, 20]);
    }

    #[test]
    fn run_hands_over_each_report_in_the_block_that_needs_it_and_again_after_a_refusal() {
        let mut deck = TestDeck::new(8);
        deck.refuse_hands = 1;
        let script = Script::new(30).hand(3, 1, 0.0).hand(12, 1, 0.5).release(29, 1, -0.25);
        run(&mut deck, &script, &Blocks::Same(10));
        let hand = |at, gone, on| Hand { touch: 1, at, gone, on };
        assert_eq!(
            deck.seen_hands,
            vec![(10, hand(3, 0.0, true)), (10, hand(12, 0.5, true)), (20, hand(29, -0.25, false))]
        );
    }

    #[test]
    fn run_panics_when_a_report_is_still_refused_at_end() {
        let mut deck = TestDeck::new(4);
        deck.refuse_hands = 10;
        let script = Script::new(20).hand(5, 1, 0.0);
        let res = catch_unwind(AssertUnwindSafe(|| run(&mut deck, &script, &Blocks::Same(10))));
        assert!(res.is_err());
    }

    #[test]
    fn run_panics_when_press_is_still_refused_at_end() {
        let mut deck = TestDeck::new(4);
        deck.refuse_left = 10;
        let script = Script::new(20).press(5, Press::Play);
        let res = catch_unwind(AssertUnwindSafe(|| run(&mut deck, &script, &Blocks::Same(10))));
        assert!(res.is_err());
    }

    #[test]
    fn run_keeps_returned_tracks_and_forbids_deck_alloc() {
        let mut deck = TestDeck::new(4);
        let track = Track::from_frames(44_100, &[[0.5, -0.5]; 4]);
        let beats = Arc::new(Beats::default());
        let loaded1 = Loaded { track: track.clone(), beats: beats.clone() };
        let loaded2 = Loaded { track, beats };
        let script = Script::new(16).press(0, Press::Load(loaded1)).press(2, Press::Load(loaded2));
        let rec = run(&mut deck, &script, &Blocks::Same(8));
        assert_eq!(rec.returned.len(), 2);

        let mut bad_deck = TestDeck::new(0);
        bad_deck.alloc_on_render = true;
        let res = catch_unwind(AssertUnwindSafe(|| run(&mut bad_deck, &Script::new(8), &Blocks::Same(8))));
        assert!(res.is_err());
    }

    #[test]
    fn script_rate_cuts_block_and_calls_set_rate_outside_guard() {
        let mut deck = TestDeck::new(4);
        let script = Script::new(100).rate(25, 48_000).press(25, Press::Play).rate(60, 96_000);
        let rec = run(&mut deck, &script, &Blocks::Same(20));
        assert_eq!(deck.seen_rates, vec![(25, 48_000), (60, 96_000)]);
        assert_eq!(deck.seen_block_start, vec![25]);
        assert_eq!(rec.blocks.iter().map(|b| b.frames).collect::<Vec<_>>(), vec![20, 5, 20, 15, 20, 20]);
    }

    #[test]
    fn run_with_calls_between_outside_guard_with_first_output_frame() {
        let mut deck = TestDeck::new(0);
        let mut seen = Vec::new();
        run_with(&mut deck, &Script::new(30), &Blocks::Same(10), &mut |frame| {
            // Pushing to `seen` allocates, proving `between` is outside `guard::forbid`.
            seen.push(frame);
        });
        assert_eq!(seen, vec![0, 10, 20]);

        let mut seen2 = Vec::new();
        run_with(&mut deck, &Script::new(20), &Blocks::Same(10), &mut |frame| {
            seen2.push(frame);
        });
        assert_eq!(seen2, vec![30, 40]);
    }

    #[test]
    fn slowest_finds_slow_block() {
        let script = Script::new(256 * 4);
        let result = slowest(
            &|| {
                let mut d = TestDeck::new(0);
                d.slow_block = Some(2);
                Box::new(d)
            },
            &script,
            256,
            44_100,
            2,
        );
        assert_eq!(result.block, 2);
        assert!(result.nanos >= 1_500_000, "got {} ns", result.nanos);
        let deadline_ns = 256.0 * 1e9 / 44_100.0;
        assert!((result.share - result.nanos as f64 / deadline_ns).abs() < 1e-9);
        assert!(result.first >= result.share);
    }

    #[test]
    fn save_writes_exact_ieee_float_wav() {
        let sound = vec![[0.25f32, -0.5], [1.0, -1.0], [f32::from_bits(0x3e2a_aaab), 0.0]];
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("deck-bench-test-{nonce}.wav"));
        save(&sound, 48_000, &path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);

        assert_eq!(bytes.len(), 44 + sound.len() * 8);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 36 + (sound.len() * 8) as u32);
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[12..16], b"fmt ");
        assert_eq!(u32::from_le_bytes(bytes[16..20].try_into().unwrap()), 16);
        assert_eq!(u16::from_le_bytes(bytes[20..22].try_into().unwrap()), 3);
        assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().unwrap()), 2);
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), 48_000);
        assert_eq!(u32::from_le_bytes(bytes[28..32].try_into().unwrap()), 48_000 * 8);
        assert_eq!(u16::from_le_bytes(bytes[32..34].try_into().unwrap()), 8);
        assert_eq!(u16::from_le_bytes(bytes[34..36].try_into().unwrap()), 32);
        assert_eq!(&bytes[36..40], b"data");
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), (sound.len() * 8) as u32);

        for (i, [l, r]) in sound.iter().enumerate() {
            let off = 44 + i * 8;
            let got_l = f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
            let got_r = f32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap());
            assert_eq!(got_l.to_bits(), l.to_bits());
            assert_eq!(got_r.to_bits(), r.to_bits());
        }
    }

    #[test]
    fn run_rejects_zero_block_sizes_and_handles_empty_script() {
        let mut deck = TestDeck::new(0);
        let empty = run(&mut deck, &Script::new(0), &Blocks::Same(64));
        assert!(empty.sound.is_empty());
        assert!(empty.blocks.is_empty());

        let zero_same = catch_unwind(AssertUnwindSafe(|| run(&mut deck, &Script::new(8), &Blocks::Same(0))));
        assert!(zero_same.is_err());

        let zero_cycle = catch_unwind(AssertUnwindSafe(|| run(&mut deck, &Script::new(8), &Blocks::Cycle(vec![0, 0]))));
        assert!(zero_cycle.is_err());
    }

    #[test]
    fn run_ignores_presses_at_or_after_script_end() {
        let mut deck = TestDeck::new(4);
        let script = Script::new(16).press(4, Press::Play).press(16, Press::CueDown).press(30, Press::CueUp);
        let rec = run(&mut deck, &script, &Blocks::Same(8));
        assert_eq!(rec.sound.len(), 16);
        assert_eq!(deck.seen_at, vec![4]);
    }

    #[test]
    fn run_forbids_allocation_in_take_back() {
        struct BadTakeBack;
        impl Deck for BadTakeBack {
            fn press(&mut self, _: Stamped) -> Result<(), Stamped> {
                Ok(())
            }
            fn render(&mut self, out: &mut [Frame]) {
                out.fill(SILENCE);
            }
            fn status(&self) -> Status {
                Status::default()
            }
            fn take_back(&mut self) -> Option<Loaded> {
                let v = vec![0u8; 32];
                std::hint::black_box(&v);
                None
            }
            fn set_rate(&mut self, _: u32) {}
        }

        let mut deck = BadTakeBack;
        let res = catch_unwind(AssertUnwindSafe(|| run(&mut deck, &Script::new(8), &Blocks::Same(8))));
        assert!(res.is_err());
    }
}
