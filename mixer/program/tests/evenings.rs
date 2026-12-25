//! The board of the knobs, the program that reads it and the mixer behind its gate, in calculated time. The board, Linux and
//! the card are pretended. The two threads of the program take turns in any order, and all of it can stand still at any moment.
//!
//! Player A plays a tone all the time. So whatever can be heard while slider A is closed is a fault.
#![cfg(unix)]

mod pretend;

use board_message::mixer::{Key, Knob};
use mixer_core::{Channel, Control};
use mixer_live::{Blocks, LiveMixer, Nanos, Source, input};
use mixer_panel::{Marks, Panel};
use mixer_program::OUTS;
use mixer_program::desk::Desk;
use mixer_program::knobs::{AT_MOST, Link, Listens, NO_BOARD};
use mixer_program::known::Known;
use mixer_program::receive::Receiver;
use pretend::{Board, Dice, MS};
use std::collections::VecDeque;
use std::sync::Arc;

const RATE: u32 = 48_000;
const BLOCK: usize = 128;
/// How long a block lasts.
const PERIOD: Nanos = BLOCK as u64 * 1_000_000_000 / RATE as u64;
/// So many messages wait in Linux for a program that is slow. It drops the newest when there are more.
const LINUX: usize = 63;
/// The program looks this often for a board.
const LOOK: Nanos = 250 * MS;
/// The world moves on in steps of this length.
const STEP: Nanos = 250_000;

struct World {
    now: Nanos,
    /// The same without the times in which the program was frozen.
    awake: Nanos,
    dice: Dice,
    board: Board,
    /// The cable is in.
    plugged: bool,
    /// Linux has the board since this moment, and the program can find it.
    linux: VecDeque<[u8; 64]>,
    /// The program has it open.
    open: bool,
    looked: Nanos,
    link: Link,
    ran: Nanos,
    known: Arc<Known>,
    desk: Desk,
    next_block: Nanos,
    /// The card has a question that it hasn't asked yet.
    question: Option<Nanos>,
    player: Receiver,
    frames: u64,
    out: Vec<f32>,
    /// Of the last block: the loudest number of the room, and whether the gate was open.
    peak: f32,
    heard: bool,
    /// Where slider A was in the first block after the gate opened. The outputs rise only 40 ms later (rule 114), and that
    /// hides a slider that is still on its way. The gate must not need this.
    opened_with: Option<f32>,
    told: Vec<f32>,
    /// The largest step of a control from one block to the next while it could be heard, as a part of what the fastest hand
    /// does in that time (rule 123). The knobs are read up to 5 ms after or before a block.
    step: f32,
    /// What a script has turned since the last block. That is no hand, and it may jump.
    scripts: Vec<Control>,
    last_block: Nanos,
    said: Vec<String>,
}

/// The fastest hand on a control needs this time from end to end, in milliseconds (rule 123). Nothing for a switch. The numbers
/// stand here once more, so that a wrong one in the panel is found.
fn fastest(control: Control) -> Option<f32> {
    use Control::*;
    match control {
        Slider(_) => Some(10.0),
        Gain(_) | Low(_) | Mid(_) | High(_) | Filter(_) | Blend | Phones | Main | EchoAmount | ReverbAmount => {
            Some(50.0)
        }
        _ => None,
    }
}

/// The number for the mixer when a knob that nobody has measured stands here.
fn value(knob: Knob, place: u16) -> f32 {
    Marks::default().value(knob, place) as f32
}

impl World {
    fn new(seed: u64) -> World {
        let blocks = Blocks { piece: BLOCK, card: BLOCK, late: 480 };
        let [(a, from_a), (_, from_b)] = [input(RATE, blocks), input(RATE, blocks)];
        let mixer = LiveMixer::new(RATE, [Source::Own(Box::new(from_a)), Source::Own(Box::new(from_b))]);
        let known = Arc::new(Known::default());
        let link = Link::new(Panel::new(Marks::default()), mixer.shared(), Arc::clone(&known));
        let mut player = Receiver::new(a);
        player.begin(RATE).unwrap();
        // The clock of the program has run for a bit when the first thread starts.
        let now = 5 * MS;
        World {
            now,
            awake: 0,
            dice: Dice(seed),
            board: Board::new(now, 7),
            plugged: false,
            linux: VecDeque::new(),
            open: false,
            looked: 0,
            link,
            ran: 0,
            known,
            desk: Desk::new(mixer, now),
            next_block: now,
            question: None,
            player,
            frames: 0,
            out: vec![0.0; BLOCK * OUTS],
            peak: 0.0,
            heard: false,
            opened_with: None,
            told: Vec::new(),
            step: 0.0,
            scripts: Vec::new(),
            last_block: now,
            said: Vec::new(),
        }
    }

    /// With a board that has been there for a second.
    fn playing(seed: u64) -> World {
        let mut world = World::new(seed);
        world.plug();
        // The board speaks every 10 ms. What a test does comes at another moment of these for each seed.
        world.run(1500 + seed % 11);
        assert!(world.peak > 0.1, "the tone is heard: {}", world.peak);
        world
    }

    fn plug(&mut self) {
        if !self.plugged {
            self.plugged = true;
            self.board.starts(self.now);
        }
    }

    fn pull(&mut self) {
        self.plugged = false;
        self.linux.clear();
    }

    /// The cable, the board and the player go on, whatever the program does.
    fn outside(&mut self) {
        self.now += STEP;
        if self.plugged
            && let Some(message) = self.board.says(self.now)
            && self.linux.len() < LINUX
        {
            self.linux.push_back(message);
        }
    }

    /// The thread of the knobs, when it wakes up.
    fn knobs(&mut self) {
        let waited = self.now - self.ran >= Nanos::from(self.link.may_wait()) * MS;
        if self.open {
            if self.linux.is_empty() && self.plugged && !waited {
                return;
            }
            self.ran = self.now;
            if !self.plugged {
                self.open = false;
                self.link.closed(self.now);
            } else {
                while let Some(message) = self.linux.pop_front() {
                    self.link.message(self.now, &message);
                }
                self.link.quiet(self.now);
            }
        } else if waited {
            self.ran = self.now;
            if self.now - self.looked >= LOOK {
                self.looked = self.now;
                if self.plugged {
                    self.open = true;
                    // Linux keeps messages only for whoever has it open.
                    self.linux.clear();
                    self.link.opened(self.now);
                    return;
                }
            }
            self.link.quiet(self.now);
        }
        if let Some(orders) = self.link.orders(self.now).filter(|_| self.plugged && !self.board.hangs) {
            self.board.ordered(&orders, self.now);
        }
        while let Some(line) = self.link.says() {
            self.said.push(line);
        }
    }

    /// The thread of the card, up to its question. Other threads can run before it asks.
    fn card(&mut self) {
        if let Some(woke) = self.question.take() {
            self.known.ask(woke);
        }
        if self.now < self.next_block {
            return;
        }
        // As a real card: what it had no time for is left out.
        self.next_block = self.now.max(self.next_block + PERIOD);
        let sound: Vec<_> = (0..BLOCK as u64)
            .map(|i| {
                let x = ((self.frames + i) as f32 * 1000.0 * std::f32::consts::TAU / RATE as f32).sin() * 0.5;
                [x, x]
            })
            .collect();
        self.player.piece(self.frames, &sound, self.now);
        self.frames += BLOCK as u64;
        let now = self.now;
        let made = self.desk.block(&mut self.out, now, self.known.at(), || now);
        self.question = self.desk.asks();
        self.peak = self.out.chunks(OUTS).flat_map(|frame| &frame[..2]).fold(0.0, |most, x| most.max(x.abs()));
        let told: Vec<f32> = self.desk.mixer.told().map(|(_, value)| value).collect();
        let time = (now - std::mem::replace(&mut self.last_block, now) + 5 * MS) as f32 / MS as f32;
        if made.open && !made.first && self.heard {
            for ((control, new), old) in self.desk.mixer.told().zip(&self.told) {
                let (low, _, high) = control.range();
                let Some(ms) = fastest(control).filter(|_| !self.scripts.contains(&control)) else { continue };
                self.step = self.step.max((new - old).abs() / (high - low) * ms / time);
            }
        }
        self.scripts.clear();
        (self.heard, self.told) = (made.open, told);
        if made.first {
            self.opened_with = Some(self.at(SLIDER));
        }
    }

    /// One step of everything. The two threads run in any order, and now and then one of them doesn't get to run.
    fn go(&mut self) {
        self.outside();
        self.awake += STEP;
        let order = self.dice.from(0, 9);
        if order < 9 {
            if order.is_multiple_of(2) {
                self.knobs();
                self.card();
            } else {
                self.card();
                self.knobs();
            }
        }
    }

    fn run(&mut self, ms: u64) {
        let end = self.now + ms * MS;
        while self.now < end {
            self.go();
        }
    }

    /// Runs, and the tone must not be heard at any moment.
    fn is_silent(&mut self, ms: u64, why: &str) {
        let (start, end) = (self.now, self.now + ms * MS);
        while self.now < end {
            self.go();
            assert_eq!(self.peak, 0.0, "{why}: heard {} ms after it began", (self.now - start) / MS);
        }
    }

    /// Runs, and the tone must be there in every block, as loud as at least this.
    fn is_heard(&mut self, ms: u64, least: f32, why: &str) {
        let (start, end) = (self.now, self.now + ms * MS);
        while self.now < end {
            self.go();
            assert!(self.peak >= least, "{why}: {} after {} ms", self.peak, (self.now - start) / MS);
        }
    }

    /// The program is frozen, or the computer has no time for it.
    fn freeze(&mut self, ms: u64) {
        let end = self.now + ms * MS;
        while self.now < end {
            self.outside();
        }
        // Nothing of the old block is heard now.
        self.peak = 0.0;
    }

    /// Runs until the tone is heard, and says after how many ms.
    fn until_heard(&mut self, most: u64) -> u64 {
        let start = self.now;
        while self.peak == 0.0 {
            self.go();
            assert!(self.now - start < most * MS, "it isn't heard within {most} ms");
        }
        (self.now - start) / MS
    }

    /// Runs until the program has the board open again.
    fn until_open(&mut self, most: u64) {
        let start = self.now;
        while !self.open {
            self.go();
            assert!(self.now - start < most * MS, "it isn't open within {most} ms");
        }
    }

    fn script(&mut self, control: Control, value: f32) {
        self.desk.mixer.shared().turn(control, value);
        self.scripts.push(control);
    }

    fn at(&self, control: Control) -> f32 {
        self.desk.mixer.told().find(|(one, _)| *one == control).unwrap().1
    }
}

const SLIDER: Control = Control::Slider(Channel::A);
const CUE: Control = Control::Cue(Channel::A);

/// The orders of the threads that every case is tried with.
const SEEDS: std::ops::Range<u64> = 0..12;

#[test]
fn without_a_board_nothing_is_heard_and_one_that_comes_later_is_found() {
    for seed in SEEDS {
        let mut world = World::new(seed);
        world.is_silent(3000, "no board");
        world.plug();
        let after = world.until_heard(1000);
        assert!(after <= 400, "{after} ms");
        world.run(500);
        assert_eq!(world.at(SLIDER), 1.0);
        assert_eq!(world.said, ["The knobs are there, but only pretended"]);
        assert_eq!(world.step, 0.0, "nothing walks: it was closed until everything was in its place");
    }
}

#[test]
fn while_the_cable_is_out_the_music_goes_on_and_nothing_jumps() {
    for seed in SEEDS {
        for out in [1, 50, 1000, 10_000] {
            let mut world = World::playing(seed);
            let loud = world.peak * 0.98;
            world.pull();
            world.is_heard(out, loud, "the cable is out");
            world.plug();
            world.is_heard(1500, loud, "the cable is in again");
            assert_eq!(world.step, 0.0, "nobody moved anything");
        }
    }
}

#[test]
fn a_slider_that_was_closed_while_the_cable_was_out_closes() {
    for seed in SEEDS {
        for out in [1, 50, 1000, 10_000] {
            let mut world = World::playing(seed);
            world.pull();
            world.board.turn(Knob::SliderA, 0);
            world.run(out);
            world.plug();
            world.run(500);
            world.is_silent(2000, "the slider was closed while the cable was out");
            assert!(world.step < 1.001, "it closed as fast as a hand, and no faster: {}", world.step);
        }
    }
}

#[test]
fn a_slider_that_was_opened_while_the_cable_was_out_opens_slowly() {
    for seed in SEEDS {
        let mut world = World::playing(seed);
        world.board.turn(Knob::SliderA, 0);
        world.run(300);
        world.is_silent(100, "it is closed");
        world.pull();
        world.board.turn(Knob::SliderA, 4_095);
        world.run(1000);
        world.plug();
        world.run(500);
        assert!(world.at(SLIDER) < 0.5, "half a second later it is still on its way: {}", world.at(SLIDER));
        world.run(1000);
        assert_eq!(world.at(SLIDER), 1.0);
        assert!(world.said.last().unwrap().ends_with("slider A goes to where its knob stands"), "{:?}", world.said);
        assert!(world.step < 1.001);
    }
}

#[test]
fn a_slider_that_was_closed_while_the_program_was_frozen_is_never_heard() {
    for seed in SEEDS {
        for frozen in [150, 400, 700, 3000, 30_000] {
            for closes in [0, 50, 90, 100] {
                let mut world = World::playing(seed);
                world.freeze(frozen * closes / 100);
                world.board.turn(Knob::SliderA, 0);
                world.freeze(frozen - frozen * closes / 100);
                world.is_silent(1500, "the slider was closed while the program was frozen");
                assert!(world.heard, "the mixer knows the hands, and only the slider keeps it silent");
                assert_eq!(world.opened_with, Some(0.0), "closed after {closes}% of {frozen} ms");
                // And it isn't stuck.
                world.board.turn(Knob::SliderA, 4_095);
                world.until_heard(100);
            }
        }
    }
}

/// A stop under 100 ms doesn't close the mixer (rule 117). When the program goes on, the messages from while the slider was
/// open come first, and the one that says that it is closed waits behind them. The old ones must not open it.
#[test]
fn a_slider_that_was_open_for_a_moment_of_a_short_freeze_stays_closed() {
    for seed in SEEDS {
        for (opened, closed) in [(5, 12), (20, 20), (30, 60), (80, 12)] {
            for walks in [false, true] {
                let mut world = World::playing(seed);
                world.board.turn(Knob::SliderA, 0);
                world.run(300);
                if walks {
                    // The board is just back, so the way up would be a slow one.
                    world.pull();
                    world.run(50);
                    world.plug();
                    world.until_open(500);
                }
                world.freeze(3);
                world.board.turn(Knob::SliderA, 4_095);
                world.freeze(opened);
                world.board.turn(Knob::SliderA, 0);
                world.freeze(closed);
                let start = world.now;
                while world.now < start + 300 * MS {
                    world.go();
                    let (is, ms) = (world.at(SLIDER), (world.now - start) / MS);
                    assert_eq!(is, 0.0, "seed {seed}, {opened} and {closed} ms, walks: {walks}, after {ms} ms");
                }
            }
        }
    }
}

/// The board counts microseconds, and its clock goes round after 71.6 minutes. Whatever that makes of a long stop, the music is
/// soon back, and a slider that was closed meanwhile isn't heard.
#[test]
fn after_a_stop_of_an_hour_or_two_the_music_is_soon_back() {
    for seed in 0..4 {
        for minutes in [30, 40, 70, 71, 73, 80, 100, 110, 150] {
            let mut world = World::playing(seed);
            world.freeze(minutes * 60_000);
            let after = world.until_heard(1000);
            assert!(after <= 400, "{after} ms after {minutes} minutes");
            world.freeze(minutes * 30_000);
            world.board.turn(Knob::SliderA, 0);
            world.freeze(minutes * 30_000);
            world.is_silent(1500, "the slider was closed while the program stood still");
            assert_eq!(world.opened_with, Some(0.0), "{minutes} minutes");
        }
    }
}

/// The slider was on its slow way up when the program stood still. Nobody hears the rest of that way, so it is left out.
#[test]
fn the_mixer_opens_only_when_every_control_is_at_its_knob() {
    for seed in SEEDS {
        for (frozen, place) in [(150, 4_095), (500, 4_095), (500, 0), (3000, 0), (3000, 1_000)] {
            let mut world = World::playing(seed);
            world.board.turn(Knob::SliderA, 0);
            world.run(200);
            world.pull();
            world.board.turn(Knob::SliderA, 4_095);
            world.run(300);
            world.plug();
            world.run(500 + seed % 11);
            assert!((0.01..0.9).contains(&world.at(SLIDER)), "it is on its way: {}", world.at(SLIDER));
            // After more than 0.6 s, the place isn't in the old messages that Linux has kept.
            world.freeze(frozen / 2);
            world.board.turn(Knob::SliderA, place);
            world.freeze(frozen / 2);
            world.run(500);
            assert_eq!(world.opened_with, Some(value(Knob::SliderA, place)), "{frozen} ms");
        }
    }
}

#[test]
fn after_a_freeze_the_music_is_soon_back() {
    for seed in SEEDS {
        let mut world = World::playing(seed);
        world.freeze(3000);
        // The next message, a new reserve for the player, and the 30 ms that the mixer stays closed.
        let after = world.until_heard(1000);
        assert!(after <= 150, "{after} ms");
        world.run(200);
        assert_eq!(world.at(SLIDER), 1.0);
    }
}

#[test]
fn a_program_that_was_frozen_without_a_board_waits_a_second_for_it() {
    for seed in SEEDS {
        let mut world = World::playing(seed);
        world.pull();
        world.run(5000);
        world.freeze(2000);
        world.is_silent(NO_BOARD / MS - 10, "perhaps the board says something");
        world.until_heard(300);
        world.run(200);
        world.is_heard(2000, 0.1, "the music goes on with the last places");

        // Somebody closed the slider and plugged the cable in while it was frozen.
        world.freeze(1000);
        world.board.turn(Knob::SliderA, 0);
        world.plug();
        world.freeze(1000);
        world.is_silent(4000, "the slider was closed while the program was frozen");
    }
}

/// Nobody sees the knobs, so what a script did last still counts after a standstill.
#[test]
fn a_track_that_a_script_closed_without_a_board_stays_closed_after_a_freeze() {
    for seed in SEEDS {
        for blind in [false, true] {
            let mut world = World::playing(seed);
            let shared = world.desk.mixer.shared();
            if blind {
                world.board.converter(false);
            } else {
                world.pull();
            }
            world.run(500);
            shared.turn(SLIDER, 0.0);
            shared.turn(CUE, 1.0);
            world.run(500);
            for frozen in [150, 3000] {
                world.freeze(frozen);
                world.is_silent(3000, "a script closed the slider");
                assert!(world.heard, "the mixer is open, and only the slider keeps it silent");
                assert_eq!((world.opened_with, world.at(CUE)), (Some(0.0), 1.0));
            }
            // And the script can open it again.
            shared.turn(SLIDER, 0.5);
            world.until_heard(100);
        }
    }
}

/// It waits for a board, and is frozen again. The time in which it was frozen is no waiting.
#[test]
fn a_program_that_is_frozen_while_it_waits_begins_to_wait_again() {
    for seed in 0..50 {
        let mut world = World::playing(seed);
        world.pull();
        world.freeze(500);
        world.is_silent(500, "it waits for a board");
        world.board.turn(Knob::SliderA, 0);
        world.plug();
        world.freeze(3000);
        // A hand is on another knob, so the board has news all the time.
        for i in 0..400 {
            world.board.turn(Knob::Phones, 2_000 + i);
            world.go();
        }
        world.is_silent(1500, "the slider was closed while the program was frozen");
        assert_eq!(world.opened_with, Some(0.0), "seed {seed}");
    }
}

/// The cable goes in just before the program would go on without a board. That board gets the time to say something.
#[test]
fn a_board_that_comes_in_the_last_moment_is_heard_first() {
    for seed in SEEDS {
        for late in [700, 800, 900, 970] {
            let mut world = World::playing(seed);
            world.pull();
            world.board.turn(Knob::SliderA, 0);
            world.freeze(500);
            world.is_silent(late - 250, "nobody knows where the slider is");
            world.looked = world.now;
            world.is_silent(240, "nobody knows where the slider is");
            world.plug();
            world.is_silent(3000, "the slider was closed");
            assert_eq!(world.opened_with, Some(0.0), "plugged in after {late} ms");
        }
    }
}

#[test]
fn a_loose_cable_doesnt_keep_the_music_away() {
    for seed in SEEDS {
        let mut world = World::playing(seed);
        world.pull();
        world.freeze(500);
        let start = world.now;
        while world.peak == 0.0 {
            // Each time the program finds the board, and it is gone before it has said anything that counts.
            world.plug();
            while !world.open && world.peak == 0.0 {
                world.go();
            }
            world.run(20);
            world.pull();
            world.run(20);
            assert!(world.now - start < AT_MOST + 300 * MS, "still silent");
        }
        assert!(world.now - start > AT_MOST - 10 * MS, "each new cable gets its time: {}", (world.now - start) / MS);
    }
}

#[test]
fn a_board_that_hangs_stops_nothing_and_comes_back() {
    for seed in SEEDS {
        let mut world = World::playing(seed);
        world.board.hangs = true;
        world.is_heard(3000, 0.1, "the board hangs");
        assert_eq!(world.said.last().unwrap(), "The board of the knobs says nothing. The music goes on as it was");
        world.board.turn(Knob::SliderA, 0);
        world.board.starts(world.now);
        world.run(300);
        world.is_silent(1000, "it started again, and its slider is closed");
    }
}

#[test]
fn without_its_converter_the_board_doesnt_open_the_mixer() {
    for seed in SEEDS {
        let mut world = World::new(seed);
        world.board.converter(false);
        world.plug();
        world.board.converter(false);
        world.is_silent(3000, "nobody knows where the slider is");
        world.board.converter(true);
        world.until_heard(200);
        world.run(500);

        // It is lost while the music plays, and the slider closes meanwhile. Nobody can see that.
        world.board.converter(false);
        world.is_heard(500, 0.1, "the converter is lost");
        world.board.turn(Knob::SliderA, 0);
        world.freeze(500);
        // The board speaks, and what it says about the knobs is old.
        world.is_silent(NO_BOARD / MS - 10, "nobody knows where the slider is");
        world.board.converter(true);
        world.run(20);
        world.is_silent(2000, "the slider is closed");
    }
}

#[test]
fn a_press_is_done_once_whatever_is_repeated() {
    for seed in SEEDS {
        let mut world = World::playing(seed);
        for presses in 1..=5 {
            let now = world.now;
            world.board.tap(Key::CueA, now);
            // Every message goes twice.
            for _ in 0..100 {
                world.go();
                if let Some(last) = world.linux.back().copied() {
                    world.linux.push_back(last);
                }
            }
            assert_eq!(world.at(CUE), (presses % 2) as f32, "after {presses} presses");
        }
        // Six changes in one gap are all there.
        world.freeze(60);
        for _ in 0..3 {
            let now = world.now;
            world.board.tap(Key::CueA, now);
        }
        world.run(100);
        assert_eq!(world.at(CUE), 0.0);
    }
}

/// A script on its socket and the board turn the same controls. The last word counts, but only the board opens the mixer.
#[test]
fn a_script_and_the_board_can_both_be_used() {
    for seed in SEEDS {
        let mut world = World::new(seed);
        let shared = world.desk.mixer.shared();
        world.run(500);
        shared.turn(SLIDER, 0.6);
        shared.turn(Control::Main, 0.7);
        world.known.set(world.now);
        world.until_heard(200);
        world.run(200);
        world.is_heard(300, 0.01, "without a board the script is enough");

        world.plug();
        world.run(1000);
        assert_eq!(world.at(SLIDER), 1.0, "the board came last");
        shared.turn(SLIDER, 0.3);
        world.run(100);
        assert_eq!(world.at(SLIDER), 0.3, "then the script");
        world.board.turn(Knob::SliderA, 2_048);
        world.run(500);
        assert_eq!(world.at(SLIDER), value(Knob::SliderA, 2_048), "then the hand");
        let last = |world: &World, part: &str| world.said.iter().filter(|line| line.contains(part)).count();
        assert_eq!(last(&world, "A script has moved Slider(A):"), 1, "{:?}", world.said);

        // The script answers at once after a freeze, and can't know that the slider was closed.
        world.board.turn(Knob::SliderA, 0);
        world.freeze(500);
        world.known.set(world.now + 5 * MS);
        world.is_silent(1000, "only the board knows its slider");
        assert_eq!(world.opened_with, Some(0.0));

        // The same without its cable. The script's answer doesn't make the wait any shorter.
        world.board.turn(Knob::SliderA, 4_095);
        world.until_heard(200);
        world.pull();
        world.run(100);
        world.freeze(500);
        world.known.set(world.now + 5 * MS);
        world.is_silent(NO_BOARD / MS - 10, "the script can't know the slider");
        world.until_heard(300);
    }
}

/// The knob moves by a hair, and a script had its control at the other end. So the control goes to the knob, and never in one
/// step: what gets quieter as fast as a hand, everything else in up to a second.
#[test]
fn a_hand_after_a_script_never_makes_a_jump() {
    for seed in SEEDS {
        for (knob, control) in [
            (Knob::SliderA, SLIDER),
            (Knob::GainA, Control::Gain(Channel::A)),
            (Knob::LowA, Control::Low(Channel::A)),
            (Knob::FilterA, Control::Filter(Channel::A)),
            (Knob::Main, Control::Main),
            (Knob::Blend, Control::Blend),
            (Knob::Phones, Control::Phones),
            (Knob::Amount, Control::EchoAmount),
            (Knob::Amount, Control::ReverbAmount),
        ] {
            let (low, _, high) = control.range();
            for (place, script, louder) in [(4_095, low, true), (300, high, false)] {
                let mut world = World::playing(seed);
                let shared = world.desk.mixer.shared();
                world.board.turn(knob, place);
                world.run(300);
                shared.turn(control, script);
                world.run(1500);
                assert_eq!(world.at(control), script, "{control:?}: the last word was the script's");
                world.step = 0.0;
                world.board.turn(knob, place - 8);
                world.run(100);
                let there = value(knob, place - 8);
                let walks = louder
                    || matches!(
                        control,
                        Control::Filter(_) | Control::Blend | Control::EchoAmount | Control::ReverbAmount
                    );
                assert_eq!(world.at(control) != there, walks, "{control:?} from {script}: {}", world.at(control));
                world.run(1000);
                assert_eq!(world.at(control), there, "{control:?}: the hand came last");
                assert!(world.step < 1.001, "{control:?} from {script}: {} times the fastest hand", world.step);
            }
        }
    }
}

/// A cable that goes out and in isn't a hand. Only a knob that somebody moved meanwhile takes its control back.
#[test]
fn what_a_script_did_stays_when_the_cable_comes_back() {
    for seed in SEEDS {
        for blind in [false, true] {
            for before in [false, true] {
                let mut world = World::playing(seed);
                let shared = world.desk.mixer.shared();
                let out = |world: &mut World| if blind { world.board.converter(false) } else { world.pull() };
                let script =
                    || [(SLIDER, 0.0), (Control::Main, 0.2)].map(|(control, value)| shared.turn(control, value));
                if before {
                    script();
                    world.run(200);
                    out(&mut world);
                    world.run(300);
                } else {
                    out(&mut world);
                    world.run(200);
                    script();
                    world.run(300);
                }
                world.board.turn(Knob::Main, 4_095);
                world.step = 0.0;
                if blind {
                    world.board.converter(true);
                } else {
                    world.plug();
                }
                world.run(1500);
                assert_eq!((world.at(SLIDER), world.at(Control::Main)), (0.0, 1.0));
                assert!(world.step < 1.001, "{} times the fastest hand", world.step);
            }
        }
    }
}

/// A press turns Cue round from where a script has put it, and not from where the last press did.
#[test]
fn a_press_of_cue_after_a_script_turns_it_round() {
    for seed in SEEDS {
        let mut world = World::playing(seed);
        let shared = world.desk.mixer.shared();
        for (script, then) in [(1.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
            shared.turn(CUE, script);
            world.run(100);
            assert_eq!(world.at(CUE), script);
            let now = world.now;
            world.board.tap(Key::CueA, now);
            world.run(100);
            assert_eq!(world.at(CUE), then);
        }
    }
}

/// The music has been playing for a while with a script alone. Then somebody plugs the board in.
#[test]
fn the_first_board_of_an_evening_takes_over_without_a_jump() {
    for seed in SEEDS {
        for blind in [false, true] {
            let mut world = World::new(seed);
            let shared = world.desk.mixer.shared();
            for (control, value) in [(SLIDER, 0.3), (Control::Main, 0.5), (Control::Gain(Channel::A), -0.2), (CUE, 1.0)]
            {
                shared.turn(control, value);
            }
            world.run(10);
            world.known.set(world.now);
            world.until_heard(200);
            world.run(300);
            world.step = 0.0;
            let quiet = world.peak * 0.9;
            world.plug();
            world.board.converter(!blind);
            world.is_heard(500, quiet, "the music goes on");
            if blind {
                assert_eq!(world.at(SLIDER), 0.3, "nobody knows where the knobs are");
                world.board.converter(true);
                world.run(60);
            }
            assert!((0.3..0.95).contains(&world.at(SLIDER)), "it is on its way: {}", world.at(SLIDER));
            world.run(1000);
            for (control, knob) in
                [(SLIDER, Knob::SliderA), (Control::Main, Knob::Main), (Control::Gain(Channel::A), Knob::GainA)]
            {
                assert_eq!(world.at(control), value(knob, world.board.place(knob)), "{control:?}");
            }
            assert_eq!(world.at(CUE), 1.0, "Cue stays as the script had it");
            assert!(world.heard && world.step < 1.001, "{}", world.step);
            assert!(world.said.iter().any(|line| line.contains("slider A")), "{:?}", world.said);
            // From now on only the board opens the mixer.
            world.board.turn(Knob::SliderA, 0);
            world.freeze(500);
            world.known.set(world.now + 5 * MS);
            world.is_silent(1000, "only the board knows its slider");
        }
    }
}

/// One knob moves both effects, and a script had them in different places. Each one goes its own way to the knob.
#[test]
fn both_effects_walk_from_their_own_number_when_the_first_board_comes() {
    for seed in SEEDS {
        for (echo, reverb) in [(0.0, 1.0), (1.0, 0.0), (0.2, 0.7)] {
            let mut world = World::new(seed);
            let shared = world.desk.mixer.shared();
            let all =
                [(SLIDER, 1.0), (Control::Main, 0.7), (Control::EchoAmount, echo), (Control::ReverbAmount, reverb)];
            for (control, value) in all {
                shared.turn(control, value);
            }
            world.run(10);
            world.known.set(world.now);
            world.until_heard(200);
            world.run(300);
            world.step = 0.0;
            world.plug();
            world.run(350);
            for (control, from) in [(Control::EchoAmount, echo), (Control::ReverbAmount, reverb)] {
                let (now, to) = (world.at(control), value(Knob::Amount, world.board.place(Knob::Amount)));
                assert!(now != to && (now - from).abs() < 0.35, "{control:?} goes from {from} to {to} and is at {now}");
            }
            world.run(1000);
            for control in [Control::EchoAmount, Control::ReverbAmount] {
                assert_eq!(world.at(control), value(Knob::Amount, world.board.place(Knob::Amount)), "{control:?}");
            }
            assert!(world.heard && world.step < 1.001, "{}", world.step);
        }
    }
}

/// The real rules of the board, with contacts that need their time and knobs that tremble.
#[test]
fn the_real_rules_of_the_board_move_the_mixer_too() {
    for seed in SEEDS {
        let mut world = World::new(seed);
        world.board = Board::real(world.now, 7);
        world.plug();
        let after = world.until_heard(1000);
        assert!(after <= 450, "{after} ms");
        world.run(100);
        world.step = 0.0;
        world.is_heard(2000, world.peak * 0.98, "nobody touches anything");
        assert!(world.step < 0.02, "the knobs tremble by almost nothing: {}", world.step);
        for presses in 1..=3 {
            for down in [true, false] {
                let now = world.now;
                world.board.key(Key::CueA, down, now);
                world.run(60);
            }
            assert_eq!(world.at(CUE), (presses % 2) as f32);
        }
        for place in [3_000, 2_000, 1_000] {
            world.board.turn(Knob::SliderA, place);
            world.run(200);
            assert!((world.at(SLIDER) - value(Knob::SliderA, place)).abs() < 0.001, "{}", world.at(SLIDER));
        }
        world.board.turn(Knob::SliderA, 0);
        world.run(100);
        world.is_silent(500, "it is closed, however much it trembles");
        assert!(world.step < 1.001, "{}", world.step);
    }
}

/// The board hangs, or loses its converter, in the same moment as the program. So there is no news after it woke up.
#[test]
fn a_board_that_hangs_while_the_program_is_frozen_is_waited_for_and_not_for_ever() {
    for seed in SEEDS {
        let mut world = World::playing(seed);
        world.freeze(20);
        world.board.hangs = true;
        world.freeze(1000);
        world.is_silent(NO_BOARD / MS - 10, "only old messages");
        let after = world.until_heard(3000);
        assert!(after < 2100, "{after} ms");
        world.board.turn(Knob::SliderA, 0);
        world.board.starts(world.now);
        world.run(300);
        world.is_silent(500, "it speaks again, and its slider is closed");
    }
}

/// What was seen in some evenings.
#[derive(Default)]
struct Seen {
    freezes: u64,
    pulls: u64,
    /// Looks at a slider that was closed.
    closed: u64,
    /// Controls that a script turned.
    scripts: u64,
    fastest: f32,
}

/// Many evenings in which everything happens at any moment.
#[test]
fn random_evenings() {
    let number = |name| std::env::var(name).ok().and_then(|n| n.parse::<u64>().ok());
    if let Some(one) = number("KNOBS_EVENING") {
        evening(one);
        return;
    }
    let evenings = number("KNOBS_EVENINGS").unwrap_or(150);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() as u64);
    let mut all = Seen::default();
    std::thread::scope(|scope| {
        let some = |first: u64| (first..evenings).step_by(threads as usize).map(evening).collect::<Vec<Seen>>();
        let threads: Vec<_> = (0..threads).map(|first| scope.spawn(move || some(first))).collect();
        for seen in threads.into_iter().flat_map(|thread| thread.join().unwrap()) {
            all.freezes += seen.freezes;
            all.pulls += seen.pulls;
            all.closed += seen.closed;
            all.scripts += seen.scripts;
            all.fastest = all.fastest.max(seen.fastest);
        }
    });
    println!(
        "{evenings} evenings of 20 s, {} freezes, {} cables pulled. {} looks at a closed slider, all silent. \
         {} controls turned by a script. The fastest control: {:.0}% of the fastest hand",
        all.freezes,
        all.pulls,
        all.closed,
        all.scripts,
        all.fastest * 100.0
    );
    assert!(all.closed > evenings * 1000);
}

/// One of them, always the same one for the same number.
fn evening(seed: u64) -> Seen {
    let mut seen = Seen::default();
    let mut world = World::new(1_000_000 + seed);
    // Every second evening has the real rules of the board. They need some milliseconds until they tell a new place.
    if seed % 2 == 1 {
        world.board = Board::real(world.now, 7);
    }
    let needs = if world.board.is_real() { 10 } else { 0 };
    world.plug();
    // The slider has been closed since then, on the clock of a program that is awake. The board has been in reach, with its converter, since then.
    let (mut closed, mut sees) = (None::<Nanos>, Some(world.awake));
    // It was closed when the program woke up with a board that could be seen, and it still is.
    let mut asleep = false;
    let mut story = VecDeque::new();
    while world.now < 20_000 * MS {
        let what = world.dice.from(0, 4000);
        if what <= 76 {
            story.push_back((world.now / MS, what, world.board.place(Knob::SliderA)));
            story.drain(..story.len().saturating_sub(20));
        }
        match what {
            0..=20 => {
                let place = [0, 0, world.dice.from(0, 4_095), 4_095][world.dice.from(0, 3) as usize] as u16;
                world.board.turn(Knob::SliderA, place);
            }
            21..=60 => {
                let knob = Knob::ALL[world.dice.from(0, 15) as usize];
                if knob != Knob::SliderA {
                    let place = world.dice.from(0, 4_095) as u16;
                    world.board.turn(knob, place);
                }
            }
            61 | 62 => {
                world.pull();
                seen.pulls += 1;
            }
            63..=68 => world.plug(),
            69 => world.board.converter(false),
            70..=74 if !world.board.has_converter() => world.board.converter(true),
            75 | 76 => {
                let long = [30, 90, 110, 500, 3000][world.dice.from(0, 4) as usize];
                let when = world.dice.from(0, long - needs);
                let what = world.dice.from(0, 4);
                world.freeze(when);
                match what {
                    0 | 1 => world.board.turn(Knob::SliderA, 0),
                    2 => world.plug(),
                    _ => {}
                }
                world.freeze(long - when);
                seen.freezes += 1;
                let reached = world.plugged && world.board.has_converter();
                asleep = long > 100 && reached && world.board.place(Knob::SliderA) == 0;
            }
            // A script turns any control but the slider that is watched, and no effect on: it would ring on behind that slider.
            77..=84 => {
                let control = Control::ALL[world.dice.from(0, Control::ALL.len() as u64 - 1) as usize];
                let (low, _, high) = control.range();
                if control != SLIDER && !matches!(control, Control::Echo(_) | Control::Reverb(_)) {
                    let value = low + (high - low) * world.dice.from(0, 4) as f32 / 4.0;
                    world.script(control, value);
                    seen.scripts += 1;
                }
            }
            _ => {}
        }
        let shut = world.board.place(Knob::SliderA) == 0;
        closed = shut.then(|| closed.unwrap_or(world.awake));
        let reached = world.plugged && world.board.has_converter();
        sees = reached.then(|| sees.unwrap_or(world.awake));
        asleep &= shut && reached;
        world.go();
        // Closed for 150 ms while the program ran, and the board could be found and say so. Or closed when the program woke up.
        let is_shut = closed.is_some_and(|at| world.awake - at > 150 * MS);
        if asleep || is_shut && sees.is_some_and(|at| world.awake - at > 500 * MS) {
            seen.closed += 1;
            assert_eq!(world.peak, 0.0, "evening {seed}, at {} ms: a closed slider plays. {story:?}", world.now / MS);
        }
    }
    assert!(world.step < 1.001, "evening {seed}: a control went {} times as fast as the fastest hand", world.step);
    seen.fastest = world.step;
    seen
}
