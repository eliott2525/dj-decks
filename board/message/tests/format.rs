//! The bytes on the cable. Another program may have to read them too, so their places are written down here once more.
use board_message::*;

fn message() -> Message {
    let change = |number, down, age| Some(Change { number, down, age });
    Message {
        flags: Flags(Flags::SIMULATED | Flags::WHEEL),
        boot: 0x1122,
        number: 0x3344,
        reply: 0x5566,
        time: 0x7788_99aa,
        total: 0xbbcc_ddee,
        down: Buttons(0x8000_0002),
        tempo: [0x0102, 0x0304],
        browse: 0xfffe,
        ignored: 7,
        bad_steps: 9,
        wheel: 0xffff_fff0,
        last: [
            change(31, true, Some(0)),
            change(1, true, Some(0x01_0203)),
            change(0, false, Some(AGE_MAX)),
            change(0, true, None),
            None,
            None,
            None,
            None,
        ],
    }
}

#[test]
fn every_byte_has_its_place() {
    let bytes = message().write();
    let expected = [
        &[1, 3, 0x22, 0x11, 0x44, 0x33, 0x66, 0x55][..],
        &[0xaa, 0x99, 0x88, 0x77, 0xee, 0xdd, 0xcc, 0xbb, 2, 0, 0, 0x80, 2, 1, 4, 3],
        &[0xfe, 0xff, 7, 9, 0xf0, 0xff, 0xff, 0xff],
        &[0x9f, 0, 0, 0, 0x81, 3, 2, 1, 0, 0xfe, 0xff, 0xff, 0x80, 0xff, 0xff, 0xff],
        &[0xff; 16],
    ]
    .concat();
    assert_eq!(bytes[..], expected[..]);
    assert_eq!(Message::read(&bytes), Ok(message()));
}

#[test]
fn an_age_that_does_not_fit_is_no_age() {
    let mut message = message();
    message.last[0] = Some(Change { number: 3, down: true, age: Some(AGE_MAX + 1) });
    assert_eq!(Message::read(&message.write()).unwrap().last[0], Some(Change { number: 3, down: true, age: None }));
}

#[test]
fn other_bytes_are_no_message() {
    let mut bytes = message().write();
    assert_eq!(Message::read(&bytes[..63]), Err(Unreadable::Length(63)));
    assert_eq!(Message::read(&[]), Err(Unreadable::Length(0)));
    bytes[0] = 2;
    assert_eq!(Message::read(&bytes), Err(Unreadable::Version(2)));
}

#[test]
fn orders_go_there_and_back() {
    let orders = Orders { request: 0x1234, on: 0b10, blink: 0b01, touch_off: false };
    assert_eq!(orders.write(), [1, 0, 0x34, 0x12, 2, 0, 1, 0]);
    assert_eq!(Orders::read(&orders.write()), Ok(orders));
    let off = Orders { touch_off: true, ..orders };
    assert_eq!((off.write()[1], Orders::read(&off.write())), (1, Ok(off)));
    assert_eq!(Orders::read(&[0; 8]), Err(Unreadable::Version(0)));
    assert_eq!(Orders::read(&[1; 9]), Err(Unreadable::Length(9)));
}

#[test]
fn numbers_and_names_of_buttons_are_their_own() {
    for (i, a) in Button::ALL.into_iter().enumerate() {
        assert_eq!(Button::from_number(a.number()), Some(a));
        assert!(Button::ALL[..i].iter().all(|b| b.name() != a.name() && b.number() != a.number()));
    }
    assert_eq!(Button::from_number(30), None);
}
