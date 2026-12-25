//! The rules for reading the mixer's board, with messages made by hand. `R1` and so on are the rules in `../../SPEC.md`, `K1`
//! and so on those in `../../MIXER.md`. The rules with an R are one piece of code for both boards, and `reader.rs` tests them
//! too. Here they are tested with the messages of this board, which hold six changes and coarser ages.
use board_message::mixer::{Fault::*, Key::*, News::*, *};
use board_message::{Away, Change, Flags, SIZE, Why};

const START: [u16; KNOBS] = [2_048; KNOBS];

/// Writes messages as a board would, with every number under control.
struct Fake {
    message: Message,
    made: Vec<(u8, bool, u32)>,
}

impl Fake {
    fn new(time: u32, total: u32) -> Fake {
        let message = Message {
            flags: Flags(Flags::WHEEL),
            boot: 5,
            number: 0,
            reply: 0,
            time,
            total,
            down: 0,
            turns: 0,
            places: START,
            ignored: 0,
            choice: Choice { effect: 1, channel: 3 },
            last: [None; KEPT],
        };
        Fake { message, made: Vec::new() }
    }

    /// The button moves at this moment of the board's clock.
    fn change(&mut self, key: Key, down: bool, at: u32) {
        self.message.total = self.message.total.wrapping_add(1);
        self.message.down = self.message.down & !(1 << key.number()) | u16::from(down) << key.number();
        self.made.push((key.number(), down, at));
    }

    fn tap(&mut self, key: Key, at: u32) {
        self.change(key, true, at);
        self.change(key, false, at + 32);
    }

    fn turn(&mut self, knob: Knob, place: u16) {
        self.message.places[usize::from(knob.number())] = place;
    }

    /// The converter answers, or not. Without it the places are any numbers.
    fn converter(&mut self, there: bool) {
        self.message.flags = Flags(if there { Flags::WHEEL } else { 0 });
        self.message.places = if there { self.message.places } else { [77; KNOBS] };
    }

    fn say(&mut self, time: u32) -> [u8; SIZE] {
        self.message.time = time;
        self.message.number = self.message.number.wrapping_add(1);
        self.message.last = [None; KEPT];
        for (place, (number, down, at)) in self.message.last.iter_mut().zip(self.made.iter().rev()) {
            *place = Some(Change { number: *number, down: *down, age: Some(time.wrapping_sub(*at)) });
        }
        self.message.write()
    }
}

fn take(reader: &mut Reader, now: u64, bytes: &[u8]) -> Vec<News> {
    let mut all = Vec::new();
    reader.take(now, bytes, &mut |n| all.push(n));
    all
}

/// Two messages, 50 ms apart, and one more. Only that one is news. The board's clock is `time` when the mixer's is `now`.
fn settle(reader: &mut Reader, fake: &mut Fake, now: u64, time: u32) -> Vec<News> {
    for before in [55_000, 5_000] {
        assert_eq!(take(reader, now - u64::from(before), &fake.say(time.wrapping_sub(before))), []);
    }
    take(reader, now, &fake.say(time))
}

/// A reader that has met this board. The board's clock is `time` when the mixer's is 1,000,000.
fn met(fake: &mut Fake, time: u32) -> Reader {
    let mut reader = Reader::new();
    reader.opened(940_000, &mut |_| {});
    let news = settle(&mut reader, fake, 1_000_000, time);
    assert!(matches!(news[0], Here { again: false, at: 1_000_000, .. }), "{news:?}");
    reader
}

fn keys(news: &[News]) -> Vec<(Key, bool)> {
    news.iter()
        .filter_map(|n| match n {
            Down { key, .. } => Some((*key, true)),
            Up { key, .. } => Some((*key, false)),
            _ => None,
        })
        .collect()
}

fn moved(news: &[News]) -> Vec<(Knob, u16)> {
    news.iter().filter_map(|n| if let Moved { knob, place, .. } = n { Some((*knob, *place)) } else { None }).collect()
}

/// R3: nothing to six changes are done, each once, in their order. With both counters going round on the way.
#[test]
fn up_to_six_unseen_changes_are_all_done() {
    for unseen in 0..=6u32 {
        for total in [0, u32::MAX - 3] {
            for clock in [500, u32::MAX - 2_000] {
                let mut fake = Fake::new(clock, total);
                let mut reader = met(&mut fake, clock);
                let order = [(Tap, true), (CueA, true), (Tap, false), (CueA, false)];
                let made: Vec<_> = (0..unseen).map(|i| order[i as usize % 4]).collect();
                for (i, (key, down)) in made.iter().enumerate() {
                    fake.change(*key, *down, clock.wrapping_add(640 * i as u32));
                }
                // These never arrive.
                fake.say(clock.wrapping_add(5_000));
                fake.say(clock.wrapping_add(5_100));
                let bytes = fake.say(clock.wrapping_add(6_400));
                let news = take(&mut reader, 1_006_400, &bytes);
                assert_eq!(keys(&news), made, "{unseen} changes");
                assert_eq!(news.len(), made.len(), "{news:?}");
                for (i, one) in news.iter().enumerate() {
                    let (Down { at, .. } | Up { at, why: Why::Finger, .. }) = one else { panic!("{news:?}") };
                    assert_eq!(*at, 1_000_000 + 640 * i as u64);
                }
                let counts = reader.counts();
                assert_eq!((counts.messages_lost, counts.recovered), (2, u64::from(unseen)));
                assert_eq!(take(&mut reader, 1_006_500, &bytes), [], "the same message again");
                assert_eq!(take(&mut reader, 1_007_000, &fake.say(clock.wrapping_add(7_000))), [], "a repeat");
            }
        }
    }
}

/// R4: Cue A is held, comes up, and three taps go by. The first change is lost.
#[test]
fn seven_unseen_changes_let_go_and_start_nothing() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.change(CueA, true, 96);
    assert_eq!(keys(&take(&mut reader, 1_001_000, &fake.say(1_000))), [(CueA, true)]);
    assert_eq!(reader.held(), 1);
    fake.change(CueA, false, 2_000);
    (0..3).for_each(|i| fake.tap(Effect, 3_000 + 100 * i));
    let news = take(&mut reader, 1_005_000, &fake.say(5_000));
    assert_eq!(news, [Fault(Missed { unseen: 7 }), Up { key: CueA, at: 1_005_000, why: Why::Missed }]);
    assert_eq!((reader.held(), reader.counts().missed), (0, 1));
    fake.tap(Effect, 6_000);
    assert_eq!(keys(&take(&mut reader, 1_007_000, &fake.say(7_000))), [(Effect, true), (Effect, false)], "it goes on");
}

/// R4: everything is up before and after, and it still shows. What is down then does nothing until it came up. The knobs are
/// told all the same: a place is true whatever was missed.
#[test]
fn after_a_gap_only_the_knobs_go_on_at_once() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    (0..4).for_each(|i| fake.tap(Tap, 100 + 100 * i));
    assert_eq!(take(&mut reader, 1_001_000, &fake.say(1_000)), [Fault(Missed { unseen: 8 })]);
    (0..3).for_each(|i| fake.tap(Tap, 1_100 + 100 * i));
    fake.change(Effect, true, 1_500);
    fake.turn(Knob::SliderA, 9);
    let slider = Moved { knob: Knob::SliderA, place: 9, at: 1_002_000 };
    assert_eq!(take(&mut reader, 1_002_000, &fake.say(2_000)), [Fault(Missed { unseen: 7 }), slider]);
    fake.change(Effect, false, 2_500);
    assert_eq!(take(&mut reader, 1_003_000, &fake.say(3_000)), []);
    fake.change(Effect, true, 3_500);
    assert_eq!(keys(&take(&mut reader, 1_004_000, &fake.say(4_000))), [(Effect, true)]);
}

/// R5 and K1: the first news holds everything, from the newest message.
#[test]
fn here_says_where_everything_stands() {
    let mut fake = Fake::new(0, 0);
    fake.change(CueB, true, 0);
    let mut reader = Reader::new();
    reader.opened(0, &mut |_| {});
    assert_eq!((take(&mut reader, 10, &fake.say(0)), reader.is_here()), (vec![], false));
    fake.turn(Knob::Main, 1);
    assert_eq!(take(&mut reader, 50_010, &fake.say(50_000)), []);
    fake.turn(Knob::Main, 700);
    fake.message.choice = Choice { effect: 2, channel: 1 };
    fake.message.turns = 9;
    let news = take(&mut reader, 55_010, &fake.say(55_000));
    let mut places = START;
    places[12] = 700;
    let choice = Choice { effect: 2, channel: 1 };
    let flags = Flags(Flags::WHEEL);
    assert_eq!(news, [Here { again: false, waiting: 2, flags, places: Some(places), choice, at: 55_010 }]);
    assert!(reader.is_here() && reader.flags() == flags);
    assert_eq!(take(&mut reader, 60_010, &fake.say(60_000)), [], "nothing of it is told twice");
    fake.change(CueB, false, 65_000);
    assert_eq!(take(&mut reader, 70_010, &fake.say(70_000)), [], "Cue B was down before");
}

/// R6 and K1: whatever takes the board away. It comes back with other places, and the first news holds them.
#[test]
fn whatever_takes_the_board_away_lets_go_and_the_return_says_all() {
    for away in [Away::Unplugged, Away::Silent, Away::Restarted] {
        let mut fake = Fake::new(900_000, 0);
        let mut reader = met(&mut fake, 900_000);
        fake.change(CueA, true, 900_100);
        take(&mut reader, 1_001_000, &fake.say(901_000));
        let mut news = Vec::new();
        match away {
            Away::Unplugged => {
                reader.closed(1_050_000, &mut |n| news.push(n));
                reader.opened(1_300_000, &mut |n| news.push(n));
            }
            Away::Silent => {
                reader.quiet(1_050_000, &mut |n| news.push(n));
                assert_eq!(news, [], "49 ms are not silence");
                reader.quiet(1_110_000, &mut |n| news.push(n));
                reader.quiet(1_120_000, &mut |n| news.push(n));
            }
            Away::Restarted => {}
        }
        let mut again = Fake::new(0, 0);
        again.message.boot = 6;
        again.change(CueA, true, 0);
        again.turn(Knob::Main, 3);
        news.extend(take(&mut reader, 1_400_000, &again.say(5_000)));
        assert!(!reader.is_here() && reader.held() == 0 && reader.true_at().is_none());
        news.extend(take(&mut reader, 1_451_000, &again.say(56_000)));
        news.extend(take(&mut reader, 1_452_000, &again.say(57_000)));
        let [Up { key: CueA, why: Why::Gone, .. }, Gone(why), Here { again: true, waiting: 1, places, .. }] = news[..]
        else {
            panic!("{away:?}: {news:?}")
        };
        assert_eq!((why, places.unwrap()[12]), (away, 3));
        assert_eq!(take(&mut reader, 1_453_000, &again.say(58_000)), []);
    }
}

/// R6: the board hung right after its start, and its first message now is later on its own clock than the last one was. Only
/// the start number tells it. Cue A doesn't stay on, and what its totals say isn't compared with those from before.
#[test]
fn another_start_number_is_enough_to_know_a_new_start() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 60_000);
    fake.change(CueA, true, 60_992);
    take(&mut reader, 1_001_000, &fake.say(61_000));
    let mut again = Fake::new(0, 1);
    again.message.boot = 6;
    again.change(CueA, true, 61_500);
    let news = take(&mut reader, 1_090_000, &again.say(62_000));
    assert!(matches!(news[..], [Up { key: CueA, why: Why::Gone, .. }, Gone(Away::Restarted)]), "{news:?}");
    assert_eq!(take(&mut reader, 1_145_000, &again.say(117_000)), []);
    let news = take(&mut reader, 1_150_000, &again.say(122_000));
    assert!(matches!(news[..], [Here { again: true, waiting: 1, .. }]), "{news:?}");
}

/// R6: the board went on while nothing arrived. Even a single press shows. The knobs are where they are.
#[test]
fn what_was_pressed_during_a_silence_is_not_done_and_shows() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    reader.quiet(1_102_000, &mut |_| {});
    fake.tap(Effect, 200_000);
    fake.turn(Knob::LowB, 0);
    let news = settle(&mut reader, &mut fake, 1_300_000, 300_000);
    let [Here { again: true, places: Some(places), .. }, Fault(Missed { unseen: 2 })] = news[..] else {
        panic!("{news:?}")
    };
    assert_eq!(places[9], 0);
}

/// R7: the mixer opens the board, and then does something else for a while. Linux kept the first 63 messages.
#[test]
fn a_mixer_that_reads_late_after_opening_hears_only_the_newest() {
    for (busy, every) in [(700_000, 10_000), (5_000_000, 10_000)] {
        let mut fake = Fake::new(0, 0);
        let mut reader = Reader::new();
        reader.opened(1_000_000, &mut |_| {});
        let mut news = Vec::new();
        for i in 1..=63 {
            fake.turn(Knob::SliderA, i as u16);
            if i == 5 {
                fake.tap(Effect, i * every - 500);
            }
            news.extend(take(&mut reader, 1_000_000 + busy + u64::from(i), &fake.say(i * every)));
        }
        assert_eq!(news, [], "old messages");
        fake.turn(Knob::SliderA, 4_000);
        let mut time = busy as u32 + 1_000;
        while time < busy as u32 + 200_000 {
            news.extend(take(&mut reader, 1_000_000 + u64::from(time), &fake.say(time)));
            time += every;
        }
        let [Here { places: Some(places), .. }] = news[..] else { panic!("{news:?}") };
        assert_eq!(places[5], 4_000);
    }
}

/// R8: the mixer was busy for three seconds. An old press does nothing. An old place is still told, because the newer ones
/// come right behind it, and the last one is true.
#[test]
fn a_mixer_that_was_busy_does_no_old_press_and_ends_at_the_newest_place() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.change(CueA, true, 5_000);
    take(&mut reader, 1_005_000, &fake.say(5_000));
    let waiting: Vec<_> = (1..=5)
        .map(|i| {
            if i == 2 {
                fake.change(Effect, true, 24_000);
                fake.change(CueA, false, 24_968);
            }
            fake.turn(Knob::SliderB, 100 * i as u16);
            fake.say(5_000 + i * 10_000)
        })
        .collect();
    let mut news = Vec::new();
    waiting.iter().for_each(|m| news.extend(take(&mut reader, 4_000_000, m)));
    let places: Vec<_> = (1..=5).map(|i| (Knob::SliderB, 100 * i)).collect();
    assert_eq!(moved(&news), places);
    news.retain(|n| !matches!(n, Moved { .. }));
    assert_eq!(news, [Fault(TooLate { key: Effect }), Up { key: CueA, at: 1_024_968, why: Why::Finger }]);
}

/// R9
#[test]
fn a_list_that_does_not_fit_is_not_believed() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.change(CueA, true, 96);
    take(&mut reader, 1_001_000, &fake.say(1_000));
    fake.message.total += 1;
    fake.message.down = 0;
    let news = take(&mut reader, 1_002_000, &fake.say(2_000));
    assert_eq!(news, [Fault(Confused), Up { key: CueA, at: 1_002_000, why: Why::Missed }]);
}

/// R12: the board's clock is a bit fast, 50 millionths, for three hours. Its own clock goes round on the way.
#[test]
fn the_times_stay_right_when_the_clocks_drift_apart() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    for i in 1..200_000u64 {
        let now = 1_000_000 + i * 54_000;
        let board = |at: u64| ((at - 1_000_000) as f64 * 1.000_05) as u64 as u32;
        fake.made.clear();
        fake.change(Tap, i % 2 == 1, board(now - 3_000));
        let news = take(&mut reader, now + 300, &fake.say(board(now)));
        let [Down { at, .. } | Up { at, .. }] = news[..] else { panic!("{news:?}") };
        assert!(at.abs_diff(now - 3_000) <= 550, "{} ms after the start: {at}", i * 54);
        assert!(reader.true_at().unwrap().abs_diff(now) <= 500);
    }
}

/// K2: each knob is told when it stands somewhere else, and never twice. The totals and the last message don't matter.
#[test]
fn a_knob_is_told_once_for_each_new_place() {
    for knob in Knob::ALL {
        let mut fake = Fake::new(0, 0);
        let mut reader = met(&mut fake, 0);
        fake.turn(knob, 2_049);
        let news = take(&mut reader, 1_001_000, &fake.say(1_000));
        assert_eq!(news, [Moved { knob, place: 2_049, at: 1_001_000 }], "one step is enough");
        assert_eq!(take(&mut reader, 1_002_000, &fake.say(2_000)), []);
        // Ten messages are lost on the way. The next one holds the place all the same.
        (0..10).for_each(|i| {
            fake.turn(knob, 3_000 + i);
            fake.say(3_000);
        });
        assert_eq!(moved(&take(&mut reader, 1_004_000, &fake.say(4_000))), [(knob, 3_009)]);
    }
}

/// K2: what was pressed is told before where the knobs stand: it was made before the message, and they are true with it.
#[test]
fn a_press_comes_before_the_knobs_of_its_message() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.change(Effect, true, 960);
    fake.turn(Knob::Amount, 0);
    fake.message.turns = 1;
    let news = take(&mut reader, 1_001_600, &fake.say(1_600));
    let at = 1_001_600;
    let amount = Moved { knob: Knob::Amount, place: 0, at };
    assert_eq!(news, [Down { key: Effect, at: 1_000_960 }, Turned { clicks: 1, at }, amount]);
}

/// K3: without the converter no place is believed. When it is back, every knob is told, also one that stands where it stood.
/// The mixer may have stopped a control on its way to that place, and now it can go on.
#[test]
fn a_converter_that_is_lost_shows_once_and_no_place_is_believed() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.converter(false);
    fake.tap(Tap, 500);
    let news = take(&mut reader, 1_001_000, &fake.say(1_000));
    assert_eq!(keys(&news), [(Tap, true), (Tap, false)], "the buttons go on");
    assert_eq!(news[2..], [Fault(NoKnobs)]);
    assert_eq!(take(&mut reader, 1_002_000, &fake.say(2_000)), [], "once is enough");
    fake.message.places = START;
    fake.converter(true);
    fake.turn(Knob::MidB, 5);
    let place = |knob| if knob == Knob::MidB { 5 } else { 2_048 };
    assert_eq!(
        take(&mut reader, 1_003_000, &fake.say(3_000)),
        Knob::ALL.map(|knob| Moved { knob, place: place(knob), at: 1_003_000 })
    );
    assert_eq!(take(&mut reader, 1_003_500, &fake.say(3_500)), [], "and once is enough");
    fake.converter(false);
    assert_eq!(take(&mut reader, 1_004_000, &fake.say(4_000)), [Fault(NoKnobs)], "a second time");
}

/// K3: the board is there, and its converter isn't. The knobs are all told when it answers, also those that stand where
/// they stood before the board was gone.
#[test]
fn a_board_that_comes_without_its_converter_tells_every_knob_later() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    reader.closed(1_001_000, &mut |_| {});
    reader.opened(1_002_000, &mut |_| {});
    fake.converter(false);
    let news = settle(&mut reader, &mut fake, 1_100_000, 100_000);
    assert!(matches!(news[..], [Here { again: true, places: None, .. }, Fault(NoKnobs)]), "{news:?}");
    assert_eq!(take(&mut reader, 1_101_000, &fake.say(101_000)), []);
    fake.message.places = START;
    fake.converter(true);
    let news = take(&mut reader, 1_102_000, &fake.say(102_000));
    assert_eq!(moved(&news), Knob::ALL.map(|knob| (knob, 2_048)));
}

/// K4: the total goes round without a jump, and what was turned in a gap is not lost.
#[test]
fn clicks_of_time_are_differences() {
    let mut fake = Fake::new(0, 0);
    fake.message.turns = u16::MAX;
    let mut reader = met(&mut fake, 0);
    fake.message.turns = 2;
    assert_eq!(take(&mut reader, 1_001_000, &fake.say(1_000)), [Turned { clicks: 3, at: 1_001_000 }]);
    assert_eq!(take(&mut reader, 1_002_000, &fake.say(2_000)), []);
    fake.message.turns = u16::MAX;
    assert_eq!(take(&mut reader, 1_003_000, &fake.say(3_000)), [Turned { clicks: -3, at: 1_003_000 }]);
}

/// K4: what was turned while the board was out of reach is not done: the first news starts at the total of today.
#[test]
fn clicks_from_a_silence_are_not_done() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    reader.quiet(1_102_000, &mut |_| {});
    fake.message.turns = 4;
    let news = settle(&mut reader, &mut fake, 1_300_000, 300_000);
    assert!(matches!(news[..], [Here { again: true, .. }]), "{news:?}");
}

/// K5: a switch that is between two places isn't known for a moment. Each one is on its own.
#[test]
fn a_switch_is_told_when_it_is_known_and_stands_somewhere_else() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    let mut at = |ms: u32, effect: u8, channel: u8| {
        fake.message.choice = Choice { effect, channel };
        take(&mut reader, 1_000_000 + 1_000 * u64::from(ms), &fake.say(1_000 * ms))
    };
    let told = |ms: u64, effect, channel| [Chosen { choice: Choice { effect, channel }, at: 1_000_000 + 1_000 * ms }];
    assert_eq!(at(1, 0, 3), []);
    assert_eq!(at(2, 1, 3), [], "it went back");
    assert_eq!(at(3, 0, 0), []);
    assert_eq!(at(4, 2, 0), told(4, 2, 3), "the other one keeps its place");
    assert_eq!(at(5, 2, 0), []);
    assert_eq!(at(6, 2, 1), told(6, 2, 1));
}

/// K5: a board that doesn't know its switches at first tells them as soon as it does, also when they stand where they stood.
#[test]
fn a_switch_that_is_not_known_at_first_is_told_later() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    reader.closed(1_001_000, &mut |_| {});
    reader.opened(1_002_000, &mut |_| {});
    fake.message.choice = Choice { effect: 0, channel: 3 };
    let news = settle(&mut reader, &mut fake, 1_100_000, 100_000);
    assert!(matches!(news[..], [Here { choice: Choice { effect: 0, channel: 3 }, .. }]), "{news:?}");
    fake.message.choice.effect = 1;
    let choice = Choice { effect: 1, channel: 3 };
    assert_eq!(take(&mut reader, 1_101_000, &fake.say(101_000)), [Chosen { choice, at: 1_101_000 }]);
}

/// The mixer stood still for three seconds, and 63 old messages come first. It may believe the knobs only after a message
/// that was made after it woke up. Before that, [`Reader::true_at`] lies before that moment.
#[test]
fn a_mixer_that_stood_still_knows_when_a_message_is_new() {
    // A board that is quiet, and one whose slider moves.
    for every in [10_000, 1_000] {
        for ran_before in [0, 30_000_000] {
            let mut fake = Fake::new(0, 0);
            let mut reader = met(&mut fake, 0);
            let mut time = 0;
            while time < ran_before + 5_000 {
                time += every;
                take(&mut reader, 1_000_000 + u64::from(time) + u64::from(time / every % 5) * 100, &fake.say(time));
            }
            let slept = 1_000_000 + u64::from(time);
            let woke = slept + 3_000_000;
            for i in 1..=63 {
                fake.turn(Knob::Main, i as u16);
                let made = slept + u64::from(i * every);
                assert_eq!(moved(&take(&mut reader, woke + u64::from(i), &fake.say(time + i * every))).len(), 1);
                let said = reader.true_at().unwrap();
                assert!(said.abs_diff(made) <= 1_000, "made at {made}, said {said}");
                assert!(said < woke, "message {i} is old, and says {said}, after {woke}");
            }
            // The one that waited in the board, from when Linux was full.
            take(&mut reader, woke + 64, &fake.say(time + 64 * every));
            assert!(reader.true_at().unwrap() < woke);
            reader.quiet(woke + 65, &mut |n| panic!("{n:?}"));
            assert!(reader.true_at().unwrap() < woke, "time alone makes no message newer");
            let made = woke + 2_000;
            take(&mut reader, made + 100, &fake.say(time + 3_002_000));
            let said = reader.true_at().unwrap();
            assert!(said > woke && said <= made + 100, "made at {made}, said {said}");
        }
    }
}

#[test]
fn the_time_of_the_last_message_is_only_known_while_the_board_is_there() {
    let mut fake = Fake::new(0, 0);
    let mut reader = Reader::new();
    assert_eq!(reader.true_at(), None);
    reader.opened(940_000, &mut |_| {});
    take(&mut reader, 945_000, &fake.say(0));
    assert_eq!(reader.true_at(), None);
    let mut reader = met(&mut fake, 60_000);
    assert_eq!(reader.true_at(), Some(1_000_000));
    // This one waited for 4 ms.
    take(&mut reader, 1_009_000, &fake.say(65_000));
    assert_eq!(reader.true_at(), Some(1_005_000));
    reader.closed(1_010_000, &mut |_| {});
    assert_eq!(reader.true_at(), None);
}

/// Later boards may have a button or a place of a switch that this mixer doesn't know.
#[test]
fn an_unknown_button_is_no_fault() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.message.total = 2;
    fake.made = vec![(12, true, 100), (12, false, 200)];
    assert_eq!(take(&mut reader, 1_001_000, &fake.say(1_000)), []);
    assert_eq!(reader.counts().changes, 2);
}

#[test]
fn a_request_its_reply_and_lights_that_do_not_follow() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.message.reply = reader.ask(1_000_000);
    take(&mut reader, 1_002_000, &fake.say(2_000));
    assert_eq!(reader.round_trip(), Some(2_000));
    fake.message.flags.0 |= Flags::ALONE;
    assert_eq!(take(&mut reader, 1_003_000, &fake.say(3_000)), [Fault(NoLights)]);
    assert_eq!(take(&mut reader, 1_004_000, &fake.say(4_000)), []);
}

/// The player's board on the mixer's cable.
#[test]
fn the_wrong_board_says_so_once_and_is_soon_gone() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.change(CueA, true, 96);
    take(&mut reader, 1_001_000, &fake.say(1_000));
    let mut bytes = fake.say(2_000);
    bytes[0] = board_message::VERSION;
    assert_eq!(take(&mut reader, 1_002_000, &bytes), [Fault(Unreadable(board_message::Unreadable::Version(1)))]);
    assert_eq!(take(&mut reader, 1_090_000, &bytes), []);
    let mut news = Vec::new();
    reader.quiet(1_102_000, &mut |n| news.push(n));
    assert!(matches!(news[..], [Up { key: CueA, why: Why::Gone, .. }, Gone(Away::Silent)]), "{news:?}");
}

/// R6: the board's clock goes round after 71.6 minutes. When the mixer stood still for about that long, a new message looks like
/// one from long ago, and a press in it as if it were too late.
#[test]
fn after_a_stop_as_long_as_the_clock_of_the_board_it_is_met_anew() {
    const MINUTE: u64 = 60_000_000;
    for minutes in [30, 36, 40, 70, 71, 72, 73, 80, 100, 107, 110, 143, 150, 1_000] {
        for waited in [0, 1, 63] {
            let mut fake = Fake::new(500, 0);
            let mut reader = met(&mut fake, 500);
            let stop = minutes * MINUTE;
            let board = |after: u64| (500 + after) as u32;
            // Linux has kept the oldest messages. They are read when the mixer goes on.
            for i in 1..=waited {
                take(&mut reader, 1_000_000 + stop, &fake.say(board(i * 10_000)));
            }
            // Somebody pressed a button while nobody read.
            fake.tap(CueA, board(stop / 2));
            let mut news = Vec::new();
            for i in 0..=8 {
                news.extend(take(&mut reader, 1_000_000 + stop + i * 10_000, &fake.say(board(stop + i * 10_000))));
            }
            let now = 1_000_000 + stop + 80_000;
            // Shorter ones go on as if nothing was. After a longer one the board is there again.
            let again = news.iter().any(|n| matches!(n, Here { again: true, .. }));
            assert_eq!(again, minutes > 35, "{minutes} minutes, {waited} messages waited: {news:?}");
            assert!(
                news.iter().any(|n| matches!(n, Fault(_))) && keys(&news).is_empty(),
                "it is too old and shows: {news:?}"
            );
            fake.change(CueA, true, board(stop + 80_000 + 5_008));
            let news = take(&mut reader, now + 10_000, &fake.say(board(stop + 90_000)));
            assert_eq!(news, [Down { key: CueA, at: now + 5_008 }], "{minutes} minutes, {waited} messages waited");
        }
    }
}
