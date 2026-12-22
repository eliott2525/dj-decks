//! The attack on step 2 (loops), with the bench: faulty loops that the report calls fine, and the time of a block.

use deck_bench::report::measure_real_deck;
use deck_bench::run::{Script, slowest};
use deck_bench::tracks;
use deck_core::{Beats, Deck, Engine, Frame, LOOP_MS, Loaded, Press, SILENCE, Stamped, State, Status, Track};
use std::f64::consts::PI;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Fault {
    /// The sound goes down to silence and comes back during each planned blend.
    Dip,
    /// With a file and a card of 48 kHz, everything comes one frame late from the first planned jump on.
    OneFrameLate,
}

/// The real engine, with a fault in its planned blends: the ones that begin `B` frames before the jump.
struct Faulty {
    inner: Engine,
    fault: Fault,
    card: u32,
    file: u32,
    /// How many frames of a planned blend are over, and how many it has.
    blend: Option<(u64, u64)>,
    late: bool,
    before: Frame,
}

impl Faulty {
    fn new(card: u32, fault: Fault) -> Faulty {
        Faulty { inner: Engine::new(card), fault, card, file: card, blend: None, late: false, before: SILENCE }
    }

    /// Whether a planned blend begins at the next frame.
    fn begins(&self, status: &Status) -> Option<u64> {
        let on = status.looping.filter(|_| status.state == State::Playing)?;
        let card_per_file = f64::from(self.card) / f64::from(self.file);
        let frames = (LOOP_MS * f64::from(self.card) / 1000.0).min(on.length * card_per_file / 2.0).floor();
        let left = (on.end() - status.position) * card_per_file;
        (left <= frames && left > frames - 2.0).then_some(frames as u64)
    }
}

impl Deck for Faulty {
    fn press(&mut self, press: Stamped) -> Result<(), Stamped> {
        if let Press::Load(loaded) = &press.press {
            self.file = loaded.track.rate();
        }
        self.inner.press(press)
    }

    fn render(&mut self, out: &mut [Frame]) {
        for slot in out {
            let status = self.inner.status();
            if self.blend.is_none() {
                self.blend = self.begins(&status).map(|frames| (0, frames));
            }
            let mut one = [SILENCE];
            self.inner.render(&mut one);
            let now = one[0];
            let done = self.blend.map(|(i, frames)| i as f64 / frames as f64);
            *slot = match self.fault {
                Fault::Dip => {
                    let volume = done.map_or(1.0, |t| 1.0 - (PI * t).sin().powi(4)) as f32;
                    now.map(|side| side * volume)
                }
                Fault::OneFrameLate if self.card == 48_000 && self.file == 48_000 => {
                    let share = match done {
                        _ if self.late => 1.0,
                        Some(t) => (t * t * t * (10.0 + t * (6.0 * t - 15.0))) as f32,
                        None => 0.0,
                    };
                    let mixed = [0, 1].map(|side| now[side] * (1.0 - share) + self.before[side] * share);
                    if share == 0.0 { now } else { mixed }
                }
                Fault::OneFrameLate => now,
            };
            self.before = now;
            self.blend = self.blend.map(|(i, frames)| (i + 1, frames)).filter(|(i, frames)| i < frames);
            self.late |= done.is_some() && self.blend.is_none();
            self.late &= status.state != State::Paused || now != SILENCE;
        }
    }

    fn status(&self) -> Status {
        self.inner.status()
    }

    fn take_back(&mut self) -> Option<Loaded> {
        self.inner.take_back()
    }

    fn set_rate(&mut self, rate: u32) {
        self.card = rate;
        self.inner.set_rate(rate);
    }
}

/// The heavy tests of this file run one at a time, so they don't slow down the block that is timed.
static ALONE: Mutex<()> = Mutex::new(());

fn report_fails(fault: Fault) {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let rows = measure_real_deck(true, &|card| Box::new(Faulty::new(card, fault)));
    let table: Vec<String> = rows
        .iter()
        .filter(|row| row.name.starts_with("Loop"))
        .map(|row| format!("{}: {} ({}) {}", row.name, row.display, row.note, if row.ok { "ok" } else { "FAILS" }))
        .collect();
    assert!(rows.iter().any(|row| !row.info && !row.ok), "the report calls {fault:?} fine:\n{}", table.join("\n"));
}

/// The faults really are in the sound, so the tests below test the report and not a harmless deck.
#[test]
fn the_faulty_loops_are_really_faulty() {
    let loud = |rate: u32| Track::from_frames(rate, &tracks::places(0, 60_000));
    let play = |deck: &mut dyn Deck| {
        for (at, press) in [
            (0, Press::Load(Loaded { track: loud(48_000), beats: Arc::new(Beats::default()) })),
            (0, Press::Play),
            (10_096, Press::LoopIn),
            (30_096, Press::LoopOut),
        ] {
            assert!(deck.press(Stamped { press, at, heard: at }).is_ok());
        }
        let mut out = vec![SILENCE; 60_000];
        deck.render(&mut out);
        out
    };
    let right = play(&mut Engine::new(48_000));
    // The planned jump comes at 50,096, and its blend lasts 480 frames.
    assert_eq!(tracks::place(right[50_096]), Some(10_000));
    let dip = play(&mut Faulty::new(48_000, Fault::Dip));
    assert!(dip[50_096 - 240] == SILENCE && dip[50_096] == right[50_096]);
    let late = play(&mut Faulty::new(48_000, Fault::OneFrameLate));
    assert_eq!(tracks::place(late[50_097]), Some(10_000));
    assert_eq!(tracks::place(late[55_097]), Some(15_000));
}

/// Rule 31: during the jump both laps sound, with the two volumes of `core::blend_at`, which "add up to 1, so two
/// identical bars keep their level". This deck goes down to silence in the middle of the blend before each return, and the report says "ok"
/// for every target. "Loop laps" skips the frames of each blend, and "Loop bass" and "Loop smooth", which see the hole,
/// are only for information.
#[test]
fn the_report_catches_a_loop_that_goes_silent_in_each_blend() {
    report_fails(Fault::Dip);
}

/// Rule 30: "every lap begins exactly on the start", and the target "Which number is read" is "exact at normal speed".
/// This deck is one frame late from the first planned jump on, when the file and the card run at 48 kHz. "Loop laps" is
/// only exact at 44.1 kHz, and one frame is 0.02 ms, far below the 0.1 ms of "Loop beat".
#[test]
fn the_report_catches_a_loop_that_is_one_frame_late_at_48_khz() {
    report_fails(Fault::OneFrameLate);
}

/// Rule 6: "a block in which 8 of them start still keeps the time target, on a card of 44.1 or 48 kHz". The target is 10%
/// of the deadline. In a loop each fall can have two laps, because a blend goes on during a stop (rule 35). That doubles the
/// work. The target is for the release build, so this only judges `cargo test --release`.
#[test]
fn eight_stops_during_a_blend_keep_the_time_target() {
    // GitHub's machines are shared, so their times mean nothing.
    if std::env::var_os("CI").is_some() || cfg!(debug_assertions) {
        return;
    }
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = Vec::new();
    let mut bad = false;
    for (file, card) in [(96_000, 44_100), (192_000, 44_100), (96_000, 48_000), (192_000, 48_000)] {
        let frames = |ms: u64| ms * u64::from(card) / 1000;
        let track = Track::from_frames(file, &tracks::note(file, file as usize, 440.0, 0.9));
        let end = frames(500);
        // The loop is set on a paused deck. Then it plays until 1 ms before its end, and pauses there.
        let again = (end + frames(100)).next_multiple_of(256);
        let near = again + frames(2 + 300 - 1);
        let base = near.next_multiple_of(256) + 256 * 8;
        let mut script = Script::new(base + 256 * 12)
            .press(0, Press::Load(Loaded { track, beats: Arc::default() }))
            .press(0, Press::Play)
            .press(frames(200), Press::LoopIn)
            .press(end, Press::Play)
            .press(end, Press::LoopOut)
            .press(again, Press::Play)
            .press(near, Press::Play);
        // Each Play begins a blend at once, because the jump is near. 8 of them are stopped, and the last one goes on.
        for i in 0..17 {
            script = script.press(base + i * 15, Press::Play);
        }
        let worst = slowest(&|| Box::new(Engine::new(card)), &script, 256, card, 9);
        bad |= worst.share >= 0.10;
        all.push(format!("{file} on {card}: {:.1}% of the deadline in block {}", worst.share * 100.0, worst.block));
    }
    println!("{all:#?}");
    assert!(!bad, "{all:#?}");
}
