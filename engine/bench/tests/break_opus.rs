//! Bad decks and bad sounds that the bench called fine, and good ones that it called bad.

mod sounds;

use deck_bench::guard;
use deck_bench::measure::{cents, click, kicks, noise, pitch};
use deck_bench::pretend::{Fault, Pretend};
use deck_bench::run::{Blocks, Script, run, slowest};
use deck_bench::tracks;
use deck_core::{Beats, Deck, Frame, Loaded, Press, SILENCE, Stamped, State, Status, Track};
use sounds::{CLICK, LATE, NOISE, PITCH, RATES, ms, panic_of};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const RATE: u32 = 44_100;

/// A silent deck that does something of its own in each block. It counts its frames and takes every press.
struct Own<R, T> {
    frame: u64,
    render: R,
    take_back: T,
    /// The `at` of the last press, and the output frame where the next block started.
    taken: Option<(u64, u64)>,
}

fn own<R: FnMut(u64, &mut [Frame]), T: FnMut()>(render: R, take_back: T) -> Own<R, T> {
    Own { frame: 0, render, take_back, taken: None }
}

impl<R: FnMut(u64, &mut [Frame]) + Send, T: FnMut() + Send> Deck for Own<R, T> {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        self.taken = Some((press.at, self.frame));
        Ok(())
    }
    fn render(&mut self, out: &mut [Frame]) {
        (self.render)(self.frame, out);
        self.frame += out.len() as u64;
    }
    fn status(&self) -> Status {
        Status { frame: self.frame, ..Status::default() }
    }
    fn take_back(&mut self) -> Option<Loaded> {
        (self.take_back)();
        None
    }
    fn set_rate(&mut self, _: u32) {}
}

fn waste(milliseconds: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(milliseconds) {
        std::hint::spin_loop();
    }
}

// Playing a script.

/// `Deck::render`: "`out` can have any length, including 0, and any content." A sound card gives old sound back, so a
/// deck that returns early when it is paused repeats that sound. In the bench this must not look like perfect silence.
#[test]
fn a_deck_that_writes_nothing_does_not_look_silent() {
    let mut deck = own(|_, _| {}, || {});
    let sound = run(&mut deck, &Script::new(1000), &Blocks::Same(256)).sound;
    assert!(sound.iter().any(|f| *f != SILENCE), "nothing was written, and the recording is clean silence");
}

/// The same promise. This deck adds its sound to what is in `out` and forgets to clear it first.
#[test]
fn a_deck_that_adds_to_the_old_content_is_seen() {
    let track = tracks::low_notes(RATE, 1000);
    let mut deck = own(
        |frame, out| {
            for (to, from) in out.iter_mut().zip(&track[frame as usize..]) {
                *to = [to[0] + from[0], to[1] + from[1]];
            }
        },
        || {},
    );
    let sound = run(&mut deck, &Script::new(1000), &Blocks::Same(256)).sound;
    assert!(sound != track, "the recording is exactly the track");
}

/// Gives the old track back at once, but keeps a second reference to it for a blend, and drops that one a block later.
#[derive(Default)]
struct KeepsOne {
    now: Option<Loaded>,
    back: Option<Loaded>,
    blend: Option<Arc<Track>>,
}

impl Deck for KeepsOne {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        if let Press::Load(new) = press.press {
            self.back = self.now.replace(new);
            self.blend = self.back.as_ref().map(|old| old.track.clone());
        }
        Ok(())
    }
    fn render(&mut self, out: &mut [Frame]) {
        out.fill(SILENCE);
        if self.back.is_none() {
            self.blend = None;
        }
    }
    fn status(&self) -> Status {
        Status::default()
    }
    fn take_back(&mut self) -> Option<Loaded> {
        self.back.take()
    }
    fn set_rate(&mut self, _: u32) {}
}

fn load(frames: usize) -> Press {
    Press::Load(Loaded {
        track: Track::from_frames(RATE, &vec![[0.1, 0.2]; frames]),
        beats: Arc::new(Beats::default()),
    })
}

/// The deck above really frees a track inside the sound card's deadline when nobody else holds it.
#[test]
fn a_deck_that_keeps_a_reference_frees_the_track_in_real_use() {
    let mut deck = KeepsOne::default();
    for at in 0..2 {
        deck.press(Stamped { press: load(100), at, heard: at }).unwrap();
    }
    let mut out = [SILENCE; 64];
    guard::forbid(|| deck.render(&mut out));
    drop(deck.take_back());
    assert!(panic_of(|| guard::forbid(|| deck.render(&mut out))).is_some());
}

/// Rule 1 of the spec: no memory freed, and "that includes the last reference to an old track". `run` promises to stop
/// on it. But the script and `Recording::returned` still hold the track, so here it is never the last reference.
#[test]
fn a_deck_that_keeps_a_reference_to_a_track_it_gave_back_stops_the_run() {
    let script = Script::new(4096).press(0, load(100)).press(1000, load(100));
    let error = panic_of(|| run(&mut KeepsOne::default(), &script, &Blocks::Same(256)));
    assert!(error.is_some(), "the run found nothing wrong");
}

/// `Script::press`: "takes effect at output frame `at`", and output frames are counted "since the deck was made".
/// Changing the sample rate needs two runs on one deck, because a script can't do it. In the second one, a press
/// must still come just before the block that contains it.
#[test]
fn a_second_run_on_the_same_deck_presses_at_the_right_moment() {
    let mut deck = own(|_, out| out.fill(SILENCE), || {});
    run(&mut deck, &Script::new(1000), &Blocks::Same(100));
    deck.set_rate(48_000);
    run(&mut deck, &Script::new(1000).press(1250, Press::Play), &Blocks::Same(100));
    assert_eq!(deck.taken, Some((1250, 1200)));
}

// Time.

/// A table that is calculated the first time it is needed makes one very late block in each program. Only the first of
/// the runs has it, so the fastest time of that block hides it. `Slowest::first` still shows it.
#[test]
fn a_table_calculated_at_the_first_block_is_slow() {
    static TABLE: OnceLock<u64> = OnceLock::new();
    let make = || -> Box<dyn Deck> {
        Box::new(own(
            |_, out| {
                TABLE.get_or_init(|| {
                    waste(20);
                    1
                });
                out.fill(SILENCE);
            },
            || {},
        ))
    };
    let found = slowest(&make, &Script::new(2560), 256, RATE, 5);
    // 20 ms against the 5.8 ms that a block lasts.
    assert!(found.first >= 3.4, "20 ms were wasted, and the first run says {:.2}", found.first);
}

/// `Deck`: all methods except `set_rate` "run inside the sound card's deadline". `take_back` is one of them.
#[test]
fn a_slow_take_back_is_slow() {
    let make = || -> Box<dyn Deck> { Box::new(own(|_, out| out.fill(SILENCE), || waste(2))) };
    let found = slowest(&make, &Script::new(1280), 256, RATE, 2);
    assert!(found.nanos >= 2_000_000, "2 ms were wasted in each block, and the slowest one took {} ns", found.nanos);
}

/// `Slowest::share`: "1.0 is late". The last block has 4 frames, so 2 ms are 22 times too long for it. Another block
/// takes 3 ms, which is half of its time, and only that one is reported.
#[test]
fn a_late_short_block_is_not_hidden_by_a_longer_one_in_time() {
    let render = |frame, out: &mut [Frame]| {
        out.fill(SILENCE);
        match (frame, out.len()) {
            (0, _) => waste(3),
            (_, 4) => waste(2),
            _ => {}
        }
    };
    let make = || -> Box<dyn Deck> { Box::new(own(render, || {})) };
    let found = slowest(&make, &Script::new(256 * 4 + 4), 256, RATE, 3);
    assert!(found.share >= 1.0, "a block was late, and the worst share is {:.2}", found.share);
}

// Kicks.

/// The spec wants each kick within 0.1 ms. Here the right side is 0.3 ms late.
#[test]
fn a_kick_that_is_late_on_one_side_is_late() {
    for rate in RATES {
        let kick = tracks::kicks(rate, rate as usize, &[5000.0]);
        let later = tracks::kicks(rate, rate as usize, &[5000.0 + 0.0003 * f64::from(rate)]);
        let sound: Vec<Frame> = kick.iter().zip(&later).map(|(a, b)| [a[0], b[1]]).collect();
        let found = kicks(&sound, rate, 1.0);
        let late = found.iter().map(|k| (k.at - 5000.0).abs() * 1000.0 / f64::from(rate)).fold(0.0, f64::max);
        assert!(found.len() != 1 || late > LATE, "{rate} Hz: one kick, {late:.3} ms late");
    }
}

/// `kicks`: "a kick that is missing, doubled or far too late can't hide". What a loop leaves of the kick before the
/// jump is quieter than the new one. At -10 dB it is listed when it is 80 ms away, so it must be listed at 30 ms too.
#[test]
fn a_kick_doubled_at_minus_10_db_is_seen_at_any_distance() {
    for apart in [80.0, 70.0, 50.0, 30.0, 12.0] {
        let first = tracks::kicks(RATE, RATE as usize, &[5000.0]);
        let second = tracks::kicks(RATE, RATE as usize, &[(5000 + ms(RATE, apart)) as f64]);
        let gain = sounds::level(-10.0) as f32;
        let sound: Vec<Frame> =
            first.iter().zip(&second).map(|(a, b)| [a[0] + gain * b[0], a[1] + gain * b[1]]).collect();
        let found = kicks(&sound, RATE, 1.0);
        assert_eq!(found.len(), 2, "{apart} ms apart: {found:?}");
    }
}

// Clicks.

/// `click`: "cutting a piece out of a recording doesn't make a click".
#[test]
fn a_piece_of_a_few_frames_has_no_click() {
    let music = tracks::low_notes(RATE, 60_000);
    for frames in 2..40 {
        for from in (0..50_000).step_by(131) {
            let found = click(&music[from..from + frames], RATE).db;
            assert!(found < CLICK, "{found:.1} dB in {frames} frames from {from}");
        }
    }
}

/// The same promise, for the wheel of step 4. A hand that turns twice as fast makes the low notes twice as high. They
/// stay below 400 Hz, far from the 3 kHz where a click is looked for, and our own filter finds nothing there.
#[test]
fn low_notes_played_twice_as_fast_have_no_click() {
    let sound = tracks::low_notes(RATE / 2, 20_000);
    let clean = sounds::above_3k(&sound, RATE);
    assert!(clean < -120.0);
    let found = click(&sound, RATE);
    assert!(found.db < CLICK, "{:.1} dB at frame {} of 20000, and really {clean:.1} dB", found.db, found.frame);
}

/// The start and the end of a sound are guessed. The same damage must measure the same there as in the middle.
#[test]
fn damage_close_to_an_end_is_never_quieter_than_in_the_middle() {
    for rate in RATES {
        let music = tracks::low_notes(rate, 40_000);
        let mut random = sounds::Random(7);
        for turn in 0..90 {
            let near = 1 + random.below(400) as usize;
            let long = 1 + random.below(60) as usize;
            let at = if turn % 2 == 0 { 15_000 + near } else { 20_000 - near - long };
            let height = sounds::level(-10.0 - 50.0 * random.number().abs());
            let mut sound = music.clone();
            match turn % 3 {
                0 => sound[at][1] += height as f32,
                1 => sound[at..at + long].fill(SILENCE),
                _ => sound[at..at + long].iter_mut().for_each(|f| f[0] += (height * random.number()) as f32),
            }
            let cut = click(&sound[15_000..20_000], rate).db;
            let whole = click(&sound, rate).db;
            assert!(cut > whole - 1.0, "{rate} Hz, turn {turn}: {cut:.1} dB at the end, {whole:.1} dB in the middle");
        }
    }
}

// The report. `main.rs` can't be called from a test, so `the_report_says` measures as `measure_deck` does there.
// When that function changes, this one has to change too.

/// The right deck, with one thing wrong in its sound or in what it says.
struct Wrong {
    right: Pretend,
    sound: fn(u64, Frame) -> Frame,
    /// How far the position it reports is from the real one, in track frames.
    ahead: f64,
}

impl Deck for Wrong {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        self.right.press(press)
    }
    fn render(&mut self, out: &mut [Frame]) {
        let from = self.right.status().frame;
        self.right.render(out);
        for (i, frame) in out.iter_mut().enumerate() {
            *frame = (self.sound)(from + i as u64, *frame);
        }
    }
    fn status(&self) -> Status {
        let right = self.right.status();
        Status { position: right.position + self.ahead, state: State::Playing, ..right }
    }
    fn take_back(&mut self) -> Option<Loaded> {
        self.right.take_back()
    }
    fn set_rate(&mut self, _: u32) {}
}

/// Whether the report says "ok" for click, beat and pitch.
fn the_report_says_ok(sound: fn(u64, Frame) -> Frame, ahead: f64) -> bool {
    let second = u64::from(RATE);
    let play = |track: &[Frame], jumps: &[(u64, u64)], seconds: u64| {
        let right = Pretend::new(Track::from_frames(RATE, track), RATE, jumps, Fault::None);
        run(&mut Wrong { right, sound, ahead }, &Script::new(second * seconds), &Blocks::Same(256)).sound
    };

    let low = tracks::low_notes(RATE, 4 * RATE as usize);
    let jumps = [(second, second - 16_393), (second * 2, second * 2 - 52_781)];
    let found = click(&play(&low, &jumps, 3)[441..], RATE).db;
    let click_ok = found < CLICK && found <= click(&low, RATE).db + 6.0;

    let half = f64::from(RATE) / 2.0;
    let track = tracks::kicks(RATE, 5 * RATE as usize, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0].map(|i| i * half));
    let found = kicks(&play(&track, &[(second * 9 / 4, second * 3 / 4)], 5), RATE, 1.0);
    let in_time = |(i, at): (usize, f64)| (at - (i + 1) as f64 * half).abs() * 1000.0 / f64::from(RATE) <= LATE;
    let beat_ok = found.len() == 9 && found.iter().map(|k| k.at).enumerate().all(in_time);

    let note = play(&tracks::note(RATE, 3 * RATE as usize, 440.0, 1.0), &[], 2);
    let pitch_ok = pitch(&note, RATE).is_some_and(|hz| cents(hz, 440.0).abs() <= PITCH);
    click_ok && beat_ok && pitch_ok
}

#[test]
fn the_report_finds_nothing_wrong_with_the_right_deck() {
    assert!(the_report_says_ok(|_, f| f, 0.0));
}

/// `tracks`: "the left and right sides differ, so a deck that swaps or mixes them is caught".
#[test]
fn the_report_catches_a_deck_that_swaps_left_and_right() {
    assert!(!the_report_says_ok(|_, [l, r]| [r, l], 0.0));
}

/// The spec: at normal speed "the output is exactly the file, bit for bit".
#[test]
fn the_report_catches_a_deck_with_one_side_silent() {
    assert!(!the_report_says_ok(|_, [l, _]| [l, 0.0], 0.0));
}

/// The spec wants added noise below -90 dB, measured "on every change". This deck hums at 50 Hz, 60 dB below the note.
#[test]
fn the_report_catches_a_deck_that_hums() {
    let hum: fn(u64, Frame) -> Frame =
        |i, f| f.map(|n| 0.99 * n + 0.001 * (std::f64::consts::TAU * 50.0 * i as f64 / f64::from(RATE)).sin() as f32);
    let note = tracks::note(RATE, 2 * RATE as usize, 440.0, 1.0);
    let sound: Vec<Frame> = note.iter().zip(0..).map(|(f, i)| hum(i, *f)).collect();
    let found = noise(&sound, RATE).expect("a clear note");
    assert!(found > NOISE);
    assert!(!the_report_says_ok(hum, 0.0), "it adds noise at {found:.1} dB");
}

/// The report leaves out the first 10 ms when it looks for clicks. A wrong frame there is as loud as anywhere else.
#[test]
fn the_report_catches_a_click_just_after_the_start() {
    let wrong: fn(u64, Frame) -> Frame = |i, [l, r]| if i == 200 { [l + 0.1, r] } else { [l, r] };
    assert!(!the_report_says_ok(wrong, 0.0), "one frame is wrong by 0.1, a click at -20 dB");
}

/// The spec: "The bench measures the sound itself, and compares it with the position the engine reports." This deck
/// says that it is 75 ms further than it is, the mistake that the spec tells about OpenDeck.
#[test]
fn the_report_catches_a_deck_that_reports_a_wrong_position() {
    assert!(!the_report_says_ok(|_, f| f, 0.075 * f64::from(RATE)));
}
