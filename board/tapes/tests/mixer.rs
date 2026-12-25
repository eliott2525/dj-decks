//! Tapes of the mixer's board. The board in here is made by hand and is no more than a list of numbers: it has no contacts
//! and no trembling. The real rules of the board take its place when they exist, with a stage as in `src/stage.rs`.
use board_message::mixer::{Choice, PLACES};
use board_message::mixer::{Fault, KEPT, KNOBS, Key, Knob, Message, News, Reader};
use board_message::{Change, Flags};
use board_tapes::{Dice, Line, Tape, play};

const MS: u64 = 1_000;
/// The mixer's clock shows this much more than the board's.
const APART: u64 = 3_000_000;

struct HandBoard {
    now: u64,
    message: Message,
    made: Vec<(Key, bool, u64)>,
    changed: bool,
    said: u64,
    losing: bool,
    lines: Vec<(u64, Line)>,
}

impl HandBoard {
    fn new() -> HandBoard {
        let message = Message {
            flags: Flags(Flags::SIMULATED | Flags::WHEEL),
            boot: 0x1a2b,
            number: 0,
            reply: 0,
            time: 0,
            total: 0,
            down: 0,
            turns: 0,
            places: [2_048; KNOBS],
            ignored: 0,
            choice: Choice { effect: 1, channel: 3 },
            last: [None; KEPT],
        };
        let lines = vec![(APART, Line::Opened)];
        HandBoard { now: 0, message, made: Vec::new(), changed: true, said: 0, losing: false, lines }
    }

    fn key(&mut self, key: Key, down: bool) {
        self.message.total += 1;
        self.message.down = self.message.down & !(1 << key.number()) | u16::from(down) << key.number();
        self.made.push((key, down, self.now));
        self.changed = true;
    }

    fn turn(&mut self, knob: Knob, place: u16) {
        self.message.places[usize::from(knob.number())] = place;
        self.changed = true;
    }

    /// As the real one: a message at each change, and at least every 10 ms.
    fn run(&mut self, until: u64) {
        while self.now < until {
            self.now += MS;
            if !std::mem::take(&mut self.changed) && self.now < self.said + 10 * MS {
                continue;
            }
            self.said = self.now;
            self.message.time = self.now as u32;
            self.message.number = self.message.number.wrapping_add(1);
            for (place, (key, down, at)) in self.message.last.iter_mut().zip(self.made.iter().rev()) {
                *place = Some(Change { number: key.number(), down: *down, age: Some((self.now - at) as u32) });
            }
            if !self.losing {
                self.lines.push((self.now + APART, Line::Message(self.message.write())));
            }
        }
    }

    fn finish(mut self, title: &str) -> Tape {
        self.lines.push((self.now + APART, Line::End));
        Tape { title: title.into(), about: "Made by hand".into(), simulated: true, lines: self.lines }
    }
}

/// A bit of everything, and seven changes that nobody saw.
fn some_mixing() -> Tape {
    let mut board = HandBoard::new();
    board.run(100 * MS);
    board.key(Key::CueA, true);
    board.run(110 * MS);
    board.turn(Knob::SliderA, PLACES);
    board.message.turns = 2;
    board.message.choice.effect = 2;
    board.run(150 * MS);
    board.losing = true;
    board.key(Key::CueA, false);
    for i in 0..3 {
        board.run((160 + 10 * i) * MS);
        board.key(Key::Tap, true);
        board.key(Key::Tap, false);
    }
    board.run(200 * MS);
    board.losing = false;
    board.run(210 * MS);
    board.message.flags = Flags(Flags::SIMULATED);
    board.run(250 * MS);
    board.key(Key::Effect, true);
    board.run(260 * MS);
    board.lines.push((board.now + APART, Line::Closed));
    board.finish("A bit of everything")
}

#[test]
fn a_tape_of_the_mixers_board_is_told_by_its_own_reader() {
    let tape = some_mixing();
    assert!(tape.is_mixer());
    assert_eq!(Tape::read(&tape.write()).as_ref(), Ok(&tape), "the file holds all of it");
    let (all, counts) = tape.tell();
    let lines: Vec<_> = all.iter().map(|told| told.line.as_str()).collect();
    let places = [2_048; KNOBS].map(|p| p.to_string()).join(",");
    let here = format!(
        "3061000 here again=false waiting=none simulated=true hung=false effect=1 channel=3 places={places} made=3061000"
    );
    assert_eq!(
        lines,
        [
            here.as_str(),
            // 1,000 µs before, in steps of 32.
            "3101000 down CueA made=3100008",
            "3111000 turned +2 made=3111000",
            "3111000 chosen effect=2 channel=3 made=3111000",
            "3111000 moved SliderA 4095 made=3111000",
            "3201000 fault missed unseen=7",
            "3201000 up CueA made=3201000 why=missed",
            "3211000 fault no-knobs",
            "3251000 down Effect made=3250008",
            "3260000 up Effect made=3260000 why=gone",
            "3260000 gone unplugged",
        ]
    );
    let story: Vec<_> = all.iter().map(|told| told.story.as_str()).collect();
    assert!(story[0].starts_with("The board is there (SIMULATED hands). It says where all knobs stand. Effect: echo"));
    assert_eq!(story[4], "Slider A    100.0% of the way");
    assert!(story[5].contains("7 changes went by unseen, a message holds 6"));
    assert_eq!(story[6], "Cue A       up     LET GO BY THE MIXER, its release was missed");
    assert_eq!((counts.missed, counts.changes, counts.gone), (1, 2, 1));
}

#[test]
fn a_tape_of_the_button_board_is_not_taken_for_the_mixers() {
    for scene in board_tapes::scenes() {
        assert!(!scene.tape.is_mixer(), "{}", scene.name);
    }
    let silent = Tape { lines: vec![(0, Line::Opened)], ..some_mixing() };
    assert!(!silent.is_mixer(), "without a message it is told as before");
}

/// Hours of pretended mixing, with gaps of any length. Each press is done once, or an error shows it: changes that were done
/// plus changes that the errors counted are exactly all changes. After each gap every knob is where the hand left it.
#[test]
fn every_press_is_done_or_shows_and_no_knob_is_wrong() {
    let (mut done, mut shown, mut turned, mut compared) = (0, 0, 0, 0);
    for seed in 0..60 {
        let mut dice = Dice(seed);
        let mut board = HandBoard::new();
        board.run(100 * MS);
        let mut until = 0;
        while board.now < 120_000 * MS {
            if board.now >= until {
                board.losing = !board.losing;
                let longest = if board.losing { 250 } else { 400 };
                until = board.now + dice.from(1, longest) * MS;
            }
            match dice.from(0, 2) {
                0 => {
                    let key = Key::ALL[dice.from(0, 6) as usize];
                    let down = board.message.down >> key.number() & 1 == 0;
                    board.key(key, down);
                }
                1 => board.turn(Knob::ALL[dice.from(0, 15) as usize], dice.from(0, PLACES.into()) as u16),
                _ => {}
            }
            board.run(board.now + dice.from(1, 15) * MS);
        }
        // At the end everything arrives, and all fingers let go.
        board.losing = false;
        board.run(board.now + 200 * MS);
        Key::ALL
            .into_iter()
            .filter(|k| board.message.down >> k.number() & 1 == 1)
            .collect::<Vec<_>>()
            .into_iter()
            .for_each(|key| {
                board.key(key, false);
                board.run(board.now + MS);
            });
        let (made, end) = (board.made.clone(), board.message);
        let tape = board.finish("Random hands");
        let (mut reader, mut places, mut held) = (Reader::new(), [0; KNOBS], 0u16);
        let (mut told, mut counted) = (Vec::new(), 0);
        // The places that were told, for each moment that something was told, while the board is there.
        let (mut known, mut here) = (Vec::new(), false);
        play(&tape.lines, &mut reader, &mut |now, news| {
            match news {
                News::Here { places: all, .. } => (here, places) = (true, all.unwrap()),
                News::Moved { knob, place, .. } => {
                    let old = std::mem::replace(&mut places[usize::from(knob.number())], place);
                    assert_ne!(old, place, "{knob:?} is told twice");
                    turned += 1;
                }
                News::Down { key, at } => {
                    assert!(held >> key.number() & 1 == 0, "{key:?} goes down twice");
                    held |= 1 << key.number();
                    told.push((key, true, at));
                }
                News::Up { key, at, .. } => {
                    assert!(held >> key.number() & 1 == 1, "{key:?} comes up without a press");
                    held &= !(1 << key.number());
                    told.push((key, false, at));
                }
                News::Fault(Fault::Missed { unseen }) => counted += u64::from(unseen),
                News::Fault(other) => panic!("{other:?}"),
                News::Gone(_) => {
                    here = false;
                    assert_eq!(held, 0, "everything is let go first");
                }
                News::Turned { .. } | News::Chosen { .. } => panic!("nobody touched that"),
            }
            known.push((now, here.then_some(places)));
        });
        for (at, line) in &tape.lines {
            let Line::Message(bytes) = line else { continue };
            let last = known.partition_point(|(told, _)| told <= at).checked_sub(1).and_then(|i| known[i].1);
            if let Some(places) = last {
                assert_eq!(places, Message::read(bytes).unwrap().places, "seed {seed}, at {at}");
                compared += 1;
            }
        }
        assert_eq!((held, places), (0, end.places), "seed {seed}");
        assert_eq!(reader.counts().changes + counted, made.len() as u64, "seed {seed}");
        for (key, down, at) in told.iter().filter(|t| t.1) {
            // The ages go over the cable in steps of 32 µs.
            let real = made.iter().any(|m| (m.0, m.1) == (*key, *down) && (m.2 + APART..m.2 + APART + 32).contains(at));
            assert!(real, "seed {seed}: nobody pressed {key:?} at {at}");
        }
        (done, shown) = (done + reader.counts().changes, shown + counted);
    }
    println!(
        "{done} changes done, {shown} shown as lost, {turned} places told, right after each of {compared} messages"
    );
    assert!(done > 50_000 && shown > 20_000 && turned > 50_000 && compared > 200_000);
}
