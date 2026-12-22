//! Where the rules of loops meet those of tempo and key lock: rules 28, 29, 31, 34 and 37 at any speed, on every way of
//! reading, and in falls.

use deck_core::{
    Beats, CHUNK, Deck, Engine, Frame, LOOP_LONG_MS, LOOP_SHORT_MS, Loaded, Loop, Press, SILENCE, Stamped, State,
    Status, Stretch, TEMPO_MAX, Track, TrackWriter, blend_at, frames_in, rise,
};
use std::sync::Arc;

const R: u32 = 44_100;
/// 2 ms at that rate: the rise of a start.
const S: u64 = 88;
/// The blend of a jump and the shortest one, in output frames.
const B: usize = (LOOP_LONG_MS * R as f64 / 1000.0) as usize;
const SHORT: usize = (LOOP_SHORT_MS * R as f64 / 1000.0) as usize;

const TEMPOS: [f64; 5] = [-TEMPO_MAX, -0.03, 0.0, 0.08, TEMPO_MAX];

/// A grain machine that gives back its material along the line. The sounds here change slowly, so a perfect one would
/// give the same.
struct Follow {
    before: Frame,
}

const HOP: usize = 64;
const REACH: usize = 1024;

impl Stretch for Follow {
    fn hop(&self) -> usize {
        HOP
    }
    fn reach(&self) -> usize {
        REACH
    }
    fn behind(&self) -> usize {
        HOP
    }
    fn lead(&self) -> usize {
        1
    }
    fn begin(&mut self) {
        self.before = SILENCE;
    }
    fn grain(&mut self, material: &[Frame], _moved: usize, out: &mut [Frame]) {
        let now = material[REACH];
        for (i, frame) in out.iter_mut().enumerate() {
            let part = i as f32 / HOP as f32;
            *frame = [0, 1].map(|side| self.before[side] * (1.0 - part) + now[side] * part);
        }
        self.before = now;
    }
}

fn follow(_rate: u32) -> Box<dyn Stretch> {
    Box::new(Follow { before: SILENCE })
}

fn press(deck: &mut Engine, at: u64, heard: u64, press: Press) {
    assert!(deck.press(Stamped { press, at, heard }).is_ok(), "the deck refused a press");
}

/// Renders up to output frame `end`.
fn render_to(deck: &mut Engine, end: u64, block: usize) -> Vec<Frame> {
    let frames = end - deck.status().frame;
    render_more(deck, frames, block)
}

fn render_more(deck: &mut Engine, frames: u64, block: usize) -> Vec<Frame> {
    let mut out = vec![[f32::NAN; 2]; frames as usize];
    for part in out.chunks_mut(block) {
        deck.render(part);
    }
    out
}

/// A deck that plays `track` from output frame 0.
fn start(track: Arc<Track>, beats: Beats, tempo: f64, key_lock: bool) -> Engine {
    let mut deck = Engine::with_key_lock(R, Some(follow));
    deck.set_loop_blend(LOOP_LONG_MS);
    press(&mut deck, 0, 0, Press::Load(Loaded { track, beats: Arc::new(beats) }));
    press(&mut deck, 0, 0, Press::Tempo(tempo));
    press(&mut deck, 0, 0, Press::KeyLock(key_lock));
    press(&mut deck, 0, 0, Press::Play);
    deck
}

/// The steepest step between two frames, and where it is.
fn steepest(sound: &[Frame]) -> (usize, f32) {
    let step = |two: &[Frame]| (two[1][0] - two[0][0]).abs().max((two[1][1] - two[0][1]).abs());
    sound.windows(2).map(step).enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
}

/// The same moment, apart from the button of key lock.
fn same_status(a: Status, b: Status) -> bool {
    Status { key_lock: b.key_lock, ..a } == b
}

const START: u64 = 20_000;
const END: u64 = 40_000;

/// The loop goes from `START` to `END`. The first half of it is on the right side, and so is what comes before. The rest
/// is on the left. So during a jump the left side is the volume of the old lap, and the right side that of the new one.
fn two_halves(file: u32, len: u64) -> Arc<Track> {
    let frames: Vec<Frame> = (0..len).map(|p| if p < 30_000 { [0.0, 1.0] } else { [1.0, 0.0] }).collect();
    Track::from_frames(file, &frames)
}

/// One way to a way back of rule 29.
#[derive(Debug, Clone, Copy)]
struct Case {
    file: u32,
    len: u64,
    tempo: f64,
    key_lock: bool,
    /// Loop out comes this long after the end of the loop. `None`: well before it.
    late: Option<u64>,
    /// Exit comes this long after the first blend began.
    exit: u64,
    /// Tempo moves, counted from the beginning of the first blend.
    moves: &'static [(u64, f64)],
    /// The length of a blend, in milliseconds.
    ms: f64,
}

impl Case {
    fn deck(&self) -> Engine {
        let beats = Beats::new([START as f64, END as f64]);
        let mut deck = start(two_halves(self.file, self.len), beats, self.tempo, self.key_lock);
        deck.set_loop_blend(self.ms);
        press(&mut deck, 0, 0, Press::Quantize(true));
        deck
    }

    /// The length of a whole blend, in output frames.
    fn whole(&self) -> usize {
        (self.ms * f64::from(R) / 1000.0) as usize
    }

    /// The first output frame at a place, on the straight line.
    fn when(&self, place: u64) -> u64 {
        let step = f64::from(self.file) / f64::from(R) * (1.0 + self.tempo);
        S + (place as f64 / step - 1e-6).ceil() as u64
    }

    /// The frame where the first blend begins.
    fn first(&self) -> u64 {
        let end = self.when(END);
        self.late.map_or(end - self.whole() as u64, |late| end + late)
    }

    /// How long the first blend lasts. A late one ends where the old lap runs out of track (rule 31).
    fn first_len(&self) -> usize {
        let left = self.when(self.len).saturating_sub(self.first()) as usize;
        if self.late.is_some() && (SHORT..self.whole()).contains(&left) { left } else { self.whole() }
    }

    /// The deck with every press on it, and the frame of the Exit.
    fn pressed(&self) -> (Engine, u64) {
        let mut deck = self.deck();
        let (first, at) = (self.first(), self.first() + self.exit);
        let marked = self.when(START);
        press(&mut deck, marked, marked, Press::LoopIn);
        let out = if self.late.is_some() { first } else { self.when(35_000) };
        press(&mut deck, out, out, Press::LoopOut);
        let mut exited = false;
        for &(after, tempo) in self.moves {
            if after >= self.exit && !exited {
                press(&mut deck, at, first - 1, Press::LoopExit);
                exited = true;
            }
            press(&mut deck, first + after, first + after, Press::Tempo(tempo));
        }
        if !exited {
            press(&mut deck, at, first - 1, Press::LoopExit);
        }
        (deck, at)
    }

    /// The volume of the new lap at output frame `n`, as rule 29 says it, and the frame where the way back is over.
    fn new_lap(&self, n: u64) -> (f32, u64) {
        let (first, at) = (self.first(), self.first() + self.exit);
        let since = |from: u64| n.saturating_sub(from) as usize;
        let (first_len, exit) = (self.first_len(), self.exit as usize);
        let n1 = if n < first { 0.0 } else { blend_at(since(first), first_len)[1] };
        let len = if exit < first_len { (first_len - exit).max(SHORT) } else { SHORT };
        let n2 = if n < at { 0.0 } else { blend_at(since(at), len)[1] };
        (n1 * (1.0 - n2), at + len as u64)
    }
}

/// Checks the volumes of both laps, from before the first blend to well after the way back. `exact` is off when the
/// first blend is in the material of the machine, where it goes at the speed of the track.
fn check_way_back(case: Case, exact: bool) {
    let (mut deck, at) = case.pressed();
    let from = case.first() - 100;
    render_to(&mut deck, from, 256);
    let (_, end) = case.new_lap(at);
    let sound = render_to(&mut deck, end + 9000, 256);
    for (n, &[old, new]) in (from..).zip(&sound) {
        assert!((old + new - 1.0).abs() < 4e-3, "{case:?}: at {n} both laps together are at {}", old + new);
        let wanted = case.new_lap(n).0;
        if exact || n >= end {
            assert!((new - wanted).abs() < 4e-3, "{case:?}: at {n} the new lap is at {new}, not {wanted}");
        }
    }
    let (i, step) = steepest(&sound);
    assert!(step < 0.02, "{case:?}: a step of {step} at {}", from + i as u64);
    // The deck goes on from the lap that was heard.
    let status = deck.status();
    assert_eq!((status.state, status.looping), (State::Playing, None), "{case:?}");
    assert!(status.position > END as f64 + 5000.0, "{case:?}: at {}", status.position);
}

const PLAIN: Case =
    Case { file: R, len: 90_000, tempo: 0.0, key_lock: false, late: None, exit: 0, moves: &[], ms: LOOP_LONG_MS };

/// Rule 29 at every speed. Exit comes early in the blend, late in it, less than 5 ms before its end, and after it.
#[test]
fn the_way_back_has_the_same_volumes_at_every_tempo() {
    for file in [R, 48_000] {
        for tempo in TEMPOS {
            for exit in [1, 400, B as u64 - 100, B as u64 + 300] {
                for late in [None, Some(700)] {
                    let case = Case { file, tempo, exit, late, ..PLAIN };
                    check_way_back(case, true);
                    let natural_or_late = tempo == 0.0 || late.is_some();
                    check_way_back(Case { key_lock: true, ..case }, natural_or_late);
                }
            }
        }
    }
}

/// Rule 29: once the first blend is over, the way back takes 5 ms, whatever length is set.
#[test]
fn the_way_back_has_its_own_length_at_every_tempo() {
    for tempo in TEMPOS {
        for ms in [LOOP_SHORT_MS, 10.0, 25.0, LOOP_LONG_MS] {
            for late in [None, Some(700)] {
                let mut case = Case { tempo, late, ms, ..PLAIN };
                for exit in [case.whole() / 2, case.whole() + 1, case.whole() + 150] {
                    case.exit = exit as u64;
                    check_way_back(case, true);
                    let natural_or_late = tempo == 0.0 || late.is_some();
                    check_way_back(Case { key_lock: true, ..case }, natural_or_late);
                }
            }
        }
    }
}

/// Rules 29 and 32: a slower tempo moves the jump to after its blend, and the Exit comes in between.
#[test]
fn an_exit_between_the_blend_and_a_delayed_jump_goes_back_in_5_ms() {
    const SLOWER: &[(u64, f64)] = &[(300, -0.16)];
    for key_lock in [false, true] {
        let case = Case { exit: B as u64 + 50, moves: SLOWER, key_lock, ..PLAIN };
        check_way_back(case, true);
    }
}

/// Rule 46: a blend that has begun keeps its length in output frames, also the second one, whatever the tempo does.
#[test]
fn tempo_moves_do_not_change_the_length_of_the_way_back() {
    const BEFORE: &[(u64, f64)] = &[(300, 0.16)];
    const DURING: &[(u64, f64)] = &[(600, -0.16)];
    const MANY: &[(u64, f64)] = &[(200, 0.1), (450, -0.12), (500, 0.16), (501, -0.05), (900, 0.0), (1500, 0.07)];
    for tempo in [-0.1, 0.0, 0.1] {
        for moves in [BEFORE, DURING, MANY] {
            for late in [None, Some(700)] {
                let case = Case { tempo, late, exit: 500, moves, ..PLAIN };
                check_way_back(case, true);
                let natural_or_late = tempo == 0.0 || late.is_some();
                check_way_back(Case { key_lock: true, ..case }, natural_or_late);
            }
        }
    }
}

/// Rules 5 and 35: a stop during the way back multiplies both laps, and the way back goes on under it.
#[test]
fn a_stop_during_the_way_back_falls_with_both_blends() {
    let fall = rise(frames_in(10.0, R) as usize);
    for tempo in TEMPOS {
        for (late, key_lock) in [(None, false), (Some(700), false), (Some(700), true)] {
            let case = Case { tempo, late, key_lock, exit: 500, ..PLAIN };
            let (mut deck, at) = case.pressed();
            let stop = at + 300;
            press(&mut deck, stop, stop, Press::Play);
            render_to(&mut deck, stop, 256);
            let sound = render_to(&mut deck, stop + 600, 77);
            for (k, &[old, new]) in sound.iter().enumerate() {
                let volume = 1.0 - fall.get(k).copied().unwrap_or(1.0);
                let wanted = case.new_lap(stop + k as u64).0;
                assert!((new - wanted * volume).abs() < 4e-3, "{case:?}: {k} after the stop the new lap is at {new}");
                assert!((old + new - volume).abs() < 4e-3, "{case:?}: {k} after the stop, {} in all", old + new);
            }
        }
    }
}

/// Rule 29: the lap that was heard reaches the end of the track during the way back. The deck pauses there, and the new
/// lap still falls as in the two blends.
#[test]
fn the_track_ends_during_the_way_back() {
    for tempo in TEMPOS {
        for (late, exit, after, key_lock) in [
            (None, B as u64 - 100, 60, false),
            (None, B as u64 - 100, 60, true),
            (Some(10), 200, 400, false),
            (Some(10), 200, 400, true),
        ] {
            let case = Case { tempo, late, exit, key_lock, len: END + after, ..PLAIN };
            let (mut deck, at) = case.pressed();
            render_to(&mut deck, at, 256);
            let end = case.new_lap(at).1;
            let sound = render_to(&mut deck, end + 600, 256);
            let status = deck.status();
            assert_eq!((status.state, status.position), (State::Paused, case.len as f64), "{case:?}");
            let right: Vec<Frame> = sound.iter().map(|f| [0.0, f[1]]).collect();
            let (i, step) = steepest(&right);
            assert!(step < 0.02, "{case:?}: the new lap has a step of {step}, {i} after Exit");
            assert!(right[(end - at) as usize..].iter().all(|f| f[1].abs() < 1e-3), "{case:?}: it still sounds");
            if !key_lock || tempo == 0.0 || late.is_some() {
                for (n, f) in (at..end).zip(&right) {
                    let wanted = case.new_lap(n).0;
                    assert!((f[1] - wanted).abs() < 4e-3, "{case:?}: at {n} the new lap is at {}, not {wanted}", f[1]);
                }
            }
        }
    }
}

/// Plays a constant sound of 0.5 of which only the first [`CHUNK`] is decoded.
fn half_decoded(tempo: f64, key_lock: bool) -> (Engine, TrackWriter) {
    let (mut writer, track) = Track::new(R, None);
    writer.push(&vec![[0.5; 2]; CHUNK]).unwrap();
    (start(track, Beats::default(), tempo, key_lock), writer)
}

/// Rule 31: a late blend ends where the old lap runs out of decoded file. A faster track needs more numbers after each
/// place, and a machine reads ahead, so for them that comes earlier. Both laps have the same sound, so nothing may show.
#[test]
fn a_late_loop_out_near_the_decoded_edge_makes_no_hole_at_any_tempo() {
    for tempo in TEMPOS {
        for key_lock in [false, true] {
            let speed = 1.0 + tempo;
            let ahead = if key_lock { REACH as f64 + HOP as f64 * speed.max(1.0) + 20.0 } else { 0.0 };
            // The fall of rule 24 must not have begun: it needs its 10 ms, and what the filter reads after a place.
            for spare in [0.0, 150.0, 400.0, 900.0] {
                let place = CHUNK as f64 - 441.0 * speed - 160.0 - ahead - spare;
                let when = |p: f64| S + (p / speed) as u64;
                let (mut deck, _writer) = half_decoded(tempo, key_lock);
                press(&mut deck, when(5000.0), when(5000.0), Press::LoopIn);
                press(&mut deck, when(place), when(place - 100.0), Press::LoopOut);
                let sound = render_to(&mut deck, 40_000, 256);
                let status = deck.status();
                let name = format!("tempo {tempo}, key lock {key_lock}, {spare} to spare");
                assert!(status.looping.is_some(), "{name}: no loop");
                assert_eq!(status.missing, 0, "{name}");
                // Between two numbers, the hard beginning of the file still rings for a moment.
                for (n, f) in sound.iter().enumerate().skip(S as usize + 100) {
                    assert!((f[0] - 0.5).abs() < 2e-3, "{name}: {} at {n}", f[0]);
                }
            }
        }
    }
}

/// Rule 37: a Loop out in a hole brings the sound back once, on the lap that has begun by then. With key lock the machine
/// begins again, and the laps are the same.
#[test]
fn a_loop_out_in_a_hole_comes_back_once_with_key_lock() {
    for tempo in TEMPOS {
        let play = |key_lock: bool| {
            let (mut deck, _writer) = half_decoded(tempo, key_lock);
            let when = |p: f64| S + (p / (1.0 + tempo)) as u64;
            press(&mut deck, when(3000.0), when(3000.0), Press::LoopIn);
            let out = when(17_300.0);
            press(&mut deck, out, when(15_000.0), Press::LoopOut);
            let before = render_to(&mut deck, out, 128);
            assert_eq!(before.last(), Some(&SILENCE), "tempo {tempo}: no hole");
            let mut sound = Vec::new();
            let mut statuses = Vec::new();
            for _ in 0..500 {
                sound.extend(render_more(&mut deck, 128, 128));
                statuses.push(deck.status());
            }
            (sound, statuses)
        };
        let (direct, wanted) = play(false);
        let (locked, statuses) = play(true);
        for (a, b) in statuses.iter().zip(&wanted) {
            assert!(same_status(Status { missing: b.missing, ..*a }, *b), "tempo {tempo}: {a:?} is not {b:?}");
        }
        for sound in [&direct, &locked] {
            let up = sound.iter().position(|f| f[0] > 0.499).unwrap();
            assert!(sound[..up].windows(2).all(|two| two[1][0] >= two[0][0]), "tempo {tempo}: not one rise");
            assert!(up <= S as usize + 1, "tempo {tempo}: the sound came back after {up}");
            assert!(sound[up..].iter().all(|f| (f[0] - 0.5).abs() < 2e-3), "tempo {tempo}: it fell again");
        }
        if tempo == 0.0 {
            assert_eq!(direct, locked);
        }
    }
}

/// Rule 37: a loop can end one frame after the track, because a beat is rarely on a whole frame. The deck goes round, and
/// never stops at the end.
#[test]
fn a_loop_that_ends_one_frame_after_the_track_goes_round_at_every_tempo() {
    const LEN: u64 = 30_000;
    let track = Track::from_frames(R, &vec![[0.5; 2]; LEN as usize]);
    // The start is rounded up by half a frame, and so is the length.
    let beats = || Beats::new([10_001.0, 20_000.5, LEN as f64]);
    for tempo in TEMPOS {
        let mut decks = [false, true].map(|key_lock| {
            let mut deck = start(track.clone(), beats(), tempo, key_lock);
            let when = |p: f64| S + (p / (1.0 + tempo)) as u64;
            press(&mut deck, 0, 0, Press::Quantize(true));
            press(&mut deck, when(20_100.0), when(20_100.0), Press::LoopIn);
            press(&mut deck, when(29_000.0), when(29_000.0), Press::LoopOut);
            render_to(&mut deck, when(29_500.0), 256);
            deck
        });
        let on = Loop { start: 20_001, length: 9_999.5 };
        assert_eq!(on.start + on.behind(1), LEN + 1);
        for _ in 0..1500 {
            let [direct, locked] = &mut decks;
            let end = direct.status().frame + 61;
            for deck in [&mut *direct, &mut *locked] {
                for f in render_to(deck, end, 61) {
                    // The frame after the end is silent, at a volume of 0 as good as.
                    assert!((f[0] - 0.5).abs() < 4e-3, "tempo {tempo}: {} before {end}", f[0]);
                }
            }
            let (a, b) = (direct.status(), locked.status());
            assert!(same_status(b, a), "tempo {tempo}: {b:?} is not {a:?}");
            assert_eq!((a.state, a.looping), (State::Playing, Some(on)));
        }
        // Without the loop, the track ends at its last frame on both.
        for deck in &mut decks {
            let now = deck.status().frame;
            press(deck, now, now, Press::LoopExit);
            render_to(deck, now + 13_000, 61);
        }
        let [a, b] = decks.map(|deck| deck.status());
        assert!(same_status(b, a), "tempo {tempo}: {b:?} is not {a:?}");
        assert_eq!((a.state, a.position), (State::Paused, LEN as f64));
    }
}

/// The same numbers on every machine.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }

    fn tempo(&mut self) -> f64 {
        TEMPOS[self.below(5) as usize]
    }
}

/// Hands the same presses to a deck without key lock, to one with it, and to one where it is switched all the time.
/// Checks that they are at the same moment all along (rule 48), and that the blocks don't matter. Gives the sounds.
fn three_decks(track: &Arc<Track>, presses: &[(u64, u64, Press)], end: u64, seed: u64) -> [Vec<Frame>; 3] {
    let play = |key_lock: bool, switched: bool, block: usize| {
        let mut deck = start(track.clone(), Beats::default(), 0.0, key_lock);
        let mut sound = Vec::new();
        let mut statuses = Vec::new();
        let mut next = presses.iter().peekable();
        let mut dice = Dice(seed);
        let mut on = key_lock;
        while deck.status().frame < end {
            // Presses go in block by block: a deck keeps only 64 of them.
            let until = deck.status().frame + 1000;
            while let Some((at, heard, what)) = next.next_if(|(at, _, _)| *at < until) {
                press(&mut deck, *at, *heard, what.clone());
                if switched && dice.below(3) == 0 {
                    on = !on;
                    press(&mut deck, *at + dice.below(290), *heard, Press::KeyLock(on));
                }
            }
            for _ in 0..10 {
                sound.extend(render_more(&mut deck, 100, block));
                statuses.push(deck.status());
            }
        }
        (sound, statuses)
    };
    let (direct, wanted) = play(false, false, 100);
    let locked = play(true, false, 100);
    let mixed = play(true, true, 100);
    for (name, one) in [("key lock", &locked), ("switched", &mixed)] {
        for (a, b) in one.1.iter().zip(&wanted) {
            assert!(same_status(*a, *b), "seed {seed}, {name}: {a:?} is not {b:?}");
        }
    }
    assert!(play(true, false, 7).0 == locked.0, "seed {seed}: the blocks matter");
    assert!(play(true, true, 33).0 == mixed.0, "seed {seed}: the blocks matter when it is switched");
    [direct, locked.0, mixed.0]
}

/// Every lap has the same sound, so no blend may show, whatever comes during it: the volumes always add up to 1.
#[test]
fn loops_exits_and_moves_never_make_a_hole_or_a_click() {
    let track = Track::repeating(R, &vec![[0.5; 2]; CHUNK], 30);
    for seed in 1..=24 {
        let mut dice = Dice(seed * 7919);
        let mut presses = Vec::new();
        let mut at = 8000;
        while at < 90_000 {
            at += 500 + dice.below(2500);
            let what = match dice.below(8) {
                0 | 1 => Press::LoopIn,
                2..=4 => Press::LoopOut,
                5 | 6 => Press::LoopExit,
                _ => Press::Tempo(dice.tempo()),
            };
            presses.push((at, at - dice.below(3000), what));
        }
        for (i, sound) in three_decks(&track, &presses, 100_000, seed).iter().enumerate() {
            for (n, f) in sound.iter().enumerate().skip(S as usize + 1) {
                assert!((f[0] - 0.5).abs() < 2e-3, "seed {seed}, deck {i}: {} at {n}", f[0]);
            }
        }
    }
}

/// The same with stops, starts and the end of the track. The track begins and ends silent, so no step may be steeper than
/// a start and the falls that can go on under it.
#[test]
fn stops_and_the_end_of_the_track_never_click() {
    const LEN: usize = 40_000;
    let level = |p: usize| 0.5 * (p.min(LEN - 1 - p) as f32 / 4000.0).min(1.0);
    let frames: Vec<Frame> = (0..LEN).map(|p| [level(p); 2]).collect();
    let track = Track::from_frames(R, &frames);
    for seed in 1..=24 {
        let mut dice = Dice(seed * 104_729);
        let mut presses = Vec::new();
        let mut at = 3000;
        while at < 110_000 {
            at += 300 + dice.below(4000);
            let what = match dice.below(12) {
                0 | 1 => Press::LoopIn,
                2..=4 => Press::LoopOut,
                5 | 6 => Press::LoopExit,
                7 | 8 => Press::Play,
                9 => Press::CueDown,
                10 => Press::CueUp,
                _ => Press::Tempo(dice.tempo()),
            };
            presses.push((at, at - dice.below(2500), what));
        }
        for (i, sound) in three_decks(&track, &presses, 120_000, seed).iter().enumerate() {
            let (n, step) = steepest(sound);
            assert!(step < 0.02, "seed {seed}, deck {i}: a step of {step} at {n}");
        }
    }
}

/// Rules 24 and 53: as long as the decoder adds nothing, the blocks don't change when the sound goes and comes back. The
/// moves come in holes too, where what the filter needs changes with the speed.
#[test]
fn the_blocks_never_matter_near_the_decoded_edge() {
    for seed in 1..=60 {
        let mut dice = Dice(seed * 15_485_863);
        let file = [R, 48_000, 96_000][dice.below(3) as usize];
        let sound: Vec<Frame> = (0..CHUNK).map(|p| [(p as f32 * 0.03).sin(), (p as f32 * 0.011).cos()]).collect();
        let (mut writer, track) = Track::new(file, None);
        writer.push(&sound).unwrap();
        // The output frame that plays the last decoded frame, more or less.
        let edge = CHUNK as u64 * u64::from(R) / u64::from(file);
        let mut presses = vec![(edge / 8, edge / 8, Press::LoopIn)];
        let mut at = edge - 1500 + dice.below(1200);
        for _ in 0..12 {
            let what = match dice.below(6) {
                0 => Press::LoopIn,
                1 | 2 => Press::LoopOut,
                3 => Press::LoopExit,
                _ => Press::Tempo(dice.tempo()),
            };
            presses.push((at, at - dice.below(900), what));
            at += dice.below(1300);
        }
        for key_lock in [false, true] {
            let play = |block: usize| {
                let mut deck = start(track.clone(), Beats::default(), 0.0, key_lock);
                for (at, heard, what) in &presses {
                    press(&mut deck, *at, *heard, what.clone());
                }
                (render_to(&mut deck, edge + 24_000, block), deck.status())
            };
            let wanted = play(1);
            for block in [64, 127, 512, 2206] {
                let got = play(block);
                let first = got.0.iter().zip(&wanted.0).position(|(a, b)| a != b);
                assert_eq!(first, None, "seed {seed}, a file of {file}, key lock {key_lock}, blocks of {block}");
                assert_eq!(got.1, wanted.1, "seed {seed}, a file of {file}, key lock {key_lock}, blocks of {block}");
            }
        }
    }
}

/// Each frame of the track says its place.
const PLACES: f32 = 60_000.0;

/// At 0% every way of reading is on the line. So wherever a new sound begins, it is at the position from its first frame
/// on: after a hole, a late Loop out, a way back, a switch of key lock and a new rate of the card (rules 24, 26, 51, 53).
#[test]
fn at_zero_every_new_sound_begins_at_its_place() {
    let frames: Vec<Frame> = (0..PLACES as usize).map(|p| [p as f32 / PLACES; 2]).collect();
    // `moved`: the slider left 0% and came back, so the places have a fraction and the machine plays.
    for moved in [false, true] {
        let make = |decoded: usize| {
            let (mut writer, track) = Track::new(R, None);
            writer.push(&frames[..decoded]).unwrap();
            let mut deck = start(track, Beats::default(), 0.0, true);
            if moved {
                press(&mut deck, 3000, 3000, Press::Tempo(0.0777));
                press(&mut deck, 5000, 5000, Press::Tempo(0.0));
            }
            (deck, writer)
        };
        let on_line = |deck: &mut Engine, until: u64, what: &str| {
            while deck.status().frame < until {
                let status = deck.status();
                let place = f64::from(render_more(deck, 1, 1)[0][0] * PLACES);
                let apart = (place - status.position).abs();
                assert!(apart < 0.8, "{what}, moved {moved}: {place} sounds at {status:?}");
            }
        };

        let (mut deck, mut writer) = make(CHUNK);
        let back = 20_000;
        assert_eq!(render_to(&mut deck, back, 256).last(), Some(&SILENCE));
        writer.push(&frames[CHUNK..]).unwrap();
        writer.finish();
        render_to(&mut deck, back + S, 1);
        on_line(&mut deck, back + 9000, "after a hole");

        let (mut deck, writer) = make(frames.len());
        writer.finish();
        let blend = B as u64;
        press(&mut deck, 10_000, 10_000, Press::LoopIn);
        press(&mut deck, 18_000, 17_000, Press::LoopOut);
        press(&mut deck, 20_300, 17_900, Press::LoopExit);
        press(&mut deck, 26_000, 26_000, Press::KeyLock(false));
        press(&mut deck, 27_000, 27_000, Press::KeyLock(true));
        render_to(&mut deck, 9000, 256);
        on_line(&mut deck, 18_000, "before the loop");
        render_to(&mut deck, 18_000 + blend, 256);
        on_line(&mut deck, 20_300, "after a late Loop out");
        render_to(&mut deck, 20_300 + blend, 256);
        on_line(&mut deck, 32_000, "after a way back");
        deck.set_rate(48_000);
        render_to(&mut deck, 32_000 + 96, 256);
        on_line(&mut deck, 36_000, "on another card");
    }
}

/// Rule 49: the blend to the machine begins at most 60 ms after the press, also when the slider moves during the 2 ms of
/// the start, where the move itself waits.
#[test]
fn the_machine_is_ready_60_ms_after_a_move_during_the_start() {
    struct Loud;
    impl Stretch for Loud {
        fn hop(&self) -> usize {
            HOP
        }
        fn reach(&self) -> usize {
            REACH
        }
        fn behind(&self) -> usize {
            HOP
        }
        fn lead(&self) -> usize {
            1
        }
        fn begin(&mut self) {}
        fn grain(&mut self, _material: &[Frame], _moved: usize, out: &mut [Frame]) {
            out.fill([2.0; 2]);
        }
    }
    let ready = frames_in(60.0, R);
    for moves in [vec![0], vec![1], vec![50], vec![87], vec![88], vec![10, 70]] {
        let mut deck = Engine::with_key_lock(R, Some(|_| Box::new(Loud)));
        deck.set_loop_blend(LOOP_LONG_MS);
        let track = Track::from_frames(R, &vec![[0.5; 2]; 20_000]);
        press(&mut deck, 0, 0, Press::Load(Loaded { track, beats: Arc::default() }));
        press(&mut deck, 0, 0, Press::KeyLock(true));
        press(&mut deck, 0, 0, Press::Play);
        for at in &moves {
            press(&mut deck, *at, *at, Press::Tempo(0.1));
        }
        let sound = render_to(&mut deck, 5000, 256);
        let first = sound.iter().position(|f| f[0] > 0.6).unwrap() as u64;
        // The sound goes from 0.5 to 2 in the 10 ms of the blend, so it says how far the blend is.
        let begins = first.saturating_sub((0..441).position(|i| blend_at(i, 441)[1] > 0.1 / 1.5).unwrap() as u64);
        assert_eq!(begins, moves.last().unwrap() + ready, "moves at {moves:?}");
    }
}

/// The sound says where the track is.
fn ramp() -> Arc<Track> {
    let frames: Vec<Frame> = (0..100_000).map(|p| [p as f32 / 100_000.0; 2]).collect();
    Track::from_frames(R, &frames)
}

/// A loop of 1764 frames (40 ms). Loop out comes late, so the first blend, of 20 ms, begins in lap 1. The Exit was heard
/// before the loop, and it comes during the blend from lap 2 to lap 3. So its way back to lap 0 waits for the end of that
/// blend. Gives the deck at the Exit.
fn way_back_that_waits(tempo: f64, key_lock: bool) -> Engine {
    let when = |place: f64| S + (place / (1.0 + tempo)).ceil() as u64;
    let mut deck = start(ramp(), Beats::default(), tempo, key_lock);
    press(&mut deck, when(10_000.0), when(10_000.0), Press::LoopIn);
    let out = when(12_500.0);
    press(&mut deck, out, when(11_764.0), Press::LoopOut);
    let exit = when(10_000.0 + 3.0 * 1764.0 - 300.0);
    press(&mut deck, exit, out - 1, Press::LoopExit);
    render_to(&mut deck, exit + 1, 256);
    assert!(deck.status().looping.is_none());
    deck
}

/// Where the track is without the loop.
fn straight(deck: &Engine, tempo: f64) -> f64 {
    (deck.status().frame - S) as f64 * (1.0 + tempo)
}

/// Rule 29: a way back that waits begins when the blend is over and takes 5 ms, also when the length is changed while it
/// waits.
#[test]
fn a_way_back_that_waits_takes_5_ms_at_every_tempo() {
    for tempo in TEMPOS {
        for key_lock in [false, true] {
            for ms in [LOOP_SHORT_MS, LOOP_LONG_MS] {
                let name = format!("tempo {tempo}, key lock {key_lock}, {ms} ms");
                let mut deck = way_back_that_waits(tempo, key_lock);
                assert!(straight(&deck, tempo) - deck.status().position > 1000.0, "{name}: nothing waits");
                deck.set_loop_blend(ms);
                let mut waited = 0;
                while straight(&deck, tempo) - deck.status().position > 1.0 {
                    render_more(&mut deck, 1, 1);
                    waited += 1;
                    assert!(waited < B, "{name}: the way back never begins");
                }
                // This frame is the first one of the blend. The sound comes from the straight lap alone after the last.
                let away = |deck: &mut Engine| {
                    let place = straight(deck, tempo);
                    (f64::from(render_more(deck, 1, 1)[0][0]) * 100_000.0 - place).abs()
                };
                render_more(&mut deck, SHORT as u64 / 2, 64);
                assert!(away(&mut deck) > 300.0, "{name}: the blend is too short");
                render_more(&mut deck, SHORT as u64 / 2, 64);
                let left = away(&mut deck);
                assert!(left < 5.0, "{name}: {left} from the line after 5 ms");
            }
        }
    }
}

/// Rule 38: another sound card while a way back waits. The track goes on from where it leads, at any speed.
#[test]
fn another_card_takes_the_way_back_that_waits_at_every_tempo() {
    for tempo in TEMPOS {
        for key_lock in [false, true] {
            for rate in [R, 48_000] {
                let mut deck = way_back_that_waits(tempo, key_lock);
                let wanted = straight(&deck, tempo).round();
                deck.set_rate(rate);
                render_more(&mut deck, 1, 1);
                let status = deck.status();
                assert_eq!(status.position, wanted, "tempo {tempo}, key lock {key_lock}, card {rate}");
                assert_eq!((status.state, status.tempo), (State::Playing, tempo));
            }
        }
    }
}

/// Rule 33: at any speed and in any lap, Pause leaves the deck inside the loop, never on the first frame of the next lap.
/// Laps of 5000.5 frames differ by one frame.
#[test]
fn a_pause_stays_inside_the_loop_at_every_tempo() {
    let beats = [10_000.0, 15_000.5, 20_001.0];
    for tempo in TEMPOS {
        for key_lock in [false, true] {
            for lap in 1..=4 {
                let turn = S + ((10_000.0 + 5000.5 * f64::from(lap)) / (1.0 + tempo)) as u64;
                for at in turn - 3..turn + 4 {
                    // Heard at once, and heard while the lap before still sounded.
                    for heard in [at, at - 3] {
                        let mut deck = start(ramp(), Beats::new(beats), tempo, key_lock);
                        press(&mut deck, 0, 0, Press::Quantize(true));
                        let when = |place: f64| S + (place / (1.0 + tempo)).ceil() as u64;
                        press(&mut deck, when(10_000.0), when(10_000.0), Press::LoopIn);
                        press(&mut deck, when(14_000.0), when(14_000.0), Press::LoopOut);
                        press(&mut deck, at, heard, Press::Play);
                        render_to(&mut deck, at + 1, 256);
                        let status = deck.status();
                        let name = format!("tempo {tempo}, key lock {key_lock}, lap {lap}, {at} heard {heard}");
                        assert_eq!(status.looping, Some(Loop { start: 10_000, length: 5000.5 }), "{name}");
                        assert_eq!(status.state, State::Paused, "{name}");
                        assert!((10_000.0..15_001.0).contains(&status.position), "{name}: at {}", status.position);
                    }
                }
            }
        }
    }
}

/// Rule 34: the last beat is the end of the track, or one frame after it. Cue on a deck that a pause at any speed left
/// near it goes to the start of the loop, and the loop stays on.
#[test]
fn cue_near_the_end_of_the_track_goes_to_the_start_after_any_tempo() {
    const LEN: u64 = 30_000;
    for last in [LEN as f64, LEN as f64 + 1.0] {
        for tempo in TEMPOS {
            for key_lock in [false, true] {
                let when = |place: f64| S + (place / (1.0 + tempo)).ceil() as u64;
                let track = Track::from_frames(R, &vec![[0.5; 2]; LEN as usize]);
                let mut deck = start(track, Beats::new([10_000.0, 20_000.0, last]), tempo, key_lock);
                press(&mut deck, 0, 0, Press::Quantize(true));
                press(&mut deck, when(10_000.0), when(10_000.0), Press::LoopIn);
                press(&mut deck, when(28_000.0), when(28_000.0), Press::LoopOut);
                press(&mut deck, when(29_000.0), when(29_000.0), Press::Play);
                press(&mut deck, when(29_000.0) + 1, when(29_000.0) + 1, Press::CueDown);
                render_to(&mut deck, when(29_000.0) + 2, 256);
                let status = deck.status();
                let name = format!("last beat {last}, tempo {tempo}, key lock {key_lock}");
                assert!(status.looping.is_some(), "{name}: {status:?}");
                assert_eq!((status.state, status.cue, status.position), (State::Paused, 10_000, 10_000.0), "{name}");
            }
        }
    }
}

/// Rules 13 and 29: the lap that plays reaches the end of the track one frame before a way back that waits begins. The
/// owner still heard the loop when they pressed, so they meant to pause, and what they heard counts on lap 0: the end.
#[test]
fn a_late_pause_after_an_end_just_before_the_way_back_counts() {
    const LEN: u64 = 9000;
    for tempo in TEMPOS {
        for key_lock in [false, true] {
            for block in [1, 64, 512] {
                let when = |place: f64| S + (place / (1.0 + tempo)).ceil() as u64;
                let track = Track::from_frames(R, &vec![[0.5; 2]; LEN as usize]);
                let mut deck = start(track, Beats::new([4799.75, 6200.0, 7600.25, 9000.5, 10_400.75]), tempo, key_lock);
                press(&mut deck, 0, 0, Press::Quantize(true));
                press(&mut deck, when(7592.0), when(7592.0), Press::LoopIn);
                press(&mut deck, when(8057.0), when(8057.0), Press::LoopOut);
                // Two laps are 2801 frames. The lap before ends at 9000 of the track, one frame earlier.
                let jump = when(7600.0 + 2801.0);
                press(&mut deck, jump - 400, when(8422.0), Press::LoopExit);
                press(&mut deck, jump, when(9218.0), Press::Play);
                render_to(&mut deck, jump + 1000, block);
                let status = deck.status();
                let name = format!("tempo {tempo}, key lock {key_lock}, blocks of {block}");
                assert_eq!((status.state, status.position), (State::Paused, (LEN - 1) as f64), "{name}");
            }
        }
    }
}
