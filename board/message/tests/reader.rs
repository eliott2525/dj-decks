//! The rules for reading, with messages made by hand. `R1` and so on are the rules in `../../SPEC.md`.
use board_message::{Button::*, Fault::*, News::*, *};

/// Writes messages as a board would, with every number under control.
struct Fake {
    message: Message,
    made: Vec<(u8, bool, u32)>,
}

impl Fake {
    fn new(time: u32, total: u32) -> Fake {
        let message = Message {
            flags: Flags(0),
            boot: 5,
            number: 0,
            reply: 0,
            time,
            total,
            down: Buttons::NONE,
            tempo: [30_000; 2],
            browse: 0,
            ignored: 0,
            bad_steps: 0,
            wheel: 0,
            last: [None; KEPT],
        };
        Fake { message, made: Vec::new() }
    }

    /// The button moves at this moment of the board's clock.
    fn change(&mut self, button: Button, down: bool, at: u32) {
        self.message.total = self.message.total.wrapping_add(1);
        self.message.down.put(button.number(), down);
        self.made.push((button.number(), down, at));
    }

    fn tap(&mut self, button: Button, at: u32) {
        self.change(button, true, at);
        self.change(button, false, at + 10);
    }

    fn say(&mut self, time: u32) -> [u8; SIZE] {
        self.say_with(time, u32::MAX)
    }

    /// Changes that are older than `oldest` have no age, as on the real board.
    fn say_with(&mut self, time: u32, oldest: u32) -> [u8; SIZE] {
        self.message.time = time;
        self.message.number = self.message.number.wrapping_add(1);
        self.message.last = [None; KEPT];
        for (place, (number, down, at)) in self.message.last.iter_mut().zip(self.made.iter().rev()) {
            let age = time.wrapping_sub(*at);
            *place = Some(Change { number: *number, down: *down, age: (age <= oldest).then_some(age) });
        }
        self.message.write()
    }
}

fn take(reader: &mut Reader, now: u64, bytes: &[u8]) -> Vec<News> {
    let mut all = Vec::new();
    reader.take(now, bytes, &mut |n| all.push(n));
    all
}

/// Two messages, 50 ms apart, and one more. Only that one is news. The board's clock is `time` when the player's is `now`.
fn settle(reader: &mut Reader, fake: &mut Fake, now: u64, time: u32) -> Vec<News> {
    for before in [55_000, 5_000] {
        assert_eq!(take(reader, now - u64::from(before), &fake.say(time.wrapping_sub(before))), []);
    }
    take(reader, now, &fake.say(time))
}

/// A reader that has met this board. The board's clock is `time` when the player's is 1,000,000.
fn met(fake: &mut Fake, time: u32) -> Reader {
    let mut reader = Reader::new();
    reader.opened(940_000, &mut |_| {});
    let news = settle(&mut reader, fake, 1_000_000, time);
    assert!(matches!(news[..], [Here { again: false, .. }, Tempo { place: 30_000, .. }]), "{news:?}");
    reader
}

fn buttons(news: &[News]) -> Vec<(Button, bool)> {
    news.iter()
        .filter_map(|n| match n {
            Down { button, .. } => Some((*button, true)),
            Up { button, .. } => Some((*button, false)),
            _ => None,
        })
        .collect()
}

/// R3: nothing to eight changes are done, each once, in their order. With both counters going round on the way.
#[test]
fn up_to_eight_unseen_changes_are_all_done() {
    for unseen in 0..=8u32 {
        for total in [0, u32::MAX - 3] {
            for clock in [500, u32::MAX - 2_000] {
                let mut fake = Fake::new(clock, total);
                let mut reader = met(&mut fake, clock);
                let order = [(Play, true), (Cue, true), (Play, false), (Cue, false)];
                let made: Vec<_> = (0..unseen).map(|i| order[i as usize % 4]).collect();
                for (i, (button, down)) in made.iter().enumerate() {
                    fake.change(*button, *down, clock.wrapping_add(500 * i as u32));
                }
                // These never arrive.
                fake.say(clock.wrapping_add(4_500));
                fake.say(clock.wrapping_add(4_600));
                let bytes = fake.say(clock.wrapping_add(5_000));
                let news = take(&mut reader, 1_005_000, &bytes);
                assert_eq!(buttons(&news), made, "{unseen} changes");
                let times: Vec<u64> = news
                    .iter()
                    .filter_map(|n| match n {
                        Down { at, .. } | Up { at, .. } => Some(*at),
                        _ => None,
                    })
                    .collect();
                assert_eq!(times, (0..u64::from(unseen)).map(|i| 1_000_000 + 500 * i).collect::<Vec<_>>());
                assert_eq!(reader.counts().messages_lost, 2);
                assert_eq!(take(&mut reader, 1_005_100, &bytes), [], "the same message again");
                assert_eq!(take(&mut reader, 1_006_000, &fake.say(clock.wrapping_add(6_000))), [], "a repeat");
            }
        }
    }
}

/// R4: Cue is held, comes up, and four taps on Play go by. The first change is lost.
#[test]
fn nine_unseen_changes_let_cue_go_and_start_nothing() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.change(Cue, true, 100);
    assert_eq!(buttons(&take(&mut reader, 1_001_000, &fake.say(1_000))), [(Cue, true)]);
    fake.change(Cue, false, 2_000);
    (0..4).for_each(|i| fake.tap(Play, 3_000 + 100 * i));
    let news = take(&mut reader, 1_005_000, &fake.say(5_000));
    assert_eq!(news, [Fault(Missed { unseen: 9 }), Up { button: Cue, at: 1_005_000, why: Why::Missed }]);
    assert!(reader.held().is_empty());
    fake.tap(Play, 6_000);
    assert_eq!(buttons(&take(&mut reader, 1_007_000, &fake.say(7_000))), [(Play, true), (Play, false)], "it goes on");
}

/// R4: everything is up before and after, and it still shows.
#[test]
fn ten_unseen_changes_show_although_nothing_seems_to_have_moved() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    (0..5).for_each(|i| fake.tap(Play, 100 + 100 * i));
    assert_eq!(take(&mut reader, 1_001_000, &fake.say(1_000)), [Fault(Missed { unseen: 10 })]);
    assert_eq!(reader.counts().missed, 1);
}

/// R4: a button that is down after the gap does nothing, and its release is no news either.
#[test]
fn a_press_in_a_gap_counts_only_after_the_finger_let_go() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    (0..4).for_each(|i| fake.tap(LoopIn, 100 + 100 * i));
    fake.change(Play, true, 600);
    assert_eq!(take(&mut reader, 1_001_000, &fake.say(1_000)), [Fault(Missed { unseen: 9 })]);
    fake.change(Play, false, 1_500);
    assert_eq!(take(&mut reader, 1_002_000, &fake.say(2_000)), []);
    fake.change(Play, true, 2_500);
    assert_eq!(buttons(&take(&mut reader, 1_003_000, &fake.say(3_000))), [(Play, true)]);
}

/// R5: a button that is held when the board starts.
#[test]
fn what_was_down_before_does_nothing_until_it_came_up() {
    let mut fake = Fake::new(0, 0);
    fake.change(Cue, true, 0);
    let mut reader = Reader::new();
    reader.opened(0, &mut |_| {});
    let news = settle(&mut reader, &mut fake, 55_010, 55_000);
    let waiting = Buttons(1 << Cue.number());
    assert_eq!(news[0], Here { again: false, waiting, flags: Flags(0) });
    assert!(reader.is_here());
    assert_eq!(buttons(&news), []);
    fake.change(Cue, false, 60_000);
    assert_eq!(take(&mut reader, 70_010, &fake.say(70_000)), []);
    fake.change(Cue, true, 80_000);
    assert_eq!(buttons(&take(&mut reader, 90_010, &fake.say(90_000))), [(Cue, true)]);
}

/// R6: the cable, silence, and a board that starts again.
#[test]
fn whatever_takes_the_board_away_lets_go_of_what_was_held() {
    for away in [Away::Unplugged, Away::Silent, Away::Restarted] {
        for same_boot_number in [false, true] {
            let mut fake = Fake::new(900_000, 0);
            let mut reader = met(&mut fake, 900_000);
            fake.change(Cue, true, 900_100);
            fake.change(Hand, true, 900_200);
            take(&mut reader, 1_001_000, &fake.say(901_000));
            let mut news = Vec::new();
            let mut again = Fake::new(0, 0);
            again.message.boot = if same_boot_number { 5 } else { 6 };
            again.change(Cue, true, 0);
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
            news.extend(take(&mut reader, 1_400_000, &again.say(5_000)));
            assert!(!reader.is_here() && reader.held().is_empty());
            news.extend(take(&mut reader, 1_451_000, &again.say(56_000)));
            assert!(!reader.is_here() && reader.held().is_empty());
            news.extend(take(&mut reader, 1_452_000, &again.say(57_000)));
            assert_eq!(buttons(&news), [(Cue, false), (Hand, false)], "{away:?}");
            assert_eq!(news[2], Gone(away));
            assert!(matches!(news[3], Here { again: true, waiting: Buttons(2), .. }));
            assert_eq!(news.len(), 4, "{news:?}");
            assert_eq!(reader.counts().gone, 1);
        }
    }
}

/// R6: the board went on while nothing arrived. Its presses are too old, and even a single one shows.
#[test]
fn what_happened_during_a_silence_is_not_done_and_shows() {
    for (changes, cable) in [0, 1, 2, 8, 9].into_iter().flat_map(|c| [(c, false), (c, true)]) {
        let mut fake = Fake::new(0, 0);
        let mut reader = met(&mut fake, 0);
        fake.change(Cue, true, 100);
        take(&mut reader, 1_001_000, &fake.say(1_000));
        if cable {
            // A new plug at the player's end only: the board kept its power.
            reader.closed(1_102_000, &mut |_| {});
            reader.opened(1_202_000, &mut |_| {});
        } else {
            reader.quiet(1_102_000, &mut |_| {});
        }
        let order = [(Cue, false), (Play, true), (Play, false)];
        for i in 0..changes {
            let (button, down) = if i == 0 { order[0] } else { order[1 + (i + 1) % 2] };
            fake.change(button, down, 200_000 + 1_000 * i as u32);
        }
        let news = settle(&mut reader, &mut fake, 1_300_000, 300_000);
        assert_eq!(buttons(&news), [], "{changes}");
        assert!(matches!(news[0], Here { again: true, .. }));
        let shown = news.contains(&Fault(Missed { unseen: changes as u32 }));
        assert_eq!((shown, news.len()), (changes > 0, 1 + usize::from(changes > 0)), "{news:?}");
        assert_eq!(reader.counts().missed, u64::from(changes > 0));
    }
}

/// R7: a message has waited in the board for ten seconds, because nobody listened. What happened since is over.
#[test]
fn a_message_from_before_the_player_listened_brings_no_old_presses() {
    let mut fake = Fake::new(1_000_000, 0);
    let mut reader = Reader::new();
    reader.opened(5_000_000, &mut |_| {});
    let old = fake.say(1_000_000);
    assert_eq!(take(&mut reader, 5_000_500, &old), []);
    fake.tap(Play, 4_000_000);
    fake.message.browse = 7;
    fake.message.wheel = 900;
    fake.message.tempo = [40_000; 2];
    fake.change(Cue, true, 9_000_000);
    let news = settle(&mut reader, &mut fake, 5_051_500, 11_050_000);
    assert_eq!(news.len(), 2, "{news:?}");
    assert!(matches!(news[0], Here { again: false, waiting: Buttons(2), .. }));
    assert!(matches!(news[1], Tempo { place: 40_000, .. }), "the slider rules when the player has just started");
}

/// R7: the player opens the board, and then does something else for as long as `busy`. Linux kept the first 63 messages.
#[test]
fn a_player_that_reads_late_after_opening_does_nothing_old() {
    for (busy, every) in [(90_000, 1_000), (700_000, 10_000), (5_000_000, 10_000)] {
        for first_is_read in [false, true] {
            let mut fake = Fake::new(0, 0);
            let mut reader = Reader::new();
            reader.opened(1_000_000, &mut |_| {});
            let mut news = Vec::new();
            if first_is_read {
                news.extend(take(&mut reader, 1_000_000, &fake.say(0)));
            }
            // Cue goes down in time to be in the list, and comes up when Linux had no more room. Play is tapped.
            for i in 1..=63 {
                if i == 5 {
                    fake.tap(Play, i * every - 500);
                    fake.change(Cue, true, i * every - 400);
                }
                news.extend(take(&mut reader, 1_000_000 + busy + u64::from(i), &fake.say(i * every)));
            }
            fake.change(Cue, false, 63 * every + 500);
            let mut time = busy as u32 + 1_000;
            while time < busy as u32 + 200_000 {
                news.extend(take(&mut reader, 1_000_000 + u64::from(time), &fake.say(time)));
                time += every;
            }
            assert_eq!(buttons(&news), [], "{busy} {first_is_read}");
            // When the first message was new, the player knows the board's clock before it was busy. Then the board is there
            // earlier, Cue waits for the finger, and what was pressed meanwhile shows.
            let shows = if first_is_read { 1 } else { 0 };
            let faults = news.iter().filter(|n| matches!(n, Fault(Missed { .. } | TooLate { .. }))).count();
            assert_eq!(faults, shows, "{busy} {first_is_read}: {news:?}");
            assert_eq!(news.iter().filter(|n| matches!(n, Here { .. })).count(), 1);
            fake.change(Cue, true, time - 200);
            let at = 1_000_000 + u64::from(time) - 200;
            assert_eq!(take(&mut reader, at + 200, &fake.say(time)), [Down { button: Cue, at }], "and now it works");
        }
    }
}

/// R6: a board that is there, and never says a word.
#[test]
fn a_board_that_never_speaks_shows_once() {
    let mut reader = Reader::new();
    let mut news = Vec::new();
    reader.opened(0, &mut |n| news.push(n));
    for now in (0..1_000_000).step_by(20_000) {
        reader.quiet(now, &mut |n| news.push(n));
    }
    assert_eq!(news, [Gone(Away::Silent)]);
    reader.closed(1_000_000, &mut |n| news.push(n));
    assert_eq!(news[1..], [Gone(Away::Unplugged)]);
}

/// R8: the player was busy for longer than a second, and then reads what the kernel kept.
#[test]
fn an_old_press_does_nothing_and_shows() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    for i in 1..=30 {
        take(&mut reader, 1_000_000 + 10_000 * i, &fake.say(10_000 * i as u32));
    }
    fake.change(Cue, true, 305_000);
    take(&mut reader, 1_310_000, &fake.say(310_000));
    fake.change(Play, true, 315_000);
    fake.change(Cue, false, 316_000);
    let late = fake.say(320_000);
    // Everything after it is read three seconds later.
    let news = take(&mut reader, 4_320_000, &late);
    assert_eq!(news, [Fault(TooLate { button: Play }), Up { button: Cue, at: 1_316_000, why: Why::Finger }]);
    fake.change(Play, false, 400_000);
    assert_eq!(take(&mut reader, 4_320_010, &fake.say(410_000)), []);
}

/// R8: one second is the limit.
#[test]
fn a_press_is_done_for_one_second() {
    for (ago, done) in [(999_000, true), (1_001_000, false)] {
        let mut fake = Fake::new(0, 0);
        let mut reader = met(&mut fake, 0);
        fake.change(Play, true, 5_000);
        let news = take(&mut reader, 1_005_000 + ago, &fake.say(5_000 + ago as u32));
        let expected = if done { Down { button: Play, at: 1_005_000 } } else { Fault(TooLate { button: Play }) };
        assert_eq!(news, [expected]);
    }
}

/// R8: nobody knows when it was. A press does nothing. A release always counts.
#[test]
fn a_change_without_an_age() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.change(Cue, true, 100);
    take(&mut reader, 1_001_000, &fake.say(1_000));
    fake.change(Cue, false, 0);
    fake.change(Play, true, 0);
    fake.say(20_000_000);
    fake.message.last[0] = Some(Change { number: Play.number(), down: true, age: None });
    fake.message.last[1] = Some(Change { number: Cue.number(), down: false, age: None });
    let news = take(&mut reader, 21_000_000, &fake.message.write());
    let up = Up { button: Cue, at: 21_000_000, why: Why::Finger };
    assert_eq!(news, [up, Fault(TooLate { button: Play })]);
}

/// R9: a list that can't be true is a fault in a program. What is down still counts.
#[test]
fn a_list_that_does_not_fit_is_not_believed() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.change(Cue, true, 100);
    take(&mut reader, 1_001_000, &fake.say(1_000));
    fake.message.total += 1;
    fake.message.down = Buttons::NONE;
    let news = take(&mut reader, 1_002_000, &fake.say(2_000));
    assert_eq!(news, [Fault(Confused), Up { button: Cue, at: 1_002_000, why: Why::Missed }]);
    // The count goes back, which it never does.
    fake.message.total -= 2;
    assert_eq!(take(&mut reader, 1_003_000, &fake.say(3_000)), [Fault(Confused)]);
    // A press in the list of a button that is up starts nothing.
    fake.change(Play, true, 3_500);
    fake.message.down = Buttons::NONE;
    assert_eq!(take(&mut reader, 1_004_000, &fake.say(4_000)), [Fault(Confused)]);
}

/// A later board may have a button that this player doesn't know.
#[test]
fn an_unknown_button_is_no_fault() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.message.total = 2;
    fake.made = vec![(20, true, 100), (20, false, 200)];
    assert_eq!(take(&mut reader, 1_001_000, &fake.say(1_000)), []);
    assert_eq!(reader.counts().changes, 2);
}

/// R10
#[test]
fn after_a_break_the_tempo_stays_until_the_slider_moves_by_a_millimetre() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    let mut at = |reader: &mut Reader, ms: u64, tempo: [u16; 2]| {
        fake.message.tempo = tempo;
        take(reader, 1_000_000 + ms * 1000, &fake.say(ms as u32 * 1000))
    };
    assert_eq!(at(&mut reader, 1, [30_015; 2]), [], "less than a step");
    assert!(matches!(at(&mut reader, 2, [30_016; 2])[..], [Tempo { place: 30_016, .. }]));
    reader.closed(1_003_000, &mut |_| {});
    reader.opened(1_004_000, &mut |_| {});
    assert_eq!(at(&mut reader, 5, [44_000; 2]), []);
    assert_eq!(at(&mut reader, 55, [44_500; 2]), []);
    let back = at(&mut reader, 56, [45_000, 20_000]);
    assert!(matches!(back[..], [Here { again: true, .. }, Fault(TempoTracks { .. })]), "{back:?}");
    assert_eq!(at(&mut reader, 57, [45_000; 2]), [], "this is the place it has to leave");
    assert_eq!(at(&mut reader, 58, [45_655; 2]), []);
    assert!(matches!(at(&mut reader, 59, [45_656; 2])[..], [Tempo { place: 45_656, .. }]));
    assert!(matches!(at(&mut reader, 60, [45_600; 2])[..], [Tempo { place: 45_600, .. }]), "now it rules again");
}

/// R11
#[test]
fn two_tracks_that_differ_leave_the_tempo_alone() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.message.tempo = [30_000, 32_000];
    assert_eq!(take(&mut reader, 1_001_000, &fake.say(1_000)), [Fault(TempoTracks { apart: 2_000 })]);
    assert_eq!(take(&mut reader, 1_002_000, &fake.say(2_000)), [], "once is enough");
    fake.message.tempo = [31_000; 2];
    assert!(matches!(take(&mut reader, 1_003_000, &fake.say(3_000))[..], [Tempo { place: 31_000, .. }]));
}

/// The totals of the knob and the wheel go round without a jump.
#[test]
fn turns_are_differences() {
    let mut fake = Fake::new(0, 0);
    fake.message.browse = u16::MAX;
    fake.message.wheel = u32::MAX - 1;
    let mut reader = met(&mut fake, 0);
    (fake.message.browse, fake.message.wheel) = (1, 3);
    let news = take(&mut reader, 1_001_000, &fake.say(1_000));
    let at = 1_001_000;
    assert_eq!(news, [Browse { clicks: 2, at }, Wheel { steps: 5, place: 5, at }]);
    (fake.message.browse, fake.message.wheel) = (0, 0);
    let news = take(&mut reader, 1_002_000, &fake.say(2_000));
    let at = 1_002_000;
    assert_eq!(news, [Browse { clicks: -1, at }, Wheel { steps: -3, place: 2, at }]);
}

#[test]
fn a_hand_from_before_does_not_move_the_track() {
    let mut fake = Fake::new(0, 0);
    fake.change(Hand, true, 0);
    let mut reader = met(&mut fake, 1_000);
    fake.message.wheel = 50;
    assert_eq!(take(&mut reader, 1_001_000, &fake.say(2_000)), []);
    fake.change(Hand, false, 2_500);
    fake.message.wheel = 60;
    assert!(matches!(take(&mut reader, 1_002_000, &fake.say(3_000))[..], [Wheel { steps: 10, .. }]));
}

/// R12: messages wait for different times. The one that waited least says how the clocks lie.
#[test]
fn the_time_of_a_press_comes_from_the_message_that_waited_least() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    let mut last = 0;
    for i in 1..400u32 {
        let time = i * 5_000;
        let waited = u64::from(i * 7919 % 13) * 700;
        fake.change(Play, i % 2 == 1, time - 2_000);
        let news = take(&mut reader, 1_000_000 + u64::from(time) + waited, &fake.say(time));
        let [Down { at, .. } | Up { at, .. }] = news[..] else { panic!("{news:?}") };
        assert_eq!(at, 1_000_000 + u64::from(time) - 2_000);
        assert!(at > last);
        last = at;
    }
}

/// R12: the board's clock is a bit fast, 50 millionths, for three hours. Its own clock goes round on the way.
#[test]
fn the_times_stay_right_when_the_clocks_drift_apart() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    let mut told = 0;
    for i in 1..200_000u64 {
        let now = 1_000_000 + i * 54_000;
        let board = |at: u64| ((at - 1_000_000) as f64 * 1.000_05) as u64 as u32;
        fake.message.last = [None; KEPT];
        fake.made.clear();
        fake.change(Play, i % 2 == 1, board(now - 3_000));
        let news = take(&mut reader, now + 300, &fake.say(board(now)));
        let [Down { at, .. } | Up { at, .. }] = news[..] else { panic!("{news:?}") };
        assert!(at.abs_diff(now - 3_000) <= 500, "{} ms after the start: {at}", i * 54);
        told += 1;
    }
    assert_eq!(told, 199_999);
}

#[test]
fn a_request_and_its_reply() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    let one = reader.ask(1_000_000);
    assert!(one != 0 && reader.ask(1_050_000) == one, "one at a time");
    assert!(reader.ask(1_100_001) != one, "given up");
    let two = reader.ask(1_100_002);
    fake.message.reply = one;
    take(&mut reader, 1_101_000, &fake.say(101_000));
    assert_eq!(reader.round_trip(), None, "a reply that was given up");
    fake.message.reply = two;
    take(&mut reader, 1_102_001, &fake.say(102_000));
    take(&mut reader, 1_103_001, &fake.say(103_000));
    assert_eq!(reader.round_trip(), Some(2_000));
}

#[test]
fn a_board_with_another_version_says_so_once_and_is_soon_gone() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.change(Cue, true, 100);
    take(&mut reader, 1_001_000, &fake.say(1_000));
    let mut bytes = fake.say(2_000);
    bytes[0] = 9;
    assert_eq!(take(&mut reader, 1_002_000, &bytes), [Fault(Unreadable(board_message::Unreadable::Version(9)))]);
    assert_eq!(take(&mut reader, 1_102_000, &bytes), []);
    let mut news = Vec::new();
    reader.quiet(1_102_000, &mut |n| news.push(n));
    assert_eq!(buttons(&news), [(Cue, false)]);
}

/// R7: the player reads all that is waiting, but only now and then, or it is held up again and again. The board is there soon.
#[test]
fn the_board_is_there_soon_however_seldom_the_player_reads() {
    for every in [1_000, 10_000] {
        for period in [1_000u64, 10_000, 20_000, 22_000, 40_000, 60_000, 90_000] {
            for held_up in [0, 25_000, 60_000] {
                let mut fake = Fake::new(0, 0);
                let mut reader = Reader::new();
                reader.opened(1_000_000, &mut |_| {});
                let (mut now, mut time, mut round) = (1_000_000, 0, 0);
                while !reader.is_here() {
                    round += 1;
                    now += period + if round % 3 == 0 { held_up } else { 0 };
                    while 1_000_000 + u64::from(time) <= now {
                        let news = take(&mut reader, now, &fake.say(time));
                        assert_eq!(buttons(&news), []);
                        time += every;
                    }
                    let took = now - 1_000_000;
                    assert!(
                        took <= 400_000,
                        "a message each {every}, read each {period}, held up for {held_up}: {took}"
                    );
                }
            }
        }
    }
}

/// R7: a press while the player finds out what is true is not done, and shows. A finger that only lets go has lost nothing.
#[test]
fn a_press_in_the_first_moment_shows() {
    let first = |change: fn(&mut Fake)| {
        let mut fake = Fake::new(0, 0);
        fake.change(Cue, true, 0);
        let mut reader = Reader::new();
        reader.opened(1_000_000, &mut |_| {});
        assert_eq!(take(&mut reader, 1_010_000, &fake.say(10_000)), []);
        change(&mut fake);
        assert_eq!(take(&mut reader, 1_060_000, &fake.say(60_000)), []);
        take(&mut reader, 1_070_000, &fake.say(70_000))
    };
    let news = first(|fake| fake.tap(Play, 30_000));
    assert!(matches!(news[..], [Here { .. }, Fault(Missed { unseen: 2 }), Tempo { .. }]), "{news:?}");
    let news = first(|fake| fake.change(Cue, false, 30_000));
    assert!(matches!(news[..], [Here { waiting: Buttons(0), .. }, Tempo { .. }]), "{news:?}");
}

/// R8: the player stood still for 20 seconds. Cue came up in the first, and Play went down in the twelfth. The release is so
/// old that it gets the time of now, and a press can't be told before it. It is too late all the same.
#[test]
fn an_old_press_behind_a_release_without_a_time_is_too_late() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    fake.change(Cue, true, 10_000);
    assert_eq!(buttons(&take(&mut reader, 1_010_500, &fake.say(10_500))), [(Cue, true)]);
    fake.change(Cue, false, 1_000_000);
    fake.change(Play, true, 12_000_000);
    let news = take(&mut reader, 21_000_000, &fake.say_with(20_000_000, 16_700_000));
    assert!(matches!(news[..], [Up { button: Cue, at: 21_000_000, .. }, Fault(TooLate { button: Play })]), "{news:?}");
    assert_eq!(reader.held(), Buttons::NONE);
}

/// R12: the player is busy for 3 seconds, reads ten of the messages that wait, and is busy again. Those ten don't tell how
/// the clocks lie, so a press between them and now is as old as it is.
#[test]
fn a_player_that_is_busy_twice_still_knows_how_old_a_press_is() {
    let mut fake = Fake::new(0, 0);
    let mut reader = met(&mut fake, 0);
    let waiting: Vec<_> = (1..=63).map(|i| fake.say(i * 10_000)).collect();
    for message in &waiting[..10] {
        assert_eq!(take(&mut reader, 4_000_000, message), []);
    }
    fake.change(Play, true, 3_025_000);
    let mut news = Vec::new();
    for message in &waiting[10..] {
        news.extend(take(&mut reader, 6_500_000, message));
    }
    for i in 0..10 {
        news.extend(take(&mut reader, 6_500_000, &fake.say(3_030_000 + i * 10_000)));
    }
    assert_eq!(news, [Fault(TooLate { button: Play })]);
}

/// R7: the first message has waited for 1.7 seconds. Then the player is busy, and what it reads next waited even longer. The
/// first one tells nothing about the clocks, although nothing better came for a second.
#[test]
fn an_old_first_message_is_not_taken_for_a_new_one() {
    for busy in (100_000..3_000_000).step_by(35_000) {
        let mut fake = Fake::new(0, 0);
        let mut reader = Reader::new();
        reader.opened(2_700_000, &mut |_| {});
        assert_eq!(take(&mut reader, 2_700_000, &fake.say(1_000_000)), []);
        let (now, mut time, mut news) = (2_700_000 + busy, 2_700_000 - 1_000_000 + 10_000, Vec::new());
        for i in 0..63 {
            if u64::from(time) + 1_000_000 > now {
                break;
            }
            if i % 5 == 0 {
                fake.tap(Play, time - 1_000);
            }
            news.extend(take(&mut reader, now + i, &fake.say(time)));
            time += 10_000;
        }
        assert!(news.is_empty() && !reader.is_here(), "busy for {busy}: {news:?}");
    }
}

/// R6: the board's clock goes round after 71.6 minutes. When the player stood still for about that long, a new message looks like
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
            // Linux has kept the oldest messages. They are read when the player goes on.
            for i in 1..=waited {
                take(&mut reader, 1_000_000 + stop, &fake.say(board(i * 10_000)));
            }
            // Somebody pressed a button while nobody read.
            fake.tap(Play, board(stop / 2));
            let mut news = Vec::new();
            for i in 0..=8 {
                news.extend(take(&mut reader, 1_000_000 + stop + i * 10_000, &fake.say(board(stop + i * 10_000))));
            }
            let now = 1_000_000 + stop + 80_000;
            // Shorter ones go on as if nothing was. After a longer one the board is there again.
            let again = news.iter().any(|n| matches!(n, Here { again: true, .. }));
            assert_eq!(again, minutes > 35, "{minutes} minutes, {waited} messages waited: {news:?}");
            assert!(
                news.iter().any(|n| matches!(n, Fault(_))) && buttons(&news).is_empty(),
                "it is too old and shows: {news:?}"
            );
            fake.change(Play, true, board(stop + 80_000 + 5_000));
            let news = take(&mut reader, now + 10_000, &fake.say(board(stop + 90_000)));
            assert_eq!(news, [Down { button: Play, at: now + 5_000 }], "{minutes} minutes, {waited} messages waited");
        }
    }
}
