//! Round 3: what the fixed bench still gets wrong.

mod sounds;

use deck_bench::measure::kicks;
use deck_bench::pretend::{Fault, Pretend};
use deck_bench::report::{self, Measurement, SHAPE_LIMIT_DB};
use deck_bench::tracks;
use deck_core::Frame;
use sounds::{level, ms};

const RATE: u32 = 44_100;

fn failed(measured: &[Measurement]) -> Vec<(&'static str, Option<f64>)> {
    measured.iter().filter(|m| !m.ok).map(|m| (m.name, m.value)).collect()
}

/// The spec: "Exact at normal speed. Loops drift by less than 1 number after 100 repeats." This deck makes the first
/// jump and forgets all the others. Only the click track has a second jump, and there only clicks are measured.
#[test]
fn a_deck_that_jumps_only_once_fails_a_measure() {
    let measured = report::measure_deck(true, |track, rate, jumps| {
        Box::new(Pretend::new(track, rate, &jumps[..jumps.len().min(1)], Fault::None))
    });
    assert!(!failed(&measured).is_empty(), "a deck that ignores each jump after the first passed every measure");
}

/// The same promise. Each jump after the first lands 5 ms further from its place than the one before.
#[test]
fn a_deck_that_drifts_from_the_second_jump_on_fails_a_measure() {
    let measured = report::measure_deck(true, |track, rate, jumps| {
        let drift = ms(rate, 5.0) as u64;
        let jumps: Vec<_> = (0..).zip(jumps).map(|(n, &(at, to))| (at, to + n * drift)).collect();
        Box::new(Pretend::new(track, rate, &jumps, Fault::None))
    });
    assert!(!failed(&measured).is_empty(), "a drift of 5 ms for each jump passed every measure");
}

/// `kicks`: "Two kicks less than 15 ms apart can come out as more than two, and never as one." They never pass as one
/// good kick, because the rest stays far above its limit. But the count can be 1, or 0.
#[test]
fn a_close_double_is_never_one_kick() {
    let mut wrong = Vec::new();
    for apart in [0.9, 1.2, 3.6, 3.9, 8.0, 14.0] {
        for quiet in [0.0, -6.0] {
            let by = level(quiet);
            let first = tracks::kicks(RATE, ms(RATE, 400.0), &[1000.0]);
            let second = tracks::kicks(RATE, ms(RATE, 400.0), &[1000.0 + apart * 44.1]);
            let add = |a: f32, b: f32| (0.5 * (f64::from(a) + by * f64::from(b))) as f32;
            let sound: Vec<Frame> =
                first.iter().zip(&second).map(|(a, b)| [add(a[0], b[0]), add(a[1], b[1])]).collect();
            let found = kicks(&sound, RATE, 1.0);
            assert!(found.len() != 1 || found[0].rest > SHAPE_LIMIT_DB, "a double passes as one good kick: {found:?}");
            if found.len() < 2 {
                let rest: Vec<f64> = found.iter().map(|k| k.rest.round()).collect();
                wrong.push(format!("{apart} ms, {quiet} dB: {} found, rest {rest:?}", found.len()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
