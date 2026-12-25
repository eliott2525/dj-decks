//! The whole board without its chip: when it speaks, what it says, and its lights.
use board_message::{Button, Buttons, Flags, Message, Orders};
use board_watch::pins::{Use, gp};
use board_watch::*;

/// A board with nothing pressed, at a moment on its clock.
struct Bench {
    board: Board,
    now: u32,
    looks: Looks,
}

impl Bench {
    fn new(now: u32, pressed: &[Button]) -> Bench {
        let mut looks = Looks { pins: !(1 << gp(Use::Hand)), tempo: [2_048; 2], angle: None };
        for button in pressed {
            looks.pins &= !(1 << gp(Use::Key(*button)));
        }
        Bench { board: Board::new(7, Flags::default()), now, looks }
    }

    fn press(&mut self, button: Button, down: bool) {
        let bit = 1 << gp(Use::Key(button));
        self.looks.pins = if down { self.looks.pins & !bit } else { self.looks.pins | bit };
    }

    /// Looks for this long, and gives all messages with their moment.
    fn run(&mut self, micros: u32) -> Vec<(u32, Message)> {
        let mut out = Vec::new();
        for _ in 0..micros / LOOK {
            self.now = self.now.wrapping_add(LOOK);
            self.board.look(self.now, &self.looks);
            if let Some(message) = self.board.draft() {
                self.board.sent(&message);
                out.push((self.now, message));
            }
        }
        out
    }

    fn orders(&mut self, orders: Orders) {
        self.board.orders(self.now, &orders.write()).unwrap();
    }
}

#[test]
fn it_is_silent_until_it_knows_what_is_down_and_then_speaks_every_10_ms() {
    for start in [0, u32::MAX - 30_000] {
        let mut bench = Bench::new(start, &[Button::Cue]);
        let said = bench.run(100_000);
        let first = said[0].0.wrapping_sub(start);
        assert!((SETTLE..=SETTLE + 2 * LOOK).contains(&first), "{first}");
        assert!(said.windows(2).all(|two| two[1].0.wrapping_sub(two[0].0) == HEARTBEAT));
        // Held since before the start: it is down, and it is no change.
        let message = said[0].1;
        assert_eq!((message.down, message.total, message.last), (Buttons(1 << Button::Cue.number()), 0, [None; 8]));
        assert!(said.iter().enumerate().all(|(i, (_, m))| usize::from(m.number) == i));
    }
}

#[test]
fn a_press_is_told_at_once_with_its_own_time() {
    let mut bench = Bench::new(0, &[]);
    bench.run(23_000);
    bench.press(Button::Play, true);
    let (at, message) = bench.run(5_000)[0];
    assert!(at <= 23_000 + 4 * LOOK, "{at}");
    let change = message.last[0].unwrap();
    assert_eq!((change.number, change.down), (Button::Play.number(), true));
    assert_eq!(message.time - change.age.unwrap(), 23_000 + LOOK);
}

/// Cue touches first, but trembles for longer than Play, so the board is sure of Play first.
#[test]
fn two_buttons_are_listed_in_the_order_of_their_first_touch() {
    let mut bench = Bench::new(0, &[]);
    bench.run(20_000);
    let mut said = Vec::new();
    for (cue, play) in [(true, false), (false, true), (true, true), (true, true), (true, true), (true, true)] {
        bench.press(Button::Cue, cue);
        bench.press(Button::Play, play);
        // The cable is slow: nothing goes out in between.
        bench.now += LOOK;
        bench.board.look(bench.now, &bench.looks);
    }
    said.extend(bench.board.draft());
    let list: Vec<_> = said[0].last.iter().flatten().map(|c| c.number).collect();
    assert_eq!(list, [Button::Play.number(), Button::Cue.number()], "the newest first");
}

#[test]
fn a_change_from_long_ago_has_no_age() {
    let mut bench = Bench::new(0, &[]);
    bench.run(20_000);
    bench.press(Button::Play, true);
    bench.run(16_000_000);
    assert!(bench.run(20_000)[0].1.last[0].unwrap().age.is_some());
    bench.run(1_000_000);
    let message = bench.run(20_000)[0].1;
    assert_eq!(message.last[0].unwrap().age, None);
    assert_eq!(message.write()[33..36], [0xff; 3]);
}

#[test]
fn the_lights_follow_the_player_and_all_blink_when_it_is_silent() {
    let (play, cue) = (1u16 << Button::Play.number(), 1u16 << Button::Cue.number());
    let mut bench = Bench::new(0, &[]);
    bench.run(20_000);
    bench.orders(Orders { request: 5, on: play | cue, blink: cue, touch_off: false });
    let mut seen = Vec::new();
    let mut answered = None;
    for _ in 0..10 {
        let said = bench.run(100_000);
        answered = answered.or(said.iter().find(|(_, m)| m.reply == 5).map(|(at, _)| *at));
        assert!(said.iter().all(|(_, m)| !m.flags.has(Flags::ALONE)));
        seen.push(bench.board.lights());
        bench.orders(Orders { request: 6, on: play | cue, blink: cue, touch_off: false });
    }
    assert!(answered.unwrap() <= 20_000 + 2 * LOOK, "a request is answered at once");
    assert!(seen.iter().all(|lights| lights & play != 0), "Play stays on");
    assert!(seen.iter().any(|lights| lights & cue != 0) && seen.iter().any(|lights| lights & cue == 0), "Cue blinks");

    // The player's program stops.
    assert!(bench.run(NO_ORDERS - 10_000).iter().all(|(_, m)| !m.flags.has(Flags::ALONE)));
    let said = bench.run(20_000);
    assert!(said.last().unwrap().1.flags.has(Flags::ALONE));
    let seen: Vec<u16> = (0..10).map(|_| (bench.run(100_000), bench.board.lights()).1).collect();
    assert!(seen.contains(&u16::MAX) && seen.contains(&0) && seen.iter().all(|s| [0, u16::MAX].contains(s)));
    // And comes back.
    bench.orders(Orders { request: 7, on: play, blink: 0, touch_off: false });
    assert_eq!(bench.board.lights(), play);
    assert!(!bench.run(1_000)[0].1.flags.has(Flags::ALONE));
}

#[test]
fn orders_of_another_version_change_nothing() {
    let mut bench = Bench::new(0, &[]);
    bench.orders(Orders { request: 1, on: 1, blink: 0, touch_off: false });
    let mut other = Orders { request: 2, on: 3, blink: 3, touch_off: false }.write();
    other[0] = 2;
    assert!(bench.board.orders(0, &other).is_err() && bench.board.orders(0, &other[..5]).is_err());
    assert_eq!(bench.board.lights(), 1);
}

#[test]
fn a_hand_needs_a_wheel_and_is_let_go_when_the_wheel_is_lost() {
    let mut bench = Bench::new(0, &[]);
    bench.looks.pins |= 1 << gp(Use::Hand);
    assert!(bench.run(50_000).iter().all(|(_, m)| !m.down.has(Button::Hand) && !m.flags.has(Flags::WHEEL)));

    bench.looks.angle = Some(100);
    let said = bench.run(50_000);
    let last = said.last().unwrap().1;
    assert!(last.down.has(Button::Hand) && last.flags.has(Flags::WHEEL));
    assert!(said.len() >= 45, "every millisecond while a hand is on it");

    bench.looks.angle = None;
    let last = bench.run(50_000).last().unwrap().1;
    assert!(!last.down.has(Button::Hand) && !last.flags.has(Flags::WHEEL));
    assert_eq!((last.total, last.last[0].unwrap().down), (2, false));
}

/// The touch chip lets go of its line for a moment, 400 times a second, and now and then a look falls into that moment.
#[test]
fn a_touch_chip_that_takes_a_breath_is_no_hand_that_lets_go() {
    for every in [2, 3, 25, 160] {
        for first in 0..every.min(20) {
            let mut bench = Bench::new(0, &[]);
            bench.looks.angle = Some(100);
            let hand = 1 << gp(Use::Hand);
            let mut last = None;
            for i in 0..5_000 {
                // A hand from 100 to 300 ms.
                let there = (1_000..3_000).contains(&i) && i % every != first;
                bench.looks.pins = if there { bench.looks.pins | hand } else { bench.looks.pins & !hand };
                last = bench.run(LOOK).pop().or(last);
            }
            let last = last.unwrap().1;
            assert_eq!((last.total, last.ignored, last.down), (2, 0, Buttons::NONE), "a breath in each {every} looks");
        }
    }
}

#[test]
fn the_player_can_let_the_touch_chip_learn_again() {
    let mut bench = Bench::new(0, &[]);
    bench.looks.pins |= 1 << gp(Use::Hand);
    bench.looks.angle = Some(100);
    bench.run(50_000);
    assert!(bench.board.touch_power());
    bench.orders(Orders { touch_off: true, ..Orders::default() });
    let last = bench.run(20_000).last().unwrap().1;
    assert!(!bench.board.touch_power() && !last.down.has(Button::Hand), "without power, it feels no hand");
    bench.run(NO_ORDERS);
    assert!(bench.board.touch_power(), "a player that stopped can't keep it off");
}

#[test]
fn a_wheel_that_only_trembles_is_no_reason_to_speak() {
    let mut bench = Bench::new(0, &[]);
    let mut count = 0;
    for i in 0..5_000u16 {
        bench.looks.angle = Some(8_000 + i * 7 % 5);
        count += bench.run(LOOK).len();
    }
    assert!((45..=52).contains(&count), "{count} messages in half a second");
    for i in 0..5_000u16 {
        bench.looks.angle = Some(8_000 + i);
        count += bench.run(LOOK).len();
    }
    assert!(count >= 500, "one each millisecond while it turns: {count}");
}
