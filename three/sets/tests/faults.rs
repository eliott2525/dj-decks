//! Independent reader `two`: real faults of a player that `replay/sent.rs` should find. Each test asserts what should be so.

use deck_sets::deck::{Deck, Shelf, Sound, moment};
use deck_sets::plan::{Do, Life, Plan, Step, Trouble};
use deck_sets::replay::sent::{Players, Sent};
use deck_sets::same::wild;
use deck_sets::{PIECE, RATE};
use mixer_core::{Channel, Frame, SILENCE};

type Piece = (u64, f64, Vec<Frame>);

fn plan(seed: u64, seconds: f64) -> Plan {
    let (songs, life) = wild(seed, 4, seconds);
    let mut plan = Plan::make(seed, 1.0, Trouble::None);
    (plan.songs, plan.lives) = (songs, [vec![life], Vec::new()]);
    plan
}

/// Starts and stops every 3.1237 s or so, in a song that is long enough.
fn plays(seconds: f64) -> Plan {
    let mut plan = plan(2, seconds);
    plan.songs.iter_mut().for_each(|song| song.seconds = seconds + 60.0);
    let life = &mut plan.lives[0][0];
    let mut at = 1.0;
    life.steps.clear();
    while at < seconds - 1.0 {
        life.steps.push(Step { at: life.at + at, what: Do::Play });
        at += 3.1237;
    }
    plan
}

/// A player on a computer that always has time. `holes`: before this piece so many blocks are left out.
fn player(plan: &Plan, life: &Life, holes: &[(u64, u64)]) -> Vec<Piece> {
    let mut deck = Deck::new(life, Shelf::new(&plan.songs));
    let (mut frame, mut pieces, mut n) = (0u64, Vec::new(), 0u64);
    while (frame as f64) < (life.until - life.at) * f64::from(RATE) {
        frame += holes.iter().filter(|h| h.0 == n).map(|h| h.1 * PIECE as u64).sum::<u64>();
        let now = moment(frame) + 30_000;
        let mut sound = vec![SILENCE; PIECE];
        deck.piece(now, &mut sound);
        pieces.push((n * PIECE as u64, life.at + now as f64 / 1e9 + 0.0001, sound));
        frame += PIECE as u64;
        n += 1;
    }
    pieces
}

fn compare(plan: &Plan, pieces: &[Piece]) -> Vec<Sent> {
    let players = Players::new(plan);
    players.starts(Channel::A, 1, plan.lives[0][0].at - 0.1);
    for (number, at, sound) in pieces {
        players.piece(Channel::A, 1, *number, sound, *at);
    }
    players.finish().unwrap()
}

fn short(sent: &[Sent]) -> String {
    sent.iter()
        .map(|s| {
            format!(
                "right {} same {}/{} earlier {} holes {} placed {} moved {} (first {:?}) late_hands {} unknown {} gave_up {:?} guessed {:.0} first {:?}",
                s.is_right(), s.same, s.frames, s.earlier, s.holes.len(), s.placed, s.moved.len(),
                s.moved.iter().take(4).map(|m| m.1.frames).collect::<Vec<_>>(), s.late_hands.len(), s.unknown, s.gave_up, s.guessed.get(),
                s.first.map(|f| (f.frame, f.at))
            )
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn found(name: &str, sent: Vec<Sent>) {
    println!("{name}: {}", short(&sent));
    assert!(sent.is_empty() || sent.iter().any(|s| !s.is_right()), "{name} is called right: {}", short(&sent));
}

/// 1. The player never makes a sound, whatever is pressed.
#[test]
fn a_player_that_stays_silent() {
    let plan = plan(1, 30.0);
    let mut pieces = player(&plan, &plan.lives[0][0], &[]);
    pieces.iter_mut().for_each(|p| p.2.fill(SILENCE));
    found("silent", compare(&plan, &pieces));
}

/// 2. The first piece never comes, and everything after it is noise.
#[test]
fn a_player_without_its_first_piece() {
    let plan = plan(1, 30.0);
    let mut pieces = player(&plan, &plan.lives[0][0], &[]);
    pieces.remove(0);
    pieces.iter_mut().for_each(|p| p.2.fill([0.5, -0.5]));
    found("no first piece, then noise", compare(&plan, &pieces));
}

/// 3. It stops sending after a third of its life.
#[test]
fn a_player_that_stops_sending() {
    let plan = plan(1, 30.0);
    let mut pieces = player(&plan, &plan.lives[0][0], &[]);
    pieces.truncate(pieces.len() / 3);
    let sent = compare(&plan, &pieces);
    println!("stops sending: {}", short(&sent));
    // What came is right. That it was only a third of the life is told.
    let last = sent[0].came.unwrap().1;
    assert!((sent[0].planned.1 - last - 20.0).abs() < 0.1 && sent[0].arrived == 10 * u64::from(RATE));
}

/// 4. It loses one piece in a hundred on its way.
#[test]
fn a_player_that_loses_pieces() {
    let plan = plan(1, 30.0);
    let mut pieces = player(&plan, &plan.lives[0][0], &[]);
    pieces.retain(|p| p.0 == 0 || !(p.0 / PIECE as u64).is_multiple_of(100));
    let sent = compare(&plan, &pieces);
    println!("loses 1 piece in 100: {}", short(&sent));
    assert_eq!(sent[0].lost.len(), 30 * RATE as usize / PIECE / 100);
}

/// 5. Each press after the first counts only from the next block on: no press is exact to the frame any more.
#[test]
fn presses_that_count_with_the_next_block() {
    let plan = plays(40.0);
    let mut other = plan.lives[0][0].clone();
    // A press counts one block and 1 ms after its moment, so this is the beginning of a block of the player.
    let begins = other.at;
    for step in other.steps.iter_mut().skip(1) {
        let counts = (step.at - begins) * f64::from(RATE) + (PIECE + 48) as f64;
        let next = (counts / PIECE as f64).ceil() * PIECE as f64;
        step.at = begins + (next - (PIECE + 48) as f64 + 0.5) / f64::from(RATE);
    }
    found("presses on the next block", compare(&plan, &player(&plan, &other, &[])));
}

/// 6. The same, twelve blocks late: 64 ms.
#[test]
fn presses_that_count_twelve_blocks_later() {
    let plan = plays(40.0);
    let mut other = plan.lives[0][0].clone();
    let begins = other.at;
    for step in other.steps.iter_mut().skip(1) {
        let counts = (step.at - begins) * f64::from(RATE) + (PIECE + 48) as f64;
        let next = ((counts / PIECE as f64).ceil() + 12.0) * PIECE as f64;
        step.at = begins + (next - (PIECE + 48) as f64 + 0.5) / f64::from(RATE);
    }
    found("presses 12 blocks late", compare(&plan, &player(&plan, &other, &[])));
}

/// 7. Every press counts 90 ms too early.
#[test]
fn presses_that_count_too_early() {
    let plan = plays(30.0);
    let mut other = plan.lives[0][0].clone();
    other.steps.iter_mut().for_each(|step| step.at -= 0.09);
    found("90 ms early", compare(&plan, &player(&plan, &other, &[])));
}

/// 8. One bit is wrong in the 31st minute of a life. Long before, the computer had left out one block, once.
#[test]
fn one_wrong_bit_late_in_a_long_life() {
    let minutes: f64 = std::env::var("MINUTES").ok().and_then(|m| m.parse().ok()).unwrap_or(32.0);
    let plan = plays(minutes * 60.0);
    let hole: u64 = std::env::var("HOLE").ok().and_then(|m| m.parse().ok()).unwrap_or(1);
    let mut pieces = player(&plan, &plan.lives[0][0], &[(5000, hole)]);
    let from = pieces.len() - 60 * RATE as usize / PIECE;
    let at = (from..).find(|at| pieces[*at].2[77][0].abs() > 0.01).unwrap();
    let begun = std::time::Instant::now();
    assert!(compare(&plan, &pieces).iter().all(|s| s.life != 1 || s.is_right()));
    println!("undamaged: {:?}", begun.elapsed());
    pieces[at..].iter_mut().for_each(|p| p.2.iter_mut().for_each(|f| f[0] = -f[0]));
    let sent = compare(&plan, &pieces);
    println!("at {:.0} s, {:?}", pieces[at].0 as f64 / f64::from(RATE), begun.elapsed());
    found("wrong from the last minute on", sent);
}

/// 9. The player leaves a block out twice a second, for no reason of the computer, and changes one sound after a minute.
#[test]
fn a_player_that_leaves_out_blocks_all_the_time() {
    let plan = plays(30.0);
    let holes: Vec<(u64, u64)> = (1..60).map(|n| (n * 90, 1)).collect();
    let mut pieces = player(&plan, &plan.lives[0][0], &holes);
    let sent = compare(&plan, &pieces);
    println!("a block out twice a second: {}", short(&sent));
    // The sound between the holes is right, and nobody has seen a reason for them.
    assert_eq!((sent[0].holes.len(), sent[0].alone.len()), (59, 59));
    let half = pieces.len() / 2;
    pieces[half..].iter_mut().for_each(|p| p.2.fill([0.5, -0.5]));
    found("the same, and then only noise", compare(&plan, &pieces));
}

/// 10. During a scratch each block gets the hand one block late.
#[test]
fn a_hand_that_is_always_a_block_late() {
    let mut plan = plan(3, 20.0);
    let life = &mut plan.lives[0][0];
    let step = |at, what| Step { at: life.at + at, what };
    life.steps = vec![step(0.5, Do::Play), step(5.0, Do::Scratch(6.0, 200.0, 2.0))];
    let mut deck = Deck::new(life, Shelf::new(&plan.songs));
    let mut pieces = Vec::new();
    for number in 0..20 * u64::from(RATE) / PIECE as u64 {
        let frame = number * PIECE as u64;
        let now = moment(frame) + 20_000;
        if frame > 5 * u64::from(RATE) {
            deck.hands_until(now - 5_333_333);
        }
        let mut sound = vec![SILENCE; PIECE];
        deck.piece(now, &mut sound);
        pieces.push((frame, plan.lives[0][0].at + now as f64 / 1e9 + 0.0001, sound));
    }
    found("hand a block late", compare(&plan, &pieces));
}

/// 11. A life of the plan of which not one piece came.
#[test]
fn a_life_that_never_came() {
    let plan = plan(1, 10.0);
    let sent = compare(&plan, &[]);
    println!("nothing came: {} lives are told", sent.len());
    assert!(!sent.is_empty(), "a life of the plan without one piece isn't even told");
}

/// 12. After one short standstill a press counts 100 ms late, for no reason.
#[test]
fn a_press_that_is_late_long_after_a_hole() {
    let plan = plays(30.0);
    for blocks in [1.0, 4.0, 10.0, 18.0] {
        let mut other = plan.lives[0][0].clone();
        let late = blocks * PIECE as f64 / f64::from(RATE) + 0.0013;
        other.steps[3].at += late;
        // The hole is just before the moment at which the press really counts.
        let piece = ((other.steps[3].at - other.at) * f64::from(RATE)) as u64 / PIECE as u64 - 2;
        let sent = compare(&plan, &player(&plan, &other, &[(piece, 1)]));
        println!("{:.1} ms late beside a hole of one block: {}", late * 1000.0, short(&sent));
        if blocks > 3.0 {
            assert!(!sent[0].is_right(), "{:.1} ms late is called right: {}", late * 1000.0, short(&sent));
        }
    }
}

/// 13. All presses count so many ms too early, in many sizes: which of them pass for a thread that woke up late?
#[test]
fn how_early_may_all_presses_be() {
    let plan = plays(20.0);
    let mut right = Vec::new();
    for frames in [48.0, 480.0, 1200.0, 2400.0, 3600.0, 4320.0, 4700.0, 4900.0] {
        let mut other = plan.lives[0][0].clone();
        other.steps.iter_mut().for_each(|step| step.at -= frames / f64::from(RATE));
        let sent = compare(&plan, &player(&plan, &other, &[]));
        println!("{:.1} ms early: {}", frames / 48.0, short(&sent));
        if sent[0].is_right() {
            right.push(frames / 48.0);
        }
    }
    assert!(right.iter().all(|ms| *ms < 6.0), "called right: {right:?} ms");
}

/// 14. Nothing changes but one press in the middle, moved to the beginning of a later block, of a player without any trouble.
#[test]
fn how_late_may_one_press_be() {
    let plan = plays(20.0);
    let mut right = Vec::new();
    for blocks in [0.0, 1.0, 5.0, 20.0, 30.0, 38.0, 45.0] {
        let mut other = plan.lives[0][0].clone();
        let begins = other.at;
        let step = &mut other.steps[3];
        let was = step.at;
        let counts = (step.at - begins) * f64::from(RATE) + (PIECE + 48) as f64;
        let next = ((counts / PIECE as f64).ceil() + blocks) * PIECE as f64;
        step.at = begins + (next - (PIECE + 48) as f64 + 0.5) / f64::from(RATE);
        let late = (step.at - was) * 1000.0;
        let sent = compare(&plan, &player(&plan, &other, &[]));
        println!("{late:.1} ms late: {}", short(&sent));
        if sent[0].is_right() {
            right.push(late);
        }
    }
    assert!(right.iter().all(|ms| *ms < 6.0), "called right: {right:?} ms");
}

/// 15. The whole sound comes some blocks too early: every press of the life counts that much before its moment.
#[test]
fn a_player_that_answers_too_early() {
    let plan = plays(20.0);
    let mut right = Vec::new();
    for blocks in [1usize, 4, 10, 18, 25] {
        let mut pieces = player(&plan, &plan.lives[0][0], &[]);
        let later: Vec<Vec<Frame>> = pieces.iter().map(|p| p.2.clone()).collect();
        for (n, piece) in pieces.iter_mut().enumerate() {
            piece.2 = later.get(n + blocks).cloned().unwrap_or_else(|| vec![SILENCE; PIECE]);
        }
        pieces.truncate(later.len() - blocks);
        let sent = compare(&plan, &pieces);
        let ms = blocks as f64 * 16.0 / 3.0;
        println!("{ms:.1} ms early: {}", short(&sent));
        if sent[0].is_right() {
            right.push(ms);
        }
    }
    assert!(right.iter().all(|ms| *ms < 6.0), "called right: {right:?} ms");
}
