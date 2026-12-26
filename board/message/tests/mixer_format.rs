//! Each byte of the mixer's messages has its place. The places are written down here a second time.
use board_message::mixer::*;
use board_message::{Flags, SIZE, Unreadable};

fn message() -> Message {
    let mut last = [None; KEPT];
    last[0] = Some(Change { number: 3, down: true, age: Some(320) });
    last[1] = Some(Change { number: 15, down: false, age: None });
    last[5] = Some(Change { number: 0, down: true, age: Some(AGE_MAX) });
    let mut places = [0; KNOBS];
    (places[0], places[1], places[15]) = (0x123, 0xabc, PLACES);
    Message {
        flags: Flags(Flags::WHEEL | Flags::ALONE),
        boot: 0x0102,
        number: 0x0304,
        reply: 0x0506,
        time: 0x0708_090a,
        total: 0x0b0c_0d0e,
        down: 0x0f10,
        turns: 0x1112,
        places,
        ignored: 0x13,
        choice: Choice { effect: 2, channel: 3 },
        last,
    }
}

#[test]
fn every_byte_has_its_place() {
    let bytes = message().write();
    assert_eq!(bytes[..20], [0x81, 10, 2, 1, 4, 3, 6, 5, 10, 9, 8, 7, 14, 13, 12, 11, 16, 15, 18, 17]);
    // 0x123 and 0xabc in three bytes, then nothing, and the last place at its end.
    assert_eq!(bytes[20..23], [0x23, 0xc1, 0xab]);
    assert_eq!(bytes[23..41], [0; 18]);
    assert_eq!(bytes[41..44], [0x00, 0xf0, 0xff]);
    assert_eq!(bytes[44..46], [0x13, 0x32]);
    // Number 3, down, 10 steps of 32 µs. Then number 15, up, without an age. Then three times nothing.
    assert_eq!(bytes[46..49], [0x53, 0x01, 0x00]);
    assert_eq!(bytes[49..52], [0xcf, 0xff, 0xff]);
    assert_eq!(bytes[52..61], [0xff; 9]);
    assert_eq!(bytes[61..64], [0xb0, 0xff, 0xff]);
    assert_eq!(Message::read(&bytes), Ok(message()));
}

#[test]
fn a_number_outside_its_range_spills_into_nothing_else() {
    let mut odd = message();
    odd.places = [u16::MAX; KNOBS];
    odd.last = [Some(Change { number: 255, down: true, age: Some(u32::MAX) }); KEPT];
    let read = Message::read(&odd.write()).unwrap();
    assert_eq!(read.places, [PLACES; KNOBS]);
    assert_eq!(read.last, [Some(Change { number: 15, down: true, age: None }); KEPT]);
    assert_eq!((read.boot, read.ignored, read.choice), (odd.boot, odd.ignored, odd.choice));
}

#[test]
fn no_change_is_mistaken_for_nothing() {
    for number in 0..16 {
        for down in [false, true] {
            for age in [None, Some(0), Some(32), Some(AGE_MAX)] {
                let mut m = message();
                m.last = [Some(Change { number, down, age }); KEPT];
                assert_eq!(Message::read(&m.write()), Ok(m));
            }
        }
    }
}

#[test]
fn the_two_boards_cant_be_mixed_up() {
    let mut bytes = message().write();
    assert_eq!(board_message::Message::read(&bytes), Err(Unreadable::Version(0x81)));
    bytes[0] = board_message::VERSION;
    assert_eq!(Message::read(&bytes), Err(Unreadable::Version(1)));
    assert_eq!(Message::read(&bytes[..SIZE - 1]), Err(Unreadable::Length(63)));
}

#[test]
fn orders_have_their_places_too() {
    let orders = Orders {
        request: 0x0102,
        on: 0x0304,
        blink: 0x0506,
        levels: [7, 8, 9, 10].map(Level),
        held: 11,
        choice: Choice { effect: 1, channel: 2 },
        beat: 12,
        tempo: 0x0d0e,
        time: 0x0f10,
    };
    let bytes = orders.write();
    assert_eq!(bytes, [0x81, 0, 2, 1, 4, 3, 6, 5, 7, 8, 9, 10, 11, 0x21, 12, 0, 14, 13, 16, 15]);
    assert_eq!(Orders::read(&bytes), Ok(orders));
    assert_eq!(Orders::read(&bytes[1..]), Err(Unreadable::Length(19)));
}
