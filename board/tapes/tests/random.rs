//! Hours of pretended playing: random fingers that tremble, chords, messages that never arrive, cables that come out.
//! What the player is told is compared with what the fingers really did.
use std::collections::HashMap;

use board_message::{Button, Fault, News, Reader, Why};
use board_tapes::{Stage, play};

/// Random presses of all buttons for `until` microseconds. Each button is on its own, so chords come by themselves.
fn fingers(stage: &mut Stage, until: u64, pause: u64) {
    for button in Stage::keys() {
        // The player has met the board by then.
        let mut t = stage.dice().from(100_000, 100_000 + pause);
        while t + 200_000 < until {
            // Between two changes of one button there are always 12 ms: rule 2 of the contacts needs 5 clean ones.
            // The Browse push trembles for longer, and nobody pushes it as fast.
            let slow = if button == Button::Knob { 2 } else { 1 };
            let held = stage.dice().from(12_000 * slow, 160_000);
            let (a, b) = (stage.dice().from(0, 4_000), stage.dice().from(0, 4_000));
            stage.contact(button, true, t, a);
            stage.contact(button, false, t + held, b);
            t += held + stage.dice().from(20_000 * slow, 20_000 * slow + pause);
        }
    }
}

type Told = Vec<(Button, bool, u64)>;

fn told(news: &[(u64, News)]) -> Told {
    let mut all: Told = Vec::new();
    for (_, news) in news {
        match news {
            News::Down { button, at } => all.push((*button, true, *at)),
            News::Up { button, at, .. } => all.push((*button, false, *at)),
            _ => {}
        }
    }
    all
}

fn listen(stage: &mut Stage) -> (Vec<(u64, News)>, Reader) {
    let (mut reader, mut all) = (Reader::new(), Vec::new());
    let end = stage.now();
    let mut lines = stage.take_lines();
    lines.push((end, board_tapes::Line::End));
    play(&lines, &mut reader, &mut |at, n| all.push((at, n)));
    (all, reader)
}

/// Every press goes down once and comes up once, in turns, and time never goes back.
fn is_sane(news: &[(u64, News)]) {
    let (mut down, mut last) = (HashMap::new(), 0);
    for (now, news) in news {
        let (button, is_down, at) = match news {
            News::Down { button, at } => (*button, true, *at),
            News::Up { button, at, .. } => (*button, false, *at),
            _ => continue,
        };
        assert_ne!(down.insert(button, is_down).unwrap_or(false), is_down, "{news:?}");
        assert!(at >= last && at <= *now, "{news:?} at {now}, after {last}");
        last = at;
    }
    assert!(down.values().all(|d| !d), "something is still held: {down:?}");
}

/// The first touch of a contact that trembles can be shorter than the 0.1 ms between two looks. Then the board sees a later
/// one. Here a contact trembles for up to 4 ms, so no time may be further off than that and the way to the next look.
const TREMBLES: u64 = 4_100;

/// The board waits 3 ms to be sure of a release, or 5 right after a press. If another button goes down meanwhile, that one
/// is told first, and the release can't get an earlier time any more.
const LATER: u64 = 5_000;

/// A finger can also press just before the board begins to look. Then the board gives it the time of its own beginning, or
/// of another press that it was sure of earlier: the Browse push must hold for 10 ms then.
const START: u64 = 10_000;

/// How many changes there were, and how many presses and releases have a time that is more than 1 ms off.
fn same_as_the_fingers(stage: &Stage, news: &[(u64, News)]) -> (usize, [usize; 2]) {
    let truth = stage.truth();
    let told = told(news);
    let mut far = [0; 2];
    for button in Stage::keys() {
        let of = |all: &Told| all.iter().filter(|t| t.0 == button).map(|t| (t.1, t.2)).collect::<Vec<_>>();
        let (made, told) = (of(&truth), of(&told));
        assert_eq!(made.len(), told.len(), "{button:?}");
        for (m, t) in made.iter().zip(&told) {
            let off = t.1.abs_diff(m.1);
            let most = if m.0 { TREMBLES } else { TREMBLES + LATER };
            assert!(m.0 == t.0 && off <= most, "{button:?}: made {m:?}, told {t:?}");
            far[usize::from(!m.0)] += usize::from(off > 1_000);
        }
    }
    (truth.len(), far)
}

#[test]
fn with_a_good_cable_every_change_arrives_once() {
    let (mut changes, mut presses, mut releases) = (0, 0, 0);
    // Nine buttons at once, far more than two hands can do.
    for seed in 0..60 {
        let mut stage = Stage::new(seed);
        fingers(&mut stage, 60_000_000, 150_000);
        stage.run(60_000_000);
        let (news, reader) = listen(&mut stage);
        is_sane(&news);
        let (all, off) = same_as_the_fingers(&stage, &news);
        (changes, presses, releases) = (changes + all, presses + off[0], releases + off[1]);
        assert_eq!((reader.counts().missed, reader.counts().too_late, reader.counts().messages_lost), (0, 0, 0));
        assert!(!news.iter().any(|(_, n)| matches!(n, News::Fault(_))));
    }
    println!("{changes} changes. More than 1 ms off: {presses} presses, {releases} releases");
    // A release waits behind each press that comes in its 3 ms, and here nine buttons are pressed all the time.
    assert!(changes > 300_000 && presses * 100 < changes && releases * 10 < changes);
}

#[test]
fn messages_that_get_lost_take_no_press_with_them() {
    let mut recovered = 0;
    for seed in 100..130 {
        let mut stage = Stage::new(seed);
        fingers(&mut stage, 60_000_000, 900_000);
        let mut t = 100_000;
        while t < 59_000_000 {
            let long = stage.dice().from(1_000, 60_000);
            stage.lose(t, t + long);
            t += long + stage.dice().from(20_000, 100_000);
        }
        stage.run(60_000_000);
        let (news, reader) = listen(&mut stage);
        is_sane(&news);
        let counts = reader.counts();
        if counts.missed == 0 {
            same_as_the_fingers(&stage, &news);
        }
        assert!(counts.messages_lost > 1_000 && counts.too_late == 0);
        recovered += counts.recovered;
    }
    println!("{recovered} changes came only with a later message");
    assert!(recovered > 5_000);
}

/// Gaps of any length. Each press is done once, or an error shows as soon as something arrives again: none disappears.
#[test]
fn every_press_is_done_or_shows() {
    let (mut done, mut shown) = (0, 0);
    for seed in 400..440 {
        let mut stage = Stage::new(seed);
        fingers(&mut stage, 30_000_000, 400_000);
        let mut t = 100_000;
        while t < 28_000_000 {
            let long = stage.dice().from(1_000, 400_000);
            stage.lose(t, t + long);
            t += long + stage.dice().from(100_000, 300_000);
        }
        stage.run(30_000_000);
        let (news, reader) = listen(&mut stage);
        is_sane(&news);
        let told = told(&news);
        let missed = |n: &News| if let News::Fault(Fault::Missed { unseen }) = n { u64::from(*unseen) } else { 0 };
        let errors: Vec<u64> = news.iter().filter(|(_, n)| missed(n) > 0).map(|(at, _)| *at).collect();
        for (button, down, made) in stage.truth() {
            // The longest gap, and the time that the player takes to find out what is true.
            if told.iter().any(|t| (t.0, t.1) == (button, down) && t.2.abs_diff(made) <= TREMBLES + LATER) {
                done += 1;
            } else if down {
                assert!(errors.iter().any(|e| (made..made + 480_000).contains(e)), "seed {seed}: {button:?} at {made}");
                shown += 1;
            }
        }
        let counted: u64 = news.iter().map(|(_, n)| missed(n)).sum();
        assert_eq!(reader.counts().changes + counted, stage.truth().len() as u64, "seed {seed}");
    }
    println!("{done} changes done, {shown} presses shown as lost");
    assert!(done > 10_000 && shown > 5_000);
}

/// Long gaps, cables that come out, and boards that start again. Then presses can be lost, and the rest must hold: what was
/// lost shows, nothing hangs, and nobody hears a press that no finger made.
#[test]
fn nothing_hangs_and_nothing_is_invented_when_everything_goes_wrong() {
    let (mut missed, mut gone, mut let_go) = (0, 0, 0);
    for seed in 200..280 {
        let mut stage = Stage::new(seed);
        fingers(&mut stage, 30_000_000, 200_000);
        let mut t = 300_000;
        while t < 28_000_000 {
            match stage.dice().from(0, 3) {
                0 => {
                    let long = stage.dice().from(50_000, 700_000);
                    stage.lose(t, t + long);
                    t += long;
                }
                1 => {
                    stage.unplug(t);
                    stage.hang(t);
                    let long = stage.dice().from(1_000, 900_000);
                    let boot = stage.dice().roll() as u16;
                    stage.start(t + long, boot);
                    stage.plug(t + long + 3_000);
                    t += long;
                }
                2 => {
                    let boot = stage.dice().roll() as u16;
                    stage.start(t, boot);
                }
                _ => {
                    stage.hang(t);
                    let boot = stage.dice().roll() as u16;
                    stage.start(t + 200_000, boot);
                    t += 200_000;
                }
            }
            t += stage.dice().from(100_000, 900_000);
        }
        stage.run(30_000_000);
        let (news, reader) = listen(&mut stage);
        is_sane(&news);
        let truth = stage.truth();
        for (at, one) in &news {
            let News::Down { button, at: made } = one else { continue };
            let real = truth.iter().any(|(b, down, t)| b == button && *down && t.abs_diff(*made) <= TREMBLES + START);
            assert!(real, "seed {seed}: nobody pressed {button:?} at {made} (told at {at})");
        }
        let faults = news.iter().filter(|(_, n)| matches!(n, News::Fault(Fault::Missed { .. }))).count() as u64;
        assert_eq!(faults, reader.counts().missed, "each gap shows");
        assert!(!news.iter().any(|(_, n)| matches!(n, News::Fault(Fault::Confused))));
        let_go += news.iter().filter(|(_, n)| matches!(n, News::Up { why: Why::Gone | Why::Missed, .. })).count();
        missed += faults;
        gone += reader.counts().gone;
    }
    println!("{missed} gaps of more than eight, board gone {gone} times, {let_go} buttons let go by the player");
    assert!(missed > 100 && gone > 1_000 && let_go > 200);
}
