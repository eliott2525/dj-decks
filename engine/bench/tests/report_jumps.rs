//! The rows "Jumps", "Slip, hour", "Nudge" and "Nudge, clicks" of the report, on right decks and on decks with one mistake.
//!
//! The right decks are the slow ones of `slip_reference` and `jump_reference`. A mistake is one of theirs, or something
//! done to a script before a right deck gets it, or to the sound that a right deck made.

mod jump_reference;
mod slip_reference;

use deck_bench::report::RealMeasurement;
use deck_bench::report::jumps::{
    JUMP_PAIRS, NOT_BUILT, measure_jumps, measure_nudge, measure_nudge_clicks, measure_slip_hour,
};
use deck_bench::run::{Blocks, Recording, Script, run};
use deck_bench::tracks;
use deck_core::{Beats, Loaded, Press, Status, Wheel, rise};
use slip_reference::{Mistake, SlipDeck};
use std::sync::Arc;

/// The pair of rates on which the wrong decks play. The right one plays on all of them.
const PAIR: [(u32, u32); 1] = [(48_000, 44_100)];
/// Two rounds: enough for each action, and for a beat jump.
const SECONDS: u64 = 12;

type Done<'a> = &'a mut dyn FnMut(Recording);

/// The scripts of one deck as a single script.
fn joined(scripts: &[Script]) -> Script {
    let mut all = Script::default();
    for script in scripts {
        all.presses.extend(script.presses.iter().cloned());
        all.hands.extend(&script.hands);
        all.nudges.extend(&script.nudges);
        all.wheel = all.wheel.or(script.wheel);
        all.frames += script.frames;
    }
    all
}

/// Hands over a recording in the pieces that the scripts asked for.
fn in_pieces(scripts: &[Script], mut all: Recording, done: Done) {
    for script in scripts {
        let frames = script.frames as usize;
        let (sound, blocks) = (all.sound.split_off(frames), all.blocks.split_off(frames));
        done(Recording { sound: all.sound, blocks: all.blocks, returned: Vec::new() });
        all = Recording { sound, blocks, returned: Vec::new() };
    }
}

fn loaded(script: &Script) -> Option<&Loaded> {
    script.presses.iter().find_map(|press| if let Press::Load(loaded) = &press.press { Some(loaded) } else { None })
}

/// The reference deck of slip. It has no key lock, so it gets the simplest one that is right for a track with a kick on
/// each beat: whenever the track comes to a beat, a whole kick at its own pitch.
fn slip_deck(mistake: Option<Mistake>, rate: u32, script: &Script) -> Recording {
    let mut deck = SlipDeck::new(rate, mistake);
    let beats = loaded(script).map(|loaded| loaded.beats.places().to_vec()).unwrap_or_default();
    let locked = script.presses.iter().any(|press| matches!(press.press, Press::KeyLock(true))) && !beats.is_empty();
    deck.quiet = locked;
    let mut recording = deck.play(script);
    assert!(mistake.is_some() || deck.unsure.is_none(), "the rules leave this script open: {:?}", deck.unsure);
    if locked {
        let statuses: Vec<Status> = recording.blocks.iter().map(|block| block.status).collect();
        let comes = |pair: &[Status]| {
            let (from, to) = (pair[0].position, pair[1].position);
            // A lap begins on a whole frame, so its first beat can lie just before it.
            let lap = to < from;
            let beat = beats
                .iter()
                .find(|beat| if lap { (to - **beat).abs() < 2.0 } else { from < **beat && **beat <= to })?;
            Some(pair[1].frame as f64 - (to - beat) / pair[1].speed)
        };
        let kicks: Vec<f64> = statuses.windows(2).filter_map(comes).collect();
        recording.sound = tracks::kicks(rate, recording.sound.len(), &kicks);
    }
    recording
}

fn slip(mistake: Option<Mistake>) -> impl Fn(u32, &[Script], usize, Done) + Sync {
    move |rate, scripts, _, done| in_pieces(scripts, slip_deck(mistake, rate, &joined(scripts)), done)
}

/// A right deck that gets another script than the one that was asked for.
fn told(change: fn(u32, Script) -> Script) -> impl Fn(u32, &[Script], usize, Done) + Sync {
    move |rate, scripts, _, done| {
        in_pieces(scripts, slip_deck(None, rate, &change(rate, joined(scripts))), done);
    }
}

/// A right deck whose sound is changed from its first beat jump on.
fn after_jump(change: fn(u32, &mut Recording, usize)) -> impl Fn(u32, &[Script], usize, Done) + Sync {
    move |rate, scripts, _, done| {
        let script = joined(scripts);
        let mut all = slip_deck(None, rate, &script);
        if let Some(jump) = script.presses.iter().find(|press| matches!(press.press, Press::Jump(_))) {
            change(rate, &mut all, jump.at as usize);
        }
        in_pieces(scripts, all, done);
    }
}

/// The reference deck of jumps and nudges, which gets its sound asked for in real blocks.
fn jump_deck(mistake: Option<jump_reference::Mistake>) -> impl Fn(u32, &[Script], usize, Done) + Sync {
    move |rate, scripts, block, done| {
        let mut deck = match mistake {
            Some(mistake) => jump_reference::Reference::with(rate, mistake),
            None => jump_reference::Reference::new(rate),
        };
        scripts.iter().for_each(|script| done(run(&mut deck, script, &Blocks::Same(block))));
    }
}

fn print(deck: &str, row: &RealMeasurement) {
    println!("{deck}: {} | {} | ok {} | {} | {:?}", row.name, row.display, row.ok, row.note, row.baseline_values);
}

#[track_caller]
fn passes(deck: &str, row: &RealMeasurement) {
    print(deck, row);
    assert!(row.ok && !row.info, "{deck}: {} says {} ({})", row.name, row.display, row.note);
}

#[track_caller]
fn fails(deck: &str, row: &RealMeasurement) {
    print(deck, row);
    assert!(!row.ok && !row.info, "{deck}: {} says {} ({})", row.name, row.display, row.note);
}

#[track_caller]
fn between(row: &RealMeasurement, low: f64, high: f64) {
    let value = row.value.unwrap_or(f64::INFINITY);
    assert!((low..high).contains(&value), "{} says {value}, and should be from {low} to {high}", row.name);
}

#[test]
fn a_right_deck_passes_jumps() {
    passes("right", &measure_jumps(&slip(None), &JUMP_PAIRS));
}

#[test]
fn a_right_deck_passes_slip() {
    passes("right", &measure_slip_hour(&slip(None), SECONDS));
}

#[test]
fn a_right_deck_passes_nudge() {
    passes("right", &measure_nudge(&jump_deck(None)));
}

#[test]
fn a_right_deck_passes_nudge_clicks() {
    passes("right", &measure_nudge_clicks(&jump_deck(None)));
}

#[test]
fn a_deck_without_a_function_is_not_built_yet() {
    let no_slip = told(|_, mut script| {
        script.presses.retain(|press| !matches!(press.press, Press::Slip(_)));
        script
    });
    let no_edge = told(|_, script| Script { nudges: Vec::new(), ..script });
    for row in [
        measure_jumps(&no_slip, &PAIR),
        measure_slip_hour(&no_slip, SECONDS),
        measure_slip_hour(&no_edge, SECONDS),
        measure_nudge(&no_edge),
        measure_nudge_clicks(&no_edge),
    ] {
        print("without a function", &row);
        assert_eq!((row.display.as_str(), row.ok, row.info), (NOT_BUILT, false, true), "{}", row.name);
        assert!(row.value.is_none() && row.baseline_values.is_empty());
    }
}

#[test]
fn a_jump_that_is_2_ms_late() {
    let late = after_jump(|rate, all, jump| {
        let by = rate as usize / 500;
        let end = all.sound.len() - by;
        all.sound.copy_within(jump..end, jump + by);
    });
    let row = measure_jumps(&late, &PAIR);
    fails("a jump 2 ms late", &row);
    between(&row, 1.95, 2.05);
}

#[test]
fn a_jump_that_counts_from_the_nearest_beat() {
    // Rule 78 counts from the next beat when a quarter of a beat or more has gone. This deck waits until half a beat has
    // gone. Its beats are moved so that a right deck jumps by the distance that this one would take.
    let nearest = told(|rate, mut script| {
        let Some(jump) = script.presses.iter().find(|press| matches!(press.press, Press::Jump(_))).cloned() else {
            return script;
        };
        let (Press::Jump(by), Some(right)) = (&jump.press, loaded(&script).cloned()) else { return script };
        let mut beats = right.beats.places().to_vec();
        let mut before = Script { frames: jump.at, ..script.clone() };
        before.presses.retain(|press| press.at < jump.at);
        let place = slip_deck(None, rate, &before).blocks.last().map_or(0.0, |block| block.status.position);
        let next = beats.partition_point(|beat| *beat < place);
        let part = (place - beats[next - 1]) / (beats[next] - beats[next - 1]);
        let to = |from: usize| from.saturating_add_signed(*by as isize);
        if (0.25..0.5).contains(&part) {
            beats[to(next)] = beats[next] + beats[to(next - 1)] - beats[next - 1];
        }
        let wrong = Loaded { beats: Arc::new(Beats::new(beats)), ..right };
        for press in &mut script.presses {
            if let Press::Load(loaded) = &mut press.press {
                *loaded = wrong.clone();
            }
        }
        script
    });
    let row = measure_jumps(&nearest, &PAIR);
    fails("counts from the nearest beat", &row);
    assert!(row.note.contains("live"), "steady beats don't show it: {}", row.note);
}

#[test]
fn a_kick_that_is_too_quiet_after_a_jump() {
    let soft = after_jump(|rate, all, jump| {
        for (volume, frame) in rise(rate as usize / 10).iter().zip(&mut all.sound[jump..]) {
            *frame = frame.map(|side| side * volume);
        }
    });
    let row = measure_jumps(&soft, &PAIR);
    fails("a jump that comes in over 100 ms", &row);
}

#[test]
fn a_ghost_that_keeps_the_old_tempo() {
    let deck = slip(Some(Mistake::KeepsSpeed));
    fails("a ghost at the old tempo", &measure_slip_hour(&deck, SECONDS));
    // Just before the return the tempo moves, so the kicks show it a little too.
    fails("a ghost at the old tempo", &measure_jumps(&deck, &PAIR));
}

#[test]
fn other_mistakes_of_a_ghost() {
    for mistake in [
        Mistake::NewGhost,
        Mistake::SlowReturn,
        Mistake::WaitsInPause,
        Mistake::MissesNudges,
        Mistake::ExitUnderHand,
        Mistake::PlayFromPause,
        Mistake::StartsLate,
    ] {
        let row = measure_slip_hour(&slip(Some(mistake)), SECONDS);
        print(&format!("{mistake:?}"), &row);
        // In these scripts, Exit never comes under a hand.
        assert_eq!(row.ok, mistake == Mistake::ExitUnderHand, "{mistake:?}: {} ({})", row.display, row.note);
    }
}

#[test]
fn a_nudge_that_depends_on_the_block() {
    let deck = jump_deck(Some(jump_reference::Mistake::NudgeOfTheBlock));
    fails("a nudge that depends on the block", &measure_nudge(&deck));
}

#[test]
fn a_nudge_that_clicks() {
    // The speed follows each report at once, without the average of rule 57.
    let deck = told(|_, script| script.on_wheel(Wheel { gap: 0.5, smooth: 0.0 }));
    fails("a nudge without the average", &measure_nudge_clicks(&deck));
}
