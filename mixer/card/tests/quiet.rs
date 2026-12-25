//! Nothing loud, and nothing that stops with a step, ever gets to the card: also when somebody stops the program in the middle,
//! when it panics, and when the card goes.

use mixer_card::card::{Card, Facts, Fault};
use mixer_card::desk::{Calculated, Desk, Next, Threaded};
use mixer_card::guard::{LIMIT, Quiet};
use mixer_card::pretend::{Act, PretendCard, Table};
use mixer_card::worker::{Event, Order, Playing};
use mixer_core::{Channel, Control};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// The largest step from one frame to the next in our note: 930 Hz at the limit, and a little for its rise and fall.
const SMOOTH: f32 = 0.0123;
/// And when it has to end within 5 ms.
const QUICK: f32 = 0.0128;

fn begin(block: usize) -> (Calculated, Table) {
    let (card, table) = PretendCard::new(block, 3);
    (Calculated::new(Box::new(card), Arc::default()), table)
}

fn wait(desk: &mut dyn Desk, playing: Playing) {
    for _ in 0..60 {
        if let Next::Event(Event::Window(w)) = desk.next(Duration::from_secs(1))
            && w.playing == playing
        {
            return;
        }
    }
    panic!("it never plays {playing:?}");
}

fn send(desk: &dyn Desk, order: Order) {
    desk.link().orders.send(order).unwrap();
}

#[test]
fn a_program_that_is_stopped_lets_the_note_fall_and_leaves_silence_in_the_card() {
    for block in [64, 128, 480, 1024] {
        for order in [Order::Note { output: 2, frames: u64::MAX }, Order::Mixer] {
            let (mut desk, table) = begin(block);
            for channel in Channel::ALL {
                desk.link().proof.turn(Control::Slider(channel), 1.0);
                desk.link().proof.turn(Control::Cue(channel), 1.0);
            }
            let playing = if matches!(order, Order::Mixer) { Playing::Mixer } else { Playing::Note(2) };
            send(&desk, order);
            wait(&mut desk, playing);
            desk.link().stop.store(true, Ordering::Release);
            while !matches!(desk.next(Duration::ZERO), Next::Ended) {}
            let s = table.lock().unwrap();
            // Two notes at once can take steps of nearly the sum of both.
            assert!(s.loudest > 0.05 && s.loudest <= LIMIT && s.step <= SMOOTH + 0.01, "{} {}", s.loudest, s.step);
            assert!(s.silent_for >= 3 * block as u64, "{} frames of silence at the end", s.silent_for);
        }
    }
}

#[test]
fn a_program_that_panics_lets_the_note_fall_too() {
    let (mut desk, table) = begin(128);
    send(&desk, Order::Note { output: 1, frames: u64::MAX });
    wait(&mut desk, Playing::Note(1));
    let result = catch_unwind(AssertUnwindSafe(move || {
        let _desk = desk;
        panic!("on purpose");
    }));
    assert!(result.is_err());
    let s = table.lock().unwrap();
    assert!(s.loudest > 0.09 && s.loudest <= LIMIT && s.step <= SMOOTH, "{} {}", s.loudest, s.step);
    assert!(s.silent_for >= 384);
}

/// Breaks when the card has made so many blocks.
struct Breaks(PretendCard, usize);

impl Card for Breaks {
    fn facts(&self) -> &Facts {
        self.0.facts()
    }
    fn read(&mut self, input: &mut [f32]) -> Result<usize, Fault> {
        self.1 = self.1.checked_sub(1).expect("on purpose");
        self.0.read(input)
    }
    fn write(&mut self, out: Quiet<'_>) -> Result<(), Fault> {
        self.0.write(out)
    }
    fn again(&mut self) -> Result<(), String> {
        self.0.again()
    }
    fn gaps(&self) -> u64 {
        self.0.gaps()
    }
    fn now(&self) -> u64 {
        self.0.now()
    }
}

#[test]
fn when_the_thread_of_the_card_breaks_the_checks_notice_it() {
    let (card, table) = PretendCard::new(128, 3);
    let mut desk = Threaded::new(Box::new(Breaks(card, 2_000)), Arc::default(), || ()).unwrap();
    let _ = desk.link().orders.send(Order::Note { output: 1, frames: u64::MAX });
    while !matches!(desk.next(Duration::from_secs(1)), Next::Ended) {}
    assert!(table.lock().unwrap().loudest <= LIMIT);
}

#[test]
fn a_note_does_not_begin_again_when_the_card_is_back() {
    for act in [Act::Away(4_800), Act::Gap] {
        let (mut desk, table) = begin(128);
        send(&desk, Order::Note { output: 1, frames: u64::MAX });
        wait(&mut desk, Playing::Note(1));
        {
            let mut s = table.lock().unwrap();
            let now = s.frame;
            s.script.push((now + 1, act));
        }
        // An order that came while the card was away isn't kept for later either.
        wait(&mut desk, Playing::Nothing);
        for _ in 0..20 {
            if let Next::Event(Event::Window(w)) = desk.next(Duration::ZERO) {
                assert!(w.outs.iter().all(|s| s.peak == 0.0), "{act:?}: it plays again by itself");
            }
        }
    }
}

#[test]
fn a_second_sound_waits_for_nobody_it_is_dropped() {
    let (mut desk, table) = begin(128);
    send(&desk, Order::Note { output: 1, frames: u64::MAX });
    wait(&mut desk, Playing::Note(1));
    send(&desk, Order::Note { output: 3, frames: u64::MAX });
    send(&desk, Order::Mixer);
    send(&desk, Order::Pattern { output: 2, into: vec![0.0; 4 * 9_600].into() });
    for _ in 0..4 {
        if let Next::Event(Event::Window(w)) = desk.next(Duration::ZERO) {
            assert!(w.outs[1..].iter().all(|s| s.peak == 0.0), "{:?}", w.outs);
            assert_eq!(w.refused, None);
        }
    }
    send(&desk, Order::Silence);
    wait(&mut desk, Playing::Nothing);
    assert!(table.lock().unwrap().step <= SMOOTH);
}

#[test]
fn a_note_ends_quickly_when_an_input_is_far_too_loud() {
    let (mut desk, table) = begin(128);
    {
        let mut s = table.lock().unwrap();
        s.wires = vec![(mixer_card::person::Socket::Out(1), 1)];
        s.gain[0] = 40.0;
    }
    send(&desk, Order::Note { output: 1, frames: u64::MAX });
    let mut said = false;
    for _ in 0..6 {
        if let Next::Event(Event::Window(w)) = desk.next(Duration::ZERO) {
            said |= w.too_loud;
        }
    }
    let s = table.lock().unwrap();
    assert!(said && s.silent_for > 48_000, "{}", s.silent_for);
    assert!(s.loudest < 0.09 && s.step <= QUICK, "{} {}", s.loudest, s.step);
}
