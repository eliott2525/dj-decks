//! Players on a computer that is busy: they wake up late, and leave blocks out. The comparison finds out what they did from
//! nothing but the pieces and the moments at which they came, and it finds everything that no computer can explain.

use deck_sets::deck::{Deck, Shelf, Sound, moment};
use deck_sets::dice::Dice;
use deck_sets::plan::{Do, Failure, Life, Plan, Step, What, Who};
use deck_sets::replay::sent::{Players, Sent, Why};
use deck_sets::same::wild;
use deck_sets::{PIECE, RATE};
use mixer_core::{Channel, Frame, SILENCE};

const BLOCK: f64 = PIECE as f64 / RATE as f64;

/// A piece as the mixer got it: its number, when it came in seconds of the set, and its sound.
type Piece = (u64, f64, Vec<Frame>);

/// The same life for both players, each as the only one that was planned.
fn plan(seed: u64, seconds: f64) -> Plan {
    let (songs, life) = wild(seed, 4, seconds);
    let mut plan = Plan::make(seed, 1.0, deck_sets::plan::Trouble::None);
    (plan.songs, plan.lives) = (songs, [vec![life], Vec::new()]);
    plan
}

fn player(plan: &Plan, life: &Life, dice: &mut Dice, often: f64) -> Vec<Piece> {
    busy(plan, life, dice, often).0
}

/// A player as `deck-play` is on a computer like this. `often` blocks in a thousand come so late that some are left out.
/// Says which ones too, and when the processor stood still.
#[allow(clippy::type_complexity)]
fn busy(plan: &Plan, life: &Life, dice: &mut Dice, often: f64) -> (Vec<Piece>, Vec<(u64, u64)>, Vec<(f64, f64)>) {
    let (mut holes, mut stood) = (Vec::new(), Vec::new());
    let mut deck = Deck::new(life, Shelf::new(&plan.songs));
    let (mut frame, mut number) = (0, 0);
    let mut pieces = Vec::new();
    // The thread of the first block wakes up late too, and so does every other one.
    while (frame as f64) < (life.until - life.at) * f64::from(RATE) {
        let mut late = dice.between(0.000_02, 0.000_4);
        if dice.chance(often / 1000.0) {
            late = dice.between(0.5, 6.0) * BLOCK;
            let from = life.at + moment(frame) as f64 / 1e9;
            stood.push((from, from + late));
        }
        let left_out = (late / BLOCK) as u64 * PIECE as u64;
        let now = moment(frame) + (late * 1e9) as u64;
        if left_out > 0 {
            holes.push((number, left_out));
        }
        frame += left_out;
        let mut sound = vec![SILENCE; PIECE];
        deck.piece(now, &mut sound);
        pieces.push((number, life.at + now as f64 / 1e9 + dice.between(0.000_05, 0.000_2), sound));
        frame += PIECE as u64;
        number += PIECE as u64;
    }
    (pieces, holes, stood)
}

/// On a computer of which nobody has seen that it stood still.
fn compare(plan: &Plan, pieces: &[Piece]) -> Sent {
    compare_on(plan, pieces, &[])
}

/// `stood` says when a processor stood still, in seconds of the set.
fn compare_on(plan: &Plan, pieces: &[Piece], stood: &[(f64, f64)]) -> Sent {
    let players = Players::new(plan);
    stood.iter().for_each(|(from, to)| players.stood(*from, *to));
    with(players, plan, pieces)
}

fn with(players: Players, plan: &Plan, pieces: &[Piece]) -> Sent {
    players.starts(Channel::A, 1, plan.lives[0][0].at - 0.1);
    for (number, at, sound) in pieces {
        players.piece(Channel::A, 1, *number, sound, *at);
    }
    let mut all = players.finish().unwrap();
    // Whatever no life can have sent comes first.
    all.remove(0)
}

#[test]
fn a_computer_that_has_time_changes_nothing() {
    for seed in 0..4 {
        let plan = plan(seed, 40.0);
        let sent = compare(&plan, &player(&plan, &plan.lives[0][0], &mut Dice::new(seed), 0.0));
        assert!(
            sent.is_right() && sent.same == sent.frames && sent.frames > 39 * u64::from(RATE),
            "seed {seed}: {sent:?}"
        );
        assert!(sent.holes.is_empty() && sent.moved.is_empty() && sent.placed == 0, "seed {seed}: {sent:?}");
    }
}

#[test]
fn a_busy_computer_explains_what_it_did() {
    let (mut holes, mut gave_up, mut wrong) = (0, 0, 0);
    for seed in 0..16 {
        let plan = plan(seed, 40.0);
        let (pieces, left_out, stood) = busy(&plan, &plan.lives[0][0], &mut Dice::new(seed), 4.0);
        // A cable was out twice, so not everything has reached the mixer.
        let cable =
            |number: u64| [400, 5000].iter().any(|piece| (*piece..*piece + 90).contains(&(number / PIECE as u64)));
        let pieces: Vec<Piece> = pieces.into_iter().filter(|(number, ..)| !cable(*number)).collect();
        let sent = compare_on(&plan, &pieces, &stood);
        if !sent.is_right() {
            let gone = |holes: &[(u64, u64)]| holes.iter().map(|(_, count)| count).sum::<u64>();
            println!(
                "left out {} {:?}\nfound {} {:?}\n{:?}",
                gone(&left_out),
                left_out,
                gone(&sent.holes),
                sent.holes,
                sent.first
            );
        }
        wrong += usize::from(sent.right() == Some(false));
        println!(
            "seed {seed}: {} holes, {:.0} s guessed, moved {:?}",
            sent.holes.len(),
            sent.guessed.get(),
            sent.moved
        );
        holes += sent.holes.len();
        gave_up += usize::from(sent.gave_up.is_some());
    }
    println!("{holes} holes, {gave_up} lives that nobody can explain to their end");
    assert!(holes > 300);
    // Where a hole was while the cable was out can't be seen in the pieces, but somebody has seen when the processor stood still.
    assert_eq!(gave_up, 0);
    assert_eq!(wrong, 0);
}

#[test]
fn one_frame_that_is_different_is_found() {
    let plan = plan(1, 30.0);
    let mut pieces = player(&plan, &plan.lives[0][0], &mut Dice::new(1), 1.0);
    let at = (pieces.len() / 2..).find(|at| pieces[*at].2[77][0].abs() > 0.01).unwrap();
    pieces[at].2[77][0] = f32::from_bits(pieces[at].2[77][0].to_bits() ^ 1);
    let sent = compare(&plan, &pieces);
    assert_eq!(sent.first.map(|first| first.frame), Some(pieces[at].0 + 77), "{sent:?}");
    assert!(!sent.is_right() && !sent.holes.is_empty(), "{sent:?}");
}

#[test]
fn a_press_at_another_moment_is_found() {
    let mut plan = plan(2, 30.0);
    let life = &mut plan.lives[0][0];
    let play = |at| Step { at, what: Do::Play };
    // It plays from its first second on, stops and goes on.
    life.steps = vec![play(life.at + 1.0), play(life.at + 12.0), play(life.at + 14.0), play(life.at + 20.0)];
    for frames in [1.0, 5.0, 300.0, -7.0] {
        let mut other = plan.lives[0][0].clone();
        other.steps[2].at += frames / f64::from(RATE);
        let sent = compare(&plan, &player(&plan, &other, &mut Dice::new(2), 0.0));
        let first = sent.first.unwrap_or_else(|| panic!("{frames}: {sent:?}"));
        assert!(!sent.is_right(), "{frames}: {sent:?}");
        assert!((first.at - other.at - 14.0).abs() < 0.05, "{frames}: {sent:?}");
    }
}

#[test]
fn the_sound_of_another_plan_is_found() {
    let ours = plan(3, 20.0);
    let pieces = player(&ours, &ours.lives[0][0], &mut Dice::new(3), 0.0);
    let mut other = plan(4, 20.0);
    // What came can only belong to a life that has begun.
    assert_eq!(compare(&other, &pieces).life, usize::from(other.lives[0][0].at < ours.lives[0][0].at));
    let life = &mut other.lives[0][0];
    let later = ours.lives[0][0].at - life.at;
    life.steps.iter_mut().for_each(|step| step.at += later);
    (life.at, life.until) = (life.at + later, life.until + later);
    let sent = compare(&other, &pieces);
    assert!(sent.first.is_some(), "{sent:?}");
}

/// How long after a press its sound leaves the card, in frames. `hole` blocks were left out just before `at`, a frame since
/// the start of the player.
fn answers(press: f64, at: u64, hole: u64) -> u64 {
    let mut plan = plan(5, 4.0);
    let life = &mut plan.lives[0][0];
    life.steps = vec![Step { at: life.at + press, what: Do::Play }];
    let mut deck = Deck::new(life, Shelf::new(&plan.songs));
    let mut out = [SILENCE; PIECE];
    let mut frame = 0;
    loop {
        if frame == at {
            frame += hole * PIECE as u64;
        }
        deck.piece(moment(frame) + 20_000, &mut out);
        if let Some(first) = out.iter().position(|frame| *frame != SILENCE) {
            return frame + (first + PIECE) as u64 - (press * f64::from(RATE)) as u64;
        }
        frame += PIECE as u64;
    }
}

#[test]
fn blocks_that_were_left_out_move_only_the_presses_around_them() {
    let usual = answers(2.0, u64::MAX, 0);
    let at = 375 * PIECE as u64;
    for hole in [1, 2, 5, 20] {
        let moved: Vec<(i64, i64)> = (-24..64)
            .map(|quarter| {
                let press = (at as f64 + f64::from(quarter) * PIECE as f64 / 4.0 + 1.0) / f64::from(RATE);
                (i64::from(quarter), answers(press, at, hole) as i64 - usual as i64)
            })
            .filter(|(_, more)| more.abs() > 1)
            .collect();
        println!(
            "{hole} blocks: {usual} frames usually; quarters of a block after the hole began, and frames later: {moved:?}"
        );
        assert!(!moved.is_empty());
        // Nothing before the hole, and nothing from 8 blocks after it on.
        assert!(moved.iter().all(|(quarter, _)| (-8..4 * (hole as i64 + 8)).contains(quarter)), "{moved:?}");
        // Never later than the hole itself and the three blocks for which the player isn't sure about the time.
        assert!(moved.iter().all(|(_, more)| *more <= ((hole + 4) * PIECE as u64) as i64), "{moved:?}");
    }
}

#[test]
fn a_hand_that_was_read_too_late_is_found_out() {
    let mut late = 0;
    for seed in 0..6 {
        let mut plan = plan(seed, 20.0);
        let life = &mut plan.lives[0][0];
        let step = |at, what| Step { at: life.at + at, what };
        life.steps =
            vec![step(0.5, Do::Play), step(5.0, Do::Scratch(6.0, 200.0, 2.0)), step(13.0, Do::Edge(4.0, 90.0, 1.5))];
        let mut dice = Dice::of(seed, "hands");
        let mut deck = Deck::new(life, Shelf::new(&plan.songs));
        let (mut slept, mut stood, life_at) = ((0, 0), Vec::new(), life.at);
        let mut pieces = Vec::new();
        for number in 0..20 * u64::from(RATE) / PIECE as u64 {
            let frame = number * PIECE as u64;
            let now = moment(frame) + 20_000;
            if slept.1 == 0 && dice.chance(0.003) {
                slept = (now.saturating_sub((dice.between(0.0, 6.0) * 1e6) as u64), 1 + dice.below(3));
                let at = |time| life_at + time as f64 / 1e9;
                stood.push((at(slept.0), at(moment(frame + ((slept.1 - 1) * PIECE) as u64) + 20_000)));
            }
            if slept.1 > 0 {
                deck.hands_until(slept.0);
                slept.1 -= 1;
            }
            let mut sound = vec![SILENCE; PIECE];
            deck.piece(now, &mut sound);
            pieces.push((frame, plan.lives[0][0].at + now as f64 / 1e9 + 0.0001, sound));
        }
        let sent = compare_on(&plan, &pieces, &stood);
        println!(
            "seed {seed}: {} times, {:.0} s guessed, {:?} {:?}",
            sent.late_hands.len(),
            sent.guessed.get(),
            sent.moved,
            sent.first
        );
        assert!(sent.is_right() && sent.same == sent.frames, "seed {seed}: {sent:?}");
        late += sent.late_hands.len();
        // The system knows for how long the thread waited, but not exactly when. And not what the other player did.
        for (channel, longer, right) in [(Channel::A, 0.0, true), (Channel::B, 0.0, false), (Channel::A, -0.02, false)]
        {
            let players = Players::new(&plan);
            for (from, to) in &stood {
                players.waited(channel, from - 0.011, to + 0.007, (to - from + longer).max(0.0));
            }
            let all = with(players, &plan, &pieces);
            assert_eq!(
                all.is_right(),
                right || sent.late_hands.is_empty(),
                "seed {seed}, {channel:?} {longer}: {all:?}"
            );
        }
        // When nothing was seen from outside, it is a fault of the player.
        assert_eq!(compare(&plan, &pieces).right(), Some(sent.late_hands.is_empty()), "seed {seed}");
        // A number that no hand can have made is still found, in the middle of the same scratch.
        let wrong = 8 * u64::from(RATE) / PIECE as u64;
        let number = &mut pieces[wrong as usize].2[100][0];
        *number = f32::from_bits(number.to_bits() ^ 1);
        let first = compare_on(&plan, &pieces, &stood).first.map(|other| other.frame);
        assert_eq!(first, Some(wrong * PIECE as u64 + 100), "seed {seed}");
    }
    assert!(late > 5, "{late}");
}

/// The thread that sends slept too, so the piece before came late although its block was begun in time. That block hasn't
/// read the hand later than it was begun. A tape of real programs has shown this.
#[test]
fn a_hand_that_was_read_too_late_is_found_out_when_the_piece_before_came_late() {
    let mut found = 0;
    for seed in 0..12 {
        let mut plan = plan(seed, 10.0);
        let life = &mut plan.lives[0][0];
        let step = |at, what| Step { at: life.at + at, what };
        life.steps = vec![step(0.5, Do::Play), step(5.0, Do::Edge(8.0, 90.0, 0.7))];
        let life_at = life.at;
        let mut dice = Dice::of(seed, "both sleep");
        // The hand slept since `slept`, and the block `late` was made without what it did then. Its piece and the one before
        // came together.
        let late = (dice.between(5.5, 9.0) / BLOCK) as u64;
        let made = moment(late * PIECE as u64) + 20_000;
        let slept = made - (dice.between(1.2, 4.0) * 1e6) as u64;
        let came = made + (dice.between(0.5, 4.0) * 1e6) as u64;
        let mut deck = Deck::new(&plan.lives[0][0], Shelf::new(&plan.songs));
        let mut usual = Deck::new(&plan.lives[0][0], Shelf::new(&plan.songs));
        let (mut pieces, mut heard) = (Vec::new(), None);
        for number in 0..10 * u64::from(RATE) / PIECE as u64 {
            let now = moment(number * PIECE as u64) + 20_000;
            if number == late {
                deck.hands_until(slept);
            }
            let (mut sound, mut other) = (vec![SILENCE; PIECE], vec![SILENCE; PIECE]);
            deck.piece(now, &mut sound);
            usual.piece(now, &mut other);
            if sound != other {
                heard.get_or_insert(number);
            }
            let at = if (late - 1..=late).contains(&number) { came } else { now };
            pieces.push((number * PIECE as u64, life_at + at as f64 / 1e9 + 0.0001, sound));
        }
        let stood = [(life_at + slept as f64 / 1e9, life_at + came as f64 / 1e9)];
        let sent = compare_on(&plan, &pieces, &stood);
        println!("seed {seed}: heard in {heard:?}, slept before {late}: {:?} {:?}", sent.late_hands, sent.first);
        assert!(sent.is_right() && sent.same == sent.frames, "seed {seed}: {sent:?}");
        assert_eq!(sent.late_hands.len(), usize::from(heard.is_some()), "seed {seed}: {sent:?}");
        // When nothing was seen from outside, it is a fault of the player.
        assert_eq!(compare(&plan, &pieces).right(), Some(heard.is_none()), "seed {seed}");
        let Some(heard) = heard else { continue };
        found += 1;
        // One wrong bit is still found, in the piece in which the late hand is heard first, and in the next ones.
        for more in [0, 1, 20] {
            let wrong = heard + more;
            let mut pieces = pieces.clone();
            let at = (0..PIECE).rev().find(|at| pieces[wrong as usize].2[*at][0].abs() > 0.001).unwrap();
            let number = &mut pieces[wrong as usize].2[at][0];
            *number = f32::from_bits(number.to_bits() ^ 1);
            let sent = compare_on(&plan, &pieces, &stood);
            let first = sent.first.unwrap_or_else(|| panic!("seed {seed}, {more}: {sent:?}")).frame;
            let frame = wrong * PIECE as u64 + at as u64;
            assert!((heard * PIECE as u64..=frame).contains(&first), "seed {seed}, {more}: {first} and not {frame}");
            assert!(more < 20 || first == frame, "seed {seed}: {first} and not {frame}");
        }
    }
    assert!(found > 5, "{found}");
}

/// `three/set.py` lets the script of a player that will crash go on, so a hand that is on the wheel then stays there. The player
/// lives for some milliseconds longer than planned.
#[test]
fn a_hand_that_is_on_the_wheel_when_the_player_crashes_stays_there() {
    let mut plan = plan(3, 20.0);
    let life = &mut plan.lives[0][0];
    let (begins, ends) = (life.at, life.until);
    life.steps =
        vec![Step { at: begins + 1.0, what: Do::Play }, Step { at: ends - 0.6, what: Do::Scratch(0.6, 167.0, 6.0) }];
    let real = Life { until: ends + 60.0, ..life.clone() };
    let mut pieces = player(&plan, &real, &mut Dice::new(3), 0.0);
    pieces.retain(|(_, at, _)| *at < ends + 0.03);
    // Without a crash, the hand lets go before the script ends.
    let sent = compare(&plan, &pieces);
    assert!(sent.first.is_some_and(|first| first.at > ends - 0.03), "{sent:?}");
    let failure = |who| Failure { at: ends, lasts: 1.0, what: What::Crash(who), moment: "during a scratch".into() };
    plan.failures = vec![failure(Who::Player(Channel::B)), failure(Who::Mixer)];
    assert!(!compare(&plan, &pieces).is_right());
    plan.failures.push(failure(Who::Player(Channel::A)));
    let sent = compare(&plan, &pieces);
    assert!(sent.is_right() && sent.same == sent.arrived, "{sent:?}");
}

/// The mixer was started later than the player, so the first pieces never came.
#[test]
fn a_life_without_its_beginning_is_compared_when_that_can_be_done() {
    for seed in 0..4 {
        let mut plan = plan(seed, 20.0);
        let life = &mut plan.lives[0][0];
        let step = |at, what| Step { at: life.at + at, what };
        life.steps = vec![step(0.5, Do::Play), step(5.0, Do::Scratch(6.0, 200.0, 2.0)), step(13.0, Do::Play)];
        let mut pieces = player(&plan, &plan.lives[0][0], &mut Dice::new(seed), 0.0);
        // Once before anything was heard, and once in the middle of the sound.
        let missing = [50, 400][seed as usize % 2];
        pieces.drain(..missing);
        let sent = compare(&plan, &pieces);
        println!("seed {seed}: {sent:?}");
        assert_eq!((sent.right(), sent.lost.len()), (Some(true), 1), "seed {seed}");
        assert_eq!((sent.same, sent.frames), (sent.arrived, sent.arrived), "seed {seed}");
        let at = (pieces.len() / 2..).find(|at| pieces[*at].2[77][0].abs() > 0.01).unwrap();
        pieces[at].2[77][0] = f32::from_bits(pieces[at].2[77][0].to_bits() ^ 1);
        assert_eq!(compare(&plan, &pieces).first.map(|first| first.frame), Some(pieces[at].0 + 77), "seed {seed}");
        // Whoever plays something else from the beginning on isn't right either.
        pieces.iter_mut().for_each(|piece| piece.2.fill([0.5, -0.5]));
        assert_ne!(compare(&plan, &pieces).right(), Some(true), "seed {seed}");
    }
}

/// Another song is loaded while one plays. The old one plays on until the new one has come from the stick.
#[test]
fn a_song_that_comes_late_from_the_stick_is_no_fault() {
    let mut plan = plan(5, 20.0);
    let life = &mut plan.lives[0][0];
    let step = |at, what| Step { at: life.at + at, what };
    let tempo = step(8.5, Do::Tempo(-2.4));
    life.steps = vec![step(0.5, Do::Play), step(8.0, Do::Load(1)), tempo, step(11.0, Do::Play)];
    // On a computer without time, pieces are late and missing while it waits for the song.
    let cases = [0.7, 11.3, 90.0, 300.0, 700.0, 1900.0, 2100.0].map(|ms| [(ms, 0.0), (ms, 10.0)]);
    for (ms, often) in cases.into_iter().flatten() {
        let right = ms < 2000.0;
        let mut other = plan.lives[0][0].clone();
        other.steps[1].at += ms / 1000.0;
        other.steps.sort_by(|a, b| a.at.total_cmp(&b.at));
        let (pieces, _, stood) = busy(&plan, &other, &mut Dice::new(ms as u64), often);
        let sent = compare_on(&plan, &pieces, &stood);
        let guessed = sent.guessed.get();
        println!("{ms} ms, {} holes: {:?} {:?} {:?} {guessed}", sent.holes.len(), sent.right(), sent.moved, sent.first);
        assert_eq!(sent.is_right(), right, "{ms}");
        // Holes long before don't use up its tries. In a life of an hour nothing would be left for the song.
        assert!(!right || guessed < 25.0 * 20.0, "{guessed} s were played again");
        if right {
            assert_eq!((sent.moved.len(), sent.moved[0].1.why), (1, Why::Loads));
            // Right at a hole, it counts later than it came.
            let more = sent.moved[0].1.frames as f64 / 48.0 - ms;
            assert!(more.abs() < if often > 0.0 { 20.0 } else { 0.1 }, "{more}");
        }
    }
}

/// So many nanoseconds a frame lasts.
const FRAME: f64 = 1e9 / RATE as f64;

/// A life with presses all along, and how a real player plays it. Its thread wakes up `first` frames late for its first block,
/// and later about one frame. Until `quiet`, in seconds since its start, one block in every half second wakes up a little later.
fn measured(first: f64, quiet: f64, change: impl Fn(&mut Life)) -> (Plan, Vec<Piece>) {
    let mut plan = plan(6, 24.0);
    let life = &mut plan.lives[0][0];
    let step = |at, what| Step { at: life.at + at, what };
    life.steps = vec![
        step(1.5, Do::Play),
        step(4.0, Do::Tempo(3.1)),
        step(8.0, Do::Play),
        step(14.000_01, Do::Play),
        step(16.0, Do::Scratch(1.5, 200.0, 2.0)),
        step(19.0, Do::Play),
        step(20.0, Do::Play),
        step(22.0, Do::Tempo(-1.7)),
    ];
    let mut real = life.clone();
    change(&mut real);
    let mut dice = Dice::new(6);
    let mut deck = Deck::new(&real, Shelf::new(&plan.songs));
    let mut pieces = Vec::new();
    for number in 0..24 * RATE as u64 / PIECE as u64 {
        let begins = moment(number * PIECE as u64);
        let late = match number {
            0 => first,
            _ if number % 94 == 0 && (begins as f64) < quiet * 1e9 => 8.0,
            _ => 1.0,
        };
        let now = begins + (late * FRAME) as u64;
        let mut sound = vec![SILENCE; PIECE];
        deck.piece(now, &mut sound);
        // Some are sent late, although their block was begun in time.
        let sends = if number % 50 == 7 { 0.002 } else { dice.between(0.000_05, 0.000_2) };
        pieces.push((number * PIECE as u64, real.at + now as f64 / 1e9 + sends, sound));
    }
    (plan, pieces)
}

/// The first block woke up a little more than 1 ms late, and later there was a second in which every block was in time. Then the
/// player measures the delay of its card again, and its presses count 1 ms later than before. A set on another computer has shown
/// this: its first press after a pause of 100 seconds was the first one that counted by the new delay.
#[test]
fn a_player_that_measures_its_delay_again_is_no_fault() {
    // It measures again in a pause, or while it plays, or just before a hand comes on the wheel.
    for (first, quiet, press) in
        [(49.3, 9.0, 14.0), (49.3, 5.0, 8.0), (49.3, 14.5, 16.0), (52.0, 9.0, 14.0), (75.0, 9.0, 14.0)]
    {
        // A block that wakes up 8 frames late only keeps the player from measuring again when 1 ms more is too much.
        let holds = first - 8.0 < 48.0;
        let (plan, mut pieces) = measured(first, quiet, |_| ());
        let sent = compare(&plan, &pieces);
        println!(
            "{first} {quiet}: {:?} {:?} {:?} {:.0} s guessed",
            sent.earlier,
            sent.again,
            sent.first,
            sent.guessed.get()
        );
        assert!(sent.is_right() && sent.same == sent.arrived && sent.moved.is_empty(), "{first} {quiet}: {sent:?}");
        // When nothing keeps it from that, it has measured again before anything was heard.
        assert_eq!((sent.earlier, sent.again.is_some()), if holds { (first as u64, true) } else { (1, false) });
        if let Some(again) = sent.again {
            assert_eq!(again.earlier, 1, "{first} {quiet}");
            let ends = again.to as f64 / f64::from(RATE);
            assert!((press - 0.02..press).contains(&ends), "{first} {quiet}: {ends}");
        }
        // One wrong bit is still found, also after that.
        let at = (pieces.len() * 7 / 8..).find(|at| pieces[*at].2[77][0].abs() > 0.01).unwrap();
        pieces[at].2[77][0] = f32::from_bits(pieces[at].2[77][0].to_bits() ^ 1);
        assert_eq!(compare(&plan, &pieces).first.map(|first| first.frame), Some(pieces[at].0 + 77), "{first} {quiet}");
    }
    // It never had such a second, so nothing has changed.
    let (plan, pieces) = measured(49.3, 24.0, |_| ());
    let sent = compare(&plan, &pieces);
    assert!(sent.is_right() && sent.again.is_none() && sent.earlier == 49, "{sent:?}");
}

/// The same place, and the same first block. But what the player does there isn't what its rule says.
#[test]
fn a_press_that_is_late_when_the_player_could_measure_its_delay_again_is_found() {
    let late = |steps: std::ops::Range<usize>, frames: f64| {
        move |life: &mut Life| life.steps[steps.clone()].iter_mut().for_each(|step| step.at += frames / f64::from(RATE))
    };
    let (never, now) = (24.0, 9.0);
    for (what, first, quiet, steps, frames) in [
        ("it measures again, and this press is late too", 49.3, now, 3..4, 1.0),
        ("it measures again, and this press is late too", 49.3, now, 3..4, 5.0),
        ("it measures again, and this press is late too", 49.3, now, 3..4, 48.0),
        ("it measures again, and this press is early", 49.3, now, 3..4, -1.0),
        ("it measures again, and all presses are late too", 49.3, now, 3..8, 5.0),
        ("only this press is late, by as much as a new delay would make it", 49.3, never, 3..4, 48.0),
        ("all presses are late from here on, but by less than 1 ms", 49.3, never, 3..8, 40.0),
        ("all presses are late from here on, by more than the first block was", 49.3, never, 3..8, 60.0),
        ("all presses are late from here on, and the first block was in time", 1.0, never, 3..8, 48.0),
        ("all presses are early from here on", 49.3, never, 3..8, -48.0),
    ] {
        let (plan, pieces) = measured(first, quiet, late(steps, frames));
        let sent = compare(&plan, &pieces);
        println!("{what}, {frames}: {:?} {:?}", sent.again, sent.first);
        assert_eq!(sent.right(), Some(false), "{what}, {frames}: {sent:?}");
        // At this press, or at the next one at the latest.
        let at = sent.first.unwrap().at - plan.lives[0][0].at;
        assert!((13.99..16.1).contains(&at), "{what}, {frames}: {at}");
    }
}
