//! The threads that read the board and write its lights, on the real clock. The cable is a pair of sockets.
#![cfg(target_os = "linux")]
#![allow(unsafe_code)]

#[path = "pretend/plugged.rs"]
mod plugged;
mod pretend;

use board_cable::Port;
use board_message::mixer::{Key, Knob};
use mixer_core::{Channel, Control};
use mixer_live::{Blocks, LiveMixer, Nanos, Source, input};
use mixer_panel::{Marks, Panel};
use mixer_program::OUTS;
use mixer_program::desk::Desk;
use mixer_program::knobs::{Link, follow};
use mixer_program::known::Known;
use plugged::{Plugged, sockets, until, wait};
use pretend::{Board, MS};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The mixer with a pretended card of 128 frames a block, and the thread of the knobs. Both run until the test ends.
struct Mixer {
    /// Where the last block found slider A and Cue A.
    slider: Arc<AtomicU32>,
    cue: Arc<AtomicU32>,
    open: Arc<AtomicBool>,
    /// The port that the program finds next.
    next: Arc<Mutex<Option<Port>>>,
    said: Arc<Mutex<Vec<String>>>,
}

impl Mixer {
    fn new(port: Option<Port>) -> Mixer {
        let start = Instant::now();
        let clock = move || start.elapsed().as_nanos() as Nanos + 1;
        let blocks = Blocks { piece: 128, card: 128, late: 480 };
        let source = || Source::Own(Box::new(input(48_000, blocks).1));
        let mixer = LiveMixer::new(48_000, [source(), source()]);
        let known = Arc::new(Known::default());
        let link = Link::new(Panel::new(Marks::default()), mixer.shared(), Arc::clone(&known));
        let one = Mixer {
            slider: Arc::default(),
            cue: Arc::default(),
            open: Arc::default(),
            next: Arc::new(Mutex::new(port)),
            said: Arc::default(),
        };
        let (slider, cue, open) = (Arc::clone(&one.slider), Arc::clone(&one.cue), Arc::clone(&one.open));
        let mut desk = Desk::new(mixer, clock());
        std::thread::spawn(move || {
            let mut out = [0.0; 128 * OUTS];
            loop {
                let made = desk.block(&mut out, clock(), known.at(), clock);
                for (control, value) in desk.mixer.told() {
                    match control {
                        Control::Slider(Channel::A) => slider.store(value.to_bits(), Ordering::Relaxed),
                        Control::Cue(Channel::A) => cue.store(value.to_bits(), Ordering::Relaxed),
                        _ => {}
                    }
                }
                open.store(made.open, Ordering::Release);
                if let Some(woke) = desk.asks() {
                    known.ask(woke);
                }
                std::thread::sleep(std::time::Duration::from_nanos(2_666_667));
            }
        });
        let (next, said) = (Arc::clone(&one.next), Arc::clone(&one.said));
        std::thread::spawn(move || {
            follow(link, clock, || Ok(next.lock().unwrap().take()), |line| said.lock().unwrap().push(line.into()))
        });
        one
    }

    fn slider(&self) -> f32 {
        f32::from_bits(self.slider.load(Ordering::Relaxed))
    }

    fn cue(&self) -> bool {
        f32::from_bits(self.cue.load(Ordering::Relaxed)) > 0.5
    }

    fn opens(&self) {
        until("the mixer opens", || self.open.load(Ordering::Acquire));
    }
}

/// The number for the mixer when slider A, that nobody has measured, stands here.
fn open(place: u16) -> f32 {
    Marks::default().value(Knob::SliderA, place) as f32
}

fn ms(ns: Nanos) -> f64 {
    ns as f64 / MS as f64
}

/// Whether slider A is where its knob stands. A real knob trembles by a place or two.
fn is_at(mixer: &Mixer, place: u16) -> bool {
    (mixer.slider() - open(place)).abs() < 0.001
}

#[test]
fn a_hand_reaches_the_mixer_and_the_lights_come_back() {
    for (rules, made) in [("without", Board::new(0, 1)), ("with", Board::real(0, 1))] {
        println!("A board {rules} the real rules:");
        reaches(made);
    }
}

fn reaches(made: Board) {
    let (wire, port) = sockets(true);
    let board = Plugged::with(wire, made);
    let mixer = Mixer::new(Some(port));
    mixer.opens();
    until("the slider is known", || mixer.slider() == 1.0);
    // Small moves, as a hand makes them: 1% of the way.
    let mut late: Vec<Nanos> = (0..200)
        .map(|i| {
            wait(7 + i % 5);
            let place = 4_000 - 41 * (1 + i as u16 % 2);
            board.board().turn(Knob::SliderA, place);
            until("the slider is there", || is_at(&mixer, place))
        })
        .collect();
    late.sort_unstable();
    // The board says something every 0.5 ms here, and the card asks for a block every 2.7 ms. On a shared machine it can be much
    // later, so this is only a limit for something that went wrong.
    println!(
        "  From the hand to the block that uses it: {:.1} ms in the middle, {:.1} ms in 9 of 10, {:.1} ms at most",
        ms(late[100]),
        ms(late[180]),
        ms(late[199])
    );
    assert!(late[100] < 50 * MS);
    // From one end to the other at once: the control goes as fast as the fastest hand, and no faster.
    board.board().turn(Knob::SliderA, 0);
    let whole = until("the slider is closed", || mixer.slider() == 0.0);
    println!("  From one end to the other in one message: {:.1} ms", ms(whole));
    assert!(whole >= 5 * MS, "rule 123: {whole}");

    let press = |down| {
        let at = board.now();
        board.board().key(Key::CueA, down, at);
    };
    press(true);
    until("Cue is on", || mixer.cue());
    press(false);
    let light = 1 << Key::CueA.number();
    until("its light is on", || board.shows().is_some_and(|orders| orders.on & light != 0));
    let request = board.shows().unwrap().request;
    until("the round trip is measured", || board.shows().unwrap().request != request);
    assert_eq!(*mixer.said.lock().unwrap(), ["The knobs are there, but only pretended"]);
}

/// Linux lets a write to a board that hangs wait for up to 5 seconds. No hand may wait for that.
#[test]
fn lights_that_never_arrive_hold_up_no_hand() {
    let (wire, port) = sockets(false);
    let board = Plugged::new(wire);
    let mixer = Mixer::new(Some(port));
    mixer.opens();
    wait(100);
    let mut most = 0;
    for i in 0..20 {
        let place = 4_000 - 40 * (i % 2);
        board.board().turn(Knob::SliderA, place);
        most = most.max(until("the slider is there", || is_at(&mixer, place)));
        wait(10);
    }
    assert!(most < 200 * MS, "{:.1} ms", ms(most));
    // And the cable can still come out.
    drop(board);
    until("it says so", || mixer.said.lock().unwrap().iter().any(|line| line.contains("cable of the knobs is out")));
}

/// Plugged in and out, quickly and often: no thread and no file stays behind, and nobody is told the same all the time.
#[test]
fn many_cables_leave_nothing_behind() {
    let files = || std::fs::read_dir("/proc/self/fd").unwrap().count();
    let writers = || {
        let names = std::fs::read_dir("/proc/self/task").unwrap().flatten();
        let names = names.filter_map(|one| std::fs::read_to_string(one.path().join("comm")).ok());
        names.filter(|name| name.trim() == "lights").count()
    };
    let (wire, port) = sockets(true);
    let mut board = Plugged::new(wire);
    let mixer = Mixer::new(Some(port));
    mixer.opens();
    let before = files();
    for _ in 0..12 {
        drop(board);
        let (wire, port) = sockets(true);
        board = Plugged::new(wire);
        *mixer.next.lock().unwrap() = Some(port);
        wait(270);
    }
    board.board().turn(Knob::SliderA, 1_000);
    until("the last board is heard", || is_at(&mixer, 1_000));
    // The other tests of this file come and go meanwhile, with a few files and one writer each.
    let (after, writers) = (files(), writers());
    assert!(after <= before + 12 && writers <= 4, "{before} files before, {after} after, {writers} writers");
}

/// Without this module's own use of it, the pretended board of the other tests would be half unused here.
#[test]
fn a_new_board_begins_with_all_that_it_knows() {
    let mut board = Board::new(0, 1);
    assert!(board.says(0).is_some() && board.says(MS).is_none() && board.says(10 * MS).is_some());
}
