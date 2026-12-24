use deck_look::{card::day, parts::*};

#[test]
fn numbers_are_written_as_on_the_prototype() {
    assert_eq!((clock(227.9, false), clock(227.9, true)), ("3:47".into(), "03:47".into()));
    assert_eq!((clock(-3.0, true), clock(f64::NAN, true)), ("00:00".into(), "00:00".into()));
    assert_eq!([percent(0.011, 2), percent(-0.06, 2), percent(0.0, 2)], ["+1.10%", "−6.00%", "0.00%"]);
    assert_eq!([0.25, 0.5, 1.0, 32.0, 1.0 / 32.0].map(beats_text), ["1/4", "1/2", "1", "32", "1/32"]);
    assert_eq!(bpm_text(Some(127.96)), ("128".into(), ".0".into()));
    assert_eq!(bpm_text(None), ("–".into(), String::new()));
}

#[test]
fn days_are_the_days_of_the_calendar() {
    assert_eq!([day(0), day(59), day(11_016), day(20_654)], ["1 Jan 1970", "1 Mar 1970", "29 Feb 2000", "20 Jul 2026"]);
}
