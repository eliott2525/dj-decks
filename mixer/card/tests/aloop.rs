//! The part for a real card, against Linux's own pretended card `snd-aloop`: what is played on one side comes out on the
//! other one. It is a perfect cable and no card, so it proves that this program opens, links, starts, plays, reads, and counts
//! gaps. It says nothing about a UMC404HD.
//!
//! It needs the module, so it only runs when asked: `sudo modprobe snd-aloop`, then
//! `cargo test -p mixer-card --features alsa --test aloop -- --ignored --test-threads 1`.
#![cfg(all(feature = "alsa", target_os = "linux"))]

use mixer_card::card::{Card, Facts, Fault};
use mixer_card::db;
use mixer_card::desk::{Desk, Next, Threaded};
use mixer_card::guard::{Guard, Quiet};
use mixer_card::real::{RealCard, Which, first};
use mixer_card::tone::find_pattern;
use mixer_card::worker::{Event, Order, Playing, Window};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

fn open(block: usize, blocks: usize) -> RealCard {
    let which = Which::Other { out: "hw:Loopback,0,0".into(), into: "hw:Loopback,1,0".into() };
    RealCard::open(which, block, blocks).unwrap()
}

fn window(desk: &mut Threaded) -> Window {
    loop {
        match desk.next(Duration::from_secs(5)) {
            Next::Event(Event::Window(w)) => return w,
            Next::Event(_) => (),
            Next::Nothing => panic!("no block for 5 seconds"),
            Next::Ended => panic!("the worker has ended"),
        }
    }
}

fn wait(desk: &mut Threaded, playing: Playing) -> Window {
    (0..20).map(|_| window(desk)).find(|w| w.playing == playing).expect("it never plays this")
}

#[test]
#[ignore = "needs snd-aloop"]
fn each_output_arrives_alone_and_as_loud_as_it_left() {
    // These machines are shared, so the blocks are large.
    let card = open(512, 6);
    println!("{}", card.facts());
    assert_eq!((card.facts().ins, card.facts().outs, card.facts().other), (4, 4, true));
    let mut desk = Threaded::new(Box::new(card), Arc::default(), first).unwrap();
    for output in 1..=4 {
        let quiet = wait(&mut desk, Playing::Nothing);
        assert!(quiet.ins.iter().all(|s| s.peak == 0.0), "{:?}", quiet.ins);
        desk.link().orders.send(Order::Note { output, frames: 6 * 48_000 }).unwrap();
        let w = wait(&mut desk, Playing::Note(output));
        for (i, s) in w.ins.iter().enumerate() {
            if i + 1 == output {
                assert!((db(s.at[0].into()) + 20.0).abs() < 0.1, "output {output}: {s:?}");
            } else {
                assert_eq!(s.peak, 0.0, "output {output} reached input {}", i + 1);
            }
        }
        desk.link().orders.send(Order::Silence).unwrap();
    }
    let last = wait(&mut desk, Playing::Nothing);
    println!("{} blocks, gaps {:?}, short {}", last.blocks, last.gaps, last.short);
    assert_eq!((last.refused, last.short, last.missed), (None, 0, 0));
}

#[test]
#[ignore = "needs snd-aloop"]
fn the_way_through_the_card_is_the_same_each_time() {
    let mut all = vec![];
    for _ in 0..4 {
        let mut desk = Threaded::new(Box::new(open(256, 4)), Arc::default(), first).unwrap();
        wait(&mut desk, Playing::Nothing);
        desk.link().orders.send(Order::Pattern { output: 1, into: vec![0.0; 4 * 12_000].into() }).unwrap();
        let caught = loop {
            match desk.next(Duration::from_secs(5)) {
                Next::Event(Event::Pattern(sound)) => break sound,
                Next::Event(_) => (),
                _ => panic!("nothing was caught"),
            }
        };
        let one: Vec<f32> = caught.as_chunks::<4>().0.iter().map(|f| f[0]).collect();
        let (frames, sure) = find_pattern(&one).unwrap();
        assert!(sure > 3.0, "{sure}");
        all.push(frames);
    }
    println!("The delay in frames, four times: {all:?}");
    // Three blocks of 256 wait in the card. What the module adds on its own isn't promised.
    assert!(all.iter().all(|x| (768..=768 + 2 * 256).contains(x)), "{all:?}");
}

/// Hands over nothing for a while, as a computer that does something else.
struct Late(RealCard, Arc<AtomicBool>);

impl Card for Late {
    fn facts(&self) -> &Facts {
        self.0.facts()
    }
    fn read(&mut self, input: &mut [f32]) -> Result<usize, Fault> {
        if self.1.swap(false, Ordering::AcqRel) {
            std::thread::sleep(Duration::from_millis(300));
        }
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
#[ignore = "needs snd-aloop"]
fn a_gap_is_counted_the_note_ends_and_the_card_goes_on() {
    let late = Arc::new(AtomicBool::new(false));
    let mut desk = Threaded::new(Box::new(Late(open(512, 4), late.clone())), Arc::default(), first).unwrap();
    let before = wait(&mut desk, Playing::Nothing);
    desk.link().orders.send(Order::Note { output: 1, frames: 20 * 48_000 }).unwrap();
    wait(&mut desk, Playing::Note(1));
    late.store(true, Ordering::Release);
    let after = wait(&mut desk, Playing::Nothing);
    println!("gaps {}, then {}, pause {} ms", before.gaps, after.gaps, after.pause / 1_000_000);
    assert!(after.gaps > before.gaps);
    let later = window(&mut desk);
    assert!(later.blocks > after.blocks, "the card stands still");
    assert!(later.outs.iter().all(|s| s.peak == 0.0), "the note began again by itself");
}

#[test]
#[ignore = "needs snd-aloop"]
fn a_card_that_is_in_use_or_does_not_exist_is_refused_with_a_sentence() {
    let mut card = open(512, 4);
    let which = Which::Other { out: "hw:Loopback,0,0".into(), into: "hw:Loopback,1,0".into() };
    let error = RealCard::open(which, 512, 4).err().unwrap();
    println!("{error}");
    assert!(error.contains("can't be opened"), "{error}");
    let mut guard = Guard::new();
    card.write(guard.pass(&mut [0.0; 4 * 512], 4)).unwrap();
    // Nobody has a UMC404HD here, and it must not take this one in its place.
    let error = RealCard::open(Which::Ours, 128, 3).err().unwrap();
    println!("{error}");
    assert!(error.contains("1397:0509") && error.contains("Loopback"), "{error}");
}

/// Runs the program itself, with a person who waits for each question. Gives its exit code and all that it said.
fn program(arguments: &[&str], answers: &[&str], interrupt: bool) -> (Option<i32>, String) {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    let log =
        std::env::temp_dir().join(format!("card-check-{}-{}.log", std::process::id(), arguments.len() + answers.len()));
    let _ = std::fs::remove_file(&log);
    let mut child = Command::new(env!("CARGO_BIN_EXE_card-check"))
        .args(["--other", "hw:Loopback,0,0", "hw:Loopback,1,0", "--block", "512", "--blocks", "6", "--log"])
        .arg(&log)
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (mut to, mut from) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
    let first = answers.first();
    let (mut all, mut answers) = (String::new(), answers.iter());
    let mut byte = [0];
    while from.read(&mut byte).unwrap_or(0) == 1 {
        all.push(byte[0] as char);
        if all.ends_with("\n> ") {
            match answers.next() {
                Some(&"Enter, then stop") => {
                    writeln!(to).unwrap();
                    std::thread::sleep(Duration::from_millis(1_300));
                    writeln!(to, "stop").unwrap();
                }
                Some(line) => writeln!(to, "{line}").unwrap(),
                None if interrupt => {
                    let _ = Command::new("kill").args(["-INT", &child.id().to_string()]).status();
                }
                None => panic!("one more question than expected:\n{all}"),
            }
        }
    }
    let code = child.wait().unwrap().code();
    let written = std::fs::read_to_string(&log).unwrap();
    let _ = std::fs::remove_file(&log);
    println!("{all}\nends with {code:?}\n{written}");
    assert!(written.contains("NOT THE REAL ONE"));
    // Without the word it ends before the first measurement. Otherwise there is a line for each second.
    assert_eq!(written.contains("playing=nothing"), first == Some(&"silent"));
    (code, all + &written)
}

#[test]
#[ignore = "needs snd-aloop"]
fn the_program_runs_from_its_first_question_to_its_last_line() {
    // The card alone: a perfect cable is silent, so this passes.
    let (code, all) = program(&["--check", "2"], &["silent", "", "dark"], false);
    assert_eq!(code, Some(0));
    assert!(all.contains("NOT THE REAL CARD") && all.contains("-> yes"));
    // The outputs of the room: a perfect cable gives back -20 dB in place of -37, so this is a NO.
    let (code, all) = program(&["--check", "3"], &["silent", "", ""], false);
    assert_eq!(code, Some(1));
    assert!(all.contains("NO. INPUT 1 hears -20.0 dB. Calculated were -37"), "{all}");
    // Without the word, nothing is played.
    assert_eq!(program(&["--check", "3"], &[""], false).0, Some(2));
    // `stop` while the note plays. It doesn't wait for a question, and nothing is measured any more.
    let (code, all) = program(&["--check", "3"], &["silent", "", "Enter, then stop"], false);
    assert_eq!(code, Some(2));
    assert!(all.contains("The program was stopped") && !all.contains("arrives"), "{all}");
    assert!(all.contains("playing=note1") || all.contains("playing=changing in=-2"), "nothing played: {all}");
    // Ctrl-C at a question.
    let (code, all) = program(&["--check", "3"], &["silent"], true);
    assert_eq!(code, Some(2));
    assert!(all.contains("The program was stopped"), "{all}");
}
