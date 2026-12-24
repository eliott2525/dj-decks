//! What a moving control adds to a low note. `mixer/SPEC.md` asks for less than -80 dB with a hand that needs 50 ms from end to
//! end, and gives the filter a limit of its own. A jump in no time is shown and has no limit.
//!
//! The full table, also with notes of 400 Hz: `cargo run --release -p mixer-bench -- --clicks FILE`.

use mixer_bench::measure::hands::{Line, cases, show, table};
use mixer_core::{Control, Mixer};

/// The cases with these names, both ways, for a hand of 50 ms.
fn lines(names: impl Fn(&str) -> bool, hz: &[f64], rate: u32) -> Vec<Line> {
    let mut wanted: Vec<_> = cases().into_iter().filter(|c| names(&c.name)).collect();
    assert!(!wanted.is_empty(), "no such case");
    // Only the filter is held against a perfect one. For the others, what is measured is enough.
    for c in &mut wanted {
        c.known = matches!(c.control, Control::Filter(_));
    }
    table(Mixer::new, &wanted, hz, &[0.05], &[rate])
}

fn within_the_limit(lines: &[Line]) {
    let bad: Vec<String> =
        lines.iter().filter(|l| l.change.worst_db() > l.change.limit_db(l.control)).map(show).collect();
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    println!("{}", lines.first().map(show).unwrap_or_default());
}

#[test]
fn a_hand_of_50_ms_makes_no_click() {
    within_the_limit(&lines(|n| !n.contains("limiter"), &[50.0, 100.0], 48_000));
}

/// Higher than the spec asks for. The two amounts and the tempo are between -76 and -78 dB there, so they are only in the
/// table.
#[test]
fn a_hand_of_50_ms_makes_no_click_in_a_note_of_400_hz() {
    within_the_limit(&lines(|n| !n.contains("limiter") && !n.contains("amount") && n != "tempo", &[400.0], 48_000));
}

#[test]
fn a_hand_of_50_ms_makes_no_click_at_other_rates() {
    let worst = |n: &str| ["gain", "bass", "middle, bass off", "filter", "filter, most lift", "slider"].contains(&n);
    for rate in [44_100, 96_000, 192_000] {
        within_the_limit(&lines(worst, &[50.0, 100.0], rate));
    }
}

#[test]
fn a_working_limiter_makes_no_click() {
    within_the_limit(&lines(|n| n.contains("limiter"), &[50.0, 100.0], 48_000));
}
