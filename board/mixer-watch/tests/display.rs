//! The small display, as a picture made from the bytes that go to it.
#[path = "bench/screen.rs"]
mod screen;

use board_message::mixer::{Choice, Orders};
use board_mixer_watch::*;
use screen::Screen;

const START: u32 = u32::MAX - 50_000;

fn orders(effect: u8, channel: u8, beat: u8, tempo: u16, time: u16) -> Orders {
    Orders { choice: Choice { effect, channel }, beat, tempo, time, ..Orders::default() }
}

/// Takes bytes until there is nothing more to say. Gives their number.
fn finish(display: &mut Display, screen: &mut Screen, now: u32, told: Option<&Orders>) -> usize {
    let mut count = 0;
    while let Some(byte) = display.next(now, told) {
        screen.take(byte);
        count += 1;
        assert!(count < 5_000, "it never ends");
    }
    count
}

fn shown(told: Option<&Orders>) -> Screen {
    let (mut display, mut screen) = (Display::default(), Screen::new());
    assert_eq!(display.next(START, told), None, "it waits until the display is awake");
    assert_eq!(display.next(START.wrapping_add(99_000), told), None);
    finish(&mut display, &mut screen, START.wrapping_add(100_000), told);
    assert!(screen.on);
    screen
}

#[test]
fn it_shows_the_effect_the_channel_the_beat_the_tempo_and_the_time() {
    let screen = shown(Some(&orders(1, 1, 4, 1280, 234)));
    let place = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/display.txt");
    if std::env::var("WRITE_DISPLAY").is_ok() {
        std::fs::write(&place, screen.picture()).unwrap();
    }
    println!("{}", screen.picture());
    assert!(screen.picture() == std::fs::read_to_string(place).unwrap(), "not the picture in display.txt");
}

/// The widest text of each line must fit, with a dark column between its parts.
#[test]
fn nothing_runs_into_its_neighbour() {
    let widest = shown(Some(&orders(2, 3, 2, 3_000, 4_000)));
    println!("{}", widest.picture());
    let empty_columns = |strips: std::ops::Range<usize>| {
        (0..WIDTH).filter(|x| widest.dots[strips.clone()].iter().all(|strip| strip[*x] == 0)).collect::<Vec<_>>()
    };
    // The gaps between letters are 2 wide. Between the parts there must be at least 4.
    for strips in [0..2, 6..8] {
        let empty = empty_columns(strips.clone());
        assert!(empty.windows(4).any(|four| four[3] - four[0] == 3 && four[0] > 20), "strips {strips:?}");
    }
    let beats = empty_columns(3..5);
    assert!(beats.contains(&37) && beats.contains(&90), "the field in the middle stands alone");
    for choice in 0..=15 {
        shown(Some(&orders(choice, choice, choice, u16::MAX, u16::MAX)));
    }
    let silent = shown(None).picture();
    assert!(silent.contains('#') && silent != shown(Some(&orders(0, 0, 0, 0, 0))).picture());
    assert!(!shown(Some(&orders(0, 0, 0, 0, 0))).picture().contains('#'), "what isn't known isn't shown");
}

#[test]
fn it_speaks_only_when_something_changed_and_ends_with_the_newest() {
    let (mut display, mut screen) = (Display::default(), Screen::new());
    let (old, new) = (orders(1, 1, 4, 1280, 234), orders(1, 2, 5, 1280, 352));
    display.next(0, Some(&old));
    finish(&mut display, &mut screen, 100_000, Some(&old));
    assert_eq!(finish(&mut display, &mut screen, 200_000, Some(&old)), 0);
    // It changes in the middle of a picture. No message is cut, and at the end all of the new one is there.
    for _ in 0..300 {
        screen.take(display.next(300_000, Some(&new)).unwrap());
    }
    let count = finish(&mut display, &mut screen, 300_000, Some(&old));
    assert!(count > 1_000);
    assert_eq!(screen.picture(), shown(Some(&old)).picture());
    // A whole picture: 8 strips of 128, and 3 words before each.
    let count = finish(&mut display, &mut screen, 400_000, Some(&new));
    assert_eq!(count, 8 * (128 + 3));
    assert_eq!(screen.picture(), shown(Some(&new)).picture());
    // Levels and lights are no reason to draw.
    let louder = Orders { held: 9, on: 1, request: 77, ..new };
    assert_eq!(finish(&mut display, &mut screen, 500_000, Some(&louder)), 0);
}

#[test]
fn a_picture_that_stays_gets_dark_and_a_new_one_is_bright() {
    let (mut display, mut screen) = (Display::default(), Screen::new());
    let told = orders(1, 1, 4, 1280, 234);
    display.next(0, Some(&told));
    finish(&mut display, &mut screen, 100_000, Some(&told));
    let bright = screen.contrast;
    finish(&mut display, &mut screen, TIRED, Some(&told));
    assert_eq!(screen.contrast, bright);
    finish(&mut display, &mut screen, TIRED + 100_000, Some(&told));
    assert!(screen.contrast < bright / 2);
    // The clock goes round after 71 minutes, and it stays dark.
    finish(&mut display, &mut screen, 200_000, Some(&told));
    assert!(screen.contrast < bright / 2);
    finish(&mut display, &mut screen, 300_000, None);
    assert_eq!(screen.contrast, bright);
}

/// It can't say that something is wrong, so it gets everything again each second.
#[test]
fn a_display_that_lost_its_power_shows_the_picture_again_within_a_second() {
    let (mut display, mut screen) = (Display::default(), Screen::new());
    let told = orders(2, 3, 0, 1280, 1_800);
    display.next(0, Some(&told));
    finish(&mut display, &mut screen, 100_000, Some(&told));
    assert_eq!(screen.offs, 1, "off only at the very beginning");
    // It goes away in the middle of a picture. When it is back, it is off, with anything in its memory.
    let mut now = 100_000 + AGAIN;
    (0..500).for_each(|_| screen.take(display.next(now, Some(&told)).unwrap()));
    while !display.next(now, Some(&told)).unwrap().last {}
    let mut empty = Screen::new();
    finish(&mut display, &mut empty, now, Some(&told));
    assert!(!empty.on && empty.picture() != shown(Some(&told)).picture());
    now += AGAIN - 1;
    assert_eq!(finish(&mut display, &mut empty, now, Some(&told)), 0);
    now += 1;
    let count = finish(&mut display, &mut empty, now, Some(&told));
    assert_eq!(count, 18 + 2 + 8 * (128 + 3), "the words of the beginning, the brightness and the picture");
    assert!(empty.on);
    assert_eq!(empty.offs, 0, "a display that is fine must not flicker");
    assert_eq!(empty.picture(), shown(Some(&told)).picture());
}

/// Saying everything again is no reason to be bright again, and a hand that turns a knob all the time is no reason to wait.
#[test]
fn the_repetition_keeps_the_picture_dark_and_never_starves() {
    let (mut display, mut screen) = (Display::default(), Screen::new());
    let told = orders(1, 1, 4, 1280, 234);
    display.next(0, Some(&told));
    let mut now = 100_000;
    while now < TIRED + 3 * AGAIN {
        finish(&mut display, &mut screen, now, Some(&told));
        now += AGAIN / 4;
    }
    let dark = screen.contrast;
    assert!(dark < 0x40);
    screen.contrast = 0x7f;
    finish(&mut display, &mut screen, now + AGAIN, Some(&told));
    assert_eq!(screen.contrast, dark);
    assert_eq!(screen.offs, 1);
    // A new picture every 5 ms, one byte every 10 µs: a picture never gets finished.
    let mut empty = Screen::new();
    now += AGAIN;
    for step in 0..2 * AGAIN / 10 {
        let turned = orders(1, 1, 4, 1280, 200 + (step / 500) as u16);
        if let Some(byte) = display.next(now + 10 * step, Some(&turned)) {
            empty.take(byte);
        }
    }
    assert!(empty.on);
}
