//! One switch, one knob, one slider and one wheel, with pretended metal.
use board_message::Button;
use board_watch::pins::{KEYS, PINS, Use, gp};
use board_watch::*;

/// Moves a contact at these moments (microseconds, always to the other state), and gives what the board tells: down or up,
/// when it began, and when that was told.
fn told(moves: &[u32], start: u32, until: u32) -> (Vec<(bool, u32, u32)>, u32) {
    told_by(KEY, moves, start, until)
}

fn told_by(trembles: u32, moves: &[u32], start: u32, until: u32) -> (Vec<(bool, u32, u32)>, u32) {
    let mut contact = Contact::new(trembles, start, false);
    let (mut out, mut ignored) = (Vec::new(), 0);
    for now in (0..until).step_by(LOOK as usize) {
        let down = moves.iter().filter(|m| **m <= now).count() % 2 == 1;
        match contact.look(start.wrapping_add(now), down) {
            Look::Nothing => {}
            Look::Changed(at) => out.push((contact.is_down(), at.wrapping_sub(start), now)),
            Look::Ignored => ignored += 1,
        }
    }
    (out, ignored)
}

#[test]
fn a_clean_tap_of_any_length_is_one_press_and_one_release() {
    for start in [0, u32::MAX - 21_000] {
        for held in [300, 400, 1_000, 2_000, 3_000, 5_000, 9_900, 10_000, 10_100, 14_000, 80_000] {
            let (told, ignored) = told(&[20_000, 20_000 + held], start, 200_000);
            assert_eq!(told.len(), 2, "held for {held}: {told:?}");
            assert_eq!((told[0], ignored), ((true, 20_000, 20_200), 0));
            assert_eq!((told[1].0, told[1].1), (false, 20_000 + held));
            // The press was told after 0.2 ms, and then comes the pause.
            let sure = if held < KEY + REST + 200 { KEY } else { SURE };
            assert_eq!(told[1].2 - told[1].1, sure, "{told:?}");
        }
    }
}

#[test]
fn a_contact_that_trembles_is_still_one_press_with_the_time_of_its_first_touch() {
    // Short touches for 4 ms, then it holds. The release trembles too.
    let press = [20_000, 20_150, 20_900, 21_050, 22_000, 22_200, 23_100, 23_300, 24_000];
    let release = [90_000, 90_300, 90_500, 92_000, 93_100];
    let moves = [&press[..], &release[..]].concat();
    let (told, _) = told(&moves, 0, 200_000);
    assert_eq!(told.iter().map(|t| (t.0, t.1)).collect::<Vec<_>>(), [(true, 20_000), (false, 90_000)]);
}

/// The fastest that is seen as two presses: each part lasts 5 ms. Two taps by hand are far slower.
#[test]
fn a_quick_release_and_a_quick_second_press_are_not_lost_in_the_pause() {
    let (told, ignored) = told(&[20_000, 25_100, 30_200, 35_300], 0, 100_000);
    let expected = [(true, 20_000), (false, 25_100), (true, 30_200), (false, 35_300)];
    assert_eq!(told.iter().map(|t| (t.0, t.1)).collect::<Vec<_>>(), expected);
    assert_eq!(ignored, 0);
}

#[test]
fn a_spark_or_a_loose_moment_is_no_press_but_it_is_counted() {
    let (told, ignored) = told(&[20_000, 20_200, 60_000, 60_100], 0, 100_000);
    assert_eq!((told.len(), ignored), (0, 2));
}

/// A contact that is worn or let go slowly, or a table that shakes. The pause goes on as long as it trembles.
#[test]
fn long_trembling_is_one_press_too() {
    let mut roll = 1u32;
    let mut dice = |low: u32, high: u32| {
        roll = roll.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        low + (roll >> 8) % (high - low + 1)
    };
    for tremble in [2_000, 9_900, 11_000, 20_000, 40_000] {
        for _ in 0..500 {
            let mut moves = Vec::new();
            for at in [20_000, 120_000] {
                let (mut t, mut count) = (at, 0);
                while t < at + tremble {
                    moves.push(t);
                    count += 1;
                    t += dice(40, 900);
                }
                if count % 2 == 0 {
                    moves.push(at + tremble);
                }
            }
            let (told, _) = told(&moves, 0, 220_000);
            assert_eq!(told.iter().map(|t| t.0).collect::<Vec<_>>(), [true, false], "{tremble}: {moves:?}");
        }
    }
}

/// The makers say how long a contact can tremble. One single movement of it can last nearly that long.
#[test]
fn one_long_opening_while_it_trembles_is_no_second_press() {
    for (trembles, longest) in [(KEY, 4_900), (KNOB, 9_900)] {
        for open in (100..=longest).step_by(100) {
            let press = told_by(trembles, &[20_000, 20_300, 20_300 + open, 100_000], 0, 200_000).0;
            assert_eq!(press.iter().map(|t| t.0).collect::<Vec<_>>(), [true, false], "{open}: {press:?}");
            // A release is told after 3 ms, and then the contact closes once more.
            let release = told_by(trembles, &[20_000, 100_000, 103_200, 103_200 + open], 0, 200_000).0;
            assert_eq!(release.iter().map(|t| t.0).collect::<Vec<_>>(), [true, false], "{open}: {release:?}");
        }
    }
}

#[test]
fn a_held_button_whose_contact_opens_for_a_moment_stays_down() {
    for moment in [100, 300, 1_000, 2_900] {
        // Once right after the press, and once much later.
        let (told, ignored) = told(&[20_000, 31_000, 31_000 + moment, 100_000, 100_000 + moment, 200_000], 0, 300_000);
        assert_eq!(told.iter().map(|t| (t.0, t.1)).collect::<Vec<_>>(), [(true, 20_000), (false, 200_000)], "{moment}");
        assert_eq!(ignored, 2, "both are counted: they came after the normal trembling");
    }
}

#[test]
fn normal_trembling_is_not_counted_as_a_fault() {
    let (told, ignored) = told(&[20_000, 20_300, 20_600, 21_000, 21_400, 90_000, 90_300, 90_500], 0, 200_000);
    assert_eq!((told.len(), ignored), (2, 0));
}

/// The board starts while Play is being let go. At that moment the contact is open, and it closes once more.
#[test]
fn a_board_that_starts_in_the_middle_of_a_movement_makes_up_no_press() {
    for closes in [200, 1_000, 4_900] {
        let mut contact = Contact::new(KEY, 5_000, false);
        for now in (5_000..100_000).step_by(LOOK as usize) {
            let look = contact.look(now, (5_300..5_300 + closes).contains(&now));
            assert!(!matches!(look, Look::Changed(_)), "{closes}: {look:?} at {now}");
        }
    }
}

/// Clicks of a knob that moves through its four states, `quarter` looks for each.
fn turn(knob: &mut Knob, forward: bool, quarter: u32, tremble: bool) -> Vec<Click> {
    let mut out = Vec::new();
    let states = [(true, false), (true, true), (false, true), (false, false)];
    let mut before = (false, false);
    for (a, b) in states {
        let now = if forward { (a, b) } else { (b, a) };
        for i in 0..quarter {
            let (a, b) = if tremble && i < quarter / 2 && i % 4 < 2 { before } else { now };
            out.push(knob.look(a, b));
        }
        before = now;
    }
    out.retain(|c| *c != Click::Still);
    out
}

#[test]
fn a_knob_gives_one_click_for_each_step() {
    for quarter in [3, 5, 25, 100] {
        for tremble in [false, true] {
            if tremble && quarter < 25 {
                continue;
            }
            let mut knob = Knob::new(false, false);
            for _ in 0..24 {
                assert_eq!(turn(&mut knob, true, quarter, tremble), [Click::Forward], "{quarter} {tremble}");
            }
            for _ in 0..24 {
                assert_eq!(turn(&mut knob, false, quarter, tremble), [Click::Back], "{quarter} {tremble}");
            }
        }
    }
}

#[test]
fn a_knob_that_goes_half_a_step_and_back_gives_nothing() {
    let mut knob = Knob::new(false, false);
    // B may be anywhere at rest, so it moves alone too.
    for (a, b) in [(false, true), (false, false), (true, false), (true, true), (true, false), (false, false)] {
        for _ in 0..10 {
            assert_eq!(knob.look(a, b), Click::Still);
        }
    }
}

#[test]
fn both_contacts_at_once_are_counted_and_not_guessed() {
    let mut knob = Knob::new(false, false);
    let all: Vec<_> = [(true, true), (true, true), (false, false), (false, false)].map(|(a, b)| knob.look(a, b)).into();
    assert_eq!(all, [Click::Still, Click::BadStep, Click::Still, Click::BadStep]);
}

#[test]
fn the_slider_says_the_middle_of_its_last_64_measurements() {
    let mut slider = Slider::new(4095);
    assert_eq!(slider.place(), 65_520);
    (0..64).for_each(|i| slider.look(if i % 2 == 0 { 99 } else { 101 }));
    assert_eq!(slider.place(), 1_600);
    (0..64).for_each(|_| slider.look(60_000));
    assert_eq!(slider.place(), 65_520, "more than the chip can measure counts as its most");
}

/// Looks at the same angle until the average has arrived.
fn stand(angle: &mut Angle, at: i64) {
    (0..8).for_each(|_| angle.look(Some(at.rem_euclid(16_384) as u16)));
}

#[test]
fn the_wheel_counts_on_when_the_angle_goes_round() {
    let mut angle = Angle::default();
    let mut turned = 0i64;
    stand(&mut angle, 16_380);
    for step in [10, 700, -1_000, 8_191, -8_191, -3, 0, 5_000, 5_000, 5_000] {
        turned += i64::from(step);
        stand(&mut angle, 16_380 + turned);
        assert_eq!(i64::from(angle.total() as i32), turned);
    }
}

/// Five turns a second, in both directions, with a sensor that trembles.
#[test]
fn a_fast_wheel_is_never_more_than_half_a_millisecond_behind() {
    for speed in [82, -82] {
        let mut angle = Angle::default();
        for i in 0..100_000i64 {
            let place = i * speed / 10;
            angle.look(Some((place + i * 7 % 9 - 4).rem_euclid(16_384) as u16));
            let behind = (place - i64::from(angle.total() as i32)) * speed.signum();
            assert!(i < 8 || (20..=41).contains(&behind), "{behind} steps behind after {i} looks");
        }
    }
}

#[test]
fn a_wheel_that_was_lost_comes_back_without_a_jump() {
    let mut angle = Angle::default();
    assert!(!angle.is_there());
    stand(&mut angle, 100);
    (0..49).for_each(|_| angle.look(None));
    assert!(angle.is_there(), "a few damaged answers are no loss");
    stand(&mut angle, 110);
    (0..50).for_each(|_| angle.look(None));
    assert!(!angle.is_there());
    angle.look(Some(9_000));
    assert_eq!((angle.is_there(), angle.total()), (true, 10));
}

/// A pretended AS5048A, from its datasheet: it answers the question before, and after an error it complains in each answer
/// until somebody has read its errors.
struct Chip {
    next: u16,
    error: bool,
    angle: u16,
}

impl Chip {
    fn talk(&mut self, question: u16) -> u16 {
        let out = self.next | if self.error { 0x4000 } else { 0 };
        self.next = match question {
            0xffff => self.angle,
            0x4001 => u16::from(core::mem::take(&mut self.error)),
            _ => {
                self.error = true;
                0
            }
        };
        if out.count_ones() % 2 == 1 { out | 0x8000 } else { out }
    }
}

#[test]
fn the_sensor_answers_again_after_an_error() {
    let mut chip = Chip { next: 0, error: false, angle: 5_000 };
    let mut sensor = Sensor::default();
    let mut ask = |chip: &mut Chip, damage: u16| {
        let question = sensor.question() ^ damage;
        sensor.answer(chip.talk(question))
    };
    assert_eq!(ask(&mut chip, 0), None, "its first answer belongs to no question");
    assert_eq!(ask(&mut chip, 0), Some(5_000));
    // One bit gets lost on the way.
    ask(&mut chip, 0x0100);
    let after: Vec<_> = (0..10).map(|_| ask(&mut chip, 0)).collect();
    assert!(after[..5].iter().all(|a| [None, Some(5_000)].contains(a)), "{after:?}");
    assert!(after[5..].iter().all(|a| *a == Some(5_000)), "{after:?}");
}

#[test]
fn damaged_answers_are_no_angle() {
    for word in [0xffff, 0x0001, 0x7fff] {
        let mut sensor = Sensor::default();
        assert!((0..20).all(|_| sensor.answer(word).is_none()), "{word:x}");
    }
    let mut sensor = Sensor::default();
    sensor.answer(0);
    assert_eq!((sensor.answer(0x3fff), sensor.answer(0x8001)), (Some(0x3fff), Some(1)));
}

/// The official drawing: https://datasheets.raspberrypi.com/pico/Pico-2-Pinout.pdf
#[test]
fn the_pin_table_fits_the_pico() {
    let legs = [
        (0, 1),
        (1, 2),
        (2, 4),
        (3, 5),
        (4, 6),
        (5, 7),
        (6, 9),
        (7, 10),
        (8, 11),
        (9, 12),
        (10, 14),
        (11, 15),
        (12, 16),
        (13, 17),
        (14, 19),
        (15, 20),
        (16, 21),
        (17, 22),
        (18, 24),
        (19, 25),
        (20, 26),
        (21, 27),
        (22, 29),
        (26, 31),
        (27, 32),
        (28, 34),
    ];
    assert_eq!(PINS.map(|p| (p.gp, p.leg)), legs);
    for (i, a) in PINS.iter().enumerate() {
        assert!(a.is == Use::Free || PINS[..i].iter().all(|b| b.is != a.is), "{:?} twice", a.is);
        assert_eq!(a.is == Use::Free, a.to.is_empty() || a.to.starts_with("Kept"), "{a:?}");
        if let Use::Tempo(track) = a.is {
            assert_eq!(a.gp, 25 + track, "only these two reach the converter as inputs 0 and 1");
        }
    }
    assert!(KEYS.iter().all(|key| PINS[..].iter().any(|p| p.gp == gp(Use::Key(*key)))));
    assert_eq!(KEYS.len() + 1, Button::ALL.len(), "every button has a pin, and the hand has its own");
}
